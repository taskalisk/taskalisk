#!/usr/bin/env python3
"""Report development dependency origins using offline Cargo metadata and npm locks."""
import argparse
import json
import math
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import tempfile
from typing import Iterator, Optional
from urllib.parse import unquote, urlsplit


ROOT = Path(__file__).resolve().parents[1]
MAX_JSON_BYTES = 32 * 1024 * 1024
CARGO_PUBLIC = {
    "registry+https://github.com/rust-lang/crates.io-index",
    "registry+https://index.crates.io/",
    "sparse+https://index.crates.io/",
}
DEPENDENCY_TABLES = ("dependencies", "devDependencies", "optionalDependencies", "peerDependencies")
REJECTED = {"external-path", "non-public-registry", "git-source", "remote-source"}


class Report:
    """Collect source observations and identify incomplete checks."""

    def __init__(self, root: Path, platform: Optional[str]) -> None:
        self.root = root
        self.platform = platform
        self.entries: list[dict] = []
        self.incomplete: list[str] = []
        self.cargo_resolution = "incomplete"
        self.npm_projects: list[str] = []
        self.linked_packages: set[str] = set()
        self.without_lock: set[str] = set()

    def add(self, input_kind: str, name: str, source: tuple[str, str], **details: object) -> None:
        classification, location = source
        self.entries.append({"input": input_kind, "name": name, "classification": classification,
                             "location": location, **details})

    def path(self, path: Path) -> tuple[str, str]:
        try:
            real = path.resolve()
            if not real.is_relative_to(self.root):
                return "external-path", "<outside workspace>"
            if not real.exists():
                return "unverified", "<missing local path>"
        except (OSError, RuntimeError, ValueError):
            return "unverified", "<unresolvable local path>"
        return "workspace-path", real.relative_to(self.root).as_posix()

    def emit(self) -> int:
        self.entries.sort(key=lambda entry: json.dumps(entry, sort_keys=True))
        rejected = any(entry["classification"] in REJECTED for entry in self.entries)
        incomplete = bool(self.incomplete) or any(entry["classification"] == "unverified"
                                                  for entry in self.entries)
        status = 1 if rejected else 2 if incomplete else 0
        print(json.dumps({"report_version": 1, "cargo_resolution": self.cargo_resolution,
                          "cargo_platform": self.platform, "npm_projects": sorted(self.npm_projects),
                          "entries": self.entries, "incomplete": sorted(self.incomplete),
                          "status": status}, sort_keys=True))
        return status


def read_json(path: Path) -> dict:
    with path.open("rb") as stream:
        data = stream.read(MAX_JSON_BYTES + 1)
    return decode_json(data)


def decode_json(data: bytes) -> dict:
    if len(data) > MAX_JSON_BYTES:
        raise ValueError("JSON exceeds report input limit")
    value = json.loads(data, object_pairs_hook=unique_object, parse_constant=reject_constant,
                       parse_float=finite_float)
    if not isinstance(value, dict):
        raise ValueError("expected a JSON object")
    return value


def unique_object(pairs: list[tuple[str, object]]) -> dict:
    value = {}
    for key, item in pairs:
        if key in value:
            raise ValueError("duplicate JSON key")
        value[key] = item
    return value


def reject_constant(value: str) -> object:
    raise ValueError("non-finite JSON number")


def finite_float(value: str) -> float:
    result = float(value)
    if not math.isfinite(result):
        raise ValueError("non-finite JSON number")
    return result


def metadata(report: Report, options: list[str]) -> Optional[dict]:
    """Cargo owns manifest parsing and resolution, including inherited dependencies."""
    command = ["cargo", "metadata", "--locked", "--offline", "--all-features",
               "--format-version", "1", *options]
    label = " ".join(command)
    try:
        with tempfile.TemporaryFile() as output:
            completed = subprocess.run(command, cwd=report.root, stdout=output,
                                       stderr=subprocess.DEVNULL, timeout=120, check=False)
            if completed.returncode:
                report.incomplete.append(f"{label} exited {completed.returncode}; rerun for Cargo diagnostics")
                return None
            output.seek(0)
            data = decode_json(output.read(MAX_JSON_BYTES + 1))
        if Path(data["workspace_root"]).resolve() != report.root:
            report.incomplete.append(f"{label} selected a different workspace root")
            return None
        return data
    except (OSError, ValueError, KeyError, TypeError, RecursionError, subprocess.TimeoutExpired) as error:
        report.incomplete.append(f"{label} could not provide metadata ({type(error).__name__})")
        return None


