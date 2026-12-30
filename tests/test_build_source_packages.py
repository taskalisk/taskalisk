"""Offline unit tests for isolated per-run Cargo target directories in build_source_packages."""

from __future__ import annotations

import importlib.util
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SCRIPT_PATH = Path(__file__).resolve().parents[1] / "scripts" / "build_source_packages.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("build_source_packages", SCRIPT_PATH)
    if spec is None or spec.loader is None:
        raise RuntimeError("unable to load build_source_packages.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _write_matching_crate_archives(stage_dir: Path, members: dict[str, Path], package_dir: Path) -> None:
    package_dir.mkdir(parents=True, exist_ok=True)
    lock_bytes = (stage_dir / "Cargo.lock").read_bytes()
    for name, source in members.items():
        archive_path = package_dir / f"{name}-0.1.0.crate"
        prefix = f"{name}-0.1.0"
        with tarfile.open(archive_path, "w:gz") as archive:
            for file_path in sorted(p for p in source.rglob("*") if p.is_file()):
                rel = file_path.relative_to(source).as_posix()
                arcname = f"{prefix}/Cargo.toml.orig" if rel == "Cargo.toml" else f"{prefix}/{rel}"
                archive.add(file_path, arcname=arcname)
                if rel == "Cargo.toml":
                    archive.add(file_path, arcname=f"{prefix}/Cargo.toml")
            lock_tmp = package_dir / f".{name}.Cargo.lock"
            lock_tmp.write_bytes(lock_bytes)
            archive.add(lock_tmp, arcname=f"{prefix}/Cargo.lock")
            lock_tmp.unlink()


@unittest.skipIf(sys.version_info < (3, 11), "build_source_packages requires Python 3.11+ tomllib")
class BuildSourcePackagesTargetIsolationTests(unittest.TestCase):
    def test_repeated_builds_with_same_target_use_distinct_ephemeral_package_target_dirs(self) -> None:
        bsp = _load_module()
        real_run = subprocess.run
        observed_targets: list[Path] = []

        with tempfile.TemporaryDirectory() as scratch:
            scratch_root = Path(scratch).resolve()
            shared_target = scratch_root / "td08"
            shared_target.mkdir()

            def fake_run(cmd: list[str], *args: object, **kwargs: object):
                if cmd and cmd[0] != "cargo":
                    return real_run(cmd, *args, **kwargs)
                cwd = Path(str(kwargs["cwd"]))
                self.assertEqual(cmd[:6], ["cargo", "package", "--workspace", "--locked", "--offline", "--target-dir"])
                pkg_target = Path(cmd[6]).resolve()
                self.assertNotEqual(
                    pkg_target,
                    shared_target,
                    "cargo package must not reuse the caller's fixed CARGO_TARGET_DIR directly",
                )
                self.assertEqual(pkg_target.parent, shared_target)
                observed_targets.append(pkg_target)
                members = {name: cwd / "crates" / name for name in bsp.MEMBERS[:-1]}
                members["taskalisk"] = cwd / "taskalisk-package"
                _write_matching_crate_archives(cwd, members, pkg_target / "package")
                return subprocess.CompletedProcess(cmd, 0)

            with mock.patch.object(bsp.subprocess, "run", side_effect=fake_run):
                bsp.build(bsp.ROOT, scratch_root / "out-1", shared_target)
                bsp.build(bsp.ROOT, scratch_root / "out-2", shared_target)

            self.assertEqual(len(observed_targets), 2)
            self.assertNotEqual(observed_targets[0], observed_targets[1])
            for pkg_target in observed_targets:
                self.assertFalse(pkg_target.exists(), f"ephemeral package target dir leaked: {pkg_target}")

    def test_failed_cargo_package_cleans_up_ephemeral_package_target_dir(self) -> None:
        bsp = _load_module()
        real_run = subprocess.run
        observed_targets: list[Path] = []

        with tempfile.TemporaryDirectory() as scratch:
            scratch_root = Path(scratch).resolve()
            shared_target = scratch_root / "td08"
            shared_target.mkdir()

            def failing_run(cmd: list[str], *args: object, **kwargs: object):
                if cmd and cmd[0] != "cargo":
                    return real_run(cmd, *args, **kwargs)
                pkg_target = Path(cmd[6]).resolve()
                observed_targets.append(pkg_target)
                (pkg_target / "package").mkdir(parents=True, exist_ok=True)
                raise subprocess.CalledProcessError(101, cmd)

            with mock.patch.object(bsp.subprocess, "run", side_effect=failing_run):
                with self.assertRaises(subprocess.CalledProcessError):
                    bsp.build(bsp.ROOT, scratch_root / "out-fail", shared_target)

            self.assertEqual(len(observed_targets), 1)
            self.assertNotEqual(observed_targets[0], shared_target)
            self.assertFalse(observed_targets[0].exists())

    def test_isolated_consumer_ignores_preexisting_package_dir_and_detects_new_leak(self) -> None:
        import isolated_consumer

        with tempfile.TemporaryDirectory() as scratch:
            scratch_root = Path(scratch).resolve()
            shared_target = scratch_root / "shared-target"
            (shared_target / "package-stale").mkdir(parents=True)

            with (
                mock.patch.dict("os.environ", {"CARGO_TARGET_DIR": str(shared_target)}),
                mock.patch.object(isolated_consumer.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)),
                mock.patch.object(isolated_consumer, "tool", return_value="candidate-sha256"),
            ):
                destination, identity = isolated_consumer.build(scratch_root / "run-ok", "aarch64-apple-darwin")
                self.assertEqual(destination, scratch_root / "run-ok" / "candidate")
                self.assertEqual(identity, "candidate-sha256")

            def leak_new_package_dir(cmd: list[object], *args: object, **kwargs: object):
                if len(cmd) >= 2 and str(cmd[1]).endswith("build_source_packages.py"):
                    (shared_target / "package-newly-leaked").mkdir(parents=True)
                return subprocess.CompletedProcess(cmd, 0)

            with (
                mock.patch.dict("os.environ", {"CARGO_TARGET_DIR": str(shared_target)}),
                mock.patch.object(isolated_consumer.subprocess, "run", side_effect=leak_new_package_dir),
                mock.patch.object(isolated_consumer, "tool", return_value="candidate-sha256"),
            ):
                with self.assertRaisesRegex(ValueError, "package-newly-leaked"):
                    isolated_consumer.build(scratch_root / "run-leak", "aarch64-apple-darwin")


if __name__ == "__main__":
    unittest.main()
