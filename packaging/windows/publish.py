"""Publish the exact archive from a successful run on private main. No local build is uploaded."""

import argparse
from io import BytesIO
import json
import os
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile

from build import ARCHIVE, DOCS, ROOT, VERSION, output, sha
from smoke import require


REPO = "HirotakaOKA/TokTock"
TAG = f"v{VERSION}"
ZIP = ARCHIVE + ".zip"
CHECK = ZIP + ".sha256"
LIMIT = 32 * 1024 * 1024


def gh(*args):
    environment = dict(
        os.environ,
        GH_HOST="github.com",
        GH_PROMPT_DISABLED="1",
        GH_NO_UPDATE_NOTIFIER="1",
        GH_NO_EXTENSION_UPDATE_NOTIFIER="1",
        NO_COLOR="1",
    )
    for key in (
        "GH_HTTP_UNIX_SOCKET",
        "GH_REPO",
        "GH_DEBUG",
        "GH_LOG_LEVEL",
        "GH_FORCE_TTY",
        "GH_PAGER",
        "PAGER",
        "GH_API_URL",
        "GITHUB_API_URL",
        "GITHUB_SERVER_URL",
    ):
        environment.pop(key, None)
    result = subprocess.run(
        ["gh", *args], env=environment, cwd=ROOT, stdin=subprocess.DEVNULL, capture_output=True, timeout=180
    )
    require(result.returncode == 0, "gh operation failed. Inspect the repository state before retrying.")
    return result.stdout


def api(path, *args, method="GET", binary=False):
    data = gh("api", "--hostname", "github.com", "--method", method, f"repos/{REPO}{path}", *args)
    return data if binary else json.loads(data)


def private_main(commit):
    info = api("")
    require(
        info["full_name"] == REPO
        and info["private"]
        and info["visibility"] == "private"
        and not info["archived"]
        and info["default_branch"] == "main"
        and info["permissions"]["push"],
        "private writable repository required",
    )
    require(api("/commits/main")["sha"] == commit, "HEAD differs from remote main")


def check_run(run, run_id, commit):
    require(
        run["id"] == run_id
        and run["path"] == ".github/workflows/windows.yml"
        and run["event"] in {"push", "workflow_dispatch"}
        and run["head_branch"] == "main"
        and run["head_sha"] == commit
        and run["head_repository"]["full_name"] == REPO
        and type(run["run_attempt"]) is int
        and run["run_attempt"] > 0
        and run["status"] == "completed"
        and run["conclusion"] == "success",
        "a successful Windows build for this private main commit is required",
    )
    return run["run_attempt"]


def read_asset(archive, name, max_size):
    entry = archive.getinfo(name)
    require(0 < entry.file_size <= max_size, "unexpected artifact entry size")
    return archive.read(entry)


def unpack(outer, meta):
    require(
        sha(outer) == meta["digest"].removeprefix("sha256:")
        and meta["digest"].startswith("sha256:")
        and len(outer) == meta["size_in_bytes"],
        "GitHub artifact digest or size mismatch",
    )
    with ZipFile(BytesIO(outer)) as archive:
        require(sorted(archive.namelist()) == sorted([ZIP, CHECK]), "unexpected artifact entries")
        payload = {ZIP: read_asset(archive, ZIP, LIMIT), CHECK: read_asset(archive, CHECK, 160)}
    require(payload[CHECK].decode("ascii").split() == [sha(payload[ZIP]), ZIP], "ZIP checksum mismatch")
    with ZipFile(BytesIO(payload[ZIP])) as archive:
        names = ["toktock.exe", "manifest.json", "THIRD_PARTY_NOTICES.txt", *DOCS]
        require(sorted(archive.namelist()) == sorted(f"{ARCHIVE}/{v}" for v in names), "unexpected ZIP")
        exe = read_asset(archive, ARCHIVE + "/toktock.exe", 48 * 1024 * 1024)
        manifest = json.loads(read_asset(archive, ARCHIVE + "/manifest.json", 4096))
        require(
            manifest
            == dict(
                product="TokTock",
                target="windows-x64",
                version=VERSION,
                schema_version=1,
                exe_sha256=sha(exe),
            ),
            "manifest mismatch",
        )
        offset = int.from_bytes(exe[60:64], "little")
        require(
            len(exe) >= 1024
            and exe.startswith(b"MZ")
            and offset >= 64
            and exe[offset : offset + 6] == b"PE\0\0\x64\x86",
            "expected Windows x64 PE",
        )
    return payload


