"""Exercise quota CLI, read-only MCP and actual keys in a POSIX PTY with synthetic history."""

import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import time

from quota_check import command, configure, mcp, prepare
from terminal_check import Console, fixture


def seed(db, captured):
    # Use the account and schema created by a genuine fixture refresh. All quota
    # values below are synthetic, including the account identity from the fixture.
    with sqlite3.connect(db) as connection:
        connection.execute("PRAGMA foreign_keys=ON")
        account, = connection.execute("SELECT account_key FROM snapshots").fetchone()
        connection.execute("DELETE FROM snapshots")
        for i in range(8):
            at = captured - (7 - i) * 600
            row = connection.execute(
                "INSERT INTO snapshots(account_key,first_seen_at,captured_at,fingerprint)"
                " VALUES(?,?,?,?) RETURNING id",
                (account, at, at, bytes([i])),
            ).fetchone()[0]
            connection.executemany(
                "INSERT INTO windows VALUES(?,?,?,?,?,?,?)",
                [
                    (row, "codex", 0, "weekly", 10080, 25, captured + 86400),
                    (row, "codex", 1, "short_term", 300, 44 + i * 3, captured + 7200),
                    (row, "other", 0, "short_term", 300, 100, captured + 7200),
                ],
            )
        connection.execute(
            "INSERT INTO snapshots(account_key,first_seen_at,captured_at,fingerprint)"
            " VALUES(?,?,?,?)", ("9" * 64, captured, captured, b"elsewhere")
        )


def seed_adaptive(db, captured):
    with sqlite3.connect(db) as connection:
        owner, = connection.execute("SELECT account_key FROM snapshots WHERE length(fingerprint)=1 ORDER BY id LIMIT 1").fetchone()
        # Insert as a time-ordered prefix, preserving newest-ID semantics.
        current = connection.execute(
            "SELECT s.captured_at, w.window_minutes, w.used_percent, w.resets_at "
            "FROM snapshots s JOIN windows w ON w.snapshot_id=s.id "
            "WHERE s.account_key=? AND w.limit_id='codex' ORDER BY s.id, w.slot", (owner,),
        ).fetchall()
        connection.execute("PRAGMA foreign_keys=ON")  # connection is still outside a write transaction
        connection.execute("DELETE FROM snapshots WHERE account_key=?", (owner,))

        def insert(at, readings):
            row = connection.execute(
                "INSERT INTO snapshots(account_key,first_seen_at,captured_at,fingerprint)"
                " VALUES(?,?,?,?) RETURNING id", (owner, at, at, bytes(str(at), "ascii")),
            ).fetchone()[0]
            for minutes, used, reset in readings:
                slot = int(minutes == 300)
                kind = "short_term" if slot else "weekly"
                connection.execute("INSERT INTO windows VALUES(?,?,?,?,?,?,?)",
                                   (row, "codex", slot, kind, minutes, used, reset))

        for weeks in [3, 2, 1]:
            then = captured // 3600 * 3600 - weeks * 604800
            # Three consecutive complete UTC slots at 12 pp/h.
            for i in range(19):
                insert(then + i * 600, [(300, i * 2, then + 4 * 3600)])
        for i in range(0, len(current), 2):
            at = current[i][0]
            insert(at, [row[1:] for row in current[i:i+2]])


