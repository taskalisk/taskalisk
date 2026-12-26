//! TD05Q. Compare the isolated decision with the independently replayed batch.

use super::{
    BUNDLE, FLAG, REPLAY, admitted, binary, contract, digest, fixture, lines, refused, snapshot,
};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;

const FIRST: &str = "example/tasks#1";
const SECOND: &str = "example/tasks#2";

fn command(dir: &Path, task: &str) -> Command {
    let captured: Value = serde_json::from_slice(BUNDLE).unwrap();
    let body = captured["observations"]["issues"][task]["value"]["body"]["value"]["text"]
        .as_str()
        .unwrap();
    command_with_digest(dir, task, &digest(body.as_bytes()))
}

fn command_with_digest(dir: &Path, task: &str, approved: &str) -> Command {
    let mut cmd = binary(dir);
    cmd.args([
        FLAG,
        "execute",
        "--dry-run",
        "--offline",
        "--from-bundle",
        "bundle.json",
        "--approved-body",
    ])
    .arg(format!("{task}={approved}"));
    cmd
}

fn decision(task: &str, changed: bool, status: i32) -> Value {
    let input = contract("=0.1.0", &["execute.preflight"]);
    let root = fixture(&input);
    let dir = root.path();
    let mut bundle: Value = serde_json::from_slice(BUNDLE).unwrap();
    let text = &mut bundle["observations"]["issues"][task]["value"]["body"]["value"]["text"];
    if changed {
        *text = json!(format!("{}\nChanged scope.\n", text.as_str().unwrap()));
    }
    let body_digest = digest(text.as_str().unwrap().as_bytes());
    let bytes = serde_json::to_vec(&bundle).unwrap();
    fs::write(dir.join("bundle.json"), &bytes).unwrap();
    let control = fixture(&input);
    fs::write(control.path().join("bundle.json"), &bytes).unwrap();
    let plan = binary(control.path()).args(REPLAY).output().unwrap();
    assert!(plan.status.success());
    let results = lines(&plan.stdout);
    let baseline = results.iter().find(|row| row["event"] == "plan").unwrap();
    assert_eq!(baseline["batch"], json!([FIRST]));
    let before = snapshot(dir);
    let output = command(dir, task).output().unwrap();
    let stdout = admitted(&output, &input, status);
    let mut after = snapshot(dir);
    let run_id = stdout[0]["run"].as_str().unwrap();
    for relative in [
        ".parley",
        ".parley/.gitignore",
        ".parley/receipts",
        &format!(".parley/receipts/{run_id}.jsonl"),
    ] {
        assert!(after.remove(&dir.join(relative)).is_some(), "{relative}");
    }
    assert_eq!(before, after);
    if status != 0 {
        assert_eq!(lines(&output.stderr)[0]["code"], "preflight.ineligible");
    }
    let receipt = lines(&fs::read(stdout[0]["paths"]["receipt"].as_str().unwrap()).unwrap());
    assert_eq!(receipt[0]["effects"]["network"], false);
    assert_eq!(receipt[0]["effects"]["writes"], json!([]));
    let inputs = receipt
        .iter()
        .find(|row| row["event"] == "receipt.inputs")
        .unwrap();
    assert_eq!(inputs["inputs"][0]["sha256"], digest(&bytes));
    let decisions: Vec<_> = receipt
        .iter()
        .filter_map(|row| row["detail"].get("preflight"))
        .collect();
    assert_eq!(decisions.len(), 1);
    let result = decisions[0];
    assert_eq!(result["issue"], task);
    assert_eq!(result["artifact_hash"], baseline["artifact_hash"]);
    assert_eq!(result["body_sha256"], body_digest);
    assert_eq!(result["approved_sha256"] == body_digest, !changed);
    assert_eq!(result["authorizes_launch"], false);
    assert_eq!(result["eligible"], status == 0);
    result.clone()
}

#[test]
fn captured_batch_member_matches_the_approved_body() {
    assert_eq!(decision(FIRST, false, 0)["reason"], Value::Null);
}

#[test]
fn changed_body_requires_reapproval_even_if_the_batch_is_unchanged() {
    assert_eq!(decision(FIRST, true, 2)["reason"], "needs-reapproval");
}

#[test]
fn matching_digest_cannot_override_a_prerequisite() {
    assert_eq!(
        decision(SECOND, false, 2)["reason"],
        "waiting-on-prerequisite"
    );
}

#[test]
fn replay_contract_cannot_check_eligibility() {
    let root = fixture(&contract("=0.1.0", &["plan.replay"]));
    let result = refused(root.path(), &mut command(root.path(), FIRST), 3);
    assert_eq!(
        result["missing"],
        json!([{"id":"execute.preflight","version":1}])
    );
}

#[test]
fn refuses_a_mixed_live_request_before_dispatch() {
    let root = fixture(&contract("=0.1.0", &["execute.preflight"]));
    refused(
        root.path(),
        command(root.path(), FIRST).args(["--config-dir", "."]),
        5,
    );
}

#[test]
fn a_capture_with_incomplete_observations_has_no_eligibility_decision() {
    let input = contract("=0.1.0", &["execute.preflight"]);
    let root = fixture(&input);
    let mut bundle: Value = serde_json::from_slice(BUNDLE).unwrap();
    bundle["observations"]["issues"]
        .as_object_mut()
        .unwrap()
        .remove(FIRST);
    fs::write(
        root.path().join("bundle.json"),
        serde_json::to_vec(&bundle).unwrap(),
    )
    .unwrap();
    let output = command(root.path(), FIRST).output().unwrap();
    let stdout = admitted(&output, &input, 2);
    let receipt = lines(&fs::read(stdout[0]["paths"]["receipt"].as_str().unwrap()).unwrap());
    assert!(
        receipt
            .iter()
            .all(|row| row["detail"].get("preflight").is_none())
    );
    assert_eq!(lines(&output.stderr)[0]["code"], "bundle.incomplete");
}

#[test]
fn invocation_identity_distinguishes_approval_only_changes() {
    let input = contract("=0.1.0", &["execute.preflight"]);
    let root = fixture(&input);
    let observe = |approved: &str, status: i32, reason: Value| {
        let output = command_with_digest(root.path(), FIRST, approved)
            .output()
            .unwrap();
        let stdout = admitted(&output, &input, status);
        let receipt = lines(&fs::read(stdout[0]["paths"]["receipt"].as_str().unwrap()).unwrap());
        let decision = receipt
            .iter()
            .find_map(|row| row["detail"].get("preflight"))
            .unwrap();
        assert_eq!(decision["eligible"], status == 0);
        assert_eq!(decision["reason"], reason);
        assert_eq!(decision["approved_sha256"], approved);
        let inputs = receipt
            .iter()
            .find(|row| row["event"] == "receipt.inputs")
            .unwrap();
        assert_eq!(inputs["inputs"][0]["sha256"], digest(BUNDLE));
        inputs["inv"].as_str().unwrap().to_owned()
    };
    let digest = "560b51b390e766bb5d7238535e272611008955b4fbe684b4e9d626c706c1ba37";
    let stale = digest.replacen('5', "6", 1);
    let eligible = observe(digest, 0, Value::Null);
    assert_eq!(eligible, observe(digest, 0, Value::Null));
    assert_ne!(eligible, observe(&stale, 2, json!("needs-reapproval")));
}
