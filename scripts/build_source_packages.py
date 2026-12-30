#!/usr/bin/env python3
"""Stage the private crate closure and create actual Cargo source packages offline."""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import tarfile
import uuid
from pathlib import Path

import tomllib

ROOT = Path(__file__).resolve().parents[1]
MEMBERS = (
    "issue-dag-core",
    "issue-dag-bundle",
    "issue-dag-gh",
    "issue-dag-git",
    "taskalisk",
)
TASK = Path("crates/taskalisk")
CONTRACT_ROOTS = (
    TASK / "schemas",
    TASK / "generated",
    TASK / "fixtures/capabilities",
    Path("skills/taskalisk/schemas"),
    Path("skills/taskalisk/templates"),
)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def tracked_files(root: Path, prefixes: tuple[Path, ...]) -> list[Path]:
    output = subprocess.check_output(
        ["git", "-C", str(root), "ls-files", "-z", "--", *map(str, prefixes)]
    )
    files = sorted(Path(os.fsdecode(name)) for name in output.split(b"\0") if name)
    if not files:
        raise ValueError(f"empty tracked input set: {prefixes}")
    for relative in files:
        source = root / relative
        if not source.is_file() or source.resolve() != source:
            raise ValueError(
                f"source package input is not a contained regular file: {relative}"
            )
    return files


def copy_inputs(
    root: Path, destination: Path, files: list[Path], strip: Path = Path()
) -> None:
    for relative in files:
        target = destination / relative.relative_to(strip)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(root / relative, target)


def normalized_manifest(text: str, name: str, versions: dict[str, str]) -> str:
    # Stage-only normalization: the checked-out workspace remains unpublished.
    if tomllib.loads(text)["package"]["publish"] is not False:
        raise ValueError(f"expected private workspace crate: {name}")
    text = text.replace("publish = false", "publish = true", 1)
    for dependency in MEMBERS[:-1]:
        path = f'path = "../{dependency}"'
        if path in text:
            staged_path = (
                f"../crates/{dependency}" if name == "taskalisk" else f"../{dependency}"
            )
            text = text.replace(
                path, f'path = "{staged_path}", version = "={versions[dependency]}"'
            )
    if name == "taskalisk":
        text = text.replace(
            'path = "src/main.rs"', 'path = "crates/taskalisk/src/main.rs"'
        )
        text = text.replace(
            'path = "tests/support/git_locks_fault.rs"',
            'path = "crates/taskalisk/tests/support/git_locks_fault.rs"',
        )
        text = text.replace(
            "[dependencies]",
            '[lib]\npath = "crates/taskalisk/src/lib.rs"\n\n[dependencies]',
            1,
        )
        text += '\n[build-dependencies]\nserde_json = "1"\nsha2 = { version = "0.11", default-features = false }\n'
    manifest = tomllib.loads(text)
    if manifest["package"]["publish"] is not True:
        raise ValueError(f"could not normalize private manifest for {name}")
    return text


