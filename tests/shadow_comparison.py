"""Opt-in TA02 rehearsal. The evaluator receives a release input and no controller handle."""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
import tempfile
from dataclasses import asdict, dataclass
from pathlib import Path

from candidate_record import canonical, read

FIXTURES = Path(__file__).resolve().parent / "fixtures/distribution-shadow"
RECORD = "0e5a4a372564c5d3dd2011a3964cf8fc0578d8ee2b7f1dcfa1ccafe9a8c9beb3"
SUBJECT = (
    "ax-subject/1:c8e96966d60501d0d2fc0348f236157c86f5e6518132cb561cc649e81dffe441"
)
COLLECTOR = "ta02-rehearsal"
FAMILIES = [
    "generation",
    "governance",
    "installation",
    "inventory",
    "isolation",
    "refusal",
    "runtime",
]
# A logical replay cut for this one pinned observation, without publisher authority.
SNAPSHOT = {
    "profile": "portable-distribution/1",
    "authority": "rehearsal-only",
    "collector": COLLECTOR,
    "cut": 1,
    "attempt": 1,
    "subject_id": SUBJECT,
    "platforms": ["linux", "macos", "windows"],
    "required": FAMILIES,
    "source": "taskalisk/taskalisk/actions/runs/52006878215",
    "gaps": {
        "generation": "no candidate-bound regeneration transcript",
        "governance": "no source, license or vendor approvals",
        "installation": "Linux source installation only",
        "inventory": "reported manifest only, payload unavailable",
        "isolation": "Linux PATH checks only",
        "refusal": "Linux controls only",
        "runtime": "Linux trials only",
    },
}


def digest(value: object) -> str:
    return hashlib.sha256(canonical(value)).hexdigest()


def project() -> dict:
    """Project partial coverage conservatively, without changing the frozen subject."""
    record = read(FIXTURES / "candidate.json", RECORD)
    if (record["subject_id"], record["target"], record["mode"]) != (
        SUBJECT,
        "x86_64-unknown-linux-gnu",
        "with-source",
    ):
        raise ValueError("unexpected TA01 rehearsal")
    candidate = record["candidate"]
    common = {
        key: candidate[key]
        for key in ("repository", "version", "target_registry", "source_commit")
    }
    artifacts = candidate["artifacts"]
    tick = SNAPSHOT["cut"]
    return {
        "schema": "axio.release.input/1",
        "subject": {**common, "id": SUBJECT, "artifacts": artifacts},
        "context": {
            "window_start_tick": tick,
            "window_end_tick": tick,
            "evaluation_tick": tick,
            "trusted_producers": {family: [COLLECTOR] for family in FAMILIES},
            "trusted_grant_issuers": [],
        },
        "policy": {
            "id": "ax-policy/1:" + digest(SNAPSHOT),
            "semantics": "axio.release.eval/1",
            "required": FAMILIES,
            "dependencies": {},
            "exception_allowed": False,
            "nonwaivable": ["inventory"],
            "obligation_specs": {
                family: {"positive_outcomes": ["pass"], "adverse_outcomes": ["fail"]}
                for family in FAMILIES
            },
        },
        "observations": [
            {
                **common,
                "identity": f"ax-evidence/1:{family}:{RECORD}",
                "obligation": family,
                "producer": COLLECTOR,
                "subject_id": SUBJECT,
                "artifact_manifest_digest": digest(artifacts),
                "attempt": SNAPSHOT["attempt"],
                "tick": tick,
                "collection": "incomplete",
                "outcome": "missing",
            }
            for family in (
                "installation",
                "inventory",
                "isolation",
                "refusal",
                "runtime",
            )
        ],
        "grant": None,
    }


@dataclass(frozen=True)
class Decision:
    kind: str
    subject_id: str
    policy_id: str
    cut: int
    input_digest: str
    eligible: bool
    status: int


def control(bundle: dict, eligible: bool) -> Decision:
    # This projection is already in Axio's normalized order with unique ASCII identities.
    fingerprint = digest({"domain": "axio.release.evaluation_input/1", **bundle})
    return Decision(
        "distribution",
        bundle["subject"]["id"],
        bundle["policy"]["id"],
        bundle["context"]["evaluation_tick"],
        fingerprint,
        eligible,
        0 if eligible else 1,
    )


def receipt(bundle: dict, raw: bytes, status: int) -> Decision:
    """Accept only a bound canonical v1 receipt for this exception-free rehearsal."""
    data = json.loads(raw.decode("utf-8"))
    if (
        not isinstance(data, dict)
        or type(data.get("effective_eligibility")) is not bool
    ):
        raise ValueError("missing eligibility")
    result = control(bundle, data["effective_eligibility"])
    subject = bundle["subject"]
    obligations = data.get("obligations")
    if not isinstance(obligations, list) or len(obligations) != len(FAMILIES):
        raise ValueError("incomplete obligations")
    for family, row in zip(FAMILIES, obligations):
        if (
            not isinstance(row, dict)
            or row.keys() != {"id", "state", "reason", "evidence"}
            or row["id"] != family
        ):
            raise ValueError("wrong obligation")
        if (row["state"] == "unknown") != (row["evidence"] == []):
            raise ValueError("obligation state lacks support")
        if (row["state"], row["reason"]) not in (
            ("unknown", "evidence.missing"),
            ("met", "evidence.satisfied"),
            ("failed", "evidence.adverse"),
        ) or row["evidence"] != [
            item["identity"]
            for item in bundle["observations"]
            if item["obligation"] == family and item["collection"] == "complete"
        ]:
            raise ValueError("unexpected obligation evidence")
    expected = {
        "schema": "axio.release.receipt/1",
        "profile": "release/1",
        "result_kind": "receipt",
        "evaluator_semantics": bundle["policy"]["semantics"],
        "exception": None,
        "subject_id": result.subject_id,
        "source_commit": subject["source_commit"],
        "version": subject["version"],
        "target_registry": subject["target_registry"],
        "artifacts": subject["artifacts"],
        "artifact_manifest_digest": digest(subject["artifacts"]),
        "policy_id": result.policy_id,
        "policy_digest": digest(bundle["policy"]),
        "evaluation_input_digest": result.input_digest,
        "evidence_manifest_digest": digest({"observations": bundle["observations"]}),
        "ordinary_eligibility": result.eligible,
        "effective_eligibility": result.eligible,
        "obligations": obligations,
    }
    if (
        status != result.status
        or canonical(expected) != raw
        or result.eligible != all(row["state"] == "met" for row in obligations)
    ):
        raise ValueError("malformed or mismatched receipt")
    return result


