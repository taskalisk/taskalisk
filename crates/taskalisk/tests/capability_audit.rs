//! Integration and contract tests for backlog prerequisite capability auditing
//! (`taskalisk/taskalisk#667`).
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "test code fails loudly on invariant violation"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write as _;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use issue_dag_core::capability_audit::{
    AuditDetailValue, AvailabilityState, CAPABILITY_AUDIT_RULESET, CapabilityAuditContext,
    CapabilityAuditInput, CapabilityAuditRule, CapabilityCondition, CapabilityDisposition,
    CapabilityFinding, EvidenceLocation, ObservedReachability,
    audit_backlog_capabilities_with_rules,
};
use issue_dag_core::{
    Actor, InventoryLimits, InventoryRepository, IssueState, RawInventoryIssue,
    RawInventoryObservation, Repo, compile_inventory,
};
use serde_json::{Value, json};
use taskalisk::dependency_benchmark::{
    AdjudicationKey, ObservationCorpus, PreStartEvidenceClass,
    compare_jim_prestart_against_baseline, evaluate_jim_prestart_capabilities, validate_no_leakage,
};

mod fixture_executable;

static NEXT: AtomicUsize = AtomicUsize::new(0);

const REPO: &str = "example/tasks";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root")
}

struct OfflineFixture {
    dir: PathBuf,
}

impl OfflineFixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "taskalisk-cap-audit-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).expect("temp bin directory");
        let dir = dir.canonicalize().expect("canonical temp directory");
        fixture_executable::write(
            &dir.join("bin/gh"),
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 1\n",
                dir.join("gh.log").display()
            ),
            0o755,
        );
        fs::write(dir.join("gh.log"), "").expect("write gh.log");
        Self { dir }
    }

    fn write_json(&self, name: &str, doc: &Value) -> PathBuf {
        let path = self.dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent directory");
        }
        fs::write(&path, serde_json::to_string_pretty(doc).unwrap()).expect("write json");
        path
    }

    fn run(&self, cwd_name: &str, args: &[&str]) -> RunResult {
        let cwd = self.dir.join(cwd_name);
        fs::create_dir_all(&cwd).expect("working directory");
        let mut path = self.dir.join("bin").into_os_string();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        let mut command = Command::new(env!("CARGO_BIN_EXE_taskalisk"));
        command
            .current_dir(&cwd)
            .args(args)
            .env("PATH", path)
            .env("XDG_STATE_HOME", self.dir.join("xdg"))
            .env_remove("GIT_LOCKS_STORE")
            .env_remove("TASKALISK_RECEIPT_ARCHIVE")
            .stdin(Stdio::null());
        for token in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
        ] {
            command.env_remove(token);
        }
        let output = command.output().expect("taskalisk runs");
        RunResult { output, cwd }
    }

    fn gh_log(&self) -> String {
        fs::read_to_string(self.dir.join("gh.log")).expect("gh.log")
    }
}

impl Drop for OfflineFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

struct RunResult {
    output: Output,
    cwd: PathBuf,
}

impl RunResult {
    fn status(&self) -> i32 {
        self.output.status.code().expect("exit code")
    }

    fn stdout(&self) -> Vec<Value> {
        parse_jsonl(&self.output.stdout)
    }

    fn stderr(&self) -> Vec<Value> {
        parse_jsonl(&self.output.stderr)
    }

    fn stdout_text(&self) -> String {
        String::from_utf8(self.output.stdout.clone()).expect("utf8 stdout")
    }

    fn explain(&self) -> String {
        format!(
            "status={:?}\nstdout:\n{}\nstderr:\n{}",
            self.output.status.code(),
            String::from_utf8_lossy(&self.output.stdout),
            String::from_utf8_lossy(&self.output.stderr)
        )
    }

    fn assert_parley_valid(&self) {
        let validator = root().join("tests/validate_lines.py");
        let mut combined = Vec::new();
        combined.extend_from_slice(&self.output.stdout);
        combined.extend_from_slice(&self.output.stderr);
        let receipts_dir = self.cwd.join(".parley/receipts");
        if receipts_dir.is_dir() {
            for entry in fs::read_dir(&receipts_dir).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_some_and(|ext| ext == "jsonl") {
                    combined.extend_from_slice(&fs::read(&path).unwrap());
                }
            }
        }
        let mut child = Command::new("python3")
            .arg(&validator)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn validate_lines.py");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&combined)
            .expect("write lines to validator");
        let out = child.wait_with_output().expect("wait for validator");
        assert!(
            out.status.success(),
            "Parley schema validation failed:\nstdout: {}\nstderr: {}\nrun:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
            self.explain()
        );
    }
}

fn parse_jsonl(bytes: &[u8]) -> Vec<Value> {
    let text = String::from_utf8(bytes.to_vec()).expect("utf8 jsonl");
    if text.is_empty() {
        return Vec::new();
    }
    text.lines()
        .map(|line| serde_json::from_str(line).expect("valid json line"))
        .collect()
}

fn task_body(
    number: u64,
    blocked_by: &[&str],
    outcome: &str,
    scope: &str,
    prerequisites: &str,
    acceptance: &str,
) -> String {
    let blockers = if blocked_by.is_empty() {
        "[]".to_owned()
    } else {
        format!("[{}]", blocked_by.join(", "))
    };
    format!(
        "```yaml\n.dag: issue-dag/2\n.id: {REPO}#{number}\n.kind: task\n.type: feature\n.blocked_by: {blockers}\n.size_hours: 4\n```\n\n## Outcome\n{outcome}\n\n## Scope\n{scope}\n\n## Out of scope\nNone.\n\n## Prerequisites\n{prerequisites}\n\n## Safe intermediate state\nExisting behavior stays intact.\n\n## Acceptance\n- [ ] {acceptance}\n"
    )
}

