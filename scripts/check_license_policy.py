#!/usr/bin/env python3
"""Compare proposed registry and vendor license policy for development evidence."""
import argparse
from dataclasses import asdict, dataclass
import hashlib
import json
from pathlib import Path
import re
from typing import Optional


POLICY_DIR = Path(__file__).resolve().parent / "policy"
MAX_POLICY_BYTES = 16 * 1024
MAX_EXPRESSION_CHARS = 4096
MAX_TOKENS = 128
MAX_ALTERNATIVES = 128
IDENTIFIER = re.compile(r"[A-Za-z0-9]+(?:[.-][A-Za-z0-9]+)*")
TOKEN = re.compile(r"[A-Za-z0-9]+(?:[.-][A-Za-z0-9]+)*|[()]")
# Recognized, non-approved SPDX identifiers from the locked graph and GPL control.
# Other identifiers and SPDX features remain unestablished pending review.
KNOWN_UNAPPROVED = frozenset({
    "BSL-1.0", "CDLA-Permissive-2.0", "GPL-3.0-only", "LGPL-2.1-or-later",
    "Unicode-3.0", "Unlicense",
})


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


class ExpressionError(ValueError):
    """An unsupported or excessively complex expression."""


def read_bounded(path: Path) -> bytes:
    with path.open("rb") as stream:
        data = stream.read(MAX_POLICY_BYTES + 1)
    if len(data) > MAX_POLICY_BYTES:
        raise ValueError("policy-input-limit")
    return data


def unique_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate-policy-key")
        result[key] = value
    return result


def reject_constant(value: str) -> object:
    raise ValueError("invalid-policy-number")


def decode_policy(data: bytes) -> Policy:
    value = json.loads(data, object_pairs_hook=unique_object, parse_constant=reject_constant)
    if not isinstance(value, dict) or set(value) != {"allowed", "cargo_deny_version"}:
        raise ValueError("invalid-policy-fields")
    allowed = value["allowed"]
    if not isinstance(allowed, list) or not allowed or not all(
        isinstance(identifier, str) and IDENTIFIER.fullmatch(identifier)
        and identifier not in {"AND", "OR", "WITH", "NONE", "NOASSERTION"}
        and not identifier.startswith("LicenseRef-") for identifier in allowed
    ):
        raise ValueError("invalid-policy-identifiers")
    if len(allowed) != len(set(allowed)):
        raise ValueError("duplicate-policy-identifier")
    version = value["cargo_deny_version"]
    if not isinstance(version, str) or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("invalid-cargo-deny-version")
    return Policy(frozenset(allowed), version)


def read_policy(path: Path) -> Policy:
    return decode_policy(read_bounded(path))


def registry_config(policy: Policy) -> str:
    """Generate the complete scoped cargo-deny licenses config from the policy."""
    entries = "".join(f"    {json.dumps(identifier)},\n" for identifier in sorted(policy.allowed))
    return f"[licenses]\nallow = [\n{entries}]\n"


def compare_registry_config(policy: Policy, registry_document: str) -> str:
    # Compare the complete generated representation. Extra exceptions and other
    # settings can change its effective meaning without changing the allow list.
    return "equivalent" if registry_document == registry_config(policy) else "drift"


def tokenize(expression: str) -> list[str]:
    if len(expression) > MAX_EXPRESSION_CHARS:
        raise ExpressionError("expression-limit")
    tokens = []
    end = 0
    for match in TOKEN.finditer(expression):
        if expression[end:match.start()].strip():
            raise ExpressionError("unsupported-expression")
        token = match.group()
        if token in {"AND", "OR"} and (
            match.start() == 0 or expression[match.start() - 1] not in " \t"
            or match.end() == len(expression) or expression[match.end()] not in " \t"
        ):
            raise ExpressionError("unsupported-expression")
        tokens.append(token)
        end = match.end()
        if len(tokens) > MAX_TOKENS:
            raise ExpressionError("expression-limit")
    if expression[end:].strip() or not tokens or "WITH" in tokens:
        raise ExpressionError("unsupported-expression")
    return tokens


Branch = frozenset[str]
Alternatives = set[Branch]


def combine(left: Alternatives, right: Alternatives) -> Alternatives:
    if len(left) * len(right) > MAX_ALTERNATIVES:
        raise ExpressionError("expression-limit")
    return {a | b for a in left for b in right}


