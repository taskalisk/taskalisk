"""Development-only evidence for the proposed RFC 0022 vendor inventory contract.

The caller supplies a decoded v1 manifest. A successful report establishes
structural coverage and tree identity. License selection, upstream provenance
and approval authority require separate evidence.
"""
from dataclasses import dataclass
import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
import tempfile
from typing import Optional, Protocol
from urllib.parse import urlsplit


ENTRY_KEYS = {
    "name", "path", "source_url", "pinned_rev", "license", "license_file",
    "reason", "justification", "tree_digest", "approval_ref",
}
REASONS = {
    "UNPUBLISHED_UPSTREAM", "INTERNAL_FORK_PATCH", "AIRGAPPED_SKILL_HELPER",
    "BUILD_TOOL_UNAVAILABLE",
}
DEVICES = {"CON", "PRN", "AUX", "NUL"} | {
    f"{prefix}{number}" for prefix in ("COM", "LPT") for number in range(1, 10)
}
BLOCK_BYTES = 64 * 1024
MAX_INDEX_BYTES = 8 * 1024 * 1024


class InventoryError(ValueError):
    """A tree cannot be verified."""

    def __init__(self, code: str, path: str) -> None:
        self.code = code
        self.path = path
        super().__init__(f"{code}: {path}")


@dataclass(frozen=True)
class TreeIdentity:
    digest: str
    files: tuple[str, ...]


@dataclass(frozen=True)
class TreeObservation:
    path: str
    identity: TreeIdentity


@dataclass(frozen=True)
class InventoryIssue:
    code: str
    path: str


@dataclass(frozen=True)
class InventoryReport:
    trees: tuple[TreeObservation, ...]
    issues: tuple[InventoryIssue, ...]

    @property
    def ok(self) -> bool:
        return not self.issues


@dataclass(frozen=True)
class FileStamp:
    mode: int
    device: int
    inode: int
    links: int
    size: int
    modified_ns: int
    changed_ns: int

    @classmethod
    def from_stat(cls, info: os.stat_result) -> "FileStamp":
        return cls(info.st_mode, info.st_dev, info.st_ino, info.st_nlink,
                   info.st_size, info.st_mtime_ns, info.st_ctime_ns)


def portable_component(component: str) -> bool:
    return (
        re.fullmatch(r"[A-Za-z0-9._-]+", component) is not None
        and component not in (".", "..")
        and not component.endswith(".")
        and component.split(".", 1)[0].upper() not in DEVICES
    )


def relative_file(path: str) -> bool:
    return all(portable_component(component) for component in path.split("/"))


def validate_file(stamp: FileStamp, name: str) -> None:
    if not stat.S_ISREG(stamp.mode) or stamp.links != 1:
        raise InventoryError("unsupported-file-type", name)
    if stamp.mode & 0o111:
        raise InventoryError("executable-file", name)


def snapshot(root: Path) -> dict[str, FileStamp]:
    """Capture directory and file identity without traversing links."""
    observed: dict[str, FileStamp] = {}
    pending = [root]
    while pending:
        directory = pending.pop()
        relative = directory.relative_to(root).as_posix()
        stamp = FileStamp.from_stat(directory.lstat())
        if not stat.S_ISDIR(stamp.mode):
            raise InventoryError("unsupported-file-type", relative)
        observed[relative] = stamp
        siblings: set[str] = set()
        for child in directory.iterdir():
            name = child.relative_to(root).as_posix()
            if not portable_component(child.name):
                raise InventoryError("nonportable-path", name)
            folded = child.name.lower()
            if folded in siblings:
                raise InventoryError("case-collision", name)
            siblings.add(folded)
            child_stamp = FileStamp.from_stat(child.lstat())
            if stat.S_ISDIR(child_stamp.mode):
                pending.append(child)
            else:
                validate_file(child_stamp, name)
                observed[name] = child_stamp
    return observed


class DigestWriter(Protocol):
    def update(self, data: bytes) -> None:
        ...


