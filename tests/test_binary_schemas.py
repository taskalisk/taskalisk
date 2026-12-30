"""Check published message schemas and the pinned Parley definitions."""
import hashlib
import json
import pathlib
import tempfile
import unittest

import parley_lines as pl

ROOT = pathlib.Path(__file__).resolve().parents[1]
pe = pl.pe

COPIES = ROOT / "crates" / "taskalisk" / "schemas"


# The SHA-256 of each schema file as release 2.0.0 shipped it, the first release to name them
# (`git show v2.0.0:skills/taskalisk/schemas/<name> | shasum -a 256`).
RELEASED = {
    "taskalisk.batch.schema.json": "0877b385e61842f11632dfc97a1b1b4619f567754b8fe1756e18b514cc0b2e77",
    "taskalisk.edge.schema.json": "5e8a18e1f79b0cd5fb20a96320edf275e4c9ab05a675979d3b0015ac0fd36a00",
    "taskalisk.edge_edit.schema.json": "99c755ee94d373c650d0e0a2a8d6d4c2e34132e56af31ca59fea0ecca362535c",
    "taskalisk.finding.schema.json": "47d5764ccb8ee1f374ba794e767c22cd548b4fb44040c0da23f1a37cda1d6294",
    "taskalisk.frontier_change.schema.json": "d3bd5f31a0e04820bc3e6c68094944035f0d7b382a7e3d1aea24e6361cf8bfb1",
    "taskalisk.frontier_node.schema.json": "3224a8915effe475325374849e92fe7a5fe926d5b499d9450b85645ba02667f4",
    "taskalisk.inventory.branch.schema.json": "ebe475649f27b7b358ca37df644e81830ad9fa342da0d0a3bbe60f10165c6f4f",
    "taskalisk.inventory.issue.schema.json": "d5dd96cd3fbfe660a87f5f5489ad4347ad84e5d7aa2e929e922d57042c697d3a",
    "taskalisk.inventory.pull_request.schema.json": "faab4b1f943065ba0b94f9f4f43bbde73cb540066855a075cf9cb65ad6e67159",
    "taskalisk.inventory.summary.schema.json": "ccb28e6161a052ddbbdde926defb7cc6ed3df2b77a0ad3cd3ede55d38e0b09d2",
    "taskalisk.inventory.worktree.schema.json": "af17492b5464dfdd61abc6815f25f73c3d217849abd55e84cf26bdf55a37b9db",
    "taskalisk.node.schema.json": "078700f4918ca4c8779ea8ea7a8cad0f030cdcb6f79ec66a949bff9b4db41471",
    "taskalisk.plan.schema.json": "90b5a27f904e367e89e2e089d5c88018c20707cc5e1cc4781f9fc01f4ac59b98",
    "taskalisk.rendering.schema.json": "3f1d509ebf768dd006720ccaa6b6f260e3129a5fa6c109ed85cd9b7459e79c67",
    "taskalisk.wave.schema.json": "90a495125ff81af1f7f82cfcb130244108f81a0e44bd860e789eb87d5a4e4bb8",
}


class ReleasedSchemas(unittest.TestCase):
    """Decision 0002, item 2: a change to a message after its first release is a new schema version,
    never an edit in place."""

    def test_each_schema_release_2_0_0_named_is_as_it_shipped(self):
        top = ROOT / "skills" / "taskalisk" / "schemas"
        changed = [name for name, digest in RELEASED.items()
                   if hashlib.sha256((top / name).read_bytes()).hexdigest() != digest]
        self.assertEqual(changed, [], "a released schema was edited in place: issue a new version instead")
        self.assertEqual(len(RELEASED), 15)

    def test_the_two_rendering_versions_have_distinct_schema_files(self):
        self.assertIn(("taskalisk.rendering", "1.0.0"), pl.ALL_SCHEMAS)
        self.assertIn(("taskalisk.rendering", "1.1.0"), pl.ALL_SCHEMAS)

    def test_a_rendering_line_with_a_legend_validates_at_1_1_0(self):
        line = {"event": "rendering", "t": 0, "seq": 1, "run": "r", "format": "mermaid", "text": "flowchart TD",
                "legend": "**Legend:** green = open.", "_schema": {"id": "taskalisk.rendering", "version": "1.1.0"}}
        result = pe.validate_line(line, pl.ALL_SCHEMAS)
        self.assertTrue(result.ok, (result.errors, result.unsupported))
        self.assertEqual(pl.ALL_SCHEMAS[("taskalisk.rendering", "1.1.0")]["properties"]["legend"]["type"], "string")

    def test_a_legend_that_is_not_text_does_not_validate_at_1_1_0(self):
        line = {"event": "rendering", "t": 0, "seq": 1, "run": "r", "format": "mermaid", "text": "flowchart TD",
                "legend": 1, "_schema": {"id": "taskalisk.rendering", "version": "1.1.0"}}
        self.assertFalse(pe.validate_line(line, pl.ALL_SCHEMAS).ok)


