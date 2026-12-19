"""Check the first-key cost of the host pseudo-console, without launching TokTock."""

from contextlib import ExitStack
import json
import os
from pathlib import Path
import sys
import tempfile
import time
from types import SimpleNamespace


def echo():
    import msvcrt

    with open("CONOUT$", "wb", buffering=0) as screen:
        screen.write(b"echo-ready")
        for key in "12d?":
            if msvcrt.getwch() != key:
                return 1
            screen.write(b"heard-" + key.encode())
        return int(msvcrt.getwch() != "q")


def measure(directory):
    from conpty import Interactive

    env = {
        k: v
        for k, v in os.environ.items()
        if k.upper() in {"WINDIR", "SYSTEMROOT", "TEMP", "TMP", "SYSTEMDRIVE", "COMSPEC", "PATH"}
    }
    app = SimpleNamespace(
        exe=sys.executable,
        cmd=[sys.executable, "-X", "utf8", str(Path(__file__).resolve()), "--echo"],
        cwd=directory,
        env=env,
    )
    series = []
    for _ in range(6):
        with ExitStack() as cleanup:
            console = Interactive(app, cleanup)
            console.expect("echo-ready")
            row = []
            for key in "12d?":
                start = time.perf_counter()
                console.send(key)
                console.expect("heard-" + key)
                row.append(round((time.perf_counter() - start) * 1000, 3))
            series.append(row)
            console.quit()
    print(json.dumps({"echo_key_ms": series}))


if __name__ == "__main__":
    if sys.argv[1:] == ["--echo"]:
        raise SystemExit(echo())
    with tempfile.TemporaryDirectory() as tmp:
        measure(tmp)
