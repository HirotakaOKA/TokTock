"""One fixed set of product checks. Dagu owns decisions, retries and agents."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from time import monotonic


class Repair(Exception):
    """A failed product assertion or compiler diagnostic the implementer can address."""


SANDBOX = ["codex.exe", "sandbox", "-c", 'windows.sandbox="elevated"',
           "-c", 'sandbox_mode="workspace-write"', "-c", "sandbox_workspace_write.network_access=false",
           "-c", "sandbox_workspace_write.writable_roots=[]", "--"]
TARGET = "x86_64-pc-windows-msvc"
PWSH = ["pwsh.exe", "-NoProfile", "-NonInteractive", "-Command"]
OWNER = "$ErrorActionPreference='Stop'; . ./packaging/windows/use-current-test-owner.ps1; "
# Resolve the rustup proxy in PowerShell. SpawnChild cannot find bare cargo on Windows.
WINDOWS = {
    "check": [*PWSH, f"$ErrorActionPreference='Stop'; cargo check --locked --all-targets --target {TARGET}; exit $LASTEXITCODE"],
    "fmt": [*PWSH, "$ErrorActionPreference='Stop'; cargo fmt --check; exit $LASTEXITCODE"],
    "clippy": [*PWSH, f"$ErrorActionPreference='Stop'; cargo clippy --locked --all-targets --target {TARGET} -- -D warnings; exit $LASTEXITCODE"],
    "tests": [*PWSH, OWNER + f"cargo test --locked --target {TARGET}; exit $LASTEXITCODE"],
    "packaging": [sys.executable, "-E", "-s", "-B", "packaging/windows/test_publish.py"],
}

# Bind only system binaries and the offline toolchain/cache read-only. The build,
# source and writable Cargo cache disappear with this unprivileged mount namespace.
WSL = r"""
set -eu
exec 2>&1
test "$(id -u)" != 0
cache="$HOME/.cache/$1"
exec bwrap --unshare-all --die-with-parent --new-session --clearenv \
  --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib \
  --symlink usr/lib64 /lib64 --dev /dev --proc /proc --tmpfs /tmp --tmpfs /work \
  --ro-bind "$cache/bin" /tools/bin --ro-bind "$cache/rustup/toolchains" /tools/rust \
  --ro-bind "$cache/python" /tools/python --ro-bind "$cache/cargo/registry/index" /index \
  --ro-bind "$cache/cargo/registry/cache" /cache --setenv HOME /work \
  --setenv PATH /tools/rust/1.100.1-x86_64-unknown-linux-gnu/bin:/tools/bin:/usr/bin \
  --setenv PYTHONPATH /tools/python --setenv W /tools --setenv LANG C.UTF-8 \
  --setenv CARGO_HOME /work/cargo --setenv CARGO_TARGET_DIR /work/build \
  --setenv CARGO_NET_OFFLINE true --setenv CARGO_BUILD_JOBS 3 --chdir /work sh -ec '