def stage(root: Path, workspace: Path) -> dict[str, Path]:
    workspace.mkdir()
    manifests = {
        name: (root / "crates" / name / "Cargo.toml").read_text(encoding="utf-8")
        for name in MEMBERS
    }
    versions = {
        name: tomllib.loads(text)["package"]["version"]
        for name, text in manifests.items()
    }
    members = {name: workspace / "crates" / name for name in MEMBERS[:-1]}
    members["taskalisk"] = workspace / "taskalisk-package"
    workspace_manifest = (root / "Cargo.toml").read_text(encoding="utf-8")
    workspace_manifest = re.sub(
        r"^members = .*$",
        f"members = {json.dumps([p.relative_to(workspace).as_posix() for p in members.values()])}",
        workspace_manifest,
        count=1,
        flags=re.MULTILINE,
    )
    (workspace / "Cargo.toml").write_text(workspace_manifest, encoding="utf-8")
    shutil.copyfile(root / "Cargo.lock", workspace / "Cargo.lock")
    for name, destination in members.items():
        destination.mkdir(parents=True)
        prefix = Path("crates") / name
        if name == "taskalisk":
            resources = (
                prefix / "src",
                prefix / "tests/support",
                prefix / "vendor",
                Path("skills/taskalisk-explorer/assets/viewer.html"),
                Path("skills/taskalisk-explorer/NOTICE"),
                *CONTRACT_ROOTS,
            )
            copy_inputs(root, destination, tracked_files(root, resources))
            shutil.copyfile(
                root / "crates/taskalisk/package-build.rs", destination / "build.rs"
            )
            index = [
                [path.as_posix(), digest((destination / path).read_bytes())]
                for path in tracked_files(root, CONTRACT_ROOTS)
            ]
            (destination / "contract-index.json").write_text(
                json.dumps(index, indent=2, sort_keys=True) + "\n", encoding="utf-8"
            )
        else:
            copy_inputs(
                root, destination, tracked_files(root, (prefix / "src",)), prefix
            )
        for notice in ("LICENSE", "NOTICE"):
            shutil.copyfile(root / notice, destination / notice)
        (destination / "Cargo.toml").write_text(
            normalized_manifest(manifests[name], name, versions), encoding="utf-8"
        )
    return members


def check_archive(archive: Path, source: Path) -> list[str]:
    with tarfile.open(archive, "r:gz") as package:
        prefix = archive.name.removesuffix(".crate") + "/"
        contents = package.getmembers()
        if any(
            not member.isfile() or not member.name.startswith(prefix)
            for member in contents
        ):
            raise ValueError(f"unexpected archive member in {archive.name}")
        members = {member.name.removeprefix(prefix): member for member in contents}
        if len(members) != len(contents):
            raise ValueError(f"duplicate archive member in {archive.name}")
        inputs = {
            path.relative_to(source).as_posix(): path
            for path in source.rglob("*")
            if path.is_file()
        }
        expected = set(inputs) | {"Cargo.toml.orig", "Cargo.lock"}
        if set(members) != expected:
            raise ValueError(
                f"Cargo package member mismatch for {archive.name}: {set(members) ^ expected}"
            )
        for relative, path in inputs.items():
            # Cargo normalizes the manifest and retains the exact original separately.
            member = members[
                "Cargo.toml.orig" if relative == "Cargo.toml" else relative
            ]
            content = package.extractfile(member)
            if content is None or content.read() != path.read_bytes():
                raise ValueError(f"Cargo package modified {relative} in {archive.name}")
        return sorted(members)


def build(root: Path, destination: Path, target: Path) -> None:
    if destination.is_relative_to(root):
        raise ValueError("source package staging must be outside the source checkout")
    destination.mkdir(parents=True, exist_ok=False)
    workspace = destination / "stage"
    members = stage(root, workspace)
    package_target = target / f"package-{uuid.uuid4().hex}"
    package_target.mkdir(parents=True, exist_ok=False)
    listings = {}
    archives = destination / "archives"
    try:
        subprocess.run(
            [
                "cargo",
                "package",
                "--workspace",
                "--locked",
                "--offline",
                "--target-dir",
                str(package_target),
            ],
            cwd=workspace,
            check=True,
        )
        archives.mkdir()
        for name, source in members.items():
            version = tomllib.loads((source / "Cargo.toml").read_text(encoding="utf-8"))[
                "package"
            ]["version"]
            filename = f"{name}-{version}.crate"
            archive = archives / filename
            shutil.copyfile(package_target / "package" / filename, archive)
            listings[filename] = check_archive(archive, source)
    finally:
        shutil.rmtree(package_target, ignore_errors=True)
    shutil.copyfile(root / "Cargo.lock", archives / "workspace-lock.toml")
    (archives / "SHA256SUMS").write_text(
        "".join(
            f"{digest(path.read_bytes())}  {path.name}\n"
            for path in sorted(archives.iterdir())
        ),
        encoding="utf-8",
    )
    (destination / "package-listing.json").write_text(
        json.dumps(listings, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    target = Path(os.environ["CARGO_TARGET_DIR"]).resolve()
    build(ROOT, args.out.resolve(), target)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
