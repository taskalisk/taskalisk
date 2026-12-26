"""Pin the two Explorer invocations independently of the archive scenario."""

from __future__ import annotations

import json
import unittest

from test_taskalisk_skill import ROOT, arguments

SKILL = ROOT / "skills/taskalisk-explorer"
EXPORT = [
    "BIN",
    "--skill-contract",
    "CONTRACT",
    "graph",
    "export",
    "--from-bundle",
    "BUNDLE",
    "--plan",
    "PLAN",
    "--graph",
    "DAG",
    "--to",
    "VERIFIED",
]
RENDER = ["VIEWER", "explore", "--dag", "VERIFIED", "--plan", "PLAN", "--out", "HTML"]


VIEWER_POLICY = (
    "If unset, empty or unusable, report `TASKALISK_VIEWER unavailable`, "
    "give the path to the retained export and stop. "
    "Never fall back to PATH, the export binary or bundled source."
)


def viewer_policy(guide: str) -> str:
    """Read the refusal instructions separately from observing a failed launch."""
    section = guide.split("### Optional external viewer", 1)[1].strip()
    paragraph = " ".join(section.split("\n\n", 1)[0].split())
    return paragraph.partition("independently of `BIN`. ")[2]


class ExplorerContract(unittest.TestCase):
    def test_contract_requires_only_export(self) -> None:
        contract = json.loads((SKILL / "contract.json").read_bytes())
        self.assertEqual(contract["skill"], SKILL.name)
        self.assertEqual(
            contract["requires"]["capabilities"], [{"id": "graph.export", "version": 1}]
        )

    def test_export_uses_contract_from_skill_root(self) -> None:
        self.assertEqual(arguments(SKILL, "graph"), EXPORT)

    def test_viewer_consumes_export_and_original_plan(self) -> None:
        self.assertEqual(arguments(SKILL, "explore"), RENDER)

    def test_missing_viewer_report_is_explicit(self) -> None:
        text = (SKILL / "SKILL.md").read_text(encoding="utf-8")
        self.assertEqual(viewer_policy(text), VIEWER_POLICY)
        self.assertIn("TASKALISK_BIN", text)
