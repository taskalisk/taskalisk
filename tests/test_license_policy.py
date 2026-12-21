"""TP03: exercise the proposed policy and SPDX expression assessment."""
from pathlib import Path
import unittest

from scripts.check_license_policy import Assessment, Policy, assess, compare_registry_config, read_policy


ROOT = Path(__file__).resolve().parents[1]
POLICY_FILE = ROOT / "scripts/policy/tp03-licenses.json"
REGISTRY_FILE = ROOT / "scripts/policy/tp03-cargo-deny.toml"
# RFC-0022, Manifest v1: this is the entire proposed allowed set.
EXPECTED_POLICY = Policy(frozenset({
    "MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "CC0-1.0",
}), "0.22.3")


@unittest.skip("TP03 red checkpoint: implementation follows")
class LicensePolicy(unittest.TestCase):
    def test_proposed_policy_matches_rfc(self) -> None:
        self.assertEqual(read_policy(POLICY_FILE), EXPECTED_POLICY)

    def test_registry_representation_matches_vendor_policy(self) -> None:
        config = REGISTRY_FILE.read_text(encoding="utf-8")
        self.assertEqual(compare_registry_config(EXPECTED_POLICY, config), "equivalent")

    def test_registry_representation_refuses_one_divergent_identifier(self) -> None:
        config = REGISTRY_FILE.read_text(encoding="utf-8")
        drift = config.replace('    "MIT",', '    "GPL-3.0-only",')
        self.assertNotEqual(drift, config)
        self.assertEqual(compare_registry_config(EXPECTED_POLICY, drift), "drift")

    def test_registry_representation_refuses_exception_override(self) -> None:
        config = REGISTRY_FILE.read_text(encoding="utf-8")
        override = config + '\n[[licenses.exceptions]]\nname = "example"\nallow = ["GPL-3.0-only"]\n'
        self.assertEqual(compare_registry_config(EXPECTED_POLICY, override), "drift")

    def test_every_proposed_identifier_is_accepted(self) -> None:
        for identifier in sorted(EXPECTED_POLICY.allowed):
            with self.subTest(identifier=identifier):
                self.assertEqual(assess(EXPECTED_POLICY, identifier),
                                 Assessment("accepted", "accepted", "accepted", (identifier,)))

    def test_disallowed_identifier_is_rejected(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "Unicode-3.0"),
                         Assessment("rejected", "rejected", "disallowed-license", ("Unicode-3.0",)))

    def test_or_requires_recorded_vendor_selection(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "MIT OR Apache-2.0"),
                         Assessment("accepted", "unestablished", "selection-required"))

    def test_or_can_select_allowed_alternative(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "GPL-3.0-only OR MIT", frozenset({"MIT"})),
                         Assessment("accepted", "accepted", "accepted", ("MIT",)))

    def test_or_cannot_select_disallowed_alternative(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "MIT OR GPL-3.0-only", frozenset({"GPL-3.0-only"})),
                         Assessment("accepted", "rejected", "disallowed-license", ("GPL-3.0-only",)))

    def test_or_refuses_selection_outside_declared_branches(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "MIT OR Apache-2.0", frozenset({"ISC"})),
                         Assessment("accepted", "unestablished", "invalid-selection"))

    def test_or_refuses_union_of_alternatives(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "MIT OR Apache-2.0", frozenset({"MIT", "Apache-2.0"})),
                         Assessment("accepted", "unestablished", "invalid-selection"))

    def test_and_requires_all_licenses(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "MIT AND Apache-2.0"),
                         Assessment("accepted", "accepted", "accepted", ("Apache-2.0", "MIT")))

    def test_and_refuses_partial_selection(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "MIT AND Apache-2.0", frozenset({"MIT"})),
                         Assessment("accepted", "unestablished", "invalid-selection"))

    def test_grouped_conjunction_requires_disallowed_license(self) -> None:
        expression = "(MIT OR Apache-2.0) AND Unicode-3.0"
        selected = frozenset({"MIT", "Unicode-3.0"})
        self.assertEqual(assess(EXPECTED_POLICY, expression, selected),
                         Assessment("rejected", "rejected", "disallowed-license", ("MIT", "Unicode-3.0")))

    def test_and_binds_more_tightly_than_or(self) -> None:
        expression = "MIT OR Apache-2.0 AND Unicode-3.0"
        self.assertEqual(assess(EXPECTED_POLICY, expression, frozenset({"MIT"})),
                         Assessment("accepted", "accepted", "accepted", ("MIT",)))

    def test_nested_or_and_selects_complete_branch(self) -> None:
        expression = "(MIT OR Apache-2.0) AND (ISC OR Zlib)"
        self.assertEqual(assess(EXPECTED_POLICY, expression, frozenset({"Apache-2.0", "ISC"})),
                         Assessment("accepted", "accepted", "accepted", ("Apache-2.0", "ISC")))

    def test_unsupported_forms_remain_unestablished(self) -> None:
        expressions = (
            "Apache-2.0 WITH LLVM-exception OR MIT", "MIT/Apache-2.0", "GPL-2.0+ OR MIT",
            "LicenseRef-Custom OR MIT", "NONE", "NOASSERTION", "MIT OR", "MIT Apache-2.0",
            "(MIT OR Apache-2.0", "MIT OR made-up-identifier", "mit", "", "MIT and ISC",
        )
        for expression in expressions:
            with self.subTest(expression=expression):
                outcome = assess(EXPECTED_POLICY, expression, frozenset({"MIT"}))
                self.assertEqual((outcome.registry, outcome.vendor), ("unestablished", "unestablished"))
                self.assertIn(outcome.reason, {"unsupported-expression", "unsupported-identifier"})

    def test_expansion_is_bounded(self) -> None:
        # 2**12 alternatives before de-duplication should not require unbounded work.
        expression = " AND ".join(["(MIT OR ISC)"] * 200)
        result = assess(EXPECTED_POLICY, expression, frozenset({"MIT"}))
        self.assertEqual(result, Assessment("unestablished", "unestablished", "expression-limit"))


if __name__ == "__main__":
    unittest.main()
