"""Build or check an offline Taskalisk release candidate. Never publish."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import stat
import tempfile
import zipfile
from pathlib import Path

import build_skill_release as skills

REQUIRED = ("taskalisk", "taskalisk-execute", "taskalisk-explorer")
INVENTORY = "inventory.json"
SUMS = "SHA256SUMS"


def checksum(path: Path) -> str:
    state = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            state.update(block)
    return state.hexdigest()


def binary_name(target: str) -> str:
    return f"bin/{target}/" + ("taskalisk.exe" if "windows" in target else "taskalisk")


def executables(platforms: list[str], inputs: list[str]) -> dict[str, Path]:
    """Require exactly one supplied executable for each independent target."""
    if len(platforms) != len(set(platforms)) or any(
        not re.fullmatch(r"[a-z0-9]+(?:[-_][a-z0-9]+)+", target) for target in platforms
    ):
        raise ValueError("invalid or duplicate platform")
    binaries = {}
    for item in inputs:
        target, _, path = item.partition("=")
        if target in binaries or target not in platforms:
            raise ValueError("duplicate or unexpected platform binary")
        source = Path(path)
        if source.is_symlink() or not source.is_file() or source.stat().st_size == 0:
            raise ValueError("expected a nonempty regular executable file")
        binaries[target] = source
    if set(binaries) != set(platforms):
        raise ValueError("missing platform binary")
    return binaries


def copy_sources(source: Path, destination: Path, revision: str) -> None:
    """Preserve the verified TD06 closure and its own manifest."""
    import tomllib
    from build_source_packages import MEMBERS
    from verify_source_packages import check_sums

    if source.is_symlink() or not source.is_dir():
        raise ValueError("expected a source archive directory")
    check_sums(source)
    lock = skills.git(skills.ROOT, "show", f"{revision}:Cargo.lock")
    if (source / "workspace-lock.toml").read_bytes() != lock:
        raise ValueError("source package lock differs from the selected revision")
    local = {
        item["name"]: f"{item['name']}-{item['version']}.crate"
        for item in tomllib.loads(lock.decode())["package"]
        if "source" not in item
    }
    if not set(MEMBERS).issubset(local):
        raise ValueError("missing package in the selected lock")
    expected = {local[name] for name in MEMBERS} | {SUMS, "workspace-lock.toml"}
    if {item.name for item in source.iterdir()} != expected:
        raise ValueError("source package inventory differs from the locked closure")
    shutil.copytree(source, destination)
    check_sums(destination)


def split(combined: Path) -> None:
    """Preserve the release builder's member ordering, metadata and bytes."""
    with zipfile.ZipFile(combined) as archive:
        for skill in REQUIRED:
            names = [
                name for name in archive.namelist() if name.startswith(f"{skill}/")
            ]
            for file in ("SKILL.md", "contract.json", SUMS):
                if names.count(f"{skill}/{file}") != 1:
                    raise ValueError(f"missing {file} for {skill}")
            with zipfile.ZipFile(combined.parent / f"{skill}.zip", "x") as single:
                for name in names:
                    info = archive.getinfo(name)
                    if (
                        not re.fullmatch(r"[a-zA-Z0-9_./@+-]+", name)
                        or any(part in ("", ".", "..") for part in name.split("/"))
                        or not stat.S_ISREG(info.external_attr >> 16)
                    ):
                        raise ValueError(f"unsafe archive member: {name!r}")
                    single.writestr(info, archive.read(info))


def inventory_files(root: Path) -> list[str]:
    """List every regular file, rejecting links and special files."""
    if root.is_symlink() or not root.is_dir():
        raise ValueError("expected a candidate directory")
    files = []
    pending = [root]
    while pending:
        path = pending.pop()
        if path.is_symlink() or not (path.is_file() or path.is_dir()):
            raise ValueError("candidate contains a non-regular input")
        if path.is_dir():
            pending.extend(path.iterdir())
        if path.is_file() and path != root / SUMS:
            name = path.relative_to(root).as_posix()
            if not re.fullmatch(r"[a-zA-Z0-9_./+-]+", name):
                raise ValueError("invalid inventory path")
            files.append(name)
    return sorted(files)


