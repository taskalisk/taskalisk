"""skills/taskalisk-explorer: the shipped explorer skill, its bundled template, and portable paths."""
import json
import os
import pathlib
import re
import shutil
import stat
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
SKILL_DIR = ROOT / "skills" / "taskalisk-explorer"
SKILL = SKILL_DIR / "SKILL.md"
RENDERER = SKILL_DIR / "scripts" / "explore.mjs"
TEMPLATE = SKILL_DIR / "assets" / "viewer.html"
BUILD = SKILL_DIR / "viewer" / "build.cjs"
PACKAGE = SKILL_DIR / "package.json"
VENDOR = SKILL_DIR / "viewer" / "vendor"
THIS_TEST = pathlib.Path(__file__)
SIBLING_CHECKOUT = re.compile(r"PROJECTS_DIR|footprint/node_modules|examples/web-gpu")
# Built from pieces so this file never contains a machine-local home path itself.
HOME_PATH = re.compile("|".join(["/" + "Users/", "/" + "home/", r"[A-Za-z]:\\" + "Users", "/" + "private/var"]))
HOST_SKILL = re.compile("|".join([r"~/?\.agents", r"\$HOME/\.agents", "~/" + "git"]))


def text(path):
    return path.read_text(encoding="utf-8")


class TaskaliskExplorerSkillTest(unittest.TestCase):
    def test_frontmatter_names_the_explorer_skill(self):
        markdown = text(SKILL)
        self.assertRegex(markdown, r"(?m)^name: taskalisk-explorer$")
        self.assertIn("Read-only.", markdown)

    def test_renderer_loads_the_bundled_template_beside_the_skill(self):
        self.assertTrue(TEMPLATE.is_file(), "assets/viewer.html is missing")
        self.assertIn("__TASKALISK_GRAPH_JSON__", text(TEMPLATE))
        self.assertIn("../assets/viewer.html", text(RENDERER))
        self.assertIn("assets/viewer.html", text(SKILL))
        self.assertIn("does not need Bijou or Footprint", text(SKILL))

    def test_listing_uses_the_loaded_skill_directory(self):
        markdown = text(SKILL)
        self.assertIn("directory of the `SKILL.md` you loaded", markdown)
        self.assertIn('SKILL_DIR:?set SKILL_DIR to the installed taskalisk-explorer skill directory', markdown)
        self.assertIn('node "$SKILL_DIR/scripts/explore.mjs"', markdown)

    def test_rebuild_resolves_npm_packages_and_vendored_fragments(self):
        source = text(BUILD)
        self.assertNotIn("homedir()", source)
        self.assertIsNone(SIBLING_CHECKOUT.search(source), source)
        self.assertIn("node_modules", source)
        self.assertIn("vendor", source)
        package = text(PACKAGE)
        self.assertIn('"d3"', package)
        self.assertNotIn("footprint", package)
        self.assertTrue((VENDOR / "ai-badge.tsx").is_file())
        self.assertTrue((VENDOR / "theme-provider.tsx").is_file())
        self.assertTrue((VENDOR / "theme-switch.tsx").is_file())
        self.assertTrue((VENDOR / "components" / "ui" / "button.tsx").is_file())
        self.assertTrue((VENDOR / "index.css").is_file())

    def test_shipped_explorer_files_have_no_host_paths(self):
        paths = [SKILL, BUILD, RENDERER, PACKAGE, THIS_TEST]
        for path in paths:
            body = text(path)
            self.assertIsNone(HOME_PATH.search(body), str(path))
            self.assertIsNone(HOST_SKILL.search(body), str(path))

    def test_backlog_refuses_a_capture_issue_the_failed_plan_never_observed(self):
        node = shutil.which("node")
        self.assertIsNotNone(node, "node is required to run the explorer")
        plan, issues = failed_backlog()
        issues["issues"].append({
            "number": 6,
            "state": "OPEN",
            "title": "late-untrusted-title",
            "updatedAt": "2020-01-01T00:00:00Z",
        })
        issues["totalCount"] = 6
        with tempfile.TemporaryDirectory() as tmp:
            work = pathlib.Path(tmp)
            (work / "plan.jsonl").write_text(plan, encoding="utf-8")
            (work / "issues.json").write_text(json.dumps(issues), encoding="utf-8")
            proc = subprocess.run(
                [node, str(RENDERER), "--issues", "issues.json", "--plan", "plan.jsonl",
                 "--out", "view.html"],
                cwd=work, capture_output=True, text=True, check=False,
            )
            self.assertEqual(proc.returncode, 2, proc.stderr)
            self.assertFalse((work / "view.html").exists())
            self.assertNotIn("late-untrusted-title", proc.stdout + proc.stderr)

    def test_failed_plan_accepts_a_checkout_directory_without_a_dot_prefix(self):
        node = shutil.which("node")
        self.assertIsNotNone(node, "node is required to run the explorer")
        plan, issues = failed_backlog()
        with tempfile.TemporaryDirectory() as tmp:
            work = pathlib.Path(tmp)
            checkout = work / "checkout"
            bindir = work / "bin"
            checkout.mkdir()
            bindir.mkdir()
            write_executable(bindir / "taskalisk", "#!/usr/bin/env python3\n"
                             "import sys\n"
                             "sys.stdout.write(%r)\n"
                             "sys.exit(2)\n" % plan)
            pages = [{
                "data": {
                    "repository": {
                        "nameWithOwner": issues["repository"],
                        "issues": {
                            "totalCount": issues["totalCount"],
                            "pageInfo": {"hasNextPage": False},
                            "nodes": issues["issues"],
                        },
                    },
                },
            }]
            write_executable(bindir / "gh", "#!/usr/bin/env python3\n"
                             "import sys\n"
                             "sys.stdout.write(%r)\n" % json.dumps(pages))
            env = os.environ.copy()
            env["PATH"] = str(bindir) + os.pathsep + env.get("PATH", "")
            proc = subprocess.run(
                [node, str(RENDERER), "--repo", "checkout", "--out", "view.html"],
                cwd=work, capture_output=True, text=True, check=False, env=env,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            receipt = json.loads(proc.stdout)
            self.assertEqual(receipt["kind"], "backlog")
            self.assertTrue((work / "view.html").is_file())


def failed_backlog():
    record = lambda schema, **fields: {"_schema": {"id": schema, "version": "1.0.0"}, "run": "one", **fields}
    finding = lambda subject, code, **fields: record(
        "taskalisk.finding", subject=subject, code=code, **fields)
    plan = [
        record("parley.run.bootstrap"),
        record("taskalisk.plan", ok=False, source={"repository": "sample/demo", "roots": []},
               error_codes=["frontmatter.invalid"]),
        finding("sample/demo#1", "frontmatter.violation",
                message=".id is not the address of the issue that holds the document"),
        record("taskalisk.frontier_node", id="sample/demo#2"),
        finding("sample/demo#3", "issue.unmodeled"),
        finding("sample/demo#4", "issue.untrusted"),
        record("taskalisk.node", id="sample/demo#5"),
        record("parley.end", status=2, t=1700000000000),
    ]
    issues = {
        "repository": "sample/demo",
        "totalCount": 5,
        "issues": [
            {"number": n, "state": "OPEN", "title": "Issue %d" % n}
            for n in range(1, 6)
        ],
    }
    return "\n".join(json.dumps(row) for row in plan) + "\n", issues


def write_executable(path, body):
    path.write_text(body, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IEXEC)


if __name__ == "__main__":
    unittest.main()
