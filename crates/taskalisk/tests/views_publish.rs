//! `taskalisk views publish` against the fake `gh` (`tests/fake_gh.py`) and a
//! temporary git repository with a local `origin` (taskalisk/taskalisk#279).
//! The command writes each enrolled container's generated comment under the
//! write protocol of `docs/views.md`. It never writes an issue body or a
//! human-authored comment.
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use issue_dag_git::GitRepository;
use serde_json::{Value, json};
use taskalisk::views_ledger::{
    BASELINE_REF, CommentIdentity, Digest, Ledger, ProfileIdentity, Publication, RendererIdentity,
    RunIdentity, STATE_REF,
};

mod fixture_executable;

static NEXT: AtomicUsize = AtomicUsize::new(0);

const PROFILE: &str = "taskalisk/cross-repository-pull-requests/1";
const AUTHOR: &str = "github-actions[bot]";
const HUMAN: &str = "A person wrote this comment. The publisher must leave it alone.";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

fn task(id: &str) -> String {
    format!(
        "```yaml\n.dag: issue-dag/2\n.id: {id}\n.kind: task\n.type: feature\n.blocked_by: []\n.size_hours: 1\n```\n\n## Outcome\n\nText.\n"
    )
}

fn container(id: &str, children: &[&str]) -> String {
    format!(
        "```yaml\n.dag: issue-dag/2\n.id: {id}\n.kind: container\n.type: feature\n.children: [{}]\n```\n\n## Outcome\n\nText.\n",
        children.join(", ")
    )
}

fn issue(id: u64, body: &str) -> Value {
    json!({"id": id, "title": format!("Issue {id}"), "state": "open", "labels": [], "body": body,
           "author": "owner", "association": "OWNER"})
}

fn planted(container: &str, kind: &str) -> String {
    let digest = "a".repeat(64);
    let text = "b".repeat(64);
    format!(
        "<!-- taskalisk:view v1 container={container} kind={kind} renderer=1 profile={PROFILE} digest={digest} text={text} -->\nPlanted {container}.\n"
    )
}

fn backlog() -> Value {
    json!({
        "home": "o/r",
        "blocked_by": {},
        "collaborators": {"o/r": ["owner"]},
        "writer": {"login": AUTHOR, "type": "Bot"},
        "prs": [],
        "issues": {
            "o/r#1": issue(1, &container("o/r#1", &["o/r#10", "o/r#20"])),
            "o/r#10": issue(10, &container("o/r#10", &["o/r#11"])),
            "o/r#11": issue(11, &task("o/r#11")),
            "o/r#20": issue(20, &container("o/r#20", &[])),
        },
        "issue_comments": {
            "1001": {"id": 1001, "issue": "o/r#1", "author": AUTHOR, "author_type": "Bot", "body": planted("o/r#1", "roadmap")},
            "1010": {"id": 1010, "issue": "o/r#10", "author": AUTHOR, "author_type": "Bot", "body": planted("o/r#10", "milestone")},
            "1020": {"id": 1020, "issue": "o/r#20", "author": AUTHOR, "author_type": "Bot", "body": planted("o/r#20", "milestone")},
            "9001": {"id": 9001, "issue": "o/r#1", "author": "owner", "author_type": "User", "body": HUMAN},
        }
    })
}

