"""Exercise the Explorer root from a release ZIP with isolated executables."""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

from consumer_environment import subject_environment, verify_missing_executable
from planning_archive import archive, digest
from test_explorer_contract import EXPORT, RENDER, SKILL, VIEWER_POLICY, viewer_policy
from test_taskalisk_skill import ROOT, arguments, resolve


def launch(
    root: Path, vector: list[str], values: dict[str, str]
) -> subprocess.CompletedProcess[bytes]:
    """Only run vectors already compared with the expected argument list."""
    return launch_command(root, [values.get(arg, arg) for arg in vector])


def launch_command(
    root: Path, command: list[str]
) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(
        command,
        cwd=root,
        env=subject_environment(root / "only binary"),
        timeout=20,
        capture_output=True,
        check=False,
    )


def provision(executable: Path, directory: Path) -> Path:
    directory.mkdir()
    target = directory / executable.name
    shutil.copyfile(executable, target)
    target.chmod(0o700)
    return target


class ExplorerArchive(unittest.TestCase):
    def exercise(
        self, root: Path, package: Path, executable: Path
    ) -> dict[str, object]:
        with zipfile.ZipFile(package) as single:
            self.assertEqual(
                {name.split("/")[0] for name in single.namelist()}, {SKILL.name}
            )
            single.extractall(root)
        skill = root / SKILL.name
        for name in ("SKILL.md", "contract.json"):
            self.assertEqual((skill / name).read_bytes(), (SKILL / name).read_bytes())
        binary = provision(executable, root / "only binary")
        bundle = root / "offline bundle.json"
        shutil.copyfile(
            ROOT / "crates/taskalisk/fixtures/capabilities/plan-replay-v1.json", bundle
        )
        planned = launch(
            root, [str(binary), "plan", "--offline", "--from-bundle", str(bundle)], {}
        )
        self.assertEqual(planned.returncode, 0, planned.stderr)
        plan = root / "plan.jsonl"
        plan.write_bytes(planned.stdout)
        events = [json.loads(line) for line in planned.stdout.splitlines()]
        graph = Path(next(row["path"] for row in events if row.get("kind") == "graph"))
        verified = root / "verified graph.json"
        values = {
            "BIN": str(resolve(str(binary), binary.parent)),
            "BUNDLE": str(bundle),
            "PLAN": str(plan),
            "CONTRACT": str(skill / "contract.json"),
            "DAG": str(graph),
            "VERIFIED": str(verified),
        }
        vector = arguments(skill, "graph")
        self.assertEqual(vector, EXPORT)
        result = launch(root, vector, values)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(verified.read_bytes(), graph.read_bytes())
        rows = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(rows[-1]["status"], 0)
        receipt = Path(rows[0]["paths"]["receipt"])
        details = [
            json.loads(line).get("detail", {})
            for line in receipt.read_bytes().splitlines()
        ]
        self.assertEqual(
            [d["compat"]["contract_digest"] for d in details if "compat" in d],
            [digest(skill / "contract.json")],
        )
        self.assertEqual(
            [d["sha256"] for d in details if d.get("source_run") == events[0]["run"]],
            [digest(verified)],
        )
        print(
            "contract",
            digest(skill / "contract.json"),
            "graph",
            digest(verified),
            "export",
            rows[0]["run"],
        )
        status, page = self.view(root, skill, executable, values)
        return {
            "exit": [
                planned.returncode,
                result.returncode,
                status,
                *self.refusals(root, values, vector),
            ],
            "verified_graph": digest(verified),
            "page": page,
        }

    def view(
        self, root: Path, skill: Path, executable: Path, values: dict[str, str]
    ) -> tuple[int, str]:
        vector = arguments(skill, "explore")
        self.assertEqual(vector, RENDER)
        verified = Path(values["VERIFIED"])
        original = verified.read_bytes()
        page = root / "viewer page.html"
        viewer = provision(executable, root / "optional viewer")
        options = dict(values, VIEWER=str(viewer), HTML=str(page))
        rendered = launch(root, vector, options)
        self.assertEqual(rendered.returncode, 0, rendered.stderr)
        rows = [json.loads(line) for line in rendered.stdout.splitlines()]
        self.assertEqual(rows[-1]["status"], 0)
        self.assertEqual(
            [row["sha256"] for row in rows if row.get("kind") == "written"],
            [digest(page)],
        )
        self.assertEqual(verified.read_bytes(), original)
        marker = '<script id="task-data" type="application/json">'
        snapshot = json.loads(
            page.read_text(encoding="utf-8")
            .split(marker, 1)[1]
            .split("</script>", 1)[0]
        )
        self.assertEqual(
            snapshot["edges"]["declared"],
            [{"from": "example/tasks#1", "to": "example/tasks#2"}],
        )
        self.assertEqual(
            snapshot["critical_path"], ["example/tasks#1", "example/tasks#2"]
        )
        self.assertEqual(
            snapshot["artifact_hash"], json.loads(original)["artifact_hash"]
        )
        print("viewer", digest(viewer), "page", digest(page))
        viewer.unlink()
        absent = root / "missing viewer.html"
        options["HTML"] = str(absent)
        command = [options.get(arg, arg) for arg in vector]
        self.assertEqual(command[0], str(viewer))
        self.assertFalse(viewer.exists())
        with self.assertRaises(FileNotFoundError) as missing:
            launch_command(root, command)
        verify_missing_executable(command, viewer, missing.exception)
        self.assertFalse(absent.exists())
        self.assertEqual(verified.read_bytes(), original)
        print("Observed missing executable, no page, retained", verified.name)
        guide = (skill / "SKILL.md").read_text(encoding="utf-8")
        self.assertEqual(viewer_policy(guide), VIEWER_POLICY)
        print("Inspected guide instruction:", viewer_policy(guide))

        return rendered.returncode, digest(page)

    def refusals(
        self, root: Path, values: dict[str, str], vector: list[str]
    ) -> tuple[int, int]:
        graph = Path(values["DAG"])
        corrupted = root / "changed.json"
        corrupted.write_bytes(graph.read_bytes() + b" ")
        absent = root / "refused.json"
        original = Path(values["VERIFIED"]).read_bytes()
        bad = launch(
            root, vector, dict(values, DAG=str(corrupted), VERIFIED=str(absent))
        )
        self.assertEqual(bad.returncode, 2, bad.stderr)
        self.assertEqual(json.loads(bad.stderr)["code"], "graph.unverified")
        self.assertFalse(absent.exists())
        with self.assertRaises(FileNotFoundError):
            launch(
                root,
                vector,
                dict(values, BIN=str(root / "missing tool"), VERIFIED=str(absent)),
            )
        self.assertFalse(absent.exists())
        contract = Path(values["CONTRACT"])
        reduced = json.loads(contract.read_bytes())
        reduced["requires"]["capabilities"] = [{"id": "plan.replay", "version": 1}]
        contract.write_text(json.dumps(reduced), encoding="utf-8")
        denied = launch(root, vector, dict(values, VERIFIED=str(absent)))
        self.assertEqual(denied.returncode, 3, denied.stderr)
        self.assertEqual(
            json.loads(denied.stdout)["missing"], [{"id": "graph.export", "version": 1}]
        )
        self.assertFalse(absent.exists())
        self.assertEqual(Path(values["VERIFIED"]).read_bytes(), original)
        print(
            "corruption", bad.returncode, "missing pair", denied.returncode, "no export"
        )
        return bad.returncode, denied.returncode


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="Explorer 雪 ") as scratch:
        workspace = Path(scratch)
        archive_path = archive(workspace, sys.argv[2], SKILL.name)
        tool = Path(sys.argv[1]).resolve(strict=True)
        print("archive", digest(archive_path), "binary", digest(tool))
        for trial in ("first run", "second run"):
            ExplorerArchive().exercise(workspace / trial, archive_path, tool)
