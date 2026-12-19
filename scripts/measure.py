"""Measure shipped paths on Linux. No provider accounts or recorded conversations are used."""

import argparse
from contextlib import contextmanager
from types import SimpleNamespace
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import select
import shutil
import statistics
import subprocess
import tempfile
import time

import pexpect
import psutil

from first_import import interrupt_and_resume
from bench_data import populate, repeated_usage, usage


def emit(name, **data):
    print(json.dumps(dict(measurement=name, **data), sort_keys=True), flush=True)


def stats(seq):
    return dict(median=statistics.median(seq), low=min(seq), high=max(seq), n=len(seq))


def make_fixture(root, n, kib=0):
    projects = root / "cc" / "projects"
    codex = root / "cx" / "sessions"
    for p in (projects, codex):
        p.mkdir(parents=True)
    env = dict(
        os.environ,
        CLAUDE_CONFIG_DIR=str(projects.parent),
        CODEX_HOME=str(codex.parent),
        TERM="xterm-256color",
        COLORTERM="truecolor",
    )
    env.pop("NO_COLOR", None)
    return env, populate(projects, n, kib)


def invoke(exe, root, env, *command):
    data = subprocess.check_output([exe, "--home", root, *command], env=env, cwd=root, timeout=60)
    return json.loads(data)


def collect(exe, root, env, files, events, expected_bytes):
    start = time.perf_counter_ns()
    with subprocess.Popen(
        [exe, "--home", root, "scan", "--json"], env=env, cwd=root, stdout=subprocess.PIPE
    ) as child:
        # Linux wait4 high-water RSS may include Python between fork and exec.
        # Read the high-water mark of this exec image through procfs instead.
        peak_kib = 0
        proc_status = Path(f"/proc/{child.pid}/status")
        while not select.select([child.stdout], [], [], 0.003)[0]:
            record = proc_status.read_text(encoding="utf-8")
            value = next((ln.split()[1] for ln in record.splitlines() if ln.startswith("VmHWM:")), 0)
            peak_kib = max(peak_kib, int(value))
        data = child.stdout.read()
        _, status, usage_stats = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
        elapsed = (time.perf_counter_ns() - start) / 1e6
        assert child.returncode == 0
    response = json.loads(data)
    values = response["stats"]
    assert not any(values[k] for k in ("read_errors", "permission_errors", "unstable_files"))
    assert response["files"] == files and response["events"] == events
    assert response["total_tokens"] == events * 100
    assert values["parsed_bytes"] == expected_bytes, (values, expected_bytes)
    return dict(
        ms=elapsed,
        peak_kib=peak_kib or None,
        cpu_s=usage_stats.ru_utime + usage_stats.ru_stime,
        events=response["events"],
        held=response["ambiguous_records"],
        parsed=expected_bytes,
        verified=values["verified_bytes"],
        updated=values["updated_files"],
        unchanged=values["unchanged_files"],
    )


def volume(exe, repeats):
    for iteration in range(repeats):
        for size in [16, 320] if iteration % 2 == 0 else [320, 16]:
            with tempfile.TemporaryDirectory() as name:
                root = Path(name)
                env, count = make_fixture(root, 1000, size)
                initial = collect(exe, root, env, 1000, 10000, count)
                same = collect(exe, root, env, 1000, 10000, 0)
                assert same["updated"] == 0 and same["unchanged"] == 1000
                row = usage(0, 10)
                with (root / "cc/projects/s0.jsonl").open("ab") as f:
                    f.write(row)
                one = collect(exe, root, env, 1000, 10001, len(row))
                assert one["updated"] == 1 and one["unchanged"] == 999 and one["verified"] > 0
                emit("volume", iteration=iteration, kib_per_file=size, initial=initial, same=same, one=one)


def profile(exe):
    with tempfile.TemporaryDirectory() as name:
        root = Path(name)
        env, size = make_fixture(root, 1000, 320)
        for expected in (size, 0):
            table = root / "syscalls.txt"
            command = ["strace", "-fc", "-o", table, exe, "--home", root, "scan", "--json"]
            data = json.loads(subprocess.check_output(command, cwd=root, env=env, timeout=240))
            assert data["events"] == 10000 and data["total_tokens"] == 1000000
            assert data["stats"]["parsed_bytes"] == expected
            emit("profile", parsed=expected, syscalls=table.read_text().splitlines())


