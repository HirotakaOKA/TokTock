"""Exercise quota CLI, read-only MCP and actual keys in a POSIX PTY with synthetic history."""

import datetime as dt
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import time
from zoneinfo import ZoneInfo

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
        # A complete day of weekly observations spans visible dots on a 7d axis.
        for age in range(86400, 4200, -600):
            insert(captured - age, [(10080, 25, captured + 86400)])
        for i in range(0, len(current), 2):
            at = current[i][0]
            insert(at, [row[1:] for row in current[i:i+2]])


def check_month_and_return(ui):
    # The first visit to a group uses its calendar range. Returning remembers 7d.
    ui.key("\x1b[C", "Range Month")
    overview = ui.key("\x1b[B", "Range 30 days")
    assert "[1 Overview]" in overview, overview
    ui.key("2", "[30d]")
    ui.wait("Filter All")
    ui.key("1", "Range 30 days")
    ui.key("\x1b[D", "Range 7 days")


PLOT_START = 7
PLOT_END = 94


def plot_x(at, started_at, ended_at, last_x):
    return int((at - started_at) * last_x / (ended_at - started_at) + 0.5)


def check_plot_dots(dots, projection_x, marker, last_x, first_x=0):
    hidden = {2 * marker, 2 * marker + 1}
    observed = {x for x in dots if x <= projection_x}
    expected_observed = set(range(first_x, projection_x + 1)) - hidden
    assert observed == expected_observed, (projection_x, marker, observed)

    projected = {x for x in dots if x >= projection_x and x not in hidden}
    assert len(projected) >= 2 and max(projected) == last_x, (
        projection_x, marker, projected,
    )
    interior = set(range(min(projected) + 1, max(projected))) - hidden
    assert any(x not in projected for x in interior), (projection_x, marker, projected)


def check_plot_classification():
    projection_x = 4
    marker = 4
    last_x = 13
    assert projection_x < 2 * marker
    dots = set(range(projection_x + 1)) | {5, 10, last_x}
    check_plot_dots(dots, projection_x, marker, last_x)
    try:
        check_plot_dots(dots - {2}, projection_x, marker, last_x)
    except AssertionError:
        pass
    else:
        raise AssertionError("A missing observed dot must fail before the forecast starts")


def check_initial_demand(screen, captured):
    cells = [
        [screen.buffer[y][x].data or " " for x in range(screen.columns)]
        for y in range(screen.lines)
    ]
    display = "\n".join("".join(row) for row in cells)
    specs = (
        ("7d usage (%)", captured - 6 * 86400, captured + 86400, captured - 86400, captured + 86400),
        ("5h usage (%)", captured - 10800, captured + 7200, captured - 4200, captured + 7000),
    )
    last_x = (PLOT_END - PLOT_START) * 2 - 1
    for title, started_at, ended_at, first, end in specs:
        start = next(i for i, row in enumerate(cells) if title in "".join(row))
        rows = cells[start + 1:start + 6]
        assert len(rows) == 5, (title, display)
        plots = []
        for row in rows:
            assert row[0] == "│" and row[6] == "│", (title, display)
            assert row[94] == " " and row[95] == "│", (title, display)
            plot = row[PLOT_START:PLOT_END]
            assert len(plot) == 87, (title, display)
            plots.append(plot)

        marker_lists = [[x for x, ch in enumerate(row) if ch == "|"] for row in plots]
        assert all(len(markers) == 1 for markers in marker_lists), (title, display)
        markers = [markers[0] for markers in marker_lists]
        assert len(set(markers)) == 1, (title, display)
        marker = markers[0]

        dots = set()
        for row in plots:
            for x, ch in enumerate(row):
                bits = ord(ch) - 0x2800 if "\u2800" < ch <= "\u28ff" else 0
                for side, mask in enumerate((0x47, 0xB8)):
                    if bits & mask:
                        dots.add(2 * x + side)

        projection_x = plot_x(captured, started_at, ended_at, last_x)
        assert projection_x <= 2 * marker + 1, (title, projection_x, marker, display)
        first_x = plot_x(first, started_at, ended_at, last_x)
        end_x = plot_x(end, started_at, ended_at, last_x)
        check_plot_dots(dots, projection_x, marker, end_x, first_x)
        labels = "".join(cells[start + 6][PLOT_START:PLOT_END]).split()
        assert len(labels) >= 5, (title, labels)
        separator = "/" if title.startswith("7d") else ":"
        assert all(len(label) == 5 and label[2] == separator for label in labels), labels


