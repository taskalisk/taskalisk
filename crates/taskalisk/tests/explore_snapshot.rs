//! Offline graph snapshots, migrated from the Explorer script's CLI tests.
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]

use std::fmt::Write as _;
use std::fs;
use std::process::Command;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const A: &str = "sample/demo#1";
const B: &str = "sample/tools#1";
const C: &str = "sample/demo#2";
const D: &str = "sample/demo#3";
const TITLE: &str = "Work on </script><b>titles</b> & $&\u{2028}";

fn graph() -> Value {
    let ac = json!({"from": A, "to": C});
    let bc = json!({"from": B, "to": C});
    let da = json!({"from": D, "to": A});
    json!({
        "_schema": {"id": "taskalisk.dag", "version": "1.0.0"},
        "artifact_hash": "a".repeat(64),
        "source": {"repository": "sample/demo", "roots": [C]},
        "nodes": [
            {"id": A, "state": "wip", "status": "wip", "wave": 0, "rank": 1,
             "title": TITLE, "opaque": false, "untrusted": false},
            {"id": B, "state": "blocked", "status": "blocked", "wave": 0, "rank": 2,
             "title": "private-title", "milestone": "private-milestone", "url": "private-url",
             "opaque": true, "untrusted": true},
            {"id": C, "state": "blocked", "status": "open", "wave": 1, "rank": null,
             "title": "Dependent", "opaque": false, "untrusted": false},
            {"id": D, "state": "done", "wave": null, "rank": null,
             "title": null, "status": null, "opaque": null, "untrusted": null}
        ],
        "edges": {"reduced": [ac, bc], "completed": [da], "redundant": [],
                  "declared": [ac, bc, da]},
        "waves": [{"wave": 0, "label": "Wave 0", "ids": [A, B]},
                  {"wave": 1, "label": "Wave 1", "ids": [C]}],
        "frontier": [A, B],
        "critical_path": [B, C],
        "weighted_critical_path": [A, C]
    })
}

fn guide() -> Value {
    json!({
        "artifact_hash": "a".repeat(64), "author": "Example agent",
        "objective": "Verify the adapter first.",
        "steps": [{"id": A, "why": "Start here."}, {"id": C, "why": "Check the flow."}]
    })
}

fn plan(dag: &Value) -> Vec<Value> {
    let bytes = dag.to_string();
    let mut digest = String::new();
    for byte in Sha256::digest(bytes.as_bytes()) {
        write!(digest, "{byte:02x}").unwrap();
    }
    vec![
        json!({"_schema": {"id": "parley.run.bootstrap"}, "run": "one"}),
        json!({"_schema": {"id": "taskalisk.plan"}, "run": "one", "ok": true,
               "artifact_hash": dag["artifact_hash"], "batch": [A]}),
        json!({"_schema": {"id": "taskalisk.frontier_node"}, "run": "one",
               "id": A, "workstream": "UI", "size_hours": 4}),
        json!({"_schema": {"id": "taskalisk.artifact"}, "run": "one", "kind": "graph",
               "bytes": bytes.len(), "sha256": digest, "path": "dag.json"}),
        json!({"_schema": {"id": "parley.end"}, "run": "one", "status": 0}),
    ]
}

#[derive(Default)]
struct Capture {
    plan: Option<Vec<Value>>,
    guide: Option<Value>,
    what_if: bool,
}

