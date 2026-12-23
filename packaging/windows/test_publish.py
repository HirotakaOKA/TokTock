"""All remote responses are local fixtures. These tests never call GitHub."""

from io import BytesIO
import json
from pathlib import Path
import posixpath
import re
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import publish
from build import ROOT, portable_docs, verify_imports
from publish import ARCHIVE, CHECK, DOCS, REPO, TAG, VERSION, ZIP, sha


COMMIT = "a" * 40


def archive(entries):
    data = BytesIO()
    with ZipFile(data, "w") as z:
        for name, content in entries.items():
            z.writestr(name, content)
    return data.getvalue()


def artifact():
    exe = bytearray(1024)
    exe[:2] = b"MZ"
    exe[60] = 128
    exe[128:134] = b"PE\0\0\x64\x86"
    manifest = dict(
        product="TokTock", target="windows-x64", version=VERSION, schema_version=1, exe_sha256=sha(exe)
    )
    docs = {f"{ARCHIVE}/{path}": "test" for path in [*DOCS, "THIRD_PARTY_NOTICES.txt"]}
    docs[ARCHIVE + "/toktock.exe"] = exe
    docs[ARCHIVE + "/manifest.json"] = json.dumps(manifest)
    data = archive(docs)
    return {ZIP: data, CHECK: (sha(data) + "  " + ZIP + "\n").encode()}


class Dependencies(unittest.TestCase):
    def test_system_dlls_only(self):
        verify_imports([
            "KERNEL32.dll", "ADVAPI32.DLL", "api-ms-win-crt-runtime-l1-1-0.dll",
            "COMCTL32.dll", "DWrite.DLL", "D2D1.dll",
        ])
        for bad in (
            [],
            ["kernel32.dll", "VCRUNTIME140.dll"],
            ["kernel32.dll", "sqlite3.dll"],
            ["kernel32.dll", "libgcc_s_seh-1.dll"],
            ["kernel32.dll", "api-ms-win-../extra.dll"],
        ):
            with self.assertRaises(ValueError):
                verify_imports(bad)


class Documentation(unittest.TestCase):
    def test_portable_markdown_links_resolve_with_original_archive_paths(self):
        docs = portable_docs()
        self.assertEqual(set(docs), set(DOCS))
        self.assertNotIn(b"docs/images/toktock-overview.png", docs["README.md"])
        self.assertEqual((ROOT / "docs/images/toktock-overview.png").read_bytes()[:8],
                         b"\x89PNG\r\n\x1a\n")
        for path, body in docs.items():
            for link in re.findall(rb"\]\(([^)#\s]+\.md)(?:#[^)]*)?\)", body):
                target = link.decode("utf-8")
                if "://" not in target:
                    with self.subTest(path=path, target=target):
                        self.assertIn(posixpath.normpath(posixpath.join(posixpath.dirname(path), target)), docs)


