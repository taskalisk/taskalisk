//! The offline preflight that gates a moved repository's frontmatter rewrite
//! (flyingrobots/taskalisk#214): `compare-repo-moves --rewrite-preflight`.
//!
//! The success path and every variant start from the retained captures and
//! settings of the move rehearsal (flyingrobots/taskalisk#213) in
//! `tests/fixtures/live/move-rehearsal/`. A variant is derived here, in
//! memory, so the retained evidence is never edited.

#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

const HISTORICAL: &str = "flyingrobots/taskalisk-move-rehearsal";
const CANONICAL: &str = "taskalisk/taskalisk-move-rehearsal";
const PEER: &str = "flyingrobots/taskalisk-move-rehearsal-peer";
const REPOSITORY_ID: u64 = 1_490_877_466;
const PEER_ID: u64 = 1_490_877_545;
const ALIAS_PROFILE: &str = "taskalisk/verified-repository-aliases-preview/1";

fn evidence(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/live/move-rehearsal")
        .join(name)
}

fn retained(name: &str) -> Value {
    let text = fs::read_to_string(evidence(name)).expect("retained evidence");
    serde_json::from_str(&text).expect("retained evidence is JSON")
}

/// A scratch directory whose `gh` records every call and fails, so a run
/// that reached for GitHub leaves a line in `gh.log`.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "taskalisk-rewrite-preflight-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(path.join("bin")).expect("scratch directory");
        let log = path.join("gh.log");
        fs::write(&log, "").expect("the GitHub log");
        let gh = path.join("bin/gh");
        fs::write(
            &gh,
            format!("#!/bin/sh\necho \"gh $*\" >> '{}'\nexit 1\n", log.display()),
        )
        .expect("the recording gh");
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("executable gh");
        Self(path)
    }

    fn write(&self, name: &str, value: &Value) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, value.to_string()).expect("write a variant");
        path
    }

    /// Runs the binary and checks each JSON line against its schema.
    fn run(&self, arguments: &[&str]) -> Output {
        let output = self.run_unchecked(arguments);
        validate_output(&output.stdout);
        validate_output(&output.stderr);
        output
    }

    /// Runs the binary; `--human` prints prose, which no schema checks.
    fn run_unchecked(&self, arguments: &[&str]) -> Output {
        let mut path = self.0.join("bin").into_os_string();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        let mut command = Command::new(env!("CARGO_BIN_EXE_taskalisk"));
        command
            .current_dir(&self.0)
            .env("PATH", path)
            .args(arguments)
            .stdin(Stdio::null());
        for name in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
        ] {
            command.env_remove(name);
        }
        command.output().expect("Taskalisk runs")
    }

    /// The preflight of `baseline` against `settings`.
    fn preflight(&self, baseline: &Path, settings: &Path) -> Output {
        self.run(&[
            "compare-repo-moves",
            "--rewrite-preflight",
            "--baseline",
            baseline.to_str().expect("UTF-8 path"),
            "--alias-settings",
            settings.to_str().expect("UTF-8 path"),
        ])
    }

    fn github_calls(&self) -> String {
        fs::read_to_string(self.0.join("gh.log")).expect("the GitHub log")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn validate_output(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let mut checker = Command::new("python3")
        .current_dir(tests)
        .arg("validate_lines.py")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("vendored Parley validator");
    checker
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(bytes)
        .expect("receipt lines");
    let result = checker.wait_with_output().expect("validator completes");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
}

fn lines(bytes: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect()
}

fn explain(output: &Output) -> String {
    format!(
        "exit {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The one result line of a run that must succeed.
fn ready(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(0), "{}", explain(output));
    let mut results = lines(&output.stdout)
        .into_iter()
        .filter(|line| line["event"] == "repository_rewrite_preflight");
    let result = results
        .next()
        .unwrap_or_else(|| panic!("no preflight result: {}", explain(output)));
    assert!(results.next().is_none(), "two results: {}", explain(output));
    result
}

/// The error lines of a run that must refuse, with exit 2 and no result.
fn refused(output: &Output) -> Vec<Value> {
    assert_eq!(output.status.code(), Some(2), "{}", explain(output));
    assert!(
        !lines(&output.stdout)
            .iter()
            .any(|line| line["event"] == "repository_rewrite_preflight"),
        "a refusal printed a result: {}",
        explain(output)
    );
    let errors: Vec<_> = lines(&output.stderr)
        .into_iter()
        .filter(|line| line["_schema"]["id"] == "parley.error")
        .collect();
    assert!(!errors.is_empty(), "no error: {}", explain(output));
    for error in &errors {
        assert!(
            error["remedy"]
                .as_str()
                .is_some_and(|text| !text.is_empty()),
            "an error without a remedy: {error}"
        );
        assert_eq!(error["detail"]["phase"], "rewrite_preflight", "{error}");
    }
    errors
}

fn one(errors: &[Value], code: &str) -> Value {
    let matching: Vec<_> = errors.iter().filter(|line| line["code"] == code).collect();
    assert_eq!(matching.len(), 1, "one {code} in {errors:?}");
    matching[0].clone()
}

/// The candidate settings with `change` applied to their alias evidence.
fn settings_with(change: impl FnOnce(&mut Value)) -> Value {
    let mut settings = retained("settings-candidate.json");
    change(&mut settings["alias_evidence"]);
    settings
}

fn remove(object: &mut Value, key: &str) {
    object
        .as_object_mut()
        .expect("an object")
        .remove(key)
        .unwrap_or_else(|| panic!("{key} was present"));
}

#[test]
fn the_rehearsal_capture_is_an_alias_intact_baseline_for_its_candidate_settings() {
    let scratch = Scratch::new();
    for baseline in ["candidate.json", "candidate-evaluation.json"] {
        let output = scratch.preflight(&evidence(baseline), &evidence("settings-candidate.json"));
        let result = ready(&output);
        assert_eq!(
            result["_schema"]["id"],
            "taskalisk.repository_rewrite_preflight"
        );
        assert_eq!(result["_schema"]["version"], "1.0.0");
        assert_eq!(result["verdict"], "ready", "{baseline}");
        assert_eq!(result["rewrite_may_proceed"], true, "{baseline}");
        assert_eq!(result["comparison_would_accept"], true, "{baseline}");
        assert_eq!(result["baseline"]["profile"], ALIAS_PROFILE);
        assert_eq!(result["baseline"]["canonical_home"], CANONICAL);
        assert_eq!(
            result["moved"],
            json!([{
                "historical": HISTORICAL, "canonical": CANONICAL, "id": REPOSITORY_ID,
                // The five `.id` lines, three `.children` entries and two
                // `.blocked_by` entries of the moved repository's issues,
                // and the peer's `.blocked_by` entry.
                "historical_references": 11, "canonical_references": 0,
            }]),
            "{baseline}"
        );
        assert_eq!(
            result["repositories"],
            json!([
                {"repository": PEER, "id": PEER_ID},
                {"repository": CANONICAL, "id": REPOSITORY_ID},
            ]),
            "{baseline}"
        );
    }
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

#[test]
fn a_human_reader_sees_whether_the_rewrite_may_proceed() {
    let scratch = Scratch::new();
    let output = scratch.run_unchecked(&[
        "compare-repo-moves",
        "--rewrite-preflight",
        "--human",
        "--baseline",
        evidence("candidate.json").to_str().expect("UTF-8 path"),
        "--alias-settings",
        evidence("settings-candidate.json")
            .to_str()
            .expect("UTF-8 path"),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", explain(&output));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains(&format!(
            "The frontmatter rewrite of {HISTORICAL} to {CANONICAL} may proceed"
        )),
        "{text}"
    );
}

#[test]
fn a_baseline_without_an_approved_alias_refuses_the_rewrite() {
    let scratch = Scratch::new();
    // The step 2 capture: taken before the move, under settings that approve
    // no alias. The rollback capture is the same kind of evidence.
    for baseline in ["baseline.json", "baseline-evaluation.json", "rollback.json"] {
        let output = scratch.preflight(&evidence(baseline), &evidence("settings-candidate.json"));
        let errors = refused(&output);
        let error = one(&errors, "repository_move.baseline_not_alias_intact");
        assert_eq!(error["detail"]["reason"], "no_approved_alias", "{baseline}");
        assert_eq!(
            error["detail"]["repositories"],
            json!([HISTORICAL]),
            "{baseline}"
        );
        assert_eq!(error["retryable"], false);
    }
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

#[test]
fn a_preflight_with_no_moved_repository_refuses() {
    let scratch = Scratch::new();
    let output = scratch.preflight(
        &evidence("baseline.json"),
        &evidence("settings-baseline.json"),
    );
    let error = one(
        &refused(&output),
        "repository_move.baseline_not_alias_intact",
    );
    assert_eq!(error["detail"]["reason"], "no_approved_alias");
    assert_eq!(error["detail"]["repositories"], json!([]));
}

#[test]
fn a_baseline_whose_frontmatter_already_names_the_canonical_repository_refuses() {
    let scratch = Scratch::new();
    // The candidate capture as it would be after the rewrite: every
    // reference to the moved repository spelt with its canonical name.
    let text = fs::read_to_string(evidence("candidate.json")).expect("retained capture");
    let rewritten: Value =
        serde_json::from_str(&text.replace(&format!("{HISTORICAL}#"), &format!("{CANONICAL}#")))
            .expect("a rewritten capture");
    assert_ne!(
        rewritten,
        retained("candidate.json"),
        "nothing was rewritten"
    );
    let baseline = scratch.write("rewritten.json", &rewritten);
    let output = scratch.preflight(&baseline, &evidence("settings-candidate.json"));
    let error = one(
        &refused(&output),
        "repository_move.baseline_not_alias_intact",
    );
    assert_eq!(error["detail"]["reason"], "references_already_canonical");
    assert_eq!(error["detail"]["repositories"], json!([HISTORICAL]));

    // A partial rewrite is no baseline either: one issue already rewritten.
    let partial: Value = serde_json::from_str(&text.replacen(
        &format!(".blocked_by: [{HISTORICAL}#5]"),
        &format!(".blocked_by: [{CANONICAL}#5]"),
        1,
    ))
    .expect("a partly rewritten capture");
    assert_ne!(partial, retained("candidate.json"), "nothing was rewritten");
    let baseline = scratch.write("partial.json", &partial);
    let output = scratch.preflight(&baseline, &evidence("settings-candidate.json"));
    let error = one(
        &refused(&output),
        "repository_move.baseline_not_alias_intact",
    );
    assert_eq!(error["detail"]["reason"], "references_already_canonical");
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

/// Each planned settings variant that leaves one reached repository without
/// its full enrolment, and the entries the refusal names as missing.
fn unenrolled_settings() -> Vec<(&'static str, Value, &'static str, Value)> {
    vec![
        (
            "an unmoved repository missing from enrolled_repositories",
            settings_with(|evidence| remove(&mut evidence["enrolled_repositories"], PEER)),
            PEER,
            json!(["enrolled_repositories"]),
        ),
        (
            "an unmoved repository missing only its ordering entry",
            settings_with(|evidence| remove(&mut evidence["ordering"], &PEER_ID.to_string())),
            PEER,
            json!(["ordering"]),
        ),
        (
            "an unmoved repository missing only its historical_ids entry",
            settings_with(|evidence| remove(&mut evidence["historical_ids"], PEER)),
            PEER,
            json!(["historical_ids"]),
        ),
        (
            "an unmoved repository enrolled with another ID",
            settings_with(|evidence| {
                evidence["enrolled_repositories"][PEER] = json!(PEER_ID + 1);
            }),
            PEER,
            json!(["enrolled_repositories"]),
        ),
        (
            "the moved repository with neither an approval nor an enrolment",
            settings_with(|evidence| {
                evidence["approvals"] = json!([]);
                evidence["approved_destinations"] = json!([]);
            }),
            CANONICAL,
            json!(["enrolled_repositories"]),
        ),
        (
            "the moved repository missing only its ordering entry",
            settings_with(|evidence| {
                remove(&mut evidence["ordering"], &REPOSITORY_ID.to_string());
            }),
            CANONICAL,
            json!(["ordering"]),
        ),
        (
            "the moved repository missing only its historical_ids entry",
            settings_with(|evidence| {
                // The approval needs the entry too; a separately enrolled
                // canonical name does not.
                evidence["approvals"] = json!([]);
                evidence["approved_destinations"] = json!([]);
                evidence["enrolled_repositories"][CANONICAL] = json!(REPOSITORY_ID);
                remove(&mut evidence["historical_ids"], HISTORICAL);
            }),
            CANONICAL,
            json!(["historical_ids"]),
        ),
    ]
}

#[test]
fn planned_settings_that_miss_a_reached_repository_refuse_naming_it() {
    let scratch = Scratch::new();
    for (case, settings, repository, missing) in unenrolled_settings() {
        let settings = scratch.write("settings.json", &settings);
        let output = scratch.preflight(&evidence("candidate.json"), &settings);
        let errors = refused(&output);
        let error = one(&errors, "repository_move.enrolment_missing");
        assert_eq!(
            error["detail"]["repositories"],
            json!([{"repository": repository, "side": "settings", "missing": missing}]),
            "{case}"
        );
        assert!(
            error["problem"]
                .as_str()
                .is_some_and(|text| text.contains(repository)),
            "{case}: the message names the repository: {error}"
        );
    }
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

#[test]
fn a_baseline_that_did_not_enrol_a_reached_repository_refuses_naming_it() {
    let scratch = Scratch::new();
    // The candidate capture as if its settings had left the unmoved peer
    // unenrolled: it still plans, but a comparison cannot key its issues.
    let mut capture = retained("candidate.json");
    let evidence_value = &mut capture["alias_evidence"];
    remove(&mut evidence_value["enrolled_repositories"], PEER);
    remove(&mut evidence_value["ordering"], &PEER_ID.to_string());
    let baseline = scratch.write("unenrolled.json", &capture);
    let replay = scratch.run(&[
        "plan",
        "--offline",
        "--from-bundle",
        baseline.to_str().expect("UTF-8 path"),
    ]);
    assert_eq!(replay.status.code(), Some(0), "{}", explain(&replay));
    let output = scratch.preflight(&baseline, &evidence("settings-candidate.json"));
    let error = one(&refused(&output), "repository_move.enrolment_missing");
    assert_eq!(
        error["detail"]["repositories"],
        json!([{"repository": PEER, "side": "baseline", "missing": ["enrolled_repositories"]}])
    );
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

#[test]
fn both_refusals_are_reported_together() {
    let scratch = Scratch::new();
    let settings = scratch.write(
        "settings.json",
        &settings_with(|evidence| remove(&mut evidence["enrolled_repositories"], PEER)),
    );
    let output = scratch.preflight(&evidence("baseline.json"), &settings);
    let errors = refused(&output);
    one(&errors, "repository_move.baseline_not_alias_intact");
    let error = one(&errors, "repository_move.enrolment_missing");
    // The baseline names the moved repository by its historical name, which
    // the planned settings no longer enrol, and the peer is missing too.
    assert_eq!(
        error["detail"]["repositories"],
        json!([
            {"repository": HISTORICAL, "side": "settings", "missing": ["enrolled_repositories"]},
            {"repository": PEER, "side": "settings", "missing": ["enrolled_repositories"]},
        ])
    );
}

#[test]
fn invalid_planned_settings_refuse_before_any_check() {
    let scratch = Scratch::new();
    let settings = scratch.write("settings.json", &json!({"settings": "something else"}));
    let output = scratch.preflight(&evidence("candidate.json"), &settings);
    assert_eq!(output.status.code(), Some(2), "{}", explain(&output));
    let errors = lines(&output.stderr);
    assert!(
        errors
            .iter()
            .any(|line| line["code"] == "repository_alias.settings_invalid"),
        "{}",
        explain(&output)
    );
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

#[test]
fn the_preflight_declares_no_network_and_takes_only_its_own_flags() {
    let scratch = Scratch::new();
    let output = scratch.run(&["compare-repo-moves", "--help"]);
    assert_eq!(output.status.code(), Some(0), "{}", explain(&output));
    let described = lines(&output.stdout);
    let command = described
        .iter()
        .find(|line| line["_schema"]["id"] == "parley.command")
        .expect("the command declaration");
    assert_eq!(command["effects"]["network"], false);
    assert!(
        command["emits"]
            .as_array()
            .expect("emits")
            .iter()
            .any(|schema| schema["id"] == "taskalisk.repository_rewrite_preflight"),
        "{command}"
    );
    assert!(
        described.iter().any(|line| line["event"] == "schema"
            && line["id"] == "taskalisk.repository_rewrite_preflight"),
        "the result schema is not described"
    );

    let baseline = evidence("candidate.json");
    let baseline = baseline.to_str().expect("UTF-8 path");
    let settings = evidence("settings-candidate.json");
    let settings = settings.to_str().expect("UTF-8 path");
    for arguments in [
        // The preflight compares against no candidate and no execution scope.
        vec![
            "--rewrite-preflight",
            "--baseline",
            baseline,
            "--alias-settings",
            settings,
            "--candidate",
            baseline,
        ],
        vec![
            "--rewrite-preflight",
            "--baseline",
            baseline,
            "--alias-settings",
            settings,
            "--execution-scope",
            settings,
        ],
        // It needs both inputs.
        vec!["--rewrite-preflight", "--baseline", baseline],
        vec!["--rewrite-preflight", "--alias-settings", settings],
        // The settings belong to the preflight alone.
        vec![
            "--baseline",
            baseline,
            "--candidate",
            baseline,
            "--alias-settings",
            settings,
        ],
        vec![
            "--rewrite-preflight",
            "--rewrite-preflight",
            "--baseline",
            baseline,
            "--alias-settings",
            settings,
        ],
    ] {
        let mut all = vec!["compare-repo-moves"];
        all.extend(arguments.iter().copied());
        let output = scratch.run(&all);
        assert_eq!(
            output.status.code(),
            Some(3),
            "{all:?}: {}",
            explain(&output)
        );
        assert!(output.stdout.is_empty(), "{all:?}");
    }
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

#[test]
fn a_baseline_that_cannot_be_compared_refuses() {
    let scratch = Scratch::new();
    // Settings in place of a capture.
    let output = scratch.preflight(
        &evidence("settings-candidate.json"),
        &evidence("settings-candidate.json"),
    );
    let error = one(
        &refused(&output),
        "repository_move.rewrite_preflight_refused",
    );
    assert_eq!(error["detail"]["reason"], "baseline_invalid");

    // A capture whose plan does not compile: one issue's frontmatter is
    // invalid, so a comparison could only call the graph unverifiable.
    let text = fs::read_to_string(evidence("candidate.json")).expect("retained capture");
    let invalid: Value = serde_json::from_str(&text.replacen(
        &format!(".id: {HISTORICAL}#5\\n.kind: task"),
        &format!(".id: {HISTORICAL}#5\\n.kind: unknown-kind"),
        1,
    ))
    .expect("an invalid capture");
    assert_ne!(invalid, retained("candidate.json"), "nothing was changed");
    let baseline = scratch.write("invalid.json", &invalid);
    let output = scratch.preflight(&baseline, &evidence("settings-candidate.json"));
    let error = one(
        &refused(&output),
        "repository_move.rewrite_preflight_refused",
    );
    assert_eq!(error["detail"]["reason"], "baseline_incomplete");
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

#[test]
fn planned_settings_that_would_not_verify_refuse_with_the_alias_refusal() {
    let scratch = Scratch::new();
    // Every reached repository is enrolled, but the destination is no longer
    // approved, so plan --alias-settings would refuse the alias.
    let settings = scratch.write(
        "settings.json",
        &settings_with(|evidence| evidence["approved_destinations"] = json!([])),
    );
    let output = scratch.preflight(&evidence("candidate.json"), &settings);
    let error = one(
        &refused(&output),
        "repository_move.rewrite_preflight_refused",
    );
    assert_eq!(error["detail"]["reason"], "settings_refused");
    assert_eq!(
        error["detail"]["refusal"],
        json!({"code": "destination_outside_scope", "repository": CANONICAL})
    );
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

#[test]
fn an_approved_alias_the_baseline_never_references_refuses() {
    let scratch = Scratch::new();
    // A second approved move, of a repository no issue of the graph names, so
    // the baseline shows nothing a rewrite of it would change.
    let (old, new, id) = ("flyingrobots/unreferenced", "taskalisk/unreferenced", 42);
    let approve = |evidence: &mut Value| {
        evidence["approvals"]
            .as_array_mut()
            .expect("approvals")
            .push(json!({"historical": old, "canonical": new, "id": id}));
        evidence["approved_destinations"]
            .as_array_mut()
            .expect("destinations")
            .push(json!(new));
        evidence["historical_ids"][old] = json!(id);
        evidence["ordering"][id.to_string()] = json!(old);
    };
    let mut capture = retained("candidate.json");
    approve(&mut capture["alias_evidence"]);
    capture["alias_evidence"]["bindings"][new] = json!({"bound": {"canonical": new, "id": id}});
    capture["alias_evidence"]["bindings"][old] = json!("absent");
    capture["parameters"]["read_scope"]["repositories"]
        .as_array_mut()
        .expect("read scope")
        .push(json!(new));
    let baseline = scratch.write("unreferenced.json", &capture);
    let replay = scratch.run(&[
        "plan",
        "--offline",
        "--from-bundle",
        baseline.to_str().expect("UTF-8 path"),
    ]);
    assert_eq!(replay.status.code(), Some(0), "{}", explain(&replay));
    let mut settings = settings_with(approve);
    settings["parameters"]["read_scope"]["repositories"]
        .as_array_mut()
        .expect("read scope")
        .push(json!(new));
    let settings = scratch.write("settings.json", &settings);
    let output = scratch.preflight(&baseline, &settings);
    let error = one(
        &refused(&output),
        "repository_move.baseline_not_alias_intact",
    );
    assert_eq!(error["detail"]["reason"], "no_historical_reference");
    assert_eq!(error["detail"]["repositories"], json!([old]));
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

/// The candidate capture planned from `roots` instead of no roots. A run
/// with roots reads no home inventory of open issues (bundle rule OB6).
fn capture_with_roots(roots: &[&str]) -> Value {
    let mut capture = retained("candidate.json");
    capture["parameters"]["roots"] = json!(roots);
    remove(&mut capture["observations"], "home_open_issues");
    capture
}

#[test]
fn planned_settings_that_reach_other_roots_or_another_home_refuse() {
    let scratch = Scratch::new();
    // The review's probe: a root in a repository that is in read scope but
    // enrolled nowhere, so the rewritten capture would reach it and the
    // comparison would refuse after the writes.
    let mut added_root = retained("settings-candidate.json");
    added_root["parameters"]["roots"] = json!(["flyingrobots/unenrolled-x#1"]);
    added_root["parameters"]["read_scope"]["repositories"]
        .as_array_mut()
        .expect("read scope")
        .push(json!("flyingrobots/unenrolled-x"));
    let mut changed_home = retained("settings-candidate.json");
    changed_home["parameters"]["home"] = json!(PEER);
    let mut changed_root = retained("settings-candidate.json");
    changed_root["parameters"]["roots"] = json!([format!("{HISTORICAL}#4")]);
    for (case, settings, baseline, reason) in [
        (
            "an added root",
            added_root,
            retained("candidate.json"),
            "settings_roots_differ",
        ),
        (
            "a changed home",
            changed_home,
            retained("candidate.json"),
            "settings_home_differs",
        ),
        (
            "a changed root",
            changed_root,
            capture_with_roots(&[&format!("{HISTORICAL}#3")]),
            "settings_roots_differ",
        ),
    ] {
        let settings = scratch.write("settings.json", &settings);
        let baseline = scratch.write("baseline.json", &baseline);
        let output = scratch.preflight(&baseline, &settings);
        let error = one(
            &refused(&output),
            "repository_move.rewrite_preflight_refused",
        );
        assert_eq!(error["detail"]["reason"], reason, "{case}");
    }
    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}

#[test]
fn planned_settings_may_respell_the_home_and_roots_with_the_canonical_name() {
    let scratch = Scratch::new();
    let mut home = retained("settings-candidate.json");
    home["parameters"]["home"] = json!(CANONICAL);
    let mut root = retained("settings-candidate.json");
    root["parameters"]["roots"] = json!([format!("{CANONICAL}#3")]);
    for (case, settings, baseline) in [
        ("a respelled home", home, retained("candidate.json")),
        (
            "a respelled root",
            root,
            capture_with_roots(&[&format!("{HISTORICAL}#3")]),
        ),
    ] {
        let settings = scratch.write("settings.json", &settings);
        let baseline = scratch.write("baseline.json", &baseline);
        let result = ready(&scratch.preflight(&baseline, &settings));
        assert_eq!(result["verdict"], "ready", "{case}");
    }
}

#[test]
fn planned_settings_with_another_ordering_anchor_refuse() {
    let scratch = Scratch::new();
    // A consistent anchor, but not the baseline's: ties would order the
    // peer's issues by another name, and the comparison would differ.
    let settings = scratch.write(
        "settings.json",
        &settings_with(|evidence| {
            evidence["ordering"][PEER_ID.to_string()] = json!("flyingrobots/peer-old");
            evidence["historical_ids"]["flyingrobots/peer-old"] = json!(PEER_ID);
        }),
    );
    let output = scratch.preflight(&evidence("candidate.json"), &settings);
    let error = one(&refused(&output), "repository_move.enrolment_missing");
    assert_eq!(
        error["detail"]["repositories"],
        json!([{"repository": PEER, "side": "settings", "missing": ["ordering"]}])
    );
}

#[test]
fn planned_settings_that_approve_an_alias_the_baseline_does_not_refuse() {
    let scratch = Scratch::new();
    // The baseline approves the rehearsal's alias; the settings approve it
    // and a second one, whose rewrite would have no alias-intact baseline.
    let (old, new, id) = ("flyingrobots/second-move", "taskalisk/second-move", 42);
    let settings = scratch.write(
        "settings.json",
        &settings_with(|evidence| {
            evidence["approvals"]
                .as_array_mut()
                .expect("approvals")
                .push(json!({"historical": old, "canonical": new, "id": id}));
            evidence["approved_destinations"]
                .as_array_mut()
                .expect("destinations")
                .push(json!(new));
            evidence["historical_ids"][old] = json!(id);
            evidence["ordering"][id.to_string()] = json!(old);
        }),
    );
    let output = scratch.preflight(&evidence("candidate.json"), &settings);
    let error = one(
        &refused(&output),
        "repository_move.baseline_not_alias_intact",
    );
    assert_eq!(error["detail"]["reason"], "no_approved_alias");
    assert_eq!(error["detail"]["repositories"], json!([old]));
}

/// `skills/taskalisk/SKILL.md`, `compare-repo-moves-rewrite-preflight-lines`:
/// `--rewrite-preflight --baseline FILE --alias-settings FILE` prints
/// `taskalisk.repository_rewrite_preflight` (`verdict: ready`) instead of a
/// comparison line, only when the baseline is alias-intact and the planned
/// settings enrol every reached repository, reading only the two files.
#[test]
fn skill_claim_compare_repo_moves_rewrite_preflight_lines() {
    let scratch = Scratch::new();
    let ok = scratch.preflight(
        &evidence("candidate.json"),
        &evidence("settings-candidate.json"),
    );
    let stdout_lines = lines(&ok.stdout);
    let result = ready(&ok);
    assert_eq!(
        result["_schema"]["id"],
        "taskalisk.repository_rewrite_preflight"
    );
    assert_eq!(result["verdict"], "ready");
    assert!(
        !stdout_lines
            .iter()
            .any(|line| line["_schema"]["id"] == "taskalisk.repository_move_comparison"),
        "rewrite preflight printed a comparison line: {stdout_lines:?}"
    );

    let not_alias_intact = scratch.preflight(
        &evidence("baseline.json"),
        &evidence("settings-candidate.json"),
    );
    one(
        &refused(&not_alias_intact),
        "repository_move.baseline_not_alias_intact",
    );

    let missing_peer = scratch.write(
        "missing-peer.json",
        &settings_with(|evidence| remove(&mut evidence["enrolled_repositories"], PEER)),
    );
    let unenrolled = scratch.preflight(&evidence("candidate.json"), &missing_peer);
    one(&refused(&unenrolled), "repository_move.enrolment_missing");

    assert_eq!(scratch.github_calls(), "", "the preflight read GitHub");
}
