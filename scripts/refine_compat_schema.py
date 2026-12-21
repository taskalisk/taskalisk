"""Give the required NullableJson fields in Wesley's parley.compat schema their wire types."""

import json
from pathlib import Path

GENERATED = (
    Path(__file__).resolve().parents[1] / "crates/taskalisk/generated/capabilities"
)


def schema_at(document: object, *path: str) -> dict[str, object]:
    """Select an object from a generated JSON schema, failing on layout changes."""
    for key in path:
        if not isinstance(document, dict):
            raise TypeError("Expected a schema object")
        document = document[key]
    if not isinstance(document, dict):
        raise TypeError("Expected a schema object")
    return document


def refine(directory: Path) -> None:
    receipt = directory / "parley.compat.schema.json"
    contract = directory / "taskalisk.skill_contract.schema.json"
    catalog = directory / "taskalisk.capabilities.schema.json"
    schema: object = json.loads(receipt.read_text(encoding="utf-8"))
    fields = schema_at(schema, "properties")
    pair = schema_at(
        json.loads(contract.read_text(encoding="utf-8")),
        "properties",
        "requires",
        "properties",
        "capabilities",
        "items",
    )
    digest = schema_at(
        json.loads(catalog.read_text(encoding="utf-8")),
        "properties",
        "binary_schema_digest",
    )
    string = {"type": ["string", "null"]}
    boolean = {"type": ["boolean", "null"]}
    pairs = {"type": ["array", "null"], "items": pair}
    sha256 = {**digest, **string}
    constraints = {
        "skill": string,
        "skill_version": string,
        "binary_version": string,
        "required_range": string,
        "version_ok": boolean,
        "capabilities_ok": boolean,
        "missing": pairs,
        "deprecated_pairs": pairs,
        "contract_digest": sha256,
        "binary_schema_digest": sha256,
        "remediation": string,
    }
    for name, rule in constraints.items():
        field = schema_at(fields, name)
        refined = {"description": field["description"], **rule}
        if field.keys() != {"description"} and field != refined:
            raise ValueError(f"Unexpected Wesley constraints on parley.compat.{name}")
        fields[name] = refined
    receipt.write_text(
        json.dumps(schema, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    refine(GENERATED)
