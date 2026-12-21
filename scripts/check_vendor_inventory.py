"""Development-only evidence for the proposed RFC 0022 vendor inventory contract."""
from dataclasses import dataclass
from pathlib import Path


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


def tree_identity(root: Path) -> TreeIdentity:
    """Compute a v1 identity of all regular files in a stable tree."""
    raise InventoryError("verification-unavailable", root.name)


def inspect_inventory(repository: Path, manifest: object) -> InventoryReport:
    """Evaluate coverage against a decoded v1 manifest and observe all vendor roots."""
    return InventoryReport((), (InventoryIssue("verification-unavailable", "."),))
