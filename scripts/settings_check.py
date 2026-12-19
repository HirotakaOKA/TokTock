"""Set multiple source folders and display preferences through the terminal, then rebuild."""

import argparse
import datetime as dt
import json
from pathlib import Path
import subprocess
import tempfile
import tomllib

from terminal_check import Console, fixture


def exercise(exe, root):
    home = root / "ポータブル 動作確認"
    home.mkdir()
    logs = root / "保存 記録"
    env = fixture(logs)
    env.update(HOME=str(home), CODEX_HOME=str(home / "cx"), CLAUDE_CONFIG_DIR=str(home / "cc"))
    extra = logs / "Codex 追加テスト"
    extra.mkdir()
    row = dict(
        type="token_usage_record",
        timestamp=dt.datetime.now(dt.timezone.utc).isoformat(),
        payload=dict(
            thread_id="extra",
            response_id="manual",
            model="demo-extra",
            usage=dict(
                input_tokens=100,
                cached_input_tokens=40,
                output_tokens=10,
                reasoning_output_tokens=3,
                total_tokens=110,
            ),
        ),
    )
    (extra / "extra.jsonl").write_text(json.dumps(row) + "\n", encoding="utf-8")
    codex, claude = logs / "cx/sessions", logs / "cc/projects"

    def config():
        return tomllib.loads((home / "config/config.toml").read_text(encoding="utf-8"))

    def run(*args):
        return subprocess.check_output([exe, "--home", home, *args], env=env, cwd=home, timeout=10)

    def totals():
        report = json.loads(run("summary"))
        return [report[period]["total"] for period in ("week", "today", "month")]

    def status(events, retained):
        data = json.loads(run("doctor", "--json"))["collection"]
        assert (data["events"], data["stats"]["retained_files"]) == (events, retained)

    def select(label, contains=""):
        for _ in range(40):
            if any(f"> {label} " in line and contains in line for line in app.contents().splitlines()):
                return
            app.key("\t")
        raise AssertionError(f"settings entry not found: {label}")

    def applied(expected):
        screen = app.wait("Claude")
        assert screen.index("Week") < screen.index("Today") < screen.index("Month")
        assert all(str(value) in screen for value in expected)
        assert "Codex" in screen and "%" in screen

    app = Console(exe, home, env)
    try:
        app.wait("Enter Details")
        app.key("4", "Time zone")
        for name, folder in [("Codex", codex), ("Codex", extra), ("Claude", claude)]:
            select(name + " folder", "+ Add")
            app.key("\r" + str(folder) + "\r")
        app.key("s", "Saved")
        app.wait("demo-large")
        assert config()["collectors"]["codex"]["paths"] == [str(codex), str(extra)]
        assert config()["collectors"]["claude_code"]["paths"] == [str(claude)]
        status(37, 0)

        app.key("4", "Time zone")
        for label in ["Today", "Group by", "Units", "Theme"]:
            select(label)
            app.key("\033[C")
        app.key("s", "Saved")
        ui = config()["ui"]
        assert (ui["theme"], ui["units"], ui["share_by"]) == ("light", "exact", "provider")
        assert ui["show_metrics"][:2] == ["week", "today"]
        expected = totals()
        applied(expected)
        app.close()
        app = Console(exe, home, env)
        applied(expected)
        print("PASS  three folders, Unicode paths, display order, provider shares, restart")

        app.key("4", "Time zone")
        select("Codex folder")
        app.key("\t\r", "追加テスト")
        app.key("\033[H", str(extra)[:12])
        app.key("\033[F", "追加テスト")
        app.key("\025\r")
        app.key("s", "Saved")
        app.key("d", "1 missing file")
        app.close()
    finally:
        if app.child.isalive():
            app.child.close(force=True)

    assert config()["collectors"]["codex"]["paths"] == [str(codex)]
    status(37, 1)
    old = home / config()["storage"]["path"]
    saved = old.read_bytes()
    run("rebuild")
    status(36, 0)
    assert old.read_bytes() == saved and (home / config()["storage"]["path"]) != old
    assert totals() == [v - 110 for v in expected]
    print("PASS  history retained after removing a source, rebuild excludes it and preserves the old DB")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        exercise(args.exe.resolve(), Path(tmp))
