"""Contract checks for .github/workflows/test.yml on pull requests and main pushes."""

from __future__ import annotations

import dataclasses
import json
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
TEST_WORKFLOW = ROOT / ".github" / "workflows" / "test.yml"

# Oracle: repository main ruleset 28614815 required_status_checks emitted by test.yml.
# ("Changelog section in the pull request body" comes from changelog.yml.)
REQUIRED_TEST_WORKFLOW_CHECKS: frozenset[str] = frozenset(
    {
        "Offline tests (Python 3.9)",
        "Offline tests (Python 3.13)",
        "Vendored writer provenance",
        "Rust workspace",
        "Rust native runner (macOS)",
        "Rust planning bounds (release)",
        "Mermaid golden diagrams",
        "Graphviz golden diagrams",
    }
)

_FROM_JSON_EVENT_RE = re.compile(
    r"^\$\{\{\s*fromJSON\(\s*github\.event_name\s*==\s*'pull_request'\s*"
    r"&&\s*'([^']+)'\s*\|\|\s*'([^']+)'\s*\)\s*\}\}$"
)
_INLINE_LIST_RE = re.compile(r"^\[(.*)\]$")


@dataclasses.dataclass(frozen=True)
class JobSpec:
    """Parsed top-level job properties needed to evaluate emitted check runs."""

    job_id: str
    name: str
    job_if: str | None
    matrix: dict[str, tuple[str, ...]]


@dataclasses.dataclass(frozen=True)
class EmittedCheck:
    """One GitHub Actions check run instantiated for an event."""

    job_id: str
    name: str
    skipped: bool


def _strip_comments(raw: str) -> list[str]:
    return [
        line
        for line in raw.splitlines()
        if line.strip() and not line.lstrip().startswith("#")
    ]


def _parse_matrix_values(expr: str, event_name: str) -> tuple[str, ...]:
    expr = expr.strip()
    dynamic = _FROM_JSON_EVENT_RE.match(expr)
    if dynamic is not None:
        branch_json = dynamic.group(1) if event_name == "pull_request" else dynamic.group(2)
        decoded = json.loads(branch_json)
        if not isinstance(decoded, list) or not all(isinstance(v, str) for v in decoded):
            raise ValueError(f"matrix JSON must be a list of strings: {expr!r}")
        return tuple(decoded)
    inline = _INLINE_LIST_RE.match(expr)
    if inline is not None:
        items = [part.strip().strip("'\"") for part in inline.group(1).split(",") if part.strip()]
        return tuple(items)
    raise ValueError(f"unsupported matrix expression in test.yml: {expr!r}")


def parse_jobs(workflow_text: str, event_name: str) -> list[JobSpec]:
    """Extract top-level jobs, job-level `if`, and single-axis `strategy.matrix` entries."""
    lines = _strip_comments(workflow_text)
    in_jobs = False
    raw_jobs: dict[str, list[str]] = {}
    current_job: str | None = None

    for line in lines:
        if not in_jobs:
            if line == "jobs:":
                in_jobs = True
            continue
        if not line.startswith(" "):
            break
        indent = len(line) - len(line.lstrip(" "))
        if indent == 2 and line.endswith(":"):
            current_job = line.strip()[:-1]
            raw_jobs[current_job] = []
        elif current_job is not None:
            raw_jobs[current_job].append(line)

    specs: list[JobSpec] = []
    for job_id, body in raw_jobs.items():
        name: str | None = None
        job_if: str | None = None
        matrix: dict[str, tuple[str, ...]] = {}
        in_matrix = False
        for line in body:
            indent = len(line) - len(line.lstrip(" "))
            stripped = line.strip()
            if indent == 4:
                in_matrix = False
                if stripped.startswith("name:"):
                    name = stripped[len("name:") :].strip().strip("'\"")
                elif stripped.startswith("if:"):
                    job_if = stripped[len("if:") :].strip()
            elif indent == 6:
                in_matrix = stripped == "matrix:"
            elif indent == 8 and in_matrix and ":" in stripped:
                axis, raw_expr = stripped.split(":", 1)
                matrix[axis.strip()] = _parse_matrix_values(raw_expr, event_name)
        if name is None:
            raise ValueError(f"job {job_id!r} in test.yml has no name")
        specs.append(JobSpec(job_id=job_id, name=name, job_if=job_if, matrix=matrix))
    return specs