def manifest(root: Path) -> bytes:
    return "".join(
        f"{checksum(root / name)}  {name}\n" for name in inventory_files(root)
    ).encode()


def verify(root: Path, expected: str) -> bytes:
    """Require an independently retained digest before accepting any bytes."""
    files = inventory_files(root)
    sums = (root / SUMS).read_bytes()
    if hashlib.sha256(sums).hexdigest() != expected:
        raise ValueError("candidate identity mismatch")
    if sums != manifest(root):
        raise ValueError("candidate checksum mismatch")
    if INVENTORY not in files:
        raise ValueError("missing inventory")
    files.remove(INVENTORY)
    content = (root / INVENTORY).read_bytes()
    spec = json.loads(content)
    if (
        not isinstance(spec, dict)
        or spec.get("artifacts") != files
        or spec.get("skills") != list(REQUIRED)
    ):
        raise ValueError("candidate inventory mismatch")
    targets = spec.get("platforms")
    if (
        not isinstance(targets, list)
        or not targets
        or not all(isinstance(t, str) for t in targets)
    ):
        raise ValueError("invalid inventory platforms")
    required = {f"{skill}.zip" for skill in REQUIRED}
    required.update(binary_name(t) for t in targets)
    required.update(
        {
            f"taskalisk-v{spec.get('version')}.zip",
            "source/SHA256SUMS",
            "source/workspace-lock.toml",
        }
    )
    if not required.issubset(files) or not any(
        name.startswith("source/") and name.endswith(".crate") for name in files
    ):
        raise ValueError("incomplete inventory")
    return content


def build(args: argparse.Namespace) -> str:
    binaries = executables(args.platform, args.binary)
    revision = (
        skills.git(
            skills.ROOT,
            "rev-parse",
            "--verify",
            "--end-of-options",
            f"{args.ref}^{{commit}}",
        )
        .decode()
        .strip()
    )
    roots = {
        name.split("/")[1]
        for name in skills.tracked(skills.ROOT, revision)
        if name.startswith("skills/")
        and name.endswith("/SKILL.md")
        and name.count("/") == 2
    }
    if roots != set(REQUIRED) or skills.SKILLS != REQUIRED:
        raise ValueError("skill inventory mismatch")
    out = args.out
    out.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=out) as scratch:
        stage = Path(scratch) / "candidate"
        combined = skills.build(skills.ROOT, stage, args.version, revision)
        (stage / SUMS).unlink()
        split(combined)
        copy_sources(args.source_packages, stage / "source", revision)
        for target, source in binaries.items():
            file = stage / binary_name(target)
            file.parent.mkdir(parents=True)
            shutil.copyfile(source, file)
            file.chmod(0o755)
        inventory = {
            "revision": revision,
            "version": args.version,
            "skills": REQUIRED,
            "platforms": sorted(binaries),
            "artifacts": inventory_files(stage),
        }
        (stage / INVENTORY).write_bytes(
            (json.dumps(inventory, sort_keys=True, indent=2) + "\n").encode()
        )
        (stage / SUMS).write_bytes(manifest(stage))
        identity = checksum(stage / SUMS)
        for artifact in stage.iterdir():
            artifact.rename(out / artifact.name)
    verify(out, identity)
    return identity


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    produce = commands.add_parser("build")
    produce.add_argument("--version", required=True)
    produce.add_argument("--ref", default="HEAD")
    produce.add_argument("--platform", action="append", required=True)
    produce.add_argument(
        "--binary", action="append", required=True, metavar="PLATFORM=FILE"
    )
    produce.add_argument("--source-packages", type=Path, required=True)
    produce.add_argument("--out", type=Path, required=True)
    receive = commands.add_parser("verify")
    receive.add_argument("candidate", type=Path)
    receive.add_argument("--sha256", required=True)
    args = parser.parse_args()
    try:
        if args.command == "build":
            print(build(args))
        else:
            print(verify(args.candidate, args.sha256).decode(), end="")
    except (ValueError, OSError, zipfile.BadZipFile) as error:
        parser.exit(2, f"Candidate refused: {error}\n")


if __name__ == "__main__":
    main()
