"""Compare live terminal cells and verify that paused or invisible logos emit no frames."""

import argparse
from pathlib import Path
import re
import tempfile
import tomllib

from terminal_check import Console, fixture


def cells(app):
    return {
        (x, y): app.screen.buffer[y][x] for y in range(app.screen.lines) for x in range(app.screen.columns)
    }


def moving(app, compact):
    original = cells(app)
    x, y, width, height = (2, 1, 11, 3) if compact else (11, 3, 62, 5)
    mark = {
        pos
        for pos, c in original.items()
        if x <= pos[0] < x + width and y <= pos[1] < y + height and c.data in ("▀", "▄", "█")
    }
    assert len(mark) > (18 if compact else 140), app.contents()
    top = [pos for pos in mark if pos[1] == y and original[pos].data == "█"]
    assert len({original[pos].fg for pos in top}) >= 2
    changed = set()
    start = len(app.events)
    for _ in range(5):
        app.observe(0.25)
        app.wait(stable=0.025)
        after = cells(app)
        for pos, prev in original.items():
            now = after[pos]
            if now == prev:
                continue
            assert pos in mark and now._replace(fg=prev.fg, bg=prev.bg) == prev, (pos, prev, now)
            changed.add(pos)
    assert any(pos in changed and pos[0] < x + width // 2 for pos in top)
    assert any(pos in changed and pos[0] >= x + width // 2 for pos in top)
    raw = "".join(chunk for _, _, chunk in app.events[start:])
    assert not re.search(r"[a-zA-Z0-9]", re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", raw))
    print(
        "PASS", "TT" if compact else "TOKTOCK", len(changed), "cells changed color, all other cells identical"
    )


def still(app, label):
    app.wait()
    start = len(app.events)
    app.observe(0.5)
    assert app.child.isalive() and len(app.events) == start, (label, app.contents())
    print("PASS", label, "zero idle output")


def exercise(exe, root, theme="dark", depth="truecolor", border="rounded", **override):
    env = fixture(root)
    env.update(override)
    config = root / "config" / "config.toml"
    config.parent.mkdir()
    config.write_text(
        f'[general]\nrefresh_interval_seconds = 3600\n[ui]\ntheme = "{theme}"\n'
        f'color = "{depth}"\nborder = "{border}"\ncompact_after_seconds = 60\n',
        encoding="utf-8",
    )
    label = " ".join((theme, depth, border, *override))
    app = Console(exe, root, env)
    try:
        app.wait("demo-large")
        if theme == "mono" or depth in ("16", "mono") or border == "ascii" or override:
            still(app, label + " compact")
            app.key("\r", "Overview")
            still(app, label + " overview")
            return
        print(label)
        moving(app, True)
        app.key("\x1b[<35;5;2M", "Overview")
        moving(app, False)
        if theme != "dark" or depth != "truecolor":
            return
        app.key("\x1b[O")
        still(app, "lost focus")
        app.key("\x1b[I", "Overview")
        moving(app, False)
        app.resize(69, 24)
        app.wait("Overview")
        still(app, "no room for large logo")
        for key, text in [
            ("2", "Daily"),
            ("3", "Week by model"),
            ("d", "Collection status"),
            ("?", "Keyboard shortcuts"),
            ("4", "Time zone"),
            ("\r", "Enter Apply"),
        ]:
            app.key(key, text)
            still(app, text)
        app.key("\x1b")
        app.key("\x1b")
        app.key("\x1b", "Enter Details")
        app.resize(59, 5)
        app.wait("Today")
        still(app, "no room for TT")
        app.resize(12, 3)
        app.wait("Resize")
        still(app, "minimum")
        app.resize(84, 24)
        app.wait("demo-large")
        moving(app, True)
        toggle = "4\x1b[F" + "\x1b[A" * 4
        app.key(toggle, "> Animate logo")
        app.key(" s", "Saved")
        app.wait("demo-large")
        still(app, "disabled")
        assert tomllib.loads(config.read_text(encoding="utf-8"))["ui"]["animate_logo"] is False
        app.close()
        app = Console(exe, root, env)
        app.wait("demo-large")
        still(app, "disabled after restart")
        app.key("\r", "Overview")
        still(app, "disabled overview")
        app.key(toggle, "> Animate logo")
        app.key(" s", "Saved")
        app.wait("Week by model")
        moving(app, False)
    finally:
        if app.child.isalive():
            app.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    args = parser.parse_args()
    for settings in [
        {},
        dict(theme="light"),
        dict(depth="256"),
        dict(theme="light", depth="256"),
        dict(depth="16"),
        dict(theme="mono"),
        dict(depth="mono"),
        dict(border="ascii"),
        dict(NO_COLOR="1"),
        dict(TERM="dumb"),
    ]:
        with tempfile.TemporaryDirectory() as tmp:
            exercise(args.exe.resolve(), Path(tmp), **settings)
