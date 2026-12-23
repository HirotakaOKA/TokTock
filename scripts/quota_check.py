"""Offline quota integration tests. Use an extracted Windows ZIP or the native executable."""

import argparse
from contextlib import ExitStack, closing
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "packaging/windows"))
from smoke import Portable, VERSION, mcp  # noqa: E402

USAGE = "account/rateLimits/read"
TOOL = "get_codex_quota_status"
ACCOUNT_USAGE = "account/usage/read"
ACCOUNT_TOOL = "get_codex_account_usage"
PRIVATE = ("private-user", "private-other", "workspace-north", "workspace-south", "@example.invalid",
           "synthetic-private-secret", "rateLimitsByLimitId", "sessionId", "account_key")


def safe(text):
    assert not any(x in text for x in PRIVATE)


def digest(path):
    return hashlib.sha256(path.read_bytes()).digest()


def has_registered_windows_codex():
    if os.name != "nt":
        return False
    import ctypes as c

    query = c.WinDLL("kernel32.dll").GetPackagesByPackageFamily
    count, size = c.c_uint32(), c.c_uint32()
    status = query(c.c_wchar_p("OpenAI.Codex_2p2nqsd0c76g0"), c.byref(count), None, c.byref(size), None)
    assert status in (0, 122), f"Windows package registration query failed: {status}"
    return count.value > 0


def prepare(root, exe, stub):
    if exe.suffix == ".zip":
        app = Portable(root, exe)
    else:
        home = root / "portable"
        home.mkdir()
        if os.name == "nt":
            # The ConPTY bridge launches the binary directly, using its portable home.
            exe = Path(shutil.copyfile(exe, home / "toktock.exe"))
        source = Path(__file__).resolve().parents[1] / "tests/fixtures/codex/records.jsonl"
        sessions = root / "cx/sessions"
        sessions.mkdir(parents=True)
        shutil.copy(source, sessions / "sample.jsonl")
        system = {"WINDIR", "SYSTEMROOT", "TEMP", "TMP", "SYSTEMDRIVE", "COMSPEC"}
        app = SimpleNamespace(
            cmd=[str(exe), "--home", str(home)], exe=exe, home=home, cwd=root, version=VERSION,
            cfg=home / "config/config.toml", db=home / "data/usage.sqlite3",
            env={key: value for key, value in os.environ.items() if key.upper() in system},
        )
    tools = root / "mock tools"
    tools.mkdir()
    binary = tools / ("codex.exe" if os.name == "nt" else "codex")
    shutil.copy(stub, binary)
    cx = root / "cx"
    cx.mkdir(exist_ok=True)
    (cx / "toktock-fixture").touch()
    app.mode = cx / "mode"
    app.mode.write_text("healthy", encoding="ascii")
    app.calls = cx / "calls"
    app.quota = app.home / "data/codex-quota.sqlite"
    app.registered_codex = has_registered_windows_codex()
    app.env.update(
        CODEX_HOME=str(cx), CLAUDE_CONFIG_DIR=str(root / "cc"), HOME=str(root), LANG="C.UTF-8",
        TERM="xterm-256color", COLORTERM="truecolor", PATH=str(tools),
    )
    return app


def configure(app, seconds=300, extra="", *, limits=True):
    app.cfg.parent.mkdir(exist_ok=True)
    enabled = str(limits).lower()
    app.cfg.write_text(f"[quota]\nenabled={enabled}\nrefresh_interval_seconds={seconds}\n{extra}", encoding="ascii")


def count(app, method=USAGE):
    if not app.calls.exists():
        return 0
    return sum(line.endswith(" " + method) for line in app.calls.read_text(encoding="ascii").splitlines())


def mode(app, name):
    # Publish a complete mode, even while a fixture process is reading its old value.
    temp = app.mode.with_suffix(".new")
    temp.write_text(name, encoding="ascii")
    temp.replace(app.mode)


def command(app, *argv, timeout=18):
    p = subprocess.run([*app.cmd, *argv], env=app.env, cwd=app.cwd, capture_output=True,
                       stdin=subprocess.DEVNULL, check=True, timeout=timeout)
    assert not p.stderr
    text = p.stdout.decode()
    safe(text)
    return text


