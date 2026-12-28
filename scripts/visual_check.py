"""Check the real TUI against CLI totals, including colour and text-only fallbacks."""

import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess
import tempfile

from terminal_check import Console, fixture


def contrast(foreground, background):
    def linear(value):
        channel = value / 255
        return channel / 12.92 if channel <= 0.04045 else ((channel + 0.055) / 1.055) ** 2.4

    def luminance(rgb):
        return sum(
            linear(channel) * weight for channel, weight in zip(bytes.fromhex(rgb), (0.2126, 0.7152, 0.0722))
        )

    low, high = sorted(map(luminance, (foreground, background)))
    return (high + 0.05) / (low + 0.05)


def scenario(exe, root, theme, depth, border, no_color):
    env = fixture(root)
    if no_color:
        env["NO_COLOR"] = "1"
    if border == "ascii":
        env["TERM"] = "dumb"
    config = root / "config" / "config.toml"
    config.parent.mkdir()
    config.write_text(
        f'[ui]\ntheme = "{theme}"\ncolor = "{depth}"\nborder = "{border}"\nunits = "exact"\n',
        encoding="utf-8",
    )
    prefix = "demo-" + "experimental-" * 6
    for path in root.rglob("*.jsonl"):
        body = path.read_text().replace("demo-large", prefix + "max").replace("demo-fast", prefix + "mini")
        path.write_text(body)
    app = Console(exe, root, env, width=76, height=5)
    mono = no_color or theme == "mono" or depth == "mono"

    colors = set()

    def check_cells(text):
        cells = [cell for row in app.screen.buffer.values() for cell in row.values() if cell.data.strip()]
        if mono:
            assert all(cell.fg == cell.bg == "default" for cell in cells), "monochrome emitted colour"
        elif depth == "truecolor":
            assert len({cell.fg for cell in cells}) >= 4, "lost theme accents"
        else:
            assert len({cell.fg for cell in cells}) >= 3, "lost terminal palette"
        if depth in ("truecolor", "256") and not mono:
            for cell in cells:
                if cell.data.isalnum():
                    assert all(re.fullmatch(r"[0-9a-f]{6}", rgb) for rgb in [cell.fg, cell.bg]), cell
                    colors.add((cell.fg, cell.bg))
        if border == "ascii":
            assert not re.search(r"[\u2000-\u2bff\U0001F000-\U0001FAFF]", text), text

    try:
        start = app.wait("max")
        initial = "####  ####" if border == "ascii" else "████"
        assert initial in start and "max" in start and "mini" in start, start
        summary = json.loads(
            subprocess.check_output([exe, "--home", root, "summary"], env=env, cwd=root, timeout=10)
        )
        values = [str(summary[key]["total"]) for key in ("today", "week", "month")]
        assert summary["today"]["total"] == 19739
        rows = summary["week_by_model"]
        assert [row["name"] for row in rows[:2]] == [prefix + "max", prefix + "mini"]
        shares = Counter(f"{amount / 19739:.0%}" for amount in (13104, 4000, 2635))
        for w, h in [(76, 5), (47, 5), (46, 8), (30, 8), (24, 8), (19, 8), (76, 5)]:
            app.resize(w, h)
            view = app.wait("Today")
            assert all(token in view for token in [*values, "Today", "Week", "Month"]), (w, view)
            assert Counter(re.findall(r"\d+%", view)) == shares, (w, view)
            if w >= 47:
                assert "max" in view and "mini" in view, view
            check_cells(view)
        app.resize(12, 3)
        app.wait("Resize")
        for w, h in [(12, 5), (12, 8), (28, 4), (30, 4), (35, 4)]:
            app.resize(w, h)
            view = app.wait("M")
            assert all(token in view for token in [*values, "D", "W", "M"]), view
            if h != 5:
                assert Counter(re.findall(r"\d+%", view)) == shares, view
            check_cells(view)
        app.resize(84, 24)
        app.wait("max")
        view = app.key("\r", "Overview")
        assert all(token in view for token in [*values, "Today by model", "Trend"]), view
        wordmark = "#######" if border == "ascii" else "███████"
        animated = not mono and border != "ascii" and depth in ("truecolor", "256")
        assert (wordmark in view) == animated, view
        if animated:
            app.observe(4)
        view = app.wait("Quality")
        assert wordmark not in view.splitlines()[3], view
        check_cells(view)
        for w, h in [(69, 24), (70, 22), (70, 23), (96, 26), (84, 24)]:
            app.resize(w, h)
            view = app.wait("Overview")
            assert wordmark not in view.splitlines()[3], (w, h, view)
            assert all(token in view for token in [*values, "Today by model", "Trend"]), view
            check_cells(view)
        app.key("]", "Range Week")
        view = app.key("2", "Daily")
        assert ">" in view and "(3 events)" in view
        check_cells(view)
        view = app.key("3", "Week by model")
        check_cells(view)
        view = app.key("b", "Week by provider")
        assert "Claude" in view and "Codex" in view
        check_cells(view)
        app.key("4", "Time zone")
        app.key("\x1b")
        app.key("\x1b", "Enter Details")
        app.close()
    finally:
        if app.child.isalive():
            app.child.close(force=True)
    if colors:
        minimum = min((contrast(fg, bg), fg, bg) for fg, bg in colors)
        assert minimum[0] >= 4.5, minimum
        print("Text contrast", theme, depth, minimum)
    print(
        "PASS",
        theme,
        depth,
        border,
        "NO_COLOR" if no_color else "",
        "exact totals, shares, long models, wordmark",
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    args = parser.parse_args()
    for theme in ("dark", "light"):
        for depth in ("truecolor", "256", "16"):
            with tempfile.TemporaryDirectory() as tmp:
                scenario(args.exe.resolve(), Path(tmp), theme, depth, "rounded", False)
    for theme, depth, border, no_color in [
        ("mono", "truecolor", "plain", False),
        ("light", "mono", "ascii", False),
        ("light", "truecolor", "rounded", True),
        ("dark", "truecolor", "ascii", True),
        ("dark", "truecolor", "ascii", False),
    ]:
        with tempfile.TemporaryDirectory() as tmp:
            scenario(args.exe.resolve(), Path(tmp), theme, depth, border, no_color)


if __name__ == "__main__":
    main()
