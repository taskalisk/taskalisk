"""Run the transferred TD07 candidate on this host and optionally install its source."""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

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
    subprocess.run(
        [sys.executable, ROOT / "scripts/build_source_packages.py", "--out", source],
        cwd=ROOT,
        check=True,
    )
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


def exercise(directory: Path, candidate: Path, binary: Path, kind: str) -> None:
    """The scenario classes check effects, not just successful process exits."""
    print("subject", kind, digest(binary), flush=True)
    for name, scenario in WORKFLOWS.items():
        package = candidate / f"{name}.zip"
        print("archive", name, digest(package))
        for trial in ("first run", "second run"):
            scratch = directory / kind / name / trial
            scenario().exercise(scratch, package, binary)
            print("passed", kind, name, trial, flush=True)


def consume(
    root: Path, candidate: Path, identity: str, target: str, install: bool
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
    print("scenarios", tool("git", "rev-parse", "HEAD"))
    native = (
        moved / "bin" / target / ("taskalisk.exe" if os.name == "nt" else "taskalisk")
    )
    exercise(root, moved, native, "native")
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
        exercise(root, moved, output / "installed/bin/taskalisk", "source-installed")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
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
        consume(root, candidate, identity, target, args.install_source)


if __name__ == "__main__":
    main()
