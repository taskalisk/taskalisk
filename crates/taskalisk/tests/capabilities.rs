//! RC-3 TD02: catalog discovery and real offline replay of its behavioral vector.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const BUNDLE: &str = include_str!("../fixtures/capabilities/plan-replay-v1.json");

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .current_dir(dir)
        .env_clear()
        .env("PATH", dir)
        .args(args)
        .output()
        .expect("taskalisk runs")
}

fn successful_lines(output: &Output) -> Vec<Value> {
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<Value> = std::str::from_utf8(&output.stdout)
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON Lines"))
        .collect();
    assert_eq!(lines.last().expect("run end")["status"], 0);
    lines
}

fn line<'a>(lines: &'a [Value], schema: &str) -> &'a Value {
    lines
        .iter()
        .find(|row| row["_schema"]["id"] == schema)
        .expect("result line")
}

fn catalog(dir: &Path) -> Value {
    let output = run(dir, &["capabilities", "--json"]);
    let lines = successful_lines(&output);
    validate(&output.stdout);
    line(&lines, "taskalisk.capabilities").clone()
}

fn validate(bytes: &[u8]) {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let mut validator = Command::new("python3")
        .current_dir(tests)
        .arg("validate_lines.py")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("Parley validator runs");
    validator
        .stdin
        .take()
        .expect("stdin")
        .write_all(bytes)
        .expect("write lines");
    let result = validator.wait_with_output().expect("validator exits");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
}

/// The directed edge in the fixture makes only the upstream task runnable.
/// Check the operation's plan and its independently read artifact, not help.
fn replay(bundle: &str) -> Value {
    let scratch = tempfile::tempdir().expect("a fresh fixture directory");
    let path = scratch.path().join("bundle.json");
    fs::write(&path, bundle).expect("fixture written");
    let output = run(
        scratch.path(),
        &["plan", "--offline", "--from-bundle", "bundle.json"],
    );
    let lines = successful_lines(&output);
    let plan = line(&lines, "taskalisk.plan");
    assert_eq!(plan["ok"], true);
    assert_eq!(plan["frontier"], json!(["example/tasks#1"]));
    let artifact = lines
        .iter()
        .find(|row| row["_schema"]["id"] == "taskalisk.artifact" && row["kind"] == "graph")
        .expect("graph artifact");
    let graph: Value = serde_json::from_slice(
        &fs::read(artifact["path"].as_str().expect("path")).expect("read graph"),
    )
    .expect("graph JSON");
    assert_eq!(
        graph["edges"]["declared"],
        json!([{"from": "example/tasks#1", "to": "example/tasks#2"}])
    );
    assert_eq!(graph["artifact_hash"], plan["artifact_hash"]);
    assert_eq!(fs::read_to_string(path).expect("original input"), bundle);
    graph
}

