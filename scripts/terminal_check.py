"""Run the binary in a POSIX PTY. Use synthetic data and record output only."""

import argparse
import datetime as dt
import json
import os
import pathlib
import re
import tempfile
import time
import tomllib

import pexpect
import pyte


def fixture(root):
    codex = root / "cx" / "sessions"
    claude = root / "cc" / "projects" / "demo"
    codex.mkdir(parents=True)
    claude.mkdir(parents=True)
    env = dict(
        os.environ,
        CODEX_HOME=str(codex.parent),
        CLAUDE_CONFIG_DIR=str(claude.parents[1]),
        TERM="xterm-256color",
        COLORTERM="truecolor",
    )
    env.pop("NO_COLOR", None)
    now = dt.datetime.now(dt.timezone.utc)
    with (codex / "demo.jsonl").open("w") as a, (claude / "demo.jsonl").open("w") as b:
        for i, count in enumerate(
            [10920, 43800, 18800, 27200, 10800, 4400, 23400, 2890, 7450, 6100, 2800, 8200]
        ):
            date = (now - dt.timedelta(days=i)).isoformat()
            print(
                json.dumps(
                    dict(
                        type="token_usage_record",
                        timestamp=date,
                        payload=dict(
                            thread_id="alpha",
                            session_id="alpha",
                            turn_id=f"t{i}",
                            root_turn_id=f"t{i}",
                            response_id=f"r{i}",
                            model="demo-large",
                            usage=dict(
                                input_tokens=count,
                                cached_input_tokens=count // 2,
                                output_tokens=count // 5,
                                reasoning_output_tokens=60,
                                total_tokens=count + count // 5,
                            ),
                        ),
                    )
                ),
                file=a,
            )
            for j, model in enumerate(["demo-fast", "demo-small"], 1):
                print(
                    json.dumps(
                        dict(
                            type="assistant",
                            timestamp=date,
                            sessionId="bravo",
                            isSidechain=False,
                            requestId=f"req{i}-{j}",
                            message=dict(
                                id=f"msg{i}-{j}",
                                model=model,
                                role="assistant",
                                stop_reason="end_turn",
                                usage=dict(
                                    input_tokens=count // (4 * j),
                                    cache_read_input_tokens=900,
                                    cache_creation_input_tokens=140,
                                    output_tokens=230,
                                ),
                            ),
                        )
                    ),
                    file=b,
                )
    return env


class Console:
    def __init__(self, exe, root, env, args=(), width=84, height=24, recording=None):
        self.events = []
        self.recording = recording
        self.screen = pyte.Screen(width, height)
        self.stream = pyte.Stream(self.screen)
        self.header = dict(
            version=2,
            width=width,
            height=height,
            title="TokTock / synthetic usage",
            env={"TERM": env["TERM"]},
        )
        self.began = time.monotonic()
        self.child = pexpect.spawn(
            str(exe),
            ["--home", str(root), *args],
            cwd=str(root),
            env=env,
            encoding="utf-8",
            dimensions=(height, width),
            timeout=4,
        )
        self.child.delaybeforesend = None

    def resize(self, width, height):
        self.screen.resize(lines=height, columns=width)
        self.child.setwinsize(height, width)

    def contents(self):
        # pyte 0.8.2 keeps trailing wide-character cells as empty strings after a redraw.
        return "\n".join(
            "".join(self.screen.buffer[y][x].data for x in range(self.screen.columns)).rstrip()
            for y in range(self.screen.lines)
        ).strip()

    def receive(self, timeout):
        text = self.child.read_nonblocking(size=65536, timeout=timeout)
        self.events.append([round(time.monotonic() - self.began, 4), "o", text])
        self.stream.feed(text)

    def observe(self, seconds):
        end = time.monotonic() + seconds
        while (remaining := end - time.monotonic()) > 0:
            try:
                self.receive(remaining)
            except pexpect.TIMEOUT:
                break

    def wait(self, want=None, timeout=3, stable=0.055):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            try:
                self.receive(stable)
            except pexpect.TIMEOUT:
                if want is None or want in self.contents():
                    return self.contents()
            except pexpect.EOF:
                break
        raise AssertionError(f"expected {want!r} on screen\n{self.contents()}")

    def key(self, key, want=None):
        if self.recording:
            self.observe(0.75)
        self.child.send(key)
        return self.wait(want)

    def close(self):
        self.child.send("q")
        self.child.expect(pexpect.EOF)
        self.child.close()
        assert self.child.exitstatus == 0
        if self.recording:
            if self.child.before:
                self.events.append([round(time.monotonic() - self.began, 4), "o", self.child.before])
            data = "".join(json.dumps(e, ensure_ascii=False) + "\n" for e in [self.header, *self.events])
            assert all(
                v not in data for v in ("/workspace/", "/home/", "/tmp/", "Users\\", "TOKEN=", "PRIVATE KEY")
            )
            self.recording.write_text(data, encoding="utf-8")


