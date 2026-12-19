"""Exercise and restart a 1,000-file first import using the interactive entry point."""

from contextlib import closing
import sqlite3
import time


def wait_for_import(path):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if path.is_file():
            with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True, timeout=1)) as reader:
                if reader.execute("PRAGMA user_version").fetchone()[0]:
                    if reader.execute("SELECT count(*) FROM sources").fetchone()[0] >= 10:
                        return
        time.sleep(0.01)
    raise TimeoutError("initial import did not start")


def interrupt_and_resume(open_ui, db, status):
    if not __debug__:
        raise RuntimeError("Run the test with assertions enabled")
    with open_ui() as ui:
        ui.expect("Loading")
        first_ms = (time.perf_counter() - ui.started) * 1000
        wait_for_import(db)
        keys = {}
        for key, label in [("?", "Keyboard shortcuts"), ("4", "Time zone")]:
            start = time.perf_counter()
            ui.send(key)
            ui.expect(label)
            keys[key] = (time.perf_counter() - start) * 1000
        ui.quit()
    previous = status()
    count = previous["files"]
    assert 10 <= count < 1000 and previous["events"] == 10 * count
    assert previous["total_tokens"] == 1000 * count and previous["last_success_utc"] is None

    with open_ui() as ui:
        ui.expect("bench-model")
        deadline = time.monotonic() + 120
        while time.monotonic() < deadline:
            final = status()
            if final["last_success_utc"]:
                break
            time.sleep(0.15)
        else:
            raise TimeoutError("resume did not complete")
        assert final["files"] == 1000 and final["events"] == 10000 and final["total_tokens"] == 1000000
        assert final["stats"]["unchanged_files"] == count and final["stats"]["updated_files"] == 1000 - count
        ui.quit()
    return dict(
        loading_ms=first_ms,
        key_ms=keys,
        files_at_exit=count,
        skipped_on_restart=final["stats"]["unchanged_files"],
        tokens=final["total_tokens"],
    )
