"""Exercise the installed Windows updater against a local gh fixture, without network or real auth."""

import argparse
from contextlib import ExitStack, closing, contextmanager
import io
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import tempfile
import time
import tomllib
from zipfile import ZIP_DEFLATED, ZipFile

from build import ARCHIVE, ROOT, VERSION, sha
from smoke import Portable, require


def newer(version):
    major, minor, patch = map(int, version.split("."))
    return f"{major}.{minor}.{patch + 1}"


def build_pair(folder, cross):
    """Use a separate manifest and target so no fixture binary can overwrite a release build."""
    work = folder / "project"
    work.mkdir(parents=True)
    shutil.copytree(ROOT / "src", work / "src")
    shutil.copyfile(ROOT / "build.rs", work / "build.rs")
    icon = Path("packaging/windows/toktock.ico")
    (work / icon).parent.mkdir(parents=True)
    shutil.copyfile(ROOT / icon, work / icon)
    shutil.copyfile(Path(__file__).with_name("gh_stub.rs"), work / "gh.rs")
    for name in ["Cargo.toml", "Cargo.lock"]:
        content = (ROOT / name).read_text(encoding="utf-8")
        original = f'name = "toktock"\nversion = "{VERSION}"'
        require(content.count(original) == 1, "cannot identify the product version")
        content = content.replace(original, f'name = "toktock"\nversion = "{newer(VERSION)}"')
        if name == "Cargo.toml":
            content += '\n[[bin]]\nname = "gh"\npath = "gh.rs"\n'
        (work / name).write_text(content, encoding="utf-8")
    target = "x86_64-pc-windows-gnu" if cross else "x86_64-pc-windows-msvc"
    flags = [] if cross else ["-C", "target-feature=+crt-static"]
    env = dict(
        os.environ,
        CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags),
        CARGO_PROFILE_RELEASE_LTO="off",
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS="16",
    )
    command = [
        "cargo",
        "zigbuild" if cross else "build",
        "--release",
        "--locked",
        "--offline",
        "--target",
        target,
        "--target-dir",
        str(work / "target"),
        "--bins",
    ]
    subprocess.run(command, cwd=work, env=env, check=True)
    for file in ["gh.exe", "toktock.exe"]:
        shutil.copyfile(work / "target" / target / "release" / file, folder / file)


def fixture(folder, newer_binary):
    web = "https://github.com/HirotakaOKA/TokTock/releases"
    api = "https://api.github.com/repos/HirotakaOKA/TokTock/releases"
    tag = "v" + newer(VERSION)
    manifest = dict(
        schema_version=1,
        product="TokTock",
        target="windows-x64",
        version=tag[1:],
        exe_sha256=sha(newer_binary),
    )
    buf = io.BytesIO()
    with ZipFile(buf, "w", compression=ZIP_DEFLATED) as z:
        z.writestr(ARCHIVE + "/toktock.exe", newer_binary)
        z.writestr(ARCHIVE + "/manifest.json", json.dumps(manifest))
    data = buf.getvalue()
    name = ARCHIVE + ".zip"
    asset = dict(
        id=987,
        name=name,
        state="uploaded",
        size=len(data),
        digest="sha256:" + sha(data),
        url=f"{api}/assets/987",
        browser_download_url=f"{web}/download/{tag}/{name}",
    )
    meta = dict(
        id=321,
        tag_name=tag,
        draft=False,
        prerelease=False,
        url=f"{api}/321",
        html_url=f"{web}/tag/{tag}",
        assets_url=f"{api}/321/assets",
        assets=[asset],
    )
    (folder / "latest.json").write_text(json.dumps(meta), encoding="utf-8")
    (folder / "asset.zip").write_bytes(data)
    return data


def prior_database(path):
    """Copy the test rows into the original schema, with no open TUI or database connections."""
    old = path.with_suffix(".legacy")
    with closing(sqlite3.connect(old)) as db:
        db.executescript((ROOT / "src/schema.sql").read_text(encoding="utf-8"))
        db.execute("ATTACH DATABASE ? AS fixture", (str(path),))
        for table in ("sources", "records", "collection"):
            columns = ",".join(row[1] for row in db.execute(f"PRAGMA main.table_info({table})"))
            db.execute(f"INSERT INTO main.{table}({columns}) SELECT {columns} FROM fixture.{table}")
        db.execute("UPDATE sources SET parser=1")
        db.commit()
        require(db.execute("SELECT sum(total) FROM main.usage").fetchone() == (2727,), "bad legacy rows")
    require(not list(path.parent.glob(path.name + "-*")), "unexpected live database sidecars")
    old.replace(path)