def exercise(exe, root, record):
    env = fixture(root)
    app = Console(exe, root, env, recording=record)
    start = app.wait("demo-large")
    print(start)
    assert all(s in start for s in ("Today", "Week", "Month", "demo-small", "Enter"))
    assert "Overview" not in app.key("\033[<35;5;10M")
    print(app.key("\033[<35;5;2M", "Overview"))
    app.key(" ", "Pinned")
    app.key("]", "Range Week")
    app.key("\033[B", "Range 7 days")
    print(app.key("2", "Daily"))

    def trend_bars():
        bars, underline = [], []
        for y, row in app.screen.buffer.items():
            cells = [(x, row[x]) for x in range(app.screen.columns) if row[x].data in "▄█·"]
            if any(c.underscore for _, c in cells) and len(cells) >= 7:
                assert all(not c.reverse for _, c in cells)
                underline = [x for x, c in cells if c.underscore]
            if len(cells) >= 7:
                bars.extend((y, x, c.data, c.fg, c.bg) for x, c in cells)
        assert underline and len({x for _, x, _, _, _ in bars}) >= 7
        return bars, underline

    bars, selected = trend_bars()
    app.key("\033[A", "Daily")
    previous, selection = trend_bars()
    assert bars == previous and selected != selection
    app.key("\033[B", "Daily")
    assert trend_bars() == (bars, selected)
    app.key("[", "Hourly")
    app.key("]", "7 days")
    app.key("1", "Range 7 days")
    app.key("\033[A", "Range Week")
    app.key("3", "Week by model")
    app.key("b", "Week by provider")
    app.key("b", "Week by agent")
    app.key("b", "Week by project")
    app.key("b", "Week by model")
    app.key("p", "Codex")
    app.key("0", "All")
    app.key("d", "Collection status")
    app.key("?", "Keyboard shortcuts")
    app.key("4", "Time zone")
    app.key("\033", "Keyboard shortcuts")
    app.key("\033", "Enter Details")
    app.close()
    print("PASS  default start, hover, pin, history, group, filters, diagnostics, help, settings")

    app = Console(exe, root, env, args=["config"])
    app.wait("Time zone")
    app.key("\r\x15Oops\r", "Unknown time zone")
    app.key("\x15UTC\r", "UTC")
    app.key("\t" * 14 + "\r\x151\r")
    app.child.send("s")
    app.child.expect(pexpect.EOF)
    app.child.close()
    assert app.child.exitstatus == 0
    cfg = tomllib.loads((root / "config/config.toml").read_text(encoding="utf-8"))
    assert cfg["general"]["timezone"] == "UTC" and cfg["ui"]["compact_after_seconds"] == 1
    app = Console(exe, root, env)
    app.wait("demo-large")

    def enter_overview(key, marker):
        # With a one-second idle timeout the view should collapse before its
        # 1.29-second wave ends. Wait for visible text instead of a quiet PTY.
        started = time.monotonic()
        app.child.send(key)
        while time.monotonic() - started < 1.0:
            app.observe(0.015)
            body = app.contents()
            if "Overview" in body and marker in body:
                return started
        raise AssertionError(f"missing {marker} on entry\n{app.contents()}")

    opened = enter_overview("\033[<35;3;2M", "UTC")
    while "Enter Details" not in app.contents() and time.monotonic() - opened < 2:
        app.observe(0.015)
    elapsed = time.monotonic() - opened
    assert "Enter Details" in app.contents() and 0.95 <= elapsed < 2, elapsed
    print(f"PASS  one-second collapse during wave in {elapsed:.3f}s")
    app.key(" ", "Pinned")
    time.sleep(1.3)
    assert "Pinned" in app.wait()
    app.key("\033", "Enter Details")
    app.key("4\r", "Enter Apply")
    time.sleep(1.3)
    assert "Time zone" in app.wait()
    app.key("\033")
    app.key("\033", "Enter Details")
    enter_overview("\r", "UTC")
    app.child.send("\033[O")
    time.sleep(1.3)
    assert "Overview" in app.wait(), "lost detail while switching window focus"
    app.key("\033[I", "Overview")
    app.wait("Enter Details", timeout=2)
    app.resize(30, 8)
    narrow = app.wait("Today")
    print(narrow)
    assert all(s in narrow for s in ("Today", "Week", "Month", "%"))
    app.resize(84, 24)
    app.wait("demo-large")
    app.key("c", "YYYY-MM-DD")
    app.key("2024-02-28..2024-03-01\r", "2024/02/28")
    app.key("\033", "Enter Details")
    app.key("4" + "\t" * 7 + "\r" + "s", "Saved")
    app.close()
    cfg = tomllib.loads((root / "config/config.toml").read_text(encoding="utf-8"))
    assert not cfg["ui"]["hover_expand"]

    app = Console(exe, root, dict(env, TERM="dumb", NO_COLOR="1"), args=["tui"])
    assert "+ TokTock " in app.wait("demo-large")
    assert "Overview" not in app.key("\033[<35;3;2M")
    app.key("\r", "Overview")
    app.key("r")
    app.key("R")
    app.close()
    print("PASS  save, restart, timezone, idle, edit, focus, resize, dates, keyboard-only, ASCII")


