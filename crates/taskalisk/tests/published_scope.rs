//! Published default-branch read scope (RFC-0020, taskalisk/taskalisk#576).
//!
//! A live run admits the regular-file `.taskalisk/scope.toml` fetched from
//! GitHub at the home default-branch commit. The working tree is never
//! authority.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

mod fixture_executable;

static NEXT: AtomicUsize = AtomicUsize::new(0);

const HOME: &str = "acme/app";
const FOREIGN: &str = "other/lib";
const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SCOPE: &str = "version = 1\nrepositories = [\"other/lib\"]\nowners = []\n";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

fn body(id: &str, blocked: &[&str]) -> String {
    let blocked = blocked
        .iter()
        .map(|item| format!("\"{item}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "```yaml\n.dag: issue-dag/2\n.id: {id}\n.kind: task\n.type: feature\n.blocked_by: [{blocked}]\n```\n\n# Task\n\nBody.\n"
    )
}

fn issue(id: u64, reference: &str, blocked: &[&str], association: &str) -> Value {
    json!({
        "id": id,
        "title": reference,
        "state": "open",
        "labels": [],
        "body": body(reference, blocked),
        "state_reason": null,
        "author": "acme",
        "association": association,
    })
}

fn state(scope: Option<&str>) -> Value {
    cross_owner_state(scope)
}

fn home_only_state(scope: Option<&str>) -> Value {
    let mut value = cross_owner_state(scope);
    value["issues"]["acme/app#1"] = issue(1, "acme/app#1", &[], "OWNER");
    value
}

fn cross_owner_state(scope: Option<&str>) -> Value {
    let mut value = json!({
        "home": HOME,
        "default_branch": "main",
        "published_commit": COMMIT,
        "issues": {
            "acme/app#1": issue(1, "acme/app#1", &["other/lib#2"], "OWNER"),
            "other/lib#2": issue(2, "other/lib#2", &[], "OWNER"),
        },
        "repositories": [HOME, FOREIGN],
    });
    if let Some(text) = scope {
        value["published_scope"] = json!({
            "kind": "file",
            "text": text,
        });
    }
    value
}

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(state: &Value) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "taskalisk-scope-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).expect("a temporary directory");
        let dir = dir.canonicalize().expect("a canonical directory");
        fixture_executable::write(
            &dir.join("bin/gh"),
            format!(
                "#!/bin/sh\nexec python3 '{}' \"$@\"\n",
                root().join("tests/fake_gh.py").display()
            ),
            0o755,
        );
        fs::write(dir.join("state.json"), state.to_string()).expect("the state");
        fs::write(dir.join("log"), "").expect("the log");
        let repo = dir.join("repo");
        fs::create_dir_all(&repo).expect("the repository");
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "base",
            ],
        ] {
            let status = Command::new("git")
                .args(args)
                .current_dir(&repo)
                .env("GIT_AUTHOR_NAME", "Fixture")
                .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
                .env("GIT_COMMITTER_NAME", "Fixture")
                .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
                .status()
                .expect("git runs");
            assert!(status.success(), "git {args:?}");
        }
        Self { dir }
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }

    fn write_checkout_scope(&self, text: &str) {
        let dir = self.repo().join(".taskalisk");
        fs::create_dir_all(&dir).expect("the checkout scope directory");
        fs::write(dir.join("scope.toml"), text).expect("the checkout scope");
    }

    fn run(&self, args: &[&str]) -> Run {
        let cwd = self.dir.join("work");
        fs::create_dir_all(&cwd).expect("the working directory");
        let mut path = self.dir.join("bin").into_os_string();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
            .current_dir(&cwd)
            .env("PATH", path)
            .env("FAKE_GH_STATE", self.dir.join("state.json"))
            .env("FAKE_GH_LOG", self.dir.join("log"))
            .env("XDG_STATE_HOME", self.dir.join("state"))
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_ENTERPRISE_TOKEN")
            .env_remove("GITHUB_ENTERPRISE_TOKEN")
            .stdin(Stdio::null())
            .args(args)
            .output()
            .expect("the binary runs");
        Run {
            output,
            cwd,
            log: self.dir.join("log"),
        }
    }

    fn plan(&self, extra: &[&str]) -> Run {
        let repo = self.repo();
        let mut args = vec!["plan", "--repo", repo.to_str().expect("UTF-8")];
        args.extend_from_slice(extra);
        self.run(&args)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

struct Run {
    output: std::process::Output,
    cwd: PathBuf,
    log: PathBuf,
}

impl Run {
    fn status(&self) -> i32 {
        self.output.status.code().expect("an exit status")
    }

    fn lines(&self, stderr: bool) -> Vec<Value> {
        let bytes = if stderr {
            &self.output.stderr
        } else {
            &self.output.stdout
        };
        String::from_utf8_lossy(bytes)
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_str(line).expect("JSON"))
            .collect()
    }

    fn plan_line(&self) -> Value {
        self.lines(false)
            .into_iter()
            .find(|line| line["_schema"]["id"] == "taskalisk.plan")
            .expect("a plan line")
    }

    fn receipt(&self) -> String {
        let boot = &self.lines(false)[0];
        let path = boot["paths"]["receipt"].as_str().expect("a receipt path");
        fs::read_to_string(path).expect("the receipt")
    }

    fn log(&self) -> String {
        fs::read_to_string(&self.log).expect("the gh log")
    }

    fn explain(&self) -> String {
        format!(
            "exit {:?}\nstdout:\n{}\nstderr:\n{}\nlog:\n{}",
            self.output.status.code(),
            String::from_utf8_lossy(&self.output.stdout),
            String::from_utf8_lossy(&self.output.stderr),
            self.log()
        )
    }
}