def check_migration(app, state):
    app.run("sessions", ok=False)
    require(app.state() == state, "read-only query migrated the DB")
    status = app.json("scan", "--json")
    require(status["total_tokens"] == 2727 and status["stats"]["updated_files"] == 2, "migration lost rows")
    require(app.state()[0] == state[0], "migration changed settings")
    [backup] = app.db.parent.glob("toktock-v1-*.bak")
    with closing(sqlite3.connect(backup.as_uri() + "?mode=ro", uri=True)) as old:
        require(old.execute("PRAGMA user_version").fetchone() == (1,), "wrong backup version")
        require(old.execute("PRAGMA quick_check").fetchone() == ("ok",), "bad backup")
        require(old.execute("SELECT sum(total) FROM usage").fetchone() == (2727,), "bad backup totals")
    again = app.json("scan", "--json")
    require(again["total_tokens"] == 2727 and not again["stats"]["parsed_bytes"], "rescan after migration")
    print("PASS  migration after executable swap, readable v1 backup, 2,727 tokens and no reparse")
    check_recovery(app, backup)


def check_recovery(app, backup):
    """Follow the documented recovery path, preserving both the original DB and the backup."""
    before = app.state()
    old = sha(backup.read_bytes())
    config = app.cfg.read_bytes()
    restored = app.db.with_name("recovered.sqlite3")
    require(not restored.exists() and config.count(b"data/usage.sqlite3") == 1, "not a clean recovery test")
    shutil.copyfile(backup, restored)
    try:
        app.cfg.write_bytes(config.replace(b"data/usage.sqlite3", b"data/recovered.sqlite3"))
        require(app.json("scan", "--verify", "--json")["total_tokens"] == 2727, "incorrect restored total")
        require(app.json("doctor", "--json")["collection"]["events"] == 3, "incorrect restored events")
        with closing(sqlite3.connect(restored.as_uri() + "?mode=ro", uri=True)) as db:
            require(db.execute("PRAGMA user_version").fetchone()[0] > 1, "the restored DB was not migrated")
            require(db.execute("PRAGMA quick_check").fetchone() == ("ok",), "damaged recovery copy")
    finally:
        app.cfg.write_bytes(config)
    require(app.state() == before and sha(backup.read_bytes()) == old, "recovery changed the originals")
    print("PASS  scan --verify and doctor on recovered.sqlite3, current DB and original backup intact")


def setup_release(app, tools):
    folder = app.root / "offline gh"
    folder.mkdir()
    shutil.copyfile(tools / "gh.exe", folder / "gh.exe")
    if app.wine:
        app.env["TOKTOCK_TEST_PATH"] = app.win(folder)
    else:
        app.env["PATH"] = str(folder)
    app.env.update(GH_TOKEN="synthetic", GITHUB_TOKEN="synthetic", GH_DEBUG="api")
    later = (tools / "toktock.exe").read_bytes()
    image = app.exe.read_bytes()
    require(later != image and later.startswith(b"MZ"), "missing second Windows build")
    return folder, later, fixture(folder, later)


def auto_download(home, folder, package, open_ui, run):
    """Use the same keystrokes and offline checks on both terminal backends."""
    metadata = folder / "latest.json.requested"
    requested = folder / "asset.zip.requested"
    staged = home / "updates" / (ARCHIVE + ".zip")

    def enabled():
        config = (home / "config/config.toml").read_text(encoding="utf-8")
        return tomllib.loads(config)["update"]["auto_download"]

    def toggle(key):
        key("4", "Time zone")
        key("\x1b[F", "Auto-download")
        key(" s", "Saved")

    def wait_for(path):
        deadline = time.monotonic() + 12
        while not path.is_file() and time.monotonic() < deadline:
            time.sleep(0.025)
        require(path.is_file(), f"missing {path.name}")

    with open_ui() as key:
        key("1", "Overview")
        require(
            not enabled() and not metadata.exists() and not requested.exists() and not staged.exists(),
            "automatic update default",
        )
        toggle(key)
        require(enabled(), "automatic update not enabled")
        wait_for(staged)
        require(
            metadata.exists() and requested.exists() and staged.read_bytes() == package, "bad staged file"
        )
        key("?", "Keyboard shortcuts")
    print("PASS automatic update default off, enabled in TUI, matching ZIP staged")
    metadata.unlink()
    requested.unlink()
    run("tui", "--once")
    run("scan")
    run("doctor")
    require(not metadata.exists() and not requested.exists(), "noninteractive update check")
    with open_ui() as key:
        wait_for(metadata)
        key("1", "Overview")
        toggle(key)
    require(not enabled() and not requested.exists(), "repeated download or setting not disabled")
    metadata.unlink()
    with open_ui() as key:
        key("1", "Overview")
    require(not metadata.exists() and not requested.exists(), "unexpected request when disabled")
    print("PASS explicit opt-out, no duplicate download, noninteractive paths offline")


