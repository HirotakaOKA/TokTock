"""Drive the Linux executable through a real PTY in a disposable offline environment."""

import argparse
import json
from contextlib import contextmanager
from pathlib import Path
import re
import shutil
import sqlite3
import tempfile
import time
import tomllib

import psutil

from quota_check import command, configure, count, mode, prepare, safe
from terminal_check import Console, fixture


@contextmanager
def session(exe, stub, scenario, extra="", width=84, height=24, seconds=300, mono=False,
            broken_index=False, wrapper=False):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        app = prepare(root, exe, stub)
        logs = root / "synthetic"
        fixture(logs)
        shutil.copy(logs / "cx/sessions/demo.jsonl", root / "cx/sessions/demo.jsonl")
        shutil.copytree(logs / "cc", root / "cc")
        if mono:
            app.env["NO_COLOR"] = "1"
        mode(app, scenario)
        if scenario != "disabled":
            configure(app, seconds, extra)
        if broken_index:
            app.db.parent.mkdir(exist_ok=True)
            app.db.write_bytes(b"damaged test index")
        if wrapper:
            launcher = Path(app.env["PATH"]) / "codex"
            launcher.rename(launcher.with_suffix(".app"))
            launcher.write_text('#!/bin/sh\n"$0.app" "$@"\nexit $?\n', encoding="ascii")
            launcher.chmod(0o700)
        ui = Console(exe, app.home, app.env, width=width, height=height)
        try:
            yield app, ui
        finally:
            ui.close()


def wait_count(ui, app, expected, seconds=4):
    end = time.monotonic() + seconds
    while count(app) < expected and time.monotonic() < end:
        ui.observe(0.05)
    assert count(app) == expected, (count(app), expected)


def select(ui, name):
    for _ in range(43):
        if f"> {name} " in ui.contents():
            return
        ui.key("\t")
    raise AssertionError(f"setting not found: {name}")


