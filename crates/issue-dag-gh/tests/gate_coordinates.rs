//! Verifies that `GhForge::pull_request_gate` captures `base_sha` (`baseRefOid`)
//! and `integration_sha` (`potentialMergeCommit.oid` for `OPEN` pull requests,
//! falling back to `mergeCommit.oid` for `MERGED` pull requests) while
//! preserving backward compatibility when either field is absent or null
//! (flyingrobots/axio#49).
#![cfg(unix)]

mod fake;

use fake::Fake;
use serde_json::json;

const HEAD: &str = "1111111111111111111111111111111111111111";
const BASE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const INTEGRATION: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const MERGED_COMMIT: &str = "cccccccccccccccccccccccccccccccccccccccc";

#[test]
fn open_pull_request_gate_reads_potential_merge_commit_when_merge_commit_is_null() {
    let fake = Fake::new(&json!({
        "home": "o/r",
        "issues": {},
        "blocked_by": {},
        "pull_gate": {
            "o/r#5": {
                "state": "OPEN",
                "head": HEAD,
                "base": "main",
                "base_sha": BASE,
                "potential_merge_sha": INTEGRATION,
                "merge_commit_sha": null,
                "comments": [],
                "contexts": [],
            }
        },
        "pull_gate_rules": {"o/r": {"main": []}},
    }));
    let gate = fake
        .forge("o/r")
        .pull_request_gate(5)
        .expect("pull_request_gate succeeds");
    assert_eq!(gate.state, "OPEN");
    assert_eq!(gate.head, HEAD);
    assert_eq!(gate.base, "main");
    assert_eq!(gate.base_sha.as_deref(), Some(BASE));
    assert_eq!(gate.integration_sha.as_deref(), Some(INTEGRATION));
    assert!(
        fake.calls()
            .iter()
            .any(|call| call.iter().any(|arg| arg.contains("baseRefOid")
                && arg.contains("potentialMergeCommit")
                && arg.contains("mergeCommit")))
    );
}

#[test]
fn merged_pull_request_gate_falls_back_to_merge_commit() {
    let fake = Fake::new(&json!({
        "home": "o/r",
        "issues": {},
        "blocked_by": {},
        "pull_gate": {
            "o/r#7": {
                "state": "MERGED",
                "head": HEAD,
                "base": "main",
                "base_sha": BASE,
                "potential_merge_sha": null,
                "merge_commit_sha": MERGED_COMMIT,
                "comments": [],
                "contexts": [],
            }
        },
        "pull_gate_rules": {"o/r": {"main": []}},
    }));
    let gate = fake
        .forge("o/r")
        .pull_request_gate(7)
        .expect("pull_request_gate succeeds for merged PR");
    assert_eq!(gate.state, "MERGED");
    assert_eq!(gate.base_sha.as_deref(), Some(BASE));
    assert_eq!(gate.integration_sha.as_deref(), Some(MERGED_COMMIT));
}

#[test]
fn pull_request_gate_defaults_missing_coordinates_to_none() {
    let fake = Fake::new(&json!({
        "home": "o/r",
        "issues": {},
        "blocked_by": {},
        "pull_gate": {
            "o/r#6": {
                "head": HEAD,
                "base": "main",
                "comments": [],
                "contexts": [],
            }
        },
        "pull_gate_rules": {"o/r": {"main": []}},
    }));
    let gate = fake
        .forge("o/r")
        .pull_request_gate(6)
        .expect("pull_request_gate succeeds without base_sha/integration_sha");
    assert_eq!(gate.head, HEAD);
    assert_eq!(gate.base, "main");
    assert_eq!(gate.base_sha, None);
    assert_eq!(gate.integration_sha, None);
}
