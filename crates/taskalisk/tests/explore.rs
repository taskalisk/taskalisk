//! `taskalisk explore` writes the offline explorer page without Node.js.
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const DAG: &str = include_str!(
    "../../../tests/fixtures/render/artifacts/golden-plan-rich--every-status/dag.json"
);
const SECTIONS: &str = "\n## Outcome\n\nThe thing works.\n\n## Scope\n\n- The thing.\n\n## Acceptance\n\n- [ ] It works.\n";

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_taskalisk"))
}

fn invoke(dir: &Path, args: &[&str]) -> Output {
    bin().current_dir(dir).args(args).output().expect("explore")
}

fn lines(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .expect("UTF-8")
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_str(line).expect("JSON line"))
        .collect()
}

fn result(output: &Output) -> Value {
    lines(&output.stdout)
        .into_iter()
        .find(|line| line["_schema"]["id"] == "taskalisk.explore")
        .expect("explore result")
}

fn validate(bytes: &[u8]) {
    let mut child = Command::new("python3")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests"))
        .args(["-B", "validate_lines.py"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("validator");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(bytes)
        .expect("lines");
    let validated = child.wait_with_output().expect("validation");
    assert!(
        validated.status.success(),
        "{}",
        String::from_utf8_lossy(&validated.stdout)
    );
}

fn validate_run(output: &Output) {
    if !output.stdout.is_empty() {
        validate(&output.stdout);
    }
    if !output.stderr.is_empty() {
        validate(&output.stderr);
    }
}

fn dag_hash() -> String {
    serde_json::from_str::<Value>(DAG).expect("dag")["artifact_hash"]
        .as_str()
        .expect("hash")
        .to_owned()
}

fn body(id: &str, blocked: &str) -> String {
    format!(
        "```yaml\n.dag: issue-dag/2\n.id: {id}\n.kind: task\n.type: feature\n.blocked_by: [{blocked}]\n.size_hours: 1\n```\n{SECTIONS}"
    )
}

fn issue(id: &str, body: &str) -> Value {
    json!({
        "address": id, "pull_request": false, "state": "open", "state_reason": null,
        "author": {"login": "o", "type": "User"}, "author_association": "OWNER",
        "body": {"value": {"text": body, "editors": []}}
    })
}

fn failed_bundle() -> Value {
    json!({
        "bundle": "issue-dag-observations/1", "format": "issue-dag/2",
        "profile": "issue-dag-planning/2",
        "parameters": {
            "home": "o/r", "roots": [], "capacities": {},
            "read_scope": {"owners": ["o"], "repositories": []},
            "trust": {"policy": "taskalisk/threat-model", "logins": [], "codeowners": false}
        },
        "observations": {
            "home_open_issues": {"value": ["o/r#1", "o/r#2", "o/r#3"]},
            "home_open_pull_requests": {"value": []},
            "issues": {
                "o/r#1": {"value": issue("o/r#1", &body("o/r#1", ""))},
                "o/r#2": {"value": issue("o/r#2", &body("o/r#2", "o/r#3"))},
                "o/r#3": {"value": issue("o/r#3", &body("o/r#3", "o/r#2"))}
            },
            "permissions": {"o/r": {"o": {"value": null}}}
        }
    })
}

fn write_failed_plan(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    write_failed_plan_from(dir, &failed_bundle())
}

fn write_failed_plan_from(dir: &Path, fixture: &Value) -> (PathBuf, PathBuf, PathBuf) {
    let bundle = dir.join("bundle.json");
    fs::write(&bundle, fixture.to_string()).expect("bundle");
    let plan = bin()
        .current_dir(dir)
        .args(["plan", "--offline", "--from-bundle", "bundle.json"])
        .output()
        .expect("plan");
    assert_ne!(plan.status.code(), Some(0), "fixture plan must fail");
    let plan_path = dir.join("plan.jsonl");
    fs::write(&plan_path, &plan.stdout).expect("plan stdout");
    let issues = dir.join("issues.json");
    fs::write(
        &issues,
        json!({
            "repository": "o/r",
            "totalCount": 3,
            "issues": [
                {"number": 1, "state": "OPEN", "title": "Healthy one"},
                {"number": 2, "state": "OPEN", "title": "Healthy two"},
                {"number": 3, "state": "OPEN", "title": "Cycle three"}
            ]
        })
        .to_string(),
    )
    .expect("issues");
    (bundle, plan_path, issues)
}

fn write_untrusted_plan(dir: &Path) -> PathBuf {
    let mut bundle = failed_bundle();
    let seed = &mut bundle["observations"]["issues"]["o/r#1"]["value"];
    seed["author"]["login"] = json!("stranger");
    seed["author_association"] = json!("NONE");
    let (_, plan, issues) = write_failed_plan_from(dir, &bundle);
    let mut inventory: Value = serde_json::from_slice(&fs::read(&issues).unwrap()).unwrap();
    inventory["issues"][0]["title"] = json!("private-untrusted-title");
    inventory["issues"][0]["milestone"] = json!({"title": "private-untrusted-milestone"});
    fs::write(issues, inventory.to_string()).unwrap();
    plan
}

#[test]
fn help_names_the_explore_command() {
    let dir = tempfile::tempdir().expect("scratch");
    let output = invoke(dir.path(), &["explore", "--help"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    validate_run(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("taskalisk.explore"), "{text}");
}

#[test]
fn dag_input_writes_a_standalone_page_with_the_graph_hash() {
    let dir = tempfile::tempdir().expect("scratch");
    fs::write(dir.path().join("dag.json"), DAG).expect("dag");
    let output = invoke(
        dir.path(),
        &["explore", "--dag", "dag.json", "--out", "graph.html"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    validate_run(&output);
    let page = fs::read_to_string(dir.path().join("graph.html")).expect("html");
    assert!(page.contains(&dag_hash()), "page omitted artifact hash");
    assert!(
        !page.contains("__TASKALISK_GRAPH_JSON__"),
        "template slot remained"
    );
    let line = result(&output);
    assert_eq!(line["kind"], "written");
    assert_eq!(line["artifact_hash"], dag_hash());
}

#[test]
fn skill_claim_explore_lines() {
    let dir = tempfile::tempdir().expect("scratch");
    fs::write(dir.path().join("dag.json"), DAG).expect("dag");
    let output = invoke(
        dir.path(),
        &["explore", "--dag", "dag.json", "--out", "graph.html"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    validate_run(&output);
    let line = result(&output);
    assert_eq!(line["_schema"]["id"], "taskalisk.explore");
    assert_eq!(line["_schema"]["version"], "1.0.0");
    assert_eq!(line["kind"], "written");
    assert_eq!(line["artifact_hash"], dag_hash());
    assert!(dir.path().join("graph.html").is_file());
}

#[test]
fn existing_output_is_refused() {
    let dir = tempfile::tempdir().expect("scratch");
    fs::write(dir.path().join("dag.json"), DAG).expect("dag");
    fs::write(dir.path().join("graph.html"), "keep").expect("existing");
    let output = invoke(
        dir.path(),
        &["explore", "--dag", "dag.json", "--out", "graph.html"],
    );
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    validate_run(&output);
    assert_eq!(
        fs::read_to_string(dir.path().join("graph.html")).expect("html"),
        "keep"
    );
}

#[test]
fn non_html_output_is_refused() {
    let dir = tempfile::tempdir().expect("scratch");
    fs::write(dir.path().join("dag.json"), DAG).expect("dag");
    let output = invoke(
        dir.path(),
        &["explore", "--dag", "dag.json", "--out", "graph.txt"],
    );
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    validate(&output.stderr);
    assert!(String::from_utf8_lossy(&output.stderr).contains("--out must name a .html file"));
    assert!(!dir.path().join("graph.txt").exists());
}

#[test]
fn complete_section_failed_plan_writes_a_backlog_from_the_capture_bundle() {
    let dir = tempfile::tempdir().expect("scratch");
    write_failed_plan(dir.path());
    let plan = fs::read_to_string(dir.path().join("plan.jsonl")).expect("plan");
    assert!(
        !plan.contains("\"id\":\"o/r#1\"") && !plan.contains("\"subject\":\"o/r#1\""),
        "healthy complete-section task must be absent from failed-plan stdout: {plan}"
    );
    let output = invoke(
        dir.path(),
        &[
            "explore",
            "--issues",
            "issues.json",
            "--plan",
            "plan.jsonl",
            "--bundle",
            "bundle.json",
            "--out",
            "backlog.html",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    validate_run(&output);
    let page = fs::read_to_string(dir.path().join("backlog.html")).expect("html");
    assert!(page.contains("Healthy one"), "{page}");
    let line = result(&output);
    assert_eq!(line["kind"], "backlog");
    assert_eq!(line["issues"], 3);
}

#[test]
fn later_capture_issue_is_refused_without_printing_its_title() {
    let dir = tempfile::tempdir().expect("scratch");
    write_failed_plan(dir.path());
    fs::write(
        dir.path().join("issues.json"),
        json!({
            "repository": "o/r",
            "totalCount": 4,
            "issues": [
                {"number": 1, "state": "OPEN", "title": "Healthy one"},
                {"number": 2, "state": "OPEN", "title": "Healthy two"},
                {"number": 3, "state": "OPEN", "title": "Cycle three"},
                {"number": 999, "state": "OPEN", "title": "late-untrusted-title"}
            ]
        })
        .to_string(),
    )
    .expect("late issues");
    let output = invoke(
        dir.path(),
        &[
            "explore",
            "--issues",
            "issues.json",
            "--plan",
            "plan.jsonl",
            "--bundle",
            "bundle.json",
            "--out",
            "backlog.html",
        ],
    );
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    validate_run(&output);
    assert!(!dir.path().join("backlog.html").exists());
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!text.contains("late-untrusted-title"), "{text}");
}

#[test]
fn failed_capture_rejects_missing_healthy_issue_even_with_matching_total() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, issues) = write_failed_plan(dir.path());
    let mut inventory: Value = serde_json::from_slice(&fs::read(&issues).unwrap()).unwrap();
    let removed = inventory["issues"].as_array_mut().unwrap().remove(0);
    assert_eq!(removed["number"], 1);
    inventory["totalCount"] = json!(2);
    fs::write(issues, inventory.to_string()).unwrap();
    assert_backlog_refused(dir.path());
}

#[test]
fn failed_capture_masks_untrusted_issue_metadata() {
    let dir = tempfile::tempdir().unwrap();
    write_untrusted_plan(dir.path());
    let output = explore_backlog(dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    validate_run(&output);
    let page = fs::read_to_string(dir.path().join("backlog.html")).unwrap();
    let (_, payload) = page
        .split_once(r#"id="task-data" type="application/json">"#)
        .unwrap();
    let data: Value = serde_json::from_str(payload.split_once("</script>").unwrap().0).unwrap();
    let masked = data["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "o/r#1")
        .expect("untrusted seed is still counted");
    // Threat model C3 permits only the placeholder for this seed.
    assert_eq!(masked["state"], "untrusted");
    assert_eq!(masked["title"], "Untrusted issue");
    assert_eq!(masked["milestone"], Value::Null);
    assert!(!page.contains("private-untrusted-"));
}

#[test]
fn failed_capture_rejects_omitted_untrusted_finding() {
    let dir = tempfile::tempdir().unwrap();
    let plan = write_untrusted_plan(dir.path());
    let mut captured = lines(&fs::read(&plan).unwrap());
    let index = captured
        .iter()
        .position(|line| line["code"] == "issue.untrusted" && line["subject"] == "o/r#1")
        .expect("the planner identified the untrusted seed");
    captured.remove(index);
    let edited = captured.iter().map(Value::to_string).collect::<Vec<_>>();
    fs::write(plan, edited.join("\n")).unwrap();
    assert_backlog_refused(dir.path());
}

#[test]
fn failed_capture_rejects_different_cycle_with_same_home_issues() {
    let dir = tempfile::tempdir().unwrap();
    let (bundle, _, _) = write_failed_plan(dir.path());
    let mut other = failed_bundle();
    for (id, blocker) in [("o/r#1", "o/r#2"), ("o/r#2", "o/r#1"), ("o/r#3", "")] {
        other["observations"]["issues"][id]["value"] = issue(id, &body(id, blocker));
    }
    fs::write(bundle, other.to_string()).unwrap();
    assert_backlog_refused(dir.path());
}

#[test]
fn failed_capture_rejects_unknown_bundle_version() {
    let dir = tempfile::tempdir().unwrap();
    let (bundle, _, _) = write_failed_plan(dir.path());
    let mut other = failed_bundle();
    other["bundle"] = json!("issue-dag-observations/999");
    fs::write(bundle, other.to_string()).unwrap();
    assert_backlog_refused(dir.path());
}

#[test]
fn failed_capture_rejects_unusable_issue_time() {
    let dir = tempfile::tempdir().expect("scratch");
    let (_, _, issues) = write_failed_plan(dir.path());
    let mut inventory: Value = serde_json::from_slice(&fs::read(&issues).unwrap()).unwrap();
    inventory["issues"][0]["updatedAt"] = json!("bad-time");
    fs::write(issues, inventory.to_string()).unwrap();
    assert_backlog_refused(dir.path());
}

#[test]
fn failed_capture_needs_a_plan_timestamp_to_check_freshness() {
    let dir = tempfile::tempdir().unwrap();
    let (_, plan, issues) = write_failed_plan(dir.path());
    let mut inventory: Value = serde_json::from_slice(&fs::read(&issues).unwrap()).unwrap();
    inventory["issues"][0]["updatedAt"] = json!("2099-01-01T00:00:00Z");
    fs::write(issues, inventory.to_string()).unwrap();
    let mut captured = lines(&fs::read(&plan).unwrap());
    let end = captured.last_mut().unwrap();
    assert_eq!(end["event"], "end");
    end["t"] = Value::Null;
    let edited = captured.iter().map(Value::to_string).collect::<Vec<_>>();
    fs::write(plan, edited.join("\n")).unwrap();
    assert_backlog_refused(dir.path());
}

#[test]
fn failed_capture_rejects_duplicate_bootstrap() {
    let dir = tempfile::tempdir().expect("scratch");
    let (_, plan, _) = write_failed_plan(dir.path());
    let original = fs::read_to_string(&plan).unwrap();
    let first = original.lines().next().unwrap();
    fs::write(plan, format!("{first}\n{original}")).unwrap();
    assert_backlog_refused(dir.path());
}

fn explore_backlog(dir: &Path) -> Output {
    invoke(
        dir,
        &[
            "explore",
            "--issues",
            "issues.json",
            "--plan",
            "plan.jsonl",
            "--bundle",
            "bundle.json",
            "--out",
            "backlog.html",
        ],
    )
}

fn assert_backlog_refused(dir: &Path) {
    let output = explore_backlog(dir);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!dir.join("backlog.html").exists());
    for stream in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(stream).contains("private-untrusted-"));
    }
    validate_run(&output);
}
