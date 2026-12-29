"""Exercise the native window from an extracted portable ZIP on Windows."""

from contextlib import ExitStack, contextmanager
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time
import tomllib
import zlib

from build import ARCHIVE, ROOT
from conpty import Interactive
from console_events import console_helper
from performance import idle
from smoke import Portable, require

user = c.WinDLL("user32", use_last_error=True)
gdi = c.WinDLL("gdi32", use_last_error=True)
kernel = c.WinDLL("kernel32", use_last_error=True)


def api(lib, name, result, *args):
    func = getattr(lib, name)
    func.argtypes = args
    func.restype = result
    return func


hwnd = w.HWND
ptr = c.c_void_p
longptr = c.c_ssize_t
rect = c.POINTER(w.RECT)
find = api(user, "FindWindowW", hwnd, w.LPCWSTR, w.LPCWSTR)
pid = api(user, "GetWindowThreadProcessId", w.DWORD, hwnd, c.POINTER(w.DWORD))
visible = api(user, "IsWindowVisible", w.BOOL, hwnd)
bounds = api(user, "GetWindowRect", w.BOOL, hwnd, rect)
style = api(user, "GetWindowLongPtrW", longptr, hwnd, c.c_int)
resize = api(user, "SetWindowPos", w.BOOL, hwnd, hwnd, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT)
post = api(user, "PostMessageW", w.BOOL, hwnd, w.UINT, w.WPARAM, w.LPARAM)
send = api(user, "SendMessageW", w.LPARAM, hwnd, w.UINT, w.WPARAM, w.LPARAM)
class_value = api(user, "GetClassLongPtrW", w.WPARAM, hwnd, c.c_int)
extract_icon = api(c.WinDLL("shell32"), "ExtractIconExW", w.UINT, w.LPCWSTR,
                   c.c_int, ptr, ptr, w.UINT)
dc = api(user, "GetDC", w.HDC, hwnd)
release_dc = api(user, "ReleaseDC", c.c_int, hwnd, w.HDC)
compatible_dc = api(gdi, "CreateCompatibleDC", w.HDC, w.HDC)
compatible_bmp = api(gdi, "CreateCompatibleBitmap", w.HBITMAP, w.HDC, c.c_int, c.c_int)
select = api(gdi, "SelectObject", w.HANDLE, w.HDC, w.HANDLE)
delete = api(gdi, "DeleteObject", w.BOOL, w.HANDLE)
delete_dc = api(gdi, "DeleteDC", w.BOOL, w.HDC)
blit = api(gdi, "BitBlt", w.BOOL, w.HDC, c.c_int, c.c_int, c.c_int, c.c_int, w.HDC, c.c_int, c.c_int, w.DWORD)
dibits = api(gdi, "GetDIBits", c.c_int, w.HDC, w.HBITMAP, w.UINT, w.UINT, ptr, ptr, w.UINT)
open_process = api(kernel,"OpenProcess",w.HANDLE,w.DWORD,w.BOOL,w.DWORD)
close_handle = api(kernel,"CloseHandle",w.BOOL,w.HANDLE)


def observe(predicate, label, seconds=12):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = predicate()
        if result:
            return result
        time.sleep(0.02)
    raise AssertionError(label)


def window_rect(window):
    value = w.RECT()
    require(bounds(window, c.byref(value)), "could not read desktop geometry")
    return (value.left, value.top, value.right-value.left, value.bottom-value.top)


def change(window, message, parameter=0, data=0):
    require(post(window, message, parameter, data), "failed to send test window input")


@contextmanager
def desktop(app, *args):
    start = time.perf_counter()
    with subprocess.Popen([str(app.exe), *args], cwd=app.cwd, env=app.env,
                          creationflags=subprocess.CREATE_NO_WINDOW) as process:
        def match():
            require(process.poll() is None, "native app exited before opening a window")
            window = find("TokTock.Desktop", "TokTock Desktop")
            owner = w.DWORD()
            return window if window and visible(window) and pid(window, c.byref(owner)) and owner.value == process.pid else None
        try:
            window = observe(match, "desktop window was never visible")
            latency = (time.perf_counter()-start)*1000
            yield (window, process.pid, latency)
            change(window, 0x10)  # WM_CLOSE
            require(process.wait(timeout=12) == 0, "desktop did not exit cleanly")
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=10)


