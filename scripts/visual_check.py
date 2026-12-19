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
        start = app.wait("Other")
        initial = "####  ####" if border == "ascii" else "████"
        assert initial in start and "max" in start and "mini" in start, start
        summary = json.loads(
            subprocess.check_output([exe, "--home", root, "summary"], env=env, cwd=root, timeout=10)
        )
        values = [str(summary[key]["total"]) for key in ("today", "week", "month")]
        assert summary["today"]["total"] == 19739
        rows = summary["week_by_model"]
        assert [row["name"] for row in rows[:2]] == [prefix + "max", prefix + "mini"]
        shares = Counter(f"{row['share']:.0%}" for row in rows)
        for w, h in [(76, 5), (47, 5), (46, 8), (30, 8), (24, 8), (19, 8), (76, 5)]:
            app.resize(w, h)
            view = app.wait("今日")
            assert all(token in view for token in [*values, "今日", "今週", "今月"]), (w, view)
            assert Counter(re.findall(r"\d+%", view)) == shares, (w, view)
            if w >= 47:
                assert "max" in view and "mini" in view, view
            check_cells(view)
        app.resize(12, 3)
        app.wait("枠を広げて")
        for w, h in [(12, 5), (12, 8), (28, 4), (30, 4), (35, 4)]:
            app.resize(w, h)
            view = app.wait("月")
            assert all(token in view for token in [*values, "日", "週", "月"]), view
            if h != 5:
                assert Counter(re.findall(r"\d+%", view)) == shares, view
            check_cells(view)
        app.resize(84, 24)
        app.wait("Other")
        view = app.key("\r", "概況")
        assert all(token in view for token in [*values, "今週のモデル", "推移"]), view
        wordmark = "#######" if border == "ascii" else "███████"
        assert wordmark in view and "品質" in view, view
        check_cells(view)
        for w, h in [(69, 24), (70, 22), (70, 23), (96, 26), (84, 24)]:
            app.resize(w, h)
            view = app.wait("概況")
            assert (wordmark in view.splitlines()[3]) == (w >= 70 and h >= 23), (w, h, view)
            assert all(token in view for token in [*values, "今週のモデル", "推移"]), view
            check_cells(view)
        view = app.key("2", "日別")
        assert ">" in view and "(3 件)" in view
        check_cells(view)
        view = app.key("3", "今週のモデル")
        check_cells(view)
        view = app.key("b", "今週の提供元")
        assert "Claude" in view and "Codex" in view
        check_cells(view)
        app.key("4", "タイムゾーン")
        app.key("\x1b")
        app.key("\x1b", "Enter 詳細")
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