class TitleJoinDetail(unittest.TestCase):
    """flyingrobots/taskalisk#226: a title-joins finding at 1.3.0 names its joiner and offset."""

    @staticmethod
    def line(**overrides):
        line = {"event": "finding", "t": 0, "seq": 1, "run": "r", "code": "taskalisk.title-joins",
                "subject": "o/r#1", "severity": "warning", "message": "m",
                "detail": {"joiner": "&", "offset": 6},
                "_schema": {"id": "taskalisk.finding", "version": "1.3.0"}}
        line.update(overrides)
        return line

    def test_a_title_join_with_its_joiner_and_offset_validates(self):
        for joiner in ["and", ";", "&", "+"]:
            with self.subTest(joiner=joiner):
                result = pe.validate_line(self.line(detail={"joiner": joiner, "offset": 0}), pl.ALL_SCHEMAS)
                self.assertTrue(result.ok, (result.errors, result.unsupported))

    def test_a_title_join_without_its_detail_does_not_validate(self):
        line = self.line()
        del line["detail"]
        self.assertFalse(pe.validate_line(line, pl.ALL_SCHEMAS).ok)

    def test_a_detail_naming_another_joiner_or_a_negative_offset_does_not_validate(self):
        for detail in [{"joiner": "or", "offset": 1}, {"joiner": "&", "offset": -1},
                       {"joiner": "&"}, {"joiner": "&", "offset": 1, "title": "A & B"}]:
            with self.subTest(detail=detail):
                self.assertFalse(pe.validate_line(self.line(detail=detail), pl.ALL_SCHEMAS).ok)

    def test_another_task_writing_warning_at_1_3_0_needs_no_detail(self):
        line = self.line(code="taskalisk.scope-missing")
        del line["detail"]
        result = pe.validate_line(line, pl.ALL_SCHEMAS)
        self.assertTrue(result.ok, (result.errors, result.unsupported))

    def test_another_task_writing_warning_carrying_a_detail_does_not_validate(self):
        self.assertFalse(pe.validate_line(self.line(code="taskalisk.scope-missing"), pl.ALL_SCHEMAS).ok)


class OutcomeEmpty(unittest.TestCase):
    """flyingrobots/taskalisk#227: the code first appears in finding 1.4.0 and doctor.issue 1.4.0."""

    FINDING = {"event": "finding", "t": 0, "seq": 1, "run": "r", "code": "taskalisk.outcome-empty",
               "subject": "o/r#1", "severity": "warning", "message": "m"}
    ISSUE = {"event": "doctor.issue", "t": 0, "seq": 1, "run": "r", "subject": "o/r#1", "errors": 0,
             "warnings": 1, "findings": [{"code": "taskalisk.outcome-empty", "severity": "warning",
                                          "family": "body", "message": "m"}]}

    def check(self, line, schema_id, version):
        line = dict(line, _schema={"id": schema_id, "version": version})
        return pe.validate_line(line, pl.ALL_SCHEMAS)

    def test_an_empty_outcome_validates_at_the_new_versions(self):
        for line, schema_id in [(self.FINDING, "taskalisk.finding"), (self.ISSUE, "taskalisk.doctor.issue")]:
            with self.subTest(schema=schema_id):
                result = self.check(line, schema_id, "1.4.0")
                self.assertTrue(result.ok, (result.errors, result.unsupported))

    def test_an_empty_outcome_does_not_validate_at_the_earlier_versions(self):
        for line, schema_id, version in [(self.FINDING, "taskalisk.finding", "1.3.0"),
                                         (self.ISSUE, "taskalisk.doctor.issue", "1.3.0")]:
            with self.subTest(schema=schema_id):
                result = self.check(line, schema_id, version)
                self.assertFalse(result.ok)
                self.assertEqual(result.unsupported, None)

    def test_a_title_join_at_finding_1_4_0_still_needs_its_detail(self):
        line = dict(self.FINDING, code="taskalisk.title-joins")
        self.assertFalse(self.check(line, "taskalisk.finding", "1.4.0").ok)
        line["detail"] = {"joiner": "+", "offset": 2}
        result = self.check(line, "taskalisk.finding", "1.4.0")
        self.assertTrue(result.ok, (result.errors, result.unsupported))


