"""Regression checks for the cutover record and the published-release README instructions.

These checks fail when a reader cannot follow the release builder, cannot locate
the Table 3 inputs, or is shown a refusal record that omits a code the documented
inputs emit. taskalisk/taskalisk#214.
"""

import json
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
README = (ROOT / "README.md").read_text(encoding="utf-8")
CUTOVER = (ROOT / "docs/topics/output/repository-move-cutover.md").read_text(encoding="utf-8")
FIXTURES = ROOT / "tests/fixtures/live/move-cutover"

UNRETAINED_TABLE3_RUNS = (
    "01M9WHDGEXRVYVZQDFESJ3R3R8",
    "01M9WHDQ9V56Q6FDJDQ4Z9B4CX",
    "01M9WHDGGRR9PF0D3F3AGYNGDH",
)


def section(text, heading, next_heading):
    start = text.index(heading)
    end = text.index(next_heading, start + len(heading))
    return text[start:end]


def table3_rows(text):
    block = section(text, "## Offline rewrite-preflight refusals", "## Frontmatter rewrite scope")
    rows = []
    for line in block.splitlines():
        if line.startswith("| ") and not line.startswith("| Case ") and not line.startswith("| ---"):
            rows.append(line)
    return rows


class CutoverRecordTest(unittest.TestCase):
    def test_readme_published_release_build_names_unprefixed_version_and_ref(self):
        build = section(README, "## Build a release archive", "## Test the workspace")
        self.assertIn(
            "without the leading `v`",
            build,
            "README release build omits that --version has no leading v",
        )
        self.assertIn(
            "--ref",
            build,
            "README release build omits --ref for the source revision",
        )

    def test_table3_enrolment_rows_name_the_nested_detail(self):
        rows = table3_rows(CUTOVER)
        self.assertGreaterEqual(len(rows), 3, "Table 3 has fewer than three refusal rows")
        for row in (rows[0], rows[2]):
            self.assertIn(
                "detail.repositories",
                row,
                "Table 3 enrolment refusal does not name detail.repositories",
            )

    def test_table3_row3_recovery_matches_the_missing_member(self):
        rows = table3_rows(CUTOVER)
        self.assertGreaterEqual(len(rows), 3, "Table 3 has fewer than three refusal rows")
        row = rows[2]
        recovery = row.split("|")[-2]
        missing = json.loads((FIXTURES / "settings-missing-peer.json").read_text(encoding="utf-8"))
        evidence = missing["alias_evidence"]
        self.assertEqual(evidence["enrolled_repositories"], {})
        self.assertEqual(evidence["historical_ids"]["flyingrobots/baker-street"], 1442170411)
        self.assertEqual(evidence["ordering"]["1442170411"], "flyingrobots/baker-street")
        self.assertIn("enrolled_repositories", recovery)
        self.assertNotIn(
            "historical_ids",
            recovery,
            "Table 3 row 3 tells the operator to add historical_ids that the fixture already has",
        )
        self.assertNotIn(
            "ordering",
            recovery,
            "Table 3 row 3 tells the operator to add ordering that the fixture already has",
        )

    def test_table3_row1_names_both_emitted_refusals(self):
        rows = table3_rows(CUTOVER)
        self.assertGreaterEqual(len(rows), 1, "Table 3 has no refusal rows")
        row = rows[0]
        self.assertIn("repository_move.baseline_not_alias_intact", row)
        self.assertIn(
            "repository_move.enrolment_missing",
            row,
            "Table 3 row 1 omits repository_move.enrolment_missing",
        )
        self.assertIn("flyingrobots/taskalisk", row)

    def test_table3_inputs_are_locatable(self):
        block = section(CUTOVER, "## Offline rewrite-preflight refusals", "## Frontmatter rewrite scope")
        archive = "~/.local/share/taskalisk/archives/cutover-2026-12-15-214/"
        self.assertIn(archive, block, "Table 3 does not name the operator archive")
        for name in ("baseline.json", "after-rewrite.json", "candidate.json"):
            self.assertIn(name, block)
        for name in ("settings-after-rewrite.json", "settings-missing-peer.json"):
            self.assertIn(f"tests/fixtures/live/move-cutover/{name}", block)
            self.assertTrue((FIXTURES / name).is_file(), f"missing committed input {name}")

    def test_table3_does_not_cite_unretained_run_ids(self):
        block = section(CUTOVER, "## Offline rewrite-preflight refusals", "## Frontmatter rewrite scope")
        for run_id in UNRETAINED_TABLE3_RUNS:
            self.assertNotIn(
                run_id,
                block,
                f"Table 3 cites unretained run {run_id}",
            )

    def test_missing_peer_derivation_names_every_changed_field(self):
        candidate = json.loads((FIXTURES / "settings-candidate.json").read_text(encoding="utf-8"))
        missing = json.loads((FIXTURES / "settings-missing-peer.json").read_text(encoding="utf-8"))
        block = section(CUTOVER, "## Offline rewrite-preflight refusals", "## Frontmatter rewrite scope")
        self.assertEqual(
            missing["alias_evidence"]["enrolled_repositories"],
            {},
            "missing-peer fixture still enrols a repository",
        )
        self.assertNotEqual(
            candidate["parameters"]["home"],
            missing["parameters"]["home"],
            "fixture home values no longer differ; update this regression",
        )
        self.assertIn(
            "parameters.home",
            block,
            "Table 3 says the missing-peer file only empties enrolled_repositories",
        )
        self.assertIn(candidate["parameters"]["home"], block)
        self.assertIn(missing["parameters"]["home"], block)

    def test_readme_opening_does_not_require_both_skills_from_the_current_archive(self):
        opening = section(README, "# Taskalisk", "## Build from source")
        self.assertNotIn(
            "install both from a verified release archive",
            opening,
            "README opening tells the reader to install both skills from the current archive",
        )
        self.assertIn("v2.1.2", opening)

    def test_dispatch_does_not_say_execute_still_lacks_published_scope(self):
        start = CUTOVER.index("## Dispatch state")
        dispatch = CUTOVER[start:]
        self.assertNotIn(
            "additionally requires cross-owner repository read-scope support",
            dispatch,
            "Dispatch text says execute still lacks the published read scope",
        )
        self.assertIn("launch_authorized: false", dispatch)


if __name__ == "__main__":
    unittest.main()
