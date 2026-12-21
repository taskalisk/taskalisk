"""Exercise dependency-source classification through real offline Cargo metadata."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


CHECKER = Path(__file__).resolve().parents[1] / "scripts/check_dependency_sources.py"


@unittest.skip("TP01 red checkpoint: dependency-source verifier pending")
class DependencySources(unittest.TestCase):
    def setUp(self) -> None:
        self.scratch = tempfile.TemporaryDirectory()
        self.addCleanup(self.scratch.cleanup)
        self.base = Path(self.scratch.name)
        self.root = self.base / "workspace"
        self.root.mkdir()
        self.env = dict(os.environ, CARGO_HOME=str(self.base / "cargo-home"))

    def package(self, directory: Path, name: str, extra: str = "") -> None:
        (directory / "src").mkdir(parents=True)
        (directory / "src/lib.rs").write_text("", encoding="utf-8")
        (directory / "Cargo.toml").write_text(
            f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n{extra}',
            encoding="utf-8",
        )

    def lock(self) -> None:
        self.assertIsNotNone(shutil.which("cargo"), "Cargo is required for the offline fixture")
        result = subprocess.run(
            ["cargo", "generate-lockfile", "--offline"], cwd=self.root, env=self.env,
            capture_output=True, text=True, timeout=30,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def check(self, *args: str) -> tuple:
        self.assertTrue(CHECKER.is_file(), "development dependency-source verifier is absent")
        result = subprocess.run(
            [sys.executable, str(CHECKER), "--root", str(self.root), *args],
            cwd=self.root, env=self.env, capture_output=True, text=True, timeout=60,
        )
        self.assertIn(result.returncode, (0, 1, 2), result.stderr)
        self.assertTrue(result.stdout, result.stderr)
        return result.returncode, json.loads(result.stdout)

    def test_internal_inherited_workspace_edge_including_build_dev_and_target(self) -> None:
        (self.root / "Cargo.toml").write_text(
            '[workspace]\nresolver = "2"\nmembers = ["app", "support"]\n'
            '[workspace.dependencies]\nsupport = {path = "support"}\n', encoding="utf-8",
        )
        self.package(self.root / "support", "support")
        self.package(self.root / "app", "app", '''
[build-dependencies]
support.workspace = true
[target.'cfg(windows)'.dev-dependencies]
support.workspace = true
''')
        self.lock()
        status, report = self.check()
        self.assertEqual(status, 0, report)
        edges = [entry for entry in report["entries"] if entry["input"] == "cargo-declaration"]
        self.assertEqual({(edge["kind"], edge["target"], edge["classification"], edge["location"])
                          for edge in edges if edge["name"] == "support"},
                         {("build", None, "workspace-path", "support"),
                          ("dev", "cfg(windows)", "workspace-path", "support")})
        self.assertIn(("support", "workspace-path"),
                      {(entry["name"], entry["classification"]) for entry in report["entries"]
                       if entry["input"] == "cargo-resolved"})

    def test_external_patch_rejected_after_real_resolution(self) -> None:
        self.package(self.base / "outside", "support")
        (self.root / "src").mkdir()
        (self.root / "src/lib.rs").write_text("", encoding="utf-8")
        (self.root / "Cargo.toml").write_text('''
[package]
name = "app"
version = "0.1.0"
edition = "2021"
[dependencies]
support = "0.1"
[patch.crates-io]
support = {path = "../outside"}
''', encoding="utf-8")
        self.lock()
        status, report = self.check()
        self.assertEqual(status, 1, report)
        self.assertIn(("support", "external-path"),
                      {(entry["name"], entry["classification"]) for entry in report["entries"]
                       if entry["input"] == "cargo-resolved"})

    def test_symlink_escape_rejected_after_real_resolution(self) -> None:
        outside = self.base / "outside"
        self.package(outside, "support")
        (self.root / "link").symlink_to(outside, target_is_directory=True)
        (self.root / "src").mkdir()
        (self.root / "src/lib.rs").write_text("", encoding="utf-8")
        (self.root / "Cargo.toml").write_text('''
[package]
name = "app"
version = "0.1.0"
edition = "2021"
[dependencies]
support = {path = "link"}
''', encoding="utf-8")
        self.lock()
        status, report = self.check()
        self.assertEqual(status, 1, report)
        self.assertIn(("support", "external-path"),
                      {(entry["name"], entry["classification"]) for entry in report["entries"]
                       if entry["input"] == "cargo-resolved"})

    def test_missing_lock_is_incomplete(self) -> None:
        self.package(self.root, "app")
        status, report = self.check()
        self.assertEqual(status, 2, report)
        self.assertEqual(report["cargo_resolution"], "incomplete")
        self.assertFalse((self.root / "Cargo.lock").exists())

    def test_npm_lock_and_file_declaration_classified(self) -> None:
        self.package(self.root, "app")
        self.lock()
        (self.root / "support").mkdir()
        (self.root / "support/package.json").write_text('{"name":"support","version":"1.0.0"}',
                                                        encoding="utf-8")
        manifest = {"name": "app", "dependencies": {"support": "file:./support", "pkg": "1.0.0"}}
        (self.root / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        lock = {"lockfileVersion": 3, "packages": {
            "": manifest,
            "support": {"name": "support", "version": "1.0.0"},
            "node_modules/support": {"link": True, "resolved": "support"},
            "node_modules/pkg": {"version": "1.0.0", "resolved": "https://registry.npmjs.org/pkg/-/pkg-1.0.0.tgz"},
        }}
        (self.root / "package-lock.json").write_text(json.dumps(lock), encoding="utf-8")
        status, report = self.check("--npm-project", ".")
        self.assertEqual(status, 0, report)
        classes = {(entry["input"], entry["name"], entry["classification"])
                   for entry in report["entries"]}
        self.assertIn(("npm-declaration", "support", "workspace-path"), classes)
        self.assertIn(("npm-locked", "node_modules/support", "workspace-path"), classes)
        self.assertIn(("npm-locked", "node_modules/pkg", "public-registry"), classes)

    def test_npm_external_file_link_is_rejected(self) -> None:
        self.package(self.root, "app")
        self.lock()
        outside = self.base / "outside"
        outside.mkdir()
        (self.root / "link").symlink_to(outside, target_is_directory=True)
        manifest = {"name": "app", "dependencies": {"support": "file:./link"}}
        (self.root / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        lock = {"lockfileVersion": 3, "packages": {
            "": manifest, "node_modules/support": {"link": True, "resolved": "link"},
        }}
        (self.root / "package-lock.json").write_text(json.dumps(lock), encoding="utf-8")
        status, report = self.check("--npm-project", ".")
        self.assertEqual(status, 1, report)
        self.assertIn(("node_modules/support", "external-path"),
                      {(entry["name"], entry["classification"]) for entry in report["entries"]
                       if entry["input"] == "npm-locked"})

    def test_npm_remote_source_rejected_without_exposing_credentials(self) -> None:
        self.package(self.root, "app")
        self.lock()
        remote = "https://example-user:credential@example.invalid/pkg.tgz"
        manifest = {"name": "app", "dependencies": {"pkg": remote}}
        (self.root / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        lock = {"lockfileVersion": 3, "packages": {
            "": manifest, "node_modules/pkg": {"version": remote, "resolved": remote},
        }}
        (self.root / "package-lock.json").write_text(json.dumps(lock), encoding="utf-8")
        status, report = self.check("--npm-project", ".")
        self.assertEqual(status, 1, report)
        self.assertIn(("node_modules/pkg", "remote-source"),
                      {(entry["name"], entry["classification"]) for entry in report["entries"]
                       if entry["input"] == "npm-locked"})
        self.assertNotIn("credential", json.dumps(report))

    def test_npm_symlink_loop_is_incomplete(self) -> None:
        self.package(self.root, "app")
        self.lock()
        (self.root / "loop").symlink_to("loop")
        status, report = self.check("--npm-project", "loop")
        self.assertEqual(status, 2, report)
        self.assertIn("unverified", {entry["classification"] for entry in report["entries"]})

    def test_duplicate_lock_entries_are_incomplete(self) -> None:
        self.package(self.root, "app")
        self.lock()
        (self.root / "package.json").write_text('{"name":"app"}', encoding="utf-8")
        (self.root / "package-lock.json").write_text(
            '{"lockfileVersion":3,"packages":{"":{},"":{}}}', encoding="utf-8",
        )
        status, report = self.check("--npm-project", ".")
        self.assertEqual(status, 2, report)
        self.assertTrue(report["incomplete"])

    def test_npm_root_dependency_without_locked_package_is_incomplete(self) -> None:
        self.package(self.root, "app")
        self.lock()
        manifest = {"name": "app", "dependencies": {"pkg": "1.0.0"}}
        (self.root / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        (self.root / "package-lock.json").write_text(json.dumps({"lockfileVersion": 3,
            "packages": {"": manifest}}), encoding="utf-8")
        status, report = self.check("--npm-project", ".")
        self.assertEqual(status, 2, report)
        self.assertTrue(any("pkg" in issue for issue in report["incomplete"]))


if __name__ == "__main__":
    unittest.main()