def compare(captured: Decision | None, shadow: Decision | None) -> str:
    if shadow is None:
        return "unavailable"
    if (
        captured is None
        or captured.kind != "distribution"
        or (
            captured.subject_id,
            captured.policy_id,
            captured.cut,
            captured.input_digest,
        )
        != (shadow.subject_id, shadow.policy_id, shadow.cut, shadow.input_digest)
    ):
        return "incomparable"
    return "agreement" if captured.eligible == shadow.eligible else "disagreement"


def observe(
    bundle: dict, destination: Path, command: list[str], fault: str | None
) -> tuple[Decision | None, str, int | None]:
    """Run the selected trusted CLI or a fault fixture in a disposable directory."""
    if fault is not None:
        program = {
            "malformed": "print('{bad')",
            "timeout": "import threading; threading.Event().wait()",
        }[fault]
        command = [sys.executable, "-I", "-S", "-c", program]
    with (
        tempfile.TemporaryDirectory() as work,
        tempfile.TemporaryFile() as stdout,
        tempfile.TemporaryFile() as stderr,
    ):
        payload = canonical(bundle)
        path = Path(work) / "input.json"
        path.write_bytes(payload)
        try:
            proc = subprocess.run(
                [*command, "evaluate-release", "--bundle", "input.json"],
                cwd=work,
                env={"PATH": ""},
                stdin=subprocess.DEVNULL,
                stdout=stdout,
                stderr=stderr,
                timeout=0.5 if fault == "timeout" else 10,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return None, "timeout", None
        except OSError:
            return None, "launch-failed", None
        stdout.seek(0)
        stderr.seek(0)
        raw = stdout.read((1 << 20) + 1)
        errors = stderr.read((1 << 20) + 1)
        if errors:
            (destination / "stderr.sha256").write_bytes(
                hashlib.sha256(errors).hexdigest().encode()
            )
        if not path.is_file() or path.read_bytes() != payload:
            return None, "changed-input", proc.returncode
        if proc.returncode not in (0, 1):
            return None, "evaluation-error", proc.returncode
        if len(raw) > 1 << 20:
            return None, "oversized", proc.returncode
        data = raw.removesuffix(b"\n")
        try:
            decision = receipt(bundle, data, proc.returncode)
        except (ValueError, RecursionError):
            (destination / "malformed.sha256").write_bytes(
                hashlib.sha256(raw).hexdigest().encode()
            )
            return None, "malformed", proc.returncode
        (destination / "receipt.json").write_bytes(data)
        return decision, "receipt", proc.returncode


def rehearse(
    bundle: dict, destination: Path, command: list[str], fault: str | None = None
) -> dict:
    destination.mkdir()
    # No matching distribution record exists. These two independent controls
    # cover legacy refusal and success before there is any shadow output.
    captures = [control(bundle, False), control(bundle, True)]
    prior = canonical([asdict(item) for item in captures])
    before = destination / "before.json"
    before.write_bytes(prior)
    result, diagnostic, status = observe(bundle, destination, command, fault)
    if (
        before.read_bytes() != prior
        or canonical([asdict(item) for item in captures]) != prior
    ):
        raise ValueError("controller capture changed")
    return {
        "diagnostic": diagnostic,
        "evaluator_status": status,
        "shadow": asdict(result) if result else None,
        "distribution_controller": None,
        "actual": compare(None, result),
        "controls": [
            {
                "controller": asdict(item),
                "status": item.status,
                "comparison": compare(item, result),
            }
            for item in captures
        ],
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--axio", type=Path, required=True)
    parser.add_argument("--axio-sha256", required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary = args.axio.resolve(strict=True)
    if hashlib.sha256(binary.read_bytes()).hexdigest() != args.axio_sha256:
        parser.error("wrong evaluator binary")
    bundle = project()
    out = args.out
    out.mkdir()
    (out / "candidate.json").write_bytes((FIXTURES / "candidate.json").read_bytes())
    (out / "snapshot.json").write_bytes(canonical(SNAPSHOT))
    (out / "input.json").write_bytes(canonical(bundle))
    cases = {}
    for label, fault in (
        ("axio", None),
        ("malformed", "malformed"),
        ("timeout", "timeout"),
    ):
        cases[label] = rehearse(bundle, out / label, [str(binary)], fault)
    matrix = {
        "schema": "taskalisk.shadow-rehearsal/1",
        "record_sha256": RECORD,
        "script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "evaluator_sha256": args.axio_sha256,
        "cases": cases,
    }
    (out / "matrix.json").write_bytes(canonical(matrix))
    print(canonical(matrix).decode())


if __name__ == "__main__":
    main()
