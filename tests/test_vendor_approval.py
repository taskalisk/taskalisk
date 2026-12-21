"""RFC 0022 TP05 observations against a synthetic protected review snapshot."""

import tempfile
import unittest
from dataclasses import replace
from importlib.util import find_spec
from pathlib import Path

from scripts.check_vendor_inventory import inspect_inventory

POLICY = Path(__file__).resolve().parents[1] / "scripts/policy/tp03-licenses.json"
# Frozen independently of the candidate and TP04, using RFC 0022's v1 byte records.
REVIEWED = {
    "name": "sample",
    "path": "vendor/sample",
    "source_url": "https://example.com/sample",
    "pinned_rev": "1" * 40,
    "license": "MIT OR ISC",
    "license_file": "LICENSE",
    "reason": "UNPUBLISHED_UPSTREAM",
    "justification": "Awaiting the first registry release",
    "tree_digest": "32ed3f57032bb0b1aa6f82f7e69d893523e8e74542bc46494b5b364a0d381633",
    "approval_ref": "review-17",
}
EDITED_DIGEST = "2a348760cec8c6839261df5831dc5bba8a183070e83b7294f9b72ad482c3474e"
REVIEWED_POLICY = "121b8c265601821a2f09dedb9b9bed386ce04f6a9fe65dccc4aa15e847f8d582"


@unittest.skip("TP05 observer pending implementation in taskalisk/taskalisk#626")
class VendorApprovalTests(unittest.TestCase):
    def setUp(self) -> None:
        self.assertIsNotNone(
            find_spec("scripts.check_vendor_approval"), "missing TP05 observer"
        )
        from scripts.check_vendor_approval import (
            ProtectedState,
            Review,
            observe_approvals,
        )

        self.observe = observe_approvals
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.tree = self.root / "vendor/sample"
        self.tree.mkdir(parents=True)
        (self.tree / "LICENSE").write_bytes(b"MIT\n")
        (self.tree / "lib").write_bytes(b"a")
        self.entry = REVIEWED.copy()
        self.manifest = {"schema_version": 1, "dependencies": [self.entry]}
        self.policy = POLICY.read_bytes()
        self.choices = {"sample": frozenset({"MIT"})}
        self.review = Review(
            reference="review-17",
            reviewer=17,
            head="2" * 40,
            decision="APPROVED",
            entry=tuple(sorted(REVIEWED.items())),
            policy_digest=REVIEWED_POLICY,
            selected=frozenset({"MIT"}),
        )
        self.state = ProtectedState(
            head="2" * 40,
            merge_base="3" * 40,
            author=5,
            owners=frozenset({17}),
            reviews=(self.review,),
        )

    def result(self) -> str:
        observations = self.observe(
            self.root, self.manifest, self.policy, self.state, selections=self.choices
        )
        self.assertEqual(len(observations), 1)
        return observations[0].reason

    def test_unchanged_tree_resolves_to_the_external_reviewer(self) -> None:
        (observed,) = self.observe(
            self.root, self.manifest, self.policy, self.state, selections=self.choices
        )
        self.assertEqual(observed.reason, "approved")
        self.assertEqual(observed.reviewer, 17)
        self.assertEqual(observed.path, "vendor/sample")
        self.assertEqual(observed.tree_digest, REVIEWED["tree_digest"])
        self.assertEqual(observed.policy_digest, REVIEWED_POLICY)

    def test_updating_the_tree_and_digest_does_not_renew_review(self) -> None:
        (self.tree / "lib").write_bytes(b"b")
        self.entry["tree_digest"] = EDITED_DIGEST
        self.assertTrue(inspect_inventory(self.root, self.manifest).ok)
        self.assertEqual(self.result(), "subject-changed")

    def test_original_manifest_cannot_hide_changed_bytes(self) -> None:
        (self.tree / "lib").write_bytes(b"b")
        self.assertEqual(self.result(), "invalid-inventory")

    def test_review_binds_upstream_and_exception_details(self) -> None:
        for field, value in (
            ("source_url", "https://example.com/other"),
            ("pinned_rev", "4" * 40),
            ("justification", "A different justification"),
            ("reason", "INTERNAL_FORK_PATCH"),
            ("license_file", "lib"),
            ("license", "MIT"),
        ):
            with self.subTest(field=field):
                self.entry.update(REVIEWED)
                self.entry[field] = value
                self.assertEqual(self.result(), "subject-changed")

    def test_another_permitted_license_needs_review(self) -> None:
        self.choices["sample"] = frozenset({"ISC"})
        self.assertEqual(self.result(), "subject-changed")

    def test_review_does_not_supply_a_missing_license_choice(self) -> None:
        self.choices.clear()
        self.assertEqual(self.result(), "license-unestablished")

    def test_changed_policy_needs_review_even_when_mit_still_passes(self) -> None:
        self.policy = self.policy.replace(b"0.22.3", b"0.22.4")
        self.assertEqual(self.result(), "subject-changed")

    def test_malformed_policy_cannot_establish_approval(self) -> None:
        self.policy = b"{}"
        self.assertEqual(self.result(), "invalid-policy")

    def test_candidate_file_cannot_supply_missing_review(self) -> None:
        (self.root / "review-17").write_bytes(b'{"decision":"APPROVED"}')
        self.state = replace(self.state, reviews=())
        self.assertEqual(self.result(), "missing-review")

    def test_unknown_reference_cannot_reuse_a_known_review(self) -> None:
        self.entry["approval_ref"] = "review-18"
        self.assertEqual(self.result(), "missing-review")

    def test_duplicate_reference_is_ambiguous_even_with_an_approval(self) -> None:
        withdrawn = replace(self.review, decision="DISMISSED")
        self.state = replace(self.state, reviews=(self.review, withdrawn))
        self.assertEqual(self.result(), "ambiguous-review")

    def test_dismissal_invalidates_a_matching_review(self) -> None:
        self.state = replace(
            self.state, reviews=(replace(self.review, decision="DISMISSED"),)
        )
        self.assertEqual(self.result(), "inactive-review")

    def test_new_head_invalidates_a_matching_review(self) -> None:
        self.state = replace(self.state, head="4" * 40)
        self.assertEqual(self.result(), "stale-review")

    def test_revoked_reviewer_loses_authority(self) -> None:
        self.state = replace(self.state, owners=frozenset({5}))
        self.assertEqual(self.result(), "unauthorized-reviewer")

    def test_owner_cannot_review_their_own_change(self) -> None:
        self.state = replace(self.state, author=17)
        self.assertEqual(self.result(), "unauthorized-reviewer")

    def test_missing_merge_base_leaves_review_incomplete(self) -> None:
        self.state = replace(self.state, merge_base=None)
        self.assertEqual(self.result(), "incomplete-review")

    def test_every_entry_requires_its_own_review(self) -> None:
        other = self.root / "vendor/other"
        other.mkdir()
        (other / "LICENSE").write_bytes(b"MIT\n")
        (other / "lib").write_bytes(b"a")
        entry = dict(
            REVIEWED, name="other", path="vendor/other", approval_ref="review-18"
        )
        manifest = {"schema_version": 1, "dependencies": [self.entry, entry]}
        observations = self.observe(
            self.root,
            manifest,
            self.policy,
            self.state,
            selections=dict(self.choices, other=frozenset({"MIT"})),
        )
        self.assertEqual(
            [(item.path, item.reason) for item in observations],
            [("vendor/other", "missing-review"), ("vendor/sample", "approved")],
        )
