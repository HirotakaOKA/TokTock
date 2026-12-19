"""Test Windows movement and focus records in a fresh pseudo-console with synthetic data."""

from contextlib import ExitStack
import ctypes as c
from ctypes import wintypes as w
from pathlib import Path
from types import SimpleNamespace
import subprocess
import sys
import tempfile
import time

from build import ARCHIVE, ROOT
from conpty import Interactive, api, check, close
from smoke import Portable, require


class Mouse(c.Structure):
    _fields_ = [
        ("x", w.SHORT),
        ("y", w.SHORT),
        ("buttons", w.DWORD),
        ("modifiers", w.DWORD),
        ("flags", w.DWORD),
    ]


class Payload(c.Union):
    _fields_ = [("mouse", Mouse), ("focus", w.BOOL)]


class Record(c.Structure):
    _fields_ = [("kind", w.WORD), ("data", Payload)]


def exercise_child(exe, with_events):
    # This helper and the extracted TUI share only the pseudo-console created by the test.
    open_input = api(
        "CreateFileW", w.HANDLE, w.LPCWSTR, w.DWORD, w.DWORD, w.LPVOID, w.DWORD, w.DWORD, w.HANDLE
    )
    put = api("WriteConsoleInputW", w.BOOL, w.HANDLE, w.LPVOID, w.DWORD, w.LPVOID)
    records = [
        ("outside", Record(2, Payload(mouse=Mouse(81, 21, 0, 0, 1)))),
        ("inside", Record(2, Payload(mouse=Mouse(4, 1, 0, 0, 1)))),
        ("blur", Record(16, Payload(focus=False))),
        ("focus", Record(16, Payload(focus=True))),
    ]
    with open("CONIN$", "rb", buffering=0) as reader, open("CONOUT$", "wb", buffering=0) as writer:
        handle = open_input("CONIN$", 0xC0000000, 3, None, 3, 0, None)
        check(handle != w.HANDLE(-1).value)
        try:
            with subprocess.Popen([exe], stdin=reader, stdout=writer, stderr=writer) as child:
                try:
                    if not with_events:
                        Path("tui.pid").write_text(str(child.pid), encoding="ascii")
                        return child.wait()
                    for name, event in records:
                        flag = Path(name)
                        while not flag.is_file():
                            if child.poll() is not None:
                                return child.returncode
                            time.sleep(0.02)
                        sent = w.DWORD()
                        check(put(handle, c.byref(event), 1, c.byref(sent)))
                        require(sent.value == 1, "console record was not accepted")
                        flag.unlink()
                    return child.wait(timeout=35)
                finally:
                    if child.poll() is None:
                        child.terminate()
        finally:
            close(handle)


def send(cwd, name):
    flag = cwd / name
    flag.touch(exist_ok=False)
    stop = time.monotonic() + 5
    while flag.exists() and time.monotonic() < stop:
        time.sleep(0.02)
    require(not flag.exists(), f"{name} event was not delivered")


def stays_hidden(ui, token, seconds):
    try:
        ui.expect(token, seconds)
    except TimeoutError:
        return
    raise RuntimeError(f"unexpected transition to {token!r}")


def console_helper(app, with_events):
    mode = "--driver" if with_events else "--bridge"
    return SimpleNamespace(
        exe=sys.executable,
        cmd=[sys.executable, "-X", "utf8", str(Path(__file__).resolve()), mode, str(app.exe)],
        cwd=app.cwd,
        env=app.env,
    )


def exercise(app):
    with ExitStack() as stack:
        ui = Interactive(console_helper(app, True), stack)
        ui.expect("今月")
        try:
            send(app.cwd, "outside")
            stays_hidden(ui, "[1概況]", 1)
            send(app.cwd, "inside")
            ui.expect("[1概況]")
            print("PASS  Windows movement outside and inside the widget")
            send(app.cwd, "blur")
            stays_hidden(ui, "Enter詳細", 9)
            send(app.cwd, "focus")
            ui.expect("Enter詳細", 12)
            print("PASS  Windows focus loss, return and idle collapse")
        finally:
            ui.quit()


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] in ("--driver", "--bridge"):
        raise SystemExit(exercise_child(sys.argv[2], sys.argv[1] == "--driver"))
    with tempfile.TemporaryDirectory() as temp:
        exercise(Portable(Path(temp), ROOT / "dist" / (ARCHIVE + ".zip")))
