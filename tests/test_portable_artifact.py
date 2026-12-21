"""TP06 artifact checks need only the selected schema, pinned validator and fixtures."""

import json
import os
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

from portable_checks import check_manifest, check_runtime

FIXTURES = Path(__file__).resolve().parent / "fixtures/portable"
SCHEMA = FIXTURES / "vendor-v1.schema.json"


@unittest.skip("TP06 red checkpoint for #627")
class ArtifactChecks(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.manifest = json.loads((FIXTURES / "manifest.json").read_bytes())

    def test_artifact_only_path_allows_the_checked_in_manifest(self) -> None:
        tools = (
            os.environ["PATH"]
            if os.environ.get("TP06_ARTIFACT_ONLY")
            else str(self.root)
        )
        check_runtime(tools)
        self.assertEqual(check_manifest(self.manifest, schema=SCHEMA), "valid")

    def test_manifest_missing_review_reference_fails_selected_schema(self) -> None:
        del self.manifest["dependencies"][0]["approval_ref"]
        with self.assertRaisesRegex(RuntimeError, "^invalid manifest$"):
            check_manifest(self.manifest, schema=SCHEMA)

    def test_extra_field_fails_selected_schema(self) -> None:
        self.manifest["dependencies"][0]["approved"] = True
        with self.assertRaisesRegex(RuntimeError, "^invalid manifest$"):
            check_manifest(self.manifest, schema=SCHEMA)

    def test_schema_selection_cannot_fall_back_to_a_default(self) -> None:
        alternate = self.root / "reject-all.json"
        alternate.write_text("false", encoding="utf-8")
        with self.assertRaisesRegex(RuntimeError, "^invalid manifest$"):
            check_manifest(self.manifest, schema=alternate)

    def test_missing_schema_cannot_establish_validity(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "^unavailable schema$"):
            check_manifest(self.manifest, schema=self.root / "missing.json")

    def test_injected_development_tool_is_visible_even_after_an_empty_directory(
        self,
    ) -> None:
        # RFC 0022 Review and CI. Copy a real native executable without invoking it.
        for name in ("wesley", "wesley-parley-vous", "axio", "cargo", "rustc"):
            with self.subTest(name=name):
                directory = self.root / name
                directory.mkdir()
                executable = name + (".exe" if os.name == "nt" else "")
                shutil.copy(sys.executable, directory / executable)
                tools = os.pathsep.join((str(self.root), str(directory)))
                with self.assertRaisesRegex(RuntimeError, f"^forbidden tool: {name}$"):
                    check_runtime(tools)

    def test_missing_validator_cannot_establish_validity(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "^unavailable validator$"):
            check_manifest(
                self.manifest, schema=SCHEMA, validator=self.root / "missing.py"
            )

    def test_unpinned_validator_cannot_establish_validity(self) -> None:
        changed = self.root / "parley_emit.py"
        changed.write_text(
            "raise AssertionError('unexpected import')", encoding="utf-8"
        )
        with self.assertRaisesRegex(RuntimeError, "^unpinned validator$"):
            check_manifest(self.manifest, schema=SCHEMA, validator=changed)
