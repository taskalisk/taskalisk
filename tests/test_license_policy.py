"""TP03: exercise the proposed policy and SPDX expression assessment."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from scripts.check_license_policy import Assessment, Policy, assess, compare_registry_config, read_policy


ROOT = Path(__file__).resolve().parents[1]
POLICY_FILE = ROOT / "scripts/policy/tp03-licenses.json"
REGISTRY_FILE = ROOT / "scripts/policy/tp03-cargo-deny.toml"
# RFC-0022, Manifest v1: this is the entire proposed allowed set.
EXPECTED_POLICY = Policy(frozenset({
    "MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "CC0-1.0",
}), "0.22.3")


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
            "MIT OR(ISC)", "(MIT)AND ISC",
        )
        for expression in expressions:
            with self.subTest(expression=expression):
                outcome = assess(EXPECTED_POLICY, expression, frozenset({"MIT"}))
                self.assertEqual((outcome.registry, outcome.vendor), ("unestablished", "unestablished"))
                self.assertIn(outcome.reason, {"unsupported-expression", "unsupported-identifier"})

    @unittest.expectedFailure
    def test_candidate_policy_cannot_define_supported_identifiers(self) -> None:
        # RFC-0022, TP03: the supported subset is independent of policy input.
        candidate = Policy(frozenset({"made-up-identifier"}), "0.22.3")
        self.assertEqual(assess(candidate, "made-up-identifier"),
                         Assessment("unestablished", "unestablished", "unsupported-identifier"))

    @unittest.expectedFailure
    def test_cli_refuses_unknown_identifier_in_candidate_policy(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            policy_file = Path(temporary) / "policy.json"
            config_file = Path(temporary) / "config.toml"
            policy_file.write_text(
                '{"allowed":["made-up-identifier"],"cargo_deny_version":"0.22.3"}',
                encoding="utf-8",
            )
            config_file.write_text('[licenses]\nallow = [\n    "made-up-identifier",\n]\n',
                                   encoding="utf-8")
            result = subprocess.run([
                sys.executable, str(ROOT / "scripts/check_license_policy.py"),
                "--policy", str(policy_file), "--registry-config", str(config_file),
                "--expression", "made-up-identifier",
            ], cwd=ROOT, capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
            self.assertEqual(json.loads(result.stdout)["status"], 2)

    @unittest.expectedFailure
    def test_recognized_identifiers_can_change_policy_membership(self) -> None:
        candidate = Policy(frozenset({"GPL-3.0-only"}), "0.22.3")
        self.assertEqual(assess(candidate, "GPL-3.0-only"),
                         Assessment("accepted", "accepted", "accepted", ("GPL-3.0-only",)))
        self.assertEqual(assess(candidate, "MIT"),
                         Assessment("rejected", "rejected", "disallowed-license", ("MIT",)))

    @unittest.expectedFailure
    def test_trailing_file_separator_remains_unestablished(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "MIT\x1c"),
                         Assessment("unestablished", "unestablished", "unsupported-expression"))

    @unittest.expectedFailure
    def test_embedded_file_separator_remains_unestablished(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, "(MIT\x1c)"),
                         Assessment("unestablished", "unestablished", "unsupported-expression"))

    @unittest.expectedFailure
    def test_cli_refuses_file_separator_in_expression(self) -> None:
        for expression in ("MIT\x1c", "(MIT\x1c)"):
            with self.subTest(expression=expression):
                result = subprocess.run([
                    sys.executable, str(ROOT / "scripts/check_license_policy.py"),
                    "--expression", expression,
                ], cwd=ROOT, capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
                report = json.loads(result.stdout)
                self.assertEqual(report["status"], 2)
                self.assertEqual(report["assessment"]["registry"], "unestablished")
                self.assertEqual(report["assessment"]["vendor"], "unestablished")

    def test_space_and_tab_padding_is_supported(self) -> None:
        self.assertEqual(assess(EXPECTED_POLICY, " \t(MIT\t) "),
                         Assessment("accepted", "accepted", "accepted", ("MIT",)))

    def test_expansion_is_bounded(self) -> None:
        # Reject an overlong token sequence before expanding alternatives.
        expression = " AND ".join(["(MIT OR ISC)"] * 200)
        result = assess(EXPECTED_POLICY, expression, frozenset({"MIT"}))
        self.assertEqual(result, Assessment("unestablished", "unestablished", "expression-limit"))


if __name__ == "__main__":
    unittest.main()