def check_ui(app, tools, bridge=False):
    from conpty import Interactive, terminal_command
    from console_events import console_helper

    folder, _, data = setup_release(app, tools)
    initial = sha(app.exe.read_bytes())
    runner = console_helper(app) if bridge else terminal_command(app)

    @contextmanager
    def open_ui():
        with ExitStack() as cleanup:
            ui = Interactive(runner, cleanup)

            def key(seq, text):
                ui.send(seq)
                ui.expect(text)

            ui.expect("Month")
            yield key
            ui.quit()

    auto_download(app.home, folder, data, open_ui, app.run)
    require(sha(app.exe.read_bytes()) == initial, "automatic download installed the executable")
    require(app.json("doctor", "--json")["collection"]["total_tokens"] == 2727, "unexpected data change")
    print("PASS Auto-update has not replaced the program or changed totals")


def exercise(app, tools):
    folder, later, data = setup_release(app, tools)
    image = app.exe.read_bytes()
    app.run("scan")
    require(not (folder / "latest.json.requested").exists(), "default scan checked for updates")
    state = app.state()
    updates = app.home / "updates"
    staged = updates / (ARCHIVE + ".zip")
    require(newer(VERSION) in app.run("update", "check"), "new version not found")
    require((folder / "latest.json.requested").exists(), "local metadata fixture not used")
    require(not (folder / "asset.zip.requested").exists() and not staged.exists(), "check downloaded ZIP")
    (folder / "offline").touch()
    err = app.run("update", "fetch", ok=False)
    require("synthetic-stderr" not in err and not staged.exists(), "gh failure leaked or staged")
    (folder / "offline").unlink()
    damaged = data[:-1] + bytes([data[-1] ^ 1])
    (folder / "asset.zip").write_bytes(damaged)
    app.run("update", "fetch", ok=False)
    require(not staged.exists() and app.state() == state, "corrupt asset reached staging")
    (folder / "asset.zip").write_bytes(data)
    app.run("update", "fetch")
    require(staged.read_bytes() == data and app.state() == state, "fetch changed active installation")
    staged.write_bytes(damaged)
    app.run("update", "apply", ok=False)
    require(app.state() == state, "altered staged ZIP was applied")
    app.run("update", "fetch")
    (folder / "offline").touch()
    app.run("update", "apply", ok=False)
    require(app.state() == state and staged.read_bytes() == data, "offline recheck replaced files")
    (folder / "offline").unlink()
    print("PASS  offline gh fixture, check, failed fetch, verified staging, changed ZIP and offline apply")
    app.run("update", "apply")
    require(app.state() == (*state[:2], sha(later)), "unexpected installed state")
    require(app.run("--version").strip() == "toktock " + newer(VERSION), "wrong new version")
    marker = (updates / "previous.sha256").read_text(encoding="ascii")
    backup = updates / f"backup-{marker}.bin"
    require(backup.read_bytes() == image and marker == sha(image), "old image not retained")
    app.run("update", "rollback")
    require(
        app.state() == state and app.run("--version").strip() == "toktock " + VERSION,
        "rollback failed to restore the same image and user data",
    )
    prior_database(app.db)
    state = app.state()
    app.run("update", "apply")
    backup.write_bytes(b"invalid backup")
    app.run("update", "rollback", ok=False)
    require(app.state() == (*state[:2], sha(later)), "damaged backup replaced valid application")
    check_migration(app, app.state())
    require(app.json("doctor", "--json")["collection"]["total_tokens"] == 2727, "usage changed")
    print(
        f"PASS  {VERSION} to {newer(VERSION)}, rollback, reapply, damaged backup, DB and settings intact on swap"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path, nargs="?", default=ROOT / "dist" / (ARCHIVE + ".zip"))
    parser.add_argument("--wine", type=Path)
    parser.add_argument(
        "--console", action="store_true", help="Check automatic staging on a Windows pseudo-console"
    )
    args = parser.parse_args()
    if args.console and os.name != "nt":
        parser.error("--console needs Windows Python")

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        tools = root / "fixtures"
        build_pair(tools, args.wine is not None)
        if args.console:
            with tempfile.TemporaryDirectory() as ui_root:
                check_ui(Portable(Path(ui_root), args.archive), tools, bridge=True)
        exercise(Portable(root, args.archive, args.wine), tools)
