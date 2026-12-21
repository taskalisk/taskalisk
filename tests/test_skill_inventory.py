"""Reconcile the TD01 skill inventory with the committed release inputs."""
import importlib.util
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = ROOT / "docs/topics/skill-inventory/README.md"
BUILDER = ROOT / "scripts/build_skill_release.py"
ROOT_ROW = re.compile(r"^\| `skills/([^/`]+)` \| (Shipped|Required) \|", re.MULTILINE)


def tracked_skill_roots() -> set[str]:
    paths = subprocess.run(
        ["git", "ls-tree", "-r", "-z", "--name-only", "HEAD", "--", "skills/"],
        cwd=ROOT,
        check=True,
        stdout=subprocess.PIPE,
        timeout=10,
    ).stdout.decode("utf-8").split("\0")
    return {path.split("/")[1] for path in paths if path.count("/") >= 2}


def inventory_text() -> str:
    if INVENTORY.is_file():
        return INVENTORY.read_text(encoding="utf-8")
    return ""


def declared_roots() -> tuple[str, ...]:
    spec = importlib.util.spec_from_file_location("build_skill_release", BUILDER)
    if spec is None or spec.loader is None:
        raise RuntimeError("Cannot load release builder")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return tuple(module.SKILLS)


@unittest.skip("Red checkpoint for taskalisk/taskalisk#612: inventory document pending")
class SkillInventoryTest(unittest.TestCase):
    def assert_shipped_roots(self, inventory: str, tracked: set[str]) -> None:
        """TD01: the inventory accounts for every tracked first-party root."""
        shipped = [name for name, status in ROOT_ROW.findall(inventory) if status == "Shipped"]
        self.assertCountEqual(shipped, tracked)

    def test_tracked_roots_match_release_builder(self) -> None:
        tracked = tracked_skill_roots()
        self.assertIn("taskalisk", tracked)
        self.assertIn("taskalisk-execute", tracked)
        self.assertCountEqual(declared_roots(), tracked)

    def test_tracked_roots_match_documented_inventory(self) -> None:
        self.assert_shipped_roots(inventory_text(), tracked_skill_roots())

    def test_explorer_is_accounted_for_as_a_required_release_root(self) -> None:
        # taskalisk/taskalisk#608: Explorer is required for RC-3.
        rows = ROOT_ROW.findall(inventory_text())
        if "taskalisk-explorer" in tracked_skill_roots():
            self.assertIn(("taskalisk-explorer", "Shipped"), rows)
        else:
            self.assertIn(("taskalisk-explorer", "Required"), rows)

    def test_omitting_a_real_root_is_detected(self) -> None:
        inventory = inventory_text()
        tracked = tracked_skill_roots()
        self.assert_shipped_roots(inventory, tracked)
        omitted = "taskalisk-execute"
        without_root, replacements = re.subn(
            rf"^\| `skills/{omitted}` \| Shipped \|.*\n", "", inventory, flags=re.MULTILINE
        )
        self.assertEqual(replacements, 1)
        with self.assertRaisesRegex(AssertionError, omitted):
            self.assert_shipped_roots(without_root, tracked)


if __name__ == "__main__":
    unittest.main()