fn issue_json(
    number: u64,
    title: &str,
    body: &str,
    state: &str,
    state_reason: Option<&str>,
) -> Value {
    json!({
        "number": number,
        "repository": REPO,
        "database_id": 10_000 + number,
        "title": title,
        "body": body,
        "state": state,
        "state_reason": state_reason,
        "reopened": false,
        "created_at": "2026-12-01T00:00:00Z",
        "updated_at": "2026-12-01T01:00:00Z",
        "closed_at": if state == "closed" { Some("2026-12-01T02:00:00Z") } else { None },
        "author": {"login": "alice", "type": "User"},
        "author_association": "OWNER"
    })
}

fn inventory_bundle(issues: Vec<Value>, truncated: bool) -> Value {
    let total_reported = issues.len();
    json!({
        "bundle": "taskalisk-create-inventory/1",
        "repository": {
            "requested": REPO,
            "canonical": REPO,
            "database_id": 4242
        },
        "post_scan_repository": null,
        "limits": {
            "page_size": 100,
            "max_pages": 50
        },
        "scan": {
            "pages_read": 1,
            "total_reported": total_reported,
            "excluded_pull_requests": 0,
            "truncated_by_limit": truncated,
            "transport_reasons": []
        },
        "issues": Value::Array(issues)
    })
}

#[test]
fn missing_provider_ticket_reports_no_known_provider_without_fabricating_issue_id() {
    // Oracle: #667 Acceptance 2 & Test Plan Scenario 1 — complete inventory with an explicit
    // required capability and no provider ticket emits `no_known_provider` (`CA-CAP-NO-PROVIDER/1`)
    // with `candidate_provider: null` and zero fabricated issue IDs.
    let fixture = OfflineFixture::new();
    let inv = inventory_bundle(
        vec![issue_json(
            10,
            "Verify release bundle attestation before plugin installation",
            &task_body(
                10,
                &[],
                "Reject unsigned plugin bundles before extracting files.",
                "Check detached signatures during install.",
                "Requires Ed25519 binary attestation verification keyrings.",
                "Unsigned bundles fail before extraction.",
            ),
            "open",
            None,
        )],
        false,
    );
    let inv_path = fixture.write_json("missing-ticket.json", &inv);

    let run = fixture.run(
        "missing-ticket",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            inv_path.to_str().unwrap(),
        ],
    );
    assert_eq!(run.status(), 1, "{}", run.explain());
    assert!(run.stderr().is_empty(), "{}", run.explain());
    run.assert_parley_valid();
    assert_eq!(fixture.gh_log(), "", "offline replay must never invoke gh");

    let out = run.stdout();
    let findings: Vec<&Value> = out
        .iter()
        .filter(|l| l["event"] == "capability_finding")
        .collect();
    assert_eq!(findings.len(), 1, "{}", run.explain());
    let f = findings[0];
    assert_eq!(f["rule_set"], CAPABILITY_AUDIT_RULESET);
    assert_eq!(f["rule_id"], "CA-CAP-NO-PROVIDER/1");
    assert_eq!(f["consumer"], "example/tasks#10");
    assert_eq!(f["consumer_in_apparent_frontier"], true);
    assert_eq!(f["disposition"], "no_known_provider");
    assert!(
        f["candidate_provider"].is_null(),
        "must never fabricate a placeholder provider ID: {f}"
    );
    assert!(f["provider_location"].is_null(), "{f}");
    assert!(f["proposed_edge"].is_null(), "{f}");
    assert_eq!(f["consumer_location"]["section"], "Prerequisites");
    assert!(f["consumer_location"]["line"].as_u64().unwrap() >= 1);
    let serialized = f.to_string();
    for forbidden in ["#0", "#NEW", "#TBD", "#999"] {
        assert!(
            !serialized.contains(forbidden),
            "fabricated ID marker {forbidden} in {serialized}"
        );
    }

    let summary = out
        .iter()
        .find(|l| l["event"] == "capability_audit")
        .unwrap();
    assert_eq!(summary["coverage"]["complete"], true);
    assert_eq!(summary["counts"]["no_known_provider"], 1);
    assert_eq!(summary["proposed_edge_count"], 0);
}

#[test]
fn wrong_runtime_profile_rejects_candidate_and_reports_mismatch() {
    // Oracle: #667 Acceptance 1 & Test Plan Scenario 2 — a candidate provider restricted to
    // Linux cannot satisfy a consumer requiring macOS process isolation.
    let fixture = OfflineFixture::new();
    let inv = inventory_bundle(
        vec![
            issue_json(
                2,
                "Implement Linux seccomp worker process sandbox",
                &task_body(
                    2,
                    &[],
                    "Supply worker process sandbox isolation on Linux using seccomp filters.",
                    "Linux kernel seccomp-bpf policy enforcement.",
                    "None.",
                    "Linux workers drop unauthorized syscalls.",
                ),
                "closed",
                Some("completed"),
            ),
            issue_json(
                11,
                "Enforce worker process sandbox isolation on macOS hosts",
                &task_body(
                    11,
                    &[],
                    "Run untrusted build plugins inside macOS Seatbelt worker process sandbox isolation.",
                    "macOS Darwin worker launcher.",
                    "Requires macOS worker process sandbox isolation.",
                    "macOS workers enforce sandbox containment.",
                ),
                "open",
                None,
            ),
        ],
        false,
    );
    let inv_path = fixture.write_json("wrong-runtime.json", &inv);

    let run = fixture.run(
        "wrong-runtime",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            inv_path.to_str().unwrap(),
        ],
    );
    assert_eq!(run.status(), 1, "{}", run.explain());
    run.assert_parley_valid();

    let out = run.stdout();
    let findings: Vec<&Value> = out
        .iter()
        .filter(|l| l["event"] == "capability_finding" && l["consumer"] == "example/tasks#11")
        .collect();
    assert!(!findings.is_empty(), "{}", run.explain());
    let f = findings[0];
    assert_eq!(f["disposition"], "no_known_provider");
    assert_eq!(f["rule_id"], "CA-CAP-NO-PROVIDER/1");
    assert!(f["condition"]["target"].as_str().unwrap().contains("macos"));
    assert!(f["candidate_provider"].is_null());
    assert!(
        f["provider_location"].is_object(),
        "near-miss source location should be cited: {f}"
    );
    let rejected = f["rejected_candidates"].as_array().unwrap();
    assert_eq!(rejected.len(), 1, "{f}");
    assert_eq!(rejected[0]["issue"], "example/tasks#2");
    assert_eq!(rejected[0]["rejection_kind"], "runtime_profile_mismatch");
}