def screen_png(window, output):
    # Capture the real screen pixels for this app's window. Hosted desktops
    # can be black or occluded. Such captures are unsuitable as evidence.
    x, y, cols, rows = window_rect(window)
    screen = dc(None)
    canvas = compatible_dc(screen)
    bitmap = compatible_bmp(screen, cols, rows)
    require(screen and canvas and bitmap, "cannot allocate screenshot")
    try:
        old = select(canvas, bitmap)
        copied = blit(canvas, 0, 0, cols, rows, screen, x, y, 0x40CC0020)
        select(canvas, old)
        info = c.create_string_buffer(struct.pack("<IiiHHIIiiII",40,cols,-rows,1,32,0,0,0,0,0,0))
        pixels = c.create_string_buffer(cols*rows*4)
        if not copied or dibits(canvas,bitmap,0,rows,pixels,info,0) != rows:
            return False
        raw = pixels.raw
        if len(set(raw[::4])) < 16:
            return False
        # PNG RGB scanlines directly from the screenshot's BGRA pixels.
        scanlines = bytearray()
        for y in range(rows):
            row = raw[y*cols*4:(y+1)*cols*4]
            scanlines.append(0)
            rgb = bytearray(cols*3)
            rgb[::3], rgb[1::3], rgb[2::3] = row[2::4], row[1::4], row[::4]
            scanlines.extend(rgb)
        def chunk(kind, body):
            return struct.pack(">I",len(body))+kind+body+struct.pack(">I",zlib.crc32(kind+body))
        output.write_bytes(b"\x89PNG\r\n\x1a\n"
                           + chunk(b"IHDR",struct.pack(">IIBBBBB",cols,rows,8,2,0,0,0))
                           + chunk(b"IDAT",zlib.compress(scanlines))
                           + chunk(b"IEND",b""))
        return True
    finally:
        delete(bitmap)
        delete_dc(canvas)
        release_dc(None,screen)


