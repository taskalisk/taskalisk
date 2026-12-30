"""Exercise the extracted planning skill against a specified Taskalisk binary."""

from __future__ import annotations

import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

from consumer_environment import subject_environment
from test_taskalisk_skill import ROOT, SKILL, arguments, resolve


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def combined_archive(root: Path, revision: str) -> Path:
    """Build the complete candidate once at the requested revision."""
    combined = subprocess.run(
        [
            sys.executable,
            str(ROOT / "scripts/build_skill_release.py"),
            "--version",
            "0.1.0",
            "--ref",
            revision,
            "--out",
            str(root / "release"),
        ],
        check=True,
        capture_output=True,
        text=True,
        timeout=60,
    )
    return Path(combined.stdout.strip())


def archive(root: Path, revision: str, skill: str = "taskalisk") -> Path:
    """Select one skill root from the release builder's output."""
    return select_skill(root, combined_archive(root, revision), skill)


def select_skill(root: Path, combined: Path, skill: str) -> Path:
    path = root / f"{skill}.zip"
    with (
        zipfile.ZipFile(combined) as source,
        zipfile.ZipFile(path, "x") as single,
    ):
        for entry in source.infolist():
            if entry.filename.startswith(f"{skill}/"):
                single.writestr(entry, source.read(entry))
    return path


