"""Run the extracted TD05B vector with only the supplied binary on PATH."""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

from consumer_environment import subject_environment
from planning_archive import archive, digest
from test_taskalisk_skill import ROOT, arguments, resolve

SKILL = "taskalisk-execute"
PAIR = {"id": "execute.preflight", "version": 1}
APPROVED = "560b51b390e766bb5d7238535e272611008955b4fbe684b4e9d626c706c1ba37"


def snapshot(root: Path) -> dict[Path, str | None]:
    """Include directories and files, including any claim or worker side effect."""
    return {
        item.relative_to(root): digest(item) if item.is_file() else None
        for item in root.rglob("*")
    }


class ExecutionArchive(unittest.TestCase):
    def exercise(self, root: Path, package: Path, tool: Path) -> dict[str, object]:
        with zipfile.ZipFile(package) as single:
            self.assertCountEqual(
                single.namelist(),
                [
                    f"{SKILL}/{name}"
                    for name in (
                        "LICENSE",
                        "NOTICE",
                        "SKILL.md",
                        "contract.json",
                        "SHA256SUMS",
                    )
                ],
            )
            single.extractall(root)
        skill = root / SKILL
        contract = skill / "contract.json"
        spec = json.loads(contract.read_bytes())
        self.assertEqual(spec["skill"], SKILL)
        self.assertEqual(spec["requires"]["capabilities"], [PAIR])
        binary = root / "only binary" / tool.name
        binary.parent.mkdir()
        shutil.copyfile(tool, binary)
        binary.chmod(0o700)
        bundle = root / "saved task.json"
        shutil.copyfile(
            ROOT / "crates/taskalisk/fixtures/capabilities/plan-replay-v1.json", bundle
        )
        vector = arguments(skill, "execute")
        self.assertEqual(
            vector,
            [
                "BIN",
                "--skill-contract",
                "CONTRACT",
                "execute",
                "--dry-run",
                "--offline",
                "--from-bundle",
                "BUNDLE",
                "--approved-body",
                "APPROVAL",
            ],
        )
        results = []
        for approval, status in ((APPROVED, 0), ("6" + APPROVED[1:], 2), (APPROVED, 3)):
            if status == 3:
                spec["requires"]["capabilities"] = [{"id": "plan.replay", "version": 1}]
                contract.write_text(json.dumps(spec), encoding="utf-8")
            values = {
                "BIN": str(
                    resolve(str(binary) if status == 2 else None, binary.parent)
                ),
                "CONTRACT": str(contract),
                "BUNDLE": str(bundle),
                "APPROVAL": f"example/tasks#1={approval}",
            }
            command = [values.get(word, word) for word in vector]
            results.append(self.check_run(root, command, status, approval))
        return {
            "exit": [status for status, _ in results],
            "dry_run_receipt": results[0][1],
            "refusal_receipt": results[1][1],
        }

    def check_run(
        self, root: Path, command: list[str], status: int, approval: str
    ) -> tuple[int, str | None]:
        before = snapshot(root)
        result = subprocess.run(
            command,
            cwd=root,
            env=subject_environment(Path(command[0]).parent),
            capture_output=True,
            check=False,
            timeout=20,
        )
        self.assertEqual(result.returncode, status, result.stderr)
        contract_digest = digest(root / SKILL / "contract.json")
        after = snapshot(root)
        if status == 3:
            refusal = json.loads(result.stdout)
            self.assertEqual(refusal["missing"], [PAIR])
            self.assertEqual(refusal["contract_digest"], contract_digest)
            self.assertEqual(before, after)
            print("missing pair", status, contract_digest, "state unchanged")
            return result.returncode, None

        events = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(events[-1]["status"], status)
        run_id = events[0]["run"]
        receipt = Path(events[0]["paths"]["receipt"])
        relative = Path(".parley/receipts") / f"{run_id}.jsonl"
        self.assertEqual(receipt.resolve(), (root / relative).resolve())
        self.assertNotIn(relative, before)
        del after[relative]
        for entry in (".parley", ".parley/.gitignore", ".parley/receipts"):
            if Path(entry) not in before:
                del after[Path(entry)]
        self.assertEqual(before, after)
        rows = [json.loads(line) for line in receipt.read_bytes().splitlines()]
        self.assertEqual({row["run"] for row in rows}, {run_id})
        [inputs] = [row for row in rows if row["event"] == "receipt.inputs"]
        self.assertEqual(
            inputs["inputs"][0]["sha256"], digest(root / "saved task.json")
        )
        self.assertEqual(rows[-1]["event"], "end")
        self.assertEqual(rows[-1]["status"], status)
        self.assertEqual(rows[0]["effects"]["network"], False)
        self.assertEqual(rows[0]["effects"]["writes"], [])
        details = [row["detail"] for row in rows if row["event"] == "receipt.step"]
        [admission] = [step for step in details if "compat" in step]
        self.assertIs(admission["compat"]["compatible"], True)
        self.assertEqual(admission["operation"], PAIR)
        self.assertEqual(admission["compat"]["contract_digest"], contract_digest)
        [decision] = [step["preflight"] for step in details if "preflight" in step]
        self.assertEqual(decision["issue"], "example/tasks#1")
        self.assertEqual(decision["approved_sha256"], approval)
        self.assertEqual(decision["body_sha256"], APPROVED)
        self.assertIs(decision["eligible"], status == 0)
        self.assertIs(decision["authorizes_launch"], False)
        self.assertEqual(
            decision["reason"], None if status == 0 else "needs-reapproval"
        )
        print(run_id, status, contract_digest, decision, "receipt only")
        return result.returncode, digest(receipt)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="execution 雪 ") as scratch:
        workspace = Path(scratch)
        package = archive(workspace, sys.argv[2], SKILL)
        executable = Path(sys.argv[1]).resolve(strict=True)
        print("archive", digest(package), "binary", digest(executable))
        for trial in ("first run", "second run"):
            ExecutionArchive().exercise(workspace / trial, package, executable)