def cargo_source(source: Optional[str]) -> tuple[str, str]:
    if source in CARGO_PUBLIC:
        return "public-registry", "crates.io"
    if source and source.startswith(("registry+", "sparse+")):
        return "non-public-registry", "<other registry>"
    if source and source.startswith("git+"):
        return "git-source", "<git reference>"
    return "unverified", "<unknown Cargo source>"


def cargo_local(report: Report, manifest: Path) -> tuple[str, str]:
    # A directory may itself be contained while its manifest is a link escape.
    manifest_source = report.path(manifest)
    if manifest_source[0] != "workspace-path":
        return manifest_source
    return report.path(manifest.parent)


def cargo_declarations(report: Report, data: dict) -> None:
    for package in data["packages"]:
        for dependency in package["dependencies"]:
            source = (cargo_local(report, Path(dependency["path"]) / "Cargo.toml") if dependency.get("path")
                      else cargo_source(dependency["source"]))
            report.add("cargo-declaration", dependency["name"], source, declared_by=package["name"],
                       kind=dependency["kind"] or "normal", target=dependency["target"],
                       requirement=dependency["req"], rename=dependency.get("rename"))


def cargo_resolved(report: Report, data: dict) -> None:
    packages = {package["id"]: package for package in data["packages"]}
    nodes = data["resolve"]["nodes"]
    sources = {}
    for node in nodes:
        package = packages[node["id"]]
        source = (cargo_local(report, Path(package["manifest_path"])) if package["source"] is None
                  else cargo_source(package["source"]))
        if package["source"] is None:
            for target in package["targets"]:
                report.add("cargo-local-target", target["name"],
                           report.path(Path(target["src_path"])), declared_by=package["name"],
                           kind=target["kind"])
        sources[package["id"]] = source
        report.add("cargo-resolved", package["name"], source, version=package["version"])
    for node in nodes:
        for dependency in node["deps"]:
            package = packages[dependency["pkg"]]
            for kind in dependency["dep_kinds"]:
                report.add("cargo-resolved-edge", package["name"], sources[package["id"]],
                           declared_by=packages[node["id"]]["name"], version=package["version"],
                           kind=kind["kind"] or "normal", target=kind["target"])


def check_cargo(report: Report) -> None:
    try:
        declared = metadata(report, ["--no-deps"])
        if declared is not None:
            cargo_declarations(report, declared)
        options = ["--filter-platform", report.platform] if report.platform else []
        resolved = metadata(report, options)
        if resolved is not None:
            cargo_resolved(report, resolved)
            report.cargo_resolution = "target" if report.platform else "all-targets"
    except (KeyError, AttributeError, TypeError, ValueError) as error:
        report.incomplete.append(f"unexpected Cargo metadata shape ({type(error).__name__})")


def npm_url(source: str) -> tuple[str, str]:
    parsed = urlsplit(source)
    if (parsed.scheme == "https" and parsed.netloc == "registry.npmjs.org"
            and parsed.path and not parsed.query and not parsed.fragment):
        return "public-registry", "registry.npmjs.org"
    if parsed.scheme.startswith("git") or source.startswith(("github:", "gitlab:", "bitbucket:")):
        return "git-source", "<git reference>"
    if parsed.scheme in ("http", "https"):
        return "remote-source", "<other remote source>"
    return "unverified", "<unknown npm source>"


def npm_local(report: Report, project: Path, source: str) -> tuple[str, str]:
    path = unquote(source.removeprefix("file:"))
    local = project / path
    classification = report.path(local)
    if classification[0] == "workspace-path" and local.is_dir():
        manifest = report.path(local / "package.json")
        if manifest[0] != "workspace-path":
            return manifest
    return classification


def npm_selector(report: Report, project: Path, source: str) -> tuple[str, str]:
    if source.startswith(("file:", "./", "../", "/")):
        return npm_local(report, project, source)
    # Registry selectors are declarations. Their actual origin is the locked tarball.
    if re.fullmatch(r"[0-9A-Za-z.*+~^<>=| -]+", source):
        return "registry-selector", "<resolve from lock>"
    if re.fullmatch(r"npm:(?:@[a-zA-Z0-9._-]+/)?[a-zA-Z0-9._-]+(?:@[0-9A-Za-z.*+~^<>=| -]+)?", source):
        return "registry-selector", "<alias; resolve from lock>"
    if re.fullmatch(r"[A-Za-z0-9._-]+/[A-Za-z0-9._-]+(?:#[^\s]+)?", source):
        return "git-source", "<git reference>"
    return npm_url(source)