def download(run_id, commit):
    endpoint = f"/actions/runs/{run_id}"
    attempt = check_run(api(endpoint), run_id, commit)
    matches = [a for a in api(endpoint + "/artifacts")["artifacts"] if a["name"] == f"{ARCHIVE}-{commit}"]
    require(len(matches) == 1 and not matches[0]["expired"], "missing or duplicate workflow artifact")
    item = matches[0]
    require(
        item["workflow_run"]["head_sha"] == commit
        and item["workflow_run"]["id"] == run_id
        and 0 < item["size_in_bytes"] <= LIMIT + 1024 * 1024,
        "artifact version or size mismatch",
    )
    data = api(f"/actions/artifacts/{int(item['id'])}/zip", binary=True)
    return unpack(data, item), attempt


def check_assets(release, expected, draft):
    require(
        release["draft"] == draft
        and not release["prerelease"]
        and release["tag_name"] == TAG
        and release["url"] == f"https://api.github.com/repos/{REPO}/releases/{int(release['id'])}",
        "unexpected release",
    )
    assets = release["assets"]
    require(sorted(a["name"] for a in assets) == sorted(expected), "unexpected release assets")
    for asset in assets:
        data = expected[asset["name"]]
        require(
            asset["state"] == "uploaded"
            and asset["size"] == len(data)
            and asset["digest"] == "sha256:" + sha(data),
            "uploaded file digest or size mismatch",
        )
        path = f"/releases/assets/{int(asset['id'])}"
        require(
            api(path, "-H", "Accept: application/octet-stream", binary=True) == data,
            "release download differs from the tested file",
        )


def publish(run_id):
    require(run_id > 0 and not output("git", "status", "--porcelain"), "check run ID and clean checkout")
    commit = output("git", "rev-parse", "HEAD")
    private_main(commit)
    contents, attempt = download(run_id, commit)
    require(not api(f"/git/matching-refs/tags/{TAG}"), "existing tag or tag prefix")
    endpoint = "/releases?per_page=100"
    require(not any(r["tag_name"] == TAG for r in api(endpoint)), "release already exists")
    private_main(commit)
    with tempfile.TemporaryDirectory() as directory:
        for name, data in contents.items():
            (Path(directory) / name).write_bytes(data)
        notes = (
            "Windows x64. Extract the ZIP to a writable folder and run `toktock.exe`.\n\n"
            f"GitHub Actions run {run_id} (attempt {attempt})  \nCommit {commit}  \nSHA-256 {sha(contents[ZIP])}"
        )
        gh(
            "release",
            "create",
            TAG,
            "--repo",
            "github.com/" + REPO,
            "--draft",
            "--target",
            commit,
            "--title",
            "TokTock " + TAG,
            "--notes",
            notes,
            str(Path(directory) / ZIP),
            str(Path(directory) / CHECK),
        )
    drafts = [r for r in api(endpoint) if r["tag_name"] == TAG]
    require(len(drafts) == 1 and drafts[0]["target_commitish"] == commit, "unexpected draft target")
    release_id = int(drafts[0]["id"])
    check_assets(drafts[0], contents, True)
    current = check_run(api(f"/actions/runs/{run_id}"), run_id, commit)
    require(current == attempt, "the Windows job was rerun during staging")
    private_main(commit)
    require(not api(f"/git/matching-refs/tags/{TAG}"), "tag changed while drafting")
    api(f"/releases/{release_id}", "-F", "draft=false", "-f", "make_latest=true", method="PATCH")
    latest = api("/releases/latest")
    require(latest["id"] == release_id and api(f"/commits/{TAG}")["sha"] == commit, "unexpected latest tag")
    check_assets(latest, contents, False)
    private_main(commit)
    print(f"Verified private {REPO} {TAG} {commit} run {run_id} SHA-256 {sha(contents[ZIP])}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run_id", type=int, help="GitHub Actions run ID of the tested Windows build")
    publish(parser.parse_args().run_id)
