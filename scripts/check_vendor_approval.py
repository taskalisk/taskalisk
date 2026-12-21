"""Observe RFC 0022 vendor reviews against an independently supplied snapshot.

Development evidence only. No candidate file supplies reviewer identities,
authority, review decisions or the current revision.
"""

from __future__ import annotations

import hashlib
import re
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path

from scripts.check_license_policy import MAX_POLICY_BYTES, assess, decode_policy
from scripts.check_vendor_inventory import (
    InventoryIssue,
    inspect_inventory,
    manifest_entries,
)


@dataclass(frozen=True)
class Review:
    """Latest protected decision for one reference with the exact reviewed inputs."""

    reference: str
    reviewer: int
    head: str
    decision: str
    entry: tuple[tuple[str, str], ...]
    policy_digest: str
    selected: frozenset[str]


@dataclass(frozen=True)
class ProtectedState:
    """A trusted source supplies the verified base, head and current owner IDs.

    Owners must cover the affected vendor and policy paths for this change.
    IDs are stable positive account numbers, never display names.
    """

    head: str
    merge_base: str | None
    author: int
    owners: frozenset[int]
    reviews: tuple[Review, ...]


@dataclass(frozen=True)
class Observation:
    path: str
    reason: str
    tree_digest: str | None = None
    policy_digest: str | None = None
    reviewer: int | None = None


def _complete(state: ProtectedState) -> bool:
    revision = r"(?:[a-f0-9]{40}|[a-f0-9]{64})"
    return (
        type(state.author) is int
        and state.author > 0
        and all(type(owner) is int and owner > 0 for owner in state.owners)
        and re.fullmatch(revision, state.head) is not None
        and state.merge_base is not None
        and re.fullmatch(revision, state.merge_base) is not None
        and len(state.head) == len(state.merge_base)
    )


def _decision(
    state: ProtectedState,
    review: Review,
    entry: dict[str, str],
    policy_digest: str,
    selected: frozenset[str],
) -> str:
    if (
        type(review.reviewer) is not int
        or review.reviewer == state.author
        or review.reviewer not in state.owners
    ):
        return "unauthorized-reviewer"
    if review.decision != "APPROVED":
        return "inactive-review"
    if review.head != state.head:
        return "stale-review"
    if (
        review.entry != tuple(sorted(entry.items()))
        or review.policy_digest != policy_digest
        or review.selected != selected
    ):
        return "subject-changed"
    return "approved"


def _observe_entry(
    entry: dict[str, str],
    policy_digest: str,
    selected: frozenset[str],
    state: ProtectedState,
) -> Observation:
    # A reference is an opaque lookup key, never a path or a URL to follow.
    matches = [r for r in state.reviews if r.reference == entry["approval_ref"]]
    if len(matches) != 1:
        reason = "missing-review" if not matches else "ambiguous-review"
        return Observation(entry["path"], reason, entry["tree_digest"], policy_digest)
    review = matches[0]
    reason = _decision(state, review, entry, policy_digest, selected)
    return Observation(
        entry["path"], reason, entry["tree_digest"], policy_digest, review.reviewer
    )


def observe_approvals(
    repository: Path,
    manifest: object,
    policy_bytes: bytes,
    state: ProtectedState | None,
    *,
    selections: Mapping[str, frozenset[str]],
) -> tuple[Observation, ...]:
    """Check a decoded manifest on a stable checkout, with choices keyed by name.

    A repository-level failure at "." prevents any positive observations.
    Only an exact, current review of a TP04-verified entry with an accepted
    TP03 license selection can yield an approved observation.
    """
    issues: list[InventoryIssue] = []
    entries = manifest_entries(manifest, issues)
    if issues or not entries:
        return (Observation(".", "invalid-inventory"),)
    # Keep the same candidate values through the filesystem check and comparison.
    snapshot = [entries[path].copy() for path in sorted(entries)]
    inventory = inspect_inventory(
        repository, {"schema_version": 1, "dependencies": snapshot}
    )
    if not inventory.ok:
        return (Observation(".", "invalid-inventory"),)
    if state is None or not _complete(state):
        return (Observation(".", "incomplete-review"),)
    if len(policy_bytes) > MAX_POLICY_BYTES:
        return (Observation(".", "invalid-policy"),)
    try:
        policy = decode_policy(policy_bytes)
    except (ValueError, RecursionError):
        return (Observation(".", "invalid-policy"),)
    digest = hashlib.sha256(policy_bytes).hexdigest()
    observations: list[Observation] = []
    for entry in snapshot:
        choice = assess(policy, entry["license"], selections.get(entry["name"]))
        if choice.vendor != "accepted":
            observations.append(
                Observation(
                    entry["path"],
                    "license-" + choice.vendor,
                    entry["tree_digest"],
                    digest,
                )
            )
            continue
        observations.append(
            _observe_entry(entry, digest, frozenset(choice.selected), state)
        )
    return tuple(observations)