def check_limits(data, weekly, short, status):
    safe(json.dumps(data))
    assert data["status"] == status, (data["status"], status)
    for key, used in (("weekly", weekly), ("short_term", short)):
        window = data[key]
        assert window["used_percent"] == used
        assert window["remaining_percent"] == (None if used is None else 100 - used)
        if used is not None:
            reset = dt.datetime.fromisoformat(window["resets_at"].replace("Z", "+00:00"))
            now_utc = data["as_of_utc"]
            assert now_utc.endswith("Z")
            now = dt.datetime.fromisoformat(now_utc[:-1].split(".")[0] + "+00:00")
            assert reset.utcoffset() == dt.timedelta(0)
            assert window["remaining_seconds"] == max(0, int(reset.timestamp()) - int(now.timestamp()))


def exercise(app):
    def run(name="healthy", refresh=True):
        mode(app, name)
        return json.loads(command(app, "quota", *(["--refresh"] if refresh else [])))

    command(app, "scan")
    before = digest(app.db)
    check_limits(run(), None, None, "unavailable")
    assert not app.quota.exists() and not app.calls.exists()
    configure(app)
    # Leave the real registered executable to the live test. The selector tests inject its candidate.
    if not app.registered_codex:
        save = app.env["PATH"]
        app.env["PATH"] = str(app.cwd / "not-installed")
        assert "PATH" in run()["message"]
        app.env["PATH"] = save
    for name in ("OPENAI_API_KEY", "CODEX_API_KEY", "OPENAI_BASE_URL", "CODEX_ACCESS_TOKEN"):
        app.env[name] = "synthetic-private-secret"
        check_limits(run(), None, None, "unavailable")
        del app.env[name]
    home = app.env["CODEX_HOME"]
    app.env["CODEX_HOME"] = "relative-location"
    check_limits(run(), None, None, "unavailable")
    app.env["CODEX_HOME"] = home
    assert not app.calls.exists()
    for name in ("logout", "custom", "unverified", "key"):
        check_limits(run(name), None, None, "unavailable")
    assert not app.quota.exists() and count(app) == 0
    print("PASS offline default, missing CLI, signed out, API key, absent identity and custom provider")

    for name, weekly, short in [
        ("healthy", 68, 23), ("swap", 68, 23), ("weekly", 68, None),
        ("weekly-secondary", 68, None), ("zero", 0, 23),
        ("full", 100, 23), ("partial", None, 23), ("unknown", None, None),
    ]:
        check_limits(run(name), weekly, short, "unavailable" if name == "unknown" else "available")
    check_limits(run("expired"), 68, 23, "stale")
    blocked = run("blocked")
    assert not blocked["ordinary_usage_allowed"] and blocked["rate_limit_reached_type"] == "rate_limit_reached"
    check_limits(blocked, 68, 23, "available")
    original = run()
    initial = count(app)
    for label in ("other", "south", "key", "logout", "unverified", "custom"):
        check_limits(run(label, False), None, None, "unavailable")
    assert count(app) == initial
    for name in ("mismatch", "race", "changed"):
        value = run(name)
        assert value["weekly"]["used_percent"] is None and value["captured_at"] is None
    assert run("healthy", False)["captured_at"] == original["captured_at"]
    check_limits(run("south"), 83, 23, "available")
    check_limits(run("other"), 32, 23, "available")
    check_limits(run("healthy", False), 68, 23, "available")
    assert digest(app.db) == before
    print("PASS windows, resets, permissions, no token DB writes, identity fencing and restart")

    exercise_routing(app)
    run()
    for failure in ("method-removed", "denied", "network"):
        check_limits(run(failure), 68, 23, "stale")
        check_limits(run("healthy", False), 68, 23, "stale")
        if failure != "network":
            check_limits(run(), 68, 23, "available")
    print("PASS removed method, unsupported plan and network failure stay stale across restarts")
    initial = count(app)
    state = digest(app.quota)
    starts = count(app, "start")
    mode(app, "healthy")
    with mcp(app) as rpc:
        def get(i, args=None):
            return rpc("tools/call", dict(name=TOOL, arguments=args or {}), i)
        for i in range(2, 42):
            reply = get(i)
            assert not reply.get("isError")
            check_limits(reply["structuredContent"], 68, 23, "stale")
        assert get(42, {"refresh": True})["isError"]
        assert get(43, {"account_key": "unsafe"})["isError"]
        assert count(app, "start") == starts + 1
        for i, (name, used, status) in enumerate([
            ("other", 32, "available"), ("key", None, "unavailable"), ("unverified", None, "unavailable"),
            ("south", 83, "available"), ("logout", None, "unavailable"), ("healthy", 68, "stale")
        ], 44):
            mode(app, name)
            check_limits(get(i)["structuredContent"], used, None if used is None else 23, status)
    assert count(app) == initial and digest(app.quota) == state
    print("PASS standalone MCP, 40 reads on one pipe, owner changes, no usage requests or writes")

    for name in ("crash", "malformed", "oversize"):
        check_limits(run(name), None, None, "error")
    check_limits(run(), 68, 23, "available")
    for weekly, short in [(True, True), (True, False), (False, True)]:
        configure(app, extra=(
            f"[ui]\nshow_weekly_limit={str(weekly).lower()}\n"
            f"show_short_term_limit={str(short).lower()}"
        ))
        result = command(app, "tui", "--once")
        assert ("68%" in result) == weekly, result
        assert ("23%" in result) == short, result
        assert "Reset" not in result, result
    saved = digest(app.quota)
    command(app, "rebuild")
    assert digest(app.quota) == saved
    # account_key is a schema column. Its digest must never be returned to a client.
    safe(app.quota.read_bytes().decode("latin-1").replace("account_key", ""))
    db = sqlite3.connect(app.quota)
    try:
        assert db.execute("PRAGMA quick_check").fetchall() == [("ok",)]
        assert db.execute("SELECT count(DISTINCT account_key) FROM snapshots").fetchone() == (3,)
        assert db.execute("SELECT count(*) FROM quota_history WHERE window_kind='unknown'").fetchone()[0] > 0
    finally:
        db.close()
    print("PASS child crash, invalid and oversized frames, cache recovery, rebuild and privacy")
    if os.name == "posix":
        initial = count(app)
        for suffix in ("-journal", "-wal", "-shm"):
            link = app.quota.with_name(app.quota.name + suffix)
            link.symlink_to(app.db)
            check_limits(run(), None, None, "error")
            link.unlink()
            assert count(app) == initial and digest(app.quota) == saved
        print("PASS linked SQLite sidecars rejected before any usage read")


