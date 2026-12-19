//! Public CLI contract for the read-only transfer preview.

use super::{
    Fixture, Run, bundle, clean, document, fixture_executable, issue, root, schema, slot, task,
};
use serde_json::{Value, json};
use std::fs;

const REPORT: &str = "taskalisk.doctor.issue_transfers";

fn report(run: &Run) -> Value {
    assert_eq!(run.status(), 1, "{}", run.explain());
    let reports: Vec<_> = run
        .stdout()
        .into_iter()
        .filter(|line| schema(line) == REPORT)
        .collect();
    assert_eq!(reports.len(), 1, "{}", run.explain());
    reports.into_iter().next().expect("one preview")
}

// Only the lookup of #7 establishes the new number. Two more lookups
// converge on #80. The self ID on #3 has no corresponding visited lookup.
fn transfers() -> Value {
    let container = document("o/r#1", ".kind: container\n.children: [O/R#7]\n", "");
    let mut data = bundle(
        &["o/r#1", "o/r#2", "o/r#3", "o/r#4", "o/s#70"],
        vec![
            issue("o/r#1", &container, &[]),
            issue("o/r#2", &task("o/r#2", "o/r#7, o/r#8, o/r#9, o/r#10"), &[]),
            issue("o/r#3", &task("o/r#11", ""), &[]),
            issue("o/r#4", &task("o/r#4", "o/r#7"), &["stranger"]),
            issue("o/s#70", &task("o/R#7", ""), &[]),
            slot("o/r#7", "o/s#70", &task("o/r#7", "o/r#8")),
            slot("o/r#8", "o/s#80", ""),
            slot("o/r#9", "o/s#80", ""),
            slot("o/r#10", "other/private#100", ""),
            slot("o/r#11", "o/r#3", ""),
        ],
        &[("stranger", Value::Null)],
    );
    data["observations"]["permissions"]["o/s"] = json!({"o": {"value": null}});
    data
}

#[test]
fn a_witness_groups_original_spellings_and_proposals_by_address_pair() {
    let fixture = Fixture::new();
    let file = fixture.bundle("moves.json", &transfers());
    let run = fixture.doctor(&file, &["--issue-transfers"]);
    let preview = report(&run);
    assert_eq!(
        preview["transfers"],
        json!([{
            "source": "o/r#7", "destination": "o/s#70",
            "changes": [
                {"issue": "o/r#1", "field": ".children", "original": "O/R#7", "proposed": "o/s#70"},
                {"issue": "o/r#2", "field": ".blocked_by", "original": "o/r#7", "proposed": "o/s#70"},
                {"issue": "o/s#70", "field": ".id", "original": "o/R#7", "proposed": "o/s#70"}
            ]
        }])
    );
    assert_eq!(
        preview["unresolved"],
        json!([
            {"issue": "o/r#2", "field": ".blocked_by", "original": "o/r#8", "reason": "ambiguous_destination"},
            {"issue": "o/r#2", "field": ".blocked_by", "original": "o/r#9", "reason": "ambiguous_destination"},
            {"issue": "o/r#2", "field": ".blocked_by", "original": "o/r#10", "reason": "out_of_scope"},
            {"issue": "o/r#3", "field": ".id", "original": "o/r#11", "reason": "unwitnessed"}
        ])
    );
    assert_eq!(fixture.reads(), "", "no gh or git call, including writes");
    assert_eq!(
        fs::read_to_string(file).expect("bundle"),
        serde_json::to_string_pretty(&transfers()).expect("JSON")
    );
    run.validate();
}

#[test]
fn preview_preserves_default_findings_and_status() {
    let fixture = Fixture::new();
    let file = fixture.bundle("moves.json", &transfers());
    let default = fixture.doctor(&file, &[]);
    assert_eq!(default.status(), 1, "{}", default.explain());
    assert!(default.stdout().iter().all(|line| schema(line) != REPORT));
    assert!(default.findings().contains(&"o/r#1 profile.D5".to_owned()));
    assert!(default.findings().contains(&"o/r#3 profile.X1".to_owned()));
    let preview = fixture.doctor(&file, &["--issue-transfers"]);
    assert_eq!(preview.status(), default.status(), "{}", preview.explain());
    assert_eq!(preview.findings(), default.findings());
    for field in ["outcome", "errors", "warnings", "strict", "ok"] {
        assert_eq!(preview.summary()[field], default.summary()[field]);
    }
    default.validate();
}

#[test]
fn human_preview_shows_the_field_and_the_reason_for_an_unresolved_reference() {
    let fixture = Fixture::new();
    let file = fixture.bundle("moves.json", &transfers());
    let run = fixture.doctor(&file, &["--issue-transfers", "--human"]);
    assert_eq!(run.status(), 1, "{}", run.explain());
    assert!(
        run.text().contains("o/r#1 .children O/R#7 -> o/s#70"),
        "{}",
        run.text()
    );
    assert!(
        run.text().contains("o/r#3 .id o/r#11 (unwitnessed)"),
        "{}",
        run.text()
    );
}

