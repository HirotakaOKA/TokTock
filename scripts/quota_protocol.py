"""Probe signed-out Codex stdio and TokTock in a disposable Linux network namespace."""

import argparse
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile


def launch():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("toktock", type=Path)
    parser.add_argument("--codex", default="codex")
    parser.add_argument("--wine-usr", type=Path)
    args = parser.parse_args()
    cli = shutil.which(args.codex) or args.codex
    windows = args.toktock.suffix == ".exe"
    if not Path(cli).is_file() or not args.toktock.is_file():
        parser.error("Provide both executables")
    if windows != bool(args.wine_usr) or windows != (Path(cli).suffix == ".exe"):
        parser.error("Use matching Linux or Windows binaries, with --wine-usr for Windows")
    suffix = ".exe" if windows else ""
    command = [
        "bwrap", "--unshare-net", "--unshare-pid", "--die-with-parent", "--clearenv",
        "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib",
        "--symlink", "usr/lib64", "/lib64", "--tmpfs", "/tmp", "--proc", "/proc", "--dev", "/dev",
        "--ro-bind", str(Path(cli).resolve()), "/tools/codex" + suffix,
        "--ro-bind", str(args.toktock.resolve()), "/app/toktock" + suffix,
        "--ro-bind", str(Path(__file__).resolve()), "/probe.py",
    ]
    with tempfile.TemporaryDirectory() as tmp:
        if windows:
            from wine_test_runtime import mounts
            command += mounts(args.wine_usr, Path(tmp))
        command += [
            "--setenv", "HOME", "/tmp", "--setenv", "PATH", "/tools:/usr/bin:/bin",
            "--setenv", "LANG", "C.UTF-8", "--chdir", "/tmp", "--", "/usr/bin/python3", "-u", "/probe.py",
        ]
        return subprocess.run(command, timeout=130).returncode


def probe():
    signal.alarm(110)
    root = Path("/tmp/test")
    cx = root / "codex"
    cx.mkdir(parents=True)
    home = root / "portable"
    (home / "config").mkdir(parents=True)
    (home / "config/config.toml").write_text("[quota]\nenabled = true\n")
    env = dict(os.environ, CODEX_HOME=str(cx))
    codex = ["/tools/codex"]
    app = ["/app/toktock", "--home", str(home)]
    if os.environ.get("WINE_TEST_USR"):
        from wine_test_runtime import prepare, win
        env = prepare(cx)
        env.update(CODEX_HOME=win(cx), WINEPATH=win(Path("/tools")))
        codex = [env["WINELOADER"], win(Path("/tools/codex.exe"))]
        app = [env["WINELOADER"], win(Path("/app/toktock.exe")), "--home", win(home)]
    out = dict(env=env, capture_output=True, timeout=30)
    version = subprocess.run([*codex, "--version"], **out, check=True).stdout.decode().strip()
    assert version.startswith("codex-cli ")
    print(version)
    status = subprocess.run([*codex, "login", "status"], **out)
    assert status.returncode != 0 and b"not logged in" in (status.stdout + status.stderr).lower()
    # Neither the server's stderr nor its JSON messages go to disk or to the terminal.
    proc = subprocess.Popen(
        [*codex, "app-server", "--stdio", "-c", "analytics.enabled=false"],
        env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
    )

    def send(i, method, params):
        message = dict(method=method, params=params)
        if i:
            message["id"] = i
        proc.stdin.write(json.dumps(message).encode() + b"\n")
        proc.stdin.flush()
        while i:
            line = proc.stdout.readline(1024 * 1024)
            if not line:
                raise RuntimeError("App Server exited during the probe")
            response = json.loads(line)
            if "method" not in response:
                assert response.get("id") == i
                return response

    try:
        info = dict(name="toktock", title="TokTock", version="0.2.0")
        options = dict(experimentalApi=True, requestAttestation=False, explicitGatewayOauth=True)
        assert "result" in send(1, "initialize", dict(clientInfo=info, capabilities=options))
        send(None, "initialized", {})
        config = send(2, "config/read", dict(includeLayers=False))["result"]["config"]
        assert config["model_provider"] in (None, "openai")
        account = send(3, "account/read", dict(refreshToken=False))["result"]
        assert account["account"] is None and account["userId"] is None and account["workspaceRouting"] is None
        sessions = send(4, "accountSession/list", dict(refreshWorkspaceMetadata=False))["result"]
        assert sessions["sessions"] == [] and sessions["activeSessionId"] is None
        assert send(5, "account/rateLimits/read", dict(excludeResetCreditDetails=True))["error"]["code"] == -32600
        proc.stdin.close()
        assert proc.wait(timeout=10) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    for flags in [["quota"], ["quota", "--refresh"]]:
        report = json.loads(subprocess.run([*app, *flags], **out, check=True).stdout)
        assert report["status"] == "unavailable" and report["captured_at"] is None
        assert "codex login" in report["message"]
    once = subprocess.run([*app, "tui", "--once"], **out, check=True)
    assert b"-- UNKNOWN" in once.stdout and not (home / "data/codex-quota.sqlite").exists()
    print("PASS real stdio handshake, empty account/session, -32600, clean EOF, CLI and TUI unavailable")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run tests with assertions enabled")
    if Path(__file__).resolve() == Path("/probe.py") and os.environ.get("HOME") == "/tmp":
        probe()
    else:
        raise SystemExit(launch())