def exercise_routing(app):
    def refresh(name, timeout=18):
        mode(app, name)
        return json.loads(command(app, "quota", "--refresh", timeout=timeout))

    for name in ("routing-early", "routing-late"):
        starts = count(app, "start")
        reads = count(app)
        identity_reads = count(app, "account/read")
        check_limits(refresh(name), 68, 23, "available")
        assert count(app, "start") == starts + 1
        assert count(app) == reads + 1
        assert count(app, "account/read") >= identity_reads + 3

    for name, short in (("no-list", 23), ("no-limit-owner", 42), ("nullable", 42)):
        check_limits(refresh(name), 68, short, "available")
    saved = digest(app.quota)
    limits = count(app)
    usage = count(app, ACCOUNT_USAGE)
    check_limits(json.loads(command(app, "quota")), 68, 42, "available")
    with mcp(app) as rpc:
        for idx, (name, weekly, short, status) in enumerate((
            ("no-list", 68, 42, "available"),
            ("other", 32, 23, "available"),
            ("no-list-no-user", None, None, "unavailable"),
            ("logout", None, None, "unavailable"),
            ("healthy", 68, 42, "available"),
        ), 2):
            mode(app, name)
            reply = rpc("tools/call", dict(name=TOOL, arguments={}), idx)
            check_limits(reply["structuredContent"], weekly, short, status)
    assert count(app) == limits and count(app, ACCOUNT_USAGE) == usage
    assert digest(app.quota) == saved

    for name in ("nullable-aba", "workspace-race"):
        check_limits(refresh(name), None, None, "unavailable")
        assert digest(app.quota) == saved
    limits = count(app)
    starts = count(app, "start")
    check_limits(refresh("routing-never", timeout=35), None, None, "unavailable")
    assert count(app) == limits and count(app, "start") == starts + 1
    assert digest(app.quota) == saved

    check_limits(refresh("no-list-no-user"), None, None, "unavailable")
    missing_user = refresh("owner-without-user")
    check_limits(missing_user, None, None, "unavailable")
    assert "Cannot verify the active Codex user and workspace" in missing_user["message"]
    check_limits(refresh("list-invalid-params"), None, None, "error")
    if not app.registered_codex:
        legacy = refresh("legacy")
        check_limits(legacy, None, None, "unavailable")
        assert "workspace support" in legacy["message"] and "PATH" in legacy["message"]
    assert count(app) == limits
    assert digest(app.quota) == saved

    initialized = refresh("init-failure")
    check_limits(initialized, None, None, "error")
    assert "initializ" in initialized["message"].lower()
    broken = app.cwd / "broken CLI"
    broken.mkdir()
    launcher = broken / ("codex.exe" if os.name == "nt" else "codex")
    launcher.write_bytes(b"synthetic-private-secret")
    launcher.chmod(0o700)
    path = app.env["PATH"]
    try:
        app.env["PATH"] = str(broken)
        spawned = refresh("healthy")
        check_limits(spawned, None, None, "error")
        assert spawned["message"] != initialized["message"]
        assert "PATH" not in spawned["message"]
    finally:
        app.env["PATH"] = path
    assert count(app) == limits
    assert digest(app.quota) == saved
    print("PASS nullable owner persistence, restart, read-only MCP, routing, account races and launch diagnostics")


