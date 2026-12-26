"""Transfer checks over isolated byte fixtures. Real packages use verify_release_candidate.py."""

import hashlib
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

CHECK = Path(__file__).resolve().parents[1] / "scripts/release_candidate.py"


class CandidateRefusal(unittest.TestCase):
    def test_a_checksumming_directory_is_not_a_release_inventory(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "inventory.json").write_bytes(b"{}")
            sums = f"{hashlib.sha256(b'{}').hexdigest()}  inventory.json\n".encode()
            (root / "SHA256SUMS").write_bytes(sums)
            result = subprocess.run(
                [
                    sys.executable,
                    CHECK,
                    "verify",
                    root,
                    "--sha256",
                    hashlib.sha256(sums).hexdigest(),
                ],
                text=True,
                capture_output=True,
                timeout=10,
                check=False,
            )
            self.assertEqual(result.returncode, 2, result.stdout)
            self.assertIn("inventory", result.stderr)
            self.assertEqual(result.stdout, "")