#[test]
fn incomplete_observations_withhold_the_transfer_preview() {
    let fixture = Fixture::new();
    let missing = json!({"not_found": "number", "unavailable": "HTTP 404"});
    let observations = bundle(&["o/r#2"], vec![("o/r#2".to_owned(), missing)], &[]);
    let file = fixture.bundle("missing.json", &observations);
    let run = fixture.doctor(&file, &["--issue-transfers"]);
    assert_eq!(run.status(), 1, "{}", run.explain());
    assert_eq!(run.summary()["outcome"], "incomplete", "{}", run.explain());
    assert!(
        run.stdout().iter().all(|line| schema(line) != REPORT),
        "{}",
        run.explain()
    );
    run.validate();
}

#[test]
fn an_empty_preview_says_so_and_preserves_success() {
    let fixture = Fixture::new();
    let file = fixture.bundle("clean.json", &clean());
    let run = fixture.doctor(&file, &["--issue-transfers", "--human"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert!(
        run.text().contains("No affected references found"),
        "{}",
        run.text()
    );
}

#[test]
fn a_redirect_chain_and_an_untrusted_destination_stay_unresolved() {
    let fixture = Fixture::new();
    let data = bundle(
        &["o/r#1", "o/r#6"],
        vec![
            issue("o/r#1", &task("o/r#1", "o/r#2, o/r#3, o/r#5"), &[]),
            slot("o/r#2", "o/r#3", ""),
            slot("o/r#3", "o/r#4", ""),
            slot("o/r#5", "o/r#6", ""),
            issue("o/r#6", &task("o/r#6", "o/r#3"), &["stranger"]),
        ],
        &[("stranger", Value::Null)],
    );
    let file = fixture.bundle("chain.json", &data);
    let run = fixture.doctor(&file, &["--issue-transfers"]);
    let preview = report(&run);
    assert_eq!(preview["transfers"], json!([]));
    assert_eq!(
        preview["unresolved"],
        json!([
            {"issue": "o/r#1", "field": ".blocked_by", "original": "o/r#2", "reason": "ambiguous_destination"},
            {"issue": "o/r#1", "field": ".blocked_by", "original": "o/r#3", "reason": "ambiguous_destination"},
            {"issue": "o/r#1", "field": ".blocked_by", "original": "o/r#5", "reason": "untrusted_destination"}
        ])
    );
    run.validate();
}

#[test]
fn live_preview_makes_only_the_default_reads() {
    let fixture = Fixture::new();
    let state = json!({
        "home": "o/r", "default_author": "o", "prs": [],
        "issues": {
            "o/r#1": {"id": 1, "state": "open", "title": "one", "body": task("o/r#1", "o/r#7, o/r#8")},
            "o/s#70": {"id": 70, "state": "open", "title": "two"},
            "other/private#80": {"id": 80, "state": "open", "title": "three"}
        },
        "moved": {"o/r#7": "o/s#70", "o/r#8": "other/private#80"}
    });
    let file = fixture.bundle("gh.json", &state);
    fixture_executable::write(
        &fixture.dir.join("bin/gh"),
        format!(
            "#!/bin/sh\nexport FAKE_GH_STATE='{file}' FAKE_GH_LOG='{}'\nexec python3 '{}' \"$@\"\n",
            fixture.dir.join("reads.log").display(),
            root().join("tests/fake_gh.py").display()
        ),
        0o755,
    );
    let default = fixture.run("work", &["doctor", "--repo", "o/r"]);
    assert_eq!(default.status(), 1, "{}", default.explain());
    let reads = fixture.reads();
    assert!(reads.contains("repos/o/r/issues/7"));
    assert!(!reads.contains("other/private"));
    let run = fixture.run("work", &["doctor", "--repo", "o/r", "--issue-transfers"]);
    let preview = report(&run);
    assert_eq!(preview["transfers"][0]["destination"], "o/s#70");
    assert_eq!(preview["unresolved"][0]["reason"], "out_of_scope");
    assert_eq!(fixture.reads(), reads.repeat(2));
    assert_eq!(
        serde_json::from_str::<Value>(&fs::read_to_string(file).expect("state")).expect("JSON"),
        state
    );
    run.validate();
}

#[test]
fn stale_id_cannot_be_repaired_into_a_self_reference() {
    for text in [
        task("o/R#7", "o/s#70"),
        document("o/R#7", ".kind: container\n.children: [o/s#70]\n", ""),
    ] {
        let mut data = transfers();
        data["observations"]["issues"]["o/s#70"]["value"]["body"]["value"]["text"] = json!(text);
        let fixture = Fixture::new();
        let file = fixture.bundle("self.json", &data);
        let preview = report(&fixture.doctor(&file, &["--issue-transfers"]));
        assert!(
            preview["unresolved"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["field"] == ".id"
                    && row["issue"] == "o/s#70"
                    && row["reason"] == "address_conflict"),
            "{preview}"
        );
    }
}

#[test]
fn a_pull_request_at_a_shared_destination_precludes_a_rewrite() {
    let mut data = transfers();
    data["observations"]["issues"]["o/r#9"]["value"]["pull_request"] = json!(true);
    let fixture = Fixture::new();
    let file = fixture.bundle("conflict.json", &data);
    let preview = report(&fixture.doctor(&file, &["--issue-transfers"]));
    assert!(
        preview["unresolved"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["original"] == "o/r#8" && row["reason"] == "ambiguous_destination"),
        "{preview}"
    );
}

#[test]
fn a_reference_must_not_be_rewritten_to_a_copied_id() {
    for text in [
        task("o/s#70", "o/r#7"),
        document("o/s#70", ".kind: container\n.children: [o/r#7]\n", ""),
    ] {
        let mut data = transfers();
        data["observations"]["issues"]["o/r#3"]["value"]["body"]["value"]["text"] = json!(text);
        let fixture = Fixture::new();
        let file = fixture.bundle("copied.json", &data);
        let preview = report(&fixture.doctor(&file, &["--issue-transfers"]));
        assert!(
            preview["unresolved"]
                .as_array()
                .expect("unresolved")
                .iter()
                .any(|row| row["issue"] == "o/r#3"
                    && row["original"] == "o/r#7"
                    && row["reason"] == "address_conflict"),
            "{preview}"
        );
    }
}

#[test]
fn a_known_container_may_be_a_child_but_never_a_prerequisite() {
    let mut data = transfers();
    data["observations"]["issues"]["o/s#70"]["value"]["body"]["value"]["text"] =
        json!(document("o/s#70", ".kind: container\n.children: []\n", ""));
    let fixture = Fixture::new();
    let file = fixture.bundle("container.json", &data);
    let preview = report(&fixture.doctor(&file, &["--issue-transfers"]));
    assert_eq!(
        preview["transfers"][0]["changes"],
        json!([{
            "issue": "o/r#1", "field": ".children", "original":"O/R#7", "proposed":"o/s#70"
        }])
    );
    assert!(
        preview["unresolved"]
            .as_array()
            .expect("unresolved")
            .iter()
            .any(|row| row["field"] == ".blocked_by"
                && row["original"] == "o/r#7"
                && row["reason"] == "address_conflict")
    );
}

#[test]
fn a_transfer_cannot_duplicate_an_existing_prerequisite() {
    let mut data = transfers();
    data["observations"]["issues"]["o/r#2"]["value"]["body"]["value"]["text"] =
        json!(task("o/r#2", "o/r#7, o/s#70"));
    let fixture = Fixture::new();
    let file = fixture.bundle("duplicate.json", &data);
    let preview = report(&fixture.doctor(&file, &["--issue-transfers"]));
    assert!(
        preview["unresolved"]
            .as_array()
            .expect("unresolved")
            .iter()
            .any(|row| row["issue"] == "o/r#2"
                && row["original"] == "o/r#7"
                && row["reason"] == "address_conflict")
    );
}

#[test]
fn a_destination_in_the_home_pull_inventory_is_ambiguous() {
    let mut data = super::blocked("o/s#7", vec![slot("o/s#7", "o/r#70", "")]);
    data["observations"]["home_open_pull_requests"]["value"] = json!([{
        "number":70, "repository":"o/r", "head_repository":"o/r", "cross_repository":false,
        "author":null, "draft":false, "closes":[]
    }]);
    let fixture = Fixture::new();
    let file = fixture.bundle("inventory.json", &data);
    let preview = report(&fixture.doctor(&file, &["--issue-transfers"]));
    assert_eq!(preview["transfers"], json!([]));
    assert_eq!(preview["unresolved"][0]["reason"], "ambiguous_destination");
    assert_eq!(fixture.reads(), "");
}

#[test]
fn a_document_in_the_pull_inventory_cannot_receive_a_repair() {
    let mut data = super::blocked("o/s#7", vec![slot("o/s#7", "o/r#70", "")]);
    data["observations"]["home_open_pull_requests"]["value"] = json!([{
        "number":1, "repository":"o/r", "head_repository":"o/r", "cross_repository":false,
        "author":null, "draft":false, "closes":[]
    }]);
    let fixture = Fixture::new();
    let file = fixture.bundle("inventory.json", &data);
    let preview = report(&fixture.doctor(&file, &["--issue-transfers"]));
    assert_eq!(preview["transfers"], json!([]));
    assert_eq!(fixture.reads(), "");
}