def exercise_account(app):
    db = app.home / "data/codex-account-usage.sqlite"
    assert not db.exists() and count(app, ACCOUNT_USAGE) == 0
    rate_reads = count(app)
    configure(app, extra='account_usage=true\n[ui]\nstart_view="summary"\nanimate_logo=false', limits=False)
    before = digest(app.db)
    mode(app, "healthy")
    for _ in range(2):
        command(app, "quota", "--refresh")
    assert count(app) == rate_reads and count(app, ACCOUNT_USAGE) == 2
    with closing(sqlite3.connect(db)) as connection:
        assert connection.execute("SELECT count(*) FROM account_usage").fetchone() == (1,)
        assert connection.execute("SELECT source, precision, scope FROM account_usage").fetchone() == (
            "codex_app_server", "service_reported", "codex_account",
        )
    cached = digest(db)
    assert digest(app.db) == before
    result = command(app, "tui", "--once")
    assert "Codex account usage" in result and "Lifetime tokens 5.61G" in result, result
    assert "App Server" in result and "5h " not in result, result
    before = digest(app.db)

    def get(rpc, i):
        data = rpc("tools/call", dict(name=ACCOUNT_TOOL, arguments={}), i)["structuredContent"]
        safe(json.dumps(data))
        return data

    with mcp(app) as rpc:
        data = get(rpc, 2)
        assert data["status"] == "available" and data["summary"]["lifetime_tokens"] == 5607640207
        assert data["summary"]["peak_daily_tokens"] is None and data["summary"]["current_streak_days"] == 0
        assert [day["tokens"] for day in data["daily_usage_buckets"]] == [300, 0, None]
        assert data["coverage"] == {"codex_cli": None, "codex_cloud": None, "chatgpt_chat": None}
        assert data["first_bucket_date"] == "2026-07-01" and data["last_bucket_date"] == "2026-07-03"
        assert data["timezone"] is None and data["period_start_utc"] is None
        for i, name in enumerate(("south", "other", "logout"), 3):
            mode(app, name)
            data = get(rpc, i)
            assert data["status"] == "unavailable" and data["summary"]["lifetime_tokens"] is None
        mode(app, "healthy")
        assert get(rpc, 6)["status"] == "available"
    assert digest(db) == cached and count(app, ACCOUNT_USAGE) == 2

    mode(app, "no-list")
    command(app, "quota", "--refresh")
    with mcp(app) as rpc:
        assert get(rpc, 2)["status"] == "unavailable"
    assert digest(db) == cached and count(app, ACCOUNT_USAGE) == 2

    mode(app, "account-race")
    command(app, "quota", "--refresh")
    assert digest(db) == cached
    configure(app, extra="account_usage=true")
    mode(app, "account-unsupported")
    limits = json.loads(command(app, "quota", "--refresh"))
    check_limits(limits, 68, 23, "available")
    mode(app, "healthy")
    with mcp(app) as rpc:
        assert get(rpc, 2)["status"] == "stale"

    mode(app, "method-removed")
    check_limits(json.loads(command(app, "quota", "--refresh")), 68, 23, "stale")
    mode(app, "healthy")
    with mcp(app) as rpc:
        assert get(rpc, 2)["status"] == "available"

    mode(app, "account-empty")
    command(app, "quota", "--refresh")
    with mcp(app) as rpc:
        data = get(rpc, 2)
        assert data["status"] == "available" and data["daily_usage_buckets"] is None
        assert data["summary"]["lifetime_tokens"] is None
        assert data["summary"]["current_streak_days"] == 0
    assert digest(app.db) == before
    configure(app)
    starts = count(app, "start")
    with mcp(app) as rpc:
        assert get(rpc, 2)["status"] == "unavailable"
    assert count(app, "start") == starts
    mode(app, "healthy")
    print("PASS account opt-in, TUI and MCP, null versus zero, replacement, owner isolation and quota independence")


