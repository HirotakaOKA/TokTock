"""Offline product gate regressions. No model or host toolchain required."""

import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import product_checks as checks


class ProductChecks(unittest.TestCase):
    def test_environment_does_not_request_an_edit(self):
        for name, code, output in (
            ('tests', 101, 'Verified new test files ... failed to mmap file (os error 1455)'),
            ("check", 101, "fatal error LNK1104"),
            ("check", 101, "no matching package named"),
            ("check", 1, "windows sandbox failed"),
            ("tests", 1, "owner setup failed"),
            ("linux", 1, "bwrap: failed"),
            ("linux", 124, "PTY test started"),
            ("packaging", 1, "Permission denied"),
        ):
            with self.subTest(output=output), self.assertRaises(RuntimeError):
                checks.evaluate(name, code, output, "example.log")

    def test_false_success_is_rejected(self):
        for name, output in (("tests", "test result: ok."), ("packaging", "Ran 0 tests in 0s\nOK"),
                             ("linux", "PTY test completed"), ("linux", "PASS one\n" * 4)):
            with self.subTest(name=name), self.assertRaises(RuntimeError):
                checks.evaluate(name, 0, output, "example.log")

    def test_candidate_failure_reports_diagnosis(self):
        for name, output in (("check", "error[E0308]"), ("fmt", "Diff in src/lib.rs"),
                             ("linux", "PTY test started\nAssertionError")):
            with self.subTest(name=name), self.assertRaisesRegex(checks.Repair, "example.log"):
                checks.evaluate(name, 1, output, "example.log")

    @patch.dict(os.environ, {"TOKTOCK_WSL_CACHE": "../outside"})
    def test_wsl_cache_is_not_an_arbitrary_path(self):
        with self.assertRaises(ValueError):
            checks.linux_command()

    @patch("subprocess.check_output", return_value=b"120000 blob f\tlink\0")
    def test_refuse_links_before_archiving(self, command):
        with self.assertRaises(ValueError):
            checks.archive(Path("."), "HEAD")
        self.assertEqual(command.call_count, 1)

    @patch("subprocess.check_output", return_value="1" * 40)
    def test_commands_stop_and_record_first_failure(self, _git):
        with TemporaryDirectory() as temp:
            evidence = Path(temp)
            with patch("subprocess.run", return_value=subprocess.CompletedProcess([], 101)) as run:
                with self.assertRaises(checks.Repair):
                    checks.verify(evidence, evidence, False)
                self.assertEqual(run.call_count, 1)
            row = json.loads((evidence / "commands.jsonl").read_text(encoding="utf-8"))
            self.assertEqual((row["exit"], row["sha"], row["log"]), (101, "1" * 40, "check.log"))
            self.assertEqual(row["command"][:len(checks.SANDBOX)], checks.SANDBOX)
            self.assertIn("cargo check --locked", row["command"][-1])
            with self.assertRaises(FileExistsError):
                checks.verify(evidence, evidence, False)

    @patch("subprocess.check_output", return_value="2" * 40)
    @patch("subprocess.run", side_effect=subprocess.TimeoutExpired(["cargo"], 1))
    def test_timeout_cannot_be_a_pass(self, _run, _git):
        with TemporaryDirectory() as temp:
            evidence = Path(temp)
            with self.assertRaises(subprocess.TimeoutExpired):
                checks.verify(evidence, evidence, False)
            row = json.loads((evidence / "commands.jsonl").read_text(encoding="utf-8"))
            self.assertIsNone(row["exit"])
