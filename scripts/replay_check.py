"""Check standalone collection against generated response totals with reproducible seeds."""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import random
import shutil
import subprocess
import tempfile


def encode(kind, at, **fields):
    return (json.dumps(dict(type=kind, timestamp=at, **fields)) + "\n").encode()


def generate(seed, sessions, turns):
    rnd = random.Random(seed)
    files = {}
    totals = [Counter(), Counter()]
    for source in ("codex", "claude_code"):
        for n in range(sessions):
            session = f"{source}-{n}"
            filename = ("cx/sessions" if source == "codex" else "cc/projects") + f"/{n}.jsonl"
            stream = files[filename] = [bytearray(), bytearray()]
            running = Counter()
            if source == "codex":
                stream[0] += encode(
                    "session_meta", "2026-05-01T00:00:00Z", payload=dict(id=session, source="cli")
                )
            for turn in range(turns):
                half = int(turn >= turns // 2)
                part = stream[half]
                at = f"2026-05-01T00:{turn // 60:02}:{turn % 60:02}Z"
                reply = f"{session}-{turn}"
                name = rnd.choice(["model-a", "model-b", "model-c"])
                raw, read, write, output = [rnd.randint(1, 120) for _ in range(4)]
                reasoning = rnd.randint(0, output) if source == "codex" else 0
                total = raw + read + write + output
                totals[half].update(
                    input_uncached=raw,
                    cache_read=read,
                    cache_write=write,
                    output=output,
                    reasoning=reasoning,
                    total=total,
                    events=1,
                )
                if source == "codex":
                    counts = dict(
                        input_tokens=raw + read + write,
                        cached_input_tokens=read,
                        cache_write_input_tokens=write,
                        output_tokens=output,
                        reasoning_output_tokens=reasoning,
                        total_tokens=total,
                    )
                    running.update(counts)
                    answer = dict(thread_id=session, response_id=reply, model=name, usage=counts)
                    if rnd.randrange(3):
                        answer["thread_token_usage"] = dict(running)
                    record = encode("token_usage_record", at, payload=answer)
                    info = dict(total_token_usage=dict(running))
                    if rnd.randrange(2):
                        info["last_token_usage"] = counts
                    legacy = encode("event_msg", at, payload=dict(type="token_count", model=name, info=info))
                    responses = [legacy] * rnd.randint(1, 2) + [record] * rnd.randint(0, 2)
                    rnd.shuffle(responses)
                    part.extend(b"".join(responses))
                else:
                    counts = dict(
                        input_tokens=raw,
                        output_tokens=output,
                        cache_read_input_tokens=read,
                        cache_creation_input_tokens=write,
                    )
                    envelope = dict(sessionId=session, requestId=f"req-{reply}", isSidechain=False)
                    final = dict(id=reply, model=name, usage=counts, stop_reason="end_turn")
                    draft = dict(model=name, usage=dict(counts, output_tokens=output + 10))
                    if rnd.randrange(2):
                        draft["id"] = reply
                    part += encode("assistant", at, **envelope, message=draft)
                    part += encode("assistant", at, **envelope, message=final) * rnd.randint(1, 3)
                if rnd.randrange(6) == 0:
                    part += b"invalid-json\n"
                part += encode(
                    "user" if source == "claude_code" else "response_item",
                    at,
                    content="sentinel-do-not-store",
                )
    return files, totals


def trial(exe, seed, sessions, turns):
    files, (first, later) = generate(seed, sessions, turns)
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        env = dict(os.environ, CODEX_HOME=str(root / "cx"), CLAUDE_CONFIG_DIR=str(root / "cc"))

        def cli(*args):
            payload = subprocess.check_output([exe, "--home", root, *args], cwd=root, env=env, timeout=90)
            assert b"sentinel-do-not-store" not in payload
            return json.loads(payload)

        def verify(phase, flags=()):
            scan = cli("scan", "--json", *flags)
            summary = cli("summary", "--at", "2026-05-01T12:00:00+09:00")
            for period in ("today", "week", "month"):
                got = summary[period]
                assert all(got[key] == value for key, value in phase.items()), (seed, period, got, phase)
            assert scan["total_tokens"] == phase["total"] and scan["events"] == phase["events"]
            assert sum(r["total"] for r in summary["week_by_provider"]) == phase["total"]
            return scan

        for name, (prefix, tail) in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(prefix + tail[:8])
        assert verify(first)["pending_files"] == len(files)
        for name, (_, tail) in files.items():
            with (root / name).open("ab") as f:
                f.write(tail[8:])
        expected = first + later
        assert verify(expected)["pending_files"] == 0
        assert verify(expected)["stats"]["parsed_bytes"] == 0
        for name in files:
            path = root / name
            shutil.copyfile(path, path.with_suffix(".copy.jsonl"))
        assert verify(expected)["files"] == 2 * len(files)
        for name in files:
            (root / name).unlink()
        assert verify(expected)["stats"]["removed_files"] == len(files)
        verify(expected, ["--verify"])
        sessions_out = cli("sessions", "--limit", "100")
        assert len(sessions_out) == sessions * 2
        assert sum(row["totals"]["total"] for row in sessions_out) == expected["total"]
        for path in (root / "data").glob("usage.sqlite3*"):
            assert b"sentinel-do-not-store" not in path.read_bytes()
        print("PASS", seed, expected["events"], "responses", expected["total"], "tokens", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("--seeds", type=int, default=8)
    args = parser.parse_args()
    if not __debug__ or args.seeds < 1:
        parser.error("enable assertions and provide at least one seed")
    for i in range(args.seeds):
        trial(args.exe.resolve(), 20261219 + i, 8, 30)