def track_windows_child(app, handles):
    # Register while the identity pipe is live. Check the process handle at MCP EOF
    # before TemporaryDirectory tries to remove the child's working directory.
    import ctypes as c
    from ctypes import wintypes as w
    from conpty import api, check, close, exit_code, wait

    pid = int(app.calls.read_text(encoding="ascii").splitlines()[-1].split()[0])
    open_process = api("OpenProcess", w.HANDLE, w.DWORD, w.BOOL, w.DWORD)
    handle = open_process(0x100000 | 0x1000, False, pid)
    check(handle)
    handles.callback(close, handle)

    def verify_exit():
        began = time.monotonic()
        assert wait(handle, 1500) == 0, "identity process survived MCP shutdown"
        result = w.DWORD()
        check(exit_code(handle, c.byref(result)))
        assert result.value == 0, "identity process did not exit on clean EOF"
        print(f"PASS identity process exit code 0, wait at EOF {(time.monotonic() - began)*1000:.1f} ms")
    handles.callback(verify_exit)


def idle_scope(app):
    """Check that a standalone client can resume after the 30-second idle lease."""
    configure(app)
    assert not app.db.exists() and not app.quota.exists()
    with ExitStack() as handles, mcp(app) as rpc:
        def fetch(i):
            reply = rpc("tools/call", dict(name=TOOL, arguments={}), i)
            assert not reply.get("isError")
            return reply["structuredContent"]

        check_limits(fetch(2), None, None, "unavailable")
        assert count(app) == 0 and count(app, "start") == 1
        assert not app.db.exists() and not app.quota.exists()
        check_limits(json.loads(command(app, "quota", "--refresh")), 68, 23, "available")
        check_limits(fetch(3), 68, 23, "available")
        assert count(app, "exit") == 1 and count(app, "start") == 2
        digest_before = digest(app.quota)
        deadline = time.monotonic() + 35
        while count(app, "exit") < 2 and time.monotonic() < deadline:
            time.sleep(.2)
        assert count(app, "exit") == 2
        mode(app, "other")
        check_limits(fetch(4), None, None, "unavailable")
        assert count(app, "start") == 3
        mode(app, "healthy")
        check_limits(fetch(5), 68, 23, "available")
        if os.name == "nt":
            track_windows_child(app, handles)
    assert count(app, "exit") == 3
    assert count(app) == 1 and digest(app.quota) == digest_before and not app.db.exists()
    print("PASS no token DB or TUI, idle process exit, account verification on reopen, one CLI usage read")


