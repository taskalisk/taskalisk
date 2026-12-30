"""skills/taskalisk-explorer: the shipped explorer skill, its bundled template, and portable paths."""
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
SKILL_DIR = ROOT / "skills" / "taskalisk-explorer"
SKILL = SKILL_DIR / "SKILL.md"
TEMPLATE = SKILL_DIR / "assets" / "viewer.html"
BUILD = SKILL_DIR / "viewer" / "build.cjs"
PACKAGE = SKILL_DIR / "package.json"
VENDOR = SKILL_DIR / "viewer" / "vendor"
THIS_TEST = pathlib.Path(__file__)
SIBLING_CHECKOUT = re.compile(r"PROJECTS_DIR|footprint/node_modules|examples/web-gpu")
# Built from pieces so this file never contains a machine-local home path itself.
HOME_PATH = re.compile("|".join(["/" + "Users/", "/" + "home/", r"[A-Za-z]:\\" + "Users", "/" + "private/var"]))
HOST_SKILL = re.compile("|".join([r"~/?\.agents", r"\$HOME/\.agents", "~/" + "git"]))
NODE_RUNTIME = re.compile(r"node \$|Node\.js 20|scripts/explore\.mjs|node --test")


def text(path):
    return path.read_text(encoding="utf-8")


class TaskaliskExplorerSkillTest(unittest.TestCase):
    def test_frontmatter_names_the_explorer_skill(self):
        markdown = text(SKILL)
        self.assertRegex(markdown, r"(?m)^name: taskalisk-explorer$")
        self.assertIn("Read-only.", markdown)

    def test_runtime_renderer_is_taskalisk_explore(self):
        self.assertTrue(TEMPLATE.is_file(), "assets/viewer.html is missing")
        self.assertIn("__TASKALISK_GRAPH_JSON__", text(TEMPLATE))
        markdown = text(SKILL)
        self.assertIn("taskalisk explore", markdown)
        self.assertIn("assets/viewer.html", markdown)
        self.assertIn("does not need Bijou, Footprint or Node.js", markdown)
        self.assertIsNone(NODE_RUNTIME.search(markdown), markdown)

    def test_listing_runs_taskalisk_explore(self):
        markdown = text(SKILL)
        self.assertIn("taskalisk explore --repo . --out task-graph.html", markdown)
        self.assertNotIn("SKILL_DIR", markdown)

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
        paths = [SKILL, BUILD, PACKAGE, THIS_TEST]
        for path in paths:
            body = text(path)
            self.assertIsNone(HOME_PATH.search(body), str(path))
            self.assertIsNone(HOST_SKILL.search(body), str(path))

    def test_offline_backlog_requires_the_capture_bundle(self):
        markdown = text(SKILL)
        self.assertIn("--issues issues.json --plan failed.jsonl --bundle bundle.json", markdown)
        self.assertIn("home_open_issues", markdown)
        self.assertNotIn("must appear in that plan as a node, frontier node or finding", markdown)

    def test_runtime_package_has_no_node_renderer(self):
        self.assertFalse((SKILL_DIR / "scripts" / "explore.mjs").exists())
        self.assertFalse((SKILL_DIR / "tests" / "explore.test.mjs").exists())
        self.assertFalse((SKILL_DIR / "schemas" / "explorer.json").exists())


if __name__ == "__main__":
    unittest.main()