def npm_declarations(report: Report, project: Path, record: dict, owner: str) -> None:
    for kind in DEPENDENCY_TABLES:
        for name, selector in record.get(kind, {}).items():
            if not re.fullmatch(r"(?:@[a-zA-Z0-9._-]+/)?[a-zA-Z0-9._-]+", name):
                report.incomplete.append(f"{owner}: invalid npm dependency name")
                continue
            report.add("npm-declaration", name, npm_selector(report, project, selector),
                       declared_by=owner, kind=kind)
    for field in ("overrides", "workspaces"):
        if record.get(field):
            report.incomplete.append(f"{owner}: npm {field} require additional resolution evidence")


def direct_requirements(manifest: dict) -> Iterator[tuple[str, str]]:
    """Yield npm declarations that need a corresponding locked source."""
    for kind in DEPENDENCY_TABLES:
        for name in manifest.get(kind, {}):
            if not re.fullmatch(r"(?:@[a-zA-Z0-9._-]+/)?[a-zA-Z0-9._-]+", name):
                continue  # npm_declarations records the invalid name.
            if kind == "peerDependencies" and manifest.get("peerDependenciesMeta", {}).get(name, {}).get("optional"):
                continue
            yield kind, name


def npm_root_coverage(report: Report, owner: str, manifest: dict, packages: dict) -> None:
    for kind in DEPENDENCY_TABLES:
        if manifest.get(kind, {}) != packages[""].get(kind, {}):
            report.incomplete.append(f"{owner}: package.json and the selected lock disagree on {kind}")
    for kind, name in direct_requirements(manifest):
        if f"node_modules/{name}" not in packages:
            report.incomplete.append(f"{owner}: no locked package for {kind}.{name}")


def npm_locked_source(report: Report, project: Path, key: str, record: dict,
                      packages: dict) -> tuple[str, str]:
    if record.get("link"):
        return npm_local(report, project, record["resolved"])
    if record.get("resolved"):
        source = record["resolved"]
        if source.startswith(("file:", "./", "../", "/")):
            return npm_local(report, project, source)
        return npm_url(source)
    if record.get("inBundle"):
        parent = key.rsplit("/node_modules/", 1)[0]
        # A bundled entry takes its source from the nearest locked parent tarball.
        while parent in packages and "/node_modules/" in parent and packages[parent].get("inBundle"):
            parent = parent.rsplit("/node_modules/", 1)[0]
        if parent in packages and packages[parent].get("resolved"):
            classification, location = npm_url(packages[parent]["resolved"])
            if classification == "public-registry":
                return "bundled", f"{location} ({parent})"
        return "unverified", "<unverified bundle origin>"
    if "node_modules" not in PurePosixPath(key).parts:
        return npm_local(report, project, key)
    return "unverified", "<missing locked source>"


def npm_lock(project: Path) -> Optional[Path]:
    """Select the effective lock before checking containment or opening files."""
    for name in ("npm-shrinkwrap.json", "package-lock.json"):
        path = project / name
        try:
            path.lstat()
        except FileNotFoundError:
            continue
        return path
    return None


def npm_project_file(report: Report, path: Path, owner: str) -> bool:
    source = report.path(path)
    if source[0] == "workspace-path":
        return True
    report.add("npm-project-file", f"{owner}/{path.name}", source)
    report.incomplete.append(f"{owner}: skipped inspection of {path.name}")
    return False


