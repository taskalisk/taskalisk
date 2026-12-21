"""Independent RFC 0022 tree identity and vendor coverage controls."""
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest
from unittest import mock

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

    def test_nonportable_component_is_rejected(self) -> None:
        for name in ("bad space", "CON.txt", "trailing.", "café"):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as scratch:
                root = Path(scratch)
                write_tree(root, {name: b"data"})
                with self.assertRaises(InventoryError) as raised:
                    tree_identity(root)
                self.assertEqual(raised.exception.code, "nonportable-path")

    @unittest.skipUnless(os.name == "posix", "POSIX symlink fixture")
    def test_symlink_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "link").symlink_to("missing")
            with self.assertRaises(InventoryError) as raised:
                tree_identity(root)
            self.assertEqual(raised.exception.code, "unsupported-file-type")

    @unittest.skipUnless(os.name == "posix", "POSIX FIFO fixture")
    def test_special_file_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            os.mkfifo(root / "fifo")
            with self.assertRaises(InventoryError) as raised:
                tree_identity(root)
            self.assertEqual(raised.exception.code, "unsupported-file-type")

    @unittest.skipUnless(os.name == "posix", "POSIX file mode fixture")
    def test_executable_file_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            write_tree(root, {"program": b"data"})
            (root / "program").chmod(0o755)
            with self.assertRaises(InventoryError) as raised:
                tree_identity(root)
            self.assertEqual(raised.exception.code, "executable-file")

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

    def test_unlisted_directory_is_rejected(self) -> None:
        (self.root / "vendor/extra").mkdir()
        self.assert_issue("unlisted-tree", "vendor/extra")

    def test_nested_package_is_unlisted_even_with_matching_outer_digest(self) -> None:
        # RFC 0022 TP04 requires a validated entry for every vendor package.
        inner_files = {"NOTICE": b"nested package\n"}
        write_tree(self.root / "vendor/demo/vendor/extra", inner_files)
        self.files.update({f"vendor/extra/{name}": content for name, content in inner_files.items()})
        self.entry["tree_digest"] = hashlib.sha256(reference_encoding(self.files)).hexdigest()
        report = inspect_inventory(self.root, self.manifest)
        observed = {tree.path: tree.identity for tree in report.trees}
        self.assertEqual(observed["vendor/demo"].digest, self.entry["tree_digest"])
        self.assertEqual(
            [(issue.code, issue.path) for issue in report.issues],
            [("unlisted-tree", "vendor/demo/vendor/extra")],
        )
        self.assertFalse(report.ok)
        self.assertEqual(observed["vendor/demo/vendor/extra"].files, tuple(sorted(inner_files)))
        self.assertEqual(observed["vendor/demo/vendor/extra"].digest,
                         hashlib.sha256(reference_encoding(inner_files)).hexdigest())

    def test_unexpected_vendor_root_file_is_rejected(self) -> None:
        (self.root / "vendor/loose.txt").write_bytes(b"unaccounted")
        self.assert_issue("unexpected-vendor-entry", "vendor/loose.txt")

    def test_missing_license_is_rejected_even_if_tree_digest_matches(self) -> None:
        (self.root / "vendor/demo/LICENSE").unlink()
        del self.files["LICENSE"]
        self.entry["tree_digest"] = hashlib.sha256(reference_encoding(self.files)).hexdigest()
        self.assert_issue("missing-license", "vendor/demo/LICENSE")

    def test_changed_byte_is_rejected(self) -> None:
        (self.root / "vendor/demo/src/data").write_bytes(b"ac\x00")
        self.assert_issue("digest-mismatch", "vendor/demo")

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

    def test_manifest_entry_without_tree_is_rejected(self) -> None:
        self.entry["path"] = "vendor/missing"
        self.entry["name"] = "missing"
        self.assert_issue("missing-tree", "vendor/missing")

    def test_extra_manifest_field_is_rejected(self) -> None:
        self.entry["approved"] = "true"
        self.assert_issue("invalid-entry", "vendor/demo")

    def test_manifest_path_must_match_canonical_root(self) -> None:
        self.entry["path"] = "tests/vendor/demo"
        self.assert_issue("invalid-entry", "tests/vendor/demo")