def exercise(exe, stub):
    with session(exe, stub, "healthy") as (app, ui):
        ui.wait("demo-large")
        body = ui.wait("68%")
        # The local month can start anywhere in the synthetic twelve-day series.
        month = body.splitlines()[2].split()[-2]
        assert month.endswith("K")
        assert "█" * 17 + "░" * 8 in body.splitlines()[0]
        assert "Reset" not in body and "5h" not in body and "23%" not in body
        assert all(t in body for t in ["Today", "Week", "Month", "19.74K", "demo-large"])
        assert "Overview" not in ui.key("\x1b[<35;1;12M")
        body = ui.key("\x1b[<35;4;1M", "Overview")
        assert all(t in body for t in ["7d", "5h", "23%", "Reset", "Read ", "in 2d", "Asia/Tokyo"])
        ui.key(" ", "Pinned")
        ui.observe(1.3)
        assert re.findall(r"in [0-9:]{8}", body) != re.findall(r"in [0-9:]{8}", ui.contents())
        assert count(app) == 1
        mode(app, "full")
        col = body.splitlines()[0].index("Refresh") + 1
        ui.key(f"\x1b[<0;{col};1M", "100%!!")
        mode(app, "weekly")
        body = ui.key("l", "68%")
        assert "5h" not in body and "23%" not in body
        mode(app, "expired")
        body = ui.key("l", "STALE")
        assert "68%" in body and "due" in body
        assert "STALE" in ui.key("\x1b", "Enter Details")
        mode(app, "zero")
        body = ui.key("l", "0% used")
        assert "░" * 25 in body.splitlines()[0] and "STALE" not in body
        mode(app, "healthy")
        ui.key("l", "68%")
        for w, h in [(76, 5), (47, 5), (35, 4), (30, 8), (19, 8), (12, 5)]:
            ui.resize(w, h)
            ui.observe(0.25)
            rendered = ui.contents()
            assert "68%" in rendered and "Reset" not in rendered and "5h" not in rendered, rendered
            assert "19.74K" in rendered and month in rendered, rendered
            safe(rendered)
        assert count(app, "start") == 1 and count(app) == 6
        print("PASS 68% = 17/25, keyboard/mouse, countdown without RPC, stale/reset, compact 12..76")
    with session(exe, stub, "notify", mono=True, extra='[ui]\nborder="ascii"\nanimate_logo=false') as (app, ui):
        ui.wait("68%")
        body = ui.wait("74%", timeout=8)
        assert "74%!" in body and "99%" not in body and "STALE" not in body
        assert body.isascii() and "#" * 19 + "." * 6 in body.splitlines()[0]
        expanded = ui.key(" ", "Pinned")
        assert "23%" in expanded and "99%" not in expanded and expanded.isascii()
        assert count(app) == 2 and count(app, "start") == 1
        print("PASS 64 sparse notifications coalesced into one full read, ASCII and NO_COLOR")
    with session(exe, stub, "imminent", mono=True) as (app, ui):
        ui.wait("68%")
        before = ui.key(" ", "Pinned")
        assert "STALE" not in before and "due" not in before
        after = ui.wait("due", timeout=6)
        assert "STALE" in after and "68%" in after and count(app) == 1
        ui.key("\x1b[O")
        ui.events.clear()
        ui.observe(1.35)
        assert not ui.events and count(app) == 1
        ui.key("\x1b[I", "Pinned")
        compact = ui.key("\x1b", "STALE")
        assert "68%" in compact and count(app) == 1
        mode(app, "zero")
        compact = ui.key("L", "0% used")
        assert "STALE" not in compact and count(app) == 2
        print("PASS crossed a live reset at 68%, no focus-loss output, 0% only after the next read")
    with session(exe, stub, "disabled") as (app, ui):
        ui.wait("OFF")
        assert not app.calls.exists()
        ui.key("4", "Time zone")
        select(ui, "Codex limits")
        ui.key(" ")
        for label, value in [("Quota refresh (s)", "30"), ("Quota history (d)", "7"),
                             ("Quota warning (%)", "60"), ("Quota critical (%)", "66")]:
            select(ui, label)
            ui.key("\r\x15" + value + "\r")
        ui.key("s", "68%!!")
        q = tomllib.loads(app.cfg.read_text(encoding="utf-8"))["quota"]
        assert q == dict(enabled=True, history_days=7, refresh_interval_seconds=30,
                         warning_percent=60, critical_percent=66)
        mode(app, "slow")
        ui.child.send("l" * 25)
        ui.wait("71%", timeout=4)
        ui.observe(1.1)
        assert count(app) == 2, count(app)
        ui.key("4", "Time zone")
        select(ui, "Codex limits")
        ui.key(" ")
        ui.key("s", "OFF")
        ui.observe(0.5)
        assert count(app, "exit") == 1
        assert not psutil.Process(ui.child.pid).children()
        print("PASS live enable/configure/disable, threshold symbols, 25 requests coalesced and child released")
    with session(exe, stub, "healthy") as (app, ui):
        ui.wait("68%")
        mode(app, "other")
        (app.mode.parent / "config.toml").write_text("# simulated profile change\n", encoding="ascii")
        ui.wait("32%", timeout=4)
        assert "68%" not in ui.contents() and count(app, "start") == 2
        mode(app, "crash")
        ui.key("l", "UNKNOWN")
        mode(app, "healthy")
        ui.wait("68%", timeout=8)
        assert count(app, "start") == 3
        mode(app, "hang")
        ui.child.send("l")
        wait_count(ui, app, 5)
        began = time.monotonic()
        ui.key("?", "Keyboard shortcuts")
        latency = time.monotonic() - began
        assert latency < 1.5
        # A second process may check its identity but cannot start a parallel usage read.
        cache = json.loads(command(app, "quota", "--refresh"))
        assert count(app) == 5 and "in progress" in cache["message"]
        assert cache["status"] == "stale" and cache["weekly"]["used_percent"] == 68
        ui.key(" ", "Pinned")
        mode(app, "healthy")
        ui.key("d", "Collection status")
        ui.wait("timed out", timeout=10)
        ui.key("\x1b", "UNKNOWN")
        ui.wait("68%", timeout=8)
        assert count(app, "start") == 5
        mode(app, "hang")
        ui.child.send("l")
        wait_count(ui, app, 7)
        child = psutil.Process(ui.child.pid).children()[0]
        began = time.monotonic()
    assert time.monotonic() - began < 1.8 and not child.is_running()
    print(f"PASS profile change, crash/timeout recovery, help while hung {latency*1000:.1f} ms, exit mid-read")

    with session(exe, stub, "healthy", broken_index=True) as (app, ui):
        ui.wait("Cannot read usage")
        ui.wait("68%")
        body = ui.key(" ", "Reset")
        assert "Cannot read usage" in body and "68%" in body and "23%" in body
        assert app.db.read_bytes() == b"damaged test index" and count(app) == 1
    with session(exe, stub, "hang", wrapper=True) as (app, ui):
        wait_count(ui, app, 1)
        tree = psutil.Process(ui.child.pid).children(recursive=True)
        assert len(tree) == 2
        began = time.monotonic()
    assert time.monotonic() - began < 1.8
    assert not any(p.is_running() and p.status() != psutil.STATUS_ZOMBIE for p in tree)
    print("PASS one usage read per home, independent token index and hung launcher shutdown")