fn refuses_altered_output(args: &[&str], placeholder: &str) {
    let tmp = tempfile::tempdir().expect("temporary working directory");
    let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .current_dir(tmp.path())
        .env_clear()
        .env("GH_TOKEN", placeholder)
        .args(args)
        .output()
        .expect("catalog invocation");
    assert_eq!(output.status.code(), Some(2), "{args:?}");
    let diagnostics = String::from_utf8(output.stderr).expect("UTF-8 diagnostic");
    assert!(
        diagnostics.contains("catalog.redaction_required"),
        "{diagnostics}"
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8");
    for record in stdout.lines() {
        let value: Value = serde_json::from_str(record).expect("JSON line");
        assert_ne!(value["_schema"]["id"], "taskalisk.capabilities");
        assert_ne!(value["id"], "taskalisk.capabilities");
        assert_ne!(value["name"], "capabilities");
    }
}

#[test]
fn refusal_code_remains_valid_when_its_own_text_would_be_redacted() {
    for (args, secret, second, code) in [
        (
            vec!["capabilities", "--help"],
            "catalog",
            "plan.replay",
            "output.masked",
        ),
        (
            vec!["capabilities", "--json"],
            "catalog.redaction_required",
            "plan.replay",
            "output.masked",
        ),
        (vec!["--help"], "catalog", "output.masked", "3.3"),
    ] {
        let tmp = tempfile::tempdir().expect("temporary working directory");
        let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
            .current_dir(tmp.path())
            .env_clear()
            .env("GH_TOKEN", secret)
            .env("GITHUB_TOKEN", second)
            .env("GH_ENTERPRISE_TOKEN", "1.1")
            .env("GITHUB_ENTERPRISE_TOKEN", "2.2")
            .args(args)
            .output()
            .expect("catalog invocation");
        assert_eq!(output.status.code(), Some(2));
        validate(&output.stderr);
        let error: Value = serde_json::from_slice(&output.stderr).expect("one error record");
        assert_eq!(error["code"], code);
        assert!(!String::from_utf8_lossy(&output.stderr).contains(secret));
        let dir = tmp.path().join(".parley/receipts");
        let receipt = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
        let contents = fs::read(receipt).unwrap();
        validate(&contents);
        assert!(
            std::str::from_utf8(&contents)
                .unwrap()
                .lines()
                .any(|s| serde_json::from_str::<Value>(s).unwrap() == error)
        );
    }
}

#[test]
fn refuse_redacted_catalog_id() {
    refuses_altered_output(&["capabilities", "--json"], "plan.replay");
}

#[test]
fn refuse_redacted_replay_fixture() {
    refuses_altered_output(&["capabilities"], "issue-dag-observations/1");
}

#[test]
fn refuse_redacted_capabilities_help_schema() {
    refuses_altered_output(&["capabilities", "--help"], "taskalisk.capabilities");
}

#[test]
fn refuse_redacted_catalog_schema_in_global_help() {
    refuses_altered_output(&["--help"], "taskalisk.capabilities");
}

#[test]
fn replay_fixture_has_the_declared_frontier_and_edge() {
    assert_eq!(replay(BUNDLE), replay(BUNDLE));
}

#[test]
fn skill_claim_capabilities_lines() {
    let tmp = tempfile::tempdir().expect("temporary directory");
    let result = catalog(tmp.path());
    assert_eq!(result["_schema"]["version"], "1.0.0");
    assert_eq!(result["catalog_version"], 1);
    assert_eq!(result["binary_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        result["binary_schema_digest"]
            .as_str()
            .expect("SDL digest")
            .len(),
        64
    );
    let pairs = result["capabilities"].as_array().expect("pairs");
    let pair = pairs
        .iter()
        .find(|p| p["id"] == "plan.replay" && p["version"] == 1)
        .expect("supported replay pair");
    assert_eq!(pair["deprecated"], false);
    let fixture = &pair["fixtures"][0];
    let bundle = fixture["bundle_json"].as_str().expect("published bundle");
    assert_eq!(bundle, BUNDLE);
    assert_eq!(fixture["expected_exit"], 0);
    assert_eq!(fixture["expected_frontier"], json!(["example/tasks#1"]));
    assert_eq!(
        fixture["expected_edges"],
        json!([{"from": "example/tasks#1", "to": "example/tasks#2"}])
    );
    assert_eq!(replay(bundle), replay(bundle));
}

#[test]
fn catalog_does_not_advertise_unimplemented_revisions_or_operations() {
    let tmp = tempfile::tempdir().expect("temporary directory");
    let result = catalog(tmp.path());
    let pairs = result["capabilities"].as_array().expect("pairs");
    // RFC-0021: a new revision never implies support for another revision.
    assert_eq!(pairs.len(), 4);
    assert_eq!(pairs[1]["fixtures"], pairs[2]["fixtures"]);
    for (pair, id) in pairs.iter().zip([
        "execute.preflight",
        "graph.export",
        "plan.replay",
        "templates.install",
    ]) {
        assert_eq!(pair["id"], id);
        assert_eq!(pair["version"], 1);
    }
    let preflight = &pairs[0];
    assert_eq!(
        preflight["operation"],
        "execute --dry-run --offline --from-bundle FILE --approved-body ISSUE=SHA256"
    );
    assert_eq!(preflight["fixtures"][0]["bundle_json"], BUNDLE);
    for version in [0, 2, u32::MAX] {
        assert!(
            !pairs
                .iter()
                .any(|p| p["id"] == "plan.replay" && p["version"] == version)
        );
    }
}

#[test]
fn capability_help_publishes_the_packaged_schema_and_invalid_flags_fail() {
    let tmp = tempfile::tempdir().expect("temporary directory");
    let output = run(tmp.path(), &["capabilities", "--help"]);
    let lines = successful_lines(&output);
    validate(&output.stdout);
    let description = lines
        .iter()
        .find(|row| row["event"] == "schema" && row["id"] == "taskalisk.capabilities")
        .expect("catalog schema");
    let schema: Value = serde_json::from_str(include_str!(
        "../generated/capabilities/taskalisk.capabilities.schema.json"
    ))
    .expect("generated schema");
    assert_eq!(description["schema"], schema);
    assert_eq!(
        include_str!("../generated/capabilities/taskalisk.capabilities.schema.json"),
        include_str!("../../../skills/taskalisk/schemas/taskalisk.capabilities.schema.json")
    );
    let output = run(tmp.path(), &["capabilities", "--unexpected"]);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout, [] as [u8; 0]);
    validate(&output.stderr);
}
