"""TD05: run all shipped skill scenarios against one release build and executable."""

from __future__ import annotations

import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

from execution_archive import ExecutionArchive
from explorer_archive import ExplorerArchive
from planning_archive import PlanningArchive, combined_archive, digest, select_skill
from test_taskalisk_skill import ROOT

# Independent of the builder inventory: dropping a root there must fail here.
WORKFLOWS = {
    "taskalisk": PlanningArchive,
    "taskalisk-execute": ExecutionArchive,
    "taskalisk-explorer": ExplorerArchive,
}


def select_candidate(workspace: Path, candidate: Path) -> dict[str, Path]:
    """Check all required guides and contracts before selecting any skill."""
    with zipfile.ZipFile(candidate) as source:
        members = source.namelist()
        uncovered = {path.partition("/")[0] for path in members} - WORKFLOWS.keys()
        if uncovered:
            raise ValueError(f"no scenario for {sorted(uncovered)}")
        for name in WORKFLOWS:
            for leaf in ("SKILL.md", "contract.json"):
                path = f"{name}/{leaf}"
                if members.count(path) != 1:
                    raise ValueError(f"missing or ambiguous {leaf} for skill: {name}")
                if source.read(path) != (ROOT / "skills" / path).read_bytes():
                    raise ValueError(f"unexpected {leaf} for skill: {name}")
    return {name: select_skill(workspace, candidate, name) for name in WORKFLOWS}


class CandidateChecks(unittest.TestCase):
    def omissions(self, workspace: Path, candidate: Path) -> None:
        """Remove each required root in turn from the actual combined ZIP."""
        for omitted in WORKFLOWS:
            target = workspace / f"missing {omitted}"
            target.mkdir()
            incomplete = target / "candidate.zip"
            with (
                zipfile.ZipFile(candidate) as source,
                zipfile.ZipFile(incomplete, "x") as copy,
            ):
                for entry in source.infolist():
                    if not entry.filename.startswith(f"{omitted}/"):
                        copy.writestr(entry, source.read(entry))
            with self.assertRaisesRegex(
                ValueError, f"missing or ambiguous SKILL.md for skill: {omitted}$"
            ):
                select_candidate(target, incomplete)
            self.assertEqual(list(target.iterdir()), [incomplete])
            print("rejected omission", omitted, digest(incomplete))

        extended = workspace / "extended.zip"
        with (
            zipfile.ZipFile(candidate) as source,
            zipfile.ZipFile(extended, "x") as copy,
        ):
            for entry in source.infolist():
                copy.writestr(entry, source.read(entry))
            copy.writestr(zipfile.ZipInfo("uncovered/SKILL.md"), b"extra skill")
        with self.assertRaisesRegex(ValueError, "no scenario for .*uncovered"):
            select_candidate(workspace, extended)
        print("rejected uncovered root", digest(extended))

    def exercise(self, workspace: Path, candidate: Path, executable: Path) -> None:
        identity = digest(candidate), digest(executable)
        print("candidate", identity[0], "binary", identity[1])
        selected = select_candidate(workspace, candidate)
        self.omissions(workspace, candidate)
        for name, scenario in WORKFLOWS.items():
            package = selected[name]
            print("skill", name, digest(package))
            for trial in ("first run", "second run"):
                scenario().exercise(workspace / trial / name, package, executable)
                print(name, trial, "passed")
        self.assertEqual((digest(candidate), digest(executable)), identity)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="TD05 雪 ") as scratch:
        root = Path(scratch)
        CandidateChecks().exercise(
            root,
            combined_archive(root, sys.argv[2]),
            Path(sys.argv[1]).resolve(strict=True),
        )
