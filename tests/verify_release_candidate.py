"""TD07 integration test. Supply a native executable and verified TD06 archives."""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

from planning_archive import ROOT, digest
from skill_candidate import WORKFLOWS


def command(*args: str | Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, ROOT / "scripts/release_candidate.py", *args],
        cwd=ROOT,
        text=True,
        capture_output=True,
        timeout=90,
        check=False,
    )


class Transfer(unittest.TestCase):
    def exercise(self, root: Path, platform: str, binary: Path, sources: Path) -> None:
        build = [
            "build",
            "--version",
            "0.1.0",
            "--platform",
            platform,
            "--binary",
            f"{platform}={binary}",
            "--source-packages",
            str(sources),
        ]
        missing = command(
            *build, "--platform", "extra-target", "--out", root / "missing"
        )
        self.assertEqual(missing.returncode, 2)
        self.assertIn("missing platform binary", missing.stderr)
        self.assertFalse((root / "missing").exists())
        first = root / "first"
        second = root / "second"
        for output in (first, second):
            result = command(*build, "--out", output)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.strip(), digest(output / "SHA256SUMS"))
        self.assertEqual(
            (first / "SHA256SUMS").read_bytes(), (second / "SHA256SUMS").read_bytes()
        )
        self.assertEqual(
            {f.name for f in first.glob("*.zip")},
            {f"{name}.zip" for name in WORKFLOWS} | {"taskalisk-v0.1.0.zip"},
        )
        for archive in first.glob("*.zip"):
            self.assertEqual(archive.read_bytes(), (second / archive.name).read_bytes())

        identity = digest(first / "SHA256SUMS")
        moved = root / "transferred 雪"
        shutil.copytree(first, moved)
        verify = ["verify", str(moved), "--sha256", identity]
        verified = command(*verify)
        self.assertEqual(verified.returncode, 0, verified.stderr)
        self.assertEqual(json.loads(verified.stdout)["platforms"], [platform])
        print("identity", identity)
        native = (
            moved
            / "bin"
            / platform
            / ("taskalisk.exe" if "windows" in platform else "taskalisk")
        )
        self.assertEqual(digest(native), digest(binary))
        for name, scenario in WORKFLOWS.items():
            archive = moved / f"{name}.zip"
            print(name, digest(archive))
            for trial in ("first run", "second run"):
                scenario().exercise(root / trial / name, archive, native)

        changed = moved / "taskalisk.zip"
        with (
            zipfile.ZipFile(first / changed.name) as original,
            zipfile.ZipFile(changed, "w") as copy,
        ):
            for member in original.infolist():
                data = original.read(member)
                if member.filename == "taskalisk/SKILL.md":
                    data += b" "
                copy.writestr(member, data)
        denied = command(*verify)
        self.assertEqual(denied.returncode, 2)
        self.assertIn("checksum", denied.stderr)
        self.assertEqual(denied.stdout, "")
        checks = moved / "SHA256SUMS"
        checks.write_bytes(
            checks.read_bytes().replace(
                digest(first / changed.name).encode(), digest(changed).encode()
            )
        )
        forged = command(*verify)
        self.assertEqual(forged.returncode, 2)
        self.assertIn("identity", forged.stderr)
        self.assertEqual(forged.stdout, "")
        print(
            "changed member and rewritten sums refused",
            denied.returncode,
            forged.returncode,
        )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="TD07 雪 ") as scratch:
        Transfer().exercise(
            Path(scratch),
            sys.argv[1],
            Path(sys.argv[2]).resolve(),
            Path(sys.argv[3]).resolve(),
        )
