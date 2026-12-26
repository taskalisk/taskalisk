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
        self.assertIn("TASKALISK_VIEWER unavailable", text)
        self.assertIn("TASKALISK_BIN", text)