def palette(exe, stub):
    from visual_check import contrast
    for theme, depth, border, mono in [
        ("dark", "truecolor", "rounded", False), ("light", "truecolor", "rounded", False),
        ("dark", "256", "rounded", False), ("light", "256", "rounded", False),
        ("dark", "truecolor", "ascii", True),
    ]:
        extra = f'[ui]\ntheme="{theme}"\ncolor="{depth}"\nborder="{border}"\nanimate_logo=false'
        with session(exe, stub, "healthy", extra, 76, 5, mono=mono) as (app, ui):
            colors = set()
            ratios = []
            ui.wait("demo-large")
            for scenario, label in [("healthy", "68%"), ("notify", "74%!"), ("full", "100%!!")]:
                if scenario != "healthy":
                    mode(app, scenario)
                    ui.child.send("l")
                top = ui.wait(label).splitlines()[0]
                x = top.index(label)
                assert top[x:].split()[0] == label and "5h" not in top and "STALE" not in top
                cell = ui.screen.buffer[0][x]
                colors.add(cell.fg)
                if mono:
                    assert cell.fg == cell.bg == "default" and top.isascii()
                else:
                    ratios.append(contrast(cell.fg, cell.bg))
            assert len(colors) == (1 if mono else 3)
            assert not ratios or min(ratios) >= 4.5, ratios
            mode(app, "expired")
            ui.key("l", "STALE")
            for width in [47, 35, 19, 12, 76]:
                ui.resize(width, 5)
                ui.observe(.25)
                top = ui.contents().splitlines()[0]
                assert "68%" in top and "STALE" in top, (width, top)
            mode(app, "unknown")
            top = ui.key("l", "UNKNOWN").splitlines()[0]
            assert "--" in top and "%" not in top and "█" not in top and "#" not in top
            assert count(app) == 5
            print("PASS quota", theme, depth, border, "minimum numeric contrast",
                  round(min(ratios), 2) if ratios else "monochrome")


