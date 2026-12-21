#!/usr/bin/env python3
"""Verify and install the Cargo source package closure in an isolated offline consumer."""

import argparse
import json
import os
import re
import shutil
import subprocess
import tarfile
import uuid
from pathlib import Path
from typing import cast

import tomllib
from build_source_packages import MEMBERS, ROOT, digest

REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def table(value: object) -> dict[str, object]:
    if not isinstance(value, dict) or not all(isinstance(key, str) for key in value):
        raise ValueError("expected a string-keyed registry table")
    return cast(dict[str, object], value)  # verified key type and unrestricted values


def text(value: object) -> str:
    if not isinstance(value, str):
        raise TypeError("expected registry text")
    return value


def identity(name: object, version: object) -> tuple[str, str]:
    package, release = text(name), text(version)
    if not re.fullmatch(r"[A-Za-z0-9_-]+", package) or not re.fullmatch(
        r"[0-9][A-Za-z0-9.+-]*", release
    ):
        raise ValueError("invalid registry package identity")
    return package, release


def index_path(name: str) -> Path:
    if len(name) <= 2:
        return Path(str(len(name))) / name
    if len(name) == 3:
        return Path("3") / name[0] / name
    return Path(name[:2]) / name[2:4] / name


def check_sums(packages: Path) -> None:
    if any(not path.is_file() or path.is_symlink() for path in packages.iterdir()):
        raise ValueError("package input directory contains non-regular files")
    expected = {
        path.name: digest(path.read_bytes())
        for path in packages.iterdir()
        if path.name != "SHA256SUMS"
    }
    actual = {}
    for line in (packages / "SHA256SUMS").read_text(encoding="utf-8").splitlines():
        checksum, name = line.split("  ", 1)
        if name in actual:
            raise ValueError(f"duplicate archive inventory entry: {name}")
        actual[name] = checksum
    if set(actual) - {"workspace-lock.toml"} != {
        name for name in expected if name.endswith(".crate")
    }:
        raise ValueError("unexpected archive inventory member")
    if actual != expected:
        raise ValueError("archive inventory checksum mismatch")


def read_member(archive: Path, relative: str) -> bytes:
    with tarfile.open(archive, "r:gz") as package:
        member = package.extractfile(f"{archive.stem}/{relative}")
        if member is None:
            raise ValueError(f"missing {relative} in {archive.name}")
        return member.read()


def dependency_entries(manifest: dict[str, object]) -> list[dict[str, object]]:
    entries = []
    groups = [(None, manifest), *table(manifest.get("target", {})).items()]
    for target, raw_tables in groups:
        tables = table(raw_tables)
        for section, kind in (
            ("dependencies", "normal"),
            ("dev-dependencies", "dev"),
            ("build-dependencies", "build"),
        ):
            for name, value in table(tables.get(section, {})).items():
                declaration = (
                    {"version": value} if isinstance(value, str) else table(value)
                )
                if (
                    "path" in declaration
                    or "git" in declaration
                    or "registry" in declaration
                ):
                    raise ValueError(
                        f"non-registry dependency in normalized manifest: {name}"
                    )
                entries.append(
                    {
                        "name": name,
                        "req": declaration["version"],
                        "features": declaration.get("features", []),
                        "optional": declaration.get("optional", False),
                        "default_features": declaration.get("default-features", True),
                        "target": target,
                        "kind": kind,
                        "registry": None,
                        "package": declaration.get("package"),
                    }
                )
    return entries


def index_entry(archive: Path) -> dict[str, object]:
    manifest = tomllib.loads(read_member(archive, "Cargo.toml").decode())
    package = table(manifest["package"])
    name, version = identity(package["name"], package["version"])
    return {
        "name": name,
        "vers": version,
        "cksum": digest(archive.read_bytes()),
        "deps": dependency_entries(manifest),
        "features": manifest.get("features", {}),
        "rust_version": package["rust-version"],
        "yanked": False,
    }


def cached_entry(
    cache: Path, package: dict[str, object]
) -> tuple[Path, dict[str, object]]:
    name, version = identity(package["name"], package["version"])
    # The crates.io sparse cache stores NUL-delimited version/JSON pairs. Match
    # the lock checksum against the index metadata and the original archive.
    candidates = list(
        (cache / "index").glob(f"index.crates.io-*/.cache/{index_path(name)}")
    )
    for candidate in candidates:
        for record in candidate.read_bytes().split(b"\0"):
            if not record.startswith(b"{"):
                continue
            entry = json.loads(record)
            if entry.get("name") != name or entry.get("vers") != version:
                continue
            archive = (
                cache
                / "cache"
                / candidate.parents[len(index_path(name).parts)].name
                / f"{name}-{version}.crate"
            )
            # The index and archive caches must have the same registry identity.
            if (
                entry.get("cksum") == package["checksum"]
                and archive.is_file()
                and digest(archive.read_bytes()) == package["checksum"]
            ):
                return archive, entry
    raise ValueError(f"locked crates.io archive or index unavailable: {name}@{version}")