class PlanningArchive(unittest.TestCase):
    def exercise(
        self, root: Path, package: Path, executable: Path
    ) -> dict[str, object]:
        with zipfile.ZipFile(package) as single:
            single.extractall(root)
        skill = root / "taskalisk"
        contract = skill / "contract.json"
        self.assertEqual(
            (skill / "SKILL.md").read_text(encoding="utf-8"),
            (SKILL / "SKILL.md").read_text(encoding="utf-8"),
        )
        self.assertEqual(contract.read_bytes(), (SKILL / "contract.json").read_bytes())
        binary = root / "only binary" / executable.name
        binary.parent.mkdir()
        shutil.copyfile(executable, binary)
        binary.chmod(0o700)
        repository = "taskalisk/taskalisk"
        bundle = root / "saved plan.json"
        shutil.copyfile(
            ROOT / "crates/taskalisk/fixtures/capabilities/plan-replay-v1.json", bundle
        )

        def invoke(
            op: str, override: str | None, destination: Path
        ) -> subprocess.CompletedProcess[bytes]:
            values = {
                "BIN": str(resolve(override, binary.parent)),
                "CONTRACT": str(contract),
                "BUNDLE": str(bundle),
                "DIR": str(destination),
                "REPO": repository,
            }
            vector = arguments(skill, op)
            expected = (
                ["plan", "--offline", "--from-bundle", "BUNDLE"]
                if op == "plan"
                else ["templates", "install", "--to", "DIR", "--repo", "REPO"]
            )
            self.assertEqual(vector, ["BIN", "--skill-contract", "CONTRACT", *expected])
            return subprocess.run(
                [values.get(arg, arg) for arg in vector],
                cwd=root,
                env=subject_environment(binary.parent),
                timeout=20,
                capture_output=True,
                check=False,
            )

        destination = root / "issue forms"
        with self.assertRaises(FileNotFoundError):
            invoke("templates", str(root / "missing executable"), destination)
        self.assertFalse(destination.exists())
        destination.mkdir()
        check = subprocess.run(
            [binary, "compat", "--contract", contract],
            cwd=root,
            env=subject_environment(binary.parent),
            timeout=20,
            capture_output=True,
            check=False,
        )
        self.assertEqual(check.returncode, 0, check.stderr)
        compatible = json.loads(check.stdout)
        self.assertIs(compatible["compatible"], True)
        self.assertEqual(compatible["contract_digest"], digest(contract))
        statuses = [check.returncode]
        for operation, override in [("plan", None), ("templates", str(binary))]:
            result = invoke(operation, override, destination)
            self.assertEqual(result.returncode, 0, result.stderr)
            statuses.append(result.returncode)
            events = [json.loads(line) for line in result.stdout.splitlines()]
            self.assertEqual(events[-1]["status"], 0)
            receipt = Path(events[0]["paths"]["receipt"])
            steps = [json.loads(line) for line in receipt.read_bytes().splitlines()]
            self.assertEqual(
                [
                    row["detail"]["compat"]["contract_digest"]
                    for row in steps
                    if "compat" in row.get("detail", {})
                ],
                [digest(contract)],
            )
            if operation == "plan":
                graph = receipt.with_suffix("") / "dag.json"
                dag = json.loads(graph.read_bytes())
                self.assertEqual(dag["frontier"], ["example/tasks#1"])
                self.assertEqual(
                    dag["critical_path"], ["example/tasks#1", "example/tasks#2"]
                )
                self.assertEqual(
                    dag["edges"]["declared"],
                    [{"from": "example/tasks#1", "to": "example/tasks#2"}],
                )
                print("bundle", digest(bundle), "graph", digest(graph))

        expected = {
            f.name: f.read_bytes().replace(
                b"OWNER/REPO#NEW", b"taskalisk/taskalisk#NEW"
            )
            for f in (SKILL / "templates/issue").iterdir()
            if not f.name.startswith(".")
        }
        self.assertEqual(
            {f.name: f.read_bytes() for f in destination.iterdir()}, expected
        )
        print("contract", digest(contract), "files", len(expected))
        # Keep the executable, arguments and contract fixed. A conflict in
        # the store breaks the operation without breaking compatibility.
        conflict = invoke("templates", str(binary), destination)
        self.assertEqual(conflict.returncode, 2, conflict.stderr)
        self.assertEqual(
            json.loads(conflict.stderr)["code"], "templates.install_failed"
        )
        events = [json.loads(line) for line in conflict.stdout.splitlines()]
        self.assertEqual(events[-1]["status"], 2)
        receipt = Path(events[0]["paths"]["receipt"])
        details = [
            json.loads(line).get("detail", {})
            for line in receipt.read_bytes().splitlines()
        ]
        decisions = [row["compat"] for row in details if "compat" in row]
        self.assertEqual(len(decisions), 1)
        self.assertIs(decisions[0]["compatible"], True)
        self.assertEqual(decisions[0]["contract_digest"], compatible["contract_digest"])
        self.assertEqual(
            {p.name: p.read_bytes() for p in destination.iterdir()}, expected
        )
        print(
            "compat 0 install 0 conflict 2 unchanged", events[0]["run"], digest(receipt)
        )
        reduced = json.loads(contract.read_bytes())
        reduced["requires"]["capabilities"] = [
            {"id": "templates.install", "version": 1}
        ]
        contract.write_text(json.dumps(reduced), encoding="utf-8")
        before = sorted(root.rglob("*"))
        replay = invoke("plan", None, destination)
        self.assertEqual(replay.returncode, 3, replay.stderr)
        self.assertEqual(
            json.loads(replay.stdout)["missing"], [{"id": "plan.replay", "version": 1}]
        )
        self.assertEqual(sorted(root.rglob("*")), before)
        print("missing replay", replay.returncode, digest(contract), "no new files")
        reduced["requires"]["capabilities"] = [{"id": "plan.replay", "version": 1}]
        contract.write_text(json.dumps(reduced), encoding="utf-8")
        absent = root / "refused"
        refusal = invoke("templates", None, absent)
        self.assertEqual(refusal.returncode, 3)
        self.assertEqual(
            json.loads(refusal.stdout)["missing"],
            [{"id": "templates.install", "version": 1}],
        )
        self.assertFalse(absent.exists())
        absent.mkdir()
        refused = invoke("templates", None, absent)
        self.assertEqual(refused.returncode, 3)
        self.assertEqual(list(absent.iterdir()), [])
        print("missing install", refused.returncode, digest(contract), "no templates")
        return {
            "exit": statuses
            + [
                conflict.returncode,
                replay.returncode,
                refusal.returncode,
                refused.returncode,
            ],
            "dag": digest(graph),
            "conflict_receipt": digest(receipt),
        }


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="planning 雪 ") as scratch:
        workspace = Path(scratch)
        archive_path = archive(workspace, sys.argv[2])
        tool = Path(sys.argv[1]).resolve(strict=True)
        print("archive", digest(archive_path), "binary", digest(tool))
        for trial in ("first run", "second run"):
            PlanningArchive().exercise(workspace / trial, archive_path, tool)
