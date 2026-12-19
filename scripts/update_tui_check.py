"""Check the auto-download setting through a POSIX terminal, with an offline GitHub CLI fixture."""

import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from terminal_check import Console, fixture as demo

WINDOWS = Path(__file__).resolve().parents[1] / "packaging/windows"
sys.path.insert(0, str(WINDOWS))
from update_check import auto_download, fixture as release  # noqa: E402


def exercise(exe, image, root):
    tools = root / "tools"
    tools.mkdir()
    subprocess.run(["rustc", "--edition=2024", WINDOWS / "gh_stub.rs", "-o", tools / "gh"], check=True)
    package = release(tools, image.read_bytes())
    directory = root / "app"
    env = demo(directory)
    env.update(
        PATH=str(tools), GH_TOKEN="synthetic", GITHUB_TOKEN="synthetic", GH_DEBUG="api", HOME=str(directory)
    )
    assert os.access(tools / "gh", os.X_OK)

    def run(*args):
        subprocess.run(
            [exe, "--home", directory, *args],
            env=env,
            cwd=directory,
            check=True,
            timeout=15,
            capture_output=True,
        )

    @contextmanager
    def open_ui():
        app = Console(exe, directory, env)
        try:
            app.wait("demo-large")
            yield app.key
        finally:
            app.close()

    auto_download(directory, tools, package, open_ui, run)
    assert not (directory / "toktock.exe").exists()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path, help="Linux release executable")
    parser.add_argument("image", type=Path, help="locally built next-version Windows test executable")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        exercise(args.exe.resolve(), args.image.resolve(), Path(tmp))