fn enrollments() -> Value {
    json!({
        "version": 1,
        "enrollments": [
            {"container": "o/r#1", "comment_id": 1001, "expected_author": AUTHOR},
            {"container": "o/r#10", "comment_id": 1010, "expected_author": AUTHOR},
            {"container": "o/r#20", "comment_id": 1020, "expected_author": AUTHOR},
        ]
    })
}

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(state: &Value) -> Self {
        Self::with_enrollments(state, &enrollments())
    }

    fn with_enrollments(state: &Value, enrollments: &Value) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "taskalisk-views-publish-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).expect("a temporary directory");
        let dir = dir.canonicalize().expect("a canonical directory");
        let gh = dir.join("bin/gh");
        fixture_executable::write(
            &gh,
            format!(
                "#!/bin/sh\nexec python3 '{}' \"$@\"\n",
                root().join("tests/fake_gh.py").display()
            ),
            0o755,
        );
        fs::write(dir.join("state.json"), state.to_string()).expect("the state");
        fs::write(dir.join("log"), "").expect("the log");
        let repo = dir.join("repo");
        let origin = dir.join("origin.git");
        fs::create_dir_all(&repo).expect("the repository");
        git(&repo, &["init", "-q", "-b", "main"]);
        fs::create_dir_all(repo.join(".taskalisk/views")).expect("the enrolment directory");
        fs::write(
            repo.join(".taskalisk/views/enrollments.json"),
            enrollments.to_string(),
        )
        .expect("the enrolment inventory");
        git(&repo, &["add", ".taskalisk/views/enrollments.json"]);
        git(
            &repo,
            &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "enrol"],
        );
        git(&dir, &["clone", "-q", "--bare", "repo", "origin.git"]);
        git(
            &repo,
            &["remote", "add", "origin", origin.to_str().expect("utf-8")],
        );
        git(&repo, &["fetch", "-q", "origin"]);
        let fixture = Self { dir };
        fixture.capture_enrolled();
        fixture.seed_generated_comments();
        fixture
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }

    fn state(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.dir.join("state.json")).expect("state"))
            .expect("state JSON")
    }

    fn save_state(&self, state: &Value) {
        fs::write(self.dir.join("state.json"), state.to_string()).expect("save state");
    }

    fn comment(&self, id: u64) -> String {
        self.state()["issue_comments"][id.to_string()]["body"]
            .as_str()
            .expect("a comment body")
            .to_owned()
    }

    fn set_comment(&self, id: u64, body: &str) {
        let mut state = self.state();
        state["issue_comments"][id.to_string()]["body"] = json!(body);
        self.save_state(&state);
    }

    fn bodies(&self) -> BTreeMap<String, String> {
        self.state()["issues"]
            .as_object()
            .expect("issues")
            .iter()
            .map(|(id, issue)| {
                (
                    id.clone(),
                    issue["body"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    fn comments(&self) -> BTreeMap<String, String> {
        self.state()["issue_comments"]
            .as_object()
            .expect("comments")
            .iter()
            .map(|(id, comment)| {
                (
                    id.clone(),
                    comment["body"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    fn patches(&self) -> Vec<Vec<String>> {
        fs::read_to_string(self.dir.join("log"))
            .expect("the log")
            .lines()
            .map(|line| serde_json::from_str::<Vec<String>>(line).expect("a logged call"))
            .filter(|call| {
                call.windows(2)
                    .any(|pair| pair == ["-X", "PATCH"] || pair == ["api", "-X"])
                    && call.iter().any(|arg| arg.contains("/issues/comments/"))
            })
            .collect()
    }

    /// When render succeeds, replace the planted bootstrap comments with
    /// generated views whose stored digest is stale, then recapture so the
    /// ledger matches those bytes. A parseable record presents the comment as
    /// a generated view, so the planted stubs would be refused as malformed.
    /// The stale digest keeps the first publish a write. When render fails,
    /// the planted stubs stay: topology refusals happen before section parse.
    fn seed_generated_comments(&self) {
        let rendered = self.render();
        if rendered.status() != 0 {
            return;
        }
        for view in rendered
            .stdout()
            .iter()
            .filter(|line| line["event"] == "view")
        {
            let container = view["container"].as_str().expect("container");
            let id = match container {
                "o/r#1" => 1001,
                "o/r#10" => 1010,
                "o/r#20" => 1020,
                other => panic!("unexpected container {other}"),
            };
            if self
                .state()
                .get("issue_comments")
                .and_then(|comments| comments.get(id.to_string()))
                .is_none()
            {
                continue;
            }
            let text = view["text"].as_str().expect("text");
            self.set_comment(id, &stale_digest(text));
        }
        recapture_all(self);
    }

    fn capture_enrolled(&self) {
        let opened = GitRepository::open(self.repo()).expect("open the fixture repository");
        let mut ledger = Ledger::open(&opened, "origin").expect("open a first-run ledger");
        let inventory: Value = serde_json::from_str(
            &fs::read_to_string(self.repo().join(".taskalisk/views/enrollments.json"))
                .expect("inventory"),
        )
        .expect("inventory JSON");
        for entry in inventory["enrollments"].as_array().expect("enrollments") {
            let container = entry["container"].as_str().expect("container");
            let comment_id = entry["comment_id"].as_u64().expect("comment id");
            let author = entry["expected_author"].as_str().expect("author");
            let (repository, number) = container.split_once('#').expect("container reference");
            let issue: u64 = number.parse().expect("issue number");
            let Some(body) = self
                .state()
                .get("issue_comments")
                .and_then(|comments| comments.get(comment_id.to_string()))
                .and_then(|comment| comment.get("body"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
            else {
                continue;
            };
            let Ok(target) = CommentIdentity::new(repository, issue, comment_id, author) else {
                continue;
            };
            let _ = ledger.capture(
                &Publication {
                    target,
                    view_digest: Digest::of(b"enrolment"),
                    renderer: RendererIdentity::new(1),
                    profile: ProfileIdentity::new(PROFILE),
                    run: RunIdentity::new("enrol"),
                },
                &Digest::of(body.as_bytes()),
            );
        }
        push_ledger_refs(&self.repo());
    }

    fn render(&self) -> Run {
        self.command(&["views", "render"], &["--roadmap", "o/r#1"])
    }

    fn publish(&self, extra: &[&str]) -> Run {
        let mut args = vec!["--roadmap", "o/r#1"];
        args.extend_from_slice(extra);
        self.command(&["views", "publish"], &args)
    }

    fn command(&self, words: &[&str], args: &[&str]) -> Run {
        let mut line: Vec<OsString> = words.iter().map(OsString::from).collect();
        line.push("--repo".into());
        line.push(self.repo().into_os_string());
        line.extend(args.iter().map(OsString::from));
        self.invoke(&line)
    }

    fn invoke(&self, argv: &[OsString]) -> Run {
        let cwd = self.dir.join("cwd");
        fs::create_dir_all(&cwd).expect("the working directory");
        let mut path = self.dir.join("bin").into_os_string();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        let mut command = Command::new(env!("CARGO_BIN_EXE_taskalisk"));
        command
            .current_dir(&cwd)
            .env("PATH", path)
            .env("FAKE_GH_STATE", self.dir.join("state.json"))
            .env("FAKE_GH_LOG", self.dir.join("log"))
            .env("XDG_STATE_HOME", self.dir.join("state"))
            .stdin(Stdio::null());
        for name in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
        ] {
            command.env_remove(name);
        }
        let output = command.args(argv).output().expect("the binary runs");
        Run { output }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

struct Run {
    output: std::process::Output,
}

impl Run {
    fn status(&self) -> i32 {
        self.output.status.code().expect("an exit status")
    }

    fn stdout(&self) -> Vec<Value> {
        lines(&self.output.stdout)
    }

    fn stderr(&self) -> Vec<Value> {
        lines(&self.output.stderr)
    }

    fn explain(&self) -> String {
        format!(
            "exit {:?}\nstdout:\n{}\nstderr:\n{}",
            self.output.status.code(),
            String::from_utf8_lossy(&self.output.stdout),
            String::from_utf8_lossy(&self.output.stderr)
        )
    }

    fn error_codes(&self) -> Vec<String> {
        self.stderr()
            .iter()
            .chain(self.stdout().iter())
            .filter(|line| line["event"] == "error")
            .map(|line| line["code"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    fn publications(&self) -> Vec<Value> {
        self.stdout()
            .into_iter()
            .filter(|line| line["event"] == "publication")
            .collect()
    }
}

fn lines(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn git(dir: &Path, args: &[&str]) {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(name);
        }
    }
    let output = command
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn snapshot(fixture: &Fixture) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    (fixture.bodies(), fixture.comments())
}

fn assert_untouched(
    fixture: &Fixture,
    before: &(BTreeMap<String, String>, BTreeMap<String, String>),
) {
    assert_eq!(fixture.bodies(), before.0, "an issue body changed");
    assert_eq!(
        fixture.comment(9001),
        HUMAN,
        "a human-authored comment changed"
    );
}

fn assert_no_comment_write(fixture: &Fixture, before: &BTreeMap<String, String>) {
    assert_eq!(&fixture.comments(), before, "a comment was written");
    assert!(
        fixture.patches().is_empty(),
        "the run patched a comment: {:?}",
        fixture.patches()
    );
}

/// The skill's result lines for `views publish`: `taskalisk.publication`,
/// one enrolled container's outcome, with `container`, `comment_id`,
/// `outcome`, `digest` and `unsuccessful`.
#[test]
fn skill_claim_views_publish_lines() {
    let fixture = Fixture::new(&backlog());
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let results = run.publications();
    assert_eq!(results.len(), 3, "{}", run.explain());
    for line in &results {
        for field in [
            "container",
            "comment_id",
            "outcome",
            "digest",
            "unsuccessful",
        ] {
            assert!(!line[field].is_null(), "{field} missing: {line}");
        }
        assert_eq!(line["_schema"]["id"], "taskalisk.publication");
    }
}

/// Golden: one write of every enrolled comment, then an unchanged re-run.
#[test]
fn a_first_publish_writes_each_enrolled_comment_and_a_second_writes_nothing() {
    let fixture = Fixture::new(&backlog());
    let before = snapshot(&fixture);
    let rendered = fixture.render();
    assert_eq!(rendered.status(), 0, "{}", rendered.explain());
    let first = fixture.publish(&[]);
    assert_eq!(first.status(), 0, "{}", first.explain());
    for view in rendered
        .stdout()
        .iter()
        .filter(|line| line["event"] == "view")
    {
        let container = view["container"].as_str().expect("container");
        let id = match container {
            "o/r#1" => 1001,
            "o/r#10" => 1010,
            "o/r#20" => 1020,
            other => panic!("unexpected container {other}"),
        };
        assert_eq!(fixture.comment(id), view["text"].as_str().expect("text"));
    }
    assert_untouched(&fixture, &before);
    let after_first = fixture.comments();
    let second = fixture.publish(&[]);
    assert_eq!(second.status(), 0, "{}", second.explain());
    assert_eq!(fixture.comments(), after_first);
    assert_untouched(&fixture, &before);
}

/// Wrong repository, parent, comment ID and author are each refused, and none is rebound.
#[test]
fn a_wrong_repository_parent_comment_id_or_author_is_refused_and_never_rebound() {
    let cases = [
        (
            "repository",
            json!({"version": 1, "enrollments": [
                {"container": "other/repo#1", "comment_id": 1001, "expected_author": AUTHOR},
                {"container": "o/r#10", "comment_id": 1010, "expected_author": AUTHOR},
                {"container": "o/r#20", "comment_id": 1020, "expected_author": AUTHOR},
            ]}),
            None,
        ),
        (
            "parent",
            enrollments(),
            Some(("1010", json!({"issue": "o/r#20"}))),
        ),
        (
            "comment ID",
            json!({"version": 1, "enrollments": [
                {"container": "o/r#1", "comment_id": 1001, "expected_author": AUTHOR},
                {"container": "o/r#10", "comment_id": 1999, "expected_author": AUTHOR},
                {"container": "o/r#20", "comment_id": 1020, "expected_author": AUTHOR},
            ]}),
            None,
        ),
        (
            "author",
            enrollments(),
            Some(("1010", json!({"author": "owner"}))),
        ),
    ];
    for (name, inventory, mutate) in cases {
        let fixture = Fixture::with_enrollments(&backlog(), &inventory);
        if let Some((id, change)) = mutate {
            let mut state = fixture.state();
            for (key, value) in change.as_object().expect("change") {
                state["issue_comments"][id][key] = value.clone();
            }
            fixture.save_state(&state);
        }
        let before = snapshot(&fixture);
        let comments = fixture.comments();
        let run = fixture.publish(&[]);
        assert_eq!(run.status(), 2, "{name}: {}", run.explain());
        assert!(
            run.error_codes().iter().any(|code| code == "view.identity"),
            "{name}: {}",
            run.explain()
        );
        assert_no_comment_write(&fixture, &comments);
        assert_untouched(&fixture, &before);
    }
}

/// An ambiguous enrolment and a deleted target are refused and never rebound.
#[test]
fn an_ambiguous_enrolment_or_a_deleted_target_is_refused() {
    let ambiguous = json!({"version": 1, "enrollments": [
        {"container": "o/r#1", "comment_id": 1001, "expected_author": AUTHOR},
        {"container": "o/r#1", "comment_id": 1010, "expected_author": AUTHOR},
        {"container": "o/r#10", "comment_id": 1010, "expected_author": AUTHOR},
        {"container": "o/r#20", "comment_id": 1020, "expected_author": AUTHOR},
    ]});
    let fixture = Fixture::with_enrollments(&backlog(), &ambiguous);
    let comments = fixture.comments();
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(run.error_codes().iter().any(|code| code == "view.identity"));
    assert_no_comment_write(&fixture, &comments);

    let fixture = Fixture::new(&backlog());
    let mut state = fixture.state();
    state["issue_comments"]
        .as_object_mut()
        .expect("comments")
        .remove("1010");
    fixture.save_state(&state);
    let comments = fixture.comments();
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(run.error_codes().iter().any(|code| code == "view.identity"));
    assert_eq!(fixture.comments(), comments);
    assert!(fixture.comment(1001).starts_with("<!-- taskalisk:view"));
}

/// A run leaves every issue body and every human-authored comment byte for byte unchanged.
#[test]
fn a_publish_run_leaves_issue_bodies_and_human_comments_unchanged() {
    let fixture = Fixture::new(&backlog());
    let before = snapshot(&fixture);
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert_eq!(fixture.bodies(), before.0);
    assert_eq!(fixture.comment(9001), HUMAN);
}

/// The four combinations of version change and input change follow the preflight table.
#[test]
fn the_four_version_and_input_combinations_follow_the_preflight_table() {
    // Unchanged version, changed inputs: write.
    let fixture = Fixture::new(&backlog());
    let first = fixture.publish(&[]);
    assert_eq!(first.status(), 0, "{}", first.explain());
    let mut state = fixture.state();
    state["issues"]["o/r#11"]["state"] = json!("closed");
    state["issues"]["o/r#11"]["state_reason"] = json!("completed");
    fixture.save_state(&state);
    let changed = fixture.publish(&[]);
    assert_eq!(changed.status(), 0, "{}", changed.explain());
    let rendered = fixture.render();
    assert_eq!(
        fixture.comment(1010),
        rendered.view_text("o/r#10"),
        "an input change publishes the new text"
    );

    // Unchanged version, unchanged inputs: nothing to write.
    let after = fixture.comments();
    let again = fixture.publish(&[]);
    assert_eq!(again.status(), 0, "{}", again.explain());
    assert_eq!(fixture.comments(), after);

    // Changed version, unchanged inputs, no reviewed run: refuse.
    let fixture = Fixture::new(&backlog());
    let older = fixture.comment(1010).replace("renderer=1", "renderer=0");
    fixture.set_comment(1010, &older);
    recapture(&fixture, 1010, &older);
    let comments = fixture.comments();
    let upgrade = fixture.publish(&[]);
    assert_eq!(upgrade.status(), 2, "{}", upgrade.explain());
    assert!(
        upgrade
            .error_codes()
            .iter()
            .any(|code| code == "view.upgrade"),
        "{}",
        upgrade.explain()
    );
    assert_no_comment_write(&fixture, &comments);

    // Changed version, changed inputs, no reviewed run: still refuse.
    let mut state = fixture.state();
    state["issues"]["o/r#11"]["state"] = json!("closed");
    state["issues"]["o/r#11"]["state_reason"] = json!("completed");
    fixture.save_state(&state);
    let both = fixture.publish(&[]);
    assert_eq!(both.status(), 2, "{}", both.explain());
    assert!(both.error_codes().iter().any(|code| code == "view.upgrade"));
    assert_no_comment_write(&fixture, &comments);

    // The explicit reviewed run may publish a version change.
    let reviewed = fixture.publish(&["--reviewed"]);
    assert_eq!(reviewed.status(), 0, "{}", reviewed.explain());
}

/// Drift takes precedence over a broken marker and stops the whole run.
#[test]
fn drifted_or_unverified_evidence_stops_the_whole_run_even_when_the_marker_is_broken() {
    let fixture = Fixture::new(&backlog());
    fixture.set_comment(1010, "edited by hand, marker gone\n");
    let comments = fixture.comments();
    let before = snapshot(&fixture);
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.error_codes().iter().any(|code| code == "view.drifted"),
        "{}",
        run.explain()
    );
    assert!(
        !run.error_codes()
            .iter()
            .any(|code| code == "view.malformed"),
        "drift must take precedence over a presentation defect: {}",
        run.explain()
    );
    assert_no_comment_write(&fixture, &comments);
    assert_untouched(&fixture, &before);

    let fixture = Fixture::new(&backlog());
    git(&fixture.repo(), &["update-ref", "-d", STATE_REF]);
    git(
        &fixture.dir.join("origin.git"),
        &["update-ref", "-d", STATE_REF],
    );
    let comments = fixture.comments();
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.error_codes()
            .iter()
            .any(|code| code == "view.unverified"),
        "{}",
        run.explain()
    );
    assert_no_comment_write(&fixture, &comments);
}

/// A ledger-verified malformed comment is refused locally while valid peers publish.
#[test]
fn a_verified_malformed_comment_is_refused_locally_while_valid_peers_publish() {
    let fixture = Fixture::new(&backlog());
    let malformed = "this comment matches the ledger and cannot be parsed\n";
    fixture.set_comment(1010, malformed);
    recapture_replace(&fixture, 1010, malformed);
    let before = snapshot(&fixture);
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.error_codes()
            .iter()
            .any(|code| code == "view.malformed"),
        "{}",
        run.explain()
    );
    assert_eq!(fixture.comment(1010), malformed);
    let rendered = fixture.render();
    assert_eq!(fixture.comment(1001), rendered.view_text("o/r#1"));
    assert_eq!(fixture.comment(1020), rendered.view_text("o/r#20"));
    assert_untouched(&fixture, &before);
}

/// `mismatch` and `outcome-unknown` make the run unsuccessful.
#[test]
fn mismatch_and_outcome_unknown_make_the_run_unsuccessful() {
    let fixture = Fixture::new(&backlog());
    let mut state = fixture.state();
    state["comment_patch_mismatch"] = json!("neither the previous nor the intended body");
    fixture.save_state(&state);
    let run = fixture.publish(&[]);
    assert_ne!(run.status(), 0, "{}", run.explain());
    assert!(
        run.publications()
            .iter()
            .any(|line| line["outcome"] == "mismatch"),
        "{}",
        run.explain()
    );

    let fixture = Fixture::new(&backlog());
    let mut state = fixture.state();
    state["comment_patch_lost"] = json!(true);
    state["comment_get_fail_after"] = json!(6);
    fixture.save_state(&state);
    let run = fixture.publish(&[]);
    assert_ne!(run.status(), 0, "{}", run.explain());
    assert!(
        run.publications()
            .iter()
            .any(|line| line["outcome"] == "outcome-unknown"),
        "{}",
        run.explain()
    );
}

/// Topology, identity and guard refusals write nothing.
#[test]
fn topology_identity_and_guard_refusals_write_nothing() {
    let mut state = backlog();
    state["issues"]["o/r#1"]["body"] = json!(container("o/r#1", &["o/r#11"]));
    let fixture = Fixture::new(&state);
    let comments = fixture.comments();
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.error_codes()
            .iter()
            .any(|code| code == "view.topology" || code == "roadmap.none"),
        "{}",
        run.explain()
    );
    assert_no_comment_write(&fixture, &comments);

    let fixture = Fixture::new(&backlog());
    let mut state = fixture.state();
    state["issue_comments"]["1010"]["author"] = json!("owner");
    fixture.save_state(&state);
    let comments = fixture.comments();
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(run.error_codes().iter().any(|code| code == "view.identity"));
    assert_no_comment_write(&fixture, &comments);

    let fixture = Fixture::new(&backlog());
    let older = fixture.comment(1001).replace("renderer=1", "renderer=0");
    fixture.set_comment(1001, &older);
    recapture(&fixture, 1001, &older);
    let comments = fixture.comments();
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(run.error_codes().iter().any(|code| code == "view.upgrade"));
    assert_no_comment_write(&fixture, &comments);
}

/// The first target is written and the second request fails: the run reports both.
#[test]
fn a_partial_publication_reports_every_target() {
    let fixture = Fixture::new(&backlog());
    let mut state = fixture.state();
    state["comment_patch_fail_after"] = json!(1);
    fixture.save_state(&state);
    let run = fixture.publish(&[]);
    assert_ne!(run.status(), 0, "{}", run.explain());
    let outcomes: Vec<_> = run
        .publications()
        .iter()
        .map(|line| {
            (
                line["container"].as_str().unwrap_or_default().to_owned(),
                line["outcome"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    assert!(
        outcomes
            .iter()
            .any(|(_, outcome)| outcome == "written-and-verified"),
        "{}",
        run.explain()
    );
    assert!(
        outcomes
            .iter()
            .any(|(_, outcome)| outcome == "failed" || outcome == "outcome-unknown"),
        "{}",
        run.explain()
    );
}

/// An unknown outcome is observed and reconciled against the ledger before any retry.
#[test]
fn an_unknown_outcome_is_observed_before_any_retry() {
    let fixture = Fixture::new(&backlog());
    let mut state = fixture.state();
    state["comment_patch_lost"] = json!(true);
    state["comment_get_fail_after"] = json!(6);
    fixture.save_state(&state);
    let first = fixture.publish(&[]);
    assert_ne!(first.status(), 0, "{}", first.explain());
    let patches_after_first = fixture.patches().len();
    let mut state = fixture.state();
    state
        .as_object_mut()
        .expect("state")
        .remove("comment_patch_lost");
    state
        .as_object_mut()
        .expect("state")
        .remove("comment_get_fail_after");
    fixture.save_state(&state);
    let second = fixture.publish(&[]);
    assert_eq!(second.status(), 0, "{}", second.explain());
    assert_eq!(
        fixture.patches().len(),
        patches_after_first,
        "a retry must observe the lost write before patching again: {}",
        second.explain()
    );
}

/// Identical inputs that render different text are `view.divergence`.
#[test]
fn identical_inputs_that_render_different_text_are_divergence() {
    let fixture = Fixture::new(&backlog());
    let first = fixture.publish(&[]);
    assert_eq!(first.status(), 0, "{}", first.explain());
    let current = fixture.comment(1010);
    // Keep the stored digest, versions and parseable sections; only the visible
    // text changes, then recapture so the ledger matches.
    let body = current.replacen("Issue 11", "Issue 11 diverged", 1);
    assert_ne!(body, current, "the generated milestone view names Issue 11");
    fixture.set_comment(1010, &body);
    recapture(&fixture, 1010, &body);
    let comments = fixture.comments();
    let patches_before = fixture.patches().len();
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.error_codes()
            .iter()
            .any(|code| code == "view.divergence"),
        "{}",
        run.explain()
    );
    assert_eq!(&fixture.comments(), &comments, "a comment was written");
    assert_eq!(
        fixture.patches().len(),
        patches_before,
        "the diverging run patched a comment: {:?}",
        fixture.patches()
    );
}

impl Run {
    fn view_text(&self, container: &str) -> String {
        self.stdout()
            .into_iter()
            .find(|line| line["container"] == container)
            .and_then(|line| line["text"].as_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| panic!("no view of {container}: {}", self.explain()))
    }
}

fn stale_digest(text: &str) -> String {
    let marker = "digest=";
    let start = text.find(marker).expect("a generated record names digest") + marker.len();
    let end = start + 64;
    format!("{}{}{}", &text[..start], "c".repeat(64), &text[end..])
}

fn recapture(fixture: &Fixture, comment_id: u64, body: &str) {
    recapture_inner(fixture, comment_id, body, false);
}

fn recapture_all(fixture: &Fixture) {
    recapture_inner(fixture, 0, "", false);
}

fn recapture_replace(fixture: &Fixture, comment_id: u64, body: &str) {
    recapture_inner(fixture, comment_id, body, true);
}

fn recapture_inner(fixture: &Fixture, comment_id: u64, body: &str, replace_log: bool) {
    let _ = replace_log;
    // The ledger refuses a recapture. Tests that need a new verified body rewrite the
    // target log by capturing into a fresh ledger after deleting the state branch.
    let inventory: Value = serde_json::from_str(
        &fs::read_to_string(fixture.repo().join(".taskalisk/views/enrollments.json"))
            .expect("inventory"),
    )
    .expect("inventory JSON");
    git(&fixture.repo(), &["update-ref", "-d", STATE_REF]);
    git(
        &fixture.repo(),
        &["update-ref", "-d", "refs/taskalisk/views-state-tip"],
    );
    // Recapture rebuilds a first ledger. The surviving baseline is not a
    // descendant of the new capture, so the helper that reconstructs the
    // ledger deletes it locally and, if present, on origin.
    git(&fixture.repo(), &["update-ref", "-d", BASELINE_REF]);
    git(
        &fixture.dir.join("origin.git"),
        &["update-ref", "-d", STATE_REF],
    );
    git(
        &fixture.dir.join("origin.git"),
        &["update-ref", "-d", BASELINE_REF],
    );
    let opened = GitRepository::open(fixture.repo()).expect("open");
    let mut ledger = Ledger::open(&opened, "origin").expect("fresh ledger");
    let mut seen = std::collections::BTreeSet::new();
    for entry in inventory["enrollments"].as_array().expect("enrollments") {
        let container = entry["container"].as_str().expect("container");
        let id = entry["comment_id"].as_u64().expect("comment id");
        if !seen.insert(id) {
            continue;
        }
        let author = entry["expected_author"].as_str().expect("author");
        let (repository, number) = container.split_once('#').expect("ref");
        let issue: u64 = number.parse().expect("issue");
        let text = if id == comment_id {
            body.to_owned()
        } else if let Some(existing) = fixture
            .state()
            .get("issue_comments")
            .and_then(|comments| comments.get(id.to_string()))
            .and_then(|comment| comment.get("body"))
            .and_then(Value::as_str)
        {
            existing.to_owned()
        } else {
            continue;
        };
        let target = CommentIdentity::new(repository, issue, id, author).expect("target");
        ledger
            .capture(
                &Publication {
                    target,
                    view_digest: Digest::of(b"enrolment"),
                    renderer: RendererIdentity::new(1),
                    profile: ProfileIdentity::new(PROFILE),
                    run: RunIdentity::new("re-enrol"),
                },
                &Digest::of(text.as_bytes()),
            )
            .expect("capture");
    }
    push_ledger_refs(&fixture.repo());
}

/// Pushes the rebuilt or captured ledger the way a successful publication
/// does: state branch first, then the baseline that names that tip.
fn push_ledger_refs(repo: &Path) {
    git(
        repo,
        &["push", "-q", "origin", &format!("{STATE_REF}:{STATE_REF}")],
    );
    git(
        repo,
        &[
            "push",
            "-q",
            "origin",
            &format!("{BASELINE_REF}:{BASELINE_REF}"),
        ],
    );
}

/// A ledger-matched generated comment whose sections cannot be parsed is refused locally.
#[test]
fn a_ledger_matched_comment_whose_sections_cannot_be_parsed_is_refused_locally() {
    let fixture = Fixture::new(&backlog());
    let first = fixture.publish(&[]);
    assert_eq!(first.status(), 0, "{}", first.explain());
    let record = fixture
        .comment(1010)
        .lines()
        .next()
        .expect("record")
        .to_owned();
    let broken = format!("{record}\nBroken sections that cannot be parsed.\n");
    fixture.set_comment(1010, &broken);
    recapture(&fixture, 1010, &broken);
    let mut state = fixture.state();
    state["issues"]["o/r#11"]["state"] = json!("closed");
    state["issues"]["o/r#11"]["state_reason"] = json!("completed");
    fixture.save_state(&state);
    let before = snapshot(&fixture);
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.error_codes()
            .iter()
            .any(|code| code == "view.malformed"),
        "{}",
        run.explain()
    );
    assert_eq!(fixture.comment(1010), broken);
    let rendered = fixture.render();
    assert_eq!(fixture.comment(1001), rendered.view_text("o/r#1"));
    assert_eq!(fixture.comment(1020), rendered.view_text("o/r#20"));
    assert!(
        run.publications()
            .iter()
            .any(|line| line["comment_id"] == 1010 && line["outcome"] == "refused"),
        "{}",
        run.explain()
    );
    assert!(
        run.publications().iter().any(|line| {
            line["comment_id"] == 1001 && line["outcome"] == "written-and-verified"
        }),
        "{}",
        run.explain()
    );
    assert_untouched(&fixture, &before);
}

/// A feature-branch enrolment inventory does not select targets when the default branch has none.
#[test]
fn a_feature_branch_inventory_does_not_select_targets_when_the_default_branch_has_none() {
    let fixture = Fixture::new(&backlog());
    git(
        &fixture.repo(),
        &["rm", "-q", ".taskalisk/views/enrollments.json"],
    );
    git(
        &fixture.repo(),
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "drop default-branch inventory",
        ],
    );
    git(&fixture.repo(), &["push", "-q", "origin", "main"]);
    git(
        &fixture.repo(),
        &["checkout", "-q", "-b", "task/enrol-on-feature"],
    );
    fs::create_dir_all(fixture.repo().join(".taskalisk/views")).expect("enrolment directory");
    fs::write(
        fixture.repo().join(".taskalisk/views/enrollments.json"),
        enrollments().to_string(),
    )
    .expect("feature-branch inventory");
    git(
        &fixture.repo(),
        &["add", ".taskalisk/views/enrollments.json"],
    );
    git(
        &fixture.repo(),
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "enrol on a feature branch",
        ],
    );
    git(&fixture.repo(), &["fetch", "-q", "origin"]);
    let comments = fixture.comments();
    let before = snapshot(&fixture);
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.error_codes().iter().any(|code| code == "view.identity"),
        "a missing default-branch inventory must fail closed: {}",
        run.explain()
    );
    assert_no_comment_write(&fixture, &comments);
    assert_untouched(&fixture, &before);
}

/// A rewritten local `origin/HEAD` does not select a feature-branch inventory.
#[test]
fn a_rewritten_origin_head_does_not_select_a_feature_branch_inventory() {
    let fixture = Fixture::new(&backlog());
    git(
        &fixture.repo(),
        &["rm", "-q", ".taskalisk/views/enrollments.json"],
    );
    git(
        &fixture.repo(),
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "drop default-branch inventory",
        ],
    );
    git(&fixture.repo(), &["push", "-q", "origin", "main"]);
    git(&fixture.repo(), &["checkout", "-q", "-b", "enrol"]);
    fs::create_dir_all(fixture.repo().join(".taskalisk/views")).expect("enrolment directory");
    fs::write(
        fixture.repo().join(".taskalisk/views/enrollments.json"),
        enrollments().to_string(),
    )
    .expect("feature-branch inventory");
    git(
        &fixture.repo(),
        &["add", ".taskalisk/views/enrollments.json"],
    );
    git(
        &fixture.repo(),
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "enrol on a feature branch",
        ],
    );
    git(&fixture.repo(), &["push", "-q", "origin", "enrol"]);
    git(
        &fixture.repo(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/enrol",
        ],
    );
    let comments = fixture.comments();
    let before = snapshot(&fixture);
    let run = fixture.publish(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert!(
        run.error_codes().iter().any(|code| code == "view.identity"),
        "{}",
        run.explain()
    );
    assert_no_comment_write(&fixture, &comments);
    assert_untouched(&fixture, &before);
}
