"""Run actual CLIs against synthetic SSE fixtures on Linux with no external network."""

import argparse
import json
import os
import re
import shutil
from pathlib import Path
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

IN_TEXT = "synthetic-request-for-usage-check"
OUT_TEXT = "synthetic-response-for-usage-check"


def codex_stream():
    usage = dict(
        input_tokens=100,
        input_tokens_details={"cached_tokens": 40, "cache_write_tokens": 60},
        output_tokens=10,
        output_tokens_details={"reasoning_tokens": 5},
        total_tokens=110,
    )
    response_id = "fixture-response"
    yield dict(type="response.created", response=dict(id=response_id))
    yield dict(
        type="response.output_item.done",
        item=dict(
            type="message",
            id="fixture-message",
            role="assistant",
            content=[dict(type="output_text", text=OUT_TEXT)],
        ),
    )
    yield dict(type="response.completed", response=dict(id=response_id, usage=usage))


def claude_stream(model):
    usage = dict(
        input_tokens=100, cache_read_input_tokens=2000, cache_creation_input_tokens=500, output_tokens=1
    )
    message = dict(
        id="msg_fixture001",
        type="message",
        role="assistant",
        model=model,
        content=[],
        usage=usage,
        stop_reason=None,
        stop_sequence=None,
    )
    yield dict(type="message_start", message=message)
    for index, text in enumerate((OUT_TEXT, "done")):
        yield dict(type="content_block_start", index=index, content_block=dict(type="text", text=""))
        yield dict(type="content_block_delta", index=index, delta=dict(type="text_delta", text=text))
        yield dict(type="content_block_stop", index=index)
    yield dict(
        type="message_delta",
        delta=dict(stop_reason="end_turn", stop_sequence=None),
        usage=dict(usage, output_tokens=50),
    )
    yield dict(type="message_stop")


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        return

    def send(self, body, kind, code=200):
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("request-id", "req_fixture")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.send(b"{}", "application/json", 404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        endpoint = self.path.split("?")[0]
        if endpoint == "/v1/responses":
            self.server.seen.append("codex")
            events = codex_stream()
        elif endpoint == "/v1/messages":
            request = json.loads(body)
            self.server.seen.append("claude" if request.get("stream") else "claude-sync")
            if not request.get("stream"):
                return self.send(b"{}", "application/json", 400)
            events = claude_stream(request.get("model", "fixture"))
        else:
            return self.send(b"{}", "application/json", 404)
        stream = "".join(f"event: {item['type']}\ndata: {json.dumps(item)}\n\n" for item in events)
        self.send(stream.encode(), "text/event-stream")


def check_shapes(folder, name):
    logs = list(folder.rglob("*.jsonl"))
    rows = [json.loads(line) for path in logs for line in path.read_bytes().splitlines() if line.strip()]
    assert len(logs) == 1
    assert OUT_TEXT in json.dumps(rows)
    if name == "codex":
        [meta] = [row["payload"] for row in rows if row["type"] == "session_meta"]
        [turn] = [row["payload"] for row in rows if row["type"] == "turn_context"]
        [record] = [row["payload"] for row in rows if row["type"] == "token_usage_record"]
        assert meta["id"] == record["thread_id"] and turn["turn_id"] == record["turn_id"]
        assert turn["model"] and not record.get("model")
        assert any(row["type"] == "event_msg" and row["payload"]["type"] == "token_count" for row in rows)
        print("PASS Codex wrote a turn, one usage record without a model and a token_count")
    else:
        messages = [row["message"] for row in rows if row["type"] == "assistant"]
        assert len(messages) == 2 and {msg["id"] for msg in messages} == {"msg_fixture001"}
        assert messages[-1]["stop_reason"] == "end_turn"
        print("PASS Claude Code wrote two assistant rows for one response")


def run(root, server):
    cx, cc = root / "cx", root / "cc"
    for path in (cx, cc):
        path.mkdir()
    base = f"http://127.0.0.1:{server.server_port}"
    env = dict(
        HOME=str(root),
        PATH="/usr/bin:/bin",
        TERM="xterm-256color",
        LANG="C.UTF-8",
        NO_COLOR="1",
        CI="true",
        CODEX_HOME=str(cx),
        CLAUDE_CONFIG_DIR=str(cc),
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
        DISABLE_AUTOUPDATER="1",
        ANTHROPIC_BASE_URL=base,
        ANTHROPIC_AUTH_TOKEN="local-fixture-only",
    )
    (cx / "config.toml").write_text(
        "check_for_update_on_startup=false\n[analytics]\nenabled=false\n", encoding="utf8"
    )
    if os.environ.get("WINE_TEST_USR"):
        from wine_test_runtime import prepare, win

        wine = prepare(cx)
        windows = dict(env)
        windows.update(wine, CODEX_HOME=win(cx), CLAUDE_CONFIG_DIR=win(cc))

    def invoke(command):
        exe = Path(command[0] + ".exe")
        if exe.is_file():
            args = [win(a) if isinstance(a, Path) else a for a in command[1:]]
            return subprocess.run(
                [wine["WINELOADER"], win(exe), *args], env=windows, cwd=root, capture_output=True, timeout=60
            )
        return subprocess.run(command, env=env, cwd=root, capture_output=True, timeout=45)

    provider = f'model_providers.fixture={{name="Test",base_url="{base}/v1",wire_api="responses",supports_websockets=false}}'
    for command, folder in [
        (
            [
                "/tools/codex",
                "exec",
                "--skip-git-repo-check",
                "--ignore-rules",
                "--sandbox",
                "read-only",
                "--json",
                "-c",
                provider,
                "-c",
                'model_provider="fixture"',
                IN_TEXT,
            ],
            cx / "sessions",
        ),
        (
            [
                "/tools/claude",
                "-p",
                "--tools",
                "",
                "--strict-mcp-config",
                "--max-turns",
                "1",
                "--output-format",
                "json",
                IN_TEXT,
            ],
            cc / "projects",
        ),
    ]:
        server.seen.clear()
        name = Path(command[0]).name
        raw = invoke([command[0], "--version"])
        assert raw.returncode == 0, name
        print(name, re.search(rb"\d+\.\d+\.\d+(?:-[a-z]+\.\d+)?", raw.stdout).group().decode())
        result = invoke(command)
        assert result.returncode == 0 and server.seen == [name], (name, result.returncode, server.seen)
        check_shapes(folder, name)

    programs = sorted(Path("/tools").glob("toktock*"))
    assert programs
    for program in programs:
        check_app(root, program, invoke, env["ANTHROPIC_AUTH_TOKEN"])


def check_app(root, program, invoke, test_value):
    app = root / program.stem
    app.mkdir()
    print("Checking", program.name)

    def cli(*args):
        res = invoke([str(program.with_suffix("")), "--home", app, *args])
        assert res.returncode == 0, args
        return json.loads(res.stdout)

    first = cli("scan", "--json")
    second = cli("scan", "--json")
    assert second["stats"]["parsed_bytes"] == 0
    for state in [first, second, cli("scan", "--verify", "--json")]:
        assert (state["events"], state["total_tokens"]) == (2, 2760)
        assert state["turn_model_events"] == 1 and state["unknown_model_events"] == 0
        assert not state["stats"]["read_errors"] and state["issues"]["unsupported"] == 0
    totals = {session["provider"]: session["totals"] for session in cli("sessions")}
    fields = (
        "input_uncached",
        "cache_read",
        "cache_write",
        "output",
        "reasoning",
        "total",
        "turn_model_events",
    )
    assert tuple(totals["codex"][k] for k in fields) == (0, 40, 60, 10, 5, 110, 1)
    assert tuple(totals["claude_code"][k] for k in fields) == (100, 2000, 500, 50, 0, 2650, 0)
    for path in [p for p in app.rglob("*") if p.is_file()]:
        content = path.read_bytes()
        for text in [IN_TEXT, OUT_TEXT, str(root), str(root).replace("/", "\\"), test_value]:
            assert all(text.encode(enc) not in content for enc in ("utf-8", "utf-16-le"))
    print(
        "PASS 110 + 2650 = 2760 tokens, model provenance, cache breakdown, restart, verification and privacy"
    )


def launch(temp):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("toktock", type=Path)
    parser.add_argument("--codex", default="codex")
    parser.add_argument("--claude", default="claude")
    parser.add_argument("--also", type=Path, help="Check the same logs with another TokTock executable")
    parser.add_argument("--wine-usr", type=Path, help="Debian Wine 10 usr tree, used only for .exe files")
    args = parser.parse_args()
    cmd = [
        "bwrap",
        "--unshare-net",
        "--unshare-pid",
        "--die-with-parent",
        "--clearenv",
        "--ro-bind",
        "/usr",
        "/usr",
        "--symlink",
        "usr/bin",
        "/bin",
        "--symlink",
        "usr/lib",
        "/lib",
        "--symlink",
        "usr/lib64",
        "/lib64",
        "--tmpfs",
        "/tmp",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--dir",
        "/tools",
    ]
    tools = dict(codex=args.codex, claude=args.claude, toktock=args.toktock)
    if args.also:
        tools["toktock-other"] = args.also
    if args.wine_usr:
        from wine_test_runtime import mounts

        cmd.extend(mounts(args.wine_usr, temp))
    for name, raw in tools.items():
        windows = Path(raw).suffix.lower() == ".exe"
        if windows and not args.wine_usr:
            parser.error("Windows binaries need --wine-usr")
        path = raw if windows else shutil.which(str(raw))
        if not path or not Path(path).is_file():
            parser.error(f"Missing executable for {name}")
        cmd.extend(["--ro-bind", str(Path(path).resolve()), f"/tools/{name}" + (".exe" if windows else "")])
    cmd.extend(
        [
            "--ro-bind",
            str(Path(__file__).resolve()),
            "/test.py",
            "--setenv",
            "PATH",
            "/usr/bin:/bin",
            "--setenv",
            "HOME",
            "/tmp",
            "--setenv",
            "LANG",
            "C.UTF-8",
            "--chdir",
            "/tmp",
            "--",
            "/usr/bin/python3",
            "-u",
            "/test.py",
        ]
    )
    return subprocess.run(cmd, timeout=300).returncode


if __name__ == "__main__":
    if Path(__file__).resolve() != Path("/test.py") or os.environ.get("HOME") != "/tmp":
        with tempfile.TemporaryDirectory() as scratch:
            raise SystemExit(launch(Path(scratch)))
    with tempfile.TemporaryDirectory() as temp, ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.seen = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            run(Path(temp), server)
        finally:
            server.shutdown()
