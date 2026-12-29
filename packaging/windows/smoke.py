"""Test a freshly extracted package from a different working directory. Python 3.11+."""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import tempfile
import threading
import tomllib
from zipfile import ZipFile

from build import ARCHIVE, DOCS, ROOT, VERSION, sha


def require(value, message):
    if not value:
        raise RuntimeError(message)


class Portable:
    def __init__(self, root, archive, wine=None, *, samples=True):
        self.root = root
        self.archive = archive.resolve()
        self.wine = wine
        self.version = VERSION
        self.checksum = sha(self.archive.read_bytes())
        record = self.archive.with_suffix(".zip.sha256").read_text(encoding="ascii").split()
        require(record == [self.checksum, ARCHIVE + ".zip"], "unexpected SHA-256")
        self.cwd = root / "other"
        self.cwd.mkdir()
        target = root / "動作確認 x64"
        self.home = target / ARCHIVE
        self.exe = self.home / "toktock.exe"
        with ZipFile(self.archive) as z:
            expected = [
                f"{ARCHIVE}/{p}" for p in [*DOCS, "manifest.json", "toktock.exe", "THIRD_PARTY_NOTICES.txt"]
            ]
            require(sorted(z.namelist()) == sorted(expected) and not z.testzip(), "invalid file list or CRC")
            z.extractall(target)
        manifest = json.loads((self.home / "manifest.json").read_bytes())
        require(
            manifest
            == dict(
                product="TokTock",
                target="windows-x64",
                version=self.version,
                schema_version=1,
                exe_sha256=sha(self.exe.read_bytes()),
            ),
            "invalid manifest",
        )
        examples = [
            ("codex/records.jsonl", "cx/sessions/2026/05/01/a.jsonl"),
            ("claude_code/assistant.jsonl", "cc/projects/anon/b.jsonl"),
        ]
        for source, dest in examples if samples else []:
            path = root / dest
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / "tests/fixtures" / source, path)
        self.env = {
            k: v
            for k, v in os.environ.items()
            if k.upper() in {"WINDIR", "SYSTEMROOT", "TEMP", "TMP", "SYSTEMDRIVE", "COMSPEC"}
        }
        cx, cc = self.win(root / "cx"), self.win(root / "cc")
        if wine:
            self.env.update(
                PATH="/usr/bin:/bin", LANG="C.UTF-8", TOKTOCK_TEST_CODEX=cx, TOKTOCK_TEST_CLAUDE=cc
            )
            self.cmd = [str(wine.resolve()), self.win(self.exe)]
        else:
            windows = Path(self.env["SYSTEMROOT"])
            self.env.update(
                PATH=os.pathsep.join(map(str, (windows / "System32", windows))),
                CODEX_HOME=cx,
                CLAUDE_CONFIG_DIR=cc,
                USERPROFILE=str(root),
            )
            self.cmd = [str(self.exe)]
        self.db = self.home / "data/usage.sqlite3"
        self.cfg = self.home / "config/config.toml"

    def win(self, path):
        return "Z:" + str(path.resolve()).replace("/", "\\") if self.wine else str(path.resolve())

    def run(self, *args, ok=True):
        out = subprocess.run(
            [*self.cmd, *args],
            env=self.env,
            cwd=self.cwd,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=45,
        )
        require((out.returncode == 0) == ok, f"unexpected exit code {out.returncode} for {args[:2]}")
        require(not ok or not out.stderr, f"unexpected stderr in {args[:2]}")
        return (out.stdout if ok else out.stderr).decode("utf-8")

    def json(self, *args):
        output = self.run(*args)
        require("動作確認" not in output and "anon/b" not in output, "private path printed")
        return json.loads(output)

    def state(self):
        return tuple(sha(file.read_bytes()) for file in (self.cfg, self.db, self.exe))


@contextmanager
def mcp(app):
    process = subprocess.Popen(
        [*app.cmd, "mcp"],
        cwd=app.cwd,
        env=app.env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    messages = queue.Queue()

    def reader():
        for line in process.stdout:
            messages.put(line)
        messages.put(None)

    thread = threading.Thread(target=reader, daemon=True)
    thread.start()

    def call(method, params, idx):
        payload = dict(jsonrpc="2.0", method=method, params=params)
        if idx is not None:
            payload["id"] = idx
        process.stdin.write(json.dumps(payload).encode() + b"\n")
        process.stdin.flush()
        if idx is not None:
            line = messages.get(timeout=30)
            require(line, "MCP closed before response")
            obj = json.loads(line)
            require(
                obj.get("id") == idx and "result" in obj and obj["jsonrpc"] == "2.0", "MCP protocol error"
            )
            return obj["result"]

    try:
        hello = call(
            "initialize",
            dict(
                protocolVersion="2025-11-25",
                capabilities={},
                clientInfo=dict(name="portable-check", version="1.0"),
            ),
            1,
        )
        require(hello["serverInfo"]["version"] == app.version, "MCP version mismatch")
        call("notifications/initialized", {}, None)
        yield call
        process.stdin.close()
        require(process.wait(timeout=20) == 0, "MCP failed at EOF")
        thread.join(timeout=5)
        require(messages.get(timeout=2) is None and process.stderr.read() == b"", "MCP output noise")
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=10)
        for stream in [process.stdin, process.stdout, process.stderr]:
            stream.close()