def mixed(exe, baseline, repeats, responses):
    """Time one added response in a long session with identical counts and no modern endpoints."""
    versions = [("current", exe)]
    if baseline:
        versions.append(("baseline", baseline.resolve()))
    for trial in range(repeats):
        for label, binary in versions if trial % 2 == 0 else reversed(versions):
            with tempfile.TemporaryDirectory() as name:
                root = Path(name)
                env, _ = make_fixture(root, 0)
                log = root / "cx/sessions/mixed.jsonl"
                with log.open("wb") as stream:
                    for i in range(responses):
                        stream.write(repeated_usage(i))
                size = log.stat().st_size
                initial = collect(binary, root, env, 1, responses, size)
                extra = repeated_usage(responses)
                with log.open("ab") as stream:
                    stream.write(extra)
                one = collect(binary, root, env, 1, responses + 1, len(extra))
                assert one["verified"] == size
                assert initial["held"] == responses and one["held"] == responses + 1
                emit("mixed", iteration=trial, version=label, initial=initial, one=one)


def launch(exe, root, env, args):
    # pexpect splits its first argument as a command line when the argument list is empty.
    proc = pexpect.spawn(
        str(exe) if args else f'"{exe}"',
        args,
        env=env,
        cwd=str(root),
        dimensions=(24, 84),
        encoding="utf-8",
        timeout=10,
    )
    proc.delaybeforesend = None
    return proc


def start_tui(exe, root, env):
    begin = time.perf_counter_ns()
    proc = launch(exe, root, env, ["--home", str(root)])
    proc.expect_exact("bench-model")
    assert "100K" in proc.before, "Incorrect initial totals"
    proc.expect_exact("\x1b[?25l")
    elapsed = (time.perf_counter_ns() - begin) / 1e6
    return proc, elapsed


def stop_tui(proc):
    proc.send("q")
    proc.expect(pexpect.EOF)
    proc.close()
    assert proc.exitstatus == 0


def busy(exe, repeats):
    """Open settings during the first import, exit early, and resume with no arguments."""

    def wait_for_label(proc, label):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            proc.expect_exact("\x1b[?25l", timeout=max(0.01, deadline - time.monotonic()))
            if label in re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", proc.before):
                return
        raise TimeoutError(f"missing screen label {label}")

    for trial in range(repeats):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            env, size = make_fixture(root, 1000, 320)
            installed = root / "検査用 x64" / "toktock"
            installed.parent.mkdir()
            shutil.copy2(exe, installed)
            db = installed.parent / "data/usage.sqlite3"

            def status():
                raw = subprocess.check_output([installed, "doctor", "--json"], cwd=root, env=env, timeout=10)
                return json.loads(raw)["collection"]

            @contextmanager
            def open_ui():
                started = time.perf_counter()
                with launch(installed, root, env, []) as proc:
                    yield SimpleNamespace(
                        started=started,
                        send=proc.send,
                        expect=lambda label: wait_for_label(proc, label),
                        quit=lambda: stop_tui(proc),
                    )

            report = interrupt_and_resume(open_ui, db, status)
            assert not (root / "data").exists() and not (root / "config").exists()
            emit("busy", trial=trial, bytes=size, **report)


def interactive(exe, repeats):
    with tempfile.TemporaryDirectory() as name:
        root = Path(name)
        env, size = make_fixture(root, 100)
        collect(exe, root, env, 100, 1000, size)
        startup, switch = [], []
        for i in range(repeats):
            proc, ms = start_tui(exe, root, env)
            startup.append(ms)
            for key, response in [
                ("1", "Asia/Tokyo"),
                ("2", "Daily"),
                ("d", "Collection status"),
                ("?", "Tab"),
            ]:
                start = time.perf_counter_ns()
                proc.send(key)
                proc.expect_exact(response)
                proc.expect_exact("\x1b[?25l")
                switch.append((time.perf_counter_ns() - start) / 1e6)
            stop_tui(proc)
        emit(
            "interactive",
            startup_ms=stats(startup),
            switch_ms=stats(switch),
            raw_startup=startup,
            raw_switch=switch,
        )