def collect_pages(ui, initial, required, limit=10):
    visible = initial
    for _ in range(limit):
        if all(item in visible for item in required):
            return visible
        visible += "\n" + ui.key("\x1b[6~")
    assert all(item in visible for item in required), visible
    return visible


def check_page_limits():
    class Pager:
        sent = 0

        def key(self, key):
            assert key == "\x1b[6~"
            self.sent += 1
            return "warning"

    pager = Pager()
    required = ("reason", "warning")
    collect_pages(pager, "reason warning", required)
    assert pager.sent == 0
    collect_pages(pager, "reason", required)
    assert pager.sent == 1
    pager = Pager()
    try:
        collect_pages(pager, "", required)
    except AssertionError:
        assert pager.sent == 10
    else:
        raise AssertionError("Missing reason must fail after ten pages")


ACTIVITY_VALUES = [
    20_000_000, 12_000_000, 10_000_000, 9_600_000, 8_000_000, 6_400_000,
    5_000_000, 4_000_000, 3_200_000, 1_000_000, 0, 0,
]
ACTIVITY_SYMBOLS = "▂▄▆█"
WEEKDAYS = ("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")
MONTHS = ("Jan", "Feb", "Mar", "Apr", "May", "Jun",
          "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")


def activity_zone():
    for name in ("Asia/Tokyo", "Pacific/Honolulu", "Pacific/Kiritimati"):
        zone = ZoneInfo(name)
        if dt.datetime.now(zone).weekday() != 6:
            return zone
    raise AssertionError("Activity fixture needs a local day other than Sunday")


