"""TP02: the committed skill release can be built after moving its checkout."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[1]
BUILDER = Path("scripts/build_skill_release.py")
VERSION = "0.0.0-local"
ARCHIVE = f"taskalisk-v{VERSION}.zip"
NEGATIVE_FIXTURE = Path("tests/fixtures/doctor/help/receipt.jsonl")
VENDOR_ROOTS = (Path("tests/vendor"), Path("crates/taskalisk/vendor"))
TEXT_SUFFIXES = {
    ".css", ".graphql", ".html", ".js", ".json", ".jsonl", ".lock", ".md",
    ".mjs", ".py", ".rs", ".sdl", ".sh", ".toml", ".ts", ".txt", ".vue",
    ".yaml", ".yml",
}


@unittest.skip("TP02 relocation verification pending activation")
class SkillRelocationTest(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = Path(scratch.name).resolve()
        self.original = self.scratch / "checkout"
        self.relocated = self.scratch / "relocated λ checkout"
        self.git = shutil.which("git")
        self.assertIsNotNone(self.git)
        self.env = self.fresh_environment("before")
        self.rev = self.git_run(ROOT, "rev-parse", "HEAD").decode().strip()
        self.original.mkdir()
        self.git_run(self.original, "init", "--quiet")
        # Fetch only this revision from the local object store. There are no
        # shared objects, alternates, worktree references, or remote URLs.
        self.git_run(self.original, "-c", "protocol.file.allow=always", "fetch",
                     "--quiet", "--depth=1", "--no-tags", "--no-recurse-submodules",
                     str(ROOT), self.rev)
        self.git_run(self.original, "checkout", "--quiet", "--detach", self.rev)

    def fresh_environment(self, name: str) -> dict[str, str]:
        home = self.scratch / name
        home.mkdir()
        return {
            "PATH": os.pathsep.join((str(Path(self.git).parent), os.defpath)),
            "HOME": str(home),
            "XDG_CONFIG_HOME": str(home / "config"),
            "XDG_CACHE_HOME": str(home / "cache"),
            "XDG_DATA_HOME": str(home / "data"),
            "XDG_STATE_HOME": str(home / "state"),
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_COUNT": "1",
            "GIT_CONFIG_KEY_0": "core.autocrlf",
            "GIT_CONFIG_VALUE_0": "false",
            "GIT_TERMINAL_PROMPT": "0",
            "PYTHONUTF8": "1",
            "PYTHONHASHSEED": "0",
            "LC_ALL": "C",
            "TZ": "UTC",
        }

    def git_run(self, repo: Path, *args: str) -> bytes:
        return subprocess.run([self.git, "-C", str(repo), *args], env=self.env,
                              check=True, stdout=subprocess.PIPE, timeout=30).stdout

    def build(self, repo: Path, destination: Path) -> subprocess.CompletedProcess:
        return subprocess.run(
            [sys.executable, str(repo / BUILDER), "--ref", self.rev,
             "--version", VERSION, "--out", str(destination)],
            cwd=repo, env=self.env, capture_output=True, text=True, timeout=30,
        )

    def move_checkout(self) -> None:
        self.original.rename(self.relocated)
        self.assertFalse(self.original.exists())
        self.env = self.fresh_environment("after")
        self.assertEqual(self.git_run(self.relocated, "rev-parse", "HEAD").decode().strip(), self.rev)

    def assert_build_succeeded(self, repo: Path, destination: Path) -> None:
        result = self.build(repo, destination)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual({p.name for p in destination.iterdir()}, {ARCHIVE, "SHA256SUMS"})

    def assert_owned_text_is_lf(self, repo: Path) -> None:
        checked = set()
        paths = self.git_run(repo, "ls-files", "-z").split(b"\0")
        for raw in filter(None, paths):
            relative = Path(raw.decode("utf-8"))
            path = repo / relative
            if {"fixtures", "vendor"}.intersection(relative.parts) or path.is_symlink():
                continue
            if relative.suffix in TEXT_SUFFIXES or relative.name in {"LICENSE", "NOTICE"}:
                self.assertNotIn(b"\r", path.read_bytes(), str(relative))
                checked.add(relative)
        self.assertTrue({BUILDER, Path("skills/taskalisk/SKILL.md"),
                         Path("skills/taskalisk-execute/SKILL.md")} <= checked)

    def vendor_bytes(self, repo: Path) -> dict[Path, bytes]:
        files = self.git_run(repo, "ls-files", "-z", "--", *map(str, VENDOR_ROOTS))
        contents = {Path(raw.decode("utf-8")): (repo / raw.decode("utf-8")).read_bytes()
                    for raw in files.split(b"\0") if raw}
        for path, data in contents.items():
            self.assertEqual(data, self.git_run(repo, "show", f"{self.rev}:{path.as_posix()}"), str(path))
        for root in VENDOR_ROOTS:
            self.assertTrue(any(root in path.parents for path in contents), str(root))
        return contents

    def assert_artifacts_are_lf(self, destination: Path) -> None:
        checksum = (destination / "SHA256SUMS").read_bytes()
        digest = hashlib.sha256((destination / ARCHIVE).read_bytes()).hexdigest()
        self.assertEqual(checksum, f"{digest}  {ARCHIVE}\n".encode("utf-8"))
        with zipfile.ZipFile(destination / ARCHIVE) as release:
            self.assertTrue({"taskalisk/SHA256SUMS", "taskalisk-execute/SHA256SUMS",
                             "taskalisk/SKILL.md", "taskalisk-execute/SKILL.md"} <= set(release.namelist()))
            for name in release.namelist():
                data = release.read(name)
                data.decode("utf-8")
                self.assertNotIn(b"\r", data, name)

    def test_skill_release_survives_relocation(self) -> None:
        baseline = self.scratch / "baseline release"
        after = self.scratch / "relocated release"
        vendors = self.vendor_bytes(self.original)
        # A committed negative fixture contains an absolute checkout path as
        # data. The build must tolerate that text without trying to use it.
        fixture = (self.original / NEGATIVE_FIXTURE).read_bytes()
        receipt = json.loads(fixture.splitlines()[0])
        self.assertTrue(Path(receipt["argv"][receipt["argv"].index("--repo") + 1]).is_absolute())
        self.assert_build_succeeded(self.original, baseline)
        self.move_checkout()
        self.assertEqual((self.relocated / NEGATIVE_FIXTURE).read_bytes(), fixture)
        self.assertEqual(self.vendor_bytes(self.relocated), vendors)
        self.assert_owned_text_is_lf(self.relocated)
        self.assert_build_succeeded(self.relocated, after)
        for name in (ARCHIVE, "SHA256SUMS"):
            self.assertEqual((after / name).read_bytes(), (baseline / name).read_bytes(), name)
        self.assert_artifacts_are_lf(after)

    def pin_builder_to_original_checkout(self) -> None:
        # Mutate only the disposable copy.
        script = self.original / BUILDER
        source = script.read_text(encoding="utf-8")
        assignment = "ROOT = Path(__file__).resolve().parents[1]"
        self.assertEqual(source.count(assignment), 1)
        script.write_text(source.replace(assignment, f"ROOT = Path({str(self.original)!r})"),
                          encoding="utf-8")
    def test_hardcoded_checkout_dependency_is_detected(self) -> None:
        self.pin_builder_to_original_checkout()
        self.assert_build_succeeded(self.original, self.scratch / "mutant baseline")
        self.move_checkout()
        destination = self.scratch / "mutant relocated"
        result = self.build(self.relocated, destination)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("Release not built: git ls-tree -r failed", result.stderr)
        self.assertIn(str(self.original), result.stderr)
        self.assertFalse(destination.exists())
