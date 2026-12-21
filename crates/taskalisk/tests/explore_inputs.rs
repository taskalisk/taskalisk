//! Explorer receipts preserve the files selected by the caller and bind their bytes.
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]

use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const DAG: &str = include_str!(
    "../../../tests/fixtures/render/artifacts/golden-plan-rich--every-status/dag.json"
);
const BUNDLE: &str =
    include_str!("../../../tests/fixtures/render/bundles/golden-plan-rich--every-status.json");
const COMPLETE: &str = "{\"event\":\"receipt.head\",\"tool\":\"taskalisk\"}\n{\"event\":\"end\"}\n";

fn invoke(dir: &Path, args: &[&str]) -> Vec<Value> {
    let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .current_dir(dir)
        .env_clear()
        .env("HOME", dir)
        .args(args)
        .output()
        .expect("taskalisk");
    assert!(output.status.success(), "{output:?}");
    lines(&output.stdout)
}

fn lines(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("Parley line"))
        .collect()
}

fn explore(dir: &Path, args: &[&str]) -> Vec<Value> {
    let command = [&["explore"][..], args, &["--out", "graph.html"]].concat();
    let stdout = invoke(dir, &command);
    let path = stdout[0]["paths"]["receipt"].as_str().expect("receipt");
    lines(&fs::read(path).expect("read receipt"))
}

fn oldest(dir: &Path, text: &str, others: usize) -> PathBuf {
    let receipts = dir.join(".parley/receipts");
    fs::create_dir_all(receipts.join("AA00")).expect("sidecars");
    fs::write(receipts.join("AA00.jsonl"), COMPLETE).expect("old receipt");
    let path = receipts.join("AA00/input.json");
    fs::write(&path, text).expect("selected input");
    for i in 0..others {
        fs::write(receipts.join(format!("ZZ{i:02}.jsonl")), COMPLETE).expect("receipt");
    }
    path
}

#[test]
#[ignore = "pending selected input protection (#608)"]
fn retention_preserves_the_selected_graph() {
    let scratch = tempfile::tempdir().expect("scratch");
    let dir = scratch.path();
    let graph = oldest(dir, DAG, 49);
    explore(dir, &["--dag", graph.to_str().expect("path")]);
    assert_eq!(fs::read_to_string(graph).expect("retained graph"), DAG);
    assert!(!dir.join(".parley/receipts/ZZ00.jsonl").exists());
}

#[test]
#[ignore = "pending selected input protection (#608)"]
fn retention_preserves_the_graph_behind_a_symlink() {
    let scratch = tempfile::tempdir().expect("scratch");
    let dir = scratch.path();
    let graph = oldest(dir, DAG, 49);
    symlink(graph, dir.join("graph.json")).expect("link to graph");
    explore(dir, &["--dag", "graph.json"]);
    assert_eq!(fs::read_to_string(dir.join("graph.json")).unwrap(), DAG);
}

fn guide(hash: &Value) -> String {
    json!({
        "author": "planner", "objective": "unblock work", "artifact_hash": hash,
        "steps": [{"id": "flyingrobots/echo#5", "why": "on the critical path"}]
    })
    .to_string()
}

#[test]
#[ignore = "pending selected input protection (#608)"]
fn nested_plan_retention_preserves_the_guide() {
    let original = tempfile::tempdir().expect("original plan");
    fs::write(original.path().join("bundle.json"), BUNDLE).unwrap();
    let plan = invoke(original.path(), &["plan", "--from-bundle", "bundle.json"]);
    let guide = guide(&plan[1]["artifact_hash"]);
    let scratch = tempfile::tempdir().expect("scratch");
    let dir = scratch.path();
    fs::write(dir.join("bundle.json"), BUNDLE).unwrap();
    // 49 complete receipts, then explore opens receipt 50 and plan opens 51.
    let path = oldest(dir, &guide, 48);
    symlink(&path, dir.join("guide.json")).expect("link to guide");
    explore(dir, &["--bundle", "bundle.json", "--guide", "guide.json"]);
    assert_eq!(fs::read_to_string(path).expect("retained guide"), guide);
}

fn digest(text: &str) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(text.as_bytes()) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

#[test]
#[ignore = "pending selected input protection (#608)"]
fn receipt_binds_each_role_to_its_own_input_bytes() {
    let scratch = tempfile::tempdir().expect("scratch");
    let dir = scratch.path();
    let graph: Value = serde_json::from_str(DAG).unwrap();
    let guide = guide(&graph["artifact_hash"]);
    fs::write(dir.join("dag.json"), DAG).unwrap();
    fs::write(dir.join("guide.json"), &guide).unwrap();
    let receipt = explore(dir, &["--dag", "dag.json", "--guide", "guide.json"]);
    let inputs = receipt
        .iter()
        .find(|line| line["event"] == "receipt.inputs")
        .expect("input digests");
    assert_eq!(
        inputs["inputs"],
        json!([
            {"path":"dag.json", "role":"graph", "sha256":digest(DAG)},
            {"path":"guide.json", "role":"guide", "sha256":digest(&guide)}
        ])
    );
    assert!(inputs["inv"].is_string());
    assert_eq!(receipt[0]["resolved"]["what_if"], false);
}

#[test]
#[ignore = "pending selected input protection (#608)"]
fn changing_input_bytes_at_the_same_path_changes_inv() {
    let scratch = tempfile::tempdir().expect("scratch");
    let dir = scratch.path();
    let inv = |text: &str| {
        fs::write(dir.join("dag.json"), text).unwrap();
        let receipt = explore(dir, &["--dag", "dag.json"]);
        receipt
            .iter()
            .find_map(|line| line["inv"].as_str())
            .expect("inv")
            .to_owned()
    };
    let first = inv(DAG);
    fs::rename(dir.join("graph.html"), dir.join("first.html")).unwrap();
    // JSON whitespace changes the consumed bytes without changing the graph.
    assert_ne!(first, inv(&format!("{DAG}\n")));
}
