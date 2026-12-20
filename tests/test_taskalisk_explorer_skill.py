"""skills/taskalisk-explorer: the shipped explorer skill, its bundled template, and portable paths."""
import pathlib
import re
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


if __name__ == "__main__":
    unittest.main()