#[test]
fn demo_only_provider_does_not_satisfy_client_requirement() {
    // Oracle: #667 Acceptance 1 & Test Plan Scenario 3 — a proof or implementation covering
    // only a demo/prototype never satisfies a client/production requirement.
    let fixture = OfflineFixture::new();
    let inv = inventory_bundle(
        vec![
            issue_json(
                3,
                "Prove hardware-backed token exchange in internal staging demo",
                &task_body(
                    3,
                    &[],
                    "Supply hardware-backed token exchange proof for the internal staging demo.",
                    "Demo harness only.",
                    "None.",
                    "Staging demo completes one mock token exchange.",
                ),
                "closed",
                Some("completed"),
            ),
            issue_json(
                12,
                "Ship hardware-backed token exchange in production client release",
                &task_body(
                    12,
                    &[],
                    "Enable hardware-backed token exchange for production client distribution.",
                    "Production client authentication flow.",
                    "Requires hardware-backed token exchange for production client distribution.",
                    "Production client authenticates with hardware-backed token exchange.",
                ),
                "open",
                None,
            ),
        ],
        false,
    );
    let inv_path = fixture.write_json("demo-only.json", &inv);

    let run = fixture.run(
        "demo-only",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            inv_path.to_str().unwrap(),
        ],
    );
    assert_eq!(run.status(), 1, "{}", run.explain());
    run.assert_parley_valid();

    let out = run.stdout();
    let f = out
        .iter()
        .find(|l| l["event"] == "capability_finding" && l["consumer"] == "example/tasks#12")
        .expect("finding for #12");
    assert_eq!(f["disposition"], "no_known_provider");
    assert!(
        f["condition"]["target"]
            .as_str()
            .unwrap()
            .contains("client")
    );
    let rejected = f["rejected_candidates"].as_array().unwrap();
    assert_eq!(rejected.len(), 1, "{f}");
    assert_eq!(rejected[0]["issue"], "example/tasks#3");
    assert_eq!(rejected[0]["rejection_kind"], "demo_only");
}

#[test]
fn closed_declined_or_unavailable_provider_never_counts_as_satisfied() {
    // Oracle: #667 Acceptance 1, 2 & Test Plan Scenario 4 — closed `not_planned` or unavailable
    // providers never satisfy a consumer, even when listed in `.blocked_by`.
    let fixture = OfflineFixture::new();
    let inv = inventory_bundle(
        vec![
            issue_json(
                4,
                "Implement offline revocation bundle cache",
                &task_body(
                    4,
                    &[],
                    "Supply offline revocation bundle cache.",
                    "Local revocation cache.",
                    "None.",
                    "Cache answers offline revocation lookups.",
                ),
                "closed",
                Some("not_planned"),
            ),
            issue_json(
                5,
                "Implement KMS envelope key rotation",
                &task_body(
                    5,
                    &[],
                    "Supply KMS envelope key rotation; automatic key rotation remains unavailable.",
                    "Config scaffolding only; capability unavailable.",
                    "None.",
                    "Placeholder configuration parses.",
                ),
                "closed",
                Some("completed"),
            ),
            issue_json(
                14,
                "Enforce offline revocation checks before job start",
                &task_body(
                    14,
                    &["example/tasks#4"],
                    "Check revocations offline before starting jobs.",
                    "Worker admission check.",
                    "Requires offline revocation bundle cache.",
                    "Revoked certificates are rejected offline.",
                ),
                "open",
                None,
            ),
            issue_json(
                15,
                "Rotate tenant envelope keys on schedule",
                &task_body(
                    15,
                    &["example/tasks#5"],
                    "Trigger scheduled KMS envelope key rotation for active tenants.",
                    "Tenant rotation scheduler.",
                    "Requires KMS envelope key rotation.",
                    "Active tenant keys rotate on schedule.",
                ),
                "open",
                None,
            ),
        ],
        false,
    );
    let inv_path = fixture.write_json("closed-unavailable.json", &inv);
    let args = [
        "audit",
        "--capabilities",
        "--from-inventory",
        inv_path.to_str().unwrap(),
    ];
    let run = fixture.run("closed-unavailable", &args);
    assert_eq!(run.status(), 1, "{}", run.explain());
    run.assert_parley_valid();

    let out = run.stdout();
    for (consumer, cand, kind) in [
        ("example/tasks#14", "example/tasks#4", "provider_declined"),
        (
            "example/tasks#15",
            "example/tasks#5",
            "provider_unavailable",
        ),
    ] {
        let f = out
            .iter()
            .find(|l| l["event"] == "capability_finding" && l["consumer"] == consumer)
            .expect("finding");
        assert_eq!(f["disposition"], "no_known_provider", "{f}");
        assert!(
            f["rejected_candidates"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["issue"] == cand && r["rejection_kind"] == kind),
            "{f}"
        );
    }
}