def check(exe, stub, root):
    app = prepare(root, exe, stub)
    configure(app, extra=(
        "weekly_cap_percent=25\nfive_hour_cap_percent=90\n"
        "adaptive_forecast=true\nplan_minutes=30\n"
        "demand_lookback_minutes=60\ndemand_horizon_minutes=120\n"
    ))
    command(app, "quota", "--refresh")
    captured = int(time.time())
    seed(app.quota, captured)
    reading = json.loads(command(app, "quota"))
    forecast = reading["forecast"]
    short = forecast["short_term"]
    assert short["short"]["pp_per_hour"] == short["medium"]["pp_per_hour"] == 18
    assert short["cap_arrival"]["status"] == short["service_arrival"]["status"] == "before_reset"
    assert abs(short["reduction_percent"] - 30.55556) < 0.001
    assert forecast["weekly"]["cap_reached"]
    assert forecast["adaptive_short_term"] is None
    with mcp(app) as ask:
        result = ask("tools/call", {"name": "get_codex_quota_status", "arguments": {}}, 2)
        assert result["structuredContent"]["forecast"]["short_term"]["medium"] == short["medium"]
    seed_adaptive(app.quota, captured)
    trained = json.loads(command(app, "quota"))["forecast"]["adaptive_short_term"]
    assert trained["low"]["used_percent"] <= trained["typical"]["used_percent"] <= trained["high"]["used_percent"]
    assert trained["plan"]["assessed_seconds"] == 1800
    assert abs(sum(b["allowed_pp"] for b in trained["plan"]["blocks"]) - trained["plan"]["budget_pp"]) < 0.001
    # Held-out synthetic future at 12 pp/h. This says nothing about real users.
    actual_at_reset = 89.0
    assert abs(trained["typical"]["used_percent"] - actual_at_reset) < abs(short["projected_used_percent"] - actual_at_reset)
    print("PASS stored history, scenarios, plan reconciliation and synthetic held-out comparison")
    print("PASS CLI and read-only MCP: independent windows, 18 pp/h, cap times, pace cut, adaptive fallback")

    frozen = {
        "weekly": {"usedPercent": 25, "windowDurationMins": 10080, "resetsAt": captured + 86400},
        "short": {"usedPercent": 65, "windowDurationMins": 300, "resetsAt": captured + 7200},
    }
    (app.mode.parent / "forecast.json").write_text(json.dumps(frozen), encoding="ascii")
    app.mode.write_text("forecast", encoding="ascii")
    ui_env = dict(app.env, NO_COLOR="1", COLORTERM="")
    ui = Console(exe, app.home, ui_env, width=98, height=36)
    try:
        ui.key("5", "# observed . forecast | now")
        visible = ui.wait("End at 100%")
        assert "#####" in visible and ". . ." in visible, visible
        alerts = ("Service threshold first 5h", "Voluntary cap reached", "Projected to reach 100%")
        for _ in range(10):
            if all(alert in visible for alert in alerts):
                break
            visible += "\n" + ui.key("\x1b[6~")
        assert all(alert in visible for alert in alerts), visible
        ui.close()
    finally:
        if ui.child.isalive():
            ui.child.close(force=True)
    print("PASS live Demand TUI with fixture refresh and separate service / voluntary alerts")

    # Use a fresh offline instance for legacy navigation and local log coverage.
    env = fixture(root / "tui-logs")
    log = Path(env["CODEX_HOME"]) / "sessions/demo.jsonl"
    rows = [json.loads(line) for line in log.read_text().splitlines()]
    enriched = []
    for i, record in enumerate(rows):
        enriched.extend([
            {"type": "turn_context", "timestamp": record["timestamp"],
             "payload": {"turn_id": record["payload"]["turn_id"],
                         "cwd": "/synthetic/one" if i < 6 else "/synthetic/two"}},
            record,
        ])
    log.write_text("".join(json.dumps(record) + "\n" for record in enriched))
    env["NO_COLOR"] = "1"
    env["COLORTERM"] = ""
    ui = Console(exe, root / "tui-logs", env, width=96, height=34)
    try:
        ui.wait("demo-large")
        ui.key("1", "Range 7 days")
        overview = ui.key("\x1b[C", "Range 30 days")
        assert "[1 Overview]" in overview, overview
        ui.key("2", "[30d]")
        ui.wait("Filter All")
        ui.key("1", "Range 30 days")
        ui.key("\x1b[D", "Range 7 days")
        ui.key("6", "Local token activity")
        ui.wait("? No records")
        ui.key("p", "Filter Codex")
        ui.key("m", "demo-large")
        ui.wait("12 days with records")
        first = ui.key("o", "6 days with records")
        ui.key("o")
        ui.observe(0.2)
        second = ui.wait("6 days with records")
        assert first != second and "/synthetic/" not in second
        ui.key("o", "Project All")
        ui.key("5", "Enable Codex limits")
        ui.key("4", "Time zone")
        ui.key("\x1b", "Enable Codex limits")
        ui.close()
    finally:
        if ui.child.isalive():
            ui.child.close(force=True)
    print("PASS monochrome PTY: Overview and Trend range, Activity filter and missing days, Demand and Settings")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(temp))
