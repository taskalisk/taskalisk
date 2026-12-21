"""Check required nullable receipt values with the pinned Parley validator."""

import json
import unittest
from pathlib import Path

from vendor.parley import parley_emit

ROOT = Path(__file__).resolve().parents[1]
SCHEMA = ROOT / "skills/taskalisk/schemas/parley.compat.schema.json"

# docs/topics/output/README.md, Skill compatibility (parley.compat 1.0.0).
PAIR = {"id": "plan.replay", "version": 1}
OBSERVATIONS: dict[str, object] = {
    "skill": "taskalisk",
    "skill_version": "2.0.0",
    "binary_version": "0.1.0",
    "required_range": ">=0.1.0",
    "version_ok": True,
    "capabilities_ok": False,
    "missing": [PAIR],
    "deprecated_pairs": [],
    "contract_digest": "a" * 64,
    "binary_schema_digest": "b" * 64,
    "remediation": "Install a compatible binary.",
}
RECEIPT: dict[str, object] = {
    "_schema": {"id": "parley.compat", "version": "1.0.0"},
    "event": "compat",
    "t": 0,
    "seq": 1,
    "run": "test",
    "status": "incompatible",
    "compatible": False,
    **OBSERVATIONS,
}


class CompatSchemaTest(unittest.TestCase):
    def setUp(self) -> None:
        self.schema: object = json.loads(SCHEMA.read_text(encoding="utf-8"))
        valid = parley_emit.check_record(RECEIPT, self.schema)
        self.assertTrue(valid.ok, valid.errors)

    def test_each_observation_requires_its_declared_type_or_null(self) -> None:
        for field, sample in OBSERVATIONS.items():
            with self.subTest(field=field):
                unknown = parley_emit.check_record(
                    {**RECEIPT, field: None}, self.schema
                )
                self.assertTrue(unknown.ok, unknown.errors)
                omitted = {key: value for key, value in RECEIPT.items() if key != field}
                self.assertEqual(
                    parley_emit.check_record(omitted, self.schema).pointers,
                    [f"/{field}"],
                )
            for wrong in (1, 1.5, "true", False, {}, []):
                if type(wrong) is type(sample):
                    continue
                with self.subTest(field=field, wrong=wrong):
                    result = parley_emit.check_record(
                        {**RECEIPT, field: wrong}, self.schema
                    )
                    self.assertEqual(result.pointers, [f"/{field}"])

    def test_each_pair_array_checks_every_item_against_capability_pair(self) -> None:
        # CapabilityPair in crates/taskalisk/schemas/capabilities.graphql.
        for field in ("missing", "deprecated_pairs"):
            valid = parley_emit.check_record({**RECEIPT, field: [PAIR]}, self.schema)
            self.assertTrue(valid.ok, valid.errors)
            for item, suffix in (
                (None, ""),
                ({"version": 1}, "/id"),
                ({"id": "plan.replay"}, "/version"),
                ({**PAIR, "id": "INVALID"}, "/id"),
                ({**PAIR, "version": 0}, "/version"),
                ({**PAIR, "version": True}, "/version"),
                ({**PAIR, "extra": True}, "/extra"),
            ):
                with self.subTest(field=field, item=item):
                    receipt = {**RECEIPT, field: [PAIR, item]}
                    result = parley_emit.check_record(receipt, self.schema)
                    self.assertEqual(result.pointers, [f"/{field}/1{suffix}"])

    def test_digest_strings_require_lowercase_sha256_hex(self) -> None:
        for field in ("contract_digest", "binary_schema_digest"):
            for wrong in ("a" * 63, "b" * 65, "A" * 64, "g" * 64):
                with self.subTest(field=field, wrong=wrong):
                    result = parley_emit.check_record(
                        {**RECEIPT, field: wrong}, self.schema
                    )
                    self.assertEqual(result.pointers, [f"/{field}"])
