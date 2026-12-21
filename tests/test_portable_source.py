"""TP06 source checks against a clean checkout with diverging Git histories."""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from portable_checks import check_manifest, review_diff

from scripts.check_vendor_inventory import git_environment

FIXTURES = Path(__file__).resolve().parent / "fixtures/portable"


@unittest.skip("TP06 red checkpoint for #627")
class SourceChecks(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.tools = os.environ["PATH"]
        self.env = git_environment()
        self.env.update(
            HOME=str(self.root),
            GIT_AUTHOR_NAME="Fixture",
            GIT_AUTHOR_EMAIL="fixture@example.com",
            GIT_AUTHOR_DATE="2000-01-01T00:00:00Z",
            GIT_COMMITTER_NAME="Fixture",
            GIT_COMMITTER_EMAIL="fixture@example.com",
            GIT_COMMITTER_DATE="2000-01-01T00:00:00Z",
        )
        self.git("init", "--quiet")
        shutil.copyfile(FIXTURES / "vendor-v1.schema.json", self.root / "selected.json")
        self.git("add", "selected.json")
        self.git("commit", "-qm", "Schema")
        self.common = self.git("rev-parse", "HEAD")
        (self.root / "base-only").touch()
        self.git("add", "base-only")
        self.git("commit", "-qm", "Advance base")
        self.base = self.git("rev-parse", "HEAD")
        self.git("switch", "--detach", self.common)
        shutil.copyfile(FIXTURES / "manifest.json", self.root / "manifest.json")
        self.git("add", "manifest.json")
        self.git("commit", "-qm", "Candidate")
        self.head = self.git("rev-parse", "HEAD")
        self.assertEqual(self.git("status", "--porcelain"), "")

    def git(self, *args: str) -> str:
        return (
            subprocess.run(
                ["git", *args],
                cwd=self.root,
                env=self.env,
                timeout=10,
                check=True,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
            )
            .stdout.decode("ascii")
            .strip()
        )

    def test_clean_candidate_uses_selected_schema_and_verified_merge_base(self) -> None:
        # RFC 0022 Review and CI. The base tip also changes base-only.
        manifest = json.loads((self.root / "manifest.json").read_bytes())
        self.assertEqual(
            check_manifest(manifest, schema=self.root / "selected.json"), "valid"
        )
        observed = review_diff(
            self.root, base=self.base, head=self.head, tools=self.tools
        )
        self.assertEqual(observed, (self.common, b"manifest.json\0"))

    def test_missing_git_leaves_review_incomplete(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "^missing git$"):
            review_diff(self.root, base=self.base, head=self.head, tools=str(self.root))

    def test_disconnected_histories_have_no_merge_base(self) -> None:
        orphan = self.git("commit-tree", "HEAD^{tree}", "-m", "Unrelated root")
        with self.assertRaisesRegex(RuntimeError, "^incomplete merge base$"):
            review_diff(self.root, base=orphan, head=self.head, tools=self.tools)

    def test_shallow_history_is_incomplete_even_with_a_visible_base(self) -> None:
        (self.root / ".git/shallow").write_text(self.common + "\n", encoding="ascii")
        self.assertEqual(self.git("merge-base", self.base, self.head), self.common)
        with self.assertRaisesRegex(RuntimeError, "^shallow history$"):
            review_diff(self.root, base=self.base, head=self.head, tools=self.tools)

    def test_review_of_another_head_is_incomplete(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "^wrong checkout$"):
            review_diff(self.root, base=self.base, head=self.common, tools=self.tools)

    def test_missing_base_object_cannot_produce_an_empty_diff(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "^incomplete merge base$"):
            review_diff(
                self.root, base="0" * len(self.head), head=self.head, tools=self.tools
            )
