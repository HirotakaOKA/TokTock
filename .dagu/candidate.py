"""Git boundaries and evidence for the fixed Dagu steps. No agent calls or retries."""
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / ".dagu"))
import product_checks as checks


def require(ok, message):
    if not ok:
        raise ValueError(message)


def git(*args, cwd=ROOT, env=None, data=None):
    return subprocess.check_output(["git", "--literal-pathspecs", *args], cwd=cwd, env=env,
                                   input=data, timeout=90).decode("utf-8").rstrip("\n")


def regular(path):
    require(path.resolve(strict=True) == path and not any(
        getattr(p.lstat(), "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
        for p in (path, *path.parents)), f"Link or junction: {path}")
    if not path.is_dir():
        require(path.is_file() and path.stat().st_nlink == 1, f"Not a regular file: {path}")
    return path


def digest(path):
    return hashlib.sha256(regular(path).read_bytes()).hexdigest()


def save(path, value):
    with path.open("x", encoding="utf-8") as file:
        json.dump(value, file, ensure_ascii=False, indent=2)


def read(path):
    return json.loads(regular(path).read_text(encoding="utf-8-sig"))


def source(path):
    return (re.fullmatch(r"(?:(?:src|tests|examples|docs)/[\w. /-]+|README\.md)", path)
            and all(p and not p.startswith(".") and not p.endswith((" ", ".")) and
                    not Path(p).is_reserved() for p in path.split("/"))
            and not re.search(r"secret|credential|password|private.key|auth\.json|\.pem$|\.key$|AGENTS\.md$",
                              path, re.I))


def validate(run, approval):
    manifest = run / "request.json"
    require(digest(manifest) == approval, "Request hash changed")
    spec = read(manifest)
    require(set(spec) == {"base", "tasks", "manual"} and type(spec["manual"]) is bool
            and re.fullmatch("[a-f0-9]{40}", spec["base"]) and spec["tasks"], "Invalid request")
    ancestors, owners = {}, {}
    for row in spec["tasks"]:
        name = row["id"]
        require(re.fullmatch("[a-z][a-z0-9-]{0,23}", name) and name not in ancestors
                and name not in ("integrated", "manual") and not Path(name).is_reserved()
                and set(row) - {"seed"} == {"id", "depends", "files", "brief", "linux"}
                and isinstance(row["depends"], list) and type(row["linux"]) is bool
                and isinstance(row["files"], dict) and row["files"], "Invalid task")
        require(digest(run / f"{name}.md") == row["brief"]
                and (run / f"{name}.md").read_text(encoding="utf-8-sig").strip(), "Task brief changed")
        deps = set(row["depends"])
        require(deps <= ancestors.keys() and len(deps) == len(row["depends"]), "Invalid dependency order")
        ancestors[name] = deps.union(*(ancestors[p] for p in deps))
        if "seed" in row:
            require(re.fullmatch("[a-f0-9]{40}", row["seed"]), "Invalid seed commit")
        for file, op in row["files"].items():
            require(source(file) and op in ("M", "D", "A"), f"Invalid scope: {file}")
            if file.startswith("src/tui/"):
                require(row["linux"], "Terminal work requires Linux PTY")
            previous = owners.get(file.casefold())
            require(not previous or previous in ancestors[name], f"Undeclared overlap: {file}")
            owners[file.casefold()] = name
    return spec


def clean_head(root, base, branch):
    regular(root)
    regular(root / ".git")
    require(Path(git("rev-parse", "--show-toplevel", cwd=root)) == root
            and git("rev-parse", "HEAD", cwd=root) == base
            and git("branch", "--show-current", cwd=root) == branch
            and not git("diff", "--cached", "--name-only", base, cwd=root)
            and not any(line[0] != "H" for line in git("ls-files", "-v", cwd=root).splitlines()),
            f"Unexpected Git state: {root}")


def snapshot(root, base, branch, files):
    """Capture only approved M/A/D operations, never stage the agent's worktree."""
    clean_head(root, base, branch)
    output = root / "target"
    if os.path.lexists(output):
        require(regular(output).is_dir(), "Unexpected build output path")
    # Include ignored and untracked files. Only Cargo's disposable build directory is exempt.
    names = subprocess.check_output(["git", "status", "--porcelain=v1", "-z", "--ignored",
                  "--untracked-files=all", "--no-renames", "--", ".", ":(exclude)target/"], cwd=root).decode()
    changed = []
    for entry in filter(None, names.split("\0")):
        path = entry[3:]
        op = {" M": "M", " D": "D", "??": "A"}.get(entry[:2])
        require(op and files.get(path) == op, f"Unapproved change: {entry}")
        if op != "D":
            regular(root / path)
        changed.append(path)
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(tmp) / "index"))
        git("read-tree", base, cwd=root, env=env)
        if changed:
            git("add", "--", *changed, cwd=root, env=env)
        tree = git("write-tree", cwd=root, env=env)
        raw = git("diff", "--cached", "--raw", "--no-renames", "-z", base, cwd=root, env=env).split("\0")
        for meta, name in zip(raw[::2], raw[1::2]):
            old, new, _, _, op = meta.split()
            require(name in changed and op == files[name] and new in ("100644", "100755", "000000")
                    and (op != "M" or old[1:] == new), f"Invalid file mode: {name}")
    return tree