def reconnect(exe, stub, cycles):
    """Terminate only the temporary fixture, switching accounts while the UI stays open."""
    with session(exe, stub, "healthy", extra="[ui]\nanimate_logo=false\n", width=76, height=5) as (app, ui):
        ui.wait("68%")
        ui.observe(0.3)
        parent = psutil.Process(ui.child.pid)
        baseline = parent.num_fds(), parent.num_threads(), parent.memory_info().rss
        elapsed = []
        for i in range(cycles):
            child, = parent.children()
            assert Path(child.exe()) == Path(app.env["PATH"]) / "codex"
            before, expected, scenario = ("68%", "32%", "other") if i % 2 == 0 else ("32%", "68%", "healthy")
            assert before in ui.contents().splitlines()[0]
            mode(app, scenario)
            started = time.monotonic()
            child.terminate()
            top = ui.wait("UNKNOWN", timeout=2).splitlines()[0]
            assert "68%" not in top and "32%" not in top and not parent.children()
            ui.events.clear()
            top = ui.wait(expected, timeout=8).splitlines()[0]
            assert before not in top and "STALE" not in top
            elapsed.append(time.monotonic() - started)
            assert count(app, "start") == count(app) == i + 2
            assert len(parent.children()) == 1 and not child.is_running()
            assert parent.num_fds() <= baseline[0] + 1 and parent.num_threads() <= baseline[1] + 1
            assert parent.memory_info().rss < baseline[2] + 4 * 1024 * 1024
        db = sqlite3.connect(app.quota)
        try:
            # Each fresh fixture anchors resets to its start time. Equal percentages
            # with different reset times must survive as distinct observations.
            rows = db.execute(
                "SELECT min(used_percent),max(used_percent),count(*),count(DISTINCT resets_at) "
                "FROM quota_history WHERE window_kind='weekly' AND limit_id='codex' "
                "GROUP BY account_key ORDER BY 1"
            ).fetchall()
            other, original = (cycles + 1) // 2, 1 + cycles // 2
            assert rows == [(32, 32, other, other), (68, 68, original, original)], rows
        finally:
            db.close()
        last, = parent.children()
    assert not parent.is_running() and not last.is_running()
    print(f"PASS {cycles} automatic reconnects, {min(elapsed):.3f} to {max(elapsed):.3f} s, "
          "two accounts, distinct resets preserved, one child at a time, clean exit")


def soak(exe, stub, seconds, refresh):
    with session(exe, stub, "healthy", seconds=refresh) as (app, ui):
        ui.wait("68%")
        ui.observe(1)
        main = psutil.Process(ui.child.pid)
        workers = main.children()
        assert len(workers) == 1

        def sample():
            assert main.children() == workers
            procs = [main, *workers]
            cpu = sum(p.cpu_times().user + p.cpu_times().system for p in procs)
            return cpu, sum(p.memory_info().rss for p in procs) // 1024, main.num_fds(), main.num_threads()

        samples = [sample()]
        start = time.monotonic()
        while (remaining := seconds - (time.monotonic() - start)) > 0:
            ui.observe(min(5, remaining))
            assert "68%" in ui.contents()
            ui.events.clear()
            samples.append(sample())
        elapsed = time.monotonic() - start
        assert count(app, "start") == 1
        assert 1 + (seconds-2)//(refresh+1) <= count(app) <= 1 + (seconds+2)//refresh
        db = sqlite3.connect(app.quota)
        try:
            rows = db.execute("SELECT count(*) FROM snapshots").fetchone()[0]
        finally:
            db.close()
        assert rows == 1, "identical snapshots must update capture time without adding rows"
        rss = [s[1] for s in samples]
        assert max(rss) - min(rss) < 10 * 1024
        assert samples[-1][2] <= samples[0][2] + 2 and samples[-1][3] <= samples[0][3] + 1
        cpu = (samples[-1][0]-samples[0][0]) * 100 / elapsed
        print(f"PASS {elapsed:.1f}s 1 child {count(app)} reads {rows} snapshots {cpu:.3f}% of one core "
              f"total RSS KiB start/min/max/end {rss[0]}/{min(rss)}/{max(rss)}/{rss[-1]} "
              f"UI FDs/threads {samples[0][2:]} -> {samples[-1][2:]}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("--palette", action="store_true")
    parser.add_argument("--reconnect", type=int, metavar="CYCLES")
    parser.add_argument("--soak", type=int)
    parser.add_argument("--interval", type=int, default=30)
    args = parser.parse_args()
    pair = args.exe.resolve(), args.fixture.resolve()
    if args.palette:
        palette(*pair)
    elif args.reconnect is not None:
        if args.reconnect < 1:
            parser.error("--reconnect requires a positive number of cycles")
        reconnect(*pair, args.reconnect)
    elif args.soak:
        soak(*pair, args.soak, args.interval)
    else:
        exercise(*pair)
