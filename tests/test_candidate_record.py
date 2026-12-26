"""TA01 controls at the portable record boundary."""

import hashlib
import json
import tempfile
import unittest
from pathlib import Path


class CandidateRecord(unittest.TestCase):
    def test_offline_reader_rejects_substitution_and_unsupported_version(self) -> None:
        from candidate_record import read

        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "candidate.json"
            payload = b'{"schema":"taskalisk.candidate/2"}'
            path.write_bytes(payload)
            with self.assertRaisesRegex(ValueError, "digest"):
                read(path, "0" * 64)
            with self.assertRaisesRegex(ValueError, "schema"):
                read(path, hashlib.sha256(payload).hexdigest())

    def test_subject_uses_canonical_artifact_bytes(self) -> None:
        from candidate_record import subject_id

        fixture = {"z": 3, "a": [{"size_bytes": 8, "name": "contract"}]}
        expected = b'{"a":[{"name":"contract","size_bytes":8}],"z":3}'
        self.assertEqual(
            subject_id(fixture), "ax-subject/1:" + hashlib.sha256(expected).hexdigest()
        )
        self.assertEqual(json.loads(expected), fixture)

    def test_axio_on_the_consumer_path_invalidates_audit(self) -> None:
        from consumer_environment import subject_environment

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "taskalisk").touch()
            (root / "axio").touch()
            with self.assertRaisesRegex(ValueError, "isolated"):
                subject_environment(root)

    def test_reader_checks_the_subject_and_observed_effects_after_transfer(
        self,
    ) -> None:
        from candidate_record import read, subject_id

        def encode(value: object) -> bytes:
            return json.dumps(value, sort_keys=True, separators=(",", ":")).encode()

        target = "x86_64-pc-windows-msvc"
        binary = f"bin/{target}/taskalisk.exe"
        skills = {
            "taskalisk": ([0, 0, 0, 2, 3, 3, 3], "dag", "conflict_receipt"),
            "taskalisk-execute": ([0, 2, 3], "dry_run_receipt", "refusal_receipt"),
            "taskalisk-explorer": ([0, 0, 0, 2, 3], "verified_graph", "page"),
        }
        names = [
            binary,
            "inventory.json",
            "source/SHA256SUMS",
            "source/workspace-lock.toml",
            "source/taskalisk-0.1.0.crate",
            "taskalisk-v0.1.0.zip",
            *(f"{n}.zip" for n in skills),
        ]
        hashes = {
            name: hashlib.sha256(name.encode()).hexdigest() for name in sorted(names)
        }
        sums = "".join(f"{digest}  {name}\n" for name, digest in hashes.items())
        candidate = {
            "repository": "taskalisk/taskalisk",
            "package": "taskalisk",
            "target_registry": "rehearsal.invalid",
            "source_commit": "1" * 40,
            "version": "0.1.0",
            "build": hashlib.sha256(sums.encode()).hexdigest(),
            "artifacts": [
                {"name": name, "size_bytes": len(name), "sha256": digest}
                for name, digest in hashes.items()
            ],
        }
        runs = {}
        for name, (codes, first, second) in skills.items():
            runs[name] = {
                "archive": hashes[f"{name}.zip"],
                "contract": "2" * 64,
                "trials": [
                    {
                        "exit": codes,
                        "path": [hashes[binary]],
                        first: "3" * 64,
                        second: "4" * 64,
                    }
                    for _ in range(2)
                ],
            }
        record = {
            "schema": "taskalisk.candidate/1",
            "candidate": candidate,
            "target": target,
            "subject_id": subject_id(candidate),
            "bundle": "5" * 64,
            "scenarios": "6" * 40,
            "mode": "native",
            "observations": {"native": {"executable": hashes[binary], "skills": runs}},
        }
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "candidate.json"

            def transfer() -> dict:
                data = encode(record)
                path.write_bytes(data)
                return read(path, hashlib.sha256(data).hexdigest())

            self.assertEqual(transfer(), record)
            for obj, key, wrong in [
                (record, "mode", "with-source"),
                (record, "subject_id", "ax-subject/1:" + "0" * 64),
                (record, "target", "aarch64-apple-darwin"),
                (runs["taskalisk"], "archive", hashes["taskalisk-execute.zip"]),
                (runs["taskalisk"], "trials", []),
                (runs["taskalisk"]["trials"][1], "path", ["7" * 64]),
                (runs["taskalisk"]["trials"][0], "exit", [0] * 7),
            ]:
                with self.subTest(key=key):
                    old, obj[key] = obj[key], wrong
                    with self.assertRaises(ValueError):
                        transfer()
                    obj[key] = old
