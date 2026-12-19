"""Synthetic sessions for both the Linux and Windows performance checks."""

import datetime as dt
import json


def usage(session, rev):
    event = dict(
        type="assistant",
        sessionId=f"session-{session}",
        isSidechain=False,
        requestId=f"request-{session}-{rev}",
        timestamp=dt.datetime.now(dt.timezone.utc).isoformat(),
        message=dict(
            id=f"msg-{session}-{rev}",
            model="bench-model",
            stop_reason="end_turn",
            usage=dict(
                input_tokens=57, cache_read_input_tokens=23, cache_creation_input_tokens=10, output_tokens=10
            ),
        ),
    )
    return (json.dumps(event) + "\n").encode()


def populate(projects, n, kib=0):
    ignored = b'{"type":"system","padding":"' + b"x" * 16354 + b'"}\n'
    total = 0
    for i in range(n):
        path = projects / f"s{i}.jsonl"
        with path.open("wb") as file:
            for j in range(10):
                file.write(usage(i, j))
            for _ in range(kib // 16):
                file.write(ignored)
            total += file.tell()
    return total


def repeated_usage(i):
    at = (dt.datetime(2026, 1, 1, tzinfo=dt.timezone.utc) + dt.timedelta(seconds=i)).isoformat()
    delta = dict(
        input_tokens=97,
        cached_input_tokens=57,
        cache_write_input_tokens=11,
        output_tokens=3,
        reasoning_output_tokens=2,
        total_tokens=100,
    )
    total = {k: v * (i + 1) for k, v in delta.items()}
    info = dict(total_token_usage=total, last_token_usage=delta)
    rows = [] if i else [("session_meta", dict(id="alpha", source="cli"))]
    rows.append(("event_msg", dict(type="token_count", model="demo", info=info)))
    rows.append(
        ("token_usage_record", dict(thread_id="alpha", response_id=f"r{i}", model="demo", usage=delta))
    )
    return b"".join((json.dumps(dict(type=t, timestamp=at, payload=p)) + "\n").encode() for t, p in rows)
