"""skills/taskalisk/SKILL.md: the issue-template install snippet, checked offline."""
import os
import pathlib
import re
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
SKILL = ROOT / "skills" / "taskalisk" / "SKILL.md"
TEMPLATES = ROOT / "skills" / "taskalisk" / "templates" / "issue"


def install_snippet():
    """The shipped template-copy recipe from the Issue templates section."""
    text = SKILL.read_text(encoding="utf-8")
    match = re.search(
        r"(?ms)^## Issue templates\n.*?^```sh\n(.*?)^```\n",
        text,
    )
    if not match:
        raise AssertionError("Issue templates section has no sh install snippet")
    return match.group(1)


def run_snippet(cwd, env):
    """Run the shipped snippet in interactive Bash, as a pasted install would."""
    return subprocess.run(
        ["bash", "--noprofile", "--norc", "-i", "-c", install_snippet()],
        cwd=cwd,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        universal_newlines=True,
        timeout=10,
    )


class TaskaliskSkillInstallSnippetTest(unittest.TestCase):
    def test_unset_skill_dir_does_not_write_templates(self):
        snippet_env = os.environ.copy()
        snippet_env.pop("SKILL_DIR", None)
        snippet_env["REPO"] = "taskalisk/taskalisk"
        with tempfile.TemporaryDirectory() as tmp:
            result = run_snippet(tmp, snippet_env)
            written = pathlib.Path(tmp) / ".github" / "ISSUE_TEMPLATE"
            names = sorted(p.name for p in written.iterdir()) if written.is_dir() else []
            self.assertNotEqual(
                result.returncode,
                0,
                "unset SKILL_DIR exited 0; stderr=%r" % (result.stderr,),
            )
            self.assertEqual(
                names,
                [],
                "unset SKILL_DIR wrote %s; stderr=%r" % (names, result.stderr),
            )

    def test_set_skill_dir_copies_every_template(self):
        snippet_env = os.environ.copy()
        snippet_env["SKILL_DIR"] = str(ROOT / "skills" / "taskalisk")
        snippet_env["REPO"] = "taskalisk/taskalisk"
        expected = sorted(
            p.name for p in TEMPLATES.iterdir() if p.is_file() and not p.name.startswith(".")
        )
        with tempfile.TemporaryDirectory() as tmp:
            result = run_snippet(tmp, snippet_env)
            written = pathlib.Path(tmp) / ".github" / "ISSUE_TEMPLATE"
            names = sorted(p.name for p in written.iterdir()) if written.is_dir() else []
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(names, expected)
            task = (written / "task.md").read_text(encoding="utf-8")
            self.assertIn("taskalisk/taskalisk#NEW", task)
            self.assertNotIn("OWNER/REPO#NEW", task)
