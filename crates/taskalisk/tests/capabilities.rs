//! RC-3 TD02: catalog discovery and real offline replay of its behavioral vector.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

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
    let lines = successful_lines(&run(dir, &["capabilities", "--json"]));
    line(&lines, "taskalisk.capabilities").clone()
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

#[test]
fn replay_fixture_has_the_declared_frontier_and_edge() {
    assert_eq!(replay(BUNDLE), replay(BUNDLE));
}

#[test]
#[ignore = "TD02 RED: capabilities command is absent"]
fn catalog_exposes_a_replay_pair_and_executable_fixture() {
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
    assert_eq!(replay(bundle), replay(bundle));
}

#[test]
#[ignore = "TD02 RED: capabilities command is absent"]
fn catalog_does_not_advertise_unimplemented_revisions_or_operations() {
    let tmp = tempfile::tempdir().expect("temporary directory");
    let result = catalog(tmp.path());
    let pairs = result["capabilities"].as_array().expect("pairs");
    // RFC-0021: a new revision never implies support for another revision.
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0]["id"], "plan.replay");
    assert_eq!(pairs[0]["version"], 1);
    for version in [0, 2, u32::MAX] {
        assert!(
            !pairs
                .iter()
                .any(|p| p["id"] == "plan.replay" && p["version"] == version)
        );
    }
    assert!(!pairs.iter().any(|p| p["id"] == "graph.export"));
}
