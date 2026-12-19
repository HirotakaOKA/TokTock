"""Compare MCP boundaries and totals with Python zoneinfo, using only synthetic responses."""

import argparse
import asyncio
import datetime as dt
import json
import os
from pathlib import Path
import subprocess
import tempfile
import zoneinfo

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
import tzdata

from mcp_client import ask


UTC = dt.timezone.utc
FROM = dt.datetime(2025, 12, 31, 23, 13, 17, 314159, tzinfo=UTC)
TO = dt.datetime(2027, 1, 1, 11, 19, 7, 421000, tzinfo=UTC)
DAY = dt.timedelta(days=1)


def fixture(exe, root):
    projects = root / "claude/projects"
    projects.mkdir(parents=True)
    logs = root / "codex/sessions"
    logs.mkdir(parents=True)
    env = {"CODEX_HOME": str(logs.parent), "CLAUDE_CONFIG_DIR": str(projects.parent)}
    responses = []
    with (projects / "year.jsonl").open("w", encoding="utf8") as stream:
        for i in range(1472):
            when = dt.datetime(2025, 12, 31, tzinfo=UTC) + dt.timedelta(hours=i * 6)
            total = 2 + i % 17
            entry = {
                "type": "assistant",
                "timestamp": when.isoformat(),
                "sessionId": "calendar",
                "message": {
                    "id": f"response-{i}",
                    "model": "demo",
                    "usage": {"input_tokens": total - 1, "output_tokens": 1},
                },
            }
            stream.write(json.dumps(entry) + "\n")
            if FROM <= when < TO:
                responses.append((when, total))
    report = subprocess.check_output(
        [exe, "--home", root, "scan", "--json"], cwd=root, env=os.environ | env, timeout=20
    )
    assert json.loads(report)["events"] == 1472
    return env, responses


def intervals(zone, unit):
    day = FROM.astimezone(zone).date() + DAY
    previous = FROM
    while True:
        boundary = dt.datetime.combine(day, dt.time(), tzinfo=zone).astimezone(UTC)
        if boundary >= TO:
            break
        if unit == "day" or (unit == "month" and day.day == 1) or (unit == "week" and day.weekday() == 0):
            yield previous, boundary
            previous = boundary
        day += DAY
    yield previous, TO


def compare(buckets, zone, unit, events):
    index = 0
    for bucket, (start, end) in zip(buckets, intervals(zone, unit), strict=True):
        assert dt.datetime.fromisoformat(bucket["start"]) == start, (zone, unit, start, bucket)
        assert dt.datetime.fromisoformat(bucket["end"]) == end, (zone, unit, end, bucket)
        total = 0
        first = index
        while index < len(events) and events[index][0] < end:
            total += events[index][1]
            index += 1
        assert (bucket["events"], bucket["total"]) == (index - first, total), (zone, unit, start, bucket)
    assert index == len(events)


async def exercise(exe, root):
    zoneinfo.reset_tzpath(())
    names = sorted(zoneinfo.available_timezones())
    env, events = fixture(exe, root)
    params = StdioServerParameters(command=str(exe), args=["--home", str(root), "mcp"], cwd=root, env=env)
    count = 0
    print("Python tzdata", tzdata.__version__, "IANA", tzdata.IANA_VERSION, "zones", len(names))
    async with stdio_client(params) as pipes, ClientSession(*pipes) as client:
        await client.initialize()
        for name in names:
            zone = zoneinfo.ZoneInfo.no_cache(name)
            for unit in ("day", "week", "month"):
                fields = {
                    "from": FROM.isoformat(),
                    "to": TO.isoformat(),
                    "timezone": name,
                    "granularity": unit,
                }
                try:
                    reply = await ask(client, "get_usage_timeseries", **fields)
                except AssertionError as error:
                    raise AssertionError((name, unit)) from error
                compare(reply["buckets"], zone, unit, events)
                count += len(reply["buckets"])
    print(f"PASS {count} calendar buckets across {len(names)} zones, {len(events)} responses per query")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    args = parser.parse_args()
    if not __debug__:
        parser.error("run with assertions enabled")
    with tempfile.TemporaryDirectory() as directory:
        asyncio.run(exercise(args.exe.resolve(), Path(directory)))
