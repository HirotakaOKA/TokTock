"""Check the default Linux binary with strace. Use synthetic logs and an empty user environment."""

import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace

import pexpect

from terminal_check import fixture

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "packaging/windows"))
from smoke import VERSION, mcp, require  # noqa: E402


def internet(trace):
    return re.search(rb"\bAF_(INET6?|PACKET)\b", trace.read_bytes()) is not None


def exercise(exe, root):
    tracer = shutil.which("strace")
    require(tracer, "strace is required")
    app = root / "日本語 Portable"
    app.mkdir()
    binary = shutil.copy2(exe, app / "toktock")
    logs = fixture(root)
    env = {k: logs[k] for k in ("CODEX_HOME", "CLAUDE_CONFIG_DIR", "TERM", "COLORTERM")}
    env.update(HOME=str(root), LANG="C.UTF-8", PATH=str(app))
    gh = app / "gh"
    gh.write_text("#!/bin/sh\n: > gh.invoked\nexit 7\n", encoding="ascii")
    gh.chmod(0o700)

    def trace(name, *args):
        return [tracer, "-f", "-qq", "-e", "trace=%network,execve,execveat", "-o", root / name, *args]

    # Prove that the tracer sees Internet sockets without sending or receiving anything.
    control = trace("control", sys.executable, "-I", "-c", "import socket; socket.socket().close()")
    subprocess.run(control, cwd=root, env=env, timeout=10, check=True)
    require(internet(root / "control"), "no AF_INET socket in the control trace")

    cmd = trace("tui.trace", binary)
    ui = pexpect.spawn(tracer, list(map(str, cmd[1:])), cwd=root, env=env, dimensions=(24, 84), timeout=10)
    try:
        ui.expect_exact(b"demo-large")
        ui.expect(pexpect.TIMEOUT, timeout=32)  # Two default collection intervals.
        ui.send(b"q")
        ui.expect(pexpect.EOF)
    finally:
        ui.close(force=True)
    require(ui.exitstatus == 0, "default TUI did not quit cleanly")

    for args in [("scan", "--json"), ("doctor", "--json"), ("summary",), ("sessions",), ("tui", "--once"), ("quota", "--refresh")]:
        name = "once" if args[0] == "tui" else args[0]
        output = subprocess.check_output(trace(name + ".trace", binary, *args), cwd=root, env=env, timeout=15)
        if name == "quota":
            require(json.loads(output)["status"] == "unavailable", "manual read bypassed opt-in")
        if name == "scan":
            require(json.loads(output)["events"] == 36, "missing synthetic responses")
    server = SimpleNamespace(cmd=trace("mcp.trace", binary), env=env, cwd=root, version=VERSION)
    with mcp(server) as ask:
        require(len(ask("tools/list", {}, 2)["tools"]) == 6, "missing MCP tools")
        state = ask("tools/call", dict(name="get_collection_status", arguments={}), 3)
        require(state["structuredContent"]["collection"]["events"] == 36, "incorrect MCP count")

        limits = ask("tools/call", dict(name="get_codex_quota_status", arguments={}), 4)
        require(limits["structuredContent"]["status"] == "unavailable", "MCP bypassed opt-in")

    require(not list(root.rglob("gh.invoked")), "gh ran without opt-in")
    traces = sorted(root.glob("*.trace"))
    require(len(traces) == 8, "missing traces")
    for path in traces:
        require(
            len(re.findall(rb"\bexecve(?:at)?\(", path.read_bytes())) == 1, f"unexpected exec in {path.stem}"
        )
        require(not internet(path), f"Internet socket in {path.stem}")
    # Explicitly checking for an update must reach the local stand-in and report its failure.
    check = subprocess.run(
        trace("opt-in", binary, "update", "check"), cwd=root, env=env, capture_output=True, timeout=10
    )
    require((app / "gh.invoked").is_file(), "update check missed the test gh")
    require(check.returncode != 0 and b"GitHub" in check.stderr, "failed update check went unreported")
    require(not internet(root / "opt-in"), "the test gh opened an Internet socket")
    print("PASS no Internet sockets or external commands in", ", ".join(p.stem for p in traces))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        exercise(args.exe.resolve(), Path(tmp))
