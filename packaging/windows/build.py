"""Build the portable Windows release. Run with Python 3.11+ from a clean checkout."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo


ROOT = Path(__file__).resolve().parents[2]
ARCHIVE = "TokTock-Windows-x64"
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
DOCS = [
    "README.md",
    "documentation.md",
    "docs/MCP_CONTRACT.md",
    "docs/UPDATES.md",
    "docs/LOG_FORMAT_RESEARCH.md",
    "docs/DESIGN_SYSTEM.md",
    "docs/ARCHITECTURE.md",
    "docs/ACCEPTANCE.md",
    "docs/PERFORMANCE.md",
]


def output(*args):
    return subprocess.check_output(args, cwd=ROOT).decode("utf-8").strip()


def check_imports(exe, target):
    if target.endswith("-gnu"):
        headers = output("objdump", "-p", exe)
        names = re.findall(r"(?im)^\s*DLL Name:\s*(\S+\.dll)\s*$", headers)
    else:
        installer = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer"
        location = output(
            installer / "vswhere.exe",
            "-utf8",
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ).lstrip("\ufeff")
        if not location:
            raise RuntimeError("Visual C++ build tools not found")
        tools = Path(location) / "VC/Tools/MSVC"
        dumpbin = max(tools.glob("*/bin/Hostx64/x64/dumpbin.exe"))
        data = subprocess.check_output([dumpbin, "/nologo", "/dependents", exe])
        names = re.findall(r"(?im)^\s*(\S+\.dll)\s*$", data.decode("ascii", errors="replace"))
    verify_imports(names)
    print("PE imports: " + ", ".join(sorted(names, key=str.lower)))


def verify_imports(names):
    imports = {name.lower() for name in names}
    system = {
        "advapi32.dll",
        "bcrypt.dll",
        "bcryptprimitives.dll",
        "comctl32.dll",
        "crypt32.dll",
        "d2d1.dll",
        "dbghelp.dll",
        "dwrite.dll",
        "gdi32.dll",
        "kernel32.dll",
        "kernelbase.dll",
        "msvcrt.dll",
        "ntdll.dll",
        "ole32.dll",
        "oleaut32.dll",
        "psapi.dll",
        "rpcrt4.dll",
        "secur32.dll",
        "shell32.dll",
        "shlwapi.dll",
        "ucrtbase.dll",
        "user32.dll",
        "userenv.dll",
        "version.dll",
        "winmm.dll",
        "ws2_32.dll",
    }
    unexpected = [lib for lib in imports - system if not re.fullmatch(r"api-ms-win-[a-z0-9-]+\.dll", lib)]
    if "kernel32.dll" not in imports or unexpected:
        raise ValueError(f"Missing kernel32 or unexpected PE imports: {unexpected}")


def build(target, cross):
    home = Path.home()
    aliases = [
        (ROOT, "toktock"),
        (Path(os.environ.get("CARGO_HOME", home / ".cargo")), "cargo"),
        (Path(output("rustc", "--print", "sysroot")), "rust"),
        (home, "home"),
    ]
    flags = []
    for directory, alias in aliases:
        for spelling in dict.fromkeys([str(directory), directory.as_posix()]):
            flags.append(f"--remap-path-prefix={spelling}={alias}")
    if not cross:
        flags += ["-C", "target-feature=+crt-static"]
    env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    command = [
        "cargo",
        "zigbuild" if cross else "build",
        "--release",
        "--locked",
        "--target",
        target,
        "--bin",
        "toktock",
    ]
    subprocess.run(command, env=env, cwd=ROOT, check=True)
    return ROOT / "target" / target / "release/toktock.exe"


def licenses(target):
    data = json.loads(
        output("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target)
    )
    packages = sorted(data["packages"], key=lambda x: (x["name"], x["version"]))
    entries = {}
    for package in packages:
        if package["id"] == data["resolve"]["root"]:
            continue
        folder = Path(package["manifest_path"]).parent
        if (package["name"], package["version"]) == ("winapi-x86_64-pc-windows-gnu", "0.4.0"):
            # The import-library crate omits the license files from its parent repository.
            parent = next(p for p in packages if p["name"] == "winapi" and p["version"] == "0.3.9")
            if (package["repository"], package["license"]) != (parent["repository"], parent["license"]):
                raise ValueError("Unexpected winapi attribution")
            folder = Path(parent["manifest_path"]).parent
        files = sorted(
            f
            for f in folder.iterdir()
            if f.is_file()
            and f.name.lower().startswith(("license", "licence", "copying", "notice", "unlicense"))
        )
        if package["name"] == "zstd-sys":
            files.append(folder / "zstd/LICENSE")
        if not files:
            raise RuntimeError("No bundled notice found for " + package["name"])
        for file in files:
            content = file.read_text(encoding="utf-8-sig").strip()
            if not content:
                raise RuntimeError("Empty notice for " + package["name"])
            title = f"{package['name']} {package['version']} ({package['license']}) - {file.relative_to(folder).as_posix()}"
            entries.setdefault(content, []).append(title)
    record = [
        "Third-party notices",
        "Included crates and build dependencies",
        "SQLite is in the public domain. https://www.sqlite.org/copyright.html",
    ]
    for body, names in entries.items():
        record.append("\n".join(names) + "\n\n" + body)
    rust = Path(output("rustc", "--print", "sysroot")) / "share/doc/rust/COPYRIGHT-library.html"
    record.append(rust.read_text(encoding="utf-8"))
    if target.endswith("-gnu"):
        import ziglang

        zig = Path(ziglang.__file__).parent
        for label, path in [("Zig", zig / "LICENSE"), ("mingw-w64", zig / "lib/libc/mingw/COPYING")]:
            record.append(label + "\n" + path.read_text(encoding="utf-8"))
    return ("\n\n".join(record) + "\n").encode("utf-8")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def portable_docs():
    # Existing updaters expect documentation.md at the root of the ZIP.
    guide_path = "documentation.md"
    guide = (ROOT / "docs" / guide_path).read_bytes().replace(b"](../README.md", b"](README.md")
    entries = {}
    for path in DOCS:
        if path == guide_path:
            continue
        body = (ROOT / path).read_bytes()
        if path == "README.md":
            # The GitHub screenshot is kept outside the portable payload.
            before, marker, after = body.partition(b"<!-- github-preview:start -->")
            if marker:
                _, end, rest = after.partition(b"<!-- github-preview:end -->")
                if not end:
                    raise ValueError("Missing README preview end marker")
                body = before.rstrip() + b"\n\n" + rest.lstrip()
        if path.startswith("docs/"):
            guide = guide.replace(b"](" + Path(path).name.encode(), b"](" + path.encode())
            entries[path] = body.replace(b"](documentation.md", b"](../documentation.md")
        else:
            entries[path] = body.replace(b"](docs/documentation.md", b"](documentation.md")
    entries[guide_path] = guide
    return entries


def assemble(exe, target, dest):
    image = exe.read_bytes()
    if image[:2] != b"MZ" or image[int.from_bytes(image[60:64], "little") :][:6] != b"PE\0\0\x64\x86":
        raise ValueError("Windows x64 PE required")
    check_imports(exe, target)
    entries = portable_docs()
    entries["toktock.exe"] = image
    entries["manifest.json"] = (
        json.dumps(
            dict(
                schema_version=1,
                product="TokTock",
                version=VERSION,
                target="windows-x64",
                exe_sha256=sha(image),
            ),
            indent=2,
        )
        + "\n"
    ).encode()
    entries["THIRD_PARTY_NOTICES.txt"] = licenses(target)
    forbidden = {
        str(ROOT),
        ROOT.as_posix(),
        str(Path.home()),
        str(Path.home().as_posix()),
        os.environ.get("CARGO_HOME", ""),
    }
    dest.mkdir(exist_ok=True, parents=True)
    archive = dest / (ARCHIVE + ".zip")
    with ZipFile(archive, "w", compression=ZIP_DEFLATED, compresslevel=9) as package:
        for name, value in sorted(entries.items()):
            for needle in forbidden:
                if len(needle) >= 4 and any(needle.encode(enc) in value for enc in ("utf-8", "utf-16-le")):
                    raise ValueError("Build path in " + name)
            info = ZipInfo(f"{ARCHIVE}/{name}", (2026, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = (0o100755 if name == "toktock.exe" else 0o100644) << 16
            package.writestr(info, value, compress_type=ZIP_DEFLATED, compresslevel=9)
    with ZipFile(archive) as package:
        if package.testzip() or len(package.namelist()) != len(entries):
            raise ValueError("ZIP verification failed")
    checksum = sha(archive.read_bytes())
    (dest / (archive.name + ".sha256")).write_text(f"{checksum}  {archive.name}\n", encoding="ascii")
    print(f"{archive.name} v{VERSION} ({target}), {archive.stat().st_size} bytes, SHA-256 {checksum}")
    return archive


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--cross", action="store_true", help="Developer cross-check with cargo-zigbuild")
    parser.add_argument("--build-only", action="store_true")
    parser.add_argument("--package-only", action="store_true")
    parser.add_argument("--out", type=Path, default=ROOT / "dist")
    args = parser.parse_args()
    if args.build_only and args.package_only:
        parser.error("choose one build mode")
    target = "x86_64-pc-windows-gnu" if args.cross else "x86_64-pc-windows-msvc"
    path = ROOT / "target" / target / "release/toktock.exe"
    if not args.package_only:
        path = build(target, args.cross)
    if not args.build_only:
        assemble(path, target, args.out)
