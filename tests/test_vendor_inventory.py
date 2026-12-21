"""Independent RFC 0022 tree identity and vendor coverage controls."""
import hashlib
import json
import os
from pathlib import Path
import struct
import tempfile
import unittest

from scripts.check_vendor_inventory import InventoryError, inspect_inventory, tree_identity


VECTORS = Path(__file__).resolve().parent / "fixtures/vendor_inventory/tree_vectors.json"


def reference_encoding(files: dict[str, bytes]) -> bytes:
    """Independent byte-record oracle from RFC 0022, Tree identity v1."""
    records = [b"vendor-tree-v1\x00"]
    for name, content in sorted(files.items(), key=lambda item: item[0].encode("ascii")):
        path = name.encode("ascii")
        records.extend((struct.pack(">Q", len(path)), path, struct.pack(">Q", len(content)), content))
    return b"".join(records)


def write_tree(root: Path, files: dict[str, bytes]) -> None:
    root.mkdir(parents=True, exist_ok=True)
    for name, content in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)


class VendorTreeIdentityTests(unittest.TestCase):
    def test_independent_encoder_matches_frozen_vectors(self) -> None:
        vectors = json.loads(VECTORS.read_text(encoding="utf-8"))
        self.assertEqual([vector["name"] for vector in vectors], ["empty", "nested", "renamed", "binary"])
        for vector in vectors:
            files = {name: bytes.fromhex(content) for name, content in vector["files"].items()}
            with self.subTest(vector=vector["name"]):
                encoding = reference_encoding(files)
                self.assertEqual(encoding.hex(), vector["encoded_hex"])
                self.assertEqual(hashlib.sha256(encoding).hexdigest(), vector["sha256"])

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_identity_matches_frozen_vectors_on_fresh_trees(self) -> None:
        vectors = json.loads(VECTORS.read_text(encoding="utf-8"))
        for vector in vectors:
            files = {name: bytes.fromhex(content) for name, content in vector["files"].items()}
            for order in (list(files), list(reversed(files))):
                with self.subTest(vector=vector["name"], order=order), tempfile.TemporaryDirectory() as scratch:
                    root = Path(scratch)
                    write_tree(root, {name: files[name] for name in order})
                    (root / "empty-directory").mkdir()
                    expected = hashlib.sha256(reference_encoding(files)).hexdigest()
                    self.assertEqual(expected, vector["sha256"])
                    identity = tree_identity(root)
                    self.assertEqual(identity.digest, expected)
                    self.assertEqual(identity.files, tuple(sorted(files)))

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_nonportable_component_is_rejected(self) -> None:
        for name in ("bad space", "CON.txt", "trailing.", "café"):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as scratch:
                root = Path(scratch)
                write_tree(root, {name: b"data"})
                with self.assertRaises(InventoryError) as raised:
                    tree_identity(root)
                self.assertEqual(raised.exception.code, "nonportable-path")

    @unittest.skipUnless(os.name == "posix", "POSIX symlink fixture")
    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_symlink_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "link").symlink_to("missing")
            with self.assertRaises(InventoryError) as raised:
                tree_identity(root)
            self.assertEqual(raised.exception.code, "unsupported-file-type")

    @unittest.skipUnless(os.name == "posix", "POSIX FIFO fixture")
    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_special_file_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            os.mkfifo(root / "fifo")
            with self.assertRaises(InventoryError) as raised:
                tree_identity(root)
            self.assertEqual(raised.exception.code, "unsupported-file-type")

    @unittest.skipUnless(os.name == "posix", "POSIX file mode fixture")
    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_executable_file_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            write_tree(root, {"program": b"data"})
            (root / "program").chmod(0o755)
            with self.assertRaises(InventoryError) as raised:
                tree_identity(root)
            self.assertEqual(raised.exception.code, "executable-file")

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_case_colliding_components_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            write_tree(root, {"Case/file": b"data", "case/other": b"different"})
            if len(list(root.iterdir())) != 2:
                self.skipTest("filesystem does not permit case-colliding names")
            with self.assertRaises(InventoryError) as raised:
                tree_identity(root)
            self.assertEqual(raised.exception.code, "case-collision")


