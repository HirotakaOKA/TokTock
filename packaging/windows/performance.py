"""Measure the extracted executable on Windows x64, using Python, pyte and the Win32 API."""

import argparse
from contextlib import ExitStack, contextmanager
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import statistics
import sys
import tempfile
import time

from build import ARCHIVE, ROOT, sha
from conpty import terminal_command, Interactive, api, check, close, wait
from console_events import console_helper
from smoke import Portable, require

sys.path.insert(0, str(ROOT / "scripts"))
from bench_data import populate, usage  # noqa: E402
from first_import import interrupt_and_resume  # noqa: E402


class MemoryCounters(c.Structure):
    _fields_ = [
        ("cb", w.DWORD),
        ("faults", w.DWORD),
        ("high", c.c_size_t),
        ("current", c.c_size_t),
        ("other", c.c_size_t * 6),
    ]


memory_info = api("K32GetProcessMemoryInfo", w.BOOL, w.HANDLE, w.LPVOID, w.DWORD)
process_times = api("GetProcessTimes", w.BOOL, w.HANDLE, w.LPVOID, w.LPVOID, w.LPVOID, w.LPVOID)


def sample(process):
    require(wait(process, 0) == 258, "TUI closed during measurement")
    counters = MemoryCounters(cb=c.sizeof(MemoryCounters))
    check(memory_info(process, c.byref(counters), counters.cb))
    times = [c.c_uint64() for _ in range(4)]
    check(process_times(process, *(c.byref(t) for t in times)))
    return (times[2].value + times[3].value) / 10_000_000, counters.current / 1024


def distribution(series):
    return {"count": len(series), "median": statistics.median(series), "min": min(series), "max": max(series)}


def idle(handle, duration, interval):
    start = time.perf_counter()
    baseline, initial = sample(handle)
    memory = [initial]
    while (remaining := duration - (time.perf_counter() - start)) > 0:
        time.sleep(min(interval, remaining))
        cpu, rss = sample(handle)
        memory.append(rss)
    elapsed = time.perf_counter() - start
    return dict(
        seconds=elapsed,
        one_core_cpu_pct=100 * (cpu - baseline) / elapsed,
        working_set_kib=distribution(memory),
        first_kib=initial,
        last_kib=memory[-1],
    )


def trial(app, count, seconds, interval, bridge, settle_ms):
    startup = []
    switches = []
    by_key = {}
    command = console_helper(app) if bridge else terminal_command(app)
    for attempt in range(count):
        with ExitStack() as cleanup:
            ui = Interactive(command, cleanup)
            ui.expect("bench-model")
            startup.append((time.perf_counter() - ui.started) * 1000)
            if settle_ms:
                time.sleep(settle_ms / 1000)
            for key, marker in [
                ("1", "[1Overview]"),
                ("2", "[2Trend]"),
                ("d", "Collection status"),
                ("?", "Keyboard shortcuts"),
            ]:
                start = time.perf_counter()
                ui.send(key)
                ui.expect(marker)
                switches.append((time.perf_counter() - start) * 1000)
                by_key.setdefault(key, []).append(switches[-1])
            if attempt == count - 1:
                ui.send("\x1b")
                ui.expect("Enter Details")
                handle = ui.process.process
                if bridge:
                    # Measure the child TUI only. The extra interpreter is excluded from idle counters.
                    pid = int((app.cwd / "tui.pid").read_text(encoding="ascii"))
                    open_process = api("OpenProcess", w.HANDLE, w.DWORD, w.BOOL, w.DWORD)
                    handle = open_process(0x100000 | 0x0400 | 0x0010, False, pid)
                    check(handle)
                    cleanup.callback(close, handle)
                quiet = idle(handle, seconds, interval)
            ui.quit()
    return dict(
        console_bridge=bridge,
        startup_ms=distribution(startup),
        switches_ms=distribution(switches),
        by_key_ms={k: distribution(v) for k, v in by_key.items()},
        settle_ms=settle_ms,
        over_100ms=sum(value > 100 for value in switches),
        samples_by_key_ms=by_key,
        idle=quiet,
    )


def first_import(archive, bridge):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        app = Portable(root, archive, samples=False)
        (root / "cx/sessions").mkdir(parents=True)
        projects = root / "cc/projects"
        projects.mkdir(parents=True)
        size = populate(projects, 1000, 320)
        command = console_helper(app) if bridge else terminal_command(app)

        @contextmanager
        def open_ui():
            with ExitStack() as cleanup:
                yield Interactive(command, cleanup)

        report = interrupt_and_resume(open_ui, app.db, lambda: app.json("doctor", "--json")["collection"])
        require(
            not (app.cwd / "data").exists() and not (app.cwd / "config").exists(), "used working directory"
        )
        print(json.dumps(dict(measurement="busy", bytes=size, console_bridge=bridge, **report)))


def measure(archive, repeats, seconds, interval, bridge, settle_ms):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        app = Portable(root, archive, samples=False)
        app.env["COLORTERM"] = "truecolor"
        (root / "cx/sessions").mkdir(parents=True)
        projects = root / "cc/projects"
        projects.mkdir(parents=True)
        size = populate(projects, 100)
        result = app.json("scan", "--json")
        require(result["events"] == 1000 and result["total_tokens"] == 100000, "incorrect initial usage")
        report = trial(app, repeats, seconds, interval, bridge, settle_ms)
        after = app.json("doctor", "--json")["collection"]
        require(after["events"] == 1000 and after["total_tokens"] == 100000, "idle totals changed")
        if seconds >= 35:
            require(after["last_scan_utc"] != result["last_scan_utc"], "no inventory refresh observed")
        row = usage(0, 10)
        with (projects / "s0.jsonl").open("ab") as f:
            f.write(row)
        end = app.json("scan", "--json")
        require(
            end["total_tokens"] == 100100
            and end["stats"]["parsed_bytes"] == len(row)
            and end["stats"]["unchanged_files"] == 99,
            "incremental collection failed",
        )
        print(
            json.dumps(
                dict(
                    sha256=sha(app.exe.read_bytes()),
                    os_build=sys.getwindowsversion().build,
                    sessions=100,
                    events=1000,
                    bytes=size,
                    **report,
                ),
                sort_keys=True,
            )
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path, nargs="?", default=ROOT / "dist" / (ARCHIVE + ".zip"))
    parser.add_argument("--repeats", type=int, default=11)
    parser.add_argument(
        "--busy",
        action="store_true",
        help="Interrupt and resume the first import instead of measuring idle load",
    )
    parser.add_argument("--seconds", type=int, default=900)
    parser.add_argument("--interval", type=int, default=15)
    parser.add_argument(
        "--settle-ms", type=int, default=0, help="Delay before the first key after observing the model name"
    )
    parser.add_argument(
        "--console-bridge",
        action="store_true",
        help="Start via a second Python process with explicit console handles (Wine)",
    )
    args = parser.parse_args()
    if min(args.repeats, args.seconds, args.interval) <= 0:
        parser.error("measurement counts must be positive")
    if args.settle_ms < 0:
        parser.error("settle-ms must not be negative")
    if args.busy:
        for _ in range(args.repeats):
            first_import(args.archive, args.console_bridge)
    else:
        measure(args.archive, args.repeats, args.seconds, args.interval, args.console_bridge, args.settle_ms)