def soak(exe, duration, interval, append):
    with tempfile.TemporaryDirectory() as name:
        root = Path(name)
        env, size = make_fixture(root, 100)
        collect(exe, root, env, 100, 1000, size)
        proc, initial = start_tui(exe, root, env)
        app = psutil.Process(proc.pid)

        def cpu():
            t = app.cpu_times()
            return t.user + t.system

        def memory():
            return app.memory_info().rss // 1024

        began = time.monotonic()
        baseline = cpu()
        peak = first = memory()
        sampled = 0
        added = 0
        next_write = append
        previous_scan = None
        scans = 0
        emit(
            "soak-start", pid=proc.pid, initial_ms=initial, rss_kib=first, seconds=duration, interval=interval
        )
        try:
            while sampled < duration:
                limit = began + min(sampled + interval, duration)
                while time.monotonic() < limit:
                    try:
                        proc.read_nonblocking(65536, timeout=max(0, limit - time.monotonic()))
                    except pexpect.TIMEOUT:
                        break
                elapsed = time.monotonic() - began
                sampled = min(sampled + interval, duration)
                rss = memory()
                peak = max(peak, rss)
                status = invoke(exe, root, env, "doctor", "--json")["collection"]
                assert status["events"] == 1000 + added
                assert status["total_tokens"] == (1000 + added) * 100
                if previous_scan != status["last_scan_utc"]:
                    scans += 1
                    previous_scan = status["last_scan_utc"]
                lag = (
                    dt.datetime.now(dt.timezone.utc) - dt.datetime.fromisoformat(status["last_success_utc"])
                ).total_seconds()
                assert lag < 45, lag
                emit(
                    "sample",
                    elapsed=elapsed,
                    cpu_seconds=cpu() - baseline,
                    rss_kib=rss,
                    events=status["events"],
                    threads=app.num_threads(),
                    fds=app.num_fds(),
                    scan_lag=lag,
                )
                if append and elapsed >= next_write and duration - elapsed > 25:
                    with (root / "cc/projects/s0.jsonl").open("ab") as f:
                        f.write(usage(0, 10 + added))
                    added += 1
                    next_write += append
            emit(
                "soak",
                seconds=elapsed,
                cpu_pct=100 * (cpu() - baseline) / elapsed,
                first_kib=first,
                peak_kib=peak,
                last_kib=memory(),
                appends=added,
                scans_observed=scans,
                errors=0,
            )
        finally:
            stop_tui(proc)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("mode", choices=["volume", "interactive", "soak", "mixed", "profile", "busy"])
    parser.add_argument("--baseline", type=Path, help="optional reference executable for mixed")
    parser.add_argument("--responses", type=int, default=5000)
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--seconds", type=int, default=10800)
    parser.add_argument("--interval", type=int, default=15)
    parser.add_argument("--append", type=int, default=300)
    args = parser.parse_args()
    if not __debug__ or platform.system() != "Linux":
        parser.error("run on Linux with assertions enabled")
    if min(args.repeats, args.seconds, args.interval, args.responses) < 1 or args.append < 0:
        parser.error("use positive counts and a nonnegative append interval")
    if args.baseline and args.mode != "mixed":
        parser.error("--baseline requires mixed")
    executable = args.exe.resolve()
    emit(
        "host",
        date_utc=dt.datetime.now(dt.timezone.utc).isoformat(),
        kernel=platform.release(),
        logical_cpus=len(os.sched_getaffinity(0)),
        load=os.getloadavg(),
        sha256=hashlib.sha256(executable.read_bytes()).hexdigest(),
        baseline_sha256=hashlib.sha256(args.baseline.read_bytes()).hexdigest() if args.baseline else None,
    )
    if args.mode == "soak":
        soak(executable, args.seconds, args.interval, args.append)
    elif args.mode == "interactive":
        interactive(executable, args.repeats)
    elif args.mode == "busy":
        busy(executable, args.repeats)
    elif args.mode == "mixed":
        mixed(executable, args.baseline, args.repeats, args.responses)
    elif args.mode == "profile":
        profile(executable)
    else:
        volume(executable, args.repeats)