def check_mcp(app, summary, session):
    before = app.state()
    period = {"from": "2026-05-01T00:00:00+09:00", "to": "2026-05-02T00:00:00+09:00"}
    checks = {
        "get_collection_status": {},
        "get_codex_quota_status": {},
        "get_codex_account_usage": {},
        "get_usage_summary": dict(period="custom", **period),
        "get_usage_by_model": dict(period="custom", limit=1, **period),
        "get_usage_timeseries": dict(granularity="hour", **period),
        "get_session_usage": dict(session_key=session["session_key"]),
    }
    with mcp(app) as call:
        listed = call("tools/list", {}, 2)["tools"]
        require({t["name"] for t in listed} == checks.keys(), "unexpected MCP tool")
        require(all(t["annotations"]["readOnlyHint"] for t in listed), "unmarked MCP tool")
        results = {}
        for i, (name, args) in enumerate(checks.items(), 3):
            result = call("tools/call", dict(name=name, arguments=args), i)
            require(not result.get("isError"), "failed tool " + name)
            data = result["structuredContent"]
            require(json.loads(result["content"][0]["text"]) == data, "MCP content mismatch")
            require(
                {
                    "as_of_utc",
                    "timezone",
                    "period_start_utc",
                    "period_end_utc",
                    "data_quality",
                    "last_scan_utc",
                    "stale",
                }
                <= data.keys(),
                "missing MCP metadata",
            )
            results[name] = data
        quota = results["get_codex_quota_status"]
        require(quota["status"] == "unavailable" and quota["weekly"]["used_percent"] is None, "quota default")
        account = results["get_codex_account_usage"]
        require(account["status"] == "unavailable" and account["daily_usage_buckets"] is None, "account usage default")
        require(results["get_collection_status"]["collection"]["events"] == 3, "status mismatch")
        require(results["get_usage_summary"]["totals"] == summary["today"], "MCP totals mismatch")
        require(sum(x["total"] for x in results["get_usage_by_model"]["by_model"]) == 2727, "model mismatch")
        hours = results["get_usage_timeseries"]["buckets"]
        require(len(hours) == 24 and sum(x["total"] for x in hours) == 2727, "series mismatch")
        require(results["get_session_usage"]["session"] == session, "session mismatch")
        invalid = call("tools/call", dict(name="get_usage_summary", arguments={"path": "invalid"}), 10)
        require(invalid["isError"], "accepted unknown argument")
    require(app.state() == before, "MCP changed the DB, settings or executable")


def exercise(app):
    require(app.run("--version").strip() == f"toktock {app.version}", "wrong executable version")
    require("scan" in app.run("--help"), "no CLI help")
    require(app.json("doctor", "--json")["database"] == "not_initialized", "DB pre-created")
    require(not app.cfg.exists() and not app.db.exists(), "doctor wrote files")
    first = app.run("tui")
    require(all(s in first for s in ["TokTock", "Today", "Week", "Month"]), "incorrect terminal screen")
    require(app.db.is_file() and app.cfg.is_file() and not any(app.cwd.iterdir()), "not portable")
    cfg = tomllib.loads(app.cfg.read_text(encoding="utf-8"))
    require(not cfg["update"]["auto_download"] and not (app.home / "updates").exists(), "network default")
    for _ in range(2):
        result = app.json("scan", "--json")
        require(
            (result["total_tokens"], result["events"], result["stats"]["parsed_bytes"]) == (2727, 3, 0),
            "repeat scan changed the total",
        )
    require(app.json("doctor", "--json")["database"] == "ok", "integrity check failed")
    require("Week" in app.run("tui", "--once"), "one-shot output missing")
    summary = app.json("summary", "--at", "2026-05-01T01:00:00Z")
    require(all(summary[p]["total"] == 2727 for p in ["today", "week", "month"]), "calendar mismatch")
    require(
        [summary["today"][s] for s in ["cache_read", "cache_write", "reasoning"]] == [2041, 560, 5],
        "token breakdown mismatch",
    )
    sessions = app.json("sessions")
    require(len(sessions) == 2, "session count mismatch")
    print(
        "PASS  fresh ZIP, Unicode path, separate cwd, default startup, 2 files / 3 responses / 2,727 tokens"
    )
    check_mcp(app, summary, sessions[0])
    print("PASS  stdio initialize, list, seven tools, invalid arguments, read-only state, clean exit")
    verify = ("update", "verify", app.win(app.archive), "--sha256")
    before = app.state()
    require("SHA-256" in app.run(*verify, app.checksum), "package verification failed")
    require("SHA-256" in app.run(*verify, "0" * 64, ok=False), "wrong SHA-256 accepted")
    require(app.state() == before, "offline verification changed application state")
    print("PASS  offline SHA-256, manifest, PE and failure path")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path, nargs="?", default=ROOT / "dist" / (ARCHIVE + ".zip"))
    parser.add_argument("--wine", type=Path, help="Local Wine wrapper for cross-checks only")
    parser.add_argument(
        "--console", action="store_true", help="Exercise interactive startup via Windows ConPTY"
    )
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        app = Portable(Path(tmp), args.archive, args.wine)
        exercise(app)
        if args.console:
            import conpty

            conpty.exercise(app)
