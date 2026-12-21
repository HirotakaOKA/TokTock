"""Exercise local MCP registration using disposable Codex and Claude Code profiles."""

import argparse
import datetime as dt
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import threading


def calls_for_week(summary, session):
    assert summary["timezone"] == "Asia/Tokyo"
    local = dt.datetime.fromisoformat(summary["as_of_utc"]).astimezone(dt.timezone(dt.timedelta(hours=9)))
    start = (local - dt.timedelta(days=local.weekday())).replace(hour=0, minute=0, second=0, microsecond=0)
    return {
        "get_usage_summary": {"period": "week"},
        "get_usage_by_model": {"period": "week"},
        "get_usage_timeseries": {
            "from": start.isoformat(),
            "to": (start + dt.timedelta(days=7)).isoformat(),
            "granularity": "day",
        },
        "get_session_usage": {"session_key": session["session_key"]},
        "get_collection_status": {},
        "get_codex_quota_status": {},
        "get_codex_account_usage": {},
    }


def check_results(replies, summary, session):
    assert len(replies) == 7
    assert replies["get_codex_quota_status"]["status"] == "unavailable"
    assert replies["get_codex_account_usage"]["daily_usage_buckets"] is None
    assert replies["get_usage_summary"]["totals"] == summary["week"]
    assert replies["get_usage_summary"]["by_provider"] == summary["week_by_provider"]
    assert replies["get_usage_by_model"]["by_model"] == summary["week_by_model"]
    assert replies["get_session_usage"]["session"] == session
    assert replies["get_collection_status"]["collection"] == summary["collection"]
    buckets = replies["get_usage_timeseries"]["buckets"]
    assert len(buckets) == 7 and sum(b["total"] for b in buckets) == summary["week"]["total"]


def codex_mcp(codex, root, env, project, calls):
    server = subprocess.Popen(
        [*codex, "app-server", "--stdio"],
        cwd=root,
        env=env,
        text=True,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    timeout = threading.Timer(60, server.kill)
    timeout.start()

    def request(i, method, params):
        msg = dict(method=method, params=params)
        if i:
            msg["id"] = i
        server.stdin.write(json.dumps(msg) + "\n")
        server.stdin.flush()
        if not i:
            return
        for line in server.stdout:
            item = json.loads(line)
            if item.get("id") != i:
                continue
            if "error" in item:
                raise RuntimeError(method, item["error"]["code"])
            return item["result"]
        raise RuntimeError("Disconnected from Codex", method)

    try:
        request(
            1, "initialize", {"clientInfo": {"name": "toktock_test", "title": "TokTock", "version": "0.1.0"}}
        )
        request(None, "initialized", {})
        listing = request(2, "mcpServerStatus/list", {"serverName": "toktock"})
        (entry,) = [item for item in listing["data"] if item["name"] == "toktock"]
        assert set(entry["tools"]) == set(calls)
        thread = request(
            3,
            "thread/start",
            dict(ephemeral=True, cwd=project, approvalPolicy="never", sandbox="read-only"),
        )
        results = {}
        for i, (name, arguments) in enumerate(calls.items(), 4):
            reply = request(
                i,
                "mcpServer/tool/call",
                dict(threadId=thread["thread"]["id"], server="toktock", tool=name, arguments=arguments),
            )
            assert not reply.get("isError"), name
            results[name] = json.loads(reply["content"][0]["text"])
            if reply.get("structuredContent"):
                assert results[name] == reply["structuredContent"]
        return results
    finally:
        timeout.cancel()
        server.stdin.close()
        try:
            server.wait(timeout=8)
        except subprocess.TimeoutExpired:
            server.kill()
            server.wait()


def run(root, env, *args):
    p = subprocess.run(
        args, cwd=root, env=env, stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", timeout=60
    )
    if p.returncode:
        raise RuntimeError(Path(args[0]).name, p.returncode)
    return p.stdout


def verify_clients(root, env, toktock, codex, claude, summary, session, *, project=None, probe=None):
    calls = calls_for_week(summary, session)

    def command(*args):
        return run(root, env, *args)

    print(command(*claude, "--version").strip())
    command(
        *claude, "mcp", "add", "--transport", "stdio", "--scope", "local", "toktock", "--", *toktock, "mcp"
    )
    info = command(*claude, "mcp", "get", "toktock")
    assert "Connected" in info and "stdio" in info.lower()
    print("PASS Claude Code connects to stdio")
    print(command(*codex, "--version").strip())
    command(*codex, "mcp", "add", "toktock", "--", *toktock, "mcp")
    assert "toktock" in command(*codex, "mcp", "list")
    check_results(codex_mcp(codex, root, env, project or str(root), calls), summary, session)
    print("PASS Codex called all seven tools and matched the CLI, without a model turn")
    if probe:
        check_results(probe(calls), summary, session)
        print("PASS Claude Code called all seven tools and matched the CLI through local synthetic responses")
    command(*codex, "mcp", "remove", "toktock")
    command(*claude, "mcp", "remove", "--scope", "local", "toktock")
    print("PASS removed both disposable registrations")


def check(product, root, codex, claude, wine):
    from terminal_check import fixture

    data = root / "TokTock test"
    fixture(data)
    env = dict(
        HOME=str(root),
        PATH="/usr/bin:/bin",
        TERM="xterm-256color",
        LANG="C.UTF-8",
        NO_COLOR="1",
        CI="true",
        CODEX_HOME=str(data / "cx"),
        CLAUDE_CONFIG_DIR=str(data / "cc"),
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
        HTTP_PROXY="http://127.0.0.1:1",
        HTTPS_PROXY="http://127.0.0.1:1",
        NO_PROXY="localhost,127.0.0.1",
    )
    (data / "cx" / "config.toml").write_text(
        "check_for_update_on_startup=false\n[analytics]\nenabled=false\n", encoding="utf-8"
    )

    if wine:
        sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "packaging/windows"))
        from smoke import Portable

        app = Portable(data, product, wine, samples=False)
        env.update(app.env)
        toktock = app.cmd
    else:
        toktock = [product, "--home", data]

    def cli(*args):
        return json.loads(run(root, env, *toktock, *args))

    assert cli("scan", "--json")["events"] == 36
    summary = cli("summary")
    session = cli("sessions")[0]
    assert summary["week"]["total"] > 0
    if wine:
        before = app.state()
    verify_clients(root, env, toktock, [codex], [claude], summary, session)
    if wine:
        assert app.state() == before
        print("PASS Windows package unchanged after both MCP clients")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run the test with assertions enabled")
    parser = argparse.ArgumentParser()
    parser.add_argument("product", type=Path, help="Linux executable or a Windows ZIP with --wine")
    parser.add_argument("--wine", type=Path, help="isolated Wine launcher, as for packaging/windows/smoke.py")
    parser.add_argument("--claude", type=Path, default=shutil.which("claude"))
    parser.add_argument("--codex", type=Path, default=shutil.which("codex"))
    args = parser.parse_args()
    if not args.codex or not args.claude:
        parser.error("Both CLIs are required")
    with tempfile.TemporaryDirectory() as tmp:
        check(args.product.resolve(), Path(tmp), args.codex.resolve(), args.claude.resolve(), args.wine)