def resize_sweep(exe, root, theme):
    env = fixture(root)
    (root / "config").mkdir()
    (root / "config/config.toml").write_text(f'[ui]\nunits = "exact"\ntheme = "{theme}"\n', encoding="utf-8")
    sizes = [
        (1, 1),
        (4, 2),
        (11, 3),
        (12, 3),
        (13, 4),
        (14, 5),
        (20, 7),
        (21, 6),
        *((w, 8) for w in (24, 28, 29, 30, 31, 33, 34, 39, 40, 41, 44, 45, 46)),
        (47, 5),
        (48, 5),
        (50, 5),
        (54, 8),
        (56, 8),
        (60, 8),
        (69, 15),
        (72, 20),
        (76, 6),
        (77, 24),
        (87, 32),
        (96, 26),
        (97, 27),
        (130, 48),
    ]
    app = Console(exe, root, env)
    try:
        totals = re.findall(r"[0-9]{3,}", app.wait("demo-large"))
        assert len(totals) == 3
        for width, height in sizes:
            app.resize(width, height)
            screen = app.wait()
            if (width >= 24 and height >= 6) or (width >= 47 and height >= 5):
                assert all(t in screen for t in ("Today", "Week", "Month", "%", *totals)), (
                    width,
                    height,
                    screen,
                )
            for key in "123d?4\033\033":
                app.key(key)
            app.resize(84, 24)
            restored = app.wait("demo-large")
            assert all(t in restored for t in totals), (width, height, restored)
        app.close()
    finally:
        if app.child.isalive():
            app.child.close(force=True)
    print("PASS", theme, len(sizes), "sizes, six pages, restored totals", *totals)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=pathlib.Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--record", type=pathlib.Path)
    mode.add_argument("--sizes", action="store_true", help="Exercise three themes at 35 sizes each")
    args = parser.parse_args()
    if args.sizes:
        for theme in ("dark", "light", "mono"):
            with tempfile.TemporaryDirectory() as tmp:
                resize_sweep(args.exe.resolve(), pathlib.Path(tmp), theme)
    else:
        with tempfile.TemporaryDirectory() as tmp:
            exercise(args.exe.resolve(), pathlib.Path(tmp), args.record)
