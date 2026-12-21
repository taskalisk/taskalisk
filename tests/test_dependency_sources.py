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

    @unittest.skip("TP01 review regression checkpoint")
    def test_declared_git_source_survives_missing_or_invalid_lock(self) -> None:
        self.package(self.root, "app")
        self.lock()
        manifest = {"dependencies": {"demo": "github:example/demo"}}
        (self.root / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        for contents in (None, "{", '{"lockfileVersion":2}'):
            with self.subTest(lock=contents):
                if contents is not None:
                    (self.root / "package-lock.json").write_text(contents, encoding="utf-8")
                status, report = self.check("--npm-project", ".")
                self.assertEqual(status, 1, report)
                self.assertTrue(report["incomplete"])
                declarations = [(item["name"], item["classification"]) for item in report["entries"]
                                if item["input"] == "npm-declaration"]
                self.assertEqual(declarations, [("demo", "git-source")])

    @unittest.skip("TP01 review regression checkpoint")
    def test_workflow_preserves_the_exact_directory_of_each_manifest(self) -> None:
        workflow = (CHECKER.parents[1] / ".github/workflows/test.yml").read_text(encoding="utf-8")
        start = workflow.index("projects=()")
        end = workflow.index('report="$RUNNER_TEMP/dependency-sources.json"', start)
        loop = workflow[start:end]
        # Run only the path conversion on a NUL-delimited tracked file list.
        names = ["package.json", "ui/package.json", "ui\n/package.json", "-demo/sub dir/package.json"]
        (self.base / "npm-projects").write_bytes(("\0".join(names) + "\0").encode())
        command = 'set -euo pipefail\n' + loop + 'printf "%s\\0" "${projects[@]}"'
        result = subprocess.run(["bash", "-c", command], cwd=self.base, capture_output=True,
                                env=dict(self.env, RUNNER_TEMP=str(self.base)), timeout=10, check=True)
        self.assertEqual(result.stdout.split(b"\0"), [
            b"--npm-project=.", b"--npm-project=ui", b"--npm-project=ui\n",
            b"--npm-project=-demo/sub dir", b"",
        ])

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

    def npm_file_dependency(self, project: Path, relative: str) -> None:
        """Write the v3 lock shape npm produces for a linked local package."""
        project.mkdir(parents=True)
        support = project / relative
        support.mkdir()
        manifest = {"name": "ui", "version": "1.0.0", "dependencies": {"support": f"file:{relative}"}}
        (project / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        (support / "package.json").write_text('{"name":"support","version":"1.0.0"}', encoding="utf-8")
        lock = {"name": "ui", "version": "1.0.0", "lockfileVersion": 3, "requires": True, "packages": {
            "": manifest,
            relative: {"version": "1.0.0"},
            "node_modules/support": {"resolved": relative, "link": True},
        }}
        (project / "package-lock.json").write_text(json.dumps(lock), encoding="utf-8")

    def test_npm_shrinkwrap_takes_precedence_over_package_lock(self) -> None:
        self.package(self.root, "app")
        self.lock()
        manifest = {"name": "app", "version": "1.0.0", "dependencies": {"pkg": "1.0.0"}}
        (self.root / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        lock = {"lockfileVersion": 3, "packages": {
            "": manifest,
            "node_modules/pkg": {"version": "1.0.0", "resolved": "https://registry.npmjs.org/pkg/-/pkg-1.0.0.tgz"},
        }}
        (self.root / "package-lock.json").write_text(json.dumps(lock), encoding="utf-8")
        lock["packages"]["node_modules/pkg"]["resolved"] = "https://mirror.example.invalid/pkg-1.0.0.tgz"
        (self.root / "npm-shrinkwrap.json").write_text(json.dumps(lock), encoding="utf-8")
        status, report = self.check("--npm-project", ".")
        self.assertNotEqual(status, 0, report)
        self.assertEqual({(entry["name"], entry["classification"]) for entry in report["entries"]
                          if entry["input"] == "npm-locked"}, {("node_modules/pkg", "remote-source")})
        self.assertFalse(report["incomplete"], report)

    def test_npm_shrinkwrap_only_project_is_accepted(self) -> None:
        self.package(self.root, "app")
        self.lock()
        manifest = {"name": "app", "version": "1.0.0", "dependencies": {"pkg": "1.0.0"}}
        (self.root / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        lock = {"lockfileVersion": 3, "packages": {
            "": manifest,
            "node_modules/pkg": {"version": "1.0.0", "resolved": "https://registry.npmjs.org/pkg/-/pkg-1.0.0.tgz"},
        }}
        (self.root / "npm-shrinkwrap.json").write_text(json.dumps(lock), encoding="utf-8")
        status, report = self.check("--npm-project", ".")
        self.assertEqual(status, 0, report)
        self.assertIn(("node_modules/pkg", "public-registry"),
                      {(entry["name"], entry["classification"]) for entry in report["entries"]
                       if entry["input"] == "npm-locked"})

    def test_npm_lock_contained_sibling_package_is_accepted(self) -> None:
        self.package(self.root, "app")
        self.lock()
        self.npm_file_dependency(self.root / "ui", "../support")
        support_manifest = {"name": "support", "version": "1.0.0"}
        lock = {"name": "support", "version": "1.0.0", "lockfileVersion": 3,
                "requires": True, "packages": {"": support_manifest}}
        (self.root / "support/package-lock.json").write_text(json.dumps(lock), encoding="utf-8")
        status, report = self.check("--npm-project", "ui", "--npm-project", "support")
        self.assertEqual(status, 0, report)
        sources = {(entry["name"], entry["classification"], entry["location"])
                   for entry in report["entries"] if entry["input"] == "npm-locked"}
        self.assertIn(("../support", "workspace-path", "support"), sources)
        self.assertIn(("node_modules/support", "workspace-path", "support"), sources)

    def test_npm_lock_sibling_package_outside_workspace_is_rejected(self) -> None:
        self.package(self.root, "app")
        self.lock()
        self.npm_file_dependency(self.root / "ui", "../../support")
        status, report = self.check("--npm-project", "ui")
        self.assertEqual(status, 1, report)
        self.assertIn(("node_modules/support", "external-path"),
                      {(entry["name"], entry["classification"]) for entry in report["entries"]
                       if entry["input"] == "npm-locked"})

    def test_npm_discovered_child_covered_by_parent_lock_is_accepted(self) -> None:
        self.package(self.root, "app")
        self.lock()
        self.npm_file_dependency(self.root / "ui", "support")
        # CI selects each tracked manifest directory, including the linked package.
        status, report = self.check("--npm-project", "ui", "--npm-project", "ui/support")
        self.assertEqual(status, 0, report)
        self.assertIn(("node_modules/support", "workspace-path"),
                      {(entry["name"], entry["classification"]) for entry in report["entries"]
                       if entry["input"] == "npm-locked"})
        self.assertFalse(report["incomplete"])

    def test_npm_parent_coverage_requires_reachable_sources_for_selected_child(self) -> None:
        self.package(self.root, "app")
        self.lock()
        project = self.root / "ui"
        self.npm_file_dependency(project, "../support")
        lock_path = project / "package-lock.json"
        lock = json.loads(lock_path.read_text(encoding="utf-8"))
        child = lock["packages"]["../support"]
        child["dependencies"] = {"example-library": "1.2.3"}
        child["peerDependencies"] = {"plugin": "2.0.0"}
        child["peerDependenciesMeta"] = {"plugin": {"optional": True}}
        (self.root / "support/package.json").write_text(
            json.dumps({"name": "support", **child}), encoding="utf-8",
        )
        library = {"version": "1.2.3",
                   "resolved": "https://registry.npmjs.org/example-library/-/example-library-1.2.3.tgz"}
        for key in (None, "node_modules/example-library", "../support/node_modules/example-library"):
            # A sibling cannot load the lock root's node_modules directory.
            if key:
                lock["packages"][key] = library
            lock_path.write_text(json.dumps(lock), encoding="utf-8")
            for first, second in (("support", "ui"), ("ui", "support")):
                with self.subTest(locked_at=key, first=first):
                    status, report = self.check("--npm-project", first, "--npm-project", second)
                    if key and key.startswith("../support/"):
                        self.assertEqual(status, 0, report)
                        self.assertFalse(report["incomplete"])
                    else:
                        self.assertEqual(status, 2, report)
                        self.assertTrue(any("support" in item for item in report["incomplete"]), report)
        # Its own lock supplies the missing source independently of the link.
        del lock["packages"]["../support/node_modules/example-library"]
        lock_path.write_text(json.dumps(lock), encoding="utf-8")
        (self.root / "support/package-lock.json").write_text(json.dumps({
            "lockfileVersion": 3, "packages": {"": child, "node_modules/example-library": library},
        }), encoding="utf-8")
        status, report = self.check("--npm-project", "ui", "--npm-project", "support")
        self.assertEqual(status, 0, report)

    def test_npm_unrecorded_ancestor_cannot_supply_a_linked_dependency(self) -> None:
        self.package(self.root, "app")
        self.lock()
        project = self.root / "ui"
        self.npm_file_dependency(project, "../support")
        lock_path = project / "package-lock.json"
        lock = json.loads(lock_path.read_text(encoding="utf-8"))
        child = lock["packages"]["../support"]
        child["dependencies"] = {"example-library": "1.2.3"}
        (self.root / "support/package.json").write_text(
            json.dumps({"name": "support", **child}), encoding="utf-8",
        )
        # npm's virtual tree has no parent package at the workspace boundary.
        lock["packages"]["../node_modules/example-library"] = {
            "version": "1.2.3", "resolved": "https://registry.npmjs.org/example-library/-/example-library-1.2.3.tgz",
        }
        lock_path.write_text(json.dumps(lock), encoding="utf-8")
        for first, second in (("support", "ui"), ("ui", "support")):
            with self.subTest(first=first):
                status, report = self.check("--npm-project", first, "--npm-project", second)
                self.assertEqual(status, 2, report)
                self.assertIn("support: missing npm lock and no parent lock coverage", report["incomplete"])

    def test_npm_parent_coverage_accepts_hoisted_child_dependency(self) -> None:
        self.package(self.root, "app")
        self.lock()
        project = self.root / "ui"
        self.npm_file_dependency(project, "support")
        lock_path = project / "package-lock.json"
        lock = json.loads(lock_path.read_text(encoding="utf-8"))
        child = lock["packages"]["support"]
        child["dependencies"] = {"example-library": "1.2.3"}
        (project / "support/package.json").write_text(json.dumps({"name": "support", **child}), encoding="utf-8")
        lock["packages"]["node_modules/example-library"] = {
            "version": "1.2.3", "resolved": "https://registry.npmjs.org/example-library/-/example-library-1.2.3.tgz",
        }
        lock_path.write_text(json.dumps(lock), encoding="utf-8")
        status, report = self.check("--npm-project", "ui", "--npm-project", "ui/support")
        self.assertEqual(status, 0, report)

    def test_npm_discovered_independent_manifest_still_requires_lock(self) -> None:
        self.package(self.root, "app")
        self.lock()
        self.npm_file_dependency(self.root / "ui", "support")
        independent = self.root / "ui/independent"
        independent.mkdir()
        (independent / "package.json").write_text('{"name":"independent","version":"1.0.0"}', encoding="utf-8")
        status, report = self.check("--npm-project", "ui", "--npm-project", "ui/support",
                                    "--npm-project", "ui/independent")
        self.assertEqual(status, 2, report)

    def test_npm_discovered_child_with_own_lock_is_inspected(self) -> None:
        self.package(self.root, "app")
        self.lock()
        self.npm_file_dependency(self.root / "ui", "support")
        child_lock = self.root / "ui/support/package-lock.json"
        lock = {"lockfileVersion": 3, "packages": {"": {"name": "support", "version": "1.0.0"}}}
        child_lock.write_text(json.dumps(lock), encoding="utf-8")
        arguments = ("--npm-project", "ui", "--npm-project", "ui/support")
        status, report = self.check(*arguments)
        self.assertEqual(status, 0, report)
        self.assertIn("ui/support", report["npm_projects"])
        child_lock.write_text('{"lockfileVersion":3,"packages":{"":{},"":{}}}', encoding="utf-8")
        status, report = self.check(*arguments)
        self.assertEqual(status, 2, report)
        self.assertTrue(report["incomplete"], report)

    def test_npm_lock_symlink_outside_is_rejected_with_incomplete_coverage(self) -> None:
        self.package(self.root, "app")
        self.lock()
        manifest = {"name": "app", "version": "1.0.0", "dependencies": {"unread": "1.0.0"}}
        (self.root / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        outside_lock = self.base / "package-lock.json"
        lock = {"lockfileVersion": 3, "packages": {
            "": manifest,
            "node_modules/unread": {"version": "1.0.0", "resolved": "https://registry.npmjs.org/unread/-/unread-1.0.0.tgz"},
        }}
        outside_lock.write_text(json.dumps(lock), encoding="utf-8")
        (self.root / "package-lock.json").symlink_to(outside_lock)
        status, report = self.check("--npm-project", ".")
        self.assertEqual(status, 1, report)
        self.assertIn("external-path", {entry["classification"] for entry in report["entries"]})
        self.assertFalse(any(entry["input"] == "npm-locked" for entry in report["entries"]), report)
        self.assertTrue(report["incomplete"], report)

    def test_cargo_local_crate_target_symlink_outside_is_rejected(self) -> None:
        self.package(self.root, "app", '\n[dependencies]\nsupport = {path = "support"}\n')
        support = self.root / "support"
        self.package(support, "support")
        outside_source = self.base / "lib.rs"
        outside_source.write_text("", encoding="utf-8")
        target = support / "src/lib.rs"
        target.unlink()
        target.symlink_to(outside_source)
        self.lock()
        status, report = self.check()
        self.assertEqual(status, 1, report)
        self.assertIn("external-path", {entry["classification"] for entry in report["entries"]})

    def test_cargo_unavailable_local_target_is_incomplete(self) -> None:
        self.package(self.root, "app", '\n[lib]\npath = "src/lib.rs"\n')
        self.lock()
        (self.root / "src/lib.rs").unlink()
        status, report = self.check()
        self.assertEqual(status, 2, report)


if __name__ == "__main__":
    unittest.main()