def hash_file(digest: DigestWriter, root: Path, name: str, stamp: FileStamp) -> None:
    path = root / name
    path_bytes = name.encode("ascii")
    digest.update(len(path_bytes).to_bytes(8, "big"))
    digest.update(path_bytes)
    digest.update(stamp.size.to_bytes(8, "big"))
    flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0)
    flags |= getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        if FileStamp.from_stat(os.fstat(stream.fileno())) != stamp:
            raise InventoryError("unstable-tree", name)
        remaining = stamp.size
        while remaining:
            block = stream.read(min(remaining, BLOCK_BYTES))
            if not block:
                raise InventoryError("unstable-tree", name)
            digest.update(block)
            remaining -= len(block)
        if stream.read(1) or FileStamp.from_stat(os.fstat(stream.fileno())) != stamp:
            raise InventoryError("unstable-tree", name)


def tree_identity(root: Path) -> TreeIdentity:
    """Compute a v1 identity of all regular files in a stable tree."""
    try:
        before = snapshot(root)
        files = tuple(sorted(name for name, stamp in before.items() if stat.S_ISREG(stamp.mode)))
        digest = hashlib.sha256(b"vendor-tree-v1\x00")
        for name in files:
            hash_file(digest, root, name, before[name])
        if snapshot(root) != before:
            raise InventoryError("unstable-tree", ".")
    except OSError as error:
        raise InventoryError("unreadable-tree", ".") from error
    return TreeIdentity(digest.hexdigest(), files)


def validate_entry(entry: object) -> Optional[dict[str, str]]:
    if not isinstance(entry, dict) or set(entry) != ENTRY_KEYS:
        return None
    if not all(isinstance(value, str) and value.strip() for value in entry.values()):
        return None
    name = entry["name"]
    if not re.fullmatch(r"[a-z0-9]+(?:[-_][a-z0-9]+)*", name) or not portable_component(name):
        return None
    if entry["path"] != f"vendor/{name}" or not relative_file(entry["license_file"]):
        return None
    if not re.fullmatch(r"[0-9a-f]{64}", entry["tree_digest"]):
        return None
    if not re.fullmatch(r"(?:[0-9a-f]{40}|[0-9a-f]{64})", entry["pinned_rev"]):
        return None
    try:
        source = urlsplit(entry["source_url"])
    except ValueError:
        return None
    if not source.scheme or not source.netloc or entry["reason"] not in REASONS:
        return None
    return entry


def manifest_entries(manifest: object, issues: list[InventoryIssue]) -> dict[str, dict[str, str]]:
    if manifest is None:
        issues.append(InventoryIssue("missing-manifest", "."))
        return {}
    if (not isinstance(manifest, dict) or set(manifest) != {"schema_version", "dependencies"}
            or type(manifest["schema_version"]) is not int or manifest["schema_version"] != 1
            or not isinstance(manifest["dependencies"], list)):
        issues.append(InventoryIssue("invalid-manifest", "."))
        return {}
    entries: dict[str, dict[str, str]] = {}
    for raw in manifest["dependencies"]:
        path = raw.get("path") if isinstance(raw, dict) else None
        label = path if isinstance(path, str) else "<entry>"
        entry = validate_entry(raw)
        if entry is None:
            issues.append(InventoryIssue("invalid-entry", label))
        elif label in entries:
            issues.append(InventoryIssue("duplicate-entry", label))
        else:
            entries[label] = entry
    return entries


def vendor_trees(repository: Path, issues: list[InventoryIssue]) -> list[Path]:
    """Find package roots under every physical vendor directory, excluding Git metadata."""
    trees: list[Path] = []
    pending = [repository]
    while pending:
        directory = pending.pop()
        is_vendor_root = directory != repository and directory.name == "vendor"
        try:
            for child in directory.iterdir():
                if child.name == ".git" and not is_vendor_root:
                    continue
                relative = child.relative_to(repository).as_posix()
                is_directory = stat.S_ISDIR(child.lstat().st_mode)
                if is_vendor_root:
                    if is_directory:
                        trees.append(child)
                    else:
                        issues.append(InventoryIssue("unexpected-vendor-entry", relative))
                elif child.name == "vendor" and not is_directory:
                    issues.append(InventoryIssue("unexpected-vendor-root", relative))
                if is_directory:
                    pending.append(child)
        except OSError:
            issues.append(InventoryIssue("unreadable-directory", directory.relative_to(repository).as_posix()))
    return sorted(trees)