fn admitted(plan: &Value, repository: &str) -> bool {
    plan["source"]["trust"]["repos"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|item| item == repository)
        || plan["source"]["trust"]["owners"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|item| item == repository.split('/').next().unwrap_or(""))
}

#[test]
fn a_published_repository_list_lets_a_default_plan_follow_the_named_repository() {
    let fixture = Fixture::new(&state(Some(SCOPE)));
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let plan = run.plan_line();
    assert_eq!(plan["ok"], true, "{}", run.explain());
    assert!(admitted(&plan, FOREIGN), "{}", run.explain());
    assert!(
        run.lines(false)
            .iter()
            .any(|line| line["id"] == "other/lib#2"),
        "{}",
        run.explain()
    );
    let receipt = run.receipt();
    assert!(receipt.contains(COMMIT), "{receipt}");
    assert!(receipt.contains("published"), "{receipt}");
}

#[test]
fn a_missing_published_file_keeps_the_home_owner_and_cli_flags() {
    let fixture = Fixture::new(&state(None));
    let refused = fixture.plan(&[]);
    assert_eq!(refused.status(), 2, "{}", refused.explain());
    assert!(
        !admitted(&refused.plan_line(), FOREIGN),
        "{}",
        refused.explain()
    );

    let widened = fixture.plan(&["--trust-repo", FOREIGN]);
    assert_eq!(widened.status(), 0, "{}", widened.explain());
    assert!(
        admitted(&widened.plan_line(), FOREIGN),
        "{}",
        widened.explain()
    );
}

#[test]
fn an_invalid_published_file_fails_closed_before_the_foreign_issue_is_read() {
    let fixture = Fixture::new(&home_only_state(Some(
        "version = 2\nrepositories = []\nowners = []\n",
    )));
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let errors = run.lines(true);
    assert!(
        errors.iter().any(|line| line["code"]
            .as_str()
            .is_some_and(|code| code.contains("scope"))),
        "{}",
        run.explain()
    );
    assert!(
        !run.log().contains("issues?state=open"),
        "an invalid published file still listed issues:\n{}",
        run.log()
    );
}