class VendorGitCoverageTests(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name) / "repository"
        self.root.mkdir()
        environment = {
            "PATH": os.environ["PATH"],
            "HOME": scratch.name,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_SYSTEM": os.devnull,
            "LC_ALL": "C",
        }
        patch = mock.patch.dict(os.environ, environment, clear=True)
        patch.start()
        self.addCleanup(patch.stop)
        self.git("init", "--quiet", "--template=")
        self.manifest = {"schema_version": 1, "dependencies": []}

    def git(self, *args: str) -> bytes:
        return subprocess.check_output(["git", "-C", str(self.root), *args], timeout=10)

    def test_sparse_checkout_reports_missing_tracked_vendor_files(self) -> None:
        # RFC 0022 TP04 requires complete coverage even in partial checkouts.
        vendor_files = ("tests/vendor/helper/NOTICE", "vendor/extra/NOTICE")
        files = {path: b"notice\n" for path in vendor_files}
        files["kept/README"] = b"kept\n"
        write_tree(self.root, files)
        self.git("add", "--", *files)
        self.git("write-tree")
        complete = inspect_inventory(self.root, self.manifest)
        self.assertEqual(
            [(issue.code, issue.path) for issue in complete.issues],
            [("unlisted-tree", "tests/vendor/helper"), ("unlisted-tree", "vendor/extra")],
        )
        full_index = self.git("ls-files", "--stage", "-z")

        self.git("sparse-checkout", "set", "--cone", "--sparse-index", "kept")
        self.assertEqual(self.git("ls-files", "--sparse", "-z"), b"kept/README\x00tests/\x00vendor/\x00")
        self.assertEqual(self.git("ls-files", "--stage", "-z"), full_index)
        self.assertTrue((self.root / "kept/README").is_file())
        for path in vendor_files:
            self.assertFalse((self.root / path).exists())

        partial = inspect_inventory(self.root, self.manifest)
        self.assertEqual(
            [(issue.code, issue.path) for issue in partial.issues],
            [("missing-tracked-file", path) for path in vendor_files],
        )
        self.assertFalse(partial.ok)

    def assert_missing_despite_environment(self, **environment: str) -> None:
        # RFC 0022 TP04 covers the requested checkout, including index-only files.
        path = "tests/vendor/helper/NOTICE"
        write_tree(self.root, {"README": b"notice\n"})
        blob = self.git("hash-object", "-w", "README").decode("ascii").strip()
        self.git("update-index", "--add", "--cacheinfo", "100644", blob, path)
        self.assertEqual(self.git("ls-files", "-z"), path.encode("ascii") + b"\x00")
        self.assertFalse((self.root / path).exists())

        with mock.patch.dict(os.environ, environment):
            report = inspect_inventory(self.root, self.manifest)

        self.assertFalse(report.ok, report)
        self.assertEqual([(issue.code, issue.path) for issue in report.issues],
                         [("missing-tracked-file", path)])

    @unittest.expectedFailure
    def test_inherited_index_cannot_hide_missing_vendor_file(self) -> None:
        self.assert_missing_despite_environment(GIT_INDEX_FILE=str(self.root.parent / "empty-index"))

    @unittest.expectedFailure
    def test_inherited_repository_cannot_hide_missing_vendor_file(self) -> None:
        other = self.root.parent / "other.git"
        self.git("init", "--quiet", "--bare", "--template=", str(other))
        self.assert_missing_despite_environment(GIT_DIR=str(other))

    @unittest.expectedFailure
    def test_literal_pathspecs_cannot_hide_missing_nested_vendor_file(self) -> None:
        self.assert_missing_despite_environment(GIT_LITERAL_PATHSPECS="1")

    def test_ignored_vendor_file_is_included_in_coverage(self) -> None:
        write_tree(self.root, {".gitignore": b"vendor/ignored/\n", "vendor/ignored/NOTICE": b"notice\n"})
        self.assertEqual(self.git("ls-files", "--others", "--ignored", "--exclude-standard", "-z"),
                         b"vendor/ignored/NOTICE\x00")
        report = inspect_inventory(self.root, self.manifest)
        self.assertEqual([(issue.code, issue.path) for issue in report.issues],
                         [("unlisted-tree", "vendor/ignored")])
        self.assertFalse(report.ok)
        self.assertEqual(len(report.trees), 1)
        self.assertEqual(report.trees[0].identity.files, ("NOTICE",))


if __name__ == "__main__":
    unittest.main()
