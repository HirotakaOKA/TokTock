"""Publish the exact archive from a successful run on protected main. No local build is uploaded."""

import argparse
from io import BytesIO
import json
import os
from pathlib import Path
import re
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


def protected_main(commit, expected_visibility=None):
    info = api("")
    visibility = info["visibility"]
    require(
        info["full_name"] == REPO
        and visibility in {"public", "private"}
        and info["private"] == (visibility == "private")
        and (expected_visibility is None or expected_visibility == visibility)
        and not info["archived"]
        and info["default_branch"] == "main"
        and info["permissions"]["push"],
        "expected a writable repository with unchanged visibility",
    )
    branch = api("/branches/main")
    require(branch["protected"], "enable protection for main before publishing")
    require(branch["commit"]["sha"] == commit, "HEAD differs from remote main")
    return visibility


def check_tag(commit):
    ref = api(f"/git/ref/tags/{TAG}")
    require(ref.get("ref") == f"refs/tags/{TAG}", "release tag is missing")
    obj = ref["object"]
    # Resolve either a lightweight or a standard annotated tag.
    if obj["type"] == "tag":
        obj = api(f"/git/tags/{obj['sha']}")["object"]
    require(obj["type"] == "commit" and obj["sha"] == commit, "release tag does not match main")
    return ref["object"]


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
        "a successful Windows build for this main commit is required",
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


def download(run_id, commit, artifact_zip=None):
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
    if artifact_zip is None:
        data = api(f"/actions/artifacts/{int(item['id'])}/zip", binary=True)
    else:
        # A separately downloaded Actions archive must match the same live metadata.
        with artifact_zip.open("rb") as file:
            data = file.read(item["size_in_bytes"] + 1)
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


def publish(run_id, artifact_zip=None):
    require(run_id > 0 and not output("git", "status", "--porcelain"), "check run ID and clean checkout")
    require(re.fullmatch(r"v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", TAG),
            "a stable vMAJOR.MINOR.PATCH version is required")
    require(output("git", "branch", "--show-current") == "main", "check out main")
    commit = output("git", "rev-parse", "HEAD")
    visibility = protected_main(commit)
    tag_ref = check_tag(commit)
    contents, attempt = download(run_id, commit, artifact_zip)
    endpoint = "/releases?per_page=100"
    require(not any(r["tag_name"] == TAG for r in api(endpoint)), "release already exists")
    protected_main(commit, visibility)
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
            "--verify-tag",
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
    protected_main(commit, visibility)
    require(check_tag(commit) == tag_ref, "tag changed while drafting")
    api(f"/releases/{release_id}", "-F", "draft=false", "-f", "make_latest=true", method="PATCH")
    latest = api("/releases/latest")
    require(latest["id"] == release_id and check_tag(commit) == tag_ref, "unexpected latest tag")
    check_assets(latest, contents, False)
    protected_main(commit, visibility)
    print(f"Verified {REPO} {TAG} {commit} run {run_id} SHA-256 {sha(contents[ZIP])}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run_id", type=int, help="GitHub Actions run ID of the tested Windows build")
    parser.add_argument("--artifact-zip", type=Path, help="pre-downloaded, intact Actions artifact ZIP")
    args = parser.parse_args()
    publish(args.run_id, args.artifact_zip)