#[test]
fn a_working_tree_copy_is_not_authority_and_is_reported_when_ignored() {
    let fixture = Fixture::new(&state(Some(SCOPE)));
    fixture.write_checkout_scope("version = 1\nrepositories = [\"evil/repo\"]\nowners = []\n");
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let plan = run.plan_line();
    assert!(admitted(&plan, FOREIGN), "{}", run.explain());
    assert!(!admitted(&plan, "evil/repo"), "{}", run.explain());
    let receipt = run.receipt();
    assert!(
        receipt.contains("scope.toml") && receipt.to_lowercase().contains("ignored"),
        "{receipt}"
    );
}

#[test]
fn a_checkout_scope_alone_does_not_widen_the_default() {
    let fixture = Fixture::new(&state(None));
    fixture.write_checkout_scope(SCOPE);
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(!admitted(&run.plan_line(), FOREIGN), "{}", run.explain());
}

#[test]
fn a_default_branch_settings_file_does_not_grant_read_scope() {
    let mut fixture_state = state(None);
    fixture_state["published_settings"] =
        json!("version = 1\nrepositories = [\"other/lib\"]\nowners = []\n");
    let fixture = Fixture::new(&fixture_state);
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(!admitted(&run.plan_line(), FOREIGN), "{}", run.explain());
    assert!(
        run.log().contains("/git/trees/"),
        "the default-branch tree was not read:\n{}",
        run.log()
    );
    assert!(
        !run.log().contains(&"f".repeat(40)),
        "a default-branch settings blob was read:\n{}",
        run.log()
    );
}

#[test]
fn an_untrusted_author_inside_an_admitted_repository_is_not_a_node() {
    let mut fixture_state = state(Some(SCOPE));
    fixture_state["issues"]["other/lib#2"]["association"] = json!("NONE");
    fixture_state["issues"]["other/lib#2"]["author"] = json!("stranger");
    let fixture = Fixture::new(&fixture_state);
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let findings = run.lines(false);
    assert!(
        findings
            .iter()
            .any(|line| { line["code"] == "issue.untrusted" && line["subject"] == "other/lib#2" }),
        "{}",
        run.explain()
    );
    assert!(
        findings.iter().any(|line| {
            line["id"] == "other/lib#2"
                && line["untrusted"] == true
                && line["opaque"] == true
                && line["title"] == "(untrusted issue)"
        }),
        "{}",
        run.explain()
    );
}

#[test]
fn an_owner_of_an_admitted_repository_stays_trusted() {
    let fixture = Fixture::new(&state(Some(SCOPE)));
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert!(
        run.lines(false)
            .iter()
            .any(|line| line["id"] == "other/lib#2"),
        "{}",
        run.explain()
    );
}

#[test]
fn plan_and_doctor_admit_the_same_published_scope() {
    let fixture = Fixture::new(&state(Some(SCOPE)));
    let plan = fixture.plan(&[]);
    assert_eq!(plan.status(), 0, "{}", plan.explain());
    let doctor = fixture.run(&["doctor", "--repo", HOME]);
    assert_eq!(doctor.status(), 0, "{}", doctor.explain());
    let summary = doctor
        .lines(false)
        .into_iter()
        .find(|line| line["_schema"]["id"] == "taskalisk.doctor")
        .expect("a doctor line");
    assert_eq!(summary["ok"], true, "{}", doctor.explain());
    assert!(doctor.receipt().contains(COMMIT), "{}", doctor.receipt());
    assert!(
        doctor.log().contains("other/lib"),
        "doctor did not read the published repository:\n{}",
        doctor.log()
    );
}