class BinarySchemas(unittest.TestCase):
    def test_batch_projection_presence_follows_resource_claims(self):
        for holds, meters, projection, valid in [
            (["src/"], [], {}, False),
            ([], [{"name": "gpu", "slots": 1}], {}, False),
            ([], [], {"lock_args": ["src/"]}, False),
            ([], [], {}, True),
            (["src/"], [], {"lock_args": None}, True),
            (["src/"], [], {"lock_args": ["src/"]}, True),
        ]:
            with self.subTest(holds=holds, meters=meters, projection=projection):
                line = {
                    "event": "batch", "t": 0, "seq": 1, "run": "r",
                    "_schema": {"id": "taskalisk.batch", "version": "1.1.0"},
                    "members": [{
                        "id": "example/project#1", "title": "A task", "url": None,
                        "workstream": "feature", "priority_score": 1,
                        "holds": holds, "meters": meters, **projection,
                    }],
                    "skipped": [], "semaphores_with_unknown_capacity_treated_as_1": [],
                }
                result = pe.validate_line(line, pl.ALL_SCHEMAS)
                self.assertEqual(result.ok, valid, (result.errors, result.unsupported))

    def test_each_copy_is_the_writers_text(self):
        names = sorted(p.name for p in COPIES.glob("*.schema.json"))
        self.assertEqual(names, [
            "parley.error.schema.json",
            "parley.receipt.step.schema.json",
            "parley.startup.failed.schema.json",
        ])
        for name in names:
            self.assert_writer_copy(COPIES / name)

    def assert_writer_copy(self, path: pathlib.Path) -> None:
        self.assertEqual(path.read_bytes(), pe._SCHEMA_TEXT[path.name].encode("utf-8"), path.name)

    def test_writer_copy_rejects_a_line_ending_change(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            copy = pathlib.Path(directory) / "parley.error.schema.json"
            original = pe._SCHEMA_TEXT[copy.name].encode("utf-8")
            copy.write_bytes(original)
            self.assert_writer_copy(copy)
            changed = original.replace(b"\n", b"\r\n", 1)
            self.assertNotEqual(changed, original)
            copy.write_bytes(changed)
            with self.assertRaises(AssertionError):
                self.assert_writer_copy(copy)

    def test_task_writing_warning_schema_rejects_other_findings(self):
        warning = {
            "event": "finding", "t": 0, "seq": 1, "run": "r",
            "code": "taskalisk.scope-missing", "message": "Scope is missing",
            "subject": "owner/repo#1", "severity": "warning",
            "_schema": {"id": "taskalisk.finding", "version": "1.2.0"},
        }
        self.assertTrue(pe.validate_line(warning, pl.ALL_SCHEMAS).ok)
        for field in ("subject", "severity"):
            incomplete = {key: value for key, value in warning.items() if key != field}
            self.assertFalse(pe.validate_line(incomplete, pl.ALL_SCHEMAS).ok, field)
        legacy_code = dict(warning, code="pull_request.untrusted", detail={})
        self.assertFalse(pe.validate_line(legacy_code, pl.ALL_SCHEMAS).ok)


class RustRecordings(unittest.TestCase):
    def test_each_rust_rendering_record_validates(self):
        folder = ROOT / "tests/fixtures/render"
        rust = sorted((folder / "rust").glob("*.jsonl"))
        python = sorted((folder / "python").glob("*.jsonl"))
        self.assertEqual([path.name for path in rust], [path.name for path in python])
        checked = 0
        for path in rust:
            lines = pl.parse(path.read_text(encoding="utf-8"), path.name)
            for sequence, line in enumerate(lines, 1):
                self.assertTrue({"t", "seq", "run"}.isdisjoint(line), (path.name, sequence))
                full = dict(line, t=0, seq=sequence, run="parity")
                result = pe.validate_line(full, pl.ALL_SCHEMAS)
                self.assertTrue(result.ok, (path.name, sequence, result.errors, result.unsupported))
                checked += 1
        self.assertGreater(checked, 1000)


class HistoricalReceipts(unittest.TestCase):
    def test_pre_cutover_captures_still_validate_against_their_schemas(self):
        runs = sorted(path for path in (ROOT / "tests/fixtures/doctor").iterdir() if path.is_dir())
        self.assertGreaterEqual({run.name for run in runs},
                                {"plan", "inventory", "edit", "gh-failure", "help", "schema", "human"})
        for run in runs:
            with self.subTest(run=run.name):
                streams = ("receipt",) if run.name == "human" else ("stdout", "stderr", "receipt")
                lines = []
                for stream in streams:
                    path = run / f"{stream}.jsonl"
                    if path.exists():
                        lines.extend(pl.parse(path.read_text(encoding="utf-8"), stream))
                self.assertTrue(lines)
                for line in lines:
                    result = pe.validate_line(line, pl.ALL_SCHEMAS)
                    self.assertTrue(result.ok, (line.get("_schema"), result.errors, result.unsupported))


if __name__ == "__main__":
    unittest.main()
