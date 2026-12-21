//! RFC-0021 TD03 standalone compatibility decisions and receipt binding.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

fn contract(range: &str, pairs: &Value) -> Value {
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

fn validate(bytes: &[u8]) {
    let mut validator = Command::new("python3")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests"))
        .arg("validate_lines.py")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    validator.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = validator.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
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
    validate(&output.stdout);
    if !output.stderr.is_empty() {
        validate(&output.stderr);
    }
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
    for diagnostic in diagnostics {
        assert_eq!(diagnostic["_schema"]["id"], "parley.error");
        assert_eq!(diagnostic["run"], result["run"]);
        assert_eq!(diagnostic["remedy"], result["remediation"]);
    }
    assert_eq!(result.as_object().unwrap().len(), 18);
    if expected_status == "compatible" {
        assert_eq!(result["remediation"], Value::Null);
    } else {
        assert_ne!(result["remediation"].as_str().unwrap(), "");
    }
    result.clone()
}

fn evaluate(range: &str, pairs: &Value, exit: i32, status: &str) -> Value {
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
fn skill_claim_compat_lines() {
    let result = evaluate(" >=0.0.1, < 1.0.0 ", &supported(), 0, "compatible");
    assert_eq!(result["version_ok"], true);
    assert_eq!(result["capabilities_ok"], true);
    assert_eq!(result["missing"], json!([]));
}

#[test]
fn binary_range_failure_exits_two() {
    let result = evaluate("=999.0.0", &supported(), 2, "incompatible");
    assert_eq!(result["version_ok"], false);
    assert_eq!(result["capabilities_ok"], true);
}

#[test]
fn capability_failure_exits_three_with_sorted_pairs() {
    let result = evaluate("=0.1.0", &missing(), 3, "incompatible");
    assert_eq!(result["version_ok"], true);
    assert_eq!(result["capabilities_ok"], false);
    assert_eq!(
        result["missing"],
        json!([{"id":"plan.replay","version":2},{"id":"z.unknown","version":2}])
    );
}

#[test]
fn both_checks_failing_exits_four() {
    let result = evaluate("=999.0.0", &missing(), 4, "incompatible");
    assert_eq!(result["version_ok"], false);
    assert_eq!(result["capabilities_ok"], false);
}

#[test]
fn invalid_range_does_not_compare() {
    let dir = tempfile::tempdir().unwrap();
    let input = serde_json::to_vec(&contract("^0.1.0", &supported())).unwrap();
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
fn missing_argument_is_invalid_with_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let result = check(dir.path(), &["compat", "--contract"], 5, "invalid_request");
    assert_eq!(result["contract_digest"], Value::Null);
    assert_eq!(result["version_ok"], Value::Null);
    assert_eq!(result["capabilities_ok"], Value::Null);
}

#[test]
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

#[test]
fn invalid_shapes_are_rejected_before_evaluation() {
    let base = contract("=0.1.0", &supported());
    let mut invalid = Vec::new();
    for (key, value) in [
        ("contract_version", json!(2)),
        ("skill", json!("Invalid")),
        ("skill_version", json!("01.2.0")),
        ("extra", json!(true)),
    ] {
        let mut candidate = base.clone();
        candidate[key] = value;
        invalid.push(candidate);
    }
    for pairs in [
        json!([]),
        json!([{"id":"plan.replay","version":0}]),
        json!([{"id":"plan.replay","version":1.0}]),
        json!([{"id":"plan.replay","version":1},{"id":"plan.replay","version":2}]),
        json!([{"id":"plan.replay","version":1,"extra":0}]),
    ] {
        invalid.push(contract("=0.1.0", &pairs));
    }
    for range in [
        "",
        ">=9.9.9, garbage",
        "=0.1.0,",
        "=0.1.0\t",
        "0.1.0",
        "=0.01.0",
        "=0.1.0+meta",
        "<=0.1.0-rc.1",
    ] {
        invalid.push(contract(range, &supported()));
    }
    for candidate in invalid {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("contract.json"), candidate.to_string()).unwrap();
        let result = check(
            dir.path(),
            &["compat", "--contract", "contract.json"],
            5,
            "invalid_request",
        );
        for field in [
            "version_ok",
            "capabilities_ok",
            "missing",
            "deprecated_pairs",
        ] {
            assert_eq!(result[field], Value::Null, "{candidate}");
        }
    }
}

#[test]
fn malformed_json_and_invalid_utf8_have_exact_byte_digests() {
    for input in [b"{\"skill\":\"\xff\"}".as_slice(), b"{".as_slice()] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("contract.json"), input).unwrap();
        let result = check(
            dir.path(),
            &["compat", "--contract", "contract.json"],
            5,
            "invalid_request",
        );
        assert_eq!(result["contract_digest"], digest(input));
        assert_eq!(result["skill"], Value::Null);
    }
}