#[test]
fn replay_uses_the_recorded_scope_and_does_not_refetch_it() {
    let fixture = Fixture::new(&state(Some(SCOPE)));
    let captured = fixture.plan(&["--capture-bundle"]);
    assert_eq!(captured.status(), 0, "{}", captured.explain());
    let bundle = fs::read_dir(captured.cwd.join(".parley/receipts"))
        .expect("receipts")
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("bundle.json"))
        .find(|path| path.is_file())
        .expect("a captured bundle");
    let captured_bundle: Value =
        serde_json::from_str(&fs::read_to_string(&bundle).expect("bundle text"))
            .expect("bundle JSON");
    assert_eq!(
        captured_bundle["parameters"]["published_scope"]["commit"], COMMIT,
        "{captured_bundle}"
    );
    assert!(
        captured_bundle["parameters"]["published_scope"]["repositories"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|item| item == FOREIGN),
        "{captured_bundle}"
    );
    fs::write(fixture.dir.join("log"), "").expect("clear the log");
    let replay = fixture.run(&[
        "plan",
        "--offline",
        "--from-bundle",
        bundle.to_str().expect("UTF-8"),
    ]);
    assert_eq!(replay.status(), 0, "{}", replay.explain());
    assert!(
        admitted(&replay.plan_line(), FOREIGN),
        "{}",
        replay.explain()
    );
    assert_eq!(
        replay.log(),
        "",
        "replay refetched GitHub:\n{}",
        replay.log()
    );
}

fn assert_published_path_fails_closed(kind: &str) {
    let mut fixture_state = home_only_state(None);
    fixture_state["published_scope"] = json!({
        "kind": kind,
        "text": SCOPE,
        "target": "elsewhere.toml",
    });
    let fixture = Fixture::new(&fixture_state);
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 2, "{kind}: {}", run.explain());
    assert!(
        run.lines(true).iter().any(|line| line["code"]
            .as_str()
            .is_some_and(|code| code.contains("scope"))),
        "{kind}: {}",
        run.explain()
    );
    assert!(
        !run.log().contains("issues?state=open"),
        "{kind}: {}",
        run.explain()
    );
}

#[test]
fn a_published_symlink_fails_closed() {
    assert_published_path_fails_closed("symlink");
}

#[test]
fn a_published_directory_or_submodule_fails_closed() {
    assert_published_path_fails_closed("directory");
    assert_published_path_fails_closed("submodule");
}

#[test]
fn an_oversized_or_non_utf8_published_file_fails_closed() {
    let oversized = home_only_state(Some(&"a".repeat(16 * 1024 + 1)));
    let fixture = Fixture::new(&oversized);
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.lines(true).iter().any(|line| line["code"]
            .as_str()
            .is_some_and(|code| code.contains("scope"))),
        "{}",
        run.explain()
    );

    let mut raw = home_only_state(None);
    raw["published_scope"] = json!({"kind": "file", "text": [0xff, 0xfe]});
    let fixture = Fixture::new(&raw);
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.lines(true).iter().any(|line| line["code"]
            .as_str()
            .is_some_and(|code| code.contains("scope"))),
        "{}",
        run.explain()
    );
}

#[test]
fn published_names_outside_the_owner_repo_grammar_are_rejected() {
    for text in [
        "version = 1\nrepositories = [\"https://github.com/other/lib\"]\nowners = []\n",
        "version = 1\nrepositories = [\"*\"]\nowners = []\n",
        "version = 1\nrepositories = [\"other/lib/extra\"]\nowners = []\n",
        "version = 1\nrepositories = [\"lib\"]\nowners = []\n",
        "version = 1\nrepositories = []\nowners = [\"other/lib\"]\n",
    ] {
        let fixture = Fixture::new(&home_only_state(Some(text)));
        let run = fixture.plan(&[]);
        assert_eq!(run.status(), 2, "{text}: {}", run.explain());
        assert!(
            run.lines(true).iter().any(|line| line["code"]
                .as_str()
                .is_some_and(|code| code.contains("scope"))),
            "{text}: {}",
            run.explain()
        );
    }
}