fn explore(dag: &Value, capture: Capture, expected: i32) -> Option<String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    fs::write(path.join("dag.json"), dag.to_string()).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_taskalisk"));
    cmd.current_dir(path)
        .env_clear()
        .env("HOME", path)
        .env("PATH", path)
        .args(["explore", "--dag", "dag.json", "--out", "view.html"]);
    if let Some(plan) = capture.plan {
        let rows: Vec<_> = plan.iter().map(Value::to_string).collect();
        fs::write(path.join("plan.jsonl"), rows.join("\n")).unwrap();
        cmd.args(["--plan", "plan.jsonl"]);
    }
    if let Some(guide) = capture.guide {
        fs::write(path.join("guide.json"), guide.to_string()).unwrap();
        cmd.args(["--guide", "guide.json"]);
    }
    if capture.what_if {
        cmd.arg("--what-if");
    }
    let output = cmd.output().unwrap();
    assert_eq!(output.status.code(), Some(expected), "{output:?}");
    let page = path.join("view.html");
    if expected != 0 {
        assert!(!page.exists(), "refusal left a page");
        return None;
    }
    Some(fs::read_to_string(page).unwrap())
}

fn data(page: &str) -> Value {
    let start = "<script id=\"task-data\" type=\"application/json\">";
    let (_, tail) = page.split_once(start).unwrap();
    let (payload, _) = tail.split_once("</script>").unwrap();
    assert!(!payload.contains(['<', '>', '&', '\u{2028}', '\u{2029}']));
    serde_json::from_str(payload).unwrap()
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn titles_round_trip_as_text_without_disclosing_untrusted_fields() {
    let page = explore(&graph(), Capture::default(), 0).unwrap();
    for marker in ["private-title", "private-url", "private-milestone"] {
        assert!(!page.contains(marker), "{marker}");
    }
    let snapshot = data(&page);
    assert_eq!(snapshot["nodes"][0]["title"], TITLE);
    assert_eq!(snapshot["nodes"][1]["warning"]["title"], "Untrusted issue");
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn graph_only_snapshot_preserves_both_compiler_paths_across_directories() {
    let dag = graph();
    let first = explore(&dag, Capture::default(), 0).unwrap();
    let second = explore(&dag, Capture::default(), 0).unwrap();
    assert!(first == second, "render depended on its directory");
    let snapshot = data(&first);
    for key in [
        "critical_path",
        "weighted_critical_path",
        "frontier",
        "edges",
    ] {
        assert_eq!(snapshot[key], dag[key], "{key}");
    }
    assert!(snapshot["batch"].is_null());
    assert_eq!(snapshot["steps"], json!([]));
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn each_declared_edge_has_only_one_classification() {
    let mut dag = graph();
    dag["edges"]["redundant"] = json!([{"from": A, "to": C, "implied_via": B}]);
    assert!(explore(&dag, Capture::default(), 2).is_none());
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn proposal_preserves_the_captured_batch() {
    let dag = graph();
    let capture = Capture {
        plan: Some(plan(&dag)),
        guide: Some(guide()),
        what_if: false,
    };
    let snapshot = data(&explore(&dag, capture, 0).unwrap());
    assert_eq!(snapshot["batch"], json!([A]));
    assert_eq!(snapshot["steps"], guide()["steps"]);
    for key in ["artifact_hash", "author", "objective"] {
        assert_eq!(snapshot["proposal"][key], guide()[key], "{key}");
    }
    assert_eq!(snapshot["estimate"]["known"], 4);
    assert_eq!(snapshot["estimate"]["missing"], 2);
    assert_eq!(snapshot["nodes"][0]["workstream"], "UI");
    assert!(snapshot["nodes"][2]["warning"].is_null());
    assert_eq!(snapshot["edges"], dag["edges"]);
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn invalid_graph_creates_no_page() {
    for (pointer, value) in [
        ("/nodes/0/id", json!("////bad#1")),
        ("/nodes/1/id", json!(A)),
        ("/edges/declared/0/to", json!("sample/demo#4")),
        ("/_schema/version", json!("2.0.0")),
        ("/critical_path", json!([C, A])),
        ("/nodes/0/state", json!("finished")),
        ("/nodes/0/untrusted", json!("false")),
    ] {
        let mut dag = graph();
        *dag.pointer_mut(pointer).unwrap() = value;
        assert!(explore(&dag, Capture::default(), 2).is_none());
    }
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn invalid_guide_creates_no_page() {
    for (pointer, value) in [
        ("/artifact_hash", json!("f".repeat(64))),
        ("/author", json!("")),
        ("/objective", json!("")),
        ("/steps/0/why", json!("")),
        ("/steps/1/id", json!(B)),
        ("/steps/1/id", json!(D)),
        ("/steps/1/id", json!(A)),
        ("/steps/1/id", json!("sample/demo#999")),
        ("/steps", json!([guide()["steps"][1], guide()["steps"][0]])),
    ] {
        let mut advice = guide();
        *advice.pointer_mut(pointer).unwrap() = value;
        let capture = Capture {
            guide: Some(advice),
            ..Capture::default()
        };
        assert!(explore(&graph(), capture, 2).is_none());
    }
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn unmatched_plan_creates_no_page() {
    let dag = graph();
    for (row, field, value) in [
        (1, "ok", json!(false)),
        (1, "artifact_hash", json!("b".repeat(64))),
        (1, "batch", json!([B])),
        (2, "run", json!("stale")),
        (3, "sha256", json!("b".repeat(64))),
        (3, "bytes", json!(1)),
        (4, "status", json!(2)),
    ] {
        let mut rows = plan(&dag);
        rows[row][field] = value;
        let capture = Capture {
            plan: Some(rows),
            ..Capture::default()
        };
        assert!(explore(&dag, capture, 2).is_none());
    }
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn duplicate_end_event_creates_no_page() {
    let dag = graph();
    let mut rows = plan(&dag);
    rows.push(rows.last().unwrap().clone());
    let capture = Capture {
        plan: Some(rows),
        ..Capture::default()
    };
    assert!(explore(&dag, capture, 2).is_none());
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn blank_run_identifier_creates_no_page() {
    let dag = graph();
    let mut rows = plan(&dag);
    for row in &mut rows {
        row["run"] = json!(" ");
    }
    let capture = Capture {
        plan: Some(rows),
        ..Capture::default()
    };
    assert!(explore(&dag, capture, 2).is_none());
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn incomplete_plan_creates_no_page() {
    let dag = graph();
    let mut rows = plan(&dag);
    rows.truncate(4);
    let capture = Capture {
        plan: Some(rows),
        ..Capture::default()
    };
    assert!(explore(&dag, capture, 2).is_none());
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn missing_sections_are_deduplicated_without_copying_finding_text() {
    let dag = graph();
    let mut rows = plan(&dag);
    for section in ["scope", "acceptance", "scope"] {
        rows.insert(
            4,
            json!({"_schema": {"id": "taskalisk.finding"}, "run": "one",
                   "severity": "warning", "subject": C, "message": "private-finding",
                   "code": format!("taskalisk.{section}-missing")}),
        );
    }
    let capture = Capture {
        plan: Some(rows),
        ..Capture::default()
    };
    let page = explore(&dag, capture, 0).unwrap();
    assert!(!page.contains("private-finding"));
    let snapshot = data(&page);
    let sections = snapshot["nodes"][2]["warning"]["sections"]
        .as_array()
        .unwrap();
    assert_eq!(sections.len(), 2);
    assert!(sections.contains(&json!("Scope")));
    assert!(sections.contains(&json!("Acceptance")));
}

#[test]
#[ignore = "pending Rust Explorer implementation in #608"]
fn completion_preview_leaves_observed_state_intact() {
    let dag = graph();
    let capture = Capture {
        what_if: true,
        ..Capture::default()
    };
    let snapshot = data(&explore(&dag, capture, 0).unwrap());
    let successor = &snapshot["impact"][A]["items"][0];
    assert_eq!(successor["id"], C);
    assert_eq!(successor["after_completion"], "blocked");
    assert_eq!(successor["remaining_blockers"]["items"], json!([B]));
    assert_eq!(snapshot["nodes"][2]["state"], "blocked");
    assert_eq!(snapshot["frontier"], dag["frontier"]);
}