class VendorCoverageTests(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.files = {"LICENSE": b"synthetic license text\n", "NOTICE": b"notice\n", "src/data": b"ab\x00"}
        self.entry = {
            "name": "demo",
            "path": "vendor/demo",
            "source_url": "https://example.invalid/demo",
            "pinned_rev": "a" * 40,
            "license": "MIT",
            "license_file": "LICENSE",
            "reason": "UNPUBLISHED_UPSTREAM",
            "justification": "synthetic inventory fixture",
            "tree_digest": hashlib.sha256(reference_encoding(self.files)).hexdigest(),
            "approval_ref": "fixture-reference",
        }
        self.manifest = {"schema_version": 1, "dependencies": [self.entry]}
        write_tree(self.root / "vendor/demo", self.files)

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_complete_tree_accounts_for_every_file(self) -> None:
        report = inspect_inventory(self.root, self.manifest)
        self.assertEqual(report.issues, ())
        self.assertTrue(report.ok)
        self.assertEqual(len(report.trees), 1)
        self.assertEqual(report.trees[0].path, "vendor/demo")
        self.assertEqual(report.trees[0].identity.digest, self.entry["tree_digest"])
        self.assertEqual(report.trees[0].identity.files, tuple(sorted(self.files)))

    def assert_issue(self, code: str, path: str) -> None:
        report = inspect_inventory(self.root, self.manifest)
        self.assertFalse(report.ok)
        self.assertIn((code, path), [(issue.code, issue.path) for issue in report.issues])

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_unlisted_directory_is_rejected(self) -> None:
        (self.root / "vendor/extra").mkdir()
        self.assert_issue("unlisted-tree", "vendor/extra")

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_unexpected_vendor_root_file_is_rejected(self) -> None:
        (self.root / "vendor/loose.txt").write_bytes(b"unaccounted")
        self.assert_issue("unexpected-vendor-entry", "vendor/loose.txt")

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_missing_license_is_rejected_even_if_tree_digest_matches(self) -> None:
        (self.root / "vendor/demo/LICENSE").unlink()
        del self.files["LICENSE"]
        self.entry["tree_digest"] = hashlib.sha256(reference_encoding(self.files)).hexdigest()
        self.assert_issue("missing-license", "vendor/demo/LICENSE")

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_changed_byte_is_rejected(self) -> None:
        (self.root / "vendor/demo/src/data").write_bytes(b"ac\x00")
        self.assert_issue("digest-mismatch", "vendor/demo")

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_nested_and_test_only_roots_are_reported_without_top_level_vendor(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            files = {"LICENSE": b"synthetic license", "code": b"data"}
            paths = ("crates/app/vendor/dep", "tests/vendor/helper")
            for path in paths:
                write_tree(root / path, files)
            report = inspect_inventory(root, {"schema_version": 1, "dependencies": []})
            self.assertFalse(report.ok)
            self.assertEqual({issue.path for issue in report.issues if issue.code == "unlisted-tree"}, set(paths))
            self.assertEqual({tree.path for tree in report.trees}, set(paths))
            for tree in report.trees:
                self.assertEqual(tree.identity.files, tuple(sorted(files)))
                self.assertEqual(tree.identity.digest, hashlib.sha256(reference_encoding(files)).hexdigest())

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_manifest_entry_without_tree_is_rejected(self) -> None:
        self.entry["path"] = "vendor/missing"
        self.entry["name"] = "missing"
        self.assert_issue("missing-tree", "vendor/missing")

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_extra_manifest_field_is_rejected(self) -> None:
        self.entry["approved"] = "true"
        self.assert_issue("invalid-entry", "vendor/demo")

    @unittest.skip("TP04 RED checkpoint: inventory verifier pending")
    def test_manifest_path_must_match_canonical_root(self) -> None:
        self.entry["path"] = "tests/vendor/demo"
        self.assert_issue("invalid-entry", "tests/vendor/demo")


if __name__ == "__main__":
    unittest.main()
