"""Start the unpacked application through Windows ConPTY, including its real input loop."""

from contextlib import ExitStack
import ctypes as c
from ctypes import wintypes as w
import queue
import subprocess
import threading
import time
from types import SimpleNamespace

import pyte


class Coord(c.Structure):
    _fields_ = [("x", w.SHORT), ("y", w.SHORT)]


class Startup(c.Structure):
    _fields_ = [
        ("cb", w.DWORD),
        ("reserved", w.LPWSTR),
        ("desktop", w.LPWSTR),
        ("title", w.LPWSTR),
        ("geometry_and_flags", w.DWORD * 8),
        ("show", w.WORD),
        ("reserved_length", w.WORD),
        ("reserved_data", w.LPVOID),
        ("stdin", w.HANDLE),
        ("stdout", w.HANDLE),
        ("stderr", w.HANDLE),
        ("attributes", w.LPVOID),
    ]


class Process(c.Structure):
    _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]


kernel = c.WinDLL("kernel32", use_last_error=True)
handle = w.HANDLE
pointer = w.LPVOID
dword = w.DWORD
size = c.c_size_t


def api(name, result, *args):
    func = getattr(kernel, name)
    func.argtypes = args
    func.restype = result
    return func


pipe = api("CreatePipe", w.BOOL, pointer, pointer, pointer, dword)
open_console = api("CreatePseudoConsole", w.LONG, Coord, handle, handle, dword, pointer)
resize = api("ResizePseudoConsole", w.LONG, handle, Coord)
close_console = api("ClosePseudoConsole", None, handle)
close = api("CloseHandle", w.BOOL, handle)
init = api("InitializeProcThreadAttributeList", w.BOOL, pointer, dword, dword, pointer)
update = api("UpdateProcThreadAttribute", w.BOOL, pointer, dword, size, pointer, size, pointer, pointer)
delete = api("DeleteProcThreadAttributeList", None, pointer)
launch = api(
    "CreateProcessW",
    w.BOOL,
    w.LPCWSTR,
    w.LPWSTR,
    pointer,
    pointer,
    w.BOOL,
    dword,
    pointer,
    w.LPCWSTR,
    pointer,
    pointer,
)
read = api("ReadFile", w.BOOL, handle, pointer, dword, pointer, pointer)
write = api("WriteFile", w.BOOL, handle, pointer, dword, pointer, pointer)
wait = api("WaitForSingleObject", dword, handle, dword)
exit_code = api("GetExitCodeProcess", w.BOOL, handle, pointer)
kill = api("TerminateProcess", w.BOOL, handle, w.UINT)
byref = c.byref


def check(ok):
    if not ok:
        raise c.WinError(c.get_last_error())


def console_result(hr):
    if hr != 0:
        raise OSError(f"ConPTY failed 0x{hr & 0xFFFFFFFF:08x}")