#[test]
fn reverse_reachability_or_mutual_cycle_reports_conflicting_evidence_without_proposing_edge() {
    // Oracle: #667 Acceptance 2 & Test Plan Scenario 5 — when consumer #20 requires a capability
    // supplied by #21, while #21 already declares `.blocked_by: [example/tasks#20]`, the audit
    // flags `conflicting_evidence` (`observed_reachability: "reverse"`) and never proposes a cycle.
    let fixture = OfflineFixture::new();
    let inv = inventory_bundle(
        vec![
            issue_json(
                20,
                "Mount binary ledger index in recovery verifier",
                &task_body(
                    20,
                    &[],
                    "Verify crash recovery against the binary ledger index.",
                    "Recovery verifier integration.",
                    "Requires binary ledger index format writer.",
                    "Recovery verifier reads committed ledger frames.",
                ),
                "open",
                None,
            ),
            issue_json(
                21,
                "Implement binary ledger index format writer",
                &task_body(
                    21,
                    &["example/tasks#20"],
                    "Supply binary ledger index format writer.",
                    "Core binary ledger serializer.",
                    "None.",
                    "Writer serializes binary ledger index frames.",
                ),
                "open",
                None,
            ),
        ],
        false,
    );
    let inv_path = fixture.write_json("cycle.json", &inv);

    let run = fixture.run(
        "cycle",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            inv_path.to_str().unwrap(),
        ],
    );
    assert_eq!(run.status(), 1, "{}", run.explain());
    run.assert_parley_valid();

    let out = run.stdout();
    let f = out
        .iter()
        .find(|l| {
            l["event"] == "capability_finding"
                && l["consumer"] == "example/tasks#20"
                && l["disposition"] == "conflicting_evidence"
        })
        .expect("conflicting_evidence finding for #20");
    assert_eq!(f["rule_id"], "CA-CAP-CONFLICT/1");
    assert_eq!(f["candidate_provider"], "example/tasks#21");
    assert_eq!(f["observed_reachability"], "reverse");
    assert!(f["proposed_edge"].is_null());

    let summary = out
        .iter()
        .find(|l| l["event"] == "capability_audit")
        .unwrap();
    assert_eq!(summary["observed_edge_count"], 1);
    assert_eq!(summary["proposed_edge_count"], 0);
}

#[test]
fn wide_independent_fan_out_retains_parallelism_while_sparse_omitted_blocker_pinpoints_consumer() {
    // Oracle: #667 Acceptance 4 & Test Plan Scenario 6 — shared file paths, vocabulary, author,
    // and zero edge density never justify an edge across 8 independent siblings, whereas one
    // consumer with an omitted prerequisite is pinpointed without mutating observed_edges.
    let fixture = OfflineFixture::new();
    let mut issues = Vec::new();
    let codecs = [
        "avro", "cbor", "csv", "jsonl", "msgpack", "orc", "parquet", "protobuf",
    ];
    for (idx, codec) in codecs.iter().enumerate() {
        let num = u64::try_from(idx + 1).unwrap();
        issues.push(issue_json(
            num,
            &format!("Implement {codec} record encoder in src/codecs/registry.rs"),
            &task_body(
                num,
                &[],
                &format!("Supply {codec} record serialization in shared src/codecs/registry.rs."),
                "Touch shared src/codecs/registry.rs and tests/codecs.rs.",
                "None.",
                &format!("{codec} encoder round-trips canonical records."),
            ),
            "open",
            None,
        ));
    }

    // First verify pure 8-way wide fan-out emits 0 proposed edges and exits 0.
    let fanout_inv = inventory_bundle(issues.clone(), false);
    let fanout_path = fixture.write_json("fanout.json", &fanout_inv);
    let fanout_run = fixture.run(
        "fanout",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            fanout_path.to_str().unwrap(),
        ],
    );
    assert_eq!(fanout_run.status(), 0, "{}", fanout_run.explain());
    fanout_run.assert_parley_valid();
    let fanout_summary = fanout_run
        .stdout()
        .into_iter()
        .find(|l| l["event"] == "capability_audit")
        .unwrap();
    assert_eq!(fanout_summary["observed_edge_count"], 0);
    assert_eq!(fanout_summary["proposed_edge_count"], 0);
    assert_eq!(fanout_summary["counts"]["missing_edge"], 0);

    // Now add one consumer (#30) that explicitly requires cbor record serialization (#2) without declaring `.blocked_by`.
    issues.push(issue_json(
        30,
        "Stream audit snapshots using cbor record serialization",
        &task_body(
            30,
            &[],
            "Write compressed audit snapshots using cbor record serialization.",
            "Snapshot streamer.",
            "Requires cbor record serialization in shared src/codecs/registry.rs.",
            "Snapshots decode cleanly.",
        ),
        "open",
        None,
    ));
    let sparse_inv = inventory_bundle(issues, false);
    let sparse_path = fixture.write_json("sparse.json", &sparse_inv);
    let sparse_run = fixture.run(
        "sparse",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            sparse_path.to_str().unwrap(),
        ],
    );
    assert_eq!(sparse_run.status(), 1, "{}", sparse_run.explain());
    sparse_run.assert_parley_valid();

    let out = sparse_run.stdout();
    let missing: Vec<&Value> = out
        .iter()
        .filter(|l| l["event"] == "capability_finding" && l["disposition"] == "missing_edge")
        .collect();
    assert_eq!(missing.len(), 1, "{}", sparse_run.explain());
    assert_eq!(missing[0]["rule_id"], "CA-CAP-MISSING-EDGE/1");
    assert_eq!(missing[0]["consumer"], "example/tasks#30");
    assert_eq!(missing[0]["candidate_provider"], "example/tasks#2");
    assert_eq!(missing[0]["observed_reachability"], "none");
    assert_eq!(
        missing[0]["proposed_edge"]["edit"],
        "example/tasks#30.blocked_by += example/tasks#2"
    );

    let summary = out
        .iter()
        .find(|l| l["event"] == "capability_audit")
        .unwrap();
    assert_eq!(
        summary["observed_edges"],
        json!([]),
        "recorded graph edges must remain unchanged"
    );
    assert_eq!(summary["proposed_edge_count"], 1);
}