def activity_amount(value):
    value = int(value)
    magnitude = abs(value)
    if magnitude <= 1_000_000:
        return str(value)
    exponent = min(max((len(str(magnitude)) - 1) // 3 * 3, 6), 18)
    divisor = 10 ** exponent
    rounded = (magnitude * 100 + divisor // 2) // divisor
    if rounded >= 100_000 and exponent < 18:
        exponent += 3
        divisor *= 1000
        rounded = (magnitude * 100 + divisor // 2) // divisor
    suffix = ("M", "G", "T", "P", "E")[exponent // 3 - 2]
    sign = "-" if value < 0 else ""
    return f"{sign}{rounded // 100}.{rounded % 100:02d}{suffix}"


def activity_p95(totals):
    positive = sorted(value for value in totals if value > 0)
    if not positive:
        return None
    scaled = 95 * (len(positive) - 1)
    lower, remainder = divmod(scaled, 100)
    upper = (scaled + 99) // 100
    return positive[lower] + (positive[upper] - positive[lower]) * remainder / 100


def activity_expected(rows, zone, today, provider=None, model=None, project=None):
    first = today - dt.timedelta(days=363)
    days = [[first + dt.timedelta(days=i), 0, 0] for i in range(364)]
    for row_provider, row_model, row_project, time_ms, total in rows:
        if provider is not None and row_provider != provider:
            continue
        if model is not None and row_model != model:
            continue
        if project is not None and row_project != project:
            continue
        day = dt.datetime.fromtimestamp(time_ms / 1000, zone).date()
        if first <= day <= today:
            item = days[(day - first).days]
            item[1] += total
            item[2] += 1
    recorded = sum(events > 0 for _, _, events in days)
    positive = sum(total > 0 for _, total, _ in days)
    peak = max((item for item in days if item[2] > 0), key=lambda item: item[1], default=None)
    return {
        "days": days,
        "recorded": recorded,
        "positive": positive,
        "peak": peak,
        "p95": activity_p95([total for _, total, _ in days]),
    }


def activity_summary(data, filter_name, project=None):
    peak_total = max(total for _, total, _ in data["days"])
    result = [
        "Local token activity",
        f"Filter {filter_name}",
        f"Project {project or 'All'} | o Cycle",
        f"{data['recorded']} days with records | {data['positive']} positive days | "
        f"Peak {activity_amount(peak_total)} tokens",
        "□ No records ░ Zero ▂▄▆█ Positive",
    ]
    p95 = data["p95"]
    if p95 is None:
        result.append("P95 n/a (no positive records)")
    else:
        shown = lambda value: activity_amount(int(value + 0.5))
        result.append(
            f"P95 {shown(p95)} | Thresholds {shown(p95 * 0.25)} / "
            f"{shown(p95 * 0.50)} / {shown(p95 * 0.75)}"
        )
    if data["peak"] is not None:
        result.append(f"Peak day {data['peak'][0].isoformat()}")
    return result


def activity_screen_lines(screen):
    frame_width = min(screen.columns, 96)
    return [
        "".join((screen.buffer[y][x].data or " ") for x in range(2, frame_width - 2))
        for y in range(min(screen.lines, 26))
    ]


def activity_visible_text(screen):
    return " ".join(" ".join(line.split()) for line in activity_screen_lines(screen))


def place_activity_label(line, column, label):
    end = column + len(label)
    if end > len(line) or any(cell != " " for cell in line[column:end]):
        return
    line[column:end] = label


def activity_chart(data, width):
    days = data["days"]
    padding = days[0][0].weekday()
    weeks = (padding + len(days) + 6) // 7
    columns = min(max(width - 4, 1), 53)
    charts = []

    def labels(start, end, month):
        line = [" "] * (end - start)
        first = min(max(start * 7 - padding, 0), len(days) - 1)
        last = min(max(end * 7 - padding, 0), len(days))
        if first >= last:
            return "".join(line)
        keys = [f"{day[0].year:04d}-{day[0].month:02d}" if month else str(day[0].year)
                for day in days]
        values = [MONTHS[day[0].month - 1] if month else str(day[0].year) for day in days]
        entries = [((padding + first) // 7 - start, values[first])]
        entries.extend(
            ((padding + index) // 7 - start, values[index])
            for index in range(first + 1, last)
            if keys[index] != keys[index - 1]
        )
        for column, label in entries:
            place_activity_label(line, column, label)
        return "".join(line)

    for start in range(0, weeks, columns):
        end = min(start + columns, weeks)
        first_index = min(max(start * 7 - padding, 0), len(days) - 1)
        last_index = min(max(end * 7 - padding - 1, 0), len(days) - 1)
        chart = [
            f"{days[first_index][0].isoformat()} to {days[last_index][0].isoformat()}",
            f"    {labels(start, end, False)}",
            f"    {labels(start, end, True)}",
        ]
        for weekday, name in enumerate(WEEKDAYS):
            cells = []
            for week in range(start, end):
                index = week * 7 + weekday - padding
                if not 0 <= index < len(days):
                    cells.append(" ")
                    continue
                _, total, events = days[index]
                if events == 0:
                    cells.append("□")
                elif total == 0:
                    cells.append("░")
                else:
                    p95 = data["p95"]
                    level = 3 if total >= p95 * 0.75 else 2 if total >= p95 * 0.50 \
                        else 1 if total >= p95 * 0.25 else 0
                    cells.append(ACTIVITY_SYMBOLS[level])
            chart.append(f"{name} {''.join(cells)}")
        charts.append(chart)
    return charts


def assert_activity_summary(screen, data, filter_name, project=None):
    visible = activity_visible_text(screen)
    for expected in activity_summary(data, filter_name, project):
        assert expected in visible, (expected, visible)


def wait_activity(ui, data):
    ui.wait(activity_summary(data, "unused")[3])


def assert_activity_chart(screen, data, chart_index):
    lines = activity_screen_lines(screen)
    width = min(screen.columns, 96) - 4
    expected = activity_chart(data, width)[chart_index]
    start = next((i for i, line in enumerate(lines) if line.startswith(expected[0])), None)
    assert start is not None and start + 10 <= len(lines), (expected[0], "\n".join(lines))
    assert lines[start].startswith(expected[0]), (expected[0], lines[start])
    for actual, wanted in zip(lines[start + 1:start + 10], expected[1:]):
        assert actual[:len(wanted)] == wanted, (wanted, actual)
    cells = "".join(line[4:] for line in lines[start + 3:start + 10])
    assert set(cells) <= set(" □░▂▄▆█"), cells


def seed_activity(db, zone):
    today = dt.datetime.now(zone).date()
    with sqlite3.connect(db) as connection:
        records = connection.execute(
            "SELECT id,project_key FROM records "
            "WHERE provider='codex' AND chosen=1 AND covered=0 "
            "ORDER BY time_ms DESC,id DESC"
        ).fetchall()
        assert len(records) == len(ACTIVITY_VALUES), records
        project_keys = {project for _, project in records}
        assert len(project_keys) == 2
        assert all(isinstance(key, str) and len(key) == 32 for key in project_keys)
        for index, ((record_id, _), total) in enumerate(zip(records, ACTIVITY_VALUES)):
            day = today - dt.timedelta(days=index)
            time_ms = int(dt.datetime.combine(day, dt.time(12), zone).timestamp() * 1000)
            model = "demo-large" if index < 8 else "demo-special"
            connection.execute(
                "UPDATE records SET time_ms=?,model=?,input_uncached=?,cache_read=0,"
                "cache_write=0,output=0,reasoning=0,original_total=? WHERE id=?",
                (time_ms, model, total, total, record_id),
            )
        ordered = connection.execute(
            "SELECT time_ms FROM records WHERE provider='codex' AND chosen=1 AND covered=0 "
            "ORDER BY time_ms DESC,id DESC"
        ).fetchall()
        assert len(ordered) == 12
        assert all(left[0] > right[0] for left, right in zip(ordered, ordered[1:]))
        models = connection.execute(
            "SELECT model FROM usage WHERE provider='codex' GROUP BY model "
            "ORDER BY MAX(time_ms) DESC,model"
        ).fetchall()
        assert models[0][0] == "demo-large", models
        projects = connection.execute(
            "SELECT project_key,sum(total) FROM usage "
            "WHERE provider='codex' AND model='demo-large' "
            "GROUP BY project_key ORDER BY 2 DESC,1"
        ).fetchall()
        assert len(projects) == 2 and {row[0] for row in projects} == project_keys, projects
        usage = connection.execute(
            "SELECT provider,model,project_key,time_ms,total FROM usage"
        ).fetchall()
    return today, usage, [row[0] for row in projects]


def check(exe, stub, root):
    app = prepare(root, exe, stub)
    configure(app, extra=(
        "weekly_cap_percent=25\nfive_hour_cap_percent=90\n"
        "adaptive_forecast=true\nplan_minutes=30\n"
        "demand_lookback_minutes=60\ndemand_horizon_minutes=15\n"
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
        visible = ui.key("5", "⠤ observed")
        check_initial_demand(ui.screen, captured)
        required = (
            "End at 100%",
            "+15m 69.5%",
            "+15m 25.0%",
            "Service threshold first 5h",
            "Voluntary cap reached",
            "Projected to reach 100%",
        )
        collect_pages(ui, visible, required)
        ui.close()
    finally:
        if ui.child.isalive():
            ui.child.close(force=True)
    print("PASS live Demand TUI with fixture refresh and separate service / voluntary alerts")

    # A saved rolling range must survive startup even though the default is Today.
    saved = root / "saved-7d"
    saved_env = fixture(saved)
    saved_env.update(NO_COLOR="1", COLORTERM="")
    (saved / "config").mkdir()
    (saved / "config/config.toml").write_text('[ui]\nrange = "7d"\n', encoding="ascii")
    ui = Console(exe, saved, saved_env, width=96, height=34)
    try:
        ui.wait("demo-large")
        ui.key("1", "Range 7 days")
        check_month_and_return(ui)
        ui.close()
    finally:
        if ui.child.isalive():
            ui.child.close(force=True)

    # A fresh home has no saved range. Exercise both calendar and rolling groups.
    home = root / "tui-logs"
    env = fixture(home)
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
    zone = activity_zone()
    config = home / "config/config.toml"
    config.parent.mkdir(parents=True)
    config.write_text(f'[general]\ntimezone = "{zone.key}"\n', encoding="utf-8")
    env["NO_COLOR"] = "1"
    env["COLORTERM"] = ""

    # Complete a genuine import before replacing the temporary database values.
    bootstrap = Console(exe, home, env, width=98, height=40)
    try:
        bootstrap.wait("demo-large")
        bootstrap.close()
    finally:
        if bootstrap.child.isalive():
            bootstrap.child.close(force=True)
    today, usage, projects = seed_activity(home / "data/usage.sqlite3", zone)

    ui = Console(exe, home, env, width=98, height=40)
    try:
        ui.wait("demo-large")
        ui.key("1", "Range Today")
        ui.key("\x1b[C", "Range Week")
        ui.key("\x1b[B", "Range 7 days")
        check_month_and_return(ui)
        ui.key("6", "Local token activity")

        all_data = activity_expected(usage, zone, today)
        wait_activity(ui, all_data)
        assert_activity_summary(ui.screen, all_data, "All")
        assert_activity_chart(ui.screen, all_data, 0)

        codex_data = activity_expected(usage, zone, today, provider="codex")
        assert codex_data["p95"] == 16_400_000.0
        ui.key("p")
        wait_activity(ui, codex_data)
        assert_activity_summary(ui.screen, codex_data, "Codex")
        assert_activity_chart(ui.screen, codex_data, 0)

        ui.resize(36, 52)
        ui.observe(0.2)
        assert_activity_summary(ui.screen, codex_data, "Codex")
        narrow = activity_chart(codex_data, 32)
        assert len(narrow) == 2
        symbols = set("".join(line[4:] for chart in narrow for line in chart[3:]))
        assert set(" □░▂▄▆█") <= symbols, symbols
        assert_activity_chart(ui.screen, codex_data, 0)
        ui.key("\x1b[6~")
        ui.key("\x1b[6~")
        assert_activity_chart(ui.screen, codex_data, 1)
        ui.key("\x1b[5~")
        ui.key("\x1b[5~")
        assert_activity_chart(ui.screen, codex_data, 0)
        ui.resize(98, 40)
        ui.observe(0.2)
        wait_activity(ui, codex_data)

        model_data = activity_expected(
            usage, zone, today, provider="codex", model="demo-large"
        )
        ui.key("m")
        wait_activity(ui, model_data)
        assert_activity_summary(ui.screen, model_data, "Codex / demo-large")
        assert_activity_chart(ui.screen, model_data, 0)

        for project in projects:
            project_data = activity_expected(
                usage, zone, today, provider="codex", model="demo-large", project=project
            )
            ui.key("o")
            wait_activity(ui, project_data)
            assert_activity_summary(ui.screen, project_data, "Codex / demo-large", project)
            assert_activity_chart(ui.screen, project_data, 0)
            assert "/synthetic/" not in ui.contents()
        ui.key("o")
        wait_activity(ui, model_data)
        assert_activity_summary(ui.screen, model_data, "Codex / demo-large")
        assert_activity_chart(ui.screen, model_data, 0)

        ui.key("5", "Enable Codex limits")
        ui.key("4", "Time zone")
        ui.key("\x1b", "Enable Codex limits")
        ui.close()
    finally:
        if ui.child.isalive():
            ui.child.close(force=True)
    print("PASS monochrome PTY: navigation, real Activity cells and filters, Demand and Settings")


if __name__ == "__main__":
    check_plot_classification()
    check_page_limits()
    with tempfile.TemporaryDirectory() as temp:
        check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(temp))