fn finding_text(run: &Run) -> String {
    run.lines(false)
        .into_iter()
        .filter(|line| line["code"] == "frontmatter.violation")
        .map(|line| line["message"].as_str().unwrap_or("").to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

fn doctor_d3(run: &Run) -> Vec<Value> {
    run.lines(false)
        .into_iter()
        .filter(|line| line["event"] == "doctor.issue")
        .flat_map(|line| {
            line["findings"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
        })
        .filter(|finding| finding["code"] == "profile.D3")
        .collect()
}

#[test]
fn an_out_of_scope_plan_finding_names_the_unread_reference_and_the_grant() {
    let fixture = Fixture::new(&state(None));
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let text = finding_text(&run);
    assert!(text.contains("other/lib#2"), "{}", run.explain());
    assert!(text.contains(".taskalisk/scope.toml"), "{}", run.explain());
    assert!(text.contains("--trust-repo other/lib"), "{}", run.explain());
}

#[test]
fn an_out_of_scope_doctor_finding_names_the_unread_reference_and_the_published_file() {
    let fixture = Fixture::new(&state(None));
    let run = fixture.run(&["doctor", "--repo", HOME]);
    let findings = doctor_d3(&run);
    assert!(!findings.is_empty(), "{}", run.explain());
    for finding in findings {
        let message = finding["message"].as_str().unwrap_or("");
        let concerns = finding["concerns"].as_str().unwrap_or("");
        assert!(
            concerns.contains("other/lib#2") || message.contains("other/lib#2"),
            "{}",
            run.explain()
        );
        assert!(
            message.contains(".taskalisk/scope.toml"),
            "{}",
            run.explain()
        );
        assert!(
            !message.contains("--trust-repo") && !message.contains("--trust-owner"),
            "{}",
            run.explain()
        );
    }
}

#[test]
fn preview_reports_an_invalid_published_file_as_a_published_scope_failure() {
    let fixture = Fixture::new(&home_only_state(Some(
        "version = 2\nrepositories = []\nowners = []\n",
    )));
    let repo = fixture.repo();
    let run = fixture.run(&[
        "execute",
        "--repo",
        repo.to_str().expect("UTF-8"),
        "--preview-body",
        "acme/app#1",
    ]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        !run.lines(false)
            .iter()
            .any(|line| line["_schema"]["id"] == "taskalisk.body_preview"),
        "{}",
        run.explain()
    );
    let errors = run.lines(true);
    assert!(
        errors.iter().any(|line| {
            line["code"] == "scope.published_invalid"
                && line["remedy"]
                    .as_str()
                    .is_some_and(|remedy| remedy.contains(".taskalisk/scope.toml"))
        }),
        "{}",
        run.explain()
    );
    assert!(
        !errors
            .iter()
            .any(|line| line["code"] == "preflight.preview_incomplete"),
        "{}",
        run.explain()
    );
}

#[test]
fn preview_reports_an_ignored_working_tree_allowlist_and_does_not_admit_it() {
    let fixture = Fixture::new(&state(None));
    fixture.write_checkout_scope("version = 1\nrepositories = [\"other/lib\"]\nowners = []\n");
    let repo = fixture.repo();
    let home = fixture.run(&[
        "execute",
        "--repo",
        repo.to_str().expect("UTF-8"),
        "--preview-body",
        "acme/app#1",
    ]);
    assert_eq!(home.status(), 0, "{}", home.explain());
    let receipt = home.receipt();
    assert!(
        receipt.contains("scope.toml") && receipt.to_lowercase().contains("ignored"),
        "{receipt}"
    );
    let foreign = fixture.run(&[
        "execute",
        "--repo",
        repo.to_str().expect("UTF-8"),
        "--preview-body",
        "other/lib#2",
    ]);
    assert_ne!(foreign.status(), 0, "{}", foreign.explain());
    assert!(
        !foreign
            .lines(false)
            .iter()
            .any(|line| line["_schema"]["id"] == "taskalisk.body_preview"),
        "{}",
        foreign.explain()
    );
}

#[test]
fn preview_receipt_records_the_published_scope_and_omits_the_draft_body() {
    let fixture = Fixture::new(&state(Some(SCOPE)));
    let repo = fixture.repo();
    let run = fixture.run(&[
        "execute",
        "--repo",
        repo.to_str().expect("UTF-8"),
        "--preview-body",
        "other/lib#2",
    ]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let preview = run
        .lines(false)
        .into_iter()
        .find(|line| line["_schema"]["id"] == "taskalisk.body_preview")
        .expect("a body preview");
    let body = preview["body"].as_str().expect("the draft body");
    let digest = preview["body_sha256"].as_str().expect("the body digest");
    let receipt = run.receipt();
    assert!(
        receipt.contains(COMMIT)
            && receipt.contains("sha256:")
            && receipt.contains("other/lib")
            && receipt.contains("published_repositories"),
        "{receipt}"
    );
    assert!(
        !receipt.contains(body) && !receipt.contains(digest),
        "the draft body entered the preview receipt:\n{receipt}"
    );
}

#[test]
fn preview_prints_the_loader_problem_for_an_invalid_published_file() {
    let fixture = Fixture::new(&home_only_state(Some(
        "version = 2\nrepositories = []\nowners = []\n",
    )));
    let repo = fixture.repo();
    let run = fixture.run(&[
        "execute",
        "--repo",
        repo.to_str().expect("UTF-8"),
        "--preview-body",
        "acme/app#1",
    ]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.lines(true).iter().any(|line| {
            line["code"] == "scope.published_invalid"
                && line["problem"] == "the published scope file version is not 1"
        }),
        "{}",
        run.explain()
    );
}

#[test]
fn preview_prints_the_loader_problem_when_the_published_file_cannot_be_read() {
    let mut fixture_state = home_only_state(Some(SCOPE));
    fixture_state["fail_paths"] = json!({
        "repos/acme/app/commits/main": "gh: Not Found (HTTP 404)",
    });
    let fixture = Fixture::new(&fixture_state);
    let repo = fixture.repo();
    let run = fixture.run(&[
        "execute",
        "--repo",
        repo.to_str().expect("UTF-8"),
        "--preview-body",
        "acme/app#1",
    ]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.lines(true).iter().any(|line| {
            line["code"] == "scope.published_unreadable"
                && line["problem"]
                    == "the published read scope could not be read from the default branch"
        }),
        "{}",
        run.explain()
    );
    assert!(
        !run.lines(false)
            .iter()
            .any(|line| line["_schema"]["id"] == "taskalisk.body_preview"),
        "{}",
        run.explain()
    );
}

#[test]
fn a_plan_from_a_checkout_subdirectory_reports_the_ignored_root_copy() {
    let fixture = Fixture::new(&state(None));
    fixture.write_checkout_scope("version = 1\nrepositories = [\"other/lib\"]\nowners = []\n");
    let nested = fixture.repo().join("nested");
    fs::create_dir_all(&nested).expect("a checkout subdirectory");
    let run = fixture.run(&["plan", "--repo", nested.to_str().expect("UTF-8")]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(!admitted(&run.plan_line(), FOREIGN), "{}", run.explain());
    let receipt = run.receipt();
    assert!(
        receipt.contains("scope.toml") && receipt.to_lowercase().contains("ignored"),
        "{receipt}"
    );
}

#[test]
fn a_non_ascii_default_branch_still_loads_the_published_scope() {
    let mut fixture_state = state(Some(SCOPE));
    fixture_state["default_branch"] = json!("主线");
    let fixture = Fixture::new(&fixture_state);
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert!(admitted(&run.plan_line(), FOREIGN), "{}", run.explain());
    assert!(
        run.log().contains("%E4%B8%BB%E7%BA%BF") || run.log().contains("主线"),
        "the default-branch commit was not requested:\n{}",
        run.log()
    );
}
