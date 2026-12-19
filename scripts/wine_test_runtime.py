"""Minimal Wine setup for the bubblewrap CLI transcript test. Never use the real Wine prefix."""

import os
from pathlib import Path
import shutil
import subprocess
import uuid


def mounts(usr, temp):
    usr = usr.resolve(strict=True)
    if usr.name != "usr" or not (usr / "lib/wine/wine64").is_file():
        raise ValueError("Expected a Debian Wine 10 usr tree with lib/wine/wine64")
    options = [] if usr == Path("/usr") else ["--ro-bind", str(usr), str(usr)]
    (temp / "fonts").mkdir()
    for name, value in {
        "passwd": f"demo:x:{os.getuid()}:{os.getgid()}:demo:/tmp:/bin/sh\n",
        "group": f"demo:x:{os.getgid()}:demo\n",
        "hosts": "127.0.0.1 localhost\n::1 localhost\n",
        "nsswitch.conf": "passwd: files\ngroup: files\nhosts: files\n",
    }.items():
        (temp / name).write_text(value, encoding="ascii")
    options.extend(["--ro-bind", str(temp), "/etc", "--ro-bind", "/etc/fonts", "/etc/fonts"])
    options.extend(["--ro-bind", str(Path(__file__).resolve()), "/wine_test_runtime.py"])
    return [*options, "--setenv", "WINE_TEST_USR", str(usr)]


def win(path):
    return "Z:" + str(path).replace("/", "\\")


def prepare(codex):
    if Path(__file__).resolve() != Path("/wine_test_runtime.py") or os.environ.get("HOME") != "/tmp":
        raise RuntimeError("Must run inside the test namespace")
    # Use Codex's existing-installation path. An empty ID can hit Wine's file lock error 33.
    if Path("/tools/codex.exe").is_file():
        (codex / "installation_id").write_text(str(uuid.uuid4()), encoding="ascii")
    usr = Path(os.environ["WINE_TEST_USR"])
    lib = usr / "lib"
    prefix = Path("/tmp/win")
    loader = str(lib / "wine/wine64")
    system = lib / "x86_64-linux-gnu/wine"
    env = dict(
        PATH="/usr/bin:/bin",
        HOME="/tmp",
        USER="demo",
        LANG="C.UTF-8",
        TERM="xterm-256color",
        WINEPREFIX=str(prefix),
        WINEDEBUG="-all",
        WINELOADER=loader,
        WINESERVER=str(lib / "wine/wineserver64"),
        WINEDLLPATH=str(system),
        LD_LIBRARY_PATH=str(system.parent),
        WINEDLLOVERRIDES="mscoree,mshtml,winemenubuilder.exe=",
    )
    dlls = system / "x86_64-windows"
    zlib = usr / "x86_64-w64-mingw32/lib"
    boot = dict(env, WINEPATH=win(dlls) + ";" + win(zlib))
    subprocess.run([loader, "wineboot.exe", "--init"], env=boot, timeout=60, capture_output=True, check=True)
    dest = prefix / "drive_c/windows/system32/zlib1.dll"
    if not dest.is_file():
        shutil.copyfile(next(p / "zlib1.dll" for p in (zlib, dlls) if (p / "zlib1.dll").is_file()), dest)
    return env
