"""Explicit large integration test for RFC 0021 TD06 (no live network)."""

import os
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class PublishedInputs(unittest.TestCase):
    def test_exact_packaged_inputs_install_and_refuse_missing_index(self) -> None:
        destination = Path(os.environ["TASKALISK_PACKAGE_TEST_DIR"]).resolve()
        result = subprocess.run(
            [
                sys.executable,
                str(ROOT / "scripts/build_source_packages.py"),
                "--out",
                str(destination),
            ],
            cwd=ROOT,
            check=False,
        )
        self.assertEqual(
            result.returncode, 0, "Cargo must produce the exact package closure"
        )
        self.assertEqual(len(list((destination / "archives").glob("*.crate"))), 5)
        explorer = Path("skills/taskalisk-explorer")
        for asset in ("assets/viewer.html", "NOTICE"):
            with self.subTest(asset=asset):
                packaged = destination / "stage" / "taskalisk-package" / explorer / asset
                self.assertEqual(packaged.read_bytes(), (ROOT / explorer / asset).read_bytes())
        result = subprocess.run(
            [
                sys.executable,
                str(ROOT / "scripts/verify_source_packages.py"),
                "--packages",
                str(destination / "archives"),
                "--out",
                str(destination / "consumer"),
            ],
            cwd=destination,
            check=False,
        )
        self.assertEqual(
            result.returncode,
            0,
            "isolated install and index omission control must pass",
        )


if __name__ == "__main__":
    unittest.main()
