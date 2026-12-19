"""Check the fake GitHub issue-comment read and write used by views publish."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

FAKE_GH = Path(__file__).resolve().with_name("fake_gh.py")


class FakeGhCommentsTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.scratch = Path(directory.name)
        self.state_path = self.scratch / "state.json"
        self.log_path = self.scratch / "log"
        self.log_path.write_text("", encoding="utf-8")
        self.state = {
            "issue_comments": {
                "1001": {
                    "id": 1001,
                    "issue": "o/r#1",
                    "author": "github-actions[bot]",
                    "author_type": "Bot",
                    "body": "planted",
                }
            }
        }
        self.write_state()

    def write_state(self):
        self.state_path.write_text(json.dumps(self.state), encoding="utf-8")

    def gh(self, args, stdin=None):
        env = os.environ.copy()
        env["FAKE_GH_STATE"] = str(self.state_path)
        env["FAKE_GH_LOG"] = str(self.log_path)
        return subprocess.run(
            ["python3", str(FAKE_GH), *args],
            input=stdin,
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )

    def test_get_reads_the_comment_by_id(self):
        result = self.gh(["api", "repos/o/r/issues/comments/1001"])
        self.assertEqual(result.returncode, 0, result.stderr)
        payload = json.loads(result.stdout)
        self.assertEqual(payload["id"], 1001)
        self.assertEqual(payload["body"], "planted")
        self.assertEqual(payload["user"]["login"], "github-actions[bot]")
        self.assertIn("/issues/1", payload["issue_url"])

    def test_patch_replaces_only_that_comment_body(self):
        result = self.gh(
            ["api", "-X", "PATCH", "repos/o/r/issues/comments/1001", "--input", "-"],
            stdin=json.dumps({"body": "written"}),
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        saved = json.loads(self.state_path.read_text(encoding="utf-8"))
        self.assertEqual(saved["issue_comments"]["1001"]["body"], "written")

    def test_a_missing_comment_is_not_found(self):
        result = self.gh(["api", "repos/o/r/issues/comments/1999"])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("404", result.stderr)
