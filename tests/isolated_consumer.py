"""Run the transferred TD07 candidate on this host and optionally install its source."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

from candidate_record import SCHEMA, canonical, subject_id
from consumer_environment import subject_environment
from planning_archive import ROOT, digest
from skill_candidate import WORKFLOWS


def tool(*args: str | Path) -> str:
    return subprocess.check_output(args, cwd=ROOT, text=True, encoding="utf-8").strip()


def host_target() -> str:
    targets = [
        line.removeprefix("host: ")
        for line in tool("rustc", "-vV").splitlines()
        if line.startswith("host: ")
    ]
    (target,) = targets
    system = {"Linux": "linux", "Darwin": "darwin", "Windows": "windows"}[
        platform.system()
    ]
    if system not in target.split("-"):
        raise ValueError("Rust host differs from consumer OS")
    return target


def build(root: Path, target: str) -> tuple[Path, str]:
    """Prepare the native single-target rehearsal outside the source checkout."""
    destination = root / "candidate"
    source = root / "packages"
    cargo = Path(os.environ["CARGO_TARGET_DIR"]).resolve()
    subprocess.run(["cargo", "fetch", "--locked"], cwd=ROOT, check=True)
    before_package_dirs = set(cargo.glob("package-*"))
    subprocess.run(
        [sys.executable, ROOT / "scripts/build_source_packages.py", "--out", source],
        cwd=ROOT,
        check=True,
    )
    leaked_package_dirs = sorted(set(cargo.glob("package-*")) - before_package_dirs)
    if leaked_package_dirs:
        raise ValueError(f"ephemeral cargo package target leaked: {leaked_package_dirs}")
    subprocess.run(
        [
            "cargo",
            "build",
            "--locked",
            "--offline",
            "-p",
            "taskalisk",
            "--bin",
            "taskalisk",
        ],
        cwd=ROOT,
        check=True,
    )
    executable = cargo / "debug" / ("taskalisk.exe" if os.name == "nt" else "taskalisk")
    identity = tool(
        sys.executable,
        ROOT / "scripts/release_candidate.py",
        "build",
        "--version",
        "0.1.0",
        "--ref",
        "HEAD",
        "--platform",
        target,
        "--binary",
        f"{target}={executable}",
        "--source-packages",
        source / "archives",
        "--out",
        destination,
    )
    return destination, identity


def exercise(directory: Path, candidate: Path, binary: Path, kind: str) -> dict:
    """The scenario classes check effects, not just successful process exits."""
    executable = digest(binary)
    print("subject", kind, executable, flush=True)
    skills = {}
    for name, scenario in WORKFLOWS.items():
        package = candidate / f"{name}.zip"
        print("archive", name, digest(package))
        with zipfile.ZipFile(package) as archive:
            contract = archive.read(f"{name}/contract.json")
        trials = []
        skills[name] = {
            "archive": digest(package),
            "contract": hashlib.sha256(contract).hexdigest(),
            "trials": trials,
        }
        for trial in ("first run", "second run"):
            scratch = directory / kind / name / trial
            observed = scenario().exercise(scratch, package, binary)
            runtime = scratch / "only binary"
            subject_environment(runtime)
            observed["path"] = [digest(entry) for entry in runtime.iterdir()]
            if observed["path"] != [executable]:
                raise ValueError("unexpected executable in runtime PATH")
            trials.append(observed)
            print("passed", kind, name, trial, flush=True)

    return {"executable": executable, "skills": skills}


def freeze(root: Path, inventory: dict, identity: str) -> dict:
    artifacts = []
    for name in sorted([*inventory["artifacts"], "inventory.json"]):
        path = root / name
        artifacts.append(
            {"name": name, "size_bytes": path.stat().st_size, "sha256": digest(path)}
        )
    return {
        "repository": "taskalisk/taskalisk",
        "source_commit": inventory["revision"],
        "version": inventory["version"],
        "package": "taskalisk",
        "target_registry": "rehearsal.invalid",
        "build": identity,
        "artifacts": artifacts,
    }


def export(record: dict, destination: Path, root: Path) -> None:
    data = canonical(record)
    identity = hashlib.sha256(data).hexdigest()
    with destination.open("xb") as stream:
        stream.write(data)
    # Reopen outside the checkout with neither site packages nor a command search path.
    subprocess.run(
        [
            sys.executable,
            "-I",
            "-S",
            ROOT / "tests/candidate_record.py",
            destination.resolve(),
            "--sha256",
            identity,
        ],
        cwd=root,
        env={"PATH": ""},
        check=True,
        timeout=20,
    )
    print("TA01 record sha256", identity, flush=True)


def consume(
    root: Path,
    candidate: Path,
    identity: str,
    target: str,
    install: bool,
    destination: Path | None,
) -> None:
    moved = root / "received 雪"
    shutil.copytree(candidate, moved, symlinks=True)
    verified = tool(
        sys.executable,
        ROOT / "scripts/release_candidate.py",
        "verify",
        moved,
        "--sha256",
        identity,
    )
    inventory = json.loads(verified)
    if target not in inventory["platforms"] or inventory["skills"] != list(WORKFLOWS):
        raise ValueError("candidate does not cover this host and all skill scenarios")
    print(
        "TD08", platform.system(), target, "candidate", inventory["revision"], identity
    )
    revision = tool("git", "rev-parse", "HEAD")
    print("scenarios", revision)
    frozen = freeze(moved, inventory, identity)
    observations = {}
    record = {
        "schema": SCHEMA,
        "candidate": frozen,
        "subject_id": subject_id(frozen),
        "target": target,
        "scenarios": revision,
        "bundle": digest(
            ROOT / "crates/taskalisk/fixtures/capabilities/plan-replay-v1.json"
        ),
        "mode": "with-source" if install else "native",
        "observations": observations,
    }
    native = (
        moved / "bin" / target / ("taskalisk.exe" if os.name == "nt" else "taskalisk")
    )
    observations["native"] = exercise(root, moved, native, "native")
    if install:
        output = root / "consumer"
        subprocess.run(
            [
                sys.executable,
                ROOT / "scripts/verify_source_packages.py",
                "--packages",
                moved / "source",
                "--out",
                output,
            ],
            cwd=ROOT,
            check=True,
        )
        observations["source-installed"] = exercise(
            root, moved, output / "installed/bin/taskalisk", "source-installed"
        )
    if destination is not None:
        if freeze(moved, inventory, identity) != frozen:
            raise ValueError("candidate changed during rehearsal")
        export(record, destination, root)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--export", type=Path)
    parser.add_argument("--candidate", type=Path)
    parser.add_argument("--sha256")
    parser.add_argument("--install-source", action="store_true")
    args = parser.parse_args()
    if (args.candidate is None) != (args.sha256 is None):
        parser.error("supply --candidate and --sha256 together")
    target = host_target()
    with tempfile.TemporaryDirectory(prefix="td08-") as scratch:
        root = Path(scratch).resolve()
        if root.is_relative_to(ROOT):
            raise ValueError("use a temporary directory outside the checkout")
        if args.candidate is None:
            candidate, identity = build(root, target)
        else:
            candidate, identity = args.candidate, args.sha256
        consume(root, candidate, identity, target, args.install_source, args.export)


if __name__ == "__main__":
    main()
