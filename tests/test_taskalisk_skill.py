"""Planning skill dispatch instructions. See planning_archive.py for real effects."""

from __future__ import annotations

import json
import re
import shutil
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SKILL = ROOT / "skills" / "taskalisk"


def arguments(skill: Path, operation: str) -> list[str]:
    """Read one command from the shipped guide, never a shell program."""
    guide = (skill / "SKILL.md").read_text(encoding="utf-8")
    vectors = re.findall(r"^ *```json\n *(\[.*\])\n *```", guide, flags=re.MULTILINE)
    matches = [json.loads(line) for line in vectors if f'"{operation}"' in line]
    if len(matches) != 1:
        raise ValueError(f"expected one guarded {operation} invocation")
    return matches[0]


def resolve(override: str | None, search: Path) -> Path:
    """Model host lookup. Never fall back from a supplied override."""
    if override is not None:
        if not Path(override).is_absolute():
            raise ValueError("absolute executable required")
        return Path(override)
    found = shutil.which("taskalisk", path=str(search))
    if not found:
        raise FileNotFoundError("taskalisk")
    return Path(found)


class PlanningSkillTest(unittest.TestCase):
    def test_missing_skill_root_stops_before_installation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(FileNotFoundError):
                arguments(root / "absent", "templates")
            self.assertEqual(list(root.iterdir()), [])

    def test_commands_require_the_bundled_contract(self) -> None:
        for operation in ("plan", "templates"):
            with self.subTest(operation=operation):
                self.assertEqual(
                    arguments(SKILL, operation)[:4],
                    ["BIN", "--skill-contract", "CONTRACT", operation],
                )

    def test_contract_declares_both_operations(self) -> None:
        contract = json.loads((SKILL / "contract.json").read_bytes())
        self.assertEqual(contract["skill"], "taskalisk")
        self.assertEqual(
            contract["requires"]["capabilities"],
            [
                {"id": "plan.replay", "version": 1},
                {"id": "templates.install", "version": 1},
            ],
        )