def write_registry_entry(
    registry: Path, archive: Path, entry: dict[str, object]
) -> None:
    name, version = identity(entry["name"], entry["vers"])
    if archive.name != f"{name}-{version}.crate":
        raise ValueError(f"registry archive identity mismatch: {archive.name}")
    shutil.copyfile(archive, registry / archive.name)
    index = registry / "index" / index_path(name)
    index.parent.mkdir(parents=True, exist_ok=True)
    with index.open("a", encoding="utf-8") as output:
        output.write(json.dumps(entry, separators=(",", ":")) + "\n")


def prepare_registry(packages: Path, registry: Path, cache: Path) -> Path:
    registry.mkdir()
    locked = tomllib.loads(
        (packages / "workspace-lock.toml").read_text(encoding="utf-8")
    )["package"]
    known = {identity(entry["name"], entry["version"]): entry for entry in locked}
    if len(known) != len(locked):
        raise ValueError("duplicate workspace lock package identity")
    archives = {
        entry["name"]: packages / f"{entry['name']}-{entry['version']}.crate"
        for entry in locked
        if entry["name"] in MEMBERS and "source" not in entry
    }
    if set(archives) != set(MEMBERS) or set(archives.values()) != set(
        packages.glob("*.crate")
    ):
        raise ValueError(
            "first-party archive set differs from locked workspace closure"
        )
    for name, archive in archives.items():
        metadata = index_entry(archive)
        if (metadata["name"], metadata["vers"]) not in known or metadata[
            "name"
        ] != name:
            raise ValueError(f"normalized manifest identity mismatch: {archive.name}")
        if name != "taskalisk":
            write_registry_entry(registry, archive, metadata)
    for entry in locked:
        if entry.get("source") == REGISTRY:
            archive, index = cached_entry(cache, entry)
            write_registry_entry(registry, archive, index)
        elif entry.get("source") is not None:
            raise ValueError(f"unexpected dependency registry: {entry['source']}")
    # Check archive lockfiles independently against the workspace lock and the
    # exact registry archives. Cargo --locked also enforces this at installation.
    for archive in archives.values():
        for entry in tomllib.loads(read_member(archive, "Cargo.lock").decode())[
            "package"
        ]:
            original = known.get((entry["name"], entry["version"]))
            if original is None:
                raise ValueError(
                    f"package lock introduced {entry['name']}@{entry['version']}"
                )
            if entry.get("source") is not None:
                filename = f"{entry['name']}-{entry['version']}.crate"
                if (
                    entry["source"] != REGISTRY
                    or digest((registry / filename).read_bytes()) != entry["checksum"]
                ):
                    raise ValueError(f"package lock checksum mismatch for {filename}")
            if original.get("source") is not None and entry != original:
                # The dependency list may be reduced by normalizing absent dev targets.
                for field in ("source", "checksum"):
                    if entry.get(field) != original.get(field):
                        raise ValueError(
                            f"package lock changed registry identity for {entry['name']}"
                        )
    return archives["taskalisk"]


def unpack(archive: Path, destination: Path) -> Path:
    destination.mkdir()
    with tarfile.open(archive, "r:gz") as package:
        members = package.getmembers()
        if len({member.name for member in members}) != len(members):
            raise ValueError(f"duplicate archive member in {archive.name}")
        if any(
            not member.isfile() or not member.name.startswith(archive.stem + "/")
            for member in members
        ):
            raise ValueError(f"unexpected non-file archive member in {archive.name}")
        package.extractall(destination, filter="data")
    return destination / archive.stem


def isolated_environment(output: Path) -> dict[str, str]:
    cargo_home = output / "cargo-home"
    cargo_home.mkdir()
    tmp = output / "tmp"
    tmp.mkdir()
    rustc = shutil.which("rustc")
    if rustc is None:
        raise ValueError("rustc is required for source installation")
    target = (
        Path(os.environ["CARGO_TARGET_DIR"]).resolve() / f"consumer-{uuid.uuid4().hex}"
    )
    target.mkdir(parents=True, exist_ok=False)
    environment = {
        "PATH": os.defpath,
        "HOME": str(output),
        "CARGO_HOME": str(cargo_home),
        "RUSTC": rustc,
        "TMPDIR": str(tmp),
        "CARGO_NET_OFFLINE": "true",
        "CARGO_TARGET_DIR": str(target),
        "CARGO_BUILD_JOBS": os.environ.get("CARGO_BUILD_JOBS", "2"),
        "CARGO_INCREMENTAL": "0",
        "CARGO_PROFILE_DEV_DEBUG": "0",
    }
    if shutil.which("wesley", path=environment["PATH"]) is not None:
        raise ValueError("isolated PATH unexpectedly contains Wesley")
    return environment