class Publish(unittest.TestCase):
    package = None

    def setUp(self):
        self.repo = dict(
            full_name=REPO,
            private=False,
            visibility="public",
            archived=False,
            default_branch="main",
            permissions=dict(push=True),
        )
        self.run_info = dict(
            id=7,
            run_attempt=1,
            path=".github/workflows/windows.yml",
            event="push",
            head_branch="main",
            head_sha=COMMIT,
            head_repository=dict(full_name=REPO),
            status="completed",
            conclusion="success",
        )
        self.files = self.package or artifact()
        self.outer = archive(self.files)
        self.item = dict(
            id=36,
            name=f"{ARCHIVE}-{COMMIT}",
            expired=False,
            workflow_run=dict(id=7, head_sha=COMMIT),
            size_in_bytes=len(self.outer),
            digest="sha256:" + sha(self.outer),
        )
        self.release = dict(
            id=12,
            url=f"https://api.github.com/repos/{REPO}/releases/12",
            tag_name=TAG,
            draft=True,
            prerelease=False,
            target_commitish=COMMIT,
            assets=[
                dict(id=i, name=k, state="uploaded", digest="sha256:" + sha(data), size=len(data))
                for i, (k, data) in enumerate(self.files.items(), 1)
            ],
        )
        self.created = self.published = False
        self.main = COMMIT
        self.downloads = []
        self.protected = True
        self.tag = dict(ref=f"refs/tags/{TAG}", object=dict(type="commit", sha=COMMIT))
        self.tag_object = dict(type="commit", sha=COMMIT)
        self.local_branch = "main"
        self.addCleanup(patch.stopall)
        patch.object(publish, "output", side_effect=lambda *args: COMMIT if "HEAD" in args else self.local_branch if "branch" in args else "").start()
        patch.object(publish, "api", side_effect=self.api).start()
        patch.object(publish, "gh", side_effect=self.gh).start()

    def gh(self, *args):
        self.assertEqual(args[:3], ("release", "create", TAG))
        self.assertEqual(args[args.index("--repo") + 1], "github.com/" + REPO)
        self.assertEqual(args[args.index("--target") + 1], COMMIT)
        self.assertIn("--draft", args)
        self.assertIn("--verify-tag", args)
        self.assertEqual({Path(p).name: Path(p).read_bytes() for p in args[-2:]}, self.files)
        self.created = True

    def api(self, path, *args, method="GET", binary=False):
        if method == "PATCH":
            self.assertEqual(path, "/releases/12")
            self.assertTrue(self.created)
            self.assertIn("draft=false", args)
            self.assertIn("make_latest=true", args)
            self.published = True
            self.release["draft"] = False
            return self.release
        self.assertEqual(method, "GET")
        if path.startswith("/releases/assets/"):
            self.assertTrue(binary)
            self.assertEqual(args, ("-H", "Accept: application/octet-stream"))
            self.downloads.append(self.published)
        return {
            "": self.repo,
            "/branches/main": dict(protected=self.protected, commit=dict(sha=self.main)),
            "/actions/runs/7": self.run_info,
            "/actions/runs/7/artifacts": dict(artifacts=[self.item]),
            "/actions/artifacts/36/zip": self.outer,
            f"/git/ref/tags/{TAG}": self.tag,
            f"/git/tags/{'f' * 40}": dict(object=self.tag_object),
            "/releases?per_page=100": [self.release] if self.created else [],
            "/releases/latest": self.release,
            f"/commits/{TAG}": dict(sha=COMMIT),
            "/releases/assets/1": self.files[ZIP],
            "/releases/assets/2": self.files[CHECK],
        }[path]

    @patch("builtins.print")
    def test_end_to_end_release_of_exact_bytes(self, output):
        publish.publish(7)
        self.assertTrue(self.published)
        self.assertIn(sha(self.files[ZIP]), output.call_args.args[0])
        self.assertEqual(self.downloads, [False, False, True, True])

    def test_pre_downloaded_actions_archive_is_checked_against_live_digest(self):
        with tempfile.TemporaryDirectory() as directory:
            archive_path = Path(directory) / "actions.zip"
            archive_path.write_bytes(self.outer[:-1] + b"x")
            with self.assertRaisesRegex(RuntimeError, "artifact digest"):
                publish.publish(7, archive_path)
            self.assertFalse(self.created)

            archive_path.write_bytes(self.outer)
            publish.publish(7, archive_path)
            self.assertTrue(self.published)

    def after_draft(self, change):
        def created(*args):
            self.gh(*args)
            change()

        with patch.object(publish, "gh", side_effect=created), self.assertRaises(RuntimeError):
            publish.publish(7)
        self.assertTrue(self.created)
        self.assertFalse(self.published)

    def test_repo_visibility_changes_after_drafting(self):
        self.after_draft(lambda: self.repo.update(private=True, visibility="private"))

    def test_main_moves_after_drafting(self):
        self.after_draft(lambda: setattr(self, "main", "d" * 40))

    def test_tag_moves_after_drafting(self):
        self.after_draft(lambda: self.tag["object"].update(sha="b" * 40))

    def test_protection_removed_after_drafting(self):
        self.after_draft(lambda: setattr(self, "protected", False))

    def test_run_restarts_after_drafting(self):
        self.after_draft(lambda: self.run_info.update(status="in_progress", conclusion=None))

    def test_another_attempt_finishes_while_drafting(self):
        self.after_draft(lambda: self.run_info.update(run_attempt=2))

    def test_wrong_draft_bytes_are_blocked_before_publishing(self):
        def corruption(path, *args, **kw):
            if path == "/releases/assets/1" and not self.published:
                return b"changed"
            return self.api(path, *args, **kw)

        with patch.object(publish, "api", side_effect=corruption), self.assertRaises(RuntimeError):
            publish.publish(7)
        self.assertTrue(self.created)
        self.assertFalse(self.published)

    def test_mislabelled_or_expired_artifact(self):
        for change in [
            {"expired": True},
            {"name": "another"},
            {"workflow_run": dict(id=7, head_sha="b" * 40)},
            {"digest": "sha256:" + "c" * 64},
            {"size_in_bytes": len(self.outer) + 1},
        ]:
            with self.subTest(change=change), patch.dict(self.item, change), self.assertRaises(RuntimeError):
                publish.publish(7)
        self.assertFalse(self.created)

    def test_unknown_visibility_or_unwritable_repo_refused(self):
        for key, value in [
            ("visibility", "internal"),
            ("private", True),
            ("archived", True),
            ("permissions", {"push": False}),
            ("full_name", "different/project"),
        ]:
            with self.subTest(key=key), patch.dict(self.repo, {key: value}), self.assertRaises(RuntimeError):
                publish.publish(7)
        self.assertFalse(self.created)

    def test_run_for_other_source_or_failed_refused(self):
        for key, value in [
            ("head_sha", "b" * 40),
            ("path", "other.yml"),
            ("event", "pull_request"),
            ("conclusion", "failure"),
            ("status", "in_progress"),
            ("head_branch", "feature"),
        ]:
            with (
                self.subTest(key=key),
                patch.dict(self.run_info, {key: value}),
                self.assertRaises(RuntimeError),
            ):
                publish.publish(7)
        self.assertFalse(self.created)

    def test_changed_artifact_never_reaches_github(self):
        self.outer = self.outer[:-1] + b"x"
        with self.assertRaises(RuntimeError):
            publish.publish(7)
        self.assertFalse(self.created)

    def test_tag_missing_or_on_other_commit(self):
        for tag in ({}, dict(ref=f"refs/tags/{TAG}", object=dict(type="commit", sha="d" * 40))):
            self.tag = tag
            with self.assertRaisesRegex(RuntimeError, "tag"):
                publish.publish(7)
        self.assertFalse(self.created)

    def test_annotated_tag_on_main(self):
        self.tag["object"].update(type="tag", sha="f" * 40)
        publish.publish(7)
        self.assertTrue(self.published)

    def test_unprotected_main_and_local_feature_branch_refused(self):
        self.protected = False
        with self.assertRaisesRegex(RuntimeError, "protection"):
            publish.publish(7)
        self.protected = True
        self.local_branch = "feature"
        with self.assertRaisesRegex(RuntimeError, "check out main"):
            publish.publish(7)
        self.assertFalse(self.created)

    def test_tag_must_have_stable_version(self):
        with patch.object(publish, "TAG", "v0.2.1-rc.1"), self.assertRaisesRegex(RuntimeError, "stable"):
            publish.publish(7)
        self.assertFalse(self.created)

    def test_changed_upload_stays_draft(self):
        self.release["assets"][0]["digest"] = "sha256:" + "b" * 64
        with self.assertRaises(RuntimeError):
            publish.publish(7)
        self.assertTrue(self.created)
        self.assertFalse(self.published)


if __name__ == "__main__":
    if "--package" in sys.argv:
        sys.argv.remove("--package")
        Publish.package = {name: (ROOT / "dist" / name).read_bytes() for name in (ZIP, CHECK)}
    unittest.main()