def release_mock(directory):
    # Wine can retain a directory handle briefly after the process is signalled.
    # Only retry WinError 32 for the empty directory we created for this fixture.
    tools = directory / "mock tools"
    (tools / "codex.exe").unlink()
    began = time.monotonic()
    while True:
        try:
            tools.rmdir()
            break
        except PermissionError as exc:
            if exc.winerror != 32 or time.monotonic() - began >= 1.5:
                raise
            time.sleep(.01)
    print(f"PASS empty fixture directory released after {(time.monotonic() - began)*1000:.1f} ms")


def windows_ui(app):
    from conpty import Interactive
    from console_events import console_helper
    mode(app, "healthy")
    starts = count(app, "start")
    with ExitStack() as cleanup:
        ui = Interactive(console_helper(app), cleanup)
        try:
            ui.expect("68%")
            ui.send(" ")
            ui.expect("Reset")
            mode(app, "slow")
            ui.send("l")
            ui.expect("71%")
            mode(app, "full")
            ui.send("l")
            ui.expect("100%")
            ui.send("\x1b")
            ui.expect("Enter Details")
        finally:
            ui.quit()
    assert count(app, "start") == starts + 1
    print("PASS packaged Windows console, compact, pinned, keyboard refresh and reuse")

    configure(app, extra="account_usage=true", limits=False)
    mode(app, "healthy")
    with ExitStack() as cleanup:
        ui = Interactive(console_helper(app), cleanup)
        try:
            ui.expect("Enter Details")
            ui.send(" ")
            ui.expect("Lifetime tokens 5.61G")
            mode(app, "account-empty")
            reads = count(app, ACCOUNT_USAGE)
            ui.send("l")
            # Ratatui can redraw only the token digits, omitting the unchanged label.
            db = app.home / "data/codex-account-usage.sqlite"
            deadline = time.monotonic() + 8
            while time.monotonic() < deadline:
                with closing(sqlite3.connect(db)) as connection:
                    (payload,) = connection.execute("SELECT payload FROM account_usage").fetchone()
                if count(app, ACCOUNT_USAGE) > reads and json.loads(payload)["summary"]["lifetime_tokens"] is None:
                    break
                time.sleep(0.03)
            else:
                raise AssertionError("the keyboard refresh did not replace the account reading")
        finally:
            ui.quit()
    print("PASS Windows console account-only Overview and keyboard refresh")


def windows_soak(app, seconds):
    import ctypes as c
    from ctypes import wintypes as w
    from conpty import Interactive, api, check, close
    from console_events import console_helper
    from performance import idle

    configure(app, seconds=30)
    with ExitStack() as cleanup:
        ui = Interactive(console_helper(app), cleanup)
        try:
            ui.expect("68%")
            pid = int((app.cwd / "tui.pid").read_text(encoding="ascii"))
            open_process = api("OpenProcess", w.HANDLE, w.DWORD, w.BOOL, w.DWORD)
            handle = open_process(0x100000 | 0x0400 | 0x0010, False, pid)
            check(handle)
            cleanup.callback(close, handle)
            result = idle(handle, seconds, 5)
        finally:
            ui.quit()
    assert count(app, "start") == 1 and count(app, "exit") == 1
    assert 1 + (seconds-2)//31 <= count(app) <= 1 + (seconds+2)//30
    db = sqlite3.connect(app.quota)
    try:
        assert db.execute("SELECT count(*) FROM snapshots").fetchone()[0] == 1
    finally:
        db.close()
    print(f"PASS Windows TUI, 1 child {count(app)} reads 1 snapshot", json.dumps(result))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("--idle", action="store_true")
    parser.add_argument("--windows-ui", action="store_true")
    parser.add_argument("--windows-soak", type=int)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        target = prepare(Path(folder), args.exe.resolve(), args.fixture.resolve())
        if args.idle:
            idle_scope(target)
        elif args.windows_soak:
            windows_soak(target, args.windows_soak)
        else:
            exercise(target)
            exercise_account(target)
            if args.windows_ui:
                windows_ui(target)
        if os.name == "nt":
            release_mock(Path(folder))
