"""Check live totals across local midnight or repeated appends. The system clock is never changed."""

import argparse
from contextlib import contextmanager, ExitStack
import datetime as dt
import json
import os
from pathlib import Path
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

import pyte

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "packaging/windows"))
from smoke import Portable, VERSION, mcp, require  # noqa: E402


def application(package, folder):
    if os.name == "nt":
        return Portable(folder, package, samples=False)
    home = folder / "新規 端末"
    home.mkdir()
    exe = shutil.copy2(package, home / "toktock")
    env = dict(
        PATH="/bin:/usr/bin",
        HOME=str(home),
        LANG="C.UTF-8",
        TERM="xterm-256color",
        CODEX_HOME=str(folder / "cx"),
        CLAUDE_CONFIG_DIR=str(folder / "cc"),
    )
    return SimpleNamespace(
        exe=exe, cmd=[exe], cwd=folder, env=env, version=VERSION, cfg=home / "config/config.toml"
    )


@contextmanager
def terminal(app, bridge):
    if os.name == "nt":
        from conpty import Interactive, terminal_command
        from console_events import console_helper

        with ExitStack() as cleanup:
            ui = Interactive(console_helper(app, "--relay") if bridge else terminal_command(app), cleanup)
            recorded = app.cwd / "synthetic.vt"
            consumed = 0

            def receive(delay):
                nonlocal consumed
                try:
                    piece = ui.chunks.get(timeout=delay)
                except queue.Empty:
                    piece = b""
                if not bridge or piece is None:
                    return piece
                if not recorded.is_file():
                    return b""
                with recorded.open("rb") as stream:
                    stream.seek(consumed)
                    data = stream.read()
                    consumed += len(data)
                    return data

            try:
                yield receive
            finally:
                ui.quit()
    else:
        import pexpect

        ui = pexpect.spawn("/usr/bin/env", [str(app.exe)], cwd=app.cwd, env=app.env, dimensions=(26, 92))

        def receive(delay):
            try:
                return ui.read_nonblocking(65536, timeout=delay)
            except pexpect.TIMEOUT:
                return b""

        try:
            yield receive
        finally:
            ui.send(b"q")
            ui.expect(pexpect.EOF)
            ui.close()
            require(ui.exitstatus == 0, "TUI did not exit normally")


def observe(package, folder, zone, bridge, updates):
    now = dt.datetime.now(zone)
    day = now.date() if updates else now.date() + dt.timedelta(days=1)
    midnight = dt.datetime.combine(day, dt.time(), zone).timestamp()
    if not updates:
        require(
            45 < midnight - time.time() < 1800,
            "start between 30 minutes and 45 seconds before local midnight, or use --updates-only",
        )
    print("Local clock", now.isoformat(), "target", day, zone, flush=True)
    app = application(package, folder)
    app.cfg.parent.mkdir()
    app.cfg.write_text(f'[general]\ntimezone = "{zone.key}"\n[ui]\nunits = "exact"\n', encoding="utf-8")
    (folder / "cx/sessions").mkdir(parents=True)
    logs = folder / "cc/projects/test.jsonl"
    logs.parent.mkdir(parents=True)
    events = []

    def append(when, total):
        stamp = dt.datetime.fromtimestamp(when, dt.UTC)
        identity = str(len(events))
        events.append((stamp.astimezone(zone).date(), total))
        row = dict(
            type="assistant",
            sessionId="midnight",
            requestId=identity,
            isSidechain=False,
            timestamp=stamp.isoformat(),
            message=dict(
                id=identity,
                role="assistant",
                model="midnight-demo",
                stop_reason="end_turn",
                usage=dict(
                    input_tokens=total - 1,
                    output_tokens=1,
                    cache_creation_input_tokens=0,
                    cache_read_input_tokens=0,
                ),
            ),
        )
        with logs.open("a", encoding="utf-8") as stream:
            print(json.dumps(row), file=stream)

    append(midnight - 16 * 86400, 113)
    append(midnight - 90000, 310)
    append(midnight - 3600, 12345)
    initial = logs.read_bytes()
    screen = pyte.Screen(92, 26)
    parser = pyte.ByteStream(screen)

    def values():
        lines = ["".join(screen.buffer[y][x].data for x in range(92)) for y in range(6)]
        for i, line in enumerate(lines[:-1]):
            if all(k in line.replace(" ", "") for k in ("Today", "Week", "Month")):
                return [int(x) for x in re.findall(r"[0-9]+", lines[i + 1])]
        return []

    with terminal(app, bridge) as receive, mcp(app) as ask:

        def read(end):
            chunk = receive(max(0.001, min(0.5, end - time.time())))
            require(chunk is not None, "early terminal EOF")
            parser.feed(chunk)

        def verify(index, date):
            starts = [date, date - dt.timedelta(days=date.weekday()), date.replace(day=1)]
            expected = [sum(v for d, v in events if start <= d <= date) for start in starts]
            end = time.time() + 35
            while time.time() < end and values() != expected:
                read(end)
            observed = time.time() - midnight
            require(values() == expected, f"display {values()} expected {expected}")
            summary = json.loads(
                subprocess.check_output([*app.cmd, "summary"], env=app.env, cwd=app.cwd, timeout=15)
            )
            for i, period in enumerate(("today", "week", "month")):
                args = dict(name="get_usage_summary", arguments=dict(period=period))
                data = ask("tools/call", args, 10 + 3 * index + i)["structuredContent"]
                require(data["timezone"] == zone.key, "wrong server zone")
                require(
                    data["totals"] == summary[period] and summary[period]["total"] == expected[i],
                    "totals disagree",
                )
            print(
                f"PASS TUI, CLI and MCP {date} {expected} observed {observed:+.3f}s from midnight", flush=True
            )

        verify(0, now.date())
        if not updates:
            require(time.time() < midnight, "missed the first observation")
            while time.time() < midnight:
                read(midnight)
            verify(1, day)
            require(initial == logs.read_bytes(), "log changed before the day rolled over")
        for n in range(1, (updates or 1) + 1):
            append(time.time(), 67890 if n == 1 else n * 25 + 87)
            verify(n + 1, dt.datetime.now(zone).date())


if __name__ == "__main__":
    options = argparse.ArgumentParser(description=__doc__)
    options.add_argument("package", type=Path, help="Linux executable or Windows distribution ZIP")
    options.add_argument("--timezone", required=True, help="IANA zone name")
    options.add_argument(
        "--updates-only", type=int, metavar="N", help="append N times without waiting for midnight"
    )
    options.add_argument("--console-bridge", action="store_true", help="Use explicit handles under Wine")
    args = options.parse_args()
    if args.console_bridge and os.name != "nt":
        options.error("--console-bridge needs Windows Python")
    if args.updates_only is not None and args.updates_only < 1:
        options.error("--updates-only needs a positive number")
    try:
        zone = ZoneInfo(args.timezone)
    except (ValueError, ZoneInfoNotFoundError):
        options.error("check the IANA time zone name and install tzdata if needed")
    with tempfile.TemporaryDirectory() as tmp:
        observe(args.package.resolve(), Path(tmp), zone, args.console_bridge, args.updates_only)
