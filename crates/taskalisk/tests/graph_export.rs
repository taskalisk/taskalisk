//! RFC 0021 TD05R. Compare the export with real plan stdout and its sidecar.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test diagnostics")]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

const BUNDLE: &str = include_str!("../fixtures/capabilities/plan-replay-v1.json");
const EXPORT: &[&str] = &[
    "--skill-contract",
    "contract.json",
    "graph",
    "export",
    "--from-bundle",
    "bundle.json",
    "--plan",
    "plan.jsonl",
    "--graph",
    "dag.json",
    "--to",
    "verified 雪.json",
];

fn invoke(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .current_dir(dir)
        .env_clear()
        .env("PATH", dir)
        .args(args)
        .output()
        .unwrap()
}

fn rows(stdout: &[u8]) -> Vec<Value> {
    std::str::from_utf8(stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

fn contract(dir: &Path, id: &str) {
    fs::write(
        dir.join("contract.json"),
        json!({
            "contract_version":1,"skill":"taskalisk-explorer","skill_version":"1.0.0",
            "requires":{"taskalisk":"=0.1.0","capabilities":[{"id":id,"version":1}]}
        })
        .to_string(),
    )
    .unwrap();
}

fn capture(bundle: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    contract(dir, "graph.export");
    fs::write(dir.join("bundle.json"), bundle).unwrap();
    let planned = invoke(dir, &["plan", "--offline", "--from-bundle", "bundle.json"]);
    assert_eq!(planned.status.code(), Some(0), "{planned:?}");
    let lines = rows(&planned.stdout);
    let graph = lines.iter().find(|row| row["kind"] == "graph").unwrap();
    fs::copy(graph["path"].as_str().unwrap(), dir.join("dag.json")).unwrap();
    fs::write(dir.join("plan.jsonl"), planned.stdout).unwrap();
    root
}

fn change_plan(dir: &Path, update: impl FnOnce(&mut Vec<Value>)) {
    let path = dir.join("plan.jsonl");
    let mut lines = rows(&fs::read(&path).unwrap());
    update(&mut lines);
    let mut out = String::new();
    for row in lines {
        use std::fmt::Write as _;
        writeln!(out, "{row}").unwrap();
    }
    fs::write(path, out).unwrap();
}

fn refused(dir: &Path) {
    let output = invoke(dir, EXPORT);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(rows(&output.stderr)[0]["code"], "graph.unverified");
    assert!(!dir.join("verified 雪.json").exists());
}

#[test]
fn skill_claim_explorer_export_receipt() {
    for _ in 0..2 {
        let root = capture(BUNDLE);
        let dir = root.path();
        let output = invoke(dir, EXPORT);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let bytes = fs::read(dir.join("verified 雪.json")).unwrap();
        assert_eq!(bytes, fs::read(dir.join("dag.json")).unwrap());
        let graph: Value = serde_json::from_slice(&bytes).unwrap();
        let plan = &rows(&fs::read(dir.join("plan.jsonl")).unwrap())[1];
        assert_eq!(graph["artifact_hash"], plan["artifact_hash"]);
        assert_eq!(graph["critical_path"], plan["metrics"]["critical_path"]);
        assert_eq!(
            graph["critical_path"],
            json!(["example/tasks#1", "example/tasks#2"])
        );
        assert_eq!(
            graph["edges"]["declared"],
            json!([{"from":"example/tasks#1","to":"example/tasks#2"}])
        );
        let receipt = fs::read(
            rows(&output.stdout)[0]["paths"]["receipt"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        let steps = rows(&receipt);
        let detail = steps
            .iter()
            .find(|s| s["detail"]["source_run"].is_string())
            .unwrap();
        assert_eq!(detail["detail"]["sha256"], digest(&bytes));
        assert_eq!(detail["detail"]["bytes"], bytes.len());
        assert_eq!(detail["detail"]["artifact_hash"], plan["artifact_hash"]);
        assert_eq!(detail["detail"]["source_run"], plan["run"]);
    }
}

#[test]
fn refuses_graph_from_another_plan() {
    let root = capture(BUNDLE);
    let other = capture(&BUNDLE.replace("example/tasks", "example/other"));
    fs::copy(other.path().join("dag.json"), root.path().join("dag.json")).unwrap();
    refused(root.path());
}

#[test]
fn refuses_one_byte_change_even_if_json_still_parses() {
    let root = capture(BUNDLE);
    let path = root.path().join("dag.json");
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() = b' ';
    fs::write(path, bytes).unwrap();
    refused(root.path());
}

#[test]
fn refuses_even_a_rehashed_graph_with_a_different_schema() {
    let root = capture(BUNDLE);
    let path = root.path().join("dag.json");
    let altered = fs::read_to_string(&path)
        .unwrap()
        .replace("taskalisk.dag", "othername.dag");
    fs::write(path, &altered).unwrap();
    change_plan(root.path(), |lines| {
        let artifact = lines.iter_mut().find(|s| s["kind"] == "graph").unwrap();
        artifact["bytes"] = json!(altered.len());
        artifact["sha256"] = json!(digest(altered.as_bytes()));
    });
    refused(root.path());
}

#[test]
fn refuses_incomplete_mixed_or_contradictory_run() {
    for kind in [
        "truncate", "status", "mixed", "hash", "size", "digest", "missing", "extra",
    ] {
        let root = capture(BUNDLE);
        change_plan(root.path(), |lines| {
            let index = lines.iter().position(|s| s["kind"] == "graph").unwrap();
            match kind {
                "truncate" => {
                    lines.pop();
                }
                "status" => lines.last_mut().unwrap()["status"] = json!(2),
                "mixed" => lines[index]["run"] = json!("01MASM2T6JGMZ316D83BQM2GES"),
                "hash" => lines[1]["artifact_hash"] = json!("0".repeat(64)),
                "size" => lines[index]["bytes"] = json!(0),
                "digest" => lines[index]["sha256"] = json!("0".repeat(64)),
                "missing" => {
                    lines.remove(2);
                }
                _ => lines.push(lines[0].clone()),
            }
        });
        refused(root.path());
    }
}

#[test]
fn refuses_stale_bundle() {
    let root = capture(BUNDLE);
    fs::write(
        root.path().join("bundle.json"),
        BUNDLE.replace("example/tasks", "example/other"),
    )
    .unwrap();
    refused(root.path());
}

#[test]
fn never_overwrites_a_destination() {
    let root = capture(BUNDLE);
    let path = root.path().join("verified 雪.json");
    fs::write(&path, "original").unwrap();
    let output = invoke(root.path(), EXPORT);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(rows(&output.stderr)[0]["code"], "graph.export_failed");
    assert_eq!(fs::read_to_string(path).unwrap(), "original");
}

#[test]
fn replay_only_contract_cannot_admit_export() {
    let root = tempfile::tempdir().unwrap();
    contract(root.path(), "plan.replay");
    let output = invoke(root.path(), EXPORT);
    assert_eq!(output.status.code(), Some(3));
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        result["missing"],
        json!([{"id":"graph.export","version":1}])
    );
    assert!(!root.path().join(".parley").exists());
}
fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut text, byte| {
            write!(text, "{byte:02x}").unwrap();
            text
        })
}

#[cfg(unix)]
#[test]
fn retention_protects_the_original_sidecar_and_prunes_unrelated_receipts() {
    let root = capture(BUNDLE);
    let dir = root.path();
    let receipts = dir.join(".parley/receipts");
    let lines = rows(&fs::read(dir.join("plan.jsonl")).unwrap());
    let sidecar = lines.iter().find(|row| row["kind"] == "graph").unwrap()["path"]
        .as_str()
        .unwrap();
    for id in 0..50 {
        fs::write(
            receipts.join(format!("{id}.jsonl")),
            "{\"event\":\"receipt.head\",\"tool\":\"taskalisk\"}\n{\"event\":\"end\"}\n",
        )
        .unwrap();
    }
    let mut args = EXPORT.to_vec();
    args[9] = sidecar;
    assert_eq!(invoke(dir, &args).status.code(), Some(0));
    assert_eq!(
        fs::read(sidecar).unwrap(),
        fs::read(dir.join("verified 雪.json")).unwrap()
    );
    let count = fs::read_dir(receipts)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .count();
    assert_eq!(count, 50);
}

#[test]
fn refuses_contradictory_duplicate_status() {
    let root = capture(BUNDLE);
    let path = root.path().join("plan.jsonl");
    let altered = fs::read_to_string(&path)
        .unwrap()
        .replace("\"status\":0", "\"status\":2,\"status\":0");
    fs::write(path, altered).unwrap();
    refused(root.path());
}

#[test]
fn refuses_an_artifact_named_by_a_different_run() {
    let root = capture(BUNDLE);
    change_plan(root.path(), |lines| {
        let artifact = lines.iter_mut().find(|s| s["kind"] == "graph").unwrap();
        artifact["path"] = json!("other-run/dag.json");
    });
    refused(root.path());
}

/// Run the two vectors extracted from the committed Explorer release root.
#[test]
fn explorer_archive_exports_without_a_viewer_and_renders_on_request() {
    let output = Command::new("python3")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args([
            "tests/explorer_archive.py",
            env!("CARGO_BIN_EXE_taskalisk"),
            "HEAD",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