cargo --version
rustc --version
command -v cc
command -v timeout
python3 -c "import pyte,pexpect"
mkdir -p cargo/registry source
cp -R /index cargo/registry/index
cp -R /cache cargo/registry/cache
cd source
tar -xf -
cargo metadata --offline --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu >/dev/null
if [ "$1" = probe ]; then exit 0; fi
timeout 900 cargo build --offline --locked --bin toktock --example quota_fixture
echo "PTY test started"
timeout 180 python3 scripts/demand_check.py /work/build/debug/toktock /work/build/debug/examples/quota_fixture
echo "PTY test completed"
' pty "$2"
"""


def linux_command(probe=False):
    cache = os.getenv("TOKTOCK_WSL_CACHE", "")
    if not re.fullmatch(r"toktock-[a-z0-9-]+", cache):
        raise ValueError("Set TOKTOCK_WSL_CACHE to the prepared offline cache name")
    return ["wsl.exe", "--exec", "sh", "-c", WSL, "pty", cache, "probe" if probe else "run"]


def environment(root):
    return dict(os.environ, CARGO_NET_OFFLINE="true", CARGO_TERM_COLOR="never", CARGO_BUILD_JOBS="3",
                CARGO_TARGET_DIR=str(root / "target"), PYTHONDONTWRITEBYTECODE="1")


def archive(root, sha):
    entries = subprocess.check_output(["git", "ls-tree", "-rz", sha], cwd=root).split(b"\0")[:-1]
    if any(not entry.startswith((b"100644 ", b"100755 ")) for entry in entries):
        raise ValueError("Non-regular file in Linux test source")
    return subprocess.check_output(["git", "archive", "--format=tar", sha], cwd=root)


def probe(root: Path, linux: bool):
    """Use the same sandbox, executable, toolchain and dependency source as the tests."""
    commands = [
        [*SANDBOX, *PWSH, OWNER + "$PSNativeCommandUseErrorActionPreference=$true; "
         "rustfmt --version; cargo clippy --version; rustc --version; "
         "$exe=Join-Path $env:TEMP ([Guid]::NewGuid().ToString()+'.exe'); "
         f"'fn main() {{}}' | rustc - --crate-name probe --target {TARGET} -o $exe; "
         "try { & $exe } finally { Remove-Item -LiteralPath $exe }; "
         f"cargo metadata --locked --offline --format-version 1 --filter-platform {TARGET} > $null; "
         "exit $LASTEXITCODE"],
        [*SANDBOX, sys.executable, "-I", "-c", "import tomllib,tempfile; tempfile.TemporaryFile().close()"],
    ]
    if linux:
        commands.append(linux_command(probe=True))
    for cmd in commands:
        result = subprocess.run(cmd, input=archive(root, "HEAD") if cmd[0] == "wsl.exe" else b"",
                                cwd=root, env=environment(root), capture_output=True, timeout=120)
        if result.returncode:
            error = (result.stdout + result.stderr).decode(errors="replace")
            raise RuntimeError(f"Preflight failed ({cmd[0]}, exit {result.returncode}): {error[-1500:]}")


def evaluate(name, code, text, log):
    if not code:
        if name == "linux" and ("PTY test completed" not in text or
                                not all(f"PASS {check}" in text for check in
                                        ("stored history", "CLI and read-only MCP", "live Demand", "monochrome PTY"))):
            raise RuntimeError(f"Incomplete PTY evidence: {log}")
        if name == "tests" and ("Verified new test files" not in text or "test result: ok." not in text):
            raise RuntimeError(f"Incomplete Rust evidence: {log}")
        if name == "packaging" and not re.search(r"Ran [1-9]\d* tests? in .*\n\s*OK\b", text):
            raise RuntimeError(f"Incomplete packaging evidence: {log}")
        return
    failure = f"{name} exit {code}: {log}"
    if code not in (1, 101) or re.search(
            r"no space left|disk full|os error (?:5|8|14|112|1455)\b|out of memory|paging file|failed to (download|fetch|load source)"
            r"|access is denied|permission denied|アクセスが拒否|sandbox failed|linker .*not found|LNK1104"
            r"|no matching package|offline mode|no such command|failed to get .* as a dependency"
            r"|not installed|ModuleNotFoundError|is not recognized|could not execute process|error: toolchain",
            text, re.I):
        raise RuntimeError(failure)
    if name == "linux" and "PTY test started" not in text and "error[E" not in text:
        raise RuntimeError(failure)
    if name == "tests" and "Verified new test files" not in text:
        raise RuntimeError(failure)
    raise Repair(failure)


def verify(root: Path, evidence: Path, linux: bool):
    """Check one immutable checkout. The calling gate verifies Git and sealed log hashes."""
    sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    commands = {name: [*SANDBOX, *cmd] for name, cmd in WINDOWS.items()}
    if linux:
        commands["linux"] = linux_command()
    for name, cmd in commands.items():
        log = evidence / f"{name}.log"
        payload = archive(root, sha) if name == "linux" else b""
        started = monotonic()
        code = None
        with log.open("xb") as output:
            try:
                code = subprocess.run(cmd, cwd=root, env=environment(root), timeout=1200,
                                      input=payload, stdout=output, stderr=subprocess.STDOUT).returncode
            finally:
                row = dict(sha=sha, command=cmd if not payload else
                           ["wsl.exe", "linux_build_and_pty", cmd[-2], hashlib.sha256(WSL.encode()).hexdigest()],
                           seconds=round(monotonic() - started, 3), exit=code, log=log.name)
                if payload:
                    row.update(archive_sha256=hashlib.sha256(payload).hexdigest(),
                               build="cargo build --offline --locked --bin toktock --example quota_fixture",
                               test="python3 scripts/demand_check.py /work/build/debug/toktock /work/build/debug/examples/quota_fixture")
                with (evidence / "commands.jsonl").open("a", encoding="utf-8") as stream:
                    print(json.dumps(row), file=stream)
        evaluate(name, code, log.read_text(encoding="utf-8", errors="replace"), log)