def linked_package(report: Report, project: Path, key: str, record: dict,
                   packages: dict, source: tuple[str, str]) -> None:
    """Only a local link with a matching lock record can cover a child manifest."""
    if not record.get("link") or source[0] != "workspace-path":
        return
    target = record["resolved"]
    if target not in packages or not target or target == key:
        report.incomplete.append("npm link has no matching package record")
        return
    child = report.root / source[1]
    if not npm_project_file(report, child / "package.json", source[1]):
        return
    manifest = read_json(child / "package.json")
    locked = packages[target]
    for kind in DEPENDENCY_TABLES:
        if manifest.get(kind, {}) != locked.get(kind, {}):
            report.incomplete.append(f"{source[1]}: linked package disagrees on {kind}")
            return
    # Dependency tables describe selectors, not sources. A parent lock can
    # supply a child's direct packages only at locations the child can reach.
    # The lock walk classifies those records even without an installed tree.
    prefixes = []
    directory = child
    while directory.is_relative_to(report.root):
        # npm's virtual tree follows package parents. A bare directory above
        # the lock root cannot supply a dependency, even if the key exists.
        relative = Path(os.path.relpath(directory, project))
        location = "" if directory == project else relative.as_posix()
        if location in packages and not packages[location].get("link"):
            prefixes.append(relative / "node_modules")
        if directory == report.root:
            break
        directory = directory.parent
    for _, name in direct_requirements(manifest):
        if not any((prefix / name).as_posix() in packages for prefix in prefixes):
            # Only a selected child without its own lock needs this exemption.
            return
    report.linked_packages.add(source[1])


def check_npm(report: Report, relative: str) -> None:
    project = report.root / relative
    source = report.path(project)
    if source[0] != "workspace-path":
        report.add("npm-project", "<requested project>", source)
        report.incomplete.append("skipped inspection of an inaccessible npm project")
        return
    owner = source[1]
    if not npm_project_file(report, project / "package.json", owner):
        return
    try:
        manifest = read_json(project / "package.json")
        # A declared source remains evidence even if its lock cannot be read.
        npm_declarations(report, project, manifest, owner)
        lock_path = npm_lock(project)
        if lock_path is None:
            # Discover all lock roots first. A sibling can be listed in either order.
            report.without_lock.add(owner)
            return
        if not npm_project_file(report, lock_path, owner):
            return
        report.npm_projects.append(owner)
        lock = read_json(lock_path)
        if lock["lockfileVersion"] != 3:
            raise ValueError("package-lock must be version 3")
        packages = lock["packages"]
        npm_root_coverage(report, owner, manifest, packages)
        for key, record in packages.items():
            if not key:
                continue
            if PurePosixPath(key).is_absolute():
                report.add("npm-locked", "<invalid key>", ("external-path", "<invalid lock package path>"),
                           project=owner)
                continue
            if any(character in key for character in (":", "\\", "\x00")):
                report.incomplete.append(f"{owner}: invalid npm lock package key")
                continue
            parts = PurePosixPath(key).parts
            if ".." in parts:
                if "node_modules" in parts and ".." in parts[parts.index("node_modules"):]:
                    report.incomplete.append(f"{owner}: invalid parent reference inside npm package key")
                    continue
                # npm uses ../name for legitimate local siblings outside a lock root.
                # A nested lock entry describes a destination. Its package need
                # not be installed. Check the physical sibling before node_modules.
                sibling = key.split("/node_modules/", 1)[0]
                location = report.path(project / sibling)
                if location[0] != "workspace-path":
                    report.add("npm-locked", key, location, project=owner)
                    continue
            source = npm_locked_source(report, project, key, record, packages)
            linked_package(report, report.root / owner, key, record, packages, source)
            version = record.get("version")
            if not isinstance(version, str) or not re.fullmatch(r"[0-9A-Za-z.+-]+", version):
                version = None
            report.add("npm-locked", key, source, project=owner, version=version)
            # Lock declarations describe transitive selectors. Local file selectors need
            # the declaring package's own directory, even when it is not at the lock root.
            npm_declarations(report, project / key, record, f"{owner}/{key}")
    except (OSError, ValueError, KeyError, TypeError, AttributeError, RecursionError) as error:
        report.incomplete.append(f"{owner}: npm manifest/lock inspection failed ({type(error).__name__})")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--filter-platform", help="limit resolved Cargo graph to one target triple")
    parser.add_argument("--npm-project", action="append", default=[], help="lock root relative to workspace")
    args = parser.parse_args()
    report = Report(args.root.resolve(), args.filter_platform)
    check_cargo(report)
    for relative in args.npm_project:
        check_npm(report, relative)
    for project in sorted(report.without_lock - report.linked_packages):
        report.incomplete.append(f"{project}: missing npm lock and no parent lock coverage")
    return report.emit()


if __name__ == "__main__":
    raise SystemExit(main())
