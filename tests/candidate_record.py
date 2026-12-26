"""Offline reader for successful TA01 rehearsals. No checkout or evaluator needed."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from pathlib import Path

SCHEMA = "taskalisk.candidate/1"
LIMIT = 1 << 20
EXPECTED = {
    "taskalisk": ([0, 0, 0, 2, 3, 3, 3], {"dag", "conflict_receipt"}),
    "taskalisk-execute": ([0, 2, 3], {"dry_run_receipt", "refusal_receipt"}),
    "taskalisk-explorer": ([0, 0, 0, 2, 3], {"verified_graph", "page"}),
}


def canonical(value: object) -> bytes:
    """The wire subset has only ASCII keys, strings and small whole numbers."""
    return json.dumps(
        value, sort_keys=True, separators=(",", ":"), allow_nan=False
    ).encode()


def subject_id(candidate: object) -> str:
    return "ax-subject/1:" + hashlib.sha256(canonical(candidate)).hexdigest()


def fields(value: object, keys: set[str]) -> dict:
    if not isinstance(value, dict) or value.keys() != keys:
        raise ValueError("unexpected or missing record fields")
    return value


def token(value: object, pattern: str = r"[0-9a-f]{64}") -> str:
    if not isinstance(value, str) or not re.fullmatch(pattern, value):
        raise ValueError("invalid record identity")
    return value


def artifacts_for(candidate: dict) -> dict[str, str]:
    fields(
        candidate,
        {
            "repository",
            "source_commit",
            "version",
            "target_registry",
            "package",
            "build",
            "artifacts",
        },
    )
    if (
        candidate["repository"],
        candidate["target_registry"],
        candidate["package"],
    ) != ("taskalisk/taskalisk", "rehearsal.invalid", "taskalisk"):
        raise ValueError("unexpected distribution")
    token(candidate["source_commit"], r"[0-9a-f]{40}")
    version = token(candidate["version"], r"[0-9]+\.[0-9]+\.[0-9]+")
    items = candidate["artifacts"]
    if not isinstance(items, list) or not 1 <= len(items) <= 256:
        raise ValueError("invalid artifact inventory")
    hashes: dict[str, str] = {}
    for item in items:
        fields(item, {"name", "size_bytes", "sha256"})
        name = token(item["name"], r"[A-Za-z0-9_+.-]+(?:/[A-Za-z0-9_+.-]+)*")
        size = item["size_bytes"]
        if (
            name in hashes
            or any(part in {".", ".."} for part in name.split("/"))
            or type(size) is not int
            or not 0 < size < 2**53
        ):
            raise ValueError("invalid artifact")
        hashes[name] = token(item["sha256"])
    required = {
        "inventory.json",
        "source/SHA256SUMS",
        "source/workspace-lock.toml",
        f"source/taskalisk-{version}.crate",
        f"taskalisk-v{version}.zip",
    }
    if list(hashes) != sorted(hashes) or not required.issubset(hashes):
        raise ValueError("incomplete or unordered artifacts")
    manifest = "".join(
        f"{digest}  {name}\n" for name, digest in hashes.items()
    ).encode()
    if hashlib.sha256(manifest).hexdigest() != candidate["build"]:
        raise ValueError("manifest differs from candidate")
    return hashes


def check_trials(
    subject: object, artifacts: dict[str, str], native: str | None
) -> None:
    data = fields(subject, {"executable", "skills"})
    executable = token(data["executable"])
    if native is not None and executable != native:
        raise ValueError("wrong native executable")
    skills = fields(data["skills"], set(EXPECTED))
    for name, (expected, effects) in EXPECTED.items():
        skill = fields(skills[name], {"archive", "contract", "trials"})
        token(skill["contract"])
        if token(skill["archive"]) != artifacts.get(f"{name}.zip"):
            raise ValueError("wrong skill archive")
        trials = skill["trials"]
        if not isinstance(trials, list) or len(trials) != 2:
            raise ValueError("missing fresh trial")
        for trial in trials:
            fields(trial, effects | {"exit", "path"})
            if canonical(trial["exit"]) != canonical(expected) or trial["path"] != [
                executable
            ]:
                raise ValueError("unexpected outcome or runtime path")
            for effect in effects:
                token(trial[effect])


def read(path: Path, expected: str) -> dict:
    with path.open("rb") as stream:
        raw = stream.read(LIMIT + 1)
    if len(raw) > LIMIT or hashlib.sha256(raw).hexdigest() != expected:
        raise ValueError("record size or digest mismatch")
    record = json.loads(raw.decode("utf-8"))
    if not isinstance(record, dict) or record.get("schema") != SCHEMA:
        raise ValueError("unsupported schema")
    fields(
        record,
        {
            "schema",
            "candidate",
            "subject_id",
            "target",
            "scenarios",
            "bundle",
            "mode",
            "observations",
        },
    )
    if (
        canonical(record) != raw
        or subject_id(record["candidate"]) != record["subject_id"]
    ):
        raise ValueError("noncanonical or mismatched subject")
    artifacts = artifacts_for(record["candidate"])
    token(record["scenarios"], r"[0-9a-f]{40}")
    token(record["bundle"])
    target = token(record["target"], r"[a-z0-9_-]+")
    binary = "taskalisk.exe" if "windows" in target.split("-") else "taskalisk"
    native = artifacts.get(f"bin/{target}/{binary}")
    if not native or record["mode"] not in ("native", "with-source"):
        raise ValueError("unsupported consumer")
    kinds = {"native"} if record["mode"] == "native" else {"native", "source-installed"}
    observations = fields(record["observations"], kinds)
    check_trials(observations["native"], artifacts, native)
    if "source-installed" in observations:
        check_trials(observations["source-installed"], artifacts, None)
    return record


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("record", type=Path)
    parser.add_argument("--sha256", required=True)
    args = parser.parse_args()
    result = read(args.record, args.sha256)
    print(result["subject_id"], result["target"], result["mode"])