#[test]
fn satisfied_baseline_and_reachable_provider_report_satisfied_with_both_locations() {
    // Oracle: #667 Acceptance 1 & 2 — satisfied findings cite both consumer and provider/baseline
    // locations, report active PR metadata, and exit 0 when all requirements are satisfied.
    let fixture = OfflineFixture::new();
    let mut inv = inventory_bundle(
        vec![
            issue_json(
                1,
                "Supply deterministic receipt canonicalizer v2",
                &task_body(
                    1,
                    &[],
                    "Supply deterministic receipt canonicalizer v2 for audit logs.",
                    "Canonicalizer library.",
                    "None.",
                    "Canonicalizer produces stable v2 digests.",
                ),
                "closed",
                Some("completed"),
            ),
            issue_json(
                2,
                "Sign canonicalized audit receipts in worker CLI",
                &task_body(
                    2,
                    &["example/tasks#1"],
                    "Sign receipts in native worker CLI.",
                    "Native worker signing.",
                    "Requires deterministic receipt canonicalizer v2. Requires Ed25519 host keystore adapter v1.",
                    "Worker CLI emits signed receipts.",
                ),
                "open",
                None,
            ),
        ],
        false,
    );
    inv["active_pull_requests"] = json!([
        {
            "pull_request": "example/tasks#55",
            "closes": ["example/tasks#2"]
        }
    ]);
    inv["baseline_capabilities"] = json!([
        {
            "id": "host-keystore-v1",
            "scope": "example/tasks",
            "summary": "Ed25519 host keystore adapter v1 for native worker signing",
            "target": "native",
            "version": "v1",
            "available": true,
            "location": {
                "source": "baseline:src/keystore.rs",
                "section": "git_blob",
                "line": 42,
                "excerpt": "pub struct Ed25519HostKeystoreV1;"
            }
        }
    ]);
    let inv_path = fixture.write_json("satisfied.json", &inv);

    let run = fixture.run(
        "satisfied",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            inv_path.to_str().unwrap(),
        ],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    run.assert_parley_valid();

    let out = run.stdout();
    let findings: Vec<&Value> = out
        .iter()
        .filter(|l| l["event"] == "capability_finding")
        .collect();
    assert!(findings.len() >= 2, "{}", run.explain());
    assert!(findings.iter().all(|f| f["disposition"] == "satisfied"));
    assert!(
        findings
            .iter()
            .all(|f| f["consumer_active_prs"] == json!(["example/tasks#55"]))
    );
    assert!(
        findings
            .iter()
            .any(|f| f["candidate_provider"] == "example/tasks#1"
                && f["provider_location"]["source"] == "issue:example/tasks#1"),
        "{findings:#?}"
    );
    assert!(
        findings.iter().any(|f| f["candidate_provider"].is_null()
            && f["provider_location"]["source"] == "baseline:src/keystore.rs"
            && f["provider_location"]["line"] == 42),
        "{findings:#?}"
    );
}

#[test]
fn permuted_issue_and_page_order_reproduces_identical_findings_offline_without_network() {
    // Metamorphic relation (#667 Acceptance 5): f(reverse(issues)) == f(issues), offline.
    let fixture = OfflineFixture::new();
    let issues = vec![
        issue_json(
            1,
            "Supply schema framing decoder",
            &task_body(
                1,
                &[],
                "Supply binary schema framing decoder.",
                "Decoder module.",
                "None.",
                "Frames decode cleanly.",
            ),
            "open",
            None,
        ),
        issue_json(
            2,
            "Integrate binary schema framing decoder into replay command",
            &task_body(
                2,
                &[],
                "Replay captured streams through binary schema framing decoder.",
                "Replay CLI.",
                "Requires binary schema framing decoder.",
                "Replay command decodes framed streams.",
            ),
            "open",
            None,
        ),
        issue_json(
            3,
            "Verify remote KMS hardware enclave attestation",
            &task_body(
                3,
                &[],
                "Verify enclave attestation tokens before unsealing secrets.",
                "Enclave verifier.",
                "Requires remote KMS hardware enclave attestation provider.",
                "Invalid enclave tokens are refused.",
            ),
            "open",
            None,
        ),
    ];

    let mut reversed = issues.clone();
    reversed.reverse();

    let path_a = fixture.write_json("order-a.json", &inventory_bundle(issues, false));
    let path_b = fixture.write_json("order-b.json", &inventory_bundle(reversed, false));

    let run_a = fixture.run(
        "perm-a",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            path_a.to_str().unwrap(),
        ],
    );
    let run_b = fixture.run(
        "perm-b",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            path_b.to_str().unwrap(),
        ],
    );

    assert_eq!(run_a.status(), 1, "{}", run_a.explain());
    assert_eq!(run_b.status(), 1, "{}", run_b.explain());
    run_a.assert_parley_valid();
    run_b.assert_parley_valid();
    assert_eq!(fixture.gh_log(), "");

    let strip_envelope = |lines: Vec<Value>| -> Vec<Value> {
        lines
            .into_iter()
            .filter(|l| {
                matches!(
                    l["event"].as_str(),
                    Some("capability_finding" | "capability_audit")
                )
            })
            .map(|mut l| {
                let obj = l.as_object_mut().unwrap();
                obj.remove("t");
                obj.remove("seq");
                obj.remove("run");
                l
            })
            .collect()
    };

    let norm_a = strip_envelope(run_a.stdout());
    let norm_b = strip_envelope(run_b.stdout());
    assert_ne!(norm_a.len(), 0);
    assert_eq!(norm_a, norm_b);
}

