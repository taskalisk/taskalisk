"""Check the frozen TA02 adapters without installing Axio."""

from __future__ import annotations

import dataclasses
import json
import unittest


class DistributionShadow(unittest.TestCase):
    def test_release_input_keeps_every_artifact_and_unestablished_family(self) -> None:
        from shadow_comparison import FIXTURES, project

        raw = json.loads((FIXTURES / "candidate.json").read_bytes())
        bundle = project()
        subject = bundle["subject"]
        self.assertEqual(subject["artifacts"], raw["candidate"]["artifacts"])
        self.assertEqual(len(subject["artifacts"]), 13)
        self.assertEqual(subject["id"], raw["subject_id"])
        self.assertEqual(
            set(bundle["policy"]["required"]),
            {
                "generation",
                "governance",
                "inventory",
                "installation",
                "isolation",
                "refusal",
                "runtime",
            },
        )
        self.assertEqual(
            [row["obligation"] for row in bundle["observations"]],
            ["installation", "inventory", "isolation", "refusal", "runtime"],
        )
        self.assertTrue(
            all(row["collection"] == "incomplete" for row in bundle["observations"])
        )

    def test_different_scope_is_incomparable_even_when_outcomes_match(self) -> None:
        from shadow_comparison import FIXTURES, compare, control, project, receipt

        bundle = project()
        result = receipt(bundle, (FIXTURES / "receipt.json").read_bytes(), 1)
        legacy = control(bundle, False)
        self.assertEqual(compare(legacy, result), "agreement")
        self.assertEqual(compare(control(bundle, True), result), "disagreement")
        self.assertEqual(compare(None, result), "incomparable")
        for change in (
            {"kind": "merge"},
            {"subject_id": "other"},
            {"policy_id": "other"},
            {"cut": 2},
            {"input_digest": "other"},
        ):
            with self.subTest(change=change):
                self.assertEqual(
                    compare(dataclasses.replace(legacy, **change), result),
                    "incomparable",
                )

    def test_malformed_and_misbound_receipts_are_unavailable(self) -> None:
        from candidate_record import canonical
        from shadow_comparison import FIXTURES, project, receipt

        bundle = project()
        good = (FIXTURES / "receipt.json").read_bytes()
        for field, value in (
            ("schema", "unsupported"),
            ("subject_id", "other"),
            ("artifacts", []),
            ("ordinary_eligibility", 0),
            ("effective_eligibility", True),
            ("evaluation_input_digest", "0" * 64),
            ("obligations", []),
            ("policy_id", "wrong"),
        ):
            wrong = canonical({**json.loads(good), field: value})
            with self.subTest(field=field), self.assertRaises(ValueError):
                receipt(bundle, wrong, 1)
        with self.assertRaises(ValueError):
            receipt(bundle, good, 0)
        unsupported = json.loads(good)
        unsupported["obligations"][0].update(state="met", reason="evidence.satisfied")
        with self.assertRaises(ValueError):
            receipt(bundle, canonical(unsupported), 1)

    def test_faults_preserve_both_controller_statuses_and_prior_capture(self) -> None:
        import tempfile
        from pathlib import Path

        from shadow_comparison import project, rehearse

        with tempfile.TemporaryDirectory() as directory:
            for fault in ("malformed", "timeout"):
                with self.subTest(fault=fault):
                    case = rehearse(project(), Path(directory) / fault, [], fault)
                    self.assertEqual(case["diagnostic"], fault)
                    self.assertIsNone(case["shadow"])
                    self.assertEqual(
                        [row["comparison"] for row in case["controls"]],
                        ["unavailable", "unavailable"],
                    )
                    self.assertEqual(
                        [row["status"] for row in case["controls"]], [1, 0]
                    )
                    self.assertEqual(
                        json.loads(
                            (Path(directory) / fault / "before.json").read_bytes()
                        ),
                        [row["controller"] for row in case["controls"]],
                    )