#[test]
fn invalid_arguments_never_read_a_contract() {
    for args in [
        vec!["compat"],
        vec!["compat", "--bogus"],
        vec![
            "compat",
            "--contract",
            "missing.json",
            "--contract",
            "also-missing.json",
        ],
        vec!["compat", "--contract", "--help"],
    ] {
        let dir = tempfile::tempdir().unwrap();
        let result = check(dir.path(), &args, 5, "invalid_request");
        assert_eq!(result["contract_digest"], Value::Null);
        assert_eq!(result["version_ok"], Value::Null);
    }
}

#[test]
fn nonregular_contract_path_is_indeterminate() {
    let dir = tempfile::tempdir().unwrap();
    let result = check(
        dir.path(),
        &["compat", "--contract", "."],
        6,
        "indeterminate",
    );
    assert_eq!(result["contract_digest"], Value::Null);
}

#[test]
fn help_and_schema_publish_the_standalone_wire_descriptions() {
    let dir = tempfile::tempdir().unwrap();
    for flag in ["--help", "--schema"] {
        let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
            .current_dir(dir.path())
            .env_clear()
            .args(["compat", flag])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stderr, [] as [u8; 0]);
        validate(&output.stdout);
        let lines = lines(&output.stdout);
        for (id, text) in [
            (
                "parley.compat",
                include_str!("../generated/capabilities/parley.compat.schema.json"),
            ),
            (
                "taskalisk.skill_contract",
                include_str!("../generated/capabilities/taskalisk.skill_contract.schema.json"),
            ),
        ] {
            let actual = lines
                .iter()
                .find(|line| line["event"] == "schema" && line["id"] == id)
                .unwrap();
            assert_eq!(
                actual["schema"],
                serde_json::from_str::<Value>(text).unwrap()
            );
        }
        assert!(!dir.path().join(".parley").exists());
    }
    assert_eq!(
        include_str!("../generated/capabilities/parley.compat.schema.json"),
        include_str!("../../../skills/taskalisk/schemas/parley.compat.schema.json")
    );
}

#[test]
fn catalog_and_compatibility_report_identical_binary_identity() {
    let catalog_dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .current_dir(catalog_dir.path())
        .env_clear()
        .args(["capabilities", "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let lines = lines(&output.stdout);
    let catalog = lines
        .iter()
        .find(|line| line["event"] == "capabilities")
        .unwrap();
    let checked = evaluate("=0.1.0", &supported(), 0, "compatible");
    assert_eq!(
        catalog["binary_schema_digest"],
        checked["binary_schema_digest"]
    );
}

#[test]
fn credential_collision_with_a_required_id_is_indeterminate_and_never_leaks_it() {
    let dir = tempfile::tempdir().unwrap();
    let input = contract("=0.1.0", &json!([{"id":"synthetic.secret","version":1}])).to_string();
    fs::write(dir.path().join("contract.json"), &input).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .current_dir(dir.path())
        .env_clear()
        .env("GH_TOKEN", "synthetic.secret")
        .args(["compat", "--contract", "contract.json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(6));
    validate(&output.stdout);
    validate(&output.stderr);
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["status"], "indeterminate");
    assert_eq!(result["compatible"], false);
    assert_eq!(result["contract_digest"], digest(input.as_bytes()));
    assert_eq!(result["missing"], Value::Null);
    for stream in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(stream).contains("synthetic.secret"));
    }
}

fn reject_positional_object(candidate: Value) {
    let dir = tempfile::tempdir().unwrap();
    let bytes = serde_json::to_vec_pretty(&candidate).unwrap();
    fs::write(dir.path().join("contract.json"), &bytes).unwrap();
    let result = check(
        dir.path(),
        &["compat", "--contract", "contract.json"],
        5,
        "invalid_request",
    );
    assert_eq!(result["contract_digest"], digest(&bytes));
    for field in [
        "version_ok",
        "capabilities_ok",
        "missing",
        "deprecated_pairs",
    ] {
        assert_eq!(result.get(field), Some(&Value::Null), "{field}");
    }
}

#[test]
#[ignore = "TD03 R-1 red checkpoint for issue 614"]
fn positional_root_is_invalid() {
    let base = contract("=0.1.0", &supported());
    reject_positional_object(json!([1, "taskalisk", "1.2.0", base["requires"]]));
}

#[test]
#[ignore = "TD03 R-1 red checkpoint for issue 614"]
fn positional_requires_is_invalid() {
    let mut base = contract("=0.1.0", &supported());
    base["requires"] = json!(["=0.1.0", supported()]);
    reject_positional_object(base);
}

#[test]
#[ignore = "TD03 R-1 red checkpoint for issue 614"]
fn positional_supported_pair_is_invalid() {
    reject_positional_object(contract("=0.1.0", &json!([["plan.replay", 1]])));
}

#[test]
#[ignore = "TD03 R-1 red checkpoint for issue 614"]
fn positional_missing_pair_is_invalid() {
    reject_positional_object(contract("=0.1.0", &json!([["plan.replay", 2]])));
}