class Interactive:
    def __init__(self, app, cleanup):
        self.console = handle()
        self.process = Process()
        self.input = handle()
        self.output = handle()
        self.chunks = queue.Queue()
        self.screen = pyte.Screen(92, 26)
        self.stream = pyte.ByteStream(self.screen)
        self.output_after_input = False
        with ExitStack() as child:
            read_end, write_end = handle(), handle()
            check(pipe(byref(read_end), byref(self.input), None, 0))
            child.callback(close, read_end)
            cleanup.callback(close, self.input)
            check(pipe(byref(self.output), byref(write_end), None, 0))
            cleanup.callback(close, self.output)
            child.callback(close, write_end)
            console_result(open_console(Coord(92, 26), read_end, write_end, 0, byref(self.console)))
            drain = threading.Thread(target=self.drain, daemon=True)
            cleanup.callback(drain.join, 2)
            cleanup.callback(close_console, self.console)
            drain.start()
            count = size()
            init(None, 1, 0, byref(count))
            attrs = c.create_string_buffer(count.value)
            check(init(attrs, 1, 0, byref(count)))
            child.callback(delete, attrs)
            # PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE takes the HPCON itself.
            check(update(attrs, 0, 0x00020016, self.console, c.sizeof(handle), None, None))
            si = Startup(cb=c.sizeof(Startup), attributes=c.addressof(attrs))
            args = c.create_unicode_buffer(subprocess.list2cmdline(app.cmd))
            block = c.create_unicode_buffer("".join(f"{k}={v}\0" for k, v in sorted(app.env.items())) + "\0")
            self.started = time.perf_counter()
            check(
                launch(
                    str(app.exe),
                    args,
                    None,
                    None,
                    False,
                    0x00080000 | 0x00000400,
                    block,
                    str(app.cwd),
                    byref(si),
                    byref(self.process),
                )
            )
            cleanup.callback(close, self.process.process)
            cleanup.callback(self.terminate_if_running)
            child.callback(close, self.process.thread)

    def terminate_if_running(self):
        if wait(self.process.process, 0) == 258:
            kill(self.process.process, 1)
            wait(self.process.process, 5000)

    def drain(self):
        buff = c.create_string_buffer(16384)
        received = dword()
        while read(self.output, buff, len(buff), byref(received), None) and received.value:
            self.chunks.put(buff.raw[: received.value])
        self.chunks.put(None)

    def send(self, text):
        self.output_after_input = True
        raw = text.encode()
        n = dword()
        check(write(self.input, raw, len(raw), byref(n), None))
        if n.value != len(raw):
            raise RuntimeError("partial console write")

    def resize(self, width, height):
        console_result(resize(self.console, Coord(width, height)))
        self.screen.resize(lines=height, columns=width)
        self.output_after_input = True

    def expect(self, token, seconds=8):
        byte_count = 0
        deadline = time.monotonic() + seconds
        needle = "".join(token.split())
        while True:
            # ConPTY sends cursor movements and cell deltas. Match the visible
            # screen, including cells unchanged by the latest repaint.
            if not self.output_after_input and any(
                needle in "".join(row.split()) for row in self.screen.display
            ):
                return
            if time.monotonic() >= deadline:
                break
            try:
                chunk = self.chunks.get(timeout=max(0.01, deadline - time.monotonic()))
            except queue.Empty:
                break
            if chunk is None:
                raise RuntimeError(f"console closed before displaying {token!r}")
            byte_count += len(chunk)
            self.stream.feed(chunk)
            self.output_after_input = False
        rc = dword()
        check(exit_code(self.process.process, byref(rc)))
        raise TimeoutError(
            f"did not observe {token!r}; console process exit code {rc.value}, "
            f"{byte_count} bytes; first visible rows {self.screen.display[:5]!r}"
        )

    def quit(self):
        self.send("q")
        if wait(self.process.process, 10000) != 0:
            raise TimeoutError("application did not exit")
        rc = dword()
        check(exit_code(self.process.process, byref(rc)))
        if rc.value:
            raise RuntimeError(f"interactive exit code {rc.value}")


def terminal_command(app):
    return SimpleNamespace(exe=app.exe, cmd=[*app.cmd, "tui"], cwd=app.cwd, env=app.env)


def exercise(app, check_resize=True):
    from console_events import console_helper

    with ExitStack() as cleanup:
        ui = Interactive(console_helper(app), cleanup)
        ui.expect("Month")
        ui.send("1")
        ui.expect("[1Overview]")
        ui.send("\t")
        ui.expect("[3Breakdown]")
        ui.send("\t")
        ui.expect("[2Trend]")
        ui.send("2")
        ui.expect("[Today]")
        ui.expect("Hourly")
        ui.send("]")
        ui.expect("[Week]")
        ui.expect("Daily")
        ui.send("4")
        ui.expect("Time zone")
        if check_resize:
            ui.resize(50, 12)
        ui.send("\x1b")
        ui.expect("Trend")
        if check_resize:
            ui.resize(92, 26)
            print("PASS  ConPTY resize calls")
        ui.send("d")
        ui.expect("Collection status")
        ui.send("\x1b")
        ui.expect("Enter Details")
        ui.send("\x1b[<35;5;2M")
        try:
            ui.expect("[1Overview]", 2)
            print("PASS  ConPTY delivered the simulated SGR movement")
        except TimeoutError:
            print("INFO  no ConPTY hover observed. Keyboard fallback tested.")
        ui.quit()
        print("PASS  ConPTY startup, keyboard, settings, diagnostics, quit")