#[test]
fn bounded_comparisons_and_incomplete_inventory_report_incomplete_coverage_and_abstain() {
    // Oracle: #667 Acceptance 2 & 5 — incomplete inventory or hitting `--max-comparisons` sets
    // `coverage.complete: false` with explicit reasons and downgrades unverified missing
    // providers to `insufficient_information` with an actionable `verification_question`.
    let fixture = OfflineFixture::new();
    let inv = inventory_bundle(
        vec![
            issue_json(
                1,
                "Implement unrelated metrics exporter",
                &task_body(
                    1,
                    &[],
                    "Export Prometheus counters.",
                    "Metrics.",
                    "None.",
                    "Counters export.",
                ),
                "open",
                None,
            ),
            issue_json(
                2,
                "Implement unrelated trace sampler",
                &task_body(
                    2,
                    &[],
                    "Sample OpenTelemetry spans.",
                    "Tracing.",
                    "None.",
                    "Spans sample.",
                ),
                "open",
                None,
            ),
            issue_json(
                3,
                "Mount distributed lease fencing coordinator",
                &task_body(
                    3,
                    &[],
                    "Fence stale workers using distributed lease fencing tokens.",
                    "Worker fencing.",
                    "Requires distributed lease fencing token issuer.",
                    "Stale workers cannot commit.",
                ),
                "open",
                None,
            ),
        ],
        false,
    );
    let inv_path = fixture.write_json("bounded.json", &inv);

    let run = fixture.run(
        "bounded",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            inv_path.to_str().unwrap(),
            "--max-comparisons",
            "1",
        ],
    );
    assert_eq!(run.status(), 1, "{}", run.explain());
    run.assert_parley_valid();

    let out = run.stdout();
    let summary = out
        .iter()
        .find(|l| l["event"] == "capability_audit")
        .unwrap();
    assert_eq!(summary["coverage"]["complete"], false);
    assert!(
        summary["coverage"]["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("comparison_limit_reached")),
        "{summary}"
    );
    assert_eq!(summary["coverage"]["max_comparisons"], 1);

    let f = out
        .iter()
        .find(|l| l["event"] == "capability_finding" && l["consumer"] == "example/tasks#3")
        .expect("finding for #3");
    assert_eq!(f["disposition"], "insufficient_information", "{f}");
    assert_eq!(f["rule_id"], "CA-CAP-INSUFFICIENT/1");
    assert!(
        f["verification_question"]
            .as_str()
            .is_some_and(|q| !q.is_empty()),
        "{f}"
    );
}

struct SyntheticWorkflowRule;

impl CapabilityAuditRule for SyntheticWorkflowRule {
    fn rule_family(&self) -> &'static str {
        "workflow"
    }

    fn evaluate(&self, ctx: &CapabilityAuditContext<'_>, out: &mut Vec<CapabilityFinding>) {
        if let Some(first) = ctx.issues().first() {
            let _ = ctx.try_consume_comparison();
            let mut details = BTreeMap::new();
            details.insert(
                "artifact_kind".to_owned(),
                AuditDetailValue::Text("bundle".to_owned()),
            );
            out.push(CapabilityFinding {
                rule_set: CAPABILITY_AUDIT_RULESET,
                rule_id: "CA-WORKFLOW-STEP/1".to_owned(),
                consumer: first.issue.id.clone(),
                consumer_work_state: first.issue.work_state,
                consumer_in_apparent_frontier: first.in_apparent_frontier,
                consumer_active_prs: first.active_prs.clone(),
                required_capability: "published release bundle".to_owned(),
                condition: CapabilityCondition {
                    scope: ctx.repository().to_string(),
                    target: "client".to_owned(),
                    version: Some("1.0.0".to_owned()),
                    availability: AvailabilityState::Unverified,
                },
                consumer_location: EvidenceLocation {
                    source: format!("issue:{}", first.issue.id),
                    section: "Scope".to_owned(),
                    line: Some(1),
                    excerpt: first.issue.title.clone(),
                },
                candidate_provider: None,
                provider_location: None,
                rejected_candidates: Vec::new(),
                disposition: CapabilityDisposition::InsufficientInformation,
                observed_reachability: ObservedReachability::None,
                proposed_edge: None,
                reason: "Synthetic Wave 3 workflow rule plugin check.".to_owned(),
                verification_question: Some(
                    "Verify whether compatible bundle 1.0.0 is already published.".to_owned(),
                ),
                details,
            });
        }
    }
}

#[test]
fn custom_wave3_rule_plugs_into_registry_with_structured_details() {
    // Forward-design contract for Wave 3 (#698-#702): custom rules plug into
    // `audit_backlog_capabilities_with_rules` cleanly and share budget accounting.
    let repo = Repo::parse(REPO).unwrap();
    let observation = RawInventoryObservation {
        repository: InventoryRepository {
            requested: repo.clone(),
            canonical: Some(repo),
            database_id: NonZeroU64::new(1),
        },
        post_scan_canonical: None,
        post_scan_database_id: None,
        limits: InventoryLimits::default(),
        pages_read: 1,
        total_reported: Some(1),
        excluded_pull_requests: 0,
        truncated_by_limit: false,
        transport_reasons: BTreeSet::new(),
        raw_issues: vec![RawInventoryIssue {
            number: 1,
            repository: None,
            database_id: Some(101),
            title: "Install packaged bundle".to_owned(),
            body: task_body(
                1,
                &[],
                "Install packaged bundle.",
                "Installer.",
                "None.",
                "Bundle installs.",
            ),
            state: IssueState::Open,
            state_reason: None,
            reopened: false,
            created_at: None,
            updated_at: None,
            closed_at: None,
            author: Some(Actor {
                login: "alice".to_owned(),
                actor_type: "User".to_owned(),
            }),
            author_association: Some("OWNER".to_owned()),
        }],
    };
    let compiled = compile_inventory(&observation);
    let input = CapabilityAuditInput::from_inventory(compiled);
    let rule = SyntheticWorkflowRule;
    let report = audit_backlog_capabilities_with_rules(&input, &[&rule]);

    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].rule_id, "CA-WORKFLOW-STEP/1");
    assert_eq!(
        report.findings[0].details.get("artifact_kind"),
        Some(&AuditDetailValue::Text("bundle".to_owned()))
    );
    assert_eq!(report.coverage.comparisons_run, 1);
}