def git_environment() -> dict[str, str]:
    """Keep caller and hook settings from selecting another index or changing pathspecs."""
    environment = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    environment.update(
        GIT_CONFIG_NOSYSTEM="1",
        GIT_CONFIG_GLOBAL=os.devnull,
        GIT_TERMINAL_PROMPT="0",
        LC_ALL="C",
    )
    return environment


def check_tracked_files(repository: Path, observed_files: set[str], issues: list[InventoryIssue]) -> None:
    """Require indexed vendor files in tree observations and check their modes."""
    if not (repository / ".git").exists():
        return
    try:
        with tempfile.TemporaryFile() as stream:
            subprocess.run(
                ["git", "-C", str(repository), "ls-files", "--stage", "-z", "--",
                 "vendor", ":(glob)**/vendor/**"],
                env=git_environment(), stdin=subprocess.DEVNULL,
                stdout=stream, stderr=subprocess.DEVNULL, timeout=10, check=True,
            )
            stream.seek(0)
            data = stream.read(MAX_INDEX_BYTES + 1)
        if len(data) > MAX_INDEX_BYTES or data and not data.endswith(b"\x00"):
            raise ValueError("incomplete vendor index")
        for record in data.split(b"\x00")[:-1]:
            header, path = record.split(b"\t", 1)
            mode, _, stage = header.split(b" ")
            relative = os.fsdecode(path)
            if mode == b"100755":
                issues.append(InventoryIssue("tracked-executable-file", relative))
            elif mode != b"100644" or stage != b"0":
                issues.append(InventoryIssue("unsupported-index-entry", relative))
            elif relative not in observed_files:
                issues.append(InventoryIssue("missing-tracked-file", relative))
    except (OSError, ValueError, subprocess.SubprocessError):
        issues.append(InventoryIssue("index-unavailable", "."))


def observe_tree(repository: Path, root: Path, entry: Optional[dict[str, str]],
                 issues: list[InventoryIssue]) -> Optional[TreeObservation]:
    path = root.relative_to(repository).as_posix()
    if entry is None:
        issues.append(InventoryIssue("unlisted-tree", path))
    try:
        identity = tree_identity(root)
    except InventoryError as error:
        location = path if error.path == "." else f"{path}/{error.path}"
        issues.append(InventoryIssue(error.code, location))
        return None
    if entry is not None:
        if entry["license_file"] not in identity.files:
            issues.append(InventoryIssue("missing-license", f"{path}/{entry['license_file']}"))
        if entry["tree_digest"] != identity.digest:
            issues.append(InventoryIssue("digest-mismatch", path))
    return TreeObservation(path, identity)


def inspect_inventory(repository: Path, manifest: object) -> InventoryReport:
    """Evaluate coverage against a decoded v1 manifest and observe all vendor roots."""
    issues: list[InventoryIssue] = []
    entries = manifest_entries(manifest, issues)
    roots = vendor_trees(repository, issues)
    trees = []
    observed_paths: set[str] = set()
    observed_files: set[str] = set()
    for root in roots:
        path = root.relative_to(repository).as_posix()
        observed_paths.add(path)
        observation = observe_tree(repository, root, entries.get(path), issues)
        if observation is not None:
            trees.append(observation)
            observed_files.update(f"{path}/{name}" for name in observation.identity.files)
    check_tracked_files(repository, observed_files, issues)
    for missing in entries.keys() - observed_paths:
        issues.append(InventoryIssue("missing-tree", missing))
    return InventoryReport(tuple(trees), tuple(sorted(issues, key=lambda issue: (issue.path, issue.code))))
