//! RFC-0021 TD03 standalone compatibility decisions and receipt binding.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;

fn contract(range: &str, pairs: Value) -> Value {
    json!({"contract_version": 1, "skill": "taskalisk", "skill_version": "1.2.0", "requires": {"taskalisk": range, "capabilities": pairs}})
}

fn supported() -> Value {
    json!([{"id":"plan.replay", "version":1}])
}
fn missing() -> Value {
    json!([{"id":"z.unknown", "version":2}, {"id":"plan.replay", "version":2}])
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            write!(hex, "{byte:02x}").unwrap();
            hex
        })
}

fn lines(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn check(dir: &Path, args: &[&str], expected_exit: i32, expected_status: &str) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .current_dir(dir)
        .env_clear()
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(expected_exit),
        "RFC-0021 decision table: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = lines(&output.stdout);
    let results: Vec<_> = stdout
        .iter()
        .filter(|row| row["_schema"]["id"] == "parley.compat")
        .collect();
    assert_eq!(results.len(), 1, "one compatibility result");
    let result = results[0];
    assert_eq!(result["_schema"]["version"], "1.0.0");
    assert_eq!(result["status"], expected_status);
    assert_eq!(result["compatible"], expected_exit == 0);
    assert_eq!(stdout.len(), 1, "standalone compatibility receipt");
    assert!(
        !dir.join(".parley").exists(),
        "standalone check has no disk receipt"
    );
    let diagnostics = lines(&output.stderr);
    assert_eq!(diagnostics.is_empty(), expected_exit == 0);
    if expected_status == "compatible" {
        assert_eq!(result["remediation"], Value::Null);
    } else {
        assert!(!result["remediation"].as_str().unwrap().is_empty());
    }
    result.clone()
}

fn evaluate(range: &str, pairs: Value, exit: i32, status: &str) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let input = serde_json::to_vec_pretty(&contract(range, pairs)).unwrap();
    fs::write(dir.path().join("contract.json"), &input).unwrap();
    let result = check(
        dir.path(),
        &["compat", "--contract", "contract.json"],
        exit,
        status,
    );
    assert_eq!(result["skill"], "taskalisk");
    assert_eq!(result["skill_version"], "1.2.0");
    assert_eq!(result["binary_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(result["required_range"], range);
    assert_eq!(result["contract_digest"], digest(&input));
    assert_eq!(result["binary_schema_digest"].as_str().unwrap().len(), 64);
    assert_eq!(result["deprecated_pairs"], json!([]));
    result
}

#[test]
#[ignore = "TD03 RED checkpoint; enable in implementation commit"]
fn compatible_contract_has_both_checks_true() {
    let result = evaluate(" >=0.0.1, < 1.0.0 ", supported(), 0, "compatible");
    assert_eq!(result["version_ok"], true);
    assert_eq!(result["capabilities_ok"], true);
    assert_eq!(result["missing"], json!([]));
}

#[test]
#[ignore = "TD03 RED checkpoint; enable in implementation commit"]
fn binary_range_failure_exits_two() {
    let result = evaluate("=999.0.0", supported(), 2, "incompatible");
    assert_eq!(result["version_ok"], false);
    assert_eq!(result["capabilities_ok"], true);
}

#[test]
#[ignore = "TD03 RED checkpoint; enable in implementation commit"]
fn capability_failure_exits_three_with_sorted_pairs() {
    let result = evaluate("=0.1.0", missing(), 3, "incompatible");
    assert_eq!(result["version_ok"], true);
    assert_eq!(result["capabilities_ok"], false);
    assert_eq!(
        result["missing"],
        json!([{"id":"plan.replay","version":2},{"id":"z.unknown","version":2}])
    );
}

#[test]
#[ignore = "TD03 RED checkpoint; enable in implementation commit"]
fn both_checks_failing_exits_four() {
    let result = evaluate("=999.0.0", missing(), 4, "incompatible");
    assert_eq!(result["version_ok"], false);
    assert_eq!(result["capabilities_ok"], false);
}

#[test]
#[ignore = "TD03 RED checkpoint; enable in implementation commit"]
fn invalid_range_does_not_compare() {
    let dir = tempfile::tempdir().unwrap();
    let input = serde_json::to_vec(&contract("^0.1.0", supported())).unwrap();
    fs::write(dir.path().join("contract.json"), &input).unwrap();
    let result = check(
        dir.path(),
        &["compat", "--contract", "contract.json"],
        5,
        "invalid_request",
    );
    assert_eq!(result["version_ok"], Value::Null);
    assert_eq!(result["capabilities_ok"], Value::Null);
    assert_eq!(result["contract_digest"], digest(&input));
}

#[test]
#[ignore = "TD03 RED checkpoint; enable in implementation commit"]
fn duplicate_keys_are_invalid_before_comparison() {
    let dir = tempfile::tempdir().unwrap();
    let input = br#"{"contract_version":1,"skill":"taskalisk","skill_version":"1.2.0","requires":{"taskalisk":"=0.1.0","capabilities":[{"id":"plan.replay","version":1,"version":2}]}}"#;
    fs::write(dir.path().join("contract.json"), input).unwrap();
    let result = check(
        dir.path(),
        &["compat", "--contract", "contract.json"],
        5,
        "invalid_request",
    );
    assert_eq!(result["version_ok"], Value::Null);
    assert_eq!(result["capabilities_ok"], Value::Null);
    assert_eq!(result["contract_digest"], digest(input));
}

#[test]
#[ignore = "TD03 RED checkpoint; enable in implementation commit"]
fn missing_argument_is_invalid_with_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let result = check(dir.path(), &["compat", "--contract"], 5, "invalid_request");
    assert_eq!(result["contract_digest"], Value::Null);
    assert_eq!(result["version_ok"], Value::Null);
    assert_eq!(result["capabilities_ok"], Value::Null);
}

#[test]
#[ignore = "TD03 RED checkpoint; enable in implementation commit"]
fn unreadable_contract_is_indeterminate() {
    let dir = tempfile::tempdir().unwrap();
    let result = check(
        dir.path(),
        &["compat", "--contract", "missing.json"],
        6,
        "indeterminate",
    );
    assert_eq!(result["contract_digest"], Value::Null);
    assert_eq!(result["version_ok"], Value::Null);
    assert_eq!(result["capabilities_ok"], Value::Null);
}