def merge(base, commits):
    """Join only the requested tips. Keep conflicts out of all working directories."""
    current = base
    for tip in commits:
        if git("merge-base", current, tip) == current:
            current = tip
        elif git("merge-base", current, tip) != tip:
            tree = git("merge-tree", "--write-tree", current, tip)
            current = git("commit-tree", tree, "-p", current, "-p", tip, "-m", "Join reviewed dependencies")
    return current


def fingerprint(path, *, store=False):
    return git("hash-object", *(["-w"] if store else []), "--stdin", data=digest(path).encode())


def subject(folder, *, reviewed=False):
    require(not (folder / "blocked").exists(), "Technical stop")
    require(git("rev-parse", proof_ref(folder) + "-checks") == fingerprint(folder / "verified.json"),
            "Verification record changed")
    record = read(folder / "verified.json")
    require(record["approval"] == os.environ["LOOP_APPROVAL"], "Wrong approval")
    if reviewed:
        require(git("rev-parse", proof_ref(folder)) == proof(folder), "Review evidence changed")
    require(re.fullmatch(r"try-[012]|regression", record["attempt"]), "Invalid evidence path")
    logs = regular(folder / record["attempt"] / "logs")
    for name, expected in record["logs"].items():
        require(Path(name).name == name and digest(logs / name) == expected, f"Changed evidence: {name}")
    require(git("rev-parse", record["sha"] + "^{tree}") == record["tree"], "Candidate changed")
    return record


def proof_ref(folder):
    return f"refs/dagu-proof/{folder.parent.name}/{folder.name}/review"


def proof(folder, *, store=False):
    data = "".join(digest(folder / f) for f in ("verified.json", "review.jsonl", "decision.json"))
    return git("hash-object", *(["-w"] if store else []), "--stdin", data=data.encode())


def verdict(path, sha):
    events = [json.loads(line) for line in regular(path).read_text(encoding="utf-8-sig").splitlines() if line.strip()]
    require(events and events[-1]["type"] == "turn.completed" and
            sum(e["type"] == "turn.completed" for e in events) == 1, "Incomplete review")
    messages = [e["item"]["text"] for e in events if e["type"] == "item.completed"
                and e["item"]["type"] == "agent_message"]
    require(messages, "No independent review")
    result = json.loads(messages[-1])
    require(result == read(path.with_name("decision.json")), "Verdict does not match review transcript")
    require(result["approved"] is True and result["sha"] == sha and result["blockers"] == []
            and result["unverified"] == [] and result["evidence"].strip(), f"Review blocked: {path}")


def check_diff(base, sha, logs):
    command = ["git", "diff", "--check", base, sha]
    checked = subprocess.run(command, cwd=ROOT, capture_output=True, timeout=90)
    path = logs / "diff.log"
    path.write_bytes((" ".join(command) + f"\nexit={checked.returncode}\n").encode()
                     + checked.stdout + checked.stderr)
    if checked.returncode == 2:
        raise checks.Repair(f"Whitespace: {path}")
    checked.check_returncode()