def verify(app):
    preference = app.home / "config/desktop.toml"
    require(extract_icon(str(app.exe), -1, None, None, 0) >= 1,
            "portable executable has no Windows icon resource")
    app.cfg.parent.mkdir(parents=True, exist_ok=True)
    app.cfg.write_text("[ui]\nhover_expand = false\n", encoding="utf-8")
    with desktop(app) as (window, process, startup):
        for kind, class_property in [(0, -34), (1, -14)]:
            require(send(window, 0x7F, kind, 0) or class_value(window, class_property),
                    "desktop window has no custom icon for a required size")
        # Use the native command with neither a console nor an attached terminal.
        observe(lambda: app.db.is_file(), "desktop did not start the shared collector")
        before = window_rect(window)
        new_size = (max(650,before[2]-80),max(450,before[3]-50))
        standard = (before[0] + 10, before[1] + 10, *new_size)
        require(resize(window, None, *standard, 0x0014), "move and resize failed")
        observe(lambda: window_rect(window) == standard, "client geometry did not change")

        def finished():
            try:
                collection = app.json("doctor", "--json")["collection"]
                return collection if collection.get("last_success_utc") else None
            except (RuntimeError, KeyError):
                return None
        report = observe(finished, "desktop synthetic scan did not complete")
        require(report["total_tokens"] == 2727, "desktop and CLI disagree on the synthetic usage")
        change(window, 0x102, ord("1"))  # WM_CHAR opens Overview through the shared key handler.
        expanded = window_rect(window)
        change(window, 0x100, 0x1B)  # Escape selects the shared Compact page.
        observe(lambda: window_rect(window)[3] < expanded[3], "Compact page did not shrink the window")
        change(window, 0x100, 0x0D)  # Enter returns to Overview.

        def overview_bounds():
            current = window_rect(window)
            return current if current[2] == expanded[2] and current[3] >= expanded[3] else None

        observe(overview_bounds, "Overview did not restore the expanded window")
        change(window, 0x102, ord(" "))  # Pin the page before capturing or measuring it.
        out = ROOT / "dist" / "TokTock-desktop-synthetic.png"
        capture = screen_png(window,out)
        print(f"Desktop screenshot captured: {capture}")
        # Clicking the title space initiates move. Menu and close stay client area.
        edge_x, edge_y, _, _ = window_rect(window)
        data = ((edge_y+15)&65535)<<16 | ((edge_x+45)&65535)
        require(send(window,0x84,0,data) == 2, "frameless drag region not available")
        handle = open_process(0x100000 | 0x0400 | 0x0010, False, process)
        require(handle, "could not measure desktop process")
        try:
            desktop_metrics = idle(handle,15,1)
        finally:
            close_handle(handle)
        # Fit Overview once its content arrives. Save the settled geometry that
        # the application will persist as it leaves Standard for Compact.
        standard = window_rect(window)
        new_size = standard[2:]
        change(window,0x100,0x77)  # F8
        observe(lambda: window_rect(window)[2:] != new_size, "Compact profile was not selected")
        change(window,0x100,0x78)  # F9
        observe(lambda: style(window,-20) & 8, "Overlay is not topmost")
        change(window,0x312,2)    # WM_HOTKEY from the registered interaction shortcut
        observe(lambda: style(window,-20) & 0x8000020 == 0x8000020, "Overlay did not enter non-activating click-through")
        left, top, _, _ = window_rect(window)
        center = ((top + 15) & 65535) << 16 | ((left + 45) & 65535)
        require(send(window, 0x84, 0, center) == -1, "click-through hit test was not transparent")
        require(send(window, 0x21, 0, 0) == 3, "passive overlay can activate on click")
        change(window,0x312,1)
        observe(lambda: not visible(window), "global mode did not hide the overlay")
        change(window,0x312,2)
        observe(lambda: visible(window) and style(window,-20) & 0x8000020 == 0,
                "restore-input hotkey did not recover the hidden overlay")
    prefs = tomllib.loads(preference.read_text(encoding="utf-8"))
    require(prefs["mode"] == "overlay", "last mode was not saved")
    profiles = prefs["profiles"]
    require(profiles[0]["positioned"] and abs(profiles[0]["width"] - 900) < 450, "geometry was not saved")
    profiles_path = preference.read_text(encoding="utf-8")
    last_x = f'x = {profiles[2]["x"]}'
    offset = profiles_path.rindex(last_x)
    preference.write_text(profiles_path[:offset]+profiles_path[offset:].replace(last_x,"x = -200000",1), encoding="utf-8")
    with desktop(app, "desktop") as (window, _, _):
        require(window_rect(window)[0] > -200000, "off-screen restore failed")
        require(style(window,-20) & 8, "overlay mode was not restored")
        change(window, 0x100, 0x76)  # F7
        observe(lambda: window_rect(window) == standard,
                f"Standard geometry was not restored to {standard!r}")
    with ExitStack() as stack:
        terminal = Interactive(console_helper(app),stack)
        terminal.expect("Enter Details")
        term_startup = (time.perf_counter()-terminal.started)*1000
        terminal.send(" ")
        terminal.expect("[1Overview]")
        handle = open_process(0x100000|0x0400|0x0010, False,
                              int((app.cwd/"tui.pid").read_text(encoding="ascii")))
        require(handle,"could not measure terminal process")
        try:
            terminal_metrics = idle(handle,15,1)
        finally:
            close_handle(handle)
        terminal.quit()
    print("PASS native desktop launch, resize, Mode and placement recovery, and overlay hotkey recovery")
    print(json.dumps(dict(desktop_visible_ms=startup, terminal_visible_ms=term_startup,
                          desktop=desktop_metrics, terminal=terminal_metrics,
                          duration_seconds=15, gpu="not measured"), sort_keys=True))


if __name__ == "__main__":
    path = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "dist" / (ARCHIVE+".zip")
    with tempfile.TemporaryDirectory() as temp:
        verify(Portable(Path(temp),path))
