//! Retained compact evidence of the 2026-12-15 production repository cutover
//! (`flyingrobots/taskalisk` -> `taskalisk/taskalisk`, taskalisk/taskalisk#214).
//!
//! Verifies that all 12 committed settings, destination, preflight, and
//! comparison JSON files match the SHA-256 digests recorded in Table 2 of
//! `docs/topics/output/repository-move-cutover.md`, carry no machine-local
//! paths, preserve numeric repository IDs `1450491487` and `1442170411`, keep
//! `launch_authorized: false`, and agree on canonical graph digest
//! `23ad1e139b0f5321d08b22340e9617945860f29f054ae849b9f64af351e61fc8`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const HISTORICAL: &str = "flyingrobots/taskalisk";
const CANONICAL: &str = "taskalisk/taskalisk";
const PEER: &str = "flyingrobots/baker-street";
const REPOSITORY_ID: u64 = 1_450_491_487;
const PEER_ID: u64 = 1_442_170_411;
const GRAPH_SHA256: &str = "23ad1e139b0f5321d08b22340e9617945860f29f054ae849b9f64af351e61fc8";

const RETAINED_DIGESTS: [(&str, &str); 12] = [
    (
        "settings-baseline.json",
        "aa42a1695e196e8245d1df43cd2a416f3beacd320df8b5bd4a31d43a09909dba",
    ),
    (
        "settings-candidate.json",
        "ef5a66f09294385dbb2716c77e5dfc4bbeef422caa911466e48d8626958db9dc",
    ),
    (
        "destination.json",
        "da0cec8e0d0a388e903848ba8660628d94009cf58e3468384437e9b54aff2a26",
    ),
    (
        "execution-scope.json",
        "60ea073a76af2b62565a9038197f94f0c9f00e674dd3e0e9c8b7bfdb22bdf991",
    ),
    (
        "comparison.json",
        "f805d1585b514ed82b7a70d04d92831b6a11eb08cb105120ff899a7c44ccfc8b",
    ),
    (
        "settings-after-rewrite.json",
        "1c8a5f7dc7f3fc0571ecfa4a080703db68ba864e00b0d5a1124eadd6028d3bcb",
    ),
    (
        "rewrite-preflight.json",
        "af65ad542a6e638bc70b6387c6c9a98c918abfe0bba09cdce071fc7446d20d83",
    ),
    (
        "destination-after-rewrite.json",
        "6232ac45914cbfd0c195b98f8d107f5d4570fa5d1fd0b630311b739a5af96007",
    ),
    (
        "comparison-after-rewrite.json",
        "733d5f83e55d8b7ae506bb313012095e72b613c47ae279ca641b9f5334547b9c",
    ),
    (
        "settings-alias-retired.json",
        "1f3ae7a7484de514b9895a794770a770c76d9229703f7861902c656230af5e5b",
    ),
    (
        "destination-retired.json",
        "7fbce7b417402496aa91fca78e2ee989d497e93512d1f360d0eedd7fb7ecfb21",
    ),
    (
        "comparison-retired.json",
        "d2250002de9373e4ee75f7fb5dc82687b70cdf170e1c8f3a48e2134769ff302d",
    ),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures/live/move-cutover").join(name)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[test]
fn retained_cutover_receipts_match_documented_digests_and_carry_no_local_paths() {
    let doc = fs::read_to_string(root().join("docs/topics/output/repository-move-cutover.md"))
        .expect("cutover documentation exists");
    for (name, expected_sha) in RETAINED_DIGESTS {
        let path = fixture(name);
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let actual_sha = sha256_hex(&bytes);
        assert_eq!(actual_sha, expected_sha, "{name} digest");
        assert!(
            doc.contains(expected_sha),
            "cutover doc omits digest {expected_sha} for {name}"
        );
        let text = std::str::from_utf8(&bytes).expect("UTF-8 JSON");
        for forbidden in ["/Users/", "/home/", "/private/tmp", "/var/folders"] {
            assert!(
                !text.contains(forbidden),
                "{name} contains machine-local path fragment {forbidden:?}"
            );
        }
    }
}

#[test]
fn retained_cutover_receipts_preserve_identities_verdicts_and_graph_digest() {
    for name in [
        "destination.json",
        "destination-after-rewrite.json",
        "destination-retired.json",
    ] {
        let value: Value =
            serde_json::from_str(&fs::read_to_string(fixture(name)).expect(name)).expect("JSON");
        assert_eq!(value["verdict"], "verified", "{name}");
        assert_eq!(value["repository_id"], REPOSITORY_ID, "{name}");
        assert_eq!(value["target"], "taskalisk/taskalisk#10", "{name}");
        assert_eq!(value["launch_authorized"], false, "{name}");
    }

    let preflight: Value = serde_json::from_str(
        &fs::read_to_string(fixture("rewrite-preflight.json")).expect("rewrite-preflight"),
    )
    .expect("JSON");
    assert_eq!(preflight["verdict"], "ready");
    assert_eq!(preflight["rewrite_may_proceed"], true);
    assert_eq!(preflight["comparison_would_accept"], true);
    assert_eq!(
        preflight["moved"],
        json!([{
            "canonical": CANONICAL,
            "canonical_references": 0,
            "historical": HISTORICAL,
            "historical_references": 523,
            "id": REPOSITORY_ID,
        }])
    );
    assert_eq!(
        preflight["repositories"],
        json!([
            {"id": PEER_ID, "repository": PEER},
            {"id": REPOSITORY_ID, "repository": CANONICAL},
        ])
    );

    for name in [
        "comparison.json",
        "comparison-after-rewrite.json",
        "comparison-retired.json",
    ] {
        let value: Value =
            serde_json::from_str(&fs::read_to_string(fixture(name)).expect(name)).expect("JSON");
        let graph = &value["graph"];
        assert_eq!(graph["baseline_projection"], "complete", "{name}");
        assert_eq!(graph["candidate_projection"], "complete", "{name}");
        assert_eq!(graph["changed_fields"], json!([]), "{name}");
        assert_eq!(graph["verdict"], "equivalent", "{name}");
        assert_eq!(graph["baseline_sha256"], GRAPH_SHA256, "{name}");
        assert_eq!(graph["candidate_sha256"], GRAPH_SHA256, "{name}");
    }
}