def verify(folder, base, sha, linux, attempt, branch=""):
    logs = attempt / "logs"
    logs.mkdir()
    tree = git("rev-parse", sha + "^{tree}")
    check_diff(base, sha, logs)
    root = folder / "work" if branch else attempt / "source"
    if not branch:
        git("worktree", "add", "-q", "--detach", str(root), sha)
    clean_head(root, sha, branch)
    require(not git("status", "--porcelain", cwd=root), "Dirty verification checkout")
    checks.verify(root, logs, linux)
    clean_head(root, sha, branch)
    require(not git("status", "--porcelain", cwd=root), "Check modified the candidate")
    names = {"diff.log", "commands.jsonl", *(f"{name}.log" for name in checks.WINDOWS)}
    if linux:
        names.add("linux.log")
    rows = [json.loads(line) for line in regular(logs / "commands.jsonl").read_text().splitlines()]
    require({r["log"] for r in rows} == names - {"diff.log", "commands.jsonl"}
            and len(rows) == len(names) - 2 and all(r["sha"] == sha and r["exit"] == 0 for r in rows),
            "Missing, failed or unrelated verification")
    save(folder / "verified.json", dict(approval=os.environ["LOOP_APPROVAL"], base=base, sha=sha,
         tree=tree, attempt=attempt.name, logs={n: digest(logs / n) for n in sorted(names)}))
    git("update-ref", proof_ref(folder) + "-checks", fingerprint(folder / "verified.json", store=True), "0" * 40)


def ready(folder, row):
    result = subject(folder)
    tree = snapshot(folder / "work", result["base"], f"dagu/{folder.parent.name}/{folder.name}", row["files"])
    require(tree == result["tree"], "Worktree no longer matches verified candidate")
    return result


def inspect_candidate(folder, row, branch):
    work = folder / "work"
    require(Path.cwd() == work and not (folder / "blocked").exists(), "Wrong or blocked worktree")
    base = os.environ["TASK_BASE"]
    require(read(folder / "parent.json")["sha"] == base, "Wrong task base")
    tree = snapshot(work, base, branch, row["files"])
    require(tree != git("rev-parse", base + "^{tree}"), "No implementation change")
    attempt = folder / ("try-" + os.environ["DAG_RUN_STEP_REPEAT_INDEX"])
    attempt.mkdir()
    sha = git("commit-tree", tree, "-p", base, "-m", f"Implement {folder.name} ({folder.parent.name})")
    save(attempt / "candidate.json", dict(base=base, sha=sha, tree=tree))
    try:
        verify(folder, base, sha, row["linux"], attempt)
    finally:
        require(snapshot(work, base, branch, row["files"]) == tree, "Candidate changed during checks")


def check_plan(run):
    spec = validate(run, os.environ["LOOP_APPROVAL"])
    require(git("rev-parse", "HEAD") == spec["base"]
            and not git("status", "--porcelain", "--", ".dagu", ".agents/skills/dagu-development"),
            "Base or trusted definitions changed")
    return spec