class Expression:
    """Parse a bounded plain-SPDX subset, representing complete AND obligations."""

    def __init__(self, expression: str, known: frozenset[str]) -> None:
        self.tokens = tokenize(expression)
        self.known = known
        self.index = 0
        self.has_or = False

    def peek(self) -> Optional[str]:
        return self.tokens[self.index] if self.index < len(self.tokens) else None

    def consume(self, token: str) -> bool:
        if self.peek() != token:
            return False
        self.index += 1
        return True

    def atom(self) -> Alternatives:
        if self.consume("("):
            result = self.disjunction()
            if not self.consume(")"):
                raise ExpressionError("unsupported-expression")
            return result
        token = self.peek()
        if token is None or token in {"AND", "OR", ")"}:
            raise ExpressionError("unsupported-expression")
        if token not in self.known:
            raise ExpressionError("unsupported-identifier")
        self.index += 1
        return {frozenset({token})}

    def conjunction(self) -> Alternatives:
        result = self.atom()
        while self.consume("AND"):
            result = combine(result, self.atom())
        return result

    def disjunction(self) -> Alternatives:
        result = self.conjunction()
        while self.consume("OR"):
            self.has_or = True
            result |= self.conjunction()
            if len(result) > MAX_ALTERNATIVES:
                raise ExpressionError("expression-limit")
        return result

    def parse(self) -> Alternatives:
        result = self.disjunction()
        if self.peek() is not None:
            raise ExpressionError("unsupported-expression")
        return result


def assess(policy: Policy, expression: str,
           selected: Optional[frozenset[str]] = None) -> Assessment:
    """Project registry eligibility and assess a vendor's explicit alternative."""
    try:
        parsed = Expression(expression, policy.allowed | KNOWN_UNAPPROVED)
        branches = parsed.parse()
    except ExpressionError as error:
        return Assessment("unestablished", "unestablished", str(error))
    registry = "accepted" if any(branch <= policy.allowed for branch in branches) else "rejected"
    if selected is None:
        if parsed.has_or:
            return Assessment(registry, "unestablished", "selection-required")
        selected = next(iter(branches))
    if selected not in branches:
        return Assessment(registry, "unestablished", "invalid-selection")
    chosen = tuple(sorted(selected))
    if selected <= policy.allowed:
        return Assessment(registry, "accepted", "accepted", chosen)
    return Assessment(registry, "rejected", "disallowed-license", chosen)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--policy", type=Path, default=POLICY_DIR / "tp03-licenses.json")
    parser.add_argument("--registry-config", type=Path, default=POLICY_DIR / "tp03-cargo-deny.toml")
    parser.add_argument("--expression", help="Candidate vendor SPDX expression to assess")
    parser.add_argument("--select", action="append", help="Selected license ID (repeat for AND)")
    options = parser.parse_args()
    try:
        policy_data = read_bounded(options.policy)
        registry_data = read_bounded(options.registry_config)
        policy = decode_policy(policy_data)
        comparison = compare_registry_config(policy, registry_data.decode("utf-8"))
    except (OSError, UnicodeError, ValueError, RecursionError):
        print(json.dumps({"report_version": 1, "status": 2, "reason": "invalid-policy-input"}))
        return 2
    status = 0 if comparison == "equivalent" else 1
    report = {
        "report_version": 1, "policy_sha256": hashlib.sha256(policy_data).hexdigest(),
        "registry_config_sha256": hashlib.sha256(registry_data).hexdigest(),
        "allowed": sorted(policy.allowed), "cargo_deny_version": policy.cargo_deny_version,
        "comparison": comparison,
    }
    if options.expression is not None:
        selected = None if options.select is None else frozenset(options.select)
        assessment = assess(policy, options.expression, selected)
        report["expression"] = options.expression
        report["requested_selection"] = None if selected is None else sorted(selected)
        report["assessment"] = asdict(assessment)
        if assessment.vendor == "rejected":
            status = 1
        elif assessment.vendor == "unestablished" and status == 0:
            status = 2
    elif options.select is not None:
        report["reason"] = "selection-without-expression"
        status = 2
    report["status"] = status
    print(json.dumps(report, sort_keys=True))
    return status


if __name__ == "__main__":
    raise SystemExit(main())