def _eval_job_if(job_if: str | None, event_name: str) -> bool:
    if job_if is None:
        return True
    normalized = job_if
    if normalized.startswith("${{") and normalized.endswith("}}"):
        normalized = normalized[3:-2].strip()
    if normalized == "github.event_name != 'pull_request'":
        return event_name != "pull_request"
    if normalized == "github.event_name == 'pull_request'":
        return event_name == "pull_request"
    raise ValueError(f"unsupported job-level if expression: {job_if!r}")


def emitted_checks(workflow_text: str, event_name: str) -> list[EmittedCheck]:
    """Project the check runs GitHub Actions creates for `event_name`."""
    emitted: list[EmittedCheck] = []
    for job in parse_jobs(workflow_text, event_name):
        should_run = _eval_job_if(job.job_if, event_name)
        if not job.matrix:
            emitted.append(EmittedCheck(job_id=job.job_id, name=job.name, skipped=not should_run))
            continue
        if len(job.matrix) != 1:
            raise ValueError(f"multi-axis matrix unsupported in {job.job_id!r}")
        axis, values = next(iter(job.matrix.items()))
        token = "${{ matrix." + axis + " }}"
        for value in values:
            rendered = job.name.replace(token, value)
            emitted.append(EmittedCheck(job_id=job.job_id, name=rendered, skipped=not should_run))
    return emitted


class CiWorkflowMatrixTest(unittest.TestCase):
    def setUp(self) -> None:
        self.workflow = TEST_WORKFLOW.read_text(encoding="utf-8")

    def test_no_job_level_condition_references_unavailable_matrix_context(self) -> None:
        # Oracle: GitHub Actions evaluates jobs.<id>.if before strategy.matrix expansion.
        jobs = parse_jobs(self.workflow, "pull_request")
        self.assertGreater(len(jobs), 0)
        for job in jobs:
            if job.job_if is not None:
                self.assertNotIn(
                    "matrix.",
                    job.job_if,
                    f"job {job.job_id!r} references matrix context in job-level if: {job.job_if!r}",
                )

    def test_pull_request_emits_every_required_status_check_from_test_workflow(self) -> None:
        # Oracle: main ruleset 28614815 blocks PRs when any required check is omitted.
        checks = emitted_checks(self.workflow, "pull_request")
        emitted_names = {check.name for check in checks}
        missing = sorted(REQUIRED_TEST_WORKFLOW_CHECKS - emitted_names)
        self.assertEqual(
            missing,
            [],
            f"pull_request omits required status checks from test.yml: {missing}",
        )

    def test_pull_request_skips_python_39_runner_and_windows_portable_artifact(self) -> None:
        checks = {check.name: check for check in emitted_checks(self.workflow, "pull_request")}
        self.assertIn("Offline tests (Python 3.13)", checks)
        self.assertFalse(
            checks["Offline tests (Python 3.13)"].skipped,
            "Offline tests (Python 3.13) must execute on pull_request",
        )
        self.assertIn("Offline tests (Python 3.9)", checks)
        self.assertTrue(
            checks["Offline tests (Python 3.9)"].skipped,
            "Offline tests (Python 3.9) must be job-level skipped on pull_request",
        )
        self.assertIn("Portable artifact controls (ubuntu-24.04)", checks)
        self.assertFalse(checks["Portable artifact controls (ubuntu-24.04)"].skipped)
        self.assertNotIn(
            "Portable artifact controls (windows-2025)",
            checks,
            "Windows portable-artifact runner should not run on pull_request",
        )

    def test_main_push_executes_full_python_and_os_matrix_without_skipped_jobs(self) -> None:
        # Oracle: docs/topics/output/README.md (preflight.main) rejects any skipped check run on main.
        checks = emitted_checks(self.workflow, "push")
        skipped = [check.name for check in checks if check.skipped]
        self.assertEqual(
            skipped,
            [],
            f"push to main must not have skipped check runs (preflight.main): {skipped}",
        )
        names = {check.name for check in checks}
        for expected in (
            "Offline tests (Python 3.9)",
            "Offline tests (Python 3.13)",
            "Portable artifact controls (ubuntu-24.04)",
            "Portable artifact controls (windows-2025)",
        ):
            self.assertIn(expected, names)


if __name__ == "__main__":
    unittest.main()
