"""Isolated Git and evidence tests. No Dagu credentials, network or previous runs."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import candidate as c


class Boundary(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.work = self.root / "work"
        self.work.mkdir()
        self.branch = "dagu/test0001/a"
        self.git("init", "-q", "-b", self.branch)
        self.git("config", "core.autocrlf", "true")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "qa@example.invalid")
        (self.work / "tests").mkdir()
        self.file = self.work / "tests/example.rs"
        self.file.write_text("original\n")
        (self.work / ".gitignore").write_text("target/\n*.tmp\n")
        self.git("add", ".")
        self.git("commit", "-qm", "fixture")
        self.base = self.git("rev-parse", "HEAD")
        self.folder = self.root / "test0001" / "a"
        self.folder.mkdir(parents=True)
        self.run = self.folder.parent
        self.brief = self.run / "a.md"
        self.brief.write_text("受入条件", encoding="utf-8")
        self.row = dict(id="a", files={"tests/example.rs": "M"}, depends=[], linux=False,
                        brief=c.digest(self.brief))
        self.request = dict(base=self.base, manual=False, tasks=[self.row])

    def git(self, *args):
        return c.git(*args, cwd=self.work)

    def snapshot(self, scope):
        return c.snapshot(self.work, self.base, self.branch, scope)

    def validate(self):
        path = self.run / "request.json"
        path.write_text(json.dumps(self.request))
        return c.validate(self.run, c.digest(path))

    def test_allow_add_change_delete_without_staging(self):
        self.file.write_text("changed\n")
        extra = self.work / "tests/new.rs"
        extra.write_text("new\n")
        tree = self.snapshot({"tests/example.rs": "M", "tests/new.rs": "A"})
        self.assertEqual(self.git("show", tree + ":tests/new.rs"), "new")
        self.assertEqual(self.git("diff", "--cached", "--name-only"), "")
        extra.unlink()
        self.file.unlink()
        with self.assertRaises(ValueError):
            self.snapshot({"tests/example.rs": "M"})
        self.snapshot({"tests/example.rs": "D"})

    def test_ignored_and_protected_file(self):
        for name in ["stray.tmp", "unlisted", "controls.ps1"]:
            path = self.work / name
            path.touch()
            with self.assertRaises(ValueError):
                self.snapshot({})
            path.unlink()
        (self.work / "target").touch()
        with self.assertRaisesRegex(ValueError, "build output"):
            self.snapshot({})
        (self.work / "target").unlink()
        (self.work / "target").mkdir()
        (self.work / "target/output").touch()
        self.snapshot({})

    def test_forbidden_scope(self):
        for path in ["../outside", "D:/private", ".dagu/verdict.json", "tests/.git/x", "src/AGENTS.md",
                     "tests/aux.txt", "tests/a:stream", "packaging/windows/test_publish.py", "src/./x"]:
            with self.subTest(path=path):
                self.assertFalse(c.source(path))

    def test_hardlink(self):
        extra = self.work / "tests/new.rs"
        os.link(self.file, extra)
        with self.assertRaises(ValueError):
            self.snapshot({"tests/new.rs": "A"})

    def test_stage_and_head(self):
        self.file.write_text("changed")
        self.git("add", ".")
        with self.assertRaises(ValueError):
            self.snapshot({"tests/example.rs": "M"})
        self.git("commit", "-qm", "unexpected")
        with self.assertRaises(ValueError):
            self.snapshot({})

    def test_approval_and_instructions(self):
        self.validate()
        with self.assertRaises(ValueError):
            c.validate(self.run, "0" * 64)
        self.brief.write_text("replaced")
        with self.assertRaises(ValueError):
            self.validate()

    def test_dependency_and_overlap(self):
        (self.run / "b.md").write_bytes(self.brief.read_bytes())
        other = dict(self.row, id="b")
        self.request["tasks"].append(other)
        with self.assertRaises(ValueError):
            self.validate()
        other["depends"] = ["a"]
        self.validate()
        other["depends"] = ["absent"]
        with self.assertRaises(ValueError):
            self.validate()

    def test_conflicting_commits_do_not_integrate(self):
        tips = []
        for content in ["first", "conflict"]:
            self.file.write_text(content)
            tree = self.snapshot({"tests/example.rs": "M"})
            tips.append(self.git("commit-tree", tree, "-p", self.base, "-m", content))
        with patch.object(c, "git", self.git_copy()), self.assertRaises(subprocess.CalledProcessError):
            c.merge(self.base, tips)

    def git_copy(self):
        original = c.git
        return lambda *args, **kw: original(*args, **dict({"cwd": self.work}, **kw))

    def test_linux_required_for_terminal(self):
        self.row["files"] = {"src/tui/render.rs": "M"}
        with self.assertRaises(ValueError):
            self.validate()
        self.row["linux"] = True
        self.validate()

    def test_no_weak_verdict(self):
        path = self.folder / "review.jsonl"
        for change in [dict(approved=False), dict(sha="0" * 40), dict(blockers=["broken"]),
                       dict(unverified=["coverage"]), dict(evidence=""), {}]:
            result = dict(sha=self.base, approved=True, evidence="diff checked", blockers=[], unverified=[])
            result.update(change)
            decision = self.folder / "decision.json"
            decision.write_text(json.dumps(result))
            event = dict(type="item.completed", item=dict(type="agent_message", text=json.dumps(result)))
            path.write_text(json.dumps(event) + '\n{"type":"turn.completed"}\n')
            if change:
                with self.assertRaises(ValueError):
                    c.verdict(path, self.base)
            else:
                c.verdict(path, self.base)
                decision.write_text("{}")
                with self.assertRaises(ValueError):
                    c.verdict(path, self.base)
            path.write_text(json.dumps(event))
            with self.assertRaises(ValueError):
                c.verdict(path, self.base)

    @patch.object(os, "environ", dict(os.environ, LOOP_APPROVAL="A"))
    def test_sealed_evidence_and_technical_stop(self):
        logs = self.folder / "try-0" / "logs"
        logs.mkdir(parents=True)
        log = logs / "tests.log"
        log.write_text("ok")
        record = self.folder / "verified.json"
        rec = dict(attempt="try-0", logs={log.name: c.digest(log)}, approval="A",
                   sha=self.base, tree=self.git("rev-parse", "HEAD^{tree}"))
        c.save(record, rec)
        with patch.object(c, "git", self.git_copy()):
            ref = c.proof_ref(self.folder) + "-checks"
            c.git("update-ref", ref, c.fingerprint(record, store=True), "0" * 40)
            c.subject(self.folder)
            log.unlink()
            with self.assertRaises(FileNotFoundError):
                c.subject(self.folder)
            log.write_text("tampered")
            with self.assertRaises(ValueError):
                c.subject(self.folder)
            log.write_text("ok")
            original = record.read_bytes()
            record.write_text(json.dumps(dict(rec, logs={})))
            with self.assertRaises(ValueError):
                c.subject(self.folder)
            record.write_bytes(original)
            (self.folder / "blocked").touch()
            with self.assertRaises(ValueError):
                c.subject(self.folder)

    @patch.object(os, "environ", dict(os.environ, DAG_RUN_ID="test0001"))
    def test_manual_confirmation_cannot_be_skipped(self):
        self.request["manual"] = True
        with patch.object(c, "ROOT", self.root), patch.object(c, "check_plan", return_value=self.request):
            run = self.root / "target/loop/test0001"
            run.mkdir(parents=True)
            with self.assertRaisesRegex(ValueError, "confirmation path"):
                c.gate("complete", "integrated")
            self.assertFalse((run / "result.json").exists())

    def test_candidate_changed_while_waiting_for_review(self):
        self.file.write_text("working change")
        record = dict(tree=self.snapshot(self.row["files"]), base=self.base)
        with patch.object(c, "subject", return_value=record):
            # Exercise the real Git comparison on a retained worktree after verification.
            c.git("worktree", "add", "-q", "--detach", str(self.folder / "work"), self.base, cwd=self.work)
            self.git("switch", "-q", "--detach")
            c.git("switch", "-q", self.branch, cwd=self.folder / "work")
            target = self.folder / "work/tests/example.rs"
            target.write_text("working change")
            c.ready(self.folder, self.row)
            target.write_text("unreviewed change")
            with self.assertRaisesRegex(ValueError, "no longer matches"):
                c.ready(self.folder, self.row)

    def test_wrong_workspace_or_branch_stops_before_model(self):
        with self.assertRaises(ValueError):
            c.clean_head(self.work, self.base, "dagu/other/a")
        with self.assertRaises(FileNotFoundError):
            c.clean_head(self.work / "tests", self.base, self.branch)

    def test_no_implicit_task_or_duplicate_start(self):
        for ident in ("integrated", "manual", "../unrelated"):
            self.row["id"] = ident
            with self.assertRaises(ValueError):
                self.validate()
        run = self.root / "target/loop/test0001"
        run.mkdir(parents=True)
        (run / "integrated").mkdir()
        with patch.object(c, "ROOT", self.root), patch.object(c, "check_plan", return_value=self.request), \
                patch.object(os, "environ", dict(os.environ, DAG_RUN_ID="test0001")), \
                patch("subprocess.run") as start, self.assertRaisesRegex(ValueError, "already used"):
            c.gate("preflight", "integrated")
        start.assert_not_called()

    def test_seed_is_checked_against_scope_and_parent(self):
        self.file.write_text("seed\n")
        tree = self.snapshot(self.row["files"])
        seed = self.git("commit-tree", tree, "-p", self.base, "-m", "seed")
        self.git("restore", "--worktree", "--", "tests/example.rs")
        run = self.root / "target/loop/test0001"
        folder = run / "a"
        folder.mkdir(parents=True)
        c.save(folder / "parent.json", {"sha": self.base})
        original = self.work
        other = folder / "work"
        self.git("worktree", "add", "-q", "-b", "staging", str(other), self.base)
        self.git("switch", "-q", "--detach")
        c.git("switch", "-q", self.branch, cwd=other)
        with patch.object(c, "ROOT", self.root), patch.object(c, "check_plan", return_value=self.request), \
                patch.object(c, "git", self.git_copy()), patch.object(c.checks, "probe"), \
                patch.object(c, "cargo_manifest", return_value=other / "Cargo.toml"), \
                patch.object(os, "environ", dict(os.environ, DAG_RUN_ID="test0001", TASK_BASE=self.base)):
            self.row["seed"] = self.base
            with self.assertRaisesRegex(ValueError, "Wrong seed base"):
                c.gate("scope", "a")
            self.row.update(seed=seed, files={"tests/other.rs": "M"})
            with self.assertRaisesRegex(ValueError, "outside scope"):
                c.gate("scope", "a")
            self.row["files"] = {"tests/example.rs": "M"}
            c.gate("scope", "a")
            self.assertEqual((other / "tests/example.rs").read_text(), "seed\n")
            self.assertEqual((original / "tests/example.rs").read_text(), "original\n")
            with self.assertRaises(ValueError):
                c.gate("scope", "a")

    def test_dependency_without_review_cannot_start(self):
        run = self.root / "target/loop/test0001"
        run.mkdir(parents=True)
        self.request["tasks"].append(dict(self.row, id="b", depends=["a"]))
        with patch.object(c, "ROOT", self.root), patch.object(c, "check_plan", return_value=self.request), \
                patch.object(os, "environ", dict(os.environ, DAG_RUN_ID="test0001")), \
                patch.object(c, "git", self.git_copy()), self.assertRaises(subprocess.CalledProcessError):
            c.gate("parents", "b")
        self.assertFalse((run / "b").exists())

    def test_missing_or_wrong_sha_log_stops_before_review(self):
        def wrong(root, logs, linux):
            rows = [dict(log=name + ".log", exit=0, sha="0" * 40) for name in c.checks.WINDOWS]
            if logs.parent.name == "try-0":
                rows = []
            (logs / "commands.jsonl").write_text("\n".join(map(json.dumps, rows)))

        with patch.object(c, "git", self.git_copy()), patch.object(c, "check_diff"), \
                patch.object(c.checks, "verify", side_effect=wrong):
            for index in range(2):
                attempt = self.folder / f"try-{index}"
                attempt.mkdir()
                with self.assertRaisesRegex(ValueError, "unrelated"):
                    c.verify(self.folder, self.base, self.base, False, attempt)
                self.assertFalse((self.folder / "verified.json").exists())

    def test_unavailable_temporaries_dependencies_and_wsl(self):
        for failing, detail in enumerate(("Access denied to TEMP", "Python unavailable", "WSL unavailable")):
            good = subprocess.CompletedProcess([], 0)
            failed = subprocess.CompletedProcess([], 1, detail.encode(), b"")
            with patch.object(c.checks, "linux_command", return_value=["wsl.exe"]), \
                    patch.object(c.checks, "archive", return_value=b"fixture"), \
                    patch("subprocess.run", side_effect=[good] * failing + [failed]) as run, \
                    self.assertRaisesRegex(RuntimeError, detail):
                c.checks.probe(self.work, True)
            self.assertEqual(run.call_count, failing + 1)

    def test_manual_proof_and_pushback_stay_bound_to_review(self):
        run = self.root / "target/loop/test0001"
        run.mkdir(parents=True)
        proof = run / "manual.md"
        self.request["manual"] = True
        env = dict(os.environ, DAG_RUN_ID="test0001", DAG_PUSHBACK_ITERATION="2", MANUAL_DIGEST="-")
        with patch.object(c, "ROOT", self.root), patch.object(c, "check_plan", return_value=self.request), \
                patch.object(c, "subject", return_value=dict(sha=self.base)), patch.object(c, "clean_head"), \
                patch.object(c, "git", return_value=""), patch.object(os, "environ", env):
            with self.assertRaisesRegex(ValueError, "recheck limit"):
                c.gate("inspect", "integrated")
            with self.assertRaises(FileNotFoundError):
                c.gate("confirmed", "integrated")
            proof.write_text(f"PASS {self.base}\n")
            env["MANUAL_DIGEST"] = c.digest(proof)
            with self.assertRaisesRegex(ValueError, "Missing human"):
                c.gate("confirmed", "integrated")
            proof.write_text(f"PASS {self.base}\nObserved the boundary case\n")
            with self.assertRaisesRegex(ValueError, "changed"):
                c.gate("confirmed", "integrated")
            self.assertFalse((run / "result.json").exists())
            env["MANUAL_DIGEST"] = c.digest(proof)
            c.gate("confirmed", "integrated")
            self.assertEqual(c.read(run / "result.json")["manual"], c.digest(proof))
            with self.assertRaises(FileExistsError):
                c.gate("confirmed", "integrated")
