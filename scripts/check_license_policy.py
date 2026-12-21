#!/usr/bin/env python3
"""Compare proposed registry and vendor license policy for development evidence."""
from dataclasses import dataclass
from pathlib import Path
from typing import Optional


@dataclass(frozen=True)
class Policy:
    allowed: frozenset[str]
    cargo_deny_version: str


@dataclass(frozen=True)
class Assessment:
    registry: str
    vendor: str
    reason: str
    selected: tuple[str, ...] = ()


def read_policy(path: Path) -> Policy:
    raise ValueError("TP03 policy reader is not implemented")


def compare_registry_config(policy: Policy, registry_config: str) -> str:
    return "not-implemented"


def assess(policy: Policy, expression: str,
           selected: Optional[frozenset[str]] = None) -> Assessment:
    return Assessment("unestablished", "unestablished", "not-implemented")


if __name__ == "__main__":
    import json
    print(json.dumps({"status": "unestablished", "reason": "TP03 not implemented"}))
    raise SystemExit(2)