def gate(action, name):
    key = os.environ["DAG_RUN_ID"]
    require(re.fullmatch("[a-z0-9]{8,32}", key), "Use an 8-32 character lowercase alphanumeric run ID")
    run = regular(ROOT / "target" / "loop" / key)
    spec = check_plan(run)
    base = spec["base"]
    tasks = {row["id"]: row for row in spec["tasks"]}
    linux = any(row["linux"] for row in tasks.values())
    if action == "preflight":
        require({p.name for p in run.iterdir()} == {"request.json", *(f"{p}.md" for p in tasks)},
                "Unexpected files or run already used")
        (run / "integrated").mkdir()
        for cmd in ("pwsh", "git", "codex.exe", "cargo", "rustfmt", "cargo-clippy"):
            require(shutil.which(cmd), f"Missing {cmd}")
        subprocess.run(["codex.exe", "login", "status"], capture_output=True, check=True, timeout=20)
        print(json.dumps(list(tasks)))
        return

    if action == "check":
        name = Path.cwd().parent.name
    require(name in tasks or name == "integrated", "Unknown task")
    folder = run / name
    row = tasks.get(name)
    branch = f"dagu/{key}/{name}"
    work = folder / "work"
    if action == "parents":
        tips = [subject(run / p, reviewed=True)["sha"] for p in row["depends"]]
        parent = merge(base, tips)
        folder.mkdir()
        save(folder / "parent.json", {"sha": parent})
        print(parent)
    elif action == "scope":
        parent = os.environ["TASK_BASE"]
        require(read(folder / "parent.json")["sha"] == parent, "Wrong task base")
        require(snapshot(work, parent, branch, {}) == git("rev-parse", parent + "^{tree}"), "Dirty checkout")
        require(Path(cargo_manifest(work)) == work / "Cargo.toml", "Wrong Cargo project")
        checks.probe(work, row["linux"])
        if "seed" in row:
            seed = row["seed"]
            require(git("show", "-s", "--format=%P", seed) == parent, "Wrong seed base")
            edits = git("diff", "--name-status", "--no-renames", "-z", parent, seed).split("\0")
            paths = []
            for op, path in zip(edits[::2], edits[1::2]):
                require(row["files"].get(path) == op, "Seed outside scope")
                paths.append(path)
            require(paths and all(e.startswith(("100644 ", "100755 ")) for e in
                    git("ls-tree", "-r", seed).splitlines()), "Unsafe or empty seed")
            git("restore", "--worktree", "--source", seed, "--", *paths, cwd=work)
            require(snapshot(work, parent, branch, row["files"]) == git("rev-parse", seed + "^{tree}"),
                    "Seed mismatch")
    elif action == "check":
        inspect_candidate(folder, row, branch)
    elif action == "evidence":
        ready(folder, row)
        print(digest(folder / "verified.json"))
    elif action == "accept":
        require(digest(folder / "verified.json") == os.environ["VERIFIED_DIGEST"], "Evidence changed")
        result = ready(folder, row) if row else subject(folder)
        verdict(folder / "review.jsonl", result["sha"])
        git("update-ref", proof_ref(folder), proof(folder, store=True), "0" * 40)
        git("update-ref", f"refs/heads/verified/{key}/{name}", result["sha"], "0" * 40)
        if not row:
            print("manual" if spec["manual"] else "automatic")
    elif action == "integrate":
        tips = [subject(run / p, reviewed=True)["sha"] for p in tasks]
        print(merge(base, tips))
    elif action == "regression":
        sha = os.environ["INTEGRATION_COMMIT"]
        for p in tasks:
            git("merge-base", "--is-ancestor", subject(run / p, reviewed=True)["sha"], sha)
        attempt = folder / "regression"
        attempt.mkdir()
        verify(folder, base, sha, linux, attempt, branch)
        print(digest(folder / "verified.json"))
    elif action in ("inspect", "confirmed", "complete"):
        require(spec["manual"] == (action != "complete"), "Wrong confirmation path")
        result = subject(folder, reviewed=True)
        clean_head(work, result["sha"], branch)
        require(not git("status", "--porcelain", cwd=work), "Integrated files changed")
        for p in tasks:
            subject(run / p, reviewed=True)
        if action == "inspect":
            require(int(os.getenv("DAG_PUSHBACK_ITERATION") or 0) <= 1, "Manual recheck limit")
            print(result["sha"])
            return
        if spec["manual"]:
            manual = run / "manual.md"
            require(digest(manual) == os.environ["MANUAL_DIGEST"], "Manual evidence changed")
            lines = manual.read_text(encoding="utf-8-sig").strip().splitlines()
            require(len(lines) >= 2 and lines[0] == "PASS " + result["sha"], "Missing human confirmation")
            result["manual"] = digest(manual)
        save(run / "result.json", dict(result, branch=branch, run=key))
        print(result["sha"])
    else:
        raise ValueError("Unknown check")


def cargo_manifest(work):
    return subprocess.check_output(["cargo", "locate-project", "--message-format", "plain"],
                                   cwd=work, text=True, timeout=30).strip()


if __name__ == "__main__":
    action = sys.argv[1]
    try:
        gate(action, sys.argv[2] if len(sys.argv) > 2 else "integrated")
    except Exception as exc:
        if action != "check":
            raise
        # Only a diagnosed product failure requests another Dagu iteration.
        # A technical stop ends the repeat; 'evidence' must still find a valid receipt.
        folder = Path.cwd().parent
        run = ROOT / "target" / "loop" / os.environ["DAG_RUN_ID"]
        require(folder.parent == run and Path.cwd().name == "work" and regular(folder)
                and re.fullmatch("[a-z][a-z0-9-]{0,23}", folder.name), "Wrong worktree, no diagnostics written")
        retry = isinstance(exc, checks.Repair)
        message = f"{'REPAIR' if retry else 'BLOCKED'} {type(exc).__name__}: {exc}"
        print(message, flush=True)
        if not retry:
            (folder / "blocked").touch()
        path = folder / "failure.log"
        if os.path.lexists(path):
            regular(path)
        path.write_text(message, encoding="utf-8")
        sys.exit(1 if retry else 0)