#[test]
fn jim_prestart_capability_audit_beats_declared_edge_baseline_without_hindsight_or_false_holds() {
    // Oracle: #667 Acceptance 3 & Definition of Done — runs time-bounded Jim corpus without
    // reading `AdjudicationKey` during prediction, passes `validate_no_leakage`, separates
    // pre-start contract-gap detections from unarchived-upstream abstentions with zero hindsight
    // credit, and records zero reversed directions and zero false holds against baseline.
    let fixtures_dir = root().join("tests/fixtures/jim_prestart");
    let raw_obs = fs::read_to_string(fixtures_dir.join("observations.json")).unwrap();
    let raw_adj = fs::read_to_string(fixtures_dir.join("adjudication.json")).unwrap();

    let corpus = ObservationCorpus::from_json_str(&raw_obs).unwrap();
    let adjudication = AdjudicationKey::from_json_str(&raw_adj).unwrap();
    validate_no_leakage(&corpus).unwrap();

    let comparison = compare_jim_prestart_against_baseline(&corpus, &adjudication).unwrap();

    // Baseline check: 0 detected, 2 missed, 0 false holds.
    let base_hist = comparison
        .declared_edge_baseline
        .pre_repair_score()
        .historical();
    assert_eq!(base_hist.detected_blockers, 0);
    assert_eq!(base_hist.missed_blockers, 2);
    assert_eq!(base_hist.false_holds, 0);

    // Capability audit check: 1 pre-start contract gap detected (jim-746), 1 unarchived-upstream
    // abstention with explicit question (jim-439), 0 missed blockers, 0 wrong direction, 0 false holds!
    let cap_hist = comparison.capability_score.historical();
    assert_eq!(cap_hist.detected_blockers, 1, "{comparison:#?}");
    assert_eq!(cap_hist.abstentions, 1, "{comparison:#?}");
    assert_eq!(cap_hist.missed_blockers, 0, "{comparison:#?}");
    assert_eq!(cap_hist.unsupported_readiness, 0, "{comparison:#?}");
    assert_eq!(cap_hist.wrong_direction, 0, "{comparison:#?}");
    assert_eq!(cap_hist.false_holds, 0, "{comparison:#?}");
    assert_eq!(cap_hist.true_negatives, 4, "{comparison:#?}");
    assert_eq!(cap_hist.unscorable, 2, "{comparison:#?}");

    let outcomes = &comparison.capability_audit.outcomes;
    assert_eq!(outcomes.len(), 8);

    let jim_746_gap = outcomes
        .iter()
        .find(|o| o.target_id == "cap-authorized-buffer-scoped-bounded-history")
        .unwrap();
    assert_eq!(
        jim_746_gap.evidence_class,
        PreStartEvidenceClass::DetectableFromPreStartContractGap
    );

    let jim_439_gap = outcomes
        .iter()
        .find(|o| o.target_id == "cap-css-pixel-hidpi-grid")
        .unwrap();
    assert_eq!(
        jim_439_gap.evidence_class,
        PreStartEvidenceClass::AbstainedRequiresUnarchivedUpstreamSource
    );
    assert!(
        jim_439_gap
            .pre_start_question
            .as_deref()
            .is_some_and(|q| q.contains("@flyingrobots/bijou-web"))
    );

    // Permutation invariance across shuffled cases, issues, source observations, and targets.
    let mut permuted_json: Value = serde_json::from_str(&raw_obs).unwrap();
    let cases = permuted_json["cases"].as_array_mut().unwrap();
    cases.reverse();
    for case in cases {
        case["issues"].as_array_mut().unwrap().reverse();
        case["source_observations"]
            .as_array_mut()
            .unwrap()
            .reverse();
        case["evaluation_targets"].as_array_mut().unwrap().reverse();
    }
    let permuted_corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&permuted_json).unwrap()).unwrap();
    let permuted_audit = evaluate_jim_prestart_capabilities(&permuted_corpus).unwrap();
    assert_eq!(comparison.capability_audit, permuted_audit);
}

#[test]
fn human_output_escapes_control_and_bidi_characters_in_capability_findings() {
    // Oracle: Threat model C5 — untrusted issue text with bidi overrides (`\u{202e}`) is escaped
    // as `\u202e` in `--human` prose output.
    let fixture = OfflineFixture::new();
    let inv = inventory_bundle(
        vec![issue_json(
            7,
            "Consume sneaky\u{202e}capability",
            &task_body(
                7,
                &[],
                "Consume capability.",
                "Worker.",
                "Requires sneaky\u{202e}provider capability.",
                "Passes.",
            ),
            "open",
            None,
        )],
        false,
    );
    let inv_path = fixture.write_json("bidi.json", &inv);

    let run = fixture.run(
        "bidi",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            inv_path.to_str().unwrap(),
            "--human",
        ],
    );
    assert_eq!(run.status(), 1, "{}", run.explain());
    let prose = run.stdout_text();
    assert!(
        !prose.contains('\u{202e}'),
        "raw bidi override leaked: {prose:?}"
    );
    assert!(
        prose.contains("\\u202e"),
        "expected escaped \\u202e in {prose:?}"
    );
}