def install(
    cargo: str,
    source: Path,
    registry: Path,
    output: Path,
    environment: dict[str, str],
    name: str,
) -> subprocess.CompletedProcess[str]:
    command = [
        cargo,
        "install",
        "--debug",
        "--locked",
        "--offline",
        "--bin",
        "taskalisk",
        "--path",
        str(source),
        "--root",
        str(output / name),
        "--config",
        'source.crates-io.replace-with="packaged-inputs"',
        "--config",
        f"source.packaged-inputs.local-registry={json.dumps(str(registry))}",
    ]
    result = subprocess.run(
        command,
        cwd=output,
        env=environment,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    (output / f"{name}.log").write_text(result.stdout, encoding="utf-8")
    print(result.stdout, end="")
    return result


def verify(packages: Path, output: Path, cache: Path) -> None:
    if output.is_relative_to(ROOT) or any(
        (parent / "Cargo.toml").is_file() for parent in output.parents
    ):
        raise ValueError("consumer output must be outside the source checkout")
    check_sums(packages)
    output.mkdir(parents=True, exist_ok=False)
    registry = output / "registry"
    archive = prepare_registry(packages, registry, cache)
    # Bind both controls to transferred copies of exactly the same package.
    transferred = output / archive.name
    shutil.copyfile(archive, transferred)
    if digest(transferred.read_bytes()) != digest(archive.read_bytes()):
        raise ValueError("transferred Taskalisk archive checksum mismatch")
    source = unpack(transferred, output / "positive")
    environment = isolated_environment(output)
    cargo = shutil.which("cargo")
    if cargo is None:
        raise ValueError("cargo is required for source installation")
    result = install(cargo, source, registry, output, environment, "installed")
    if result.returncode != 0:
        raise ValueError("exact source package failed to install")
    binary = output / "installed/bin/taskalisk"
    catalog = subprocess.run(
        [str(binary), "capabilities", "--json"],
        cwd=output,
        env=environment,
        capture_output=True,
        text=True,
        check=True,
    )
    (output / "catalog.jsonl").write_text(catalog.stdout, encoding="utf-8")
    records = [json.loads(line) for line in catalog.stdout.splitlines()]
    capabilities = [
        record for record in records if record.get("event") == "capabilities"
    ]
    if len(capabilities) != 1 or not any(
        item["id"] == "plan.replay" and item["version"] == 1 and item["fixtures"]
        for item in capabilities[0]["capabilities"]
    ):
        raise ValueError(
            "source-installed catalog lacks the required behavioral vector"
        )
    replay = capabilities[0]["capabilities"]
    fixture = next(
        item for item in replay if item["id"] == "plan.replay" and item["version"] == 1
    )["fixtures"][0]
    bundle = output / "bundle.json"
    bundle.write_text(fixture["bundle_json"], encoding="utf-8")
    run = subprocess.run(
        [str(binary), "plan", "--offline", "--from-bundle", str(bundle)],
        cwd=output,
        env=environment,
        capture_output=True,
        text=True,
        check=True,
    )
    (output / "replay.jsonl").write_text(run.stdout, encoding="utf-8")
    frontier = [
        record["id"]
        for record in map(json.loads, run.stdout.splitlines())
        if record.get("event") == "frontier_node"
    ]
    # RFC 0021 TD02 declares the exact behavioral fixture for plan.replay@1.
    edges = [
        (record["from"], record["to"])
        for record in map(json.loads, run.stdout.splitlines())
        if record.get("event") == "edge"
    ]
    if edges != [("example/tasks#1", "example/tasks#2")]:
        raise ValueError(f"installed binary replay produced incorrect edges: {edges}")
    if frontier != ["example/tasks#1"]:
        raise ValueError(
            f"installed binary replay produced incorrect frontier: {frontier}"
        )
    check_index_refusals(cargo, transferred, source, registry, output, environment)


def check_index_refusals(
    cargo: str,
    archive: Path,
    source: Path,
    registry: Path,
    output: Path,
    environment: dict[str, str],
) -> None:
    pairs = json.loads((source / "contract-index.json").read_text(encoding="utf-8"))
    controls = [
        ("missing-index", None, "contract index contract-index.json:"),
        (
            "malformed-index",
            '{"duplicate": 1, "duplicate": 2}',
            "malformed contract index",
        ),
        (
            "duplicate-index",
            json.dumps([*pairs, pairs[0]]),
            "duplicate contract index input",
        ),
        (
            "unexpected-index",
            json.dumps([*pairs, ["../../escape\n", "0" * 64]]),
            "contract index input set does not match packaged files",
        ),
        (
            "omitted-input",
            json.dumps(pairs[1:]),
            "contract index input set does not match packaged files",
        ),
        (
            "mismatched-digest",
            json.dumps([[pairs[0][0], "0" * 64], *pairs[1:]]),
            "contract index digest mismatch",
        ),
    ]
    for name, replacement, diagnostic in controls:
        negative = unpack(archive, output / f"source-{name}")
        index = negative / "contract-index.json"
        if replacement is None:
            index.unlink()
        else:
            index.write_text(replacement, encoding="utf-8")
        refusal = install(cargo, negative, registry, output, environment, name)
        if refusal.returncode == 0 or diagnostic not in refusal.stdout:
            raise ValueError(
                f"{name} did not cause the expected build refusal: {diagnostic}"
            )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packages", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument(
        "--cache",
        type=Path,
        default=Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry",
    )
    args = parser.parse_args()
    verify(args.packages.resolve(), args.out.resolve(), args.cache.resolve())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
