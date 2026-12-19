"""Run the installed Windows writer and three independent stdio readers. No Python SDK required."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from itertools import count
from pathlib import Path
import sys
import tempfile
import threading

from build import ARCHIVE, ROOT
from smoke import Portable, mcp, require

sys.path.insert(0, str(ROOT / "scripts"))
from bench_data import populate, repeated_usage  # noqa: E402


STEP = 200
READERS = 3
DATES = {"from": "2026-01-01T00:00:00Z", "to": "2026-01-02T00:00:00Z", "provider": "codex"}


def exercise(app):
    projects = app.root / "cc/projects"
    projects.mkdir(parents=True)
    populate(projects, 100)
    mixed = app.root / "cx/sessions/mixed.jsonl"
    mixed.parent.mkdir(parents=True)
    start = threading.Barrier(READERS + 1, timeout=60)
    written = [threading.Event() for _ in range(8)]

    def append(offset):
        with mixed.open("ab") as log:
            for i in range(offset, offset + STEP):
                log.write(repeated_usage(i))
        status = app.json("scan", "--json")
        check_status(status, offset + STEP)
        require(status["stats"]["read_errors"] == 0, "cannot read fixture")

    def check_status(status, expected):
        require(
            status["total_tokens"] == 100 * (1000 + expected)
            and status["events"] == 1000 + expected
            and status["ambiguous_records"] == expected,
            "partial or duplicated usage",
        )

    def read():
        ids = count(2)
        with mcp(app) as call:

            def ask(name, **fields):
                reply = call("tools/call", dict(name=name, arguments=fields), next(ids))
                require(not reply.get("isError"), f"failed tool {name}")
                return reply["structuredContent"]

            for turn, done in enumerate(written, 1):
                check_status(ask("get_collection_status")["collection"], turn * STEP)
                allowed = {turn * STEP * 100, (turn + 1) * STEP * 100}
                start.wait()
                while True:
                    for tool in ("get_usage_summary", "get_usage_by_model"):
                        data = ask(tool, period="custom", **DATES)
                        total = data["totals"]["total"]
                        require(
                            total in allowed and total == sum(m["total"] for m in data["by_model"]),
                            "inconsistent model totals",
                        )
                        if tool == "get_usage_summary":
                            require(
                                total == sum(p["total"] for p in data["by_provider"]),
                                "inconsistent provider totals",
                            )
                    series = ask("get_usage_timeseries", granularity="hour", **DATES)
                    require(
                        len(series["buckets"]) == 24
                        and sum(b["total"] for b in series["buckets"]) in allowed,
                        "inconsistent hourly totals",
                    )
                    same = ask("get_session_usage", session_key=reference["session_key"])
                    require(same["session"] == reference, "unrelated session changed")
                    if done.wait(0.01):
                        break
            check_status(ask("get_collection_status")["collection"], (len(written) + 1) * STEP)
        return next(ids) - 2

    append(0)
    reference = next(s for s in app.json("sessions", "--limit", "100") if s["provider"] == "claude_code")
    before = app.state()
    with ThreadPoolExecutor(max_workers=READERS) as pool:
        jobs = [pool.submit(read) for _ in range(READERS)]
        try:
            for turn, done in enumerate(written, 1):
                start.wait()
                append(turn * STEP)
                done.set()
            calls = sum(job.result() for job in jobs)
        finally:
            start.abort()
            for done in written:
                done.set()
    require(app.json("doctor", "--json")["database"] == "ok", "integrity failure after writes")
    require(app.state()[::2] == before[::2], "configuration or executable changed")
    print(f"PASS {READERS} concurrent MCP readers, {calls} calls, {len(written)} commits")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path, nargs="?", default=ROOT / "dist" / (ARCHIVE + ".zip"))
    parser.add_argument("--wine", type=Path, help="Local Wine wrapper for cross-checks only")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Portable(Path(tmp), args.archive, args.wine, samples=False))