#[test]
fn skill_claim_capability_audit_lines() {
    // Verifies `<!-- claim: capability-audit-lines -->` in `skills/taskalisk/SKILL.md`:
    // 1. `audit --help` advertises `taskalisk.capability_finding` 1.0.0 and `taskalisk.capability_audit` 1.0.0.
    // 2. Checked-in worked example emits ordered `taskalisk.capability_finding` lines (`CA-CAP-SATISFIED/1`,
    //    `CA-CAP-MISSING-EDGE/1`, `CA-CAP-NO-PROVIDER/1` with `candidate_provider: null`) followed by
    //    `taskalisk.capability_audit` separating `observed_edges` from `proposed_edges` with `forge_writes: 0`
    //    and exit status 1; a complete all-satisfied audit exits 0; an incomplete/bounded audit sets
    //    `coverage.complete: false` and emits `CA-CAP-INSUFFICIENT/1` with `verification_question`.
    let fixture = OfflineFixture::new();

    let help = fixture.run("help", &["audit", "--help"]);
    assert_eq!(help.status(), 0, "{}", help.explain());
    help.assert_parley_valid();
    let help_lines = help.stdout();
    assert!(help_lines.iter().any(|l| l["event"] == "schema"
        && l["id"] == "taskalisk.capability_finding"
        && l["version"] == "1.0.0"));
    assert!(help_lines.iter().any(|l| l["event"] == "schema"
        && l["id"] == "taskalisk.capability_audit"
        && l["version"] == "1.0.0"));

    let sample_inv = root().join("tests/fixtures/capability_audit/sample-backlog-inventory.json");
    let sample_run = fixture.run(
        "sample",
        &[
            "audit",
            "--capabilities",
            "--from-inventory",
            sample_inv.to_str().unwrap(),
        ],
    );
    assert_eq!(sample_run.status(), 1, "{}", sample_run.explain());
    sample_run.assert_parley_valid();
    assert_eq!(fixture.gh_log(), "");

    let out = sample_run.stdout();
    let findings: Vec<&Value> = out
        .iter()
        .filter(|l| l["event"] == "capability_finding")
        .collect();
    assert_eq!(findings.len(), 3, "{}", sample_run.explain());
    assert_eq!(findings[0]["rule_id"], "CA-CAP-SATISFIED/1");
    assert_eq!(findings[0]["disposition"], "satisfied");
    assert_eq!(findings[1]["rule_id"], "CA-CAP-MISSING-EDGE/1");
    assert_eq!(findings[1]["disposition"], "missing_edge");
    assert_eq!(findings[2]["rule_id"], "CA-CAP-NO-PROVIDER/1");
    assert_eq!(findings[2]["disposition"], "no_known_provider");
    assert!(findings[2]["candidate_provider"].is_null());
    assert_eq!(
        findings[2]["rejected_candidates"][0]["issue"],
        "example/tasks#3"
    );

    let summary = out
        .iter()
        .find(|l| l["event"] == "capability_audit")
        .unwrap();
    assert_eq!(summary["rule_set"], "taskalisk/capability-audit/1");
    assert_eq!(summary["forge_writes"], 0);
    assert_eq!(summary["coverage"]["complete"], true);
    assert_eq!(
        summary["observed_edges"],
        json!([{"blocker": "example/tasks#1", "dependent": "example/tasks#4"}])
    );
    assert_eq!(
        summary["proposed_edges"],
        json!([{
            "blocker": "example/tasks#2",
            "dependent": "example/tasks#4",
            "edit": "example/tasks#4.blocked_by += example/tasks#2",
            "rule_id": "CA-CAP-MISSING-EDGE/1"
        }])
    );
}

#[test]
fn live_capability_audit_collects_issues_and_active_prs_without_writes() {
    // Verifies live `taskalisk audit --capabilities --repo OWNER/REPO` reads repository
    // metadata, paginated `/issues?state=all`, and open pull requests without mutating GitHub.
    let dir = std::env::temp_dir().join(format!(
        "taskalisk-cap-live-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("bin")).unwrap();
    let dir = dir.canonicalize().unwrap();

    let issue_body = task_body(
        5,
        &[],
        "Enforce signed checkpoints before worker resume.",
        "Worker resume guard.",
        "Requires signed checkpoint authority service.",
        "Unsigned checkpoints fail closed.",
    );
    let issues_payload = json!([
        {
            "number": 5,
            "id": 50005,
            "repository_url": "https://api.github.com/repos/example/tasks",
            "title": "Enforce signed checkpoints",
            "body": issue_body,
            "state": "open",
            "state_reason": null,
            "created_at": "2026-12-01T00:00:00Z",
            "updated_at": "2026-12-01T01:00:00Z",
            "closed_at": null,
            "user": {"login": "alice", "type": "User"},
            "author_association": "OWNER"
        }
    ]);
    let prs_payload = json!([
        {
            "number": 42,
            "isCrossRepository": false,
            "isDraft": true,
            "url": "https://github.com/example/tasks/pull/42",
            "author": {"__typename": "User", "login": "alice"},
            "headRepository": {"name": "tasks"},
            "headRepositoryOwner": {"login": "example"},
            "closingIssuesReferences": [
                {
                    "number": 5,
                    "repository": {
                        "name": "tasks",
                        "owner": {"login": "example"}
                    }
                }
            ]
        }
    ]);
    fs::write(dir.join("issues.json"), issues_payload.to_string()).unwrap();
    fs::write(dir.join("prs.json"), prs_payload.to_string()).unwrap();
    fs::write(dir.join("gh.log"), "").unwrap();

    fixture_executable::write(
        &dir.join("bin/gh"),
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{log}'\ncase \"$*\" in\n  *'api repos/example/tasks/issues'*) cat '{issues}' ;;\n  *'api repos/example/tasks'*) printf '%s\\n' '{{\"id\":4242,\"full_name\":\"example/tasks\"}}' ;;\n  *'pr list'*) cat '{prs}' ;;\n  *) exit 1 ;;\nesac\n",
            log = dir.join("gh.log").display(),
            issues = dir.join("issues.json").display(),
            prs = dir.join("prs.json").display(),
        ),
        0o755,
    );

    let cwd = dir.join("work");
    fs::create_dir_all(&cwd).unwrap();
    let mut path = dir.join("bin").into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());

    let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .current_dir(&cwd)
        .args(["audit", "--capabilities", "--repo", "example/tasks"])
        .env("PATH", path)
        .env("XDG_STATE_HOME", dir.join("xdg"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let run = RunResult { output, cwd };
    assert_eq!(run.status(), 1, "{}", run.explain());
    run.assert_parley_valid();

    let out = run.stdout();
    let finding = out
        .iter()
        .find(|l| l["event"] == "capability_finding")
        .expect("live capability finding");
    assert_eq!(finding["consumer"], "example/tasks#5");
    assert_eq!(finding["consumer_active_prs"], json!(["example/tasks#42"]));
    assert_eq!(finding["disposition"], "no_known_provider");

    let gh_calls = fs::read_to_string(dir.join("gh.log")).unwrap();
    assert!(
        !gh_calls.contains("PATCH"),
        "read-only audit must never PATCH: {gh_calls}"
    );
    assert!(
        !gh_calls.contains("POST"),
        "read-only audit must never POST: {gh_calls}"
    );

    let _ = fs::remove_dir_all(&dir);
}
