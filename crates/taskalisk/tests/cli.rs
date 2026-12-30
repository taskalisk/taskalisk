//! The `taskalisk` binary's `plan` against the fake `gh` (`tests/fake_gh.py`,
//! found as `gh` on `PATH`, as `issue-dag-gh`'s own tests find it) and a
//! temporary git repository. The saved GitHub responses and the Python's
//! reference output live in `tests/fixtures/live/`.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Map, Value, json};

#[path = "cli/body_preview.rs"]
mod body_preview;
mod execute_help;
mod fixture_executable;
mod github_reads;
use github_reads::is_github_read;

static NEXT: AtomicUsize = AtomicUsize::new(0);

const PLAN_STATE: &str = include_str!("../../../tests/fixtures/live/plan.json");
const RICH_STATE: &str = include_str!("../../../tests/fixtures/live/rich.json");
const FAILED_STATE: &str = include_str!("../../../tests/fixtures/live/gh-failure.json");
const REFERENCE: &str = include_str!("../../../tests/fixtures/live/rich-python.jsonl");

fn changed_state(state: &str, change: impl FnOnce(&mut Value)) -> String {
    let mut state = serde_json::from_str(state).expect("fixture JSON");
    change(&mut state);
    state.to_string()
}

const HOME: &str = "flyingrobots/geordi";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

/// A fake `gh` on `PATH`, its state, its log, and a git repository with one
/// commit and a branch that names issue 2.
struct Fixture {
    dir: PathBuf,
    home: Option<PathBuf>,
}

impl Fixture {
    /// A fixture whose GitHub responds from the supplied JSON state.
    fn new(state: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "taskalisk-cli-{}-{}",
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
        fs::write(dir.join("state.json"), state).expect("the state");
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
            &["branch", "task/2-home-two"],
            &["branch", "task/22-other"],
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
        Self { dir, home: None }
    }

    /// Use a directory within this fixture as HOME for its child commands.
    fn with_home(mut self, relative: &str) -> Self {
        let home = self.dir.join(relative);
        fs::create_dir_all(&home).expect("fixture home");
        self.home = Some(home.canonicalize().expect("canonical fixture home"));
        self
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }

    /// A command whose `gh` is the fake, run from `cwd` (receipts land there).
    fn command(&self, program: &Path, cwd: &Path) -> Command {
        let mut path = self.dir.join("bin").into_os_string();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        let mut command = Command::new(program);
        command
            .current_dir(cwd)
            .env("PATH", path)
            .env("FAKE_GH_STATE", self.dir.join("state.json"))
            .env("FAKE_GH_LOG", self.dir.join("log"))
            .env("XDG_STATE_HOME", self.dir.join("state"))
            .env_remove("GIT_LOCKS_STORE")
            .stdin(Stdio::null());
        if let Some(home) = &self.home {
            command.env("HOME", home);
        }
        for name in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
        ] {
            command.env_remove(name);
        }
        command
    }

    /// The Rust binary with `args`, from the fixture's directory `cwd`.
    fn run_in(&self, cwd: &str, args: &[&str]) -> Run {
        let cwd = self.dir.join(cwd);
        fs::create_dir_all(&cwd).expect("the working directory");
        let output = self
            .command(Path::new(env!("CARGO_BIN_EXE_taskalisk")), &cwd)
            .args(args)
            .output()
            .expect("the binary runs");
        Run { output, cwd }
    }

    /// The Rust binary planning the fixture's repository with `args`.
    fn plan(&self, args: &[&str]) -> Run {
        let repo = self.repo();
        let mut all = vec!["plan", "--repo", repo.to_str().expect("UTF-8")];
        all.extend_from_slice(args);
        self.run_in("rust", &all)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

struct Run {
    output: Output,
    cwd: PathBuf,
}

impl Run {
    fn status(&self) -> i32 {
        self.output.status.code().expect("an exit status")
    }

    fn stdout(&self) -> Vec<Value> {
        parse(&self.output.stdout)
    }

    fn stderr(&self) -> Vec<Value> {
        parse(&self.output.stderr)
    }

    fn text(&self) -> String {
        String::from_utf8(self.output.stdout.clone()).expect("UTF-8")
    }

    /// The receipt the bootstrap line names.
    fn receipt(&self) -> Vec<Value> {
        let boot = &self.stdout()[0];
        let path = boot["paths"]["receipt"].as_str().expect("a receipt path");
        parse(&fs::read(path).expect("the receipt"))
    }

    fn receipts(&self) -> Vec<PathBuf> {
        fs::read_dir(self.cwd.join(".parley/receipts")).map_or_else(
            |_| Vec::new(),
            |dir| {
                dir.map(|e| e.expect("an entry").path())
                    .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
                    .collect()
            },
        )
    }

    fn explain(&self) -> String {
        format!(
            "exit {:?}\nstdout:\n{}\nstderr:\n{}",
            self.output.status.code(),
            String::from_utf8_lossy(&self.output.stdout),
            String::from_utf8_lossy(&self.output.stderr)
        )
    }
}

fn parse(bytes: &[u8]) -> Vec<Value> {
    let text = std::str::from_utf8(bytes).expect("UTF-8");
    assert!(
        text.is_empty() || text.ends_with('\n'),
        "a stream ends without a line feed"
    );
    text.lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line).expect("each line is JSON");
            assert!(value.is_object(), "each line is an object: {line}");
            value
        })
        .collect()
}

fn schema(line: &Value) -> &str {
    line["_schema"]["id"].as_str().unwrap_or_default()
}

fn of<'a>(lines: &'a [Value], id: &str) -> Vec<&'a Value> {
    lines.iter().filter(|l| schema(l) == id).collect()
}

/// Every line validates against the exact schema it names, by the vendored
/// writer's checker (`tests/validate_lines.py`).
fn assert_valid(lines: &[Value]) {
    let mut child = Command::new("python3")
        .current_dir(root().join("tests"))
        .arg("validate_lines.py")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 runs");
    let text: String = lines.iter().map(|l| l.to_string() + "\n").collect();
    std::io::Write::write_all(child.stdin.as_mut().expect("stdin"), text.as_bytes())
        .expect("the lines are written");
    let out = child.wait_with_output().expect("the validator ends");
    assert!(
        out.status.success(),
        "lines do not validate:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// A line without its envelope (`t`, `seq`, `run`) and without `drop`.
fn payload(line: &Value, drop: &[&str]) -> Map<String, Value> {
    line.as_object()
        .expect("an object")
        .iter()
        .filter(|(k, _)| !["t", "seq", "run"].contains(&k.as_str()) && !drop.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

#[test]
fn a_live_plan_writes_lines_that_validate_and_a_receipt() {
    const BODY_MARKER: &str = "RECEIPT_MUST_OMIT_ISSUE_BODY";
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        let body = &mut state["issues"]["flyingrobots/geordi#3"]["body"];
        *body = json!(format!(
            "{}\n{BODY_MARKER}",
            body.as_str().expect("issue body")
        ));
    }));
    let run = fixture.plan(&["--sem-capacity", "gpu=1"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let out = run.stdout();
    let receipt = run.receipt();
    assert!(run.stderr().is_empty(), "{}", run.explain());
    assert_valid(&out);
    assert_valid(&receipt);
    let receipt_text = fs::read_to_string(&run.receipts()[0]).expect("receipt text");
    assert!(
        receipt_text.contains("Home three"),
        "the receipt omits a trusted title"
    );
    assert!(
        !receipt_text.contains(BODY_MARKER),
        "the receipt holds an issue body"
    );

    // The bootstrap line first, the plan next, the end last.
    assert_eq!(schema(&out[0]), "parley.run.bootstrap");
    assert_eq!(out[0]["tool"], "taskalisk");
    assert_eq!(schema(&out[1]), "taskalisk.plan");
    let end = out.last().expect("an end line");
    assert_eq!(schema(end), "parley.end");
    assert_eq!(end["status"], 0);
    assert_eq!(end["receipt"], out[0]["paths"]["receipt"]);
    // One sequence across the streams and the receipt.
    let seqs: Vec<u64> = out
        .iter()
        .map(|l| l["seq"].as_u64().expect("seq"))
        .collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
    assert!(out.iter().all(|l| l["run"] == out[0]["run"]));

    let plan = &out[1];
    assert_eq!(plan["mode"], "github");
    assert_eq!(plan["outcome"], "compiled");
    assert_eq!(plan["ok"], true);
    assert_eq!(plan["source"]["repository"], HOME);
    assert_eq!(
        plan["frontier"],
        json!([
            "flyingrobots/geordi#3",
            "flyingrobots/echo#5",
            "flyingrobots/bunny#110"
        ])
    );

    // The display input came from the adapters: titles, URLs, branches.
    let node = |id: &str| {
        out.iter()
            .find(|l| {
                l["id"] == id && matches!(schema(l), "taskalisk.node" | "taskalisk.frontier_node")
            })
            .unwrap_or_else(|| panic!("no line for {id}"))
            .clone()
    };
    assert_eq!(node("flyingrobots/geordi#3")["title"], "Home three");
    assert_eq!(
        node("flyingrobots/echo#5")["url"],
        "https://github.com/flyingrobots/echo/issues/5"
    );
    assert_eq!(
        node("flyingrobots/geordi#2")["recoverable_branches"],
        json!(["task/2-home-two"])
    );
    assert_eq!(
        node("flyingrobots/geordi#1")["recoverable_branches"],
        json!([])
    );

    // The receipt: the head, the steps, a copy of every result, the inputs
    // with inv, the end.
    assert_eq!(schema(&receipt[0]), "parley.receipt.head");
    assert_eq!(receipt[0]["resolved"]["command"], "plan");
    for line in &out[1..] {
        assert!(receipt.contains(line), "the receipt lacks {line}");
    }
    let inputs = of(&receipt, "parley.receipt.inputs");
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0]["inputs"][0]["path"], "github:issues");
    assert!(inputs[0]["inv"].as_str().is_some_and(|inv| inv.len() == 64));
    assert_eq!(receipt.last(), Some(end));
    // No issue body enters the receipt.
    let text = fs::read_to_string(out[0]["paths"]["receipt"].as_str().expect("path"))
        .expect("the receipt");
    assert!(!text.contains("```yaml"), "a body reached the receipt");
    // The receipt directory is ignored by git.
    assert_eq!(
        fs::read_to_string(run.cwd.join(".parley/.gitignore")).expect("the .gitignore"),
        "*\n"
    );
}

#[test]
fn a_backlog_with_no_stranger_gives_lines_that_all_validate() {
    let fixture = Fixture::new(PLAN_STATE);
    let run = fixture.plan(&["--root", "flyingrobots/geordi#9"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let (out, receipt) = (run.stdout(), run.receipt());
    assert!(of(&out, "taskalisk.finding").iter().all(|f| !matches!(
        f["code"].as_str(),
        Some("issue.untrusted" | "pull_request.untrusted")
    )));
    assert_valid(&out);
    assert_valid(&receipt);
}

fn review_pr(repo: &str, number: u64, draft: bool, issue: u64) -> Value {
    json!({
        "number": number,
        "isDraft": draft,
        "url": format!("https://github.com/flyingrobots/{repo}/pull/{number}"),
        "author": {"login": "reviewer"},
        "isCrossRepository": false,
        "closingIssuesReferences": [{
            "number": issue,
            "repository": {"name": repo, "owner": {"login": "flyingrobots"}},
        }],
    })
}

#[test]
fn a_live_plan_links_remote_draft_and_ready_prs_with_repository_identity() {
    for (drafts, wanted_status) in [
        (&[true][..], "wip"),
        (&[false][..], "in-review"),
        (&[true, false][..], "in-review"),
    ] {
        let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
            state["collaborators"]["flyingrobots/echo"] = json!({"reviewer": "write"});
            state["collaborators"]["flyingrobots/geordi"] = json!({"reviewer": "write"});
            let mut home_issue = state["issues"]["flyingrobots/geordi#1"].clone();
            home_issue["id"] = json!(105);
            home_issue["body"] = json!(
                home_issue["body"]
                    .as_str()
                    .expect("body")
                    .replace("flyingrobots/geordi#1", "flyingrobots/geordi#5")
                    .replace(".blocked_by: [flyingrobots/echo#5]", ".blocked_by: []")
            );
            state["issues"]["flyingrobots/geordi#5"] = home_issue;
            state["prs"] = json!([review_pr("geordi", 8, true, 5)]);
            state["prs_by_repo"]["flyingrobots/echo"] = json!(
                drafts
                    .iter()
                    .enumerate()
                    .map(|(i, draft)| {
                        review_pr(
                            "echo",
                            8 + u64::try_from(i).expect("fixture index"),
                            *draft,
                            5,
                        )
                    })
                    .collect::<Vec<_>>()
            );
        }));
        assert!(
            Command::new("git")
                .args(["branch", "task/5-home-five"])
                .current_dir(fixture.repo())
                .status()
                .expect("git runs")
                .success()
        );
        let run = fixture.plan(&[]);
        assert_eq!(run.status(), 0, "{}", run.explain());
        let output = run.stdout();
        let remote = output
            .iter()
            .find(|line| line["event"] == "frontier_node" && line["id"] == "flyingrobots/echo#5")
            .expect("the remote frontier task");
        assert_eq!(remote["status"], wanted_status, "{}", run.explain());
        assert_eq!(remote["score"]["terms"]["in_flight"]["value"], 1);
        assert_eq!(
            remote["linked_open_prs"].as_array().expect("links").len(),
            drafts.len()
        );
        assert_eq!(
            remote["linked_open_prs"][0]["url"],
            "https://github.com/flyingrobots/echo/pull/8"
        );
        assert_eq!(remote["recoverable_branches"], json!([]));
        let home = output
            .iter()
            .find(|line| line["event"] == "frontier_node" && line["id"] == "flyingrobots/geordi#5")
            .expect("the home task");
        assert_eq!(
            home["linked_open_prs"][0]["url"],
            "https://github.com/flyingrobots/geordi/pull/8"
        );
        assert_eq!(home["recoverable_branches"], json!(["task/5-home-five"]));
        assert_valid(&output);

        let reads = fs::read_to_string(fixture.dir.join("log")).expect("the call log");
        let inventories: Vec<String> = reads
            .lines()
            .map(|line| serde_json::from_str::<Vec<String>>(line).expect("a call"))
            .filter(|args| args[0..2] == ["pr", "list"])
            .map(|args| args[3].clone())
            .collect();
        assert_eq!(inventories, [HOME, "flyingrobots/echo"]);

        if drafts.len() == 2 {
            for (profile, expected) in [
                ("issue-dag-planning/2", "open"),
                ("taskalisk/cross-repository-pull-requests/1", "in-review"),
            ] {
                let explicit = fixture.plan(&["--profile", profile]);
                assert_eq!(explicit.status(), 0, "{}", explicit.explain());
                let lines = explicit.stdout();
                let task = lines
                    .iter()
                    .find(|line| {
                        line["event"] == "frontier_node" && line["id"] == "flyingrobots/echo#5"
                    })
                    .expect("the remote frontier task");
                assert_eq!(task["status"], expected, "{}", explicit.explain());
            }
        }
    }
}

#[test]
fn a_live_plan_rejects_remote_forks_and_uses_the_pull_requests_repository_for_trust() {
    let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
        state["collaborators"][HOME] = json!({"reviewer": "write"});

        let mut home_fork = review_pr("geordi", 8, false, 2);
        home_fork["isCrossRepository"] = json!(true);
        state["prs"] = json!([home_fork]);
        let mut fork = review_pr("echo", 9, false, 5);
        fork["isCrossRepository"] = json!(true);
        state["prs_by_repo"]["flyingrobots/echo"] = json!([review_pr("echo", 8, true, 5), fork]);
    }));
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let output = run.stdout();
    let task = output
        .iter()
        .find(|line| line["event"] == "frontier_node" && line["id"] == "flyingrobots/echo#5")
        .expect("the remote task");
    assert_eq!(task["status"], "open");
    assert_eq!(task["linked_open_prs"], json!([]));
    let rejected: Vec<_> = output
        .iter()
        .filter(|line| line["code"] == "pull_request.untrusted")
        .collect();
    assert_eq!(rejected.len(), 3, "{}", run.explain());
    assert_eq!(rejected[0]["detail"]["number"], 8);
    assert_eq!(rejected[1]["detail"]["number"], 8);
    assert_eq!(rejected[1]["detail"]["repository"], "flyingrobots/echo");
    assert_eq!(rejected[0]["_schema"]["version"], "1.0.0");
    assert_eq!(rejected[1]["_schema"]["version"], "1.1.0");

    assert_valid(&output);
    let reads = fs::read_to_string(fixture.dir.join("log")).expect("the call log");
    assert!(reads.contains("repos/flyingrobots/echo/collaborators/reviewer/permission"));
    assert!(!reads.contains("repos/flyingrobots/geordi/collaborators/reviewer/permission"));
}

#[test]
fn qualified_review_links_select_versioned_node_schemas() {
    let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
        state["collaborators"][HOME] = json!({"reviewer": "write"});
        state["collaborators"]["flyingrobots/echo"] = json!({"reviewer": "write"});
        let mut home = review_pr("geordi", 8, false, 1);
        home["closingIssuesReferences"]
            .as_array_mut()
            .expect("refs")
            .push(json!({
                "number": 5,
                "repository": {"name": "echo", "owner": {"login": "flyingrobots"}},
            }));
        let mut remote = review_pr("echo", 8, true, 5);
        remote["closingIssuesReferences"]
            .as_array_mut()
            .expect("refs")
            .push(json!({
                "number": 1,
                "repository": {"name": "geordi", "owner": {"login": "flyingrobots"}},
            }));
        state["prs"] = json!([home]);
        state["prs_by_repo"]["flyingrobots/echo"] = json!([remote]);
    }));
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    for (event, id, pr_repository) in [
        (
            "frontier_node",
            "flyingrobots/echo#5",
            "flyingrobots/geordi",
        ),
        ("node", "flyingrobots/geordi#1", "flyingrobots/echo"),
    ] {
        let node = lines
            .iter()
            .find(|line| line["event"] == event && line["id"] == id)
            .expect("task");
        assert_eq!(
            node["_schema"]["version"], "1.1.0",
            "{event} carried a qualified PR link"
        );
        assert!(
            node["linked_open_prs"]
                .as_array()
                .expect("links")
                .iter()
                .any(|link| link["repository"] == pr_repository)
        );
    }
    assert_valid(&lines);
    let help = fixture.run_in("help", &["plan", "--help"]);
    assert_eq!(help.status(), 0, "{}", help.explain());
    let descriptions = help.stdout();
    for schema_id in [
        "taskalisk.frontier_node",
        "taskalisk.node",
        "taskalisk.finding",
    ] {
        let versions: Vec<_> = descriptions
            .iter()
            .filter(|line| line["event"] == "schema" && line["id"] == schema_id)
            .filter_map(|line| line["version"].as_str())
            .collect();
        let expected: &[&str] = if schema_id == "taskalisk.finding" {
            &["1.0.0", "1.1.0", "1.2.0", "1.3.0", "1.4.0"]
        } else {
            &["1.0.0", "1.1.0"]
        };
        assert_eq!(versions, expected, "{schema_id}");
    }
}

#[test]
fn a_version_four_hold_with_backticks_cannot_reach_the_roadmap() {
    let state = changed_state(RICH_STATE, |state| {
        let body = &mut state["issues"]["flyingrobots/geordi#1"]["body"];
        let lines = body
            .as_str()
            .expect("fixture body")
            .lines()
            .filter(|line| !line.starts_with(".holds:"))
            .collect::<Vec<_>>()
            .join("\n");
        *body = json!(lines.replace(
            ".dag: issue-dag/2",
            &format!(".dag: issue-dag/4\n.holds: [\"{}\"]", "`".repeat(80)),
        ));
    });
    let fixture = Fixture::new(&state);
    let run = fixture.plan(&["--profile", "issue-dag-planning/4", "--emit-roadmap"]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let lines = run.stdout();
    assert!(of(&lines, "taskalisk.finding").iter().any(|line| {
        line["code"] == "frontmatter.violation"
            && line["subject"] == "flyingrobots/geordi#1"
            && line["message"]
                .as_str()
                .unwrap_or_default()
                .contains("backtick")
    }));
    assert_eq!(of(&lines, "taskalisk.rendering"), [] as [&Value; 0]);
    assert_valid(&lines);
}

#[test]
fn a_live_plan_keeps_a_home_opaque_issue_out_of_remote_review() {
    let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
        let issue = state["issues"]["flyingrobots/geordi#1"]["body"]
            .as_str()
            .expect("body");
        state["issues"]["flyingrobots/geordi#1"]["body"] = json!(issue.replace(
            ".blocked_by: [flyingrobots/echo#5]",
            ".blocked_by: [flyingrobots/echo#5, flyingrobots/geordi#42]"
        ));
        state["issues"]["flyingrobots/geordi#42"] = json!({
            "id": 142, "title": "Opaque prerequisite", "state": "open",
            "labels": [], "body": "No Taskalisk document."
        });
        state["collaborators"]["flyingrobots/echo"] = json!({"reviewer": "write"});
        let mut pull = review_pr("echo", 8, false, 5);
        pull["closingIssuesReferences"]
            .as_array_mut()
            .expect("refs")
            .push(json!({
                "number": 42,
                "repository": {"name": "geordi", "owner": {"login": "flyingrobots"}},
            }));
        state["prs_by_repo"]["flyingrobots/echo"] = json!([pull]);
    }));
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let opaque = lines
        .iter()
        .find(|line| {
            matches!(line["event"].as_str(), Some("frontier_node" | "node"))
                && line["id"] == "flyingrobots/geordi#42"
        })
        .expect("the opaque prerequisite");
    assert_eq!(opaque["opaque"], true);
    assert_eq!(
        opaque["status"], "blocked",
        "remote PR set the opaque issue's status"
    );
    assert_eq!(opaque["linked_open_prs"], json!([]));
    let remote = lines
        .iter()
        .find(|line| line["event"] == "frontier_node" && line["id"] == "flyingrobots/echo#5")
        .expect("the remote task");
    assert_eq!(remote["status"], "in-review");
}

#[test]
fn a_live_plan_refuses_an_incomplete_remote_pr_inventory() {
    for (mode, code) in [
        ("failed", "gh.command_failed"),
        ("malformed", "gh.response_invalid"),
        ("invalid-number", "gh.response_invalid"),
        ("duplicate", "gh.response_invalid"),
        ("limit", "gh.list_limit_reached"),
    ] {
        let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| match mode {
            "failed" => state["pr_list_failures"]["flyingrobots/echo"] = json!("read failed"),
            "malformed" => state["prs_by_repo"]["flyingrobots/echo"] = json!({}),
            "invalid-number" => {
                state["collaborators"]["flyingrobots/echo"] = json!({"reviewer": "write"});
                state["prs_by_repo"]["flyingrobots/echo"] = json!([review_pr("echo", 0, true, 5)]);
            }

            "duplicate" => {
                state["collaborators"]["flyingrobots/echo"] = json!({"reviewer": "write"});
                state["prs_by_repo"]["flyingrobots/echo"] = json!([
                    review_pr("echo", 8, true, 5),
                    review_pr("echo", 8, false, 5),
                ]);
            }
            "limit" => {
                state["prs_by_repo"]["flyingrobots/echo"] = json!(
                    (1..=500)
                        .map(|n| review_pr("echo", n, true, 5))
                        .collect::<Vec<_>>()
                );
            }
            _ => unreachable!(),
        }));
        let run = fixture.plan(&[]);
        assert_eq!(run.status(), 2, "{mode}: {}", run.explain());
        assert!(
            run.stderr().iter().any(|line| line["code"] == code),
            "{}",
            run.explain()
        );
        assert!(
            !run.stdout()
                .iter()
                .any(|line| line["event"] == "plan" && line["outcome"] == "compiled")
        );
    }
}

#[test]
fn live_pr_inventory_profile_changes_the_receipt_invocation() {
    let fixture = Fixture::new(PLAN_STATE);
    let invocation = |args| {
        let run = fixture.plan(args);
        assert_eq!(run.status(), 0, "{}", run.explain());
        let receipt = run.receipt();
        of(&receipt, "parley.receipt.inputs")[0]["inv"]
            .as_str()
            .expect("invocation identity")
            .to_owned()
    };
    let implicit = invocation(&[]);
    let explicit = invocation(&["--profile", "taskalisk/cross-repository-pull-requests/1"]);
    let legacy = invocation(&["--profile", "issue-dag-planning/2"]);
    assert_eq!(implicit, explicit);
    assert_ne!(
        implicit, legacy,
        "different live rules shared an invocation"
    );
}

const EXECUTOR_ISSUE: &str = "flyingrobots/echo#5";
const EXECUTOR_APPROVED_BODY: &str =
    "flyingrobots/echo#5=13e5b265ac44df29c58389df2fb2065f7c483cfaee95e820242eb56e765fd273";
const EXECUTOR_AGENT: &str =
    "[[agent]]\nname = \"fixture-agent\"\nargv = [\"never-start-this-agent\"]\n";
/// The production sandbox from #13 as the operator configures it. Preflight
/// only checks that it is configured; nothing here is contacted or launched.
const EXECUTOR_SANDBOX: &str = "[seatbelt]\nbroker_socket = \"/operator/seatbelt/control.sock\"\ntools = [\"/operator/bin/agent\"]\n";
const EXECUTOR_BROKER: &str = "[github_broker]\nclient_id = \"Iv1.fixture\"\nkey = \"/operator/github/app.pem\"\ninstallation = 1\ncurl = \"/operator/bin/curl\"\ngh = \"/operator/bin/gh\"\n";

fn executor_fixture(change: impl FnOnce(&mut Value), lease: Option<Value>) -> Fixture {
    let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
        state["main_ci"] = json!("success");
        change(state);
    }));
    let config = fixture.dir.join("operator");
    fs::create_dir(&config).expect("operator settings directory");
    fs::write(
        config.join("settings.toml"),
        format!("{EXECUTOR_AGENT}{EXECUTOR_SANDBOX}{EXECUTOR_BROKER}"),
    )
    .expect("operator settings");
    let agent = fixture.dir.join("bin/never-start-this-agent");
    fs::write(&agent, "#!/bin/sh\ntouch agent-was-started\n").expect("agent execution witness");
    fs::set_permissions(agent, fs::Permissions::from_mode(0o755))
        .expect("executable agent witness");
    let status = Command::new("git")
        .current_dir(fixture.repo())
        .args(["config", "locks.store", "../operator/external-locks.git"])
        .status()
        .expect("configure the lease store");
    assert!(status.success());
    let git_locks = fixture.dir.join("bin/git-locks");
    let mut command = "#!/bin/sh\n[ \"$#\" = 2 ] && [ \"$1\" = list ] && [ \"$2\" = --no-init ] || exit 2\n[ -z \"${GIT_LOCKS_STORE+x}\" ] && [ \"$(git config --get locks.store)\" = ../operator/external-locks.git ] || exit 2\n".to_owned();
    if let Some(lease) = lease {
        use std::fmt::Write as _;
        writeln!(command, "printf '%s\\n' '{lease}'").expect("append the lease");
    }
    fixture_executable::write(&git_locks, command, 0o755);
    fixture
}

fn executor_preflight(fixture: &Fixture, flags: &[&str]) -> Run {
    let mut args = vec!["execute", "--dry-run", "--config-dir", "../operator"];
    args.extend_from_slice(flags);
    let run = fixture.run_in("repo", &args);
    assert!(!fixture.repo().join("agent-was-started").exists());
    assert_valid(&run.stdout());
    let errors = run.stderr();
    if !errors.is_empty() {
        assert_valid(&errors);
    }
    assert_only_github_reads(fixture);
    run
}

/// Fail unless every `gh` call in the fixture's log is one of the reads a dry
/// run makes. An allow list: a call shape not listed here fails the test.
fn assert_only_github_reads(fixture: &Fixture) {
    let reads = fs::read_to_string(fixture.dir.join("log")).unwrap_or_default();
    for call in reads.lines() {
        let invocation: Vec<String> = serde_json::from_str(call).expect("GitHub call");
        assert!(
            is_github_read(&invocation),
            "dry-run GitHub call outside the read allow list: {invocation:?}"
        );
    }
}

#[test]
fn the_dry_run_read_allow_list_rejects_every_write_form() {
    let call = |args: &[&str]| args.iter().map(|&arg| arg.to_owned()).collect::<Vec<_>>();
    for read in [
        call(&[
            "repo",
            "view",
            "--json",
            "nameWithOwner",
            "--jq",
            ".nameWithOwner",
        ]),
        call(&[
            "pr", "list", "--repo", "o/r", "--state", "open", "--limit", "100", "--json", "number",
        ]),
        call(&[
            "api",
            "--paginate",
            "--slurp",
            "repos/o/r/commits/abc/status?per_page=100",
        ]),
        call(&[
            "api",
            "repos/o/r/collaborators/u/permission",
            "--jq",
            ".permission",
        ]),
        call(&[
            "api",
            "graphql",
            "-f",
            "owner0=o",
            "-F",
            "number0=5",
            "-f",
            "query=query Q { viewer { login } }",
        ]),
    ] {
        assert!(
            is_github_read(&read),
            "a dry-run read was refused: {read:?}"
        );
    }
    for write in [
        call(&["api", "repos/o/r/issues/5/comments", "-f", "body=hello"]),
        call(&["api", "repos/o/r/issues/5/comments", "-F", "body=hello"]),
        call(&["api", "-XPOST", "repos/o/r/issues/5/comments"]),
        call(&["api", "-X", "PATCH", "repos/o/r/issues/5"]),
        call(&["api", "--method=POST", "repos/o/r/issues/5/comments"]),
        call(&["api", "--method=post", "repos/o/r/issues/5/comments"]),
        call(&[
            "api",
            "--field",
            "body=hello",
            "repos/o/r/issues/5/comments",
        ]),
        call(&[
            "api",
            "--raw-field",
            "body=hello",
            "repos/o/r/issues/5/comments",
        ]),
        call(&["api", "-fbody=x", "repos/o/r/issues/5/comments"]),
        call(&["api", "graphql", "-f", "query=# a comment\nquery Q { x }"]),
        call(&["api", "--method", "POST", "repos/o/r/issues/5/comments"]),
        call(&["api", "repos/o/r/issues/5", "--input", "body.json"]),
        call(&["api", "graphql", "-f", "query=mutation { addComment }"]),
        call(&[
            "api",
            "graphql",
            "-f",
            "query=query Q { x } mutation M { y }",
        ]),
        call(&["api", "graphql", "-F", "query=@mutation.graphql"]),
        call(&["api", "graphql", "-X", "POST", "-f", "query=query Q { x }"]),
        call(&["api", "graphql", "--input", "request.json"]),
        call(&["issue", "comment", "5", "--body", "hello"]),
        call(&["issue", "edit", "5", "--body", "hello"]),
        call(&["pr", "ready", "8"]),
        call(&["pr", "create", "--draft"]),
        call(&["pr", "list", "--repo", "o/r", "--web"]),
    ] {
        assert!(
            !is_github_read(&write),
            "a write passed the read allow list: {write:?}"
        );
    }
}

/// A preflight that passes every planning check reports candidates only where
/// a production sandbox exists. Elsewhere the same run is refused for that
/// reason alone.
fn assert_ready(run: &Run, ready: bool) {
    if !ready {
        assert_ne!(run.status(), 0, "{}", run.explain());
        return;
    }
    if cfg!(target_os = "macos") {
        assert_eq!(run.status(), 0, "{}", run.explain());
    } else {
        assert_sandbox_refusal(run, "platform-unsupported");
    }
}

fn assert_sandbox_refusal(run: &Run, reason: &str) {
    assert_ne!(run.status(), 0, "{}", run.explain());
    assert!(
        of(&run.stdout(), "taskalisk.preflight").is_empty(),
        "{}",
        run.explain()
    );
    assert!(
        run.stderr()
            .iter()
            .any(|line| line["code"] == "preflight.sandbox" && line["detail"]["reason"] == reason),
        "{reason}: {}",
        run.explain()
    );
}

#[test]
fn executor_dry_run_refuses_settings_without_the_production_sandbox() {
    for (settings, reason) in [
        (EXECUTOR_AGENT.to_owned(), "sandbox-not-configured"),
        (
            format!("{EXECUTOR_AGENT}{EXECUTOR_BROKER}"),
            "sandbox-not-configured",
        ),
        (
            format!("{EXECUTOR_AGENT}{EXECUTOR_SANDBOX}"),
            "broker-not-configured",
        ),
    ] {
        let fixture = executor_fixture(|_| {}, None);
        fs::write(fixture.dir.join("operator/settings.toml"), settings)
            .expect("operator settings without a complete sandbox");
        let run = executor_preflight(
            &fixture,
            &[
                "--approve",
                EXECUTOR_ISSUE,
                "--approved-body",
                EXECUTOR_APPROVED_BODY,
            ],
        );
        assert_sandbox_refusal(&run, reason);
    }
}

#[test]
fn executor_dry_run_never_takes_the_sandbox_from_repository_settings() {
    let fixture = executor_fixture(|_| {}, None);
    fs::write(fixture.dir.join("operator/settings.toml"), EXECUTOR_AGENT)
        .expect("operator settings without a sandbox");
    let repository = fixture.repo().join(".taskalisk");
    fs::create_dir(&repository).expect("repository settings directory");
    fs::write(
        repository.join("settings.toml"),
        format!("{EXECUTOR_AGENT}{EXECUTOR_SANDBOX}{EXECUTOR_BROKER}"),
    )
    .expect("repository settings that name a sandbox");
    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    assert_sandbox_refusal(&run, "sandbox-not-configured");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn executor_dry_run_refuses_where_no_production_sandbox_exists() {
    let fixture = executor_fixture(|_| {}, None);
    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    assert_sandbox_refusal(&run, "platform-unsupported");
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_reports_the_plan_agent_and_approval_without_writes() {
    let fixture = executor_fixture(|_| {}, None);
    let run = executor_preflight(
        &fixture,
        &[
            "--approve",
            EXECUTOR_ISSUE,
            "--approved-body",
            EXECUTOR_APPROVED_BODY,
        ],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let result = of(&lines, "taskalisk.preflight")[0];
    assert!(
        result["artifact_hash"]
            .as_str()
            .is_some_and(|hash| hash.len() == 64)
    );
    assert_eq!(
        result["selected"].as_array().expect("selected tasks").len(),
        1
    );
    assert_eq!(result["selected"][0]["issue"], EXECUTOR_ISSUE);
    assert_eq!(result["selected"][0]["agent"], "fixture-agent");
    assert_eq!(result["sandbox"], "configured");
    let plan = fixture.plan(&[]);
    assert_eq!(plan.status(), 0, "{}", plan.explain());
    let lines = plan.stdout();
    assert_eq!(
        result["artifact_hash"],
        of(&lines, "taskalisk.plan")[0]["artifact_hash"]
    );

    assert_eq!(
        result["selected"][0]["body_sha256"],
        "13e5b265ac44df29c58389df2fb2065f7c483cfaee95e820242eb56e765fd273"
    );
}

#[cfg(target_os = "macos")]
fn executor_exclusion(run: &Run, expected: &str) {
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let result = of(&lines, "taskalisk.preflight")[0];
    assert_eq!(result["selected"], json!([]), "{}", run.explain());
    assert!(
        result["excluded"]
            .as_array()
            .expect("excluded tasks")
            .iter()
            .any(|row| row["issue"] == EXECUTOR_ISSUE && row["reason"] == expected),
        "{}",
        run.explain()
    );
}

#[test]
fn executor_requires_the_configured_check_and_its_publisher_on_main() {
    for (name, app_id, ready) in [
        ("unrelated", 42, false),
        ("required", 21, false),
        ("required", 42, true),
    ] {
        let fixture = executor_fixture(
            |state| {
                state["main_rules"] = json!([{
                    "type": "required_status_checks",
                    "parameters": {
                        "required_status_checks": [{"context": "required", "integration_id": 42}]
                    }
                }]);
                state["main_check_name"] = json!(name);
                state["main_check_app"] = json!(app_id);
            },
            None,
        );
        let run = executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]);
        assert_ready(&run, ready);
        if !ready {
            assert!(
                run.stderr()
                    .iter()
                    .any(|line| line["code"] == "preflight.main")
            );
        }
    }
}

#[test]
fn executor_verifies_a_classic_branch_check_publisher() {
    for (app, ready) in [
        (json!({"databaseId": 21}), false),
        (json!({"databaseId": 42}), true),
        (json!({"databaseId": null}), false),
        (json!({}), false),
        (Value::Null, true),
    ] {
        let fixture = executor_fixture(
            |state| {
                state["main_classic_protection"] = json!({
                    "requiresStatusChecks": true,
                    "requiredStatusCheckContexts": ["fixture"],
                    "requiredStatusChecks": [{"context": "fixture", "app": app}]
                });
            },
            None,
        );
        let run = executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]);
        assert_ready(&run, ready);
    }
}

#[test]
fn executor_reads_required_commit_status_contexts_on_later_pages() {
    for complete in [true, false] {
        let fixture = executor_fixture(
            |state| {
                state["main_rules"] = json!([{
                    "type": "required_status_checks",
                    "parameters": {"required_status_checks": [{"context": "required"}]}
                }]);
                let page = |name| {
                    json!({
                        "sha": "a".repeat(40),
                        "state": "success",
                        "total_count": 2,
                        "statuses": [{"state": "success", "context": name}]
                    })
                };
                let pages = if complete {
                    vec![page("other"), page("required")]
                } else {
                    vec![page("required")]
                };
                state["commit_status_pages"] = json!(pages);
            },
            None,
        );
        let run = executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]);
        assert_ready(&run, complete);
        if !complete {
            assert!(
                run.stderr()
                    .iter()
                    .any(|line| line["code"] == "preflight.main")
            );
        }
    }
}

#[test]
fn executor_dry_run_refuses_bad_plans_and_main_without_green_checks() {
    for (mode, code) in [
        ("invalid", "preflight.plan"),
        ("cycle", "preflight.plan"),
        ("unavailable", "preflight.plan"),
        ("unmodeled", "preflight.unmodeled"),
        ("failure", "preflight.main"),
        ("in_progress", "preflight.main"),
        ("empty", "preflight.main"),
    ] {
        let fixture = executor_fixture(
            |state| match mode {
                "invalid" => {
                    let body = state["issues"][EXECUTOR_ISSUE]["body"]
                        .as_str()
                        .expect("body");
                    state["issues"][EXECUTOR_ISSUE]["body"] =
                        json!(body.replace(".type:", ".unknown:"));
                }
                "cycle" => {
                    let body = state["issues"][EXECUTOR_ISSUE]["body"]
                        .as_str()
                        .expect("body");
                    state["issues"][EXECUTOR_ISSUE]["body"] =
                        json!(body.replace("flyingrobots/bunny#7", "flyingrobots/echo#6"));
                }
                "unavailable" => state["fail_graphql_for"] = json!([EXECUTOR_ISSUE]),
                "unmodeled" => {
                    state["issues"]["flyingrobots/geordi#110"]["body"] = json!("unmodeled");
                }
                _ => state["main_ci"] = json!(mode),
            },
            None,
        );
        let run = executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]);
        assert_ne!(run.status(), 0, "{mode}: {}", run.explain());
        assert!(
            of(&run.stdout(), "taskalisk.preflight").is_empty(),
            "{}",
            run.explain()
        );
        assert!(
            run.stderr().iter().any(|line| line["code"] == code),
            "{mode}: {}",
            run.explain()
        );
        if mode == "unmodeled" {
            let allowed = executor_preflight(
                &fixture,
                &[
                    "--approve",
                    EXECUTOR_ISSUE,
                    "--ack-unmodeled",
                    "flyingrobots/geordi#110",
                ],
            );
            assert_ready(&allowed, true);
        }
    }
}

#[test]
fn executor_dry_run_refuses_main_with_a_failed_commit_status() {
    let fixture = executor_fixture(|state| state["commit_status"] = json!("failure"), None);
    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    assert_ne!(run.status(), 0, "{}", run.explain());
    assert!(
        run.stderr()
            .iter()
            .any(|line| line["code"] == "preflight.main"),
        "{}",
        run.explain()
    );
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_uses_the_operator_trust_allowlist() {
    let fixture = executor_fixture(
        |state| {
            let issue = &mut state["issues"][EXECUTOR_ISSUE];
            issue["author"] = json!("trusted-outsider");
            issue["association"] = json!("NONE");
            issue["editors"] = json!(["trusted-outsider", "trusted-editor"]);
        },
        None,
    );
    let config = fixture.dir.join("operator/settings.toml");
    let original = fs::read_to_string(&config).expect("settings");
    fs::write(
        &config,
        format!("trust = ['trusted-outsider', 'trusted-editor']\n{original}"),
    )
    .expect("operator trust configuration");
    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert_eq!(
        of(&run.stdout(), "taskalisk.preflight")[0]["selected"][0]["issue"],
        EXECUTOR_ISSUE
    );
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_uses_the_trust_flag() {
    let fixture = executor_fixture(
        |state| {
            let issue = &mut state["issues"][EXECUTOR_ISSUE];
            issue["author"] = json!("trusted-outsider");
            issue["association"] = json!("NONE");
            issue["editors"] = json!(["trusted-outsider", "trusted-editor"]);
        },
        None,
    );
    executor_exclusion(
        &executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]),
        "untrusted",
    );
    let run = executor_preflight(
        &fixture,
        &[
            "--approved-body",
            EXECUTOR_APPROVED_BODY,
            "--trust",
            "trusted-outsider",
            "--trust",
            "trusted-editor",
        ],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert_eq!(
        of(&run.stdout(), "taskalisk.preflight")[0]["selected"][0]["issue"],
        EXECUTOR_ISSUE
    );
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_excludes_an_untrusted_author_or_editor() {
    for change in ["author", "editor"] {
        let fixture = executor_fixture(
            |state| {
                if change == "author" {
                    state["issues"][EXECUTOR_ISSUE]["author"] = json!("stranger");
                    state["issues"][EXECUTOR_ISSUE]["association"] = json!("NONE");
                } else {
                    state["issues"][EXECUTOR_ISSUE]["editors"] =
                        json!(["flyingrobots", "stranger"]);
                }
            },
            None,
        );
        executor_exclusion(
            &executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]),
            "untrusted",
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_distinguishes_leased_drafts_from_stalled_drafts() {
    for (state, reason) in [("live", "in-flight"), ("expired", "stalled")] {
        let fixture = executor_fixture(
            |state| {
                state["collaborators"]["flyingrobots/echo"] = json!({"reviewer": "write"});
                state["prs_by_repo"]["flyingrobots/echo"] = json!([review_pr("echo", 8, true, 5)]);
            },
            Some(json!({"state": state, "paths": [format!("task/{EXECUTOR_ISSUE}")]})),
        );
        executor_exclusion(
            &executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]),
            reason,
        );
    }
}

#[test]
fn executor_distinguishes_an_absent_store_from_inventory_errors() {
    use std::fmt::Write as _;
    for (event, code, ready) in [
        ("store-missing", 1, true),
        ("error", 1, false),
        ("store-missing", 2, false),
    ] {
        let fixture = executor_fixture(|_| {}, None);
        let tool = fixture.dir.join("bin/git-locks");
        let mut script = fs::read_to_string(&tool).expect("inventory fixture");
        let status = json!({"event": event, "store": "/fixture/missing.git"});
        writeln!(script, "printf '%s\\n' '{status}' >&2\nexit {code}").expect("inventory reply");
        fs::write(&tool, script).expect("set the inventory reply");
        let run = executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]);
        assert_ready(&run, ready);
        if !ready {
            assert!(
                run.stderr()
                    .iter()
                    .any(|line| line["code"] == "preflight.leases")
            );
        }
    }
}

fn assert_lease_refusal(run: &Run) {
    assert_ne!(run.status(), 0, "{}", run.explain());
    assert!(
        run.stderr()
            .iter()
            .any(|line| line["code"] == "preflight.leases"),
        "{}",
        run.explain()
    );
}

// flyingrobots/taskalisk#10: a lease recorded under a non-canonical spelling
// refuses dispatch; it is never read as "no lease".
#[test]
fn executor_refuses_dispatch_over_a_lease_under_a_non_canonical_spelling() {
    for path in [
        "task/FlyingRobots/Echo#5",
        "task/flyingrobots/echo#05",
        "task/flyingrobots/echo",
    ] {
        let fixture = executor_fixture(|_| {}, Some(json!({"state": "live", "paths": [path]})));
        assert_lease_refusal(&executor_preflight(
            &fixture,
            &["--approve", EXECUTOR_ISSUE],
        ));
    }
}

// flyingrobots/taskalisk#10: once a lease was taken from a store, a missing
// store refuses dispatch.
#[test]
fn executor_refuses_dispatch_when_the_store_is_missing_after_a_lease() {
    use std::fmt::Write as _;
    let fixture = executor_fixture(|_| {}, None);
    let store = fixture.dir.join("operator/external-locks.git");
    fs::write(
        fixture
            .dir
            .join("operator/external-locks.git.taskalisk-leased"),
        "",
    )
    .expect("record that a lease was taken");
    let tool = fixture.dir.join("bin/git-locks");
    let mut script = fs::read_to_string(&tool).expect("inventory fixture");
    let status = json!({"event": "store-missing", "store": store});
    writeln!(script, "printf '%s\\n' '{status}' >&2\nexit 1").expect("inventory reply");
    fs::write(&tool, script).expect("set the inventory reply");
    assert_lease_refusal(&executor_preflight(
        &fixture,
        &["--approve", EXECUTOR_ISSUE],
    ));
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_never_adopts_a_fork_draft() {
    let fixture = executor_fixture(
        |state| {
            let mut fork = review_pr("echo", 8, true, 5);
            fork["isCrossRepository"] = json!(true);
            state["collaborators"]["flyingrobots/echo"] = json!({"reviewer": "write"});
            state["prs_by_repo"]["flyingrobots/echo"] = json!([fork]);
        },
        None,
    );
    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let result = of(&lines, "taskalisk.preflight")[0];
    assert_eq!(
        result["selected"][0]["issue"],
        EXECUTOR_ISSUE,
        "{}",
        run.explain()
    );
    assert_eq!(
        result["rejected_pull_requests"],
        json!([{"repository": "flyingrobots/echo", "number": 8}])
    );
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_human_output_names_rejected_pull_requests_and_ignored_settings() {
    let fixture = executor_fixture(
        |state| {
            let mut fork = review_pr("echo", 8, true, 5);
            fork["isCrossRepository"] = json!(true);
            state["collaborators"]["flyingrobots/echo"] = json!({"reviewer": "write"});
            state["prs_by_repo"]["flyingrobots/echo"] = json!([fork]);
        },
        None,
    );
    let ignored = fixture.repo().join(".taskalisk");
    fs::create_dir(&ignored).expect("repository settings directory");
    fs::write(ignored.join("settings.toml"), "never = 'read'\n").expect("repository settings");
    let run = fixture.run_in(
        "repo",
        &[
            "execute",
            "--dry-run",
            "--config-dir",
            "../operator",
            "--approved-body",
            EXECUTOR_APPROVED_BODY,
            "--human",
        ],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert_only_github_reads(&fixture);
    let text = run.text();
    assert!(
        text.lines()
            .any(|line| line == "Rejected pull request flyingrobots/echo#8"),
        "{text}"
    );
    assert!(
        text.lines()
            .any(|line| line == "Ignored repository settings in .taskalisk/settings.toml"),
        "{text}"
    );
    assert!(!text.contains("{\""), "no JSON on stdout under --human");
}

/// Runs git for a fixture repository: unsigned, as a fixed author.
fn fixture_git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .stdin(Stdio::null())
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8")
}

/// An executor fixture whose home checkout pushed `main` to `origin` and
/// then left work behind (flyingrobots/taskalisk#259): `local-only` has a
/// commit no remote holds, the worktree `removed` lost its directory, and
/// the worktree `orphaned` lost its branch `deleted`. Every other branch
/// sits on the pushed `main`.
fn recovery_fixture() -> Fixture {
    let fixture = executor_fixture(|_| {}, None).with_home("home");
    let repo = fixture.repo();
    fixture_git(&fixture.dir, &["init", "-q", "--bare", "origin.git"]);
    fixture_git(&repo, &["remote", "add", "origin", "../origin.git"]);
    fixture_git(&repo, &["push", "-q", "origin", "main"]);
    fixture_git(&repo, &["checkout", "-q", "-b", "local-only"]);
    fixture_git(&repo, &["commit", "-q", "--allow-empty", "-m", "local"]);
    fixture_git(&repo, &["checkout", "-q", "main"]);
    fixture_git(
        &repo,
        &["worktree", "add", "-q", "-b", "kept", "../removed"],
    );
    fs::remove_dir_all(fixture.dir.join("removed")).expect("remove the fixture's own worktree");
    fixture_git(
        &repo,
        &["worktree", "add", "-q", "-b", "deleted", "../orphaned"],
    );
    fixture_git(&repo, &["update-ref", "-d", "refs/heads/deleted"]);
    fixture
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_reports_unpushed_branches_and_stale_worktrees() {
    let fixture = recovery_fixture();
    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let result = of(&lines, "taskalisk.preflight")[0];
    assert_eq!(
        result["unpushed_branches"],
        json!([{"branch": "local-only", "commits": 1}]),
        "{}",
        run.explain()
    );
    let at = |name: &str| fixture.dir.join(name).to_str().expect("UTF-8").to_owned();
    assert_eq!(
        result["stale_worktrees"],
        json!([
            {"path": at("orphaned"), "branch": "deleted", "reasons": ["branch-missing"]},
            {"path": at("removed"), "branch": "kept", "reasons": ["directory-missing"]},
        ]),
        "{}",
        run.explain()
    );

    let human = fixture.run_in(
        "repo",
        &[
            "execute",
            "--dry-run",
            "--config-dir",
            "../operator",
            "--approved-body",
            EXECUTOR_APPROVED_BODY,
            "--human",
        ],
    );
    assert_eq!(human.status(), 0, "{}", human.explain());
    let text = human.text();
    for expected in [
        "Unpushed branch local-only: 1 commit on no remote".to_owned(),
        format!(
            "Stale worktree {} (branch deleted): branch-missing",
            at("orphaned")
        ),
        format!(
            "Stale worktree {} (branch kept): directory-missing",
            at("removed")
        ),
    ] {
        assert!(
            text.lines().any(|line| line == expected),
            "{expected}\n{text}"
        );
    }
}

/// Every file under `dir`, with its contents, in path order.
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).expect("a fixture directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let contents = fs::read(&path).expect("a fixture file");
                files.push((path, contents));
            }
        }
    }
    files.sort();
    files
}

/// The refs, the worktree records and every file of the home checkout, its
/// remaining linked worktree and its remote.
fn recovery_state(fixture: &Fixture) -> (String, String, Vec<(PathBuf, Vec<u8>)>) {
    let repo = fixture.repo();
    let refs = fixture_git(&repo, &["for-each-ref"]);
    let worktrees = fixture_git(&repo, &["worktree", "list", "--porcelain"]);
    let files = ["repo", "orphaned", "origin.git"]
        .iter()
        .flat_map(|name| tree(&fixture.dir.join(name)))
        .collect();
    (refs, worktrees, files)
}

// flyingrobots/taskalisk#259: the report reads and never repairs. The run
// starts outside the checkout, so its receipt lands elsewhere too.
#[test]
fn executor_dry_run_changes_no_ref_worktree_or_file() {
    let fixture = recovery_fixture();
    let before = recovery_state(&fixture);
    let run = fixture.run_in(
        "elsewhere",
        &[
            "execute",
            "--dry-run",
            "--repo",
            "../repo",
            "--config-dir",
            "../operator",
            "--approved-body",
            EXECUTOR_APPROVED_BODY,
        ],
    );
    assert_ready(&run, true);
    if cfg!(target_os = "macos") {
        let lines = run.stdout();
        let result = of(&lines, "taskalisk.preflight")[0];
        assert_eq!(
            result["unpushed_branches"].as_array().map(Vec::len),
            Some(1),
            "{}",
            run.explain()
        );
    }
    assert_only_github_reads(&fixture);
    assert!(
        before == recovery_state(&fixture),
        "the run changed the checkout"
    );
}

/// An executor fixture whose operator settings add `disk` (a `[disk]`
/// table) and whose fake `df` reports `worktree_kib` free for every path
/// except one ending in `shared-target`, which gets `shared_kib`. The fake
/// logs each path it is asked about to `df-log` (flyingrobots/taskalisk#258).
fn disk_fixture(disk: &str, worktree_kib: u64, shared_kib: u64) -> Fixture {
    // The measured paths are siblings of HOME, even when TMPDIR is under
    // the caller's own home directory (taskalisk/taskalisk#621).
    let fixture = executor_fixture(|_| {}, None).with_home("home");
    fs::write(
        fixture.dir.join("operator/settings.toml"),
        format!("{EXECUTOR_AGENT}{EXECUTOR_SANDBOX}{EXECUTOR_BROKER}{disk}"),
    )
    .expect("operator settings with a disk floor");
    let log = fixture.dir.join("df-log");
    fixture_executable::write(
        &fixture.dir.join("bin/df"),
        format!(
            "#!/bin/sh\n[ \"$#\" = 3 ] && [ \"$1\" = -P ] && [ \"$2\" = -k ] || exit 2\nprintf '%s\\n' \"$3\" >> '{}'\ncase \"$3\" in\n  */shared-target) free={shared_kib}; mount='/Volumes/build output' ;;\n  *) free={worktree_kib}; mount=/ ;;\nesac\nprintf 'Filesystem 1024-blocks Used Available Capacity Mounted on\\n'\nprintf '/dev/fixture 999999999 1 %s 1%% %s\\n' \"$free\" \"$mount\"\n",
            log.display()
        ),
        0o755,
    );
    fixture
}

fn assert_disk_refusal(run: &Run, fixture: &Fixture, expected: &Value) {
    assert_ne!(run.status(), 0, "{}", run.explain());
    assert!(
        of(&run.stdout(), "taskalisk.preflight").is_empty(),
        "{}",
        run.explain()
    );
    let errors = run.stderr();
    let refusal = errors
        .iter()
        .find(|line| line["code"] == "preflight.disk")
        .unwrap_or_else(|| panic!("no preflight.disk refusal: {}", run.explain()));
    assert_eq!(&refusal["detail"], expected, "{}", run.explain());
    assert!(!fixture.repo().join("agent-was-started").exists());
    assert!(!fixture.dir.join("agent-was-started").exists());
}

// flyingrobots/taskalisk#258: a host below the floor refuses before any
// candidate is reported, and no agent starts. The reason names the
// measured and the required values.
#[test]
fn executor_dry_run_refuses_below_the_disk_floor() {
    let fixture = disk_fixture("[disk]\nmin_free_mib = 2048\n", 1024, 1024);
    let run = executor_preflight(
        &fixture,
        &[
            "--approve",
            EXECUTOR_ISSUE,
            "--approved-body",
            EXECUTOR_APPROVED_BODY,
        ],
    );
    let repo = fixture.repo();
    let at = |path: &Path| path.to_str().expect("UTF-8").to_owned();
    assert_disk_refusal(
        &run,
        &fixture,
        &json!({
            "reason": "below-floor",
            "required_bytes": 2048_u64 * 1024 * 1024,
            "volumes": [
                {"role": "worktree", "path": at(&repo), "free_bytes": 1024 * 1024, "below_floor": true},
                {"role": "build-output", "path": at(&repo.join("target")), "free_bytes": 1024 * 1024, "below_floor": true},
            ],
        }),
    );
}

// taskalisk/taskalisk#621: a path beneath the child HOME is displayed with
// the 1.x tilde spelling, including in disk floor refusals.
#[test]
fn executor_dry_run_abbreviates_home_paths() {
    let fixture = disk_fixture("[disk]\nmin_free_mib = 2048\n", 1024, 1024).with_home(".");
    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    assert_disk_refusal(
        &run,
        &fixture,
        &json!({
            "reason": "below-floor",
            "required_bytes": 2048_u64 * 1024 * 1024,
            "volumes": [
                {"role": "worktree", "path": "~/repo", "free_bytes": 1024 * 1024, "below_floor": true},
                {"role": "build-output", "path": "~/repo/target", "free_bytes": 1024 * 1024, "below_floor": true},
            ],
        }),
    );
}

// flyingrobots/taskalisk#258: build output on another volume is measured
// there, not on the worktree's volume. Either volume below the floor
// refuses, and the detail says which.
#[test]
fn executor_dry_run_measures_build_output_on_its_own_volume() {
    let at = |path: &Path| path.to_str().expect("UTF-8").to_owned();
    let floor = 2048_u64 * 1024 * 1024;
    let plenty = 4096_u64 * 1024;
    for (worktree_kib, shared_kib) in [(plenty, 1024), (1024, plenty)] {
        let fixture = disk_fixture("", worktree_kib, shared_kib);
        let shared = fixture.dir.join("volume/shared-target");
        fs::create_dir_all(&shared).expect("shared build output");
        fs::write(
            fixture.dir.join("operator/settings.toml"),
            format!(
                "{EXECUTOR_AGENT}{EXECUTOR_SANDBOX}{EXECUTOR_BROKER}[disk]\nmin_free_mib = 2048\nbuild_output = \"{}\"\n",
                at(&shared)
            ),
        )
        .expect("operator settings with shared build output");
        let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
        let volume = |role: &str, path: String, kib: u64| {
            json!({"role": role, "path": path, "free_bytes": kib * 1024,
                "below_floor": kib * 1024 < floor})
        };
        assert_disk_refusal(
            &run,
            &fixture,
            &json!({
                "reason": "below-floor",
                "required_bytes": floor,
                "volumes": [
                    volume("worktree", at(&fixture.repo()), worktree_kib),
                    volume("build-output", at(&shared), shared_kib),
                ],
            }),
        );
        let measured = fs::read_to_string(fixture.dir.join("df-log")).expect("df log");
        assert!(
            measured.lines().any(|line| line == at(&shared)),
            "{measured}"
        );
    }
}

// flyingrobots/taskalisk#258: a free-space reading that cannot be taken
// refuses; it never counts as enough.
#[test]
fn executor_dry_run_refuses_when_free_space_cannot_be_measured() {
    let fixture = disk_fixture("[disk]\nmin_free_mib = 1\n", 1024, 1024);
    fixture_executable::write(
        &fixture.dir.join("bin/df"),
        "#!/bin/sh\nprintf 'not a df report\\n'\n",
        0o755,
    );
    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    let at = |path: &Path| path.to_str().expect("UTF-8").to_owned();
    assert_disk_refusal(
        &run,
        &fixture,
        &json!({"reason": "unmeasurable", "role": "worktree", "path": at(&fixture.repo())}),
    );
}

// flyingrobots/taskalisk#258: above the floor, the result carries the
// measured volumes, and each worktree's build-output size. A hard link is
// counted once and a symbolic link is not followed.
#[test]
fn executor_dry_run_reports_free_space_and_build_output_per_worktree() {
    let fixture = disk_fixture("[disk]\nmin_free_mib = 2048\n", 4096 * 1024, 4096 * 1024);
    let repo = fixture.repo();
    fs::create_dir_all(repo.join("target/debug/deps")).expect("home build output");
    fs::write(repo.join("target/debug/deps/a"), vec![0_u8; 1000]).expect("a build artifact");
    fs::write(repo.join("target/debug/b"), vec![0_u8; 24]).expect("a build artifact");
    fs::hard_link(
        repo.join("target/debug/deps/a"),
        repo.join("target/debug/a"),
    )
    .expect("a hard-linked artifact");
    fs::write(fixture.dir.join("outside"), vec![0_u8; 5000]).expect("a file outside");
    std::os::unix::fs::symlink(fixture.dir.join("outside"), repo.join("target/link"))
        .expect("a symbolic link");
    fixture_git(&repo, &["worktree", "add", "-q", "-b", "built", "../built"]);
    fs::create_dir_all(fixture.dir.join("built/target")).expect("worker build output");
    fs::write(fixture.dir.join("built/target/c"), vec![0_u8; 300]).expect("a build artifact");
    fixture_git(&repo, &["worktree", "add", "-q", "-b", "clean", "../clean"]);

    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    assert_ready(&run, true);
    if !cfg!(target_os = "macos") {
        return;
    }
    let lines = run.stdout();
    let result = of(&lines, "taskalisk.preflight")[0];
    let at = |name: &str| fixture.dir.join(name).to_str().expect("UTF-8").to_owned();
    assert_eq!(
        result["disk"],
        json!({
            "required_bytes": 2048_u64 * 1024 * 1024,
            "volumes": [
                {"role": "worktree", "path": at("repo"), "free_bytes": 4096_u64 * 1024 * 1024, "below_floor": false},
                {"role": "build-output", "path": at("repo/target"), "free_bytes": 4096_u64 * 1024 * 1024, "below_floor": false},
            ],
        }),
        "{}",
        run.explain()
    );
    assert_eq!(
        result["build_outputs"],
        json!([
            {"worktree": at("built"), "path": at("built/target"), "bytes": 300},
            {"worktree": at("clean"), "path": at("clean/target"), "bytes": 0},
            {"worktree": at("repo"), "path": at("repo/target"), "bytes": 1024},
        ]),
        "{}",
        run.explain()
    );

    let human = fixture.run_in(
        "repo",
        &[
            "execute",
            "--dry-run",
            "--config-dir",
            "../operator",
            "--approved-body",
            EXECUTOR_APPROVED_BODY,
            "--human",
        ],
    );
    assert_eq!(human.status(), 0, "{}", human.explain());
    let text = human.text();
    for expected in [
        format!(
            "Free disk for worktree {}: 4294967296 bytes (floor 2147483648)",
            at("repo")
        ),
        format!("Build output {}: 300 bytes", at("built/target")),
        format!("Build output {}: 1024 bytes", at("repo/target")),
    ] {
        assert!(
            text.lines().any(|line| line == expected),
            "{expected}\n{text}"
        );
    }
}

// flyingrobots/taskalisk#258: without a floor nothing is measured, and the
// build output is still reported, under the default `target`.
#[test]
fn executor_dry_run_without_a_disk_floor_measures_nothing() {
    let fixture = disk_fixture("", 1, 1);
    let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
    assert_ready(&run, true);
    assert!(!fixture.dir.join("df-log").exists(), "df was run");
    if cfg!(target_os = "macos") {
        let lines = run.stdout();
        let result = of(&lines, "taskalisk.preflight")[0];
        assert_eq!(result["disk"], Value::Null, "{}", run.explain());
        let at = |name: &str| fixture.dir.join(name).to_str().expect("UTF-8").to_owned();
        assert_eq!(
            result["build_outputs"],
            json!([{"worktree": at("repo"), "path": at("repo/target"), "bytes": 0}]),
            "{}",
            run.explain()
        );
    }
}

#[test]
fn executor_refuses_execution_and_any_operator_sandbox_override() {
    let fixture = executor_fixture(|_| {}, None);
    let run = fixture.run_in("repo", &["execute", "--config-dir", "../operator"]);
    assert_ne!(run.status(), 0, "{}", run.explain());
    assert_valid(&run.stderr());
    fs::write(
        fixture.dir.join("operator/settings.toml"),
        "sandbox = false\n[[agent]]\nname = 'fixture-agent'\nargv = ['never-start-this-agent']\n",
    )
    .expect("unsafe settings fixture");
    let run = executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]);
    assert_ne!(run.status(), 0, "{}", run.explain());
    assert!(
        run.stderr()
            .iter()
            .any(|line| line["code"] == "preflight.settings"),
        "{}",
        run.explain()
    );
    assert_eq!(
        fs::read_to_string(fixture.dir.join("log")).expect("GitHub log"),
        ""
    );
}

#[test]
fn executor_dry_run_refuses_settings_from_the_checkout_root_even_when_run_in_a_subdirectory() {
    let fixture = executor_fixture(|_| {}, None);
    let config = fixture.repo().join(".taskalisk");
    fs::create_dir(&config).expect("repository settings directory");
    fs::copy(
        fixture.dir.join("operator/settings.toml"),
        config.join("settings.toml"),
    )
    .expect("repository settings file");
    let run = fixture.run_in(
        "repo/nested",
        &["execute", "--dry-run", "--config-dir", "../.taskalisk"],
    );
    assert_ne!(run.status(), 0, "{}", run.explain());
    assert!(
        run.stderr()
            .iter()
            .any(|line| line["code"] == "preflight.settings"),
        "{}",
        run.explain()
    );
    assert_eq!(
        fs::read_to_string(fixture.dir.join("log")).expect("GitHub log"),
        ""
    );
}

// The skill claim index scans the top-level integration test files.
#[test]
fn skill_claim_execute_preview_body_lines() {
    body_preview::one_observation_yields_the_exact_reviewed_text_and_approval_argument();
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_does_not_bind_an_approval_to_unseen_body_text() {
    let fixture = executor_fixture(|_| {}, None);
    let run = executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]);
    executor_exclusion(&run, "approval-digest-required");
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_hashes_the_approved_body_with_lf_line_endings() {
    use sha2::{Digest, Sha256};
    let digest = |text: &str| -> String {
        use std::fmt::Write as _;
        Sha256::digest(text.as_bytes())
            .iter()
            .fold(String::with_capacity(64), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            })
    };
    let mut raw = String::new();
    let fixture = executor_fixture(
        |state| {
            let body = &mut state["issues"][EXECUTOR_ISSUE]["body"];
            raw = format!(
                "{}\nNotes:\r\nwindows line\rclassic mac line\n",
                body.as_str().expect("body")
            );
            *body = json!(raw);
        },
        None,
    );
    let normalised = raw.replace("\r\n", "\n").replace('\r', "\n");
    assert_ne!(digest(&raw), digest(&normalised));
    let approved = format!("{EXECUTOR_ISSUE}={}", digest(&normalised));
    let run = executor_preflight(&fixture, &["--approved-body", &approved]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let result = of(&lines, "taskalisk.preflight")[0];
    assert_eq!(
        result["selected"][0]["issue"],
        EXECUTOR_ISSUE,
        "{}",
        run.explain()
    );
    assert_eq!(result["selected"][0]["body_sha256"], digest(&normalised));
    let raw_digest = format!("{EXECUTOR_ISSUE}={}", digest(&raw));
    executor_exclusion(
        &executor_preflight(&fixture, &["--approved-body", &raw_digest]),
        "needs-reapproval",
    );
}

#[cfg(target_os = "macos")]
#[test]
fn executor_dry_run_distinguishes_missing_and_changed_approvals() {
    let fixture = executor_fixture(|_| {}, None);
    executor_exclusion(&executor_preflight(&fixture, &[]), "approval-required");
    let stale = format!("{EXECUTOR_ISSUE}={}", "0".repeat(64));
    executor_exclusion(
        &executor_preflight(&fixture, &["--approved-body", &stale]),
        "needs-reapproval",
    );
}

#[test]
fn rooted_issue_discovery_fetches_trusted_bodies_in_waves() {
    let fixture = Fixture::new(PLAN_STATE);
    let run = fixture.plan(&["--root", "flyingrobots/geordi#9"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    assert!(
        lines.iter().any(|line| {
            line["event"] == "frontier_node" && line["id"] == "flyingrobots/echo#5"
        }),
        "the discovered closure must include the cross-repository prerequisite"
    );
    let requests = fs::read_to_string(fixture.dir.join("log")).expect("the gh call log");
    let body_requests: Vec<_> = requests
        .lines()
        .filter(|request| request.contains(r#""graphql""#) && request.contains("userContentEdits"))
        .collect();
    assert_eq!(
        body_requests.len(),
        3,
        "the three discovery waves should require three trusted body reads, got {body_requests:#?}"
    );
    let metadata_requests = requests
        .lines()
        .filter(|request| request.contains("TaskaliskIssueMetadata"))
        .count();
    assert_eq!(
        metadata_requests, 3,
        "the three discovery waves should also batch metadata"
    );
    assert!(
        !requests
            .lines()
            .any(|request| request.contains("repos/flyingrobots/echo/issues/5")),
        "an ordinary GraphQL lookup should not need an individual REST issue read"
    );
}

#[test]
fn every_plan_records_its_evaluation_in_the_receipt() {
    let fixture = Fixture::new(RICH_STATE);
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let receipt = run.receipt();
    let records: Vec<&Value> = receipt
        .iter()
        .filter(|l| l["detail"]["record"]["record"] == "taskalisk-evaluation/1")
        .collect();
    assert_eq!(records.len(), 1, "one evaluation record per plan");
    let record = &records[0]["detail"]["record"];
    assert_eq!(record["formats"], json!(["issue-dag/2"]));
    assert_eq!(
        record["profile"],
        "taskalisk/cross-repository-pull-requests/1"
    );
    assert_eq!(record["evaluator"]["name"], "taskalisk");
    assert_eq!(record["discovery"]["home"], HOME);
    assert_eq!(record["result"]["outcome"], "planned");
    // A live bundle is not retained until flyingrobots/taskalisk#59.
    assert!(record["observations"]["unavailable"].is_string());
}

#[test]
fn a_plan_warns_about_bundled_task_bodies() {
    let state = changed_state(RICH_STATE, |state| {
        let issue = &mut state["issues"]["flyingrobots/geordi#1"];
        let old = issue["body"].as_str().expect("fixture body");
        let end = old.rfind("```").expect("frontmatter end") + 3;
        issue["body"] = json!(format!(
            "{}\n\n## Outcome\n\n- Build the SECRET outcome.\n- Check it.\n\n## Scope\n\n- A fixture.",
            &old[..end]
        ));
        issue["title"] = json!("Build and check the SECRET outcome");
    });
    let fixture = Fixture::new(&state);
    let run = fixture.plan(&["--sem-capacity", "gpu=1"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let codes: Vec<_> = of(&lines, "taskalisk.finding")
        .into_iter()
        .filter(|line| {
            line["subject"] == "flyingrobots/geordi#1"
                && line["code"]
                    .as_str()
                    .is_some_and(|code| code.starts_with("taskalisk."))
        })
        .map(|line| {
            // A title join carries its detail, declared from 1.3.0 (#226).
            let (version, detail) = if line["code"] == "taskalisk.title-joins" {
                ("1.3.0", json!({"joiner": "and", "offset": 6}))
            } else {
                ("1.2.0", Value::Null)
            };
            assert_eq!(line["_schema"]["version"], version, "{line}");
            assert_eq!(line["detail"], detail, "{line}");
            assert_eq!(line["severity"], "warning");
            assert!(
                !line["message"]
                    .as_str()
                    .expect("message")
                    .contains("SECRET"),
                "{line}"
            );
            line["code"].as_str().expect("code")
        })
        .collect();
    assert_eq!(
        codes,
        [
            "taskalisk.acceptance-missing",
            "taskalisk.outcome-items",
            "taskalisk.title-joins"
        ]
    );
    assert_valid(&lines);
}

/// A title joined by a standalone `&` warns, and the line names the joiner
/// and its offset, never the title (flyingrobots/taskalisk#226).
#[test]
fn a_plan_names_a_symbol_title_join_and_its_offset() {
    let state = changed_state(RICH_STATE, |state| {
        state["issues"]["flyingrobots/geordi#1"]["title"] = json!("Build SECRET & check it");
    });
    let fixture = Fixture::new(&state);
    let run = fixture.plan(&["--sem-capacity", "gpu=1"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let joins: Vec<_> = of(&lines, "taskalisk.finding")
        .into_iter()
        .filter(|line| line["code"] == "taskalisk.title-joins")
        .collect();
    assert_eq!(joins.len(), 1, "{joins:?}");
    let line = joins[0];
    assert_eq!(line["subject"], "flyingrobots/geordi#1");
    assert_eq!(line["_schema"]["version"], "1.3.0");
    assert_eq!(line["detail"], json!({"joiner": "&", "offset": 13}));
    assert!(!line.to_string().contains("SECRET"), "{line}");
    assert_valid(&lines);
}

/// An empty Outcome section warns at finding schema 1.4.0, which lists the
/// code (flyingrobots/taskalisk#227).
#[test]
fn a_plan_warns_about_an_empty_outcome() {
    let state = changed_state(RICH_STATE, |state| {
        let issue = &mut state["issues"]["flyingrobots/geordi#1"];
        let old = issue["body"].as_str().expect("fixture body");
        let end = old.rfind("```").expect("frontmatter end") + 3;
        issue["body"] = json!(format!(
            "{}\n\n## Outcome\n\n<!-- SECRET -->\n\n## Scope\n\n- A fixture.\n\n## Acceptance\n\n- [ ] It works.",
            &old[..end]
        ));
    });
    let fixture = Fixture::new(&state);
    let run = fixture.plan(&["--sem-capacity", "gpu=1"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let empty: Vec<_> = of(&lines, "taskalisk.finding")
        .into_iter()
        .filter(|line| line["code"] == "taskalisk.outcome-empty")
        .collect();
    assert_eq!(empty.len(), 1, "{}", run.explain());
    let line = empty[0];
    assert_eq!(line["subject"], "flyingrobots/geordi#1");
    assert_eq!(line["_schema"]["version"], "1.4.0");
    assert_eq!(line["severity"], "warning");
    assert!(!line.to_string().contains("SECRET"), "{line}");
    assert_valid(&lines);
}

#[test]
fn a_batch_member_projects_complete_lock_arguments() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        let issue = &mut state["issues"]["flyingrobots/geordi#3"];
        let body = issue["body"].as_str().expect("issue body");
        issue["body"] = json!(
            body.replace(
                ".holds: [docs/plans/]",
                ".holds: [docs/plans, docs/plans/, -scratch]"
            )
            .replace(".meters: [gpu]", ".meters: [gpu, gpu, network/io]")
        );
        let issue = &mut state["issues"]["flyingrobots/echo#5"];
        let body = issue["body"].as_str().expect("issue body");
        issue["body"] = json!(body.replace(".holds: [docs/]\n.meters: [gpu]\n", ""));
    }));
    let run = fixture.plan(&["--sem-capacity", "gpu=2"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let batch = of(&lines, "taskalisk.batch")[0];
    let members = batch["members"].as_array().expect("batch members");
    let locked = members
        .iter()
        .find(|member| member["id"] == "flyingrobots/geordi#3")
        .expect("selected task with holds and meters");
    assert_eq!(
        locked["lock_args"],
        json!([
            "--sem",
            "gpu*2",
            "--sem",
            "taskalisk-hex-6e6574776f726b2f696f",
            "./-scratch/",
            "docs/plans/"
        ]),
    );
    assert!(members.iter().any(|member| member["holds"] == json!([])
        && member["meters"] == json!([])
        && member.get("lock_args").is_none()));
    assert_eq!(batch["_schema"]["version"], "1.1.0");
    assert_valid(&lines);
}

#[test]
fn a_batch_member_projects_only_representable_slot_totals() {
    for (tail, capacity, expected) in [
        (
            1,
            4_294_967_295u64,
            json!(["--sem", "gpu*4294967295", "docs/plans/"]),
        ),
        (2, 4_294_967_296, Value::Null),
    ] {
        let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
            let issue = &mut state["issues"]["flyingrobots/geordi#3"];
            let body = issue["body"].as_str().expect("issue body");
            issue["body"] = json!(body.replace(
                ".meters: [gpu]",
                &format!(".meters: [gpu*2147483647, gpu*2147483647, gpu*{tail}]"),
            ));
        }));
        let run = fixture.plan(&["--sem-capacity", &format!("gpu={capacity}")]);
        assert_eq!(run.status(), 0, "{}", run.explain());
        let lines = run.stdout();
        let batch = of(&lines, "taskalisk.batch")[0];
        assert_eq!(batch["_schema"]["version"], "1.1.0");
        let member = batch["members"]
            .as_array()
            .expect("batch members")
            .iter()
            .find(|member| member["id"] == "flyingrobots/geordi#3")
            .expect("task fits planning capacity");
        assert_eq!(member.get("lock_args"), Some(&expected));
        assert_valid(&lines);
    }
}

#[test]
fn a_batch_member_marks_an_unrepresentable_hold() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        let issue = &mut state["issues"]["flyingrobots/geordi#3"];
        let body = issue["body"].as_str().expect("issue body");
        issue["body"] = json!(body.replace(".holds: [docs/plans/]", ".holds: [docs/../plans]"));
    }));
    let run = fixture.plan(&["--sem-capacity", "gpu=1"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let locked = of(&lines, "taskalisk.batch")[0]["members"]
        .as_array()
        .expect("batch members")
        .iter()
        .find(|member| member["id"] == "flyingrobots/geordi#3")
        .expect("selected task with a legacy hold");
    assert_eq!(locked.get("lock_args"), Some(&Value::Null));
    assert_valid(&lines);
}

#[test]
fn the_plan_matches_the_recorded_python_results() {
    let fixture = Fixture::new(RICH_STATE);
    let rust = fixture.plan(&["--sem-capacity", "gpu=1"]);
    let python = parse(REFERENCE.as_bytes());
    let output = rust.stdout();
    assert_eq!(rust.status(), 0, "{}", rust.explain());
    // A linked pull request carries its URL, from `gh pr list`.
    let linked = rust
        .stdout()
        .iter()
        .find(|l| l["id"] == "flyingrobots/geordi#3")
        .expect("geordi#3")["linked_open_prs"]
        .clone();
    assert_eq!(
        linked[0]["url"],
        "https://github.com/flyingrobots/geordi/pull/8"
    );
    let strip = |line: &Value| {
        let mut line = line.clone();
        if schema(&line) == "taskalisk.batch" {
            line["_schema"]["version"] = json!("1.0.0");
            for member in line["members"].as_array_mut().expect("batch members") {
                member
                    .as_object_mut()
                    .expect("batch member")
                    .remove("lock_args");
            }
        }
        payload(&line, &["artifact_hash"])
    };
    let results = |lines: &[Value]| -> Vec<Map<String, Value>> {
        lines
            .iter()
            .filter(|l| {
                matches!(
                    schema(l),
                    "taskalisk.plan"
                        | "taskalisk.frontier_node"
                        | "taskalisk.batch"
                        | "taskalisk.node"
                        | "taskalisk.wave"
                        | "taskalisk.edge"
                )
            })
            .map(strip)
            .collect()
    };
    assert_eq!(results(&output), results(&python));
    // Findings shared with Python retain their codes and subjects. Rust's
    // task-writing warnings use a separate schema version. The frontmatter
    // messages (the core's fixed text) are a documented difference; an
    // untrusted issue or pull request is the Python's line, its reasons
    // included (flyingrobots/taskalisk#46).
    let untrusted = |lines: &[Value]| -> Vec<Map<String, Value>> {
        lines
            .iter()
            .filter(|l| {
                matches!(
                    l["code"].as_str(),
                    Some("issue.untrusted" | "pull_request.untrusted")
                )
            })
            .map(|l| payload(l, &[]))
            .collect()
    };
    assert!(
        !untrusted(&output).is_empty(),
        "the backlog holds a stranger"
    );
    assert_eq!(untrusted(&output), untrusted(&python));
    let findings = |lines: &[Value]| -> Vec<(Value, Value)> {
        lines
            .iter()
            .filter(|l| schema(l) == "taskalisk.finding" && l["_schema"]["version"] == "1.0.0")
            .map(|l| (l["code"].clone(), l["subject"].clone()))
            .collect()
    };
    assert_eq!(findings(&output), findings(&python));
}

/// The one `taskalisk.rendering` line of a run, which follows every other
/// result line (flyingrobots/taskalisk#68).
fn rendering(run: &Run) -> Value {
    let out = run.stdout();
    let at: Vec<usize> = (0..out.len())
        .filter(|&i| schema(&out[i]) == "taskalisk.rendering")
        .collect();
    assert_eq!(at.len(), 1, "one rendering line: {}", run.explain());
    assert!(
        out[at[0] + 1..]
            .iter()
            .all(|l| !schema(l).starts_with("taskalisk.")),
        "the rendering line is the last result: {}",
        run.explain()
    );
    out[at[0]].clone()
}

/// The text after `Artifact hash ` in a ROADMAP block, with the 16 digits
/// it names replaced: the hash is the Rust document's, which holds an
/// intended difference here (a frontmatter finding's message), so it is
/// not the Python's.
fn without_hash(block: &str) -> String {
    let start = block.find("Artifact hash `").expect("a hash") + "Artifact hash `".len();
    format!("{}<hash>{}", &block[..start], &block[start + 16..])
}

#[test]
fn emit_roadmap_matches_the_recorded_roadmap() {
    let fixture = Fixture::new(RICH_STATE);
    let rust = fixture.plan(&["--sem-capacity", "gpu=1", "--emit-roadmap"]);
    assert_eq!(rust.status(), 0, "{}", rust.explain());
    let ours = rendering(&rust);
    let reference = parse(REFERENCE.as_bytes());
    let theirs = of(&reference, "taskalisk.rendering")[0];
    assert_valid(std::slice::from_ref(&ours));
    assert_eq!(ours["format"], "roadmap");
    assert!(ours.get("legend").is_none(), "a block has no legend");
    // The binary writes the message at 1.1.0; the Python's is the released
    // 1.0.0 (decision 0002, item 2).
    assert_eq!(ours["_schema"]["version"], "1.1.0");
    assert_eq!(theirs["_schema"]["version"], "1.0.0");
    let text = ours["text"].as_str().expect("text");
    assert!(text.starts_with(taskalisk::views::ROADMAP_BEGIN), "{text}");
    assert!(text.ends_with(taskalisk::views::ROADMAP_END), "{text}");
    assert!(text.contains("Home three"), "{text}");
    assert_eq!(
        without_hash(text),
        without_hash(theirs["text"].as_str().expect("text")).replace(
            "Regenerate with `taskalisk.py --from-github [--root <ref>] --emit-roadmap`.",
            "Regenerate with `taskalisk plan [--root <ref>] --emit-roadmap`.",
        )
    );
    // The receipt records what was asked, and keeps a copy of the line.
    let receipt = rust.receipt();
    assert_eq!(receipt[0]["resolved"]["options"]["emit"], "roadmap");
    assert!(receipt.contains(&ours), "the receipt lacks the rendering");
}

#[test]
fn emit_mermaid_writes_the_status_coloured_diagram_and_its_legend() {
    let fixture = Fixture::new(RICH_STATE);
    let run = fixture.plan(&["--sem-capacity", "gpu=1", "--emit-mermaid"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let line = rendering(&run);
    assert_valid(std::slice::from_ref(&line));
    assert_eq!(line["format"], "mermaid");
    assert_eq!(line["legend"], taskalisk::views::LEGEND);
    assert_eq!(line["_schema"]["version"], "1.1.0");
    let text = line["text"].as_str().expect("text");
    assert!(text.starts_with("flowchart TD\n"), "{text}");
    // geordi#3 has a draft pull request by a trusted author.
    assert!(
        text.contains(r#"["flyingrobots/geordi#3: Home three"]:::wip"#),
        "{text}"
    );
    for class in [
        "done", "blocked", "open", "wip", "active", "review", "parked",
    ] {
        assert!(
            text.contains(&format!("\n  classDef {class} ")),
            "{class}: {text}"
        );
    }
    assert_eq!(run.receipt()[0]["resolved"]["options"]["emit"], "mermaid");
}

#[test]
fn without_emit_a_plan_writes_no_rendering() {
    let fixture = Fixture::new(RICH_STATE);
    let run = fixture.plan(&["--sem-capacity", "gpu=1"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert_eq!(
        of(&run.stdout(), "taskalisk.rendering"),
        Vec::<&Value>::new()
    );
    assert_eq!(run.receipt()[0]["resolved"]["options"]["emit"], Value::Null);
}

#[test]
fn human_prints_the_diagram_and_the_legend() {
    let fixture = Fixture::new(RICH_STATE);
    let run = fixture.plan(&["--sem-capacity", "gpu=1", "--emit-mermaid", "--human"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let text = run.text();
    assert!(text.contains("\nflowchart TD\n"), "{text}");
    assert!(
        text.lines().any(|l| l == taskalisk::views::LEGEND),
        "{text}"
    );
    assert!(!text.contains("{\""), "no JSON on stdout under --human");
}

/// No view shows the title of an untrusted issue: its node carries the
/// fixed text 1.x gives it (threat model C3).
#[test]
fn no_view_shows_the_title_of_an_untrusted_issue() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        state["issues"]["flyingrobots/geordi#2"]["body"] = json!(concat!(
            "```yaml\n.dag: issue-dag/2\n.id: flyingrobots/geordi#2\n.kind: task\n.type: feature\n",
            ".blocked_by: [flyingrobots/geordi#1, flyingrobots/geordi#77]\n```\n"
        ));
    }));
    for flags in [
        &["--emit-roadmap"][..],
        &["--emit-mermaid"],
        &["--emit-roadmap", "--human"],
        &["--emit-mermaid", "--human"],
    ] {
        let mut args = vec!["--sem-capacity", "gpu=1"];
        args.extend_from_slice(flags);
        let run = fixture.plan(&args);
        assert_eq!(run.status(), 0, "{flags:?}: {}", run.explain());
        let text = run.text();
        assert!(
            !text.contains("Stranger seed"),
            "{flags:?}: an untrusted title was written:\n{text}"
        );
        // The stranger's issue is in the view, and a trusted title is shown.
        assert!(
            text.contains("flyingrobots/geordi#77"),
            "{flags:?}: the untrusted issue is a node:\n{text}"
        );
        assert!(text.contains("(untrusted issue)"), "{flags:?}:\n{text}");
        assert!(text.contains("Home one"), "{flags:?}:\n{text}");
    }
}

/// The build artifacts of a live plan (flyingrobots/taskalisk#234) hold no
/// untrusted title either (threat model C3), and do hold trusted ones.
#[test]
fn no_artifact_holds_the_title_of_an_untrusted_issue() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        state["issues"]["flyingrobots/geordi#2"]["body"] = json!(concat!(
            "```yaml\n.dag: issue-dag/2\n.id: flyingrobots/geordi#2\n.kind: task\n.type: feature\n",
            ".blocked_by: [flyingrobots/geordi#1, flyingrobots/geordi#77]\n```\n"
        ));
    }));
    let run = fixture.plan(&["--sem-capacity", "gpu=1"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let out = run.stdout();
    let artifacts = of(&out, "taskalisk.artifact");
    assert_eq!(artifacts.len(), 5, "{}", run.explain());
    for artifact in artifacts {
        let path = artifact["path"].as_str().expect("a path");
        let text = fs::read_to_string(path).expect("the artifact");
        assert!(!text.contains("Stranger seed"), "{path}:\n{text}");
        if artifact["kind"] != "manifest" {
            assert!(text.contains("flyingrobots/geordi#77"), "{path}:\n{text}");
            assert!(text.contains("(untrusted issue)"), "{path}:\n{text}");
            assert!(text.contains("Home one"), "{path}:\n{text}");
        }
    }
}

#[test]
fn equal_inputs_give_identical_output_but_for_the_run() {
    let fixture = Fixture::new(RICH_STATE);
    // An artifact line names the run's own directory, and the manifest
    // names the run, so their paths and the manifest's digest are the
    // run's (flyingrobots/taskalisk#234).
    let normal = |lines: &[Value]| -> Vec<Map<String, Value>> {
        lines
            .iter()
            .map(|line| {
                let mut p = payload(line, &["receipt"]);
                p.remove("paths");
                if line["event"] == "artifact" {
                    p.remove("path");
                    if line["kind"] == "manifest" {
                        p.remove("sha256");
                    }
                }
                p.insert("seq".into(), line["seq"].clone());
                p
            })
            .collect()
    };
    let first = fixture.plan(&["--sem-capacity", "gpu=1"]);
    let second = fixture.plan(&["--sem-capacity", "gpu=1"]);
    assert_eq!(first.status(), 0, "{}", first.explain());
    assert_ne!(first.stdout()[0]["run"], second.stdout()[0]["run"]);
    assert_eq!(normal(&first.stdout()), normal(&second.stdout()));
    // The result lines themselves are the same bytes.
    let results = |run: &Run| -> Vec<String> {
        run.text()
            .lines()
            .filter(|l| l.contains("\"taskalisk.") && !l.contains("\"taskalisk.artifact\""))
            .map(|l| {
                let v: Value = serde_json::from_str(l).expect("JSON");
                serde_json::to_string(&payload(&v, &[])).expect("JSON")
            })
            .collect()
    };
    assert_eq!(results(&first), results(&second));
}

#[test]
fn a_failed_gh_read_exits_2_with_an_error_and_no_plan() {
    let fixture = Fixture::new(FAILED_STATE);
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let (out, err) = (run.stdout(), run.stderr());
    assert_valid(&out);
    assert_valid(&err);
    assert_valid(&run.receipt());
    assert!(
        of(&out, "taskalisk.plan").is_empty(),
        "no plan from a partial read"
    );
    assert_eq!(out.last().expect("end")["status"], 2);
    let errors = of(&err, "parley.error");
    assert_ne!(errors.len(), 0, "{}", run.explain());
    for error in errors {
        assert_eq!(error["code"], "gh.command_failed");
        assert_eq!(error["retryable"], true);
        assert_eq!(error["detail"]["phase"], "discovery");
        assert!(
            error["detail"]["source"]
                .as_str()
                .is_some_and(|s| s.starts_with("gh api graphql"))
        );
    }
    // The input could not be read whole, so there is no inv.
    let inputs = run.receipt();
    let inputs = of(&inputs, "parley.receipt.inputs");
    assert_eq!(inputs[0]["inputs"][0]["error"], "input.unreadable");
    assert!(inputs[0].get("inv").is_none());
}

#[test]
fn doctor_without_a_bundle_reports_the_live_home() {
    let fixture = Fixture::new(PLAN_STATE);
    let run = fixture.run_in("repo", &["doctor"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let stdout = run.stdout();
    assert_valid(&stdout);
    let summary = of(&stdout, "taskalisk.doctor");
    assert_eq!(summary.len(), 1, "{}", run.explain());
    assert_eq!(summary[0]["home"], "flyingrobots/geordi");
    assert_eq!(summary[0]["outcome"], "planned");
}

#[test]
fn doctor_declares_its_live_github_read_effects() {
    let fixture = Fixture::new(PLAN_STATE);
    let live = fixture.run_in("repo", &["doctor"]);
    assert_eq!(live.status(), 0, "{}", live.explain());
    let receipt = live.receipt();
    let header = receipt
        .iter()
        .find(|line| line["event"] == "receipt.head")
        .expect("receipt header");
    let reads = json!([
        "github:repository (when --repo is omitted)",
        "github:issues and their body edit history",
        "github:pull-requests",
        "github:collaborator-permissions",
        "github:issue owner and repository lookups (when a reference cannot be found)",
    ]);
    assert_eq!(header["effects"]["reads"], reads);
    let missing = fixture.run_in(
        "repo",
        &[
            "doctor",
            "--repo",
            HOME,
            "--root",
            "flyingrobots/geordi#9999",
        ],
    );
    assert_eq!(missing.status(), 2, "{}", missing.explain());
    let receipt = missing.receipt();
    let header = receipt
        .iter()
        .find(|line| line["event"] == "receipt.head")
        .expect("receipt header");
    assert_eq!(
        header["effects"]["reads"],
        Value::Array(reads.as_array().expect("read effects")[1..].to_vec())
    );
    let help = fixture.run_in("repo", &["doctor", "--help"]);
    let output = help.stdout();
    let command = of(&output, "parley.command");
    assert_eq!(
        command[0]["effects"]["reads"],
        json!([
            "github:repository (when --repo is omitted)",
            "github:issues and their body edit history",
            "github:pull-requests",
            "github:collaborator-permissions",
            "github:issue owner and repository lookups (when a reference cannot be found)",
            "github:blocked-by relationships and sub-issues (with --relationships)",
            "<bundle> (with --bundle)",
            "github:repository identities (with --repository-moves)",
            "<file> (with --repository-baseline)",
        ])
    );
}

#[test]
fn doctor_uses_an_explicit_repository_and_root_seeds() {
    let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
        state["home"] = json!("flyingrobots/echo");
        state["issues"]["flyingrobots/geordi#1"]["body"] = json!("unrelated issue");
    }));
    let run = fixture.run_in(
        "rust",
        &[
            "doctor",
            "--repo",
            "flyingrobots/geordi",
            "--root",
            "flyingrobots/geordi#110",
        ],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    let stdout = run.stdout();
    assert_valid(&stdout);
    let summary = of(&stdout, "taskalisk.doctor");
    assert_eq!(summary.len(), 1, "{}", run.explain());
    assert_eq!(summary[0]["home"], "flyingrobots/geordi");
    assert!(
        of(&stdout, "taskalisk.doctor.issue")
            .iter()
            .all(|group| group["subject"] != "flyingrobots/geordi#1"),
        "{}",
        run.explain()
    );
}

#[test]
fn doctor_explains_how_to_diagnose_a_root_from_another_owner() {
    let fixture = Fixture::new(PLAN_STATE);
    let run = fixture.run_in("repo", &["doctor", "--root", "unrelated/repository#1"]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let stderr = run.stderr();
    let errors = of(&stderr, "parley.error");
    assert_eq!(errors.len(), 1, "{}", run.explain());
    assert_eq!(errors[0]["code"], "root.out_of_scope");
    assert_eq!(
        errors[0]["remedy"],
        "choose roots owned by the selected repository owner, or run doctor separately with --repo OWNER/NAME for the other repository"
    );
}

#[test]
fn doctor_exits_2_if_gh_cannot_start() {
    let fixture = Fixture::new(PLAN_STATE);
    let directory = fixture.repo();
    let output = fixture
        .command(Path::new(env!("CARGO_BIN_EXE_taskalisk")), &directory)
        .env("PATH", &directory)
        .arg("doctor")
        .output()
        .expect("launch doctor");
    let run = Run {
        output,
        cwd: directory,
    };
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert_eq!(of(&run.stdout(), "taskalisk.doctor"), [] as [&Value; 0]);
    assert_ne!(of(&run.stderr(), "parley.error"), [] as [&Value; 0]);
}

#[test]
fn doctor_exits_2_if_an_observation_fails() {
    let fixture = Fixture::new(FAILED_STATE);
    let run = fixture.run_in("repo", &["doctor"]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert_eq!(of(&run.stdout(), "taskalisk.doctor"), [] as [&Value; 0]);
    let stderr = run.stderr();
    assert_valid(&stderr);
    assert!(
        of(&stderr, "parley.error")
            .iter()
            .any(|error| error["code"] == "gh.command_failed")
    );
}

#[test]
fn doctor_keeps_the_missing_reference_when_another_live_read_also_fails() {
    let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
        state["fail_graphql_for"] = json!(["flyingrobots/geordi#1"]);
    }));
    let run = fixture.run_in(
        "repo",
        &[
            "doctor",
            "--root",
            "flyingrobots/geordi#9999",
            "--root",
            "flyingrobots/geordi#1",
        ],
    );
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert_eq!(of(&run.stdout(), "taskalisk.doctor"), [] as [&Value; 0]);
    let stderr = run.stderr();
    let errors = of(&stderr, "parley.error");
    assert!(
        errors
            .iter()
            .any(|error| error["code"] == "gh.command_failed"),
        "{}",
        run.explain()
    );
    assert!(
        errors.iter().any(|error| error["code"] == "issue.not_found"
            && error["detail"]["reference"] == "flyingrobots/geordi#9999"),
        "{}",
        run.explain()
    );
}

#[test]
fn a_repository_git_cannot_read_exits_2() {
    let fixture = Fixture::new(PLAN_STATE);
    let elsewhere = fixture.dir.join("not-a-repository");
    fs::create_dir_all(&elsewhere).expect("a directory");
    let run = fixture.run_in(
        "rust",
        &["plan", "--repo", elsewhere.to_str().expect("UTF-8")],
    );
    assert_eq!(run.status(), 2, "{}", run.explain());
    let err = run.stderr();
    assert_valid(&err);
    let errors = of(&err, "parley.error");
    assert_eq!(errors.len(), 1, "{}", run.explain());
    assert_eq!(errors[0]["code"], "git.command_failed");
    assert_eq!(of(&run.stdout(), "taskalisk.plan").len(), 0);
}

#[test]
fn a_graph_that_cannot_be_ranked_is_a_reported_error() {
    let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
        state["issues"]["flyingrobots/echo#5"]["body"] = json!(concat!(
            "```yaml\n.dag: issue-dag/2\n.id: flyingrobots/echo#5\n.kind: task\n.type: feature\n",
            ".blocked_by: [flyingrobots/geordi#2]\n```\n"
        ));
    }));
    let run = fixture.plan(&["--root", "flyingrobots/geordi#9"]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let (out, err) = (run.stdout(), run.stderr());
    assert_valid(&out);
    assert_valid(&err);
    let plan = of(&out, "taskalisk.plan");
    assert_eq!(plan[0]["outcome"], "cycle");
    assert_eq!(plan[0]["ok"], false);
    let errors = of(&err, "parley.error");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["code"], "graph.cycle");
    let cyclic: Vec<Value> = of(&out, "taskalisk.finding")
        .iter()
        .filter(|f| f["code"] == "graph.cyclic_node")
        .map(|f| f["subject"].clone())
        .collect();
    assert_eq!(
        errors[0]["detail"]["cyclic_nodes"],
        Value::Array(cyclic.clone())
    );
    for id in [
        "flyingrobots/echo#5",
        "flyingrobots/geordi#1",
        "flyingrobots/geordi#2",
    ] {
        assert!(cyclic.contains(&json!(id)), "{id} in {cyclic:?}");
    }
}

#[test]
fn a_root_outside_the_scope_is_a_command_error_with_a_receipt() {
    let fixture = Fixture::new(PLAN_STATE);
    let run = fixture.plan(&["--root", "strangers/elsewhere#1"]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let err = run.stderr();
    assert_valid(&err);
    assert_eq!(of(&err, "parley.error")[0]["code"], "root.out_of_scope");
    assert_eq!(run.receipts().len(), 1);
}

#[test]
fn a_usage_error_exits_3_with_one_startup_line_and_no_receipt() {
    let fixture = Fixture::new(PLAN_STATE);
    let repo = fixture.repo();
    let repo = repo.to_str().expect("UTF-8");
    let cases: &[&[&str]] = &[
        &["plan", "--repo", repo, "--bogus"],
        &["plan", "--repo", repo, "--from"],
        &["plan", "--repo", repo, "--root", "12"],
        &["plan", "--repo", repo, "--root"],
        &["plan", "--repo", repo, "--sem-capacity", "gpu=0"],
        &["plan", "--repo", repo, "--trust-owner", "a/b"],
        &["plan", "--repo", repo, "--trust-repo", "nope"],
        &["plan", "--repo", repo, "stray"],
        // One view at a time, as in 1.x; a view flag takes no value.
        &["plan", "--repo", repo, "--emit-mermaid", "--emit-roadmap"],
        &["plan", "--repo", repo, "--emit-mermaid=yes"],
        // A flag the core cannot honour yet is refused, never ignored.
        &["plan", "--repo", repo, "--since-last"],
        &["plan", "--repo", repo, "--compare-relationships"],
        &["plan", "--repo", repo, "--min-confidence", "0.5"],
        &["plan", "--repo", repo, "--milestone", "m"],
        &["plan", "--repo", repo, "--dry-run"],
        &["plan", "--repo", repo, "--schema"],
        &["plan", "--repo", repo, "--add-edge", "o/r#1->o/r#2"],
        &["plan", "--repo", repo, "--verify-dag", "x.json"],
        // Commands the binary does not have yet.
        &["edit", "--repo", repo],
        &["verify", "--repo", repo],
        &["inventory", "--repo", repo],
        &["--repo", repo],
    ];
    for (n, args) in cases.iter().enumerate() {
        let dir = format!("usage-{n}");
        let run = fixture.run_in(&dir, args);
        assert_eq!(run.status(), 3, "{args:?}: {}", run.explain());
        assert!(run.output.stdout.is_empty(), "{args:?}: {}", run.explain());
        let err = run.stderr();
        assert_eq!(err.len(), 1, "{args:?}: {}", run.explain());
        assert_eq!(schema(&err[0]), "parley.startup.failed");
        assert_eq!(err[0]["seq"], 0);
        if args[0] == "inventory" {
            assert_eq!(
                err[0]["remedy"],
                "run taskalisk --help to see the supported commands"
            );
        }
        assert_valid(&err);
        assert!(
            run.receipts().is_empty(),
            "{args:?}: a usage error has no receipt"
        );
    }
}

#[test]
fn the_1x_mode_flag_and_an_equals_sign_select_the_same_plan() {
    let fixture = Fixture::new(PLAN_STATE);
    let repo = format!("--repo={}", fixture.repo().display());
    let named = fixture.run_in("named", &["plan", &repo]);
    let inferred = fixture.run_in("inferred", &[&repo, "--from-github"]);
    assert_eq!(named.status(), 0, "{}", named.explain());
    assert_eq!(inferred.status(), 0, "{}", inferred.explain());
    assert_eq!(
        of(&named.stdout(), "taskalisk.plan")[0]["artifact_hash"],
        of(&inferred.stdout(), "taskalisk.plan")[0]["artifact_hash"]
    );
}

#[test]
fn human_prints_prose_and_keeps_the_receipt() {
    let fixture = Fixture::new(RICH_STATE);
    let run = fixture.plan(&["--sem-capacity", "gpu=1", "--human"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let text = run.text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "flyingrobots/geordi: compiled, 8 open node(s), 3 on the frontier, a batch of 1, critical path 4"
    );
    assert!(
        text.contains("   1   1010  flyingrobots/geordi#3            wip          Home three\n")
    );
    assert!(
        text.contains(
            "batch: flyingrobots/geordi#3\n  skipped flyingrobots/echo#5: holds conflict\n"
        )
    );
    assert!(!text.contains("{\""), "no JSON on stdout under --human");
    // The receipt is the JSON one, wherever --human sends the prose.
    let receipts = run.receipts();
    assert_eq!(receipts.len(), 1);
    let receipt = parse(&fs::read(&receipts[0]).expect("the receipt"));
    assert_valid(&receipt);
    assert_eq!(of(&receipt, "taskalisk.plan").len(), 1);
}

/// The string fields the writer keeps unscrubbed in the receipt head and
/// `parley.receipt.inputs` (`WRITER_KEEP` in `parley.rs`, the vendored
/// writer's `DIGEST_KEYS`).
const WRITER_KEEP: [&str; 10] = [
    "sha256", "inv", "tool", "v", "name", "id", "version", "code", "op", "error",
];

/// Each string in `value` held directly under a key in [`WRITER_KEEP`], by
/// JSON Pointer, and the count of strings walked.
fn kept_strings(value: &Value, pointer: &str, kept: &mut Vec<String>) -> usize {
    match value {
        Value::String(_) => 1,
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, item)| kept_strings(item, &format!("{pointer}/{i}"), kept))
            .sum(),
        Value::Object(map) => map
            .iter()
            .map(|(key, item)| {
                if item.is_string() && WRITER_KEEP.contains(&key.as_str()) {
                    kept.push(format!("{pointer}/{key}"));
                }
                kept_strings(item, &format!("{pointer}/{key}"), kept)
            })
            .sum(),
        _ => 0,
    }
}

#[test]
fn no_declared_effect_holds_a_string_the_writer_keeps_unscrubbed() {
    // The head's effects are scrubbed except under WRITER_KEEP, so a
    // command whose effects named a path under one of those keys could
    // carry a token into the receipt. `--help` declares every command.
    let fixture = Fixture::new(PLAN_STATE);
    let run = fixture.run_in("effects", &["--help"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let out = run.stdout();
    let commands = of(&out, "parley.command");
    let names: Vec<&str> = commands
        .iter()
        .map(|c| c["name"].as_str().expect("a name"))
        .collect();
    for name in [
        "plan",
        "doctor",
        "compare-plans",
        "compare-repo-moves",
        "budget-plan",
        "create",
        "execute",
    ] {
        assert!(names.contains(&name), "{name} is not declared: {names:?}");
    }
    let mut kept = Vec::new();
    let mut walked = 0;
    for command in &commands {
        let mut effects = command["effects"].clone();
        // The writer's own bookkeeping: its `op` is a protocol token, kept
        // on purpose, and its scopes sit beside the receipt.
        effects
            .as_object_mut()
            .expect("effects")
            .remove("bookkeeping");
        walked += kept_strings(
            &effects,
            &format!("/{}", command["name"].as_str().expect("a name")),
            &mut kept,
        );
    }
    assert!(walked > 0, "no effect strings were walked");
    assert!(kept.is_empty(), "effects under a kept key: {kept:?}");
}

#[test]
fn help_describes_the_plan_command_and_its_schemas() {
    let fixture = Fixture::new(PLAN_STATE);
    let run = fixture.run_in("help", &["plan", "--help"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let out = run.stdout();
    assert_valid(&out);
    let commands = of(&out, "parley.command");
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0]["name"], "plan");
    let schemas: Vec<&str> = of(&out, "parley.schema")
        .iter()
        .map(|l| l["id"].as_str().expect("an id"))
        .collect();
    for id in [
        "taskalisk.plan",
        "taskalisk.frontier_node",
        "taskalisk.rendering",
        "parley.error",
    ] {
        assert!(schemas.contains(&id), "{id} in {schemas:?}");
    }
    // The legend a status-coloured diagram carries is a declared field of
    // the version the binary writes.
    let rendering = of(&out, "parley.schema")
        .into_iter()
        .find(|l| l["id"] == "taskalisk.rendering")
        .expect("the rendering schema");
    assert_eq!(rendering["version"], "1.1.0", "{rendering}");
    assert_eq!(
        rendering["schema"]["properties"]["legend"]["type"], "string",
        "{rendering}"
    );
    assert_eq!(out.last().expect("end")["status"], 0);
}

/// The skill is an agent's map of the output: every result schema a command
/// declares is named in `skills/taskalisk/SKILL.md` (flyingrobots/taskalisk#229).
/// A schema with several versions is named once, by id.
#[test]
fn the_skill_names_every_schema_the_binary_declares() {
    let skill = fs::read_to_string(root().join("skills/taskalisk/SKILL.md")).expect("the skill");
    let fixture = Fixture::new(PLAN_STATE);
    let listing = fixture.run_in("help-all", &["--help"]);
    assert_eq!(listing.status(), 0, "{}", listing.explain());
    let mut commands: Vec<String> = of(&listing.stdout(), "parley.command")
        .iter()
        .map(|l| l["name"].as_str().expect("a name").to_owned())
        .collect();
    for required in ["plan", "create", "doctor"] {
        assert!(
            commands.iter().any(|c| c == required),
            "{required} in {commands:?}"
        );
    }
    // `edit` answers `--help` but the bare listing leaves it out, so it is added by hand.
    // A future command hidden from the listing the same way is a known gap of this test.
    commands.push("edit".to_owned());
    let mut declared = std::collections::BTreeSet::new();
    for command in commands.iter().map(String::as_str) {
        let run = fixture.run_in(&format!("help-{command}"), &[command, "--help"]);
        assert_eq!(run.status(), 0, "{command}: {}", run.explain());
        for line in of(&run.stdout(), "parley.command") {
            for emitted in line["emits"].as_array().expect("emits") {
                declared.insert(emitted["id"].as_str().expect("an id").to_owned());
            }
        }
    }
    assert!(declared.contains("taskalisk.doctor"), "{declared:?}");
    let missing: Vec<&String> = declared
        .iter()
        .filter(|id| !skill.contains(&format!("`{id}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "skills/taskalisk/SKILL.md must name each declared result schema in backticks: {missing:?}"
    );
}

#[test]
fn the_skill_recipe_outputs_only_a_complete_successful_frontier() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        state["issues"]["flyingrobots/geordi#3"]["title"] = json!("Home three\nSecond line");
    }));
    let run = fixture.plan(&[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let plan = of(&lines, "taskalisk.plan")[0];
    let instructions = include_str!("../../../skills/taskalisk/SKILL.md");
    let recipe = instructions
        .split_once("<!-- recipe: ranked-frontier-jq -->\n```bash\n")
        .and_then(|(_, rest)| rest.split_once("\n```"))
        .expect("ranked-frontier shell recipe")
        .0;
    let stream = fixture.dir.join("recipe-stream.jsonl");
    let run_recipe = |lines: &[Value], status: i32| {
        let text = lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&stream, text).expect("recipe input");
        fixture
            .command(Path::new("sh"), &fixture.dir)
            .env("RECIPE_STREAM", &stream)
            .env("RECIPE_STATUS", status.to_string())
            .args([
                "-c",
                &format!(
                    "taskalisk() {{ cat \"$RECIPE_STREAM\"; return \"$RECIPE_STATUS\"; }}\n{recipe}"
                ),
            ])
            .output()
            .expect("run skill shell recipe with jq on PATH")
    };
    let rendered = run_recipe(&lines, 0);
    assert!(rendered.status.success(), "{rendered:?}");
    let text = String::from_utf8(rendered.stdout).expect("UTF-8 frontier");
    let ids: Vec<&str> = text
        .lines()
        .map(|line| line.split_whitespace().nth(1).expect("ranked issue ID"))
        .collect();
    assert_eq!(json!(ids), plan["frontier"]);
    assert!(text.contains(r#""Home three\nSecond line""#), "{text}");

    let no_plan: Vec<_> = lines
        .iter()
        .filter(|line| schema(line) != "taskalisk.plan")
        .cloned()
        .collect();
    let mut not_ok = lines.clone();
    let summary = not_ok
        .iter_mut()
        .find(|line| schema(line) == "taskalisk.plan")
        .expect("plan summary");
    summary["ok"] = json!(false);
    summary["error_codes"] = json!(["frontmatter.invalid"]);
    for invalid in [&no_plan[..], &not_ok, &lines[..lines.len() - 1]] {
        let rejected = run_recipe(invalid, 0);
        assert!(!rejected.status.success(), "{rejected:?}");
        assert!(rejected.stdout.is_empty(), "{rejected:?}");
    }

    let failed = run_recipe(&lines, 4);
    assert_eq!(failed.status.code(), Some(4));
    assert!(failed.stdout.is_empty(), "{failed:?}");
}

#[test]
fn each_gh_token_is_redacted_from_streams_and_receipts() {
    for name in [
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "GH_ENTERPRISE_TOKEN",
        "GITHUB_ENTERPRISE_TOKEN",
    ] {
        let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
            state["issues_list_fail_message"] = json!(["bad credentials {$", name, "}"].concat());
        }));
        let cwd = fixture.dir.join("secret");
        fs::create_dir_all(&cwd).expect("a directory");
        let token = format!("tok_{name}_7d1e");
        let output = fixture
            .command(Path::new(env!("CARGO_BIN_EXE_taskalisk")), &cwd)
            .env(name, &token)
            .args(["plan", "--repo", fixture.repo().to_str().expect("UTF-8")])
            .output()
            .expect("the binary runs");
        let run = Run { output, cwd };
        assert_eq!(run.status(), 2, "{name}: {}", run.explain());
        let receipt = fs::read_to_string(&run.receipts()[0]).expect("the receipt");
        for text in [
            run.text(),
            String::from_utf8_lossy(&run.output.stderr).into_owned(),
            receipt,
        ] {
            assert!(!text.contains(&token), "{name} reached a stream or receipt");
        }
        assert!(String::from_utf8_lossy(&run.output.stderr).contains("[redacted]"));
        assert_eq!(run.receipt()[0]["redacted"]["env"], json!([name]));
    }
}

/// A token value the gh adapter never sees, so only the writer's redaction
/// can keep it out of a line. Lower case, as a login is normalised.
const TOKEN: &str = "zz9tok0123";

/// The binary with `GH_TOKEN` set to [`TOKEN`], from `cwd`.
fn with_token(fixture: &Fixture, cwd: &Path, args: &[&str]) -> Run {
    fs::create_dir_all(cwd).expect("the working directory");
    let output = fixture
        .command(Path::new(env!("CARGO_BIN_EXE_taskalisk")), cwd)
        .env("GH_TOKEN", TOKEN)
        .args(args)
        .output()
        .expect("the binary runs");
    Run {
        output,
        cwd: cwd.to_owned(),
    }
}

/// No stream, receipt or sidecar of the run holds [`TOKEN`].
fn assert_no_token(run: &Run) {
    let mut texts = vec![
        String::from_utf8_lossy(&run.output.stdout).into_owned(),
        String::from_utf8_lossy(&run.output.stderr).into_owned(),
    ];
    if let Ok(dir) = fs::read_dir(run.cwd.join(".parley/receipts")) {
        for entry in dir {
            let path = entry.expect("an entry").path();
            if path.is_file() {
                texts.push(fs::read_to_string(&path).expect("a receipt"));
            }
        }
    }
    for text in texts {
        assert!(!text.contains(TOKEN), "the token reached a line: {text}");
    }
}

/// A declared secret's value in a trusted issue's title is redacted from
/// every build artifact (flyingrobots/taskalisk#234) before it is written,
/// and the receipt step names the pointers redacted from the graph.
/// `dag.json` holds the title as data, so it shows `[redacted]`; a diagram
/// label turns `[` and `]` into parentheses (threat model C5), so `dag.md`
/// and `dag.dot` show `(redacted)`.
#[test]
fn a_secret_in_a_title_is_redacted_from_every_artifact() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        state["issues"]["flyingrobots/geordi#3"]["title"] = json!(format!("Home three {TOKEN}"));
    }));
    let repo = fixture.repo();
    let run = with_token(
        &fixture,
        &fixture.dir.join("rust"),
        &[
            "plan",
            "--repo",
            repo.to_str().expect("UTF-8"),
            "--sem-capacity",
            "gpu=1",
        ],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    let out = run.stdout();
    let artifacts = of(&out, "taskalisk.artifact");
    assert_eq!(artifacts.len(), 5, "{}", run.explain());
    for artifact in &artifacts {
        let path = artifact["path"].as_str().expect("a path");
        let text = fs::read_to_string(path).expect("the artifact");
        assert!(!text.contains(TOKEN), "{path}:\n{text}");
        let shown = match artifact["kind"].as_str() {
            // The page holds the graph whole in its data block.
            Some("graph" | "html") => "Home three [redacted]",
            Some("mermaid" | "dot") => "Home three (redacted)",
            _ => continue,
        };
        assert!(text.contains(shown), "{path}: no {shown:?}:\n{text}");
    }
    let receipt = run.receipt();
    let step = receipt
        .iter()
        .find(|l| l["decision"] == "wrote the plan's build artifacts")
        .expect("the artifact step");
    let pointers = step["detail"]["redacted"].as_array().expect("pointers");
    assert_eq!(pointers.len(), 1, "{step}");
    let pointer = pointers[0].as_str().expect("a pointer");
    assert!(
        pointer.starts_with("/nodes/") && pointer.ends_with("/title"),
        "{pointer}"
    );
    assert_no_token(&run);
}

/// The JSON Pointers into `resolved` the receipt head says were redacted.
fn redacted_resolved(run: &Run) -> Vec<Value> {
    run.receipt()[0]["redacted"]["resolved"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_token_given_as_a_trusted_login_is_redacted_from_the_question() {
    let fixture = Fixture::new(PLAN_STATE);
    let repo = fixture.repo();
    let run = with_token(
        &fixture,
        &fixture.dir.join("trust"),
        &[
            "plan",
            "--repo",
            repo.to_str().expect("UTF-8"),
            "--trust",
            TOKEN,
        ],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert_no_token(&run);
    let head = &run.receipt()[0];
    assert_eq!(
        head["resolved"]["question"]["trust"]["logins"],
        json!(["[redacted]"])
    );
    assert!(redacted_resolved(&run).contains(&json!("/question/trust/logins/0")));
    assert_valid(&run.receipt());
}

#[test]
fn a_token_inside_a_root_is_redacted_from_the_question_and_the_error() {
    let fixture = Fixture::new(PLAN_STATE);
    let repo = fixture.repo();
    let root = format!("{TOKEN}/elsewhere#1");
    let run = with_token(
        &fixture,
        &fixture.dir.join("root"),
        &[
            "plan",
            "--repo",
            repo.to_str().expect("UTF-8"),
            "--root",
            &root,
        ],
    );
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert_no_token(&run);
    assert!(redacted_resolved(&run).contains(&json!("/question/roots/0")));
    assert_eq!(
        of(&run.stderr(), "parley.error")[0]["code"],
        "root.out_of_scope"
    );
}

#[test]
fn a_token_inside_the_repository_path_is_redacted_from_the_question() {
    let fixture = Fixture::new(PLAN_STATE);
    let repo = fixture.dir.join(format!("repo-{TOKEN}"));
    fs::create_dir_all(&repo).expect("a directory");
    for args in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=F",
            "-c",
            "user.email=f@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "base",
        ],
    ] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(&repo)
                .status()
                .expect("git")
                .success()
        );
    }
    let run = with_token(
        &fixture,
        &fixture.dir.join("path"),
        &["plan", "--repo", repo.to_str().expect("UTF-8")],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert_no_token(&run);
    assert!(redacted_resolved(&run).contains(&json!("/question/repo")));
}

#[test]
fn a_token_in_the_working_directory_refuses_the_run() {
    let fixture = Fixture::new(PLAN_STATE);
    let repo = fixture.repo();
    let run = with_token(
        &fixture,
        &fixture.dir.join(format!("cwd-{TOKEN}")),
        &["plan", "--repo", repo.to_str().expect("UTF-8")],
    );
    assert_eq!(run.status(), 3, "{}", run.explain());
    assert!(run.output.stdout.is_empty(), "{}", run.explain());
    let err = run.stderr();
    assert_eq!(err.len(), 1);
    assert_eq!(err[0]["code"], "startup.secret_in_path");
    assert_valid(&err);
    assert_no_token(&run);
    assert_eq!(run.receipts().len(), 0, "no receipt");
}

#[test]
fn a_parley_directory_git_would_stage_refuses_the_run() {
    let fixture = Fixture::new(PLAN_STATE);
    let repo = fixture.repo();
    for (n, gitignore) in ["receipts/old.jsonl\n", "*\n!receipts/\n", ""]
        .iter()
        .enumerate()
    {
        let cwd = fixture.dir.join(format!("stageable-{n}"));
        fs::create_dir_all(cwd.join(".parley")).expect("a directory");
        fs::write(cwd.join(".parley/.gitignore"), gitignore).expect("a .gitignore");
        let run = fixture.run_in(
            &format!("stageable-{n}"),
            &["plan", "--repo", repo.to_str().expect("UTF-8")],
        );
        assert_eq!(run.status(), 3, "{gitignore:?}: {}", run.explain());
        let err = run.stderr();
        assert_eq!(err[0]["code"], "startup.receipt_stageable", "{gitignore:?}");
        assert_valid(&err);
        assert_eq!(run.receipts().len(), 0, "{gitignore:?}: no receipt");
        assert_eq!(
            fs::read_to_string(cwd.join(".parley/.gitignore")).expect("kept"),
            *gitignore,
            "a user's file is left alone"
        );
    }
}

#[test]
fn a_closed_output_ends_the_run_with_4() {
    let fixture = Fixture::new(PLAN_STATE);
    let cwd = fixture.dir.join("closed");
    fs::create_dir_all(&cwd).expect("a directory");
    // The read end is closed before the child exists, so its first write
    // fails every time; closing it after `spawn` races the child's writes.
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let output = fixture
        .command(Path::new(env!("CARGO_BIN_EXE_taskalisk")), &cwd)
        .args(["plan", "--repo", fixture.repo().to_str().expect("UTF-8")])
        .stdout(writer)
        .stderr(Stdio::piped())
        .output()
        .expect("the binary runs");
    let run = Run { output, cwd };
    assert_eq!(run.status(), 4, "{}", run.explain());
    let receipt = parse(&fs::read(&run.receipts()[0]).expect("the receipt"));
    assert_eq!(receipt.last().expect("end")["status"], 4);
}

#[test]
fn a_gitignore_is_judged_as_the_python_writer_judges_it() {
    let fixture = Fixture::new(PLAN_STATE);
    let repo = fixture.repo();
    for (n, (gitignore, status)) in [("*\n!.gitignore\n", 0), ("*\nfoo\0bar\n", 3)]
        .iter()
        .enumerate()
    {
        let cwd = fixture.dir.join(format!("judged-{n}"));
        fs::create_dir_all(cwd.join(".parley")).expect("a directory");
        fs::write(cwd.join(".parley/.gitignore"), gitignore).expect("a .gitignore");
        let run = fixture.run_in(
            &format!("judged-{n}"),
            &["plan", "--repo", repo.to_str().expect("UTF-8")],
        );
        assert_eq!(run.status(), *status, "{gitignore:?}: {}", run.explain());
    }
}

/// #51: a reference gh cannot find ends the run with `issue.not_found`,
/// naming the reference and the part not found, by lookups of the owner and
/// the repository; every line validates against its schema.
#[test]
fn a_reference_gh_cannot_find_is_issue_not_found_with_the_reference() {
    for (args, reference, not_found, rule) in [
        (
            &["--trust-owner", "nobody", "--root", "nobody/x#1"][..],
            "nobody/x#1",
            "owner",
            "D11",
        ),
        (
            &["--root", "flyingrobots/nothere#1"][..],
            "flyingrobots/nothere#1",
            "repository",
            "D12",
        ),
        (
            &["--root", "flyingrobots/geordi#404"][..],
            "flyingrobots/geordi#404",
            "number",
            "D13",
        ),
    ] {
        let fixture = Fixture::new(PLAN_STATE);
        let run = fixture.plan(args);
        assert_eq!(run.status(), 2, "{}", run.explain());
        let (out, err) = (run.stdout(), run.stderr());
        assert_valid(&out);
        assert_valid(&err);
        assert_valid(&run.receipt());
        assert!(of(&out, "taskalisk.plan").is_empty(), "{}", run.explain());
        let errors = of(&err, "parley.error");
        assert_eq!(errors.len(), 1, "{}", run.explain());
        assert_eq!(errors[0]["code"], "issue.not_found", "{}", run.explain());
        assert_eq!(errors[0]["detail"]["reference"], reference);
        assert_eq!(errors[0]["detail"]["not_found"], not_found);
        assert_eq!(errors[0]["detail"]["rule"], rule);
        assert_eq!(errors[0]["detail"]["source"], "gh");
        let message = errors[0]["problem"].as_str().expect("a problem");
        assert_eq!(
            message.contains("private repository"),
            not_found == "repository",
            "{message}"
        );
    }
}

fn relationship_state() -> String {
    let issue = |number: u32, kind: &str, extra: &str| {
        json!({
            "id": number, "title": "Fixture", "state": "open", "author": "flyingrobots",
            "body": format!("```yaml\n.dag: issue-dag/2\n.id: flyingrobots/geordi#{number}\n.kind: {kind}\n{extra}\n```\n\n## Outcome\n\nDeliver one fixture.\n\n## Scope\n\n- A fixture.\n\n## Acceptance\n\n- One fixture.\n"),
        })
    };
    json!({
        "home": "flyingrobots/geordi",
        "issues": {
            "flyingrobots/geordi#1": issue(1,"task",".type: feature\n.blocked_by: [flyingrobots/geordi#2]"),
            "flyingrobots/geordi#2": issue(2,"task",".type: feature\n.blocked_by: []"),
            "flyingrobots/geordi#3": issue(3,"task",".type: feature\n.blocked_by: []"),
            "flyingrobots/geordi#4": issue(4,"container",".children: [flyingrobots/geordi#2]"),
        },
        "blocked_by": {"flyingrobots/geordi#1": ["flyingrobots/geordi#3"]},
        "sub_issues": {"flyingrobots/geordi#4": ["flyingrobots/geordi#3"]},
    }).to_string()
}

#[test]
fn doctor_relationships_names_the_side_of_each_dependency_and_membership_difference() {
    let fixture = Fixture::new(&relationship_state());
    let run = fixture.run_in(
        "drift",
        &["doctor", "--repo", "flyingrobots/geordi", "--relationships"],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let mut drift = Vec::new();
    for row in of(&lines, "taskalisk.doctor.issue") {
        for finding in row["findings"].as_array().expect("findings") {
            if finding["code"] == "taskalisk.relationship-drift" {
                assert_eq!(finding["severity"], "warning");
                drift.push(json!([
                    row["subject"],
                    finding["concerns"],
                    finding["detail"]["kind"],
                    finding["detail"]["side"]
                ]));
            }
        }
    }
    assert_eq!(
        drift,
        vec![
            json!([
                "flyingrobots/geordi#1",
                "flyingrobots/geordi#2",
                "blocked_by",
                "frontmatter"
            ]),
            json!([
                "flyingrobots/geordi#1",
                "flyingrobots/geordi#3",
                "blocked_by",
                "github"
            ]),
            json!([
                "flyingrobots/geordi#4",
                "flyingrobots/geordi#2",
                "sub_issues",
                "frontmatter"
            ]),
            json!([
                "flyingrobots/geordi#4",
                "flyingrobots/geordi#3",
                "sub_issues",
                "github"
            ]),
        ]
    );
    let receipt = run.receipt();
    let inputs = of(&receipt, "parley.receipt.inputs")[0]["inputs"]
        .as_array()
        .expect("inputs");
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[0]["path"], "github:issues");
    assert_eq!(inputs[1]["path"], "github:relationships");
    assert_ne!(inputs[0]["sha256"], inputs[1]["sha256"]);
    assert_valid(&lines);
}

#[test]
fn doctor_leaves_relationship_requests_off_by_default() {
    let fixture = Fixture::new(&relationship_state());
    let run = fixture.run_in("default", &["doctor", "--repo", "flyingrobots/geordi"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let requests = fs::read_to_string(fixture.dir.join("log")).expect("GitHub log");
    assert!(
        !requests.contains("/sub_issues") && !requests.contains("/dependencies/blocked_by"),
        "{requests}"
    );
    assert_valid(&run.stdout());
}

#[test]
fn doctor_relationships_rejects_partial_native_lists_without_drift_claims() {
    let state = changed_state(&relationship_state(), |state| {
        state["relationship_pages"] = json!({"blocked_by": {"flyingrobots/geordi#1": [
            ["flyingrobots/geordi#3"], ["flyingrobots/geordi#3"]
        ]}});
    });
    let fixture = Fixture::new(&state);
    let run = fixture.run_in(
        "duplicate",
        &["doctor", "--repo", "flyingrobots/geordi", "--relationships"],
    );
    assert_eq!(run.status(), 2, "{}", run.explain());
    let lines = run.stdout();
    assert_eq!(of(&lines, "taskalisk.doctor"), [] as [&Value; 0]);
    assert_eq!(of(&lines, "taskalisk.doctor.issue"), [] as [&Value; 0]);
    assert!(run.stderr().iter().any(|line| {
        line["code"] == "gh.response_invalid"
            && line["retryable"] == true
            && line["remedy"]
                .as_str()
                .is_some_and(|message| message.contains("rerun"))
            && line["problem"]
                .as_str()
                .is_some_and(|message| message.contains("listed twice"))
    }));
    let receipt = run.receipt();
    let inputs = of(&receipt, "parley.receipt.inputs")[0];
    assert!(inputs["inputs"][0]["sha256"].is_string());
    assert_eq!(inputs["inputs"][1]["error"], "input.unreadable");
    assert!(inputs.get("inv").is_none());
    assert_valid(&run.stderr());
}

#[test]
fn doctor_relationships_rejects_malformed_repository_urls() {
    for (case, url) in [
        ("relative", "repos/flyingrobots/geordi"),
        (
            "signed-port",
            "https://api.github.com:+443/repos/flyingrobots/geordi",
        ),
        (
            "dot-segment",
            "https://api.github.com/repos/flyingrobots/..",
        ),
    ] {
        let state = changed_state(&relationship_state(), |state| {
            state["relationship_pages"] = json!({"blocked_by": {"flyingrobots/geordi#1": [
                ["flyingrobots/geordi#3"],
                [{"number": 2, "repository_url": url}]
            ]}});
        });
        let fixture = Fixture::new(&state);
        let run = fixture.run_in(
            case,
            &["doctor", "--repo", "flyingrobots/geordi", "--relationships"],
        );
        assert_eq!(run.status(), 2, "{}", run.explain());
        let lines = run.stdout();
        assert_eq!(of(&lines, "taskalisk.doctor"), [] as [&Value; 0]);
        assert_eq!(of(&lines, "taskalisk.doctor.issue"), [] as [&Value; 0]);
        let receipt = run.receipt();
        let inputs = of(&receipt, "parley.receipt.inputs")[0];
        assert_eq!(inputs["inputs"][1]["error"], "input.unreadable");
        assert!(inputs.get("inv").is_none());
        assert!(
            run.stderr().iter().any(|line| {
                line["code"] == "gh.response_invalid" && line["retryable"] == false
            })
        );
    }
}

#[test]
fn doctor_relationships_preserves_cross_repository_targets_and_strict_warning_status() {
    let state = changed_state(&relationship_state(), |state| {
        state["relationship_pages"] = json!({"blocked_by": {"flyingrobots/geordi#1": [[
            {"number": 3, "repository_url": "https://github.example.com:8443/api/v3/repos/another/other"}
        ]]}});
    });
    let fixture = Fixture::new(&state);
    let run = fixture.run_in(
        "other",
        &[
            "doctor",
            "--repo",
            "flyingrobots/geordi",
            "--relationships",
            "--strict",
        ],
    );
    assert_eq!(run.status(), 1, "{}", run.explain());
    let lines = run.stdout();
    assert!(of(&lines, "taskalisk.doctor.issue").iter().any(|row| {
        row["subject"] == "flyingrobots/geordi#1"
            && row["findings"]
                .as_array()
                .expect("findings")
                .iter()
                .any(|finding| {
                    finding["code"] == "taskalisk.relationship-drift"
                        && finding["concerns"] == "another/other#3"
                        && finding["detail"]["side"] == "github"
                })
    }));
    let requests = fs::read_to_string(fixture.dir.join("log")).expect("GitHub log");
    assert!(!requests.contains("repos/another/other"), "{requests}");
    assert_valid(&lines);
}

/// `plan --explain` writes no build artifact (flyingrobots/taskalisk#234),
/// so its receipt declares none: the declared effects are the ones the run
/// may perform.
#[test]
fn explain_declares_and_writes_no_build_artifact() {
    let fixture = Fixture::new(RICH_STATE);
    let run = fixture.plan(&["--explain", "flyingrobots/geordi#4"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let out = run.stdout();
    assert_eq!(
        of(&out, "taskalisk.explanation").len(),
        1,
        "{}",
        run.explain()
    );
    assert!(
        of(&out, "taskalisk.artifact").is_empty(),
        "{}",
        run.explain()
    );
    let writes = run.receipt()[0]["effects"]["writes"].clone();
    assert_eq!(writes, json!([]), "declared writes: {writes}");
    let dirs: Vec<PathBuf> = fs::read_dir(run.cwd.join(".parley/receipts"))
        .expect("the receipts")
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.is_dir())
        .collect();
    assert!(
        dirs.is_empty(),
        "an explanation wrote beside its receipt: {dirs:?}"
    );
}

/// `plan --explain` on a graph with an error finding has no explanation to
/// give and prints the plan instead (flyingrobots/taskalisk#269). That
/// fallback is reached only by a plan that is not `ok`: every error finding
/// but X3 both withholds the explanation and makes the plan not `ok`. It
/// writes and declares no build artifact.
#[test]
fn explain_that_falls_back_to_the_plan_writes_no_build_artifact() {
    let fixture = Fixture::new(&changed_state(PLAN_STATE, |state| {
        state["issues"]["flyingrobots/echo#5"]["body"] = json!(concat!(
            "```yaml\n.dag: issue-dag/2\n.id: flyingrobots/echo#5\n.kind: task\n.type: feature\n",
            ".blocked_by: [flyingrobots/geordi#2]\n```\n"
        ));
    }));
    let run = fixture.plan(&[
        "--root",
        "flyingrobots/geordi#9",
        "--explain",
        "flyingrobots/echo#5",
    ]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let out = run.stdout();
    assert_valid(&out);
    assert!(
        of(&out, "taskalisk.explanation").is_empty(),
        "{}",
        run.explain()
    );
    let plan = of(&out, "taskalisk.plan");
    assert_eq!(plan.len(), 1, "{}", run.explain());
    assert_eq!(plan[0]["ok"], false);
    assert!(
        of(&out, "taskalisk.artifact").is_empty(),
        "{}",
        run.explain()
    );
    let writes = run.receipt()[0]["effects"]["writes"].clone();
    assert_eq!(writes, json!([]), "declared writes: {writes}");
    let dirs: Vec<PathBuf> = fs::read_dir(run.cwd.join(".parley/receipts"))
        .expect("the receipts")
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.is_dir())
        .collect();
    assert!(
        dirs.is_empty(),
        "a fallback plan wrote beside its receipt: {dirs:?}"
    );
}

#[test]
fn explain_traces_open_blockers_and_their_frontmatter_evidence() {
    let fixture = Fixture::new(RICH_STATE);
    let run = fixture.plan(&["--explain", "flyingrobots/geordi#4"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let explained = of(&lines, "taskalisk.explanation")[0];
    assert_eq!(explained["status"], "blocked");
    assert_eq!(explained["on_frontier"], false);
    assert_eq!(explained["in_batch"], false);
    assert_eq!(
        explained["frontier_blockers"],
        json!(["flyingrobots/echo#5"])
    );
    let edges = explained["blocker_edges"]
        .as_array()
        .expect("blocker edges");
    assert!(
        edges
            .iter()
            .any(|edge| edge["from"] == "flyingrobots/echo#5"
                && edge["to"] == "flyingrobots/geordi#1"
                && edge["evidence"]
                    == "frontmatter: flyingrobots/geordi#1 .blocked_by flyingrobots/echo#5")
    );
    assert!(
        edges
            .iter()
            .any(|edge| edge["to"] == "flyingrobots/geordi#4")
    );
    assert_valid(&lines);
}

#[test]
fn explain_names_the_batch_member_and_hierarchical_hold_that_prevented_selection() {
    let fixture = Fixture::new(RICH_STATE);
    let blocked = fixture.plan(&["--explain", "flyingrobots/echo#5"]);
    assert_eq!(blocked.status(), 0, "{}", blocked.explain());
    let lines = blocked.stdout();
    let explained = of(&lines, "taskalisk.explanation")[0];
    assert_eq!(explained["status"], "holds_conflict");
    assert_eq!(explained["on_frontier"], true);
    assert_eq!(explained["in_batch"], false);
    assert_eq!(
        explained["hold_conflicts"],
        json!([{
            "key": "docs/", "held_key": "docs/plans/", "holder": "flyingrobots/geordi#3"
        }])
    );
    assert_valid(&lines);

    let selected = fixture.plan(&["--explain", "flyingrobots/geordi#3"]);
    assert_eq!(selected.status(), 0, "{}", selected.explain());
    let lines = selected.stdout();
    let explained = of(&lines, "taskalisk.explanation")[0];
    assert_eq!(explained["status"], "selected");
    assert_eq!(explained["on_frontier"], true);
    assert_eq!(explained["in_batch"], true);
    assert_valid(&lines);
}

#[test]
fn explain_classifies_other_issue_kinds_and_an_unknown_reference() {
    let fixture = Fixture::new(RICH_STATE);
    for (reference, status, exit) in [
        ("flyingrobots/geordi#9", "container", 0),
        ("flyingrobots/bunny#110", "opaque", 0),
        ("flyingrobots/bunny#7", "closed", 0),
        ("flyingrobots/geordi#40", "unmodeled", 0),
        ("flyingrobots/geordi#10000", "unknown", 1),
    ] {
        let run = fixture.plan(&["--explain", reference]);
        assert_eq!(run.status(), exit, "{}", run.explain());
        let lines = run.stdout();
        let explained = of(&lines, "taskalisk.explanation")[0];
        assert_eq!(explained["issue"], reference);
        assert_eq!(explained["status"], status);
        assert_valid(&lines);
    }
}

#[test]
fn explain_reports_semaphore_capacity_and_the_selected_claimant() {
    let state = changed_state(RICH_STATE, |state| {
        let issue = &mut state["issues"]["flyingrobots/echo#5"]["body"];
        *issue = json!(
            issue
                .as_str()
                .expect("body")
                .replace(".holds: [docs/]", ".holds: [other/]")
        );
    });
    let fixture = Fixture::new(&state);
    let run = fixture.plan(&[
        "--explain",
        "flyingrobots/echo#5",
        "--sem-capacity",
        "gpu=1",
    ]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let explained = of(&lines, "taskalisk.explanation")[0];
    assert_eq!(explained["status"], "semaphore_full");
    assert_eq!(
        explained["semaphore_conflicts"],
        json!([{
            "name": "gpu", "capacity": 1, "requested": 1,
            "holders": [{"issue": "flyingrobots/geordi#3", "slots": 1}]
        }])
    );
    assert_valid(&lines);
}

#[test]
fn explain_sees_a_closed_issue_outside_the_graph_without_disclosing_its_body() {
    let state = changed_state(RICH_STATE, |state| {
        let issue = &mut state["issues"]["flyingrobots/geordi#40"];
        issue["state"] = json!("closed");
        issue["body"] = json!("private fixture body that must not reach the receipt");
    });
    let fixture = Fixture::new(&state);
    let run = fixture.plan(&["--explain", "flyingrobots/geordi#40"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    assert_eq!(of(&lines, "taskalisk.explanation")[0]["status"], "closed");
    assert!(
        !run.receipt()
            .iter()
            .any(|entry| entry.to_string().contains("private fixture body"))
    );
    assert_valid(&lines);
}

#[test]
fn explain_names_the_explicit_status_that_holds_a_ready_task_from_dispatch() {
    let state = changed_state(RICH_STATE, |state| {
        let issue = &mut state["issues"]["flyingrobots/echo#5"]["body"];
        *issue = json!(
            issue
                .as_str()
                .expect("body")
                .replace(".holds: [docs/]", ".holds: [docs/]\n.status: blocked")
        );
    });
    let fixture = Fixture::new(&state);
    let run = fixture.plan(&["--explain", "flyingrobots/echo#5"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let explained = of(&lines, "taskalisk.explanation")[0];
    assert_eq!(explained["status"], "not_dispatchable");
    assert_eq!(explained["on_frontier"], true);
    assert_eq!(explained["in_batch"], false);
    assert_eq!(explained["dispatch_hold"], "status_blocked");
    assert_valid(&lines);
}

#[test]
fn explain_records_a_transferred_lookup_without_assigning_its_state_to_the_old_id() {
    let state = changed_state(RICH_STATE, |state| {
        state["moved"] = json!({"flyingrobots/geordi#10000": "flyingrobots/bunny#7"});
    });
    let fixture = Fixture::new(&state);
    let subject = "flyingrobots/geordi#10000";
    let run = fixture.plan(&["--explain", subject]);
    assert_eq!(run.status(), 1, "{}", run.explain());
    assert_eq!(
        of(&run.stdout(), "taskalisk.explanation")[0]["status"],
        "unknown"
    );
    let receipt = run.receipt();
    let observed = receipt
        .iter()
        .filter_map(|entry| entry["detail"]["issues"].as_array())
        .flatten()
        .find(|issue| issue["id"] == subject)
        .expect("recorded lookup");
    assert_eq!(observed, &json!({"id": subject, "lookup": "transferred"}));
    assert_valid(&receipt);
}

const CREATE_BODY: &str = "```yaml\n.dag: issue-dag/2\n.kind: task\n.type: feature\n.blocked_by: []\n```\n\n## Outcome\n\nA new task.\n";

fn create_task(fixture: &Fixture, approval: Option<&str>) -> Run {
    let draft = fixture.dir.join("task.md");
    let mut args = vec![
        "create",
        "--repo",
        "flyingrobots/geordi",
        "--title",
        "Add one task",
        "--body-file",
        draft.to_str().expect("draft path"),
    ];
    if let Some(digest) = approval {
        args.extend(["--approve", digest]);
    }
    fixture.run_in("create", &args)
}

#[test]
fn create_previews_the_exact_task_before_making_any_github_request() {
    let fixture = Fixture::new(RICH_STATE);
    fs::write(fixture.dir.join("task.md"), CREATE_BODY).expect("draft");
    let run = create_task(&fixture, None);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let stdout = run.stdout();
    let preview = of(&stdout, "taskalisk.create")[0];
    assert_eq!(preview["status"], "approval_required");
    assert_eq!(preview["repository"], "flyingrobots/geordi");
    assert_eq!(preview["title"], "Add one task");
    assert_eq!(preview["body"], CREATE_BODY);
    assert_eq!(preview["approval"].as_str().expect("approval").len(), 64);
    assert!(
        !run.receipt()
            .iter()
            .any(|line| line.to_string().contains("A new task")),
        "draft prose reached the receipt"
    );
    assert_eq!(
        fs::read_to_string(fixture.dir.join("log")).expect("GitHub log"),
        ""
    );
    assert_valid(&stdout);
}

#[test]
fn approved_creation_uses_githubs_assigned_issue_even_when_another_issue_arrives() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        state["create_interleave"] = json!(true);
    }));
    fs::write(fixture.dir.join("task.md"), CREATE_BODY).expect("draft");
    let preview = create_task(&fixture, None);
    let output = preview.stdout();
    let digest = of(&output, "taskalisk.create")[0]["approval"]
        .as_str()
        .expect("digest");
    let applied = create_task(&fixture, Some(digest));
    assert_eq!(applied.status(), 0, "{}", applied.explain());
    let lines = applied.stdout();
    let result = of(&lines, "taskalisk.create")[0];
    assert_eq!(result["status"], "created");
    let issue = result["issue"].as_str().expect("assigned issue");
    let stored = parse_state(&fixture);
    assert_eq!(stored["issues"][issue]["title"], "Add one task");
    let expected = CREATE_BODY.replace(
        ".dag: issue-dag/2",
        &format!(".dag: issue-dag/2\n.id: {issue}"),
    );
    assert_eq!(stored["issues"][issue]["body"], expected);
    let other = stored["issues"]
        .as_object()
        .expect("issues")
        .values()
        .find(|issue| issue["title"] == "Concurrent task")
        .expect("other issue");
    assert_eq!(other["body"], "somebody else's body");
    assert_valid(&lines);
}

fn parse_state(fixture: &Fixture) -> Value {
    serde_json::from_slice(&fs::read(fixture.dir.join("state.json")).expect("fixture state"))
        .expect("JSON state")
}

#[test]
fn changed_approval_does_not_contact_github() {
    let fixture = Fixture::new(RICH_STATE);
    let body = fixture.dir.join("task.md");
    fs::write(&body, CREATE_BODY).expect("draft");
    let preview = create_task(&fixture, None);
    let output = preview.stdout();
    let digest = of(&output, "taskalisk.create")[0]["approval"]
        .as_str()
        .expect("digest");
    fs::write(body, CREATE_BODY.replace("A new task", "A different task")).expect("edited draft");
    let applied = create_task(&fixture, Some(digest));
    assert_eq!(applied.status(), 2, "{}", applied.explain());
    assert_eq!(applied.stderr()[0]["code"], "create.approval_mismatch");
    assert_eq!(
        fs::read_to_string(fixture.dir.join("log")).expect("GitHub log"),
        ""
    );
}

#[test]
fn a_failed_completion_names_the_created_issue_and_preserves_the_draft() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        state["patch_fail"] = json!(true);
    }));
    fs::write(fixture.dir.join("task.md"), CREATE_BODY).expect("draft");
    let preview = create_task(&fixture, None);
    let output = preview.stdout();
    let digest = of(&output, "taskalisk.create")[0]["approval"]
        .as_str()
        .expect("digest");
    let applied = create_task(&fixture, Some(digest));
    assert_eq!(applied.status(), 2, "{}", applied.explain());
    let errors = applied.stderr();
    assert_eq!(errors[0]["code"], "create.incomplete");
    assert_eq!(errors[0]["retryable"], false);
    let id = errors[0]["detail"]["issue"]
        .as_str()
        .expect("created issue");
    assert_eq!(parse_state(&fixture)["issues"][id]["body"], CREATE_BODY);
    assert_valid(&errors);
}

#[test]
fn a_writer_without_repository_access_cannot_apply_the_approval() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        state["writer"] = json!({"login": "stranger", "type": "User"});
    }));
    fs::write(fixture.dir.join("task.md"), CREATE_BODY).expect("draft");
    let preview = create_task(&fixture, None);
    let output = preview.stdout();
    let digest = of(&output, "taskalisk.create")[0]["approval"]
        .as_str()
        .expect("digest");
    let applied = create_task(&fixture, Some(digest));
    assert_eq!(applied.status(), 2, "{}", applied.explain());
    assert_eq!(applied.stderr()[0]["code"], "create.writer_unverified");
    let requests = fs::read_to_string(fixture.dir.join("log")).expect("GitHub log");
    assert!(!requests.contains("POST"), "{requests}");
}

#[test]
fn creation_does_not_overwrite_an_intervening_edit_on_the_new_issue() {
    let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
        state["edit_on_get"] = json!({
            "issue": "flyingrobots/geordi#111", "read": 1, "set": {"body": "Newer edits"}
        });
    }));
    fs::write(fixture.dir.join("task.md"), CREATE_BODY).expect("draft");
    let preview = create_task(&fixture, None);
    let output = preview.stdout();
    let digest = of(&output, "taskalisk.create")[0]["approval"]
        .as_str()
        .expect("digest");
    let applied = create_task(&fixture, Some(digest));
    assert_eq!(applied.status(), 2, "{}", applied.explain());
    let errors = applied.stderr();
    assert_eq!(errors[0]["code"], "create.incomplete");
    assert_eq!(errors[0]["detail"]["issue"], "flyingrobots/geordi#111");
    assert_eq!(
        parse_state(&fixture)["issues"]["flyingrobots/geordi#111"]["body"],
        "Newer edits"
    );
    let requests = fs::read_to_string(fixture.dir.join("log")).expect("GitHub log");
    assert!(!requests.contains("PATCH"), "{requests}");
}

#[test]
fn different_create_titles_produce_distinct_receipt_invocations() {
    let fixture = Fixture::new(RICH_STATE);
    let draft = fixture.dir.join("task.md");
    fs::write(&draft, CREATE_BODY).expect("draft");
    let invocation = |title| {
        let run = fixture.run_in(
            "title-approval",
            &[
                "create",
                "--repo",
                "flyingrobots/geordi",
                "--title",
                title,
                "--body-file",
                draft.to_str().expect("draft path"),
            ],
        );
        assert_eq!(run.status(), 0, "{}", run.explain());
        let receipt = run.receipt();
        let inv = of(&receipt, "parley.receipt.inputs")[0]["inv"]
            .as_str()
            .expect("invocation identity");
        inv.to_owned()
    };
    assert_ne!(
        invocation("First task title"),
        invocation("Second task title")
    );
}

#[test]
fn create_human_preview_distinguishes_control_characters_from_literal_escapes() {
    let fixture = Fixture::new(RICH_STATE);
    let draft = fixture.dir.join("task.md");
    let review = |description| {
        fs::write(&draft, CREATE_BODY.replace("A new task.", description)).expect("draft");
        let run = fixture.run_in(
            "human-preview",
            &[
                "create",
                "--repo",
                "flyingrobots/geordi",
                "--title",
                "A new task",
                "--body-file",
                draft.to_str().expect("draft path"),
                "--human",
            ],
        );
        assert_eq!(run.status(), 0, "{}", run.explain());
        run.text()
            .lines()
            .find(|line| line.contains("Review fixture"))
            .expect("preview body")
            .to_owned()
    };
    assert_ne!(
        review("Review fixture.\tDone"),
        review(r"Review fixture.\u0009Done")
    );
}

#[test]
fn create_refuses_a_secret_in_the_canonical_draft_path_before_writing_a_receipt() {
    let fixture = Fixture::new(RICH_STATE);
    let secret = "synthetic-gh-secret-only-in-the-symlink-target";
    let target = fixture.dir.join(secret);
    let draft = fixture.dir.join("task.md");
    fs::write(&target, CREATE_BODY).expect("draft");
    std::os::unix::fs::symlink(&target, &draft).expect("draft symlink");
    let cwd = fixture.dir.join("secret-path");
    fs::create_dir(&cwd).expect("workspace");
    let output = fixture
        .command(Path::new(env!("CARGO_BIN_EXE_taskalisk")), &cwd)
        .env("GH_TOKEN", secret)
        .args([
            "create",
            "--repo",
            "flyingrobots/geordi",
            "--title",
            "A new task",
            "--body-file",
            draft.to_str().expect("draft path"),
        ])
        .output()
        .expect("taskalisk");
    let run = Run { output, cwd };
    assert_eq!(run.status(), 3, "{}", run.explain());
    assert_eq!(run.stderr()[0]["code"], "startup.secret_in_path");
    assert_eq!(run.receipts().len(), 0);
    assert!(!run.explain().contains(secret));
}

#[test]
fn create_help_describes_the_actual_result_and_error_schemas() {
    let fixture = Fixture::new(RICH_STATE);
    let run = fixture.run_in("creation-help", &["create", "--help"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let output = run.stdout();
    let help = output
        .iter()
        .find(|line| line["event"] == "command")
        .expect("command help");
    for (id, version) in [
        ("taskalisk.create", "1.0.0"),
        ("taskalisk.create_inventory", "1.0.0"),
        ("parley.error", "2.0.0"),
        ("parley.startup.failed", "1.0.0"),
    ] {
        assert!(
            help["emits"]
                .as_array()
                .expect("emits")
                .contains(&json!({"id": id, "version": version}))
        );
        assert!(output.iter().any(|line| line["event"] == "schema"
            && line["id"] == id
            && line["version"] == version));
    }
    let reads = help["effects"]["reads"].as_array().expect("effects.reads");
    let writes = help["effects"]["writes"]
        .as_array()
        .expect("effects.writes");
    for expected_read in [
        "body file",
        "github:authenticated account and repository permissions",
        "github:new issue body",
        "github:repository metadata (with --collect-inventory)",
        "github:repository issues (with --collect-inventory)",
        "inventory capture file (with --from-inventory)",
    ] {
        assert!(
            reads.contains(&json!(expected_read)),
            "missing read effect {expected_read:?} in {reads:?}"
        );
    }
    for expected_write in [
        "github:new issue",
        "github:new issue body",
        "inventory capture file (with --capture-inventory)",
    ] {
        assert!(
            writes.contains(&json!(expected_write)),
            "missing write effect {expected_write:?} in {writes:?}"
        );
    }
    assert_valid(&output);
}

#[test]
fn create_receipts_do_not_retain_draft_text_echoed_by_a_failed_request() {
    const MARKER: &str = "confidential draft fragment for this test";
    for (path, expected) in [
        ("repos/flyingrobots/geordi/issues", "create.unconfirmed"),
        ("repos/flyingrobots/geordi/issues/111", "create.incomplete"),
    ] {
        let fixture = Fixture::new(&changed_state(RICH_STATE, |state| {
            state["fail_paths"] =
                json!({(path): format!("gh: rejected the draft containing {MARKER}")});
        }));
        let body = CREATE_BODY.replace("A new task.", MARKER);
        fs::write(fixture.dir.join("task.md"), body).expect("draft");
        let preview = create_task(&fixture, None);
        let output = preview.stdout();
        let digest = of(&output, "taskalisk.create")[0]["approval"]
            .as_str()
            .expect("digest");
        let applied = create_task(&fixture, Some(digest));
        assert_eq!(applied.status(), 2, "{}", applied.explain());
        assert_eq!(applied.stderr()[0]["code"], expected);
        assert!(!applied.explain().contains(MARKER));
        assert!(
            !applied
                .receipt()
                .iter()
                .any(|line| line.to_string().contains(MARKER))
        );
    }
}

fn repository_move_state() -> String {
    let issue = |id: u32, repo: &str, state: &str, kind: &str, fields: &str| {
        json!({
            "id": id, "title": "Fixture", "state": state, "author": "flyingrobots",
            "state_reason": (state == "closed").then_some("completed"),
            "body": format!("```yaml\n.dag: issue-dag/2\n.id: {repo}#{id}\n.kind: {kind}\n{fields}\n```\n"),
        })
    };
    json!({
        "home": HOME,
        "issues": {
            "flyingrobots/geordi#1": issue(1, HOME, "open", "task", ".type: feature\n.blocked_by: [flyingrobots/closed#2, foreign/unread#9]"),
            "flyingrobots/closed#2": issue(2, "flyingrobots/closed", "closed", "task", ".type: feature\n.blocked_by: [flyingrobots/archive#3]"),
            "flyingrobots/archive#3": issue(3, "flyingrobots/archive", "closed", "task", ".type: feature\n.blocked_by: []"),
            "flyingrobots/geordi#4": issue(4, HOME, "open", "container", ".children: [flyingrobots/reused#5, flyingrobots/hidden#6, flyingrobots/down#7, flyingrobots/novel#8]"),
            "flyingrobots/reused#5": issue(5, "flyingrobots/reused", "open", "task", ".type: feature\n.blocked_by: []"),
            "flyingrobots/hidden#6": issue(6, "flyingrobots/hidden", "open", "task", ".type: feature\n.blocked_by: []"),
            "flyingrobots/down#7": issue(7, "flyingrobots/down", "open", "task", ".type: feature\n.blocked_by: []"),
            "flyingrobots/novel#8": issue(8, "flyingrobots/novel", "open", "task", ".type: feature\n.blocked_by: []"),
        },
        "repository_identities": {
            "flyingrobots/geordi": {"full_name": HOME, "id": 100},
            "flyingrobots/closed": {"full_name": "flyingrobots/closed", "id": 200},
            "flyingrobots/archive": {"full_name": "flyingrobots/archive", "id": 300},
            "flyingrobots/reused": {"full_name": "flyingrobots/reused", "id": 500},
            "flyingrobots/hidden": {"full_name": "flyingrobots/hidden", "id": 600},
            "flyingrobots/down": {"full_name": "flyingrobots/down", "id": 700},
        },
        "fail_paths": {"repos/flyingrobots/novel": "gh: Service unavailable (HTTP 503)"}
    })
    .to_string()
}

fn repository_move_bundle(capture: &Fixture) -> PathBuf {
    let plan = capture.plan(&["--capture-bundle"]);
    let receipt = plan.stdout();
    Path::new(receipt[0]["paths"]["receipt"].as_str().expect("receipt"))
        .with_extension("")
        .join("bundle.json")
}

#[test]
fn doctor_repository_moves_preserves_identity_and_read_scope() {
    let before = repository_move_state();
    let capture = Fixture::new(&before);
    let bundle = repository_move_bundle(&capture);
    let bundle = bundle.to_str().expect("bundle path");
    let args = [
        "doctor",
        "--repo",
        HOME,
        "--repository-moves",
        "--bundle",
        bundle,
    ];
    let baseline = capture.run_in("baseline", &args);
    assert_eq!(baseline.status(), 0, "{}", baseline.explain());
    assert_valid(&baseline.stdout());

    let after = changed_state(&before, |state| {
        state["repository_identities"]["flyingrobots/archive"]["full_name"] =
            json!("new-owner/archive");
        state["repository_identities"]["flyingrobots/reused"]["id"] = json!(501);
        state["repository_identities"]["flyingrobots/novel"] =
            json!({"full_name":"flyingrobots/novel","id":800});
        state["fail_paths"] = json!({
            "repos/flyingrobots/hidden": "gh: Not Found (HTTP 404)",
            "repos/flyingrobots/down": "gh: Service unavailable (HTTP 503)"
        });
    });
    let fixture = Fixture::new(&after);
    let baseline_file = fixture.dir.join("baseline.jsonl");
    fs::write(&baseline_file, baseline.text()).expect("baseline output");
    let compare = [
        "doctor",
        "--repo",
        HOME,
        "--repository-moves",
        "--bundle",
        bundle,
        "--repository-baseline",
        baseline_file.to_str().expect("baseline path"),
    ];
    let run = fixture.run_in("compare", &compare);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let output = run.stdout();
    assert_valid(&output);
    let reports = of(&output, "taskalisk.doctor.repositories");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0]["discovery"], "captured");
    assert_eq!(reports[0]["discovery_complete"], true);
    let rows = reports[0]["repositories"]
        .as_array()
        .expect("repository rows");
    let row = |name: &str| {
        rows.iter()
            .find(|row| row["requested"] == name)
            .unwrap_or_else(|| panic!("missing {name}: {rows:?}"))
    };
    for (name, status) in [
        (HOME, "unchanged"),
        ("flyingrobots/archive", "verified_move"),
        ("flyingrobots/reused", "old_name_reused"),
        ("flyingrobots/hidden", "ambiguous_absence"),
        ("flyingrobots/down", "unavailable"),
        ("flyingrobots/novel", "missing_baseline"),
        ("foreign/unread", "out_of_scope"),
    ] {
        assert_eq!(row(name)["status"], status, "{name}: {}", row(name));
    }
    let moved = row("flyingrobots/archive");
    assert_eq!(moved["expected_id"], 300);
    assert_eq!(moved["observed_id"], 300);
    assert_eq!(moved["canonical"], "new-owner/archive");
    assert!(moved["locations"].as_array().expect("locations").contains(
        &json!({"issue":"flyingrobots/closed#2","field":".blocked_by","reference":"flyingrobots/archive#3"})
    ));
    assert!(row("flyingrobots/reused")["locations"].as_array().expect("locations").contains(
        &json!({"issue":"flyingrobots/geordi#4","field":".children","reference":"flyingrobots/reused#5"})
    ));
    assert_move_diagnostic_reads_only_scoped_metadata(&fixture);
    assert_eq!(
        fs::read_to_string(fixture.dir.join("state.json")).expect("state"),
        after
    );
    let human = fixture.run_in("human", &[compare.as_slice(), &["--human"]].concat());
    assert_eq!(human.status(), 0, "{}", human.explain());
    assert!(
        human
            .text()
            .contains("flyingrobots/closed#2 .blocked_by contains flyingrobots/archive#3")
    );
}

fn assert_move_diagnostic_reads_only_scoped_metadata(fixture: &Fixture) {
    let requests = fs::read_to_string(fixture.dir.join("log")).expect("GitHub log");
    for forbidden in [
        "foreign/unread",
        "new-owner/archive",
        "new-owner/novel",
        "mutation",
        "PATCH",
        "DELETE",
        "POST",
    ] {
        assert!(!requests.contains(forbidden), "{forbidden}: {requests}");
    }
    for line in requests.lines() {
        let request: Vec<String> = serde_json::from_str(line).expect("GitHub invocation");
        assert_eq!(
            request.len(),
            2,
            "the diagnostic reads only metadata: {line}"
        );
        assert_eq!(request[0], "api");
        assert!(
            request[1].starts_with("repos/") && !request[1].contains("/issues"),
            "{line}"
        );
    }
    assert_eq!(
        requests.matches("repos/flyingrobots/archive\"").count(),
        1,
        "{requests}"
    );
}

#[test]
fn doctor_repository_moves_does_not_follow_a_moved_home_into_issue_reads() {
    let state = changed_state(&repository_move_state(), |state| {
        state["repository_identities"][HOME]["full_name"] = json!("another-owner/moved");
    });
    let fixture = Fixture::new(&state);
    let run = fixture.run_in(
        "moved-home",
        &["doctor", "--repo", HOME, "--repository-moves"],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    let output = run.stdout();
    assert_valid(&output);
    let report = of(&output, "taskalisk.doctor.repositories")[0];
    assert_eq!(report["discovery_complete"], false);
    assert_eq!(report["discovery"], "no_capture");
    assert_eq!(report["repositories"][0]["status"], "missing_baseline");
    assert_eq!(
        report["repositories"][0]["canonical"],
        "another-owner/moved"
    );
    assert_eq!(
        fs::read_to_string(fixture.dir.join("log")).expect("GitHub log"),
        "[\"api\", \"repos/flyingrobots/geordi\"]\n"
    );
}

#[test]
fn doctor_repository_moves_refuses_an_invalid_baseline_without_github_reads() {
    let fixture = Fixture::new(&repository_move_state());
    let baseline = fixture.dir.join("baseline.jsonl");
    let inconsistent = json!({
        "event": "doctor.repositories",
        "_schema": {"id":"taskalisk.doctor.repositories","version":"1.0.0"},
        "provider": "github",
        "t": 1,
        "seq": 1,
        "run": "fixture",
        "home": HOME,
        "discovery_complete": true,
        "discovery": "captured",
        "repositories": [
            {"requested":HOME,"canonical":HOME,"status":"unchanged","expected_id":99,"observed_id":100,"locations":[]}
        ],
    }).to_string();
    let valid = inconsistent.replace("\"expected_id\":99", "\"expected_id\":100");
    let unknown = valid.replace("\"status\":\"unchanged\"", "\"status\":\"unknown\"");
    let duplicate = valid.replace(
        "\"expected_id\":100",
        "\"expected_id\":99,\"expected_id\":100",
    );
    let mut no_home: Value = serde_json::from_str(&valid).expect("valid fixture");
    no_home["repositories"] = json!([]);
    let mut no_capture: Value = serde_json::from_str(&valid).expect("valid fixture");
    no_capture["discovery"] = json!("no_capture");
    no_capture["discovery_complete"] = json!(false);
    no_capture["repositories"][0]["locations"] = json!([
        {"issue":"flyingrobots/geordi#1","field":".id","reference":"flyingrobots/geordi#1"}
    ]);
    for invalid in [
        inconsistent,
        unknown,
        duplicate,
        no_home.to_string(),
        no_capture.to_string(),
    ] {
        fs::write(&baseline, invalid).expect("invalid baseline");
        let run = fixture.run_in(
            "invalid-baseline",
            &[
                "doctor",
                "--repo",
                HOME,
                "--repository-moves",
                "--repository-baseline",
                baseline.to_str().expect("baseline path"),
            ],
        );
        assert_eq!(run.status(), 2, "{}", run.explain());
        assert_eq!(
            of(&run.stderr(), "parley.error")[0]["code"],
            "doctor.repository_baseline_invalid"
        );
        assert_valid(&run.stderr());
    }
    assert_eq!(
        fs::read_to_string(fixture.dir.join("log")).expect("GitHub log"),
        ""
    );
}

#[test]
fn doctor_repository_moves_keeps_trusted_locations_when_capture_is_partial() {
    let state = repository_move_state();
    let capture = Fixture::new(&state);
    let original = fs::read_to_string(repository_move_bundle(&capture)).expect("captured bundle");
    let without_pulls = changed_state(&original, |bundle| {
        bundle["observations"]["home_open_pull_requests"] =
            json!({"unavailable":"fixture PR outage"});
    });
    let without_issue = changed_state(&without_pulls, |bundle| {
        bundle["observations"]["issues"]["flyingrobots/archive#3"] =
            json!({"unavailable":"fixture issue outage"});
    });
    for (bundle, coverage) in [
        (without_pulls, "captured"),
        (without_issue, "capture_incomplete"),
    ] {
        let fixture = Fixture::new(&state);
        let path = fixture.dir.join("bundle.json");
        fs::write(&path, bundle).expect("bundle");
        let run = fixture.run_in(
            "moves",
            &[
                "doctor",
                "--repo",
                HOME,
                "--repository-moves",
                "--bundle",
                path.to_str().expect("path"),
            ],
        );
        assert_eq!(run.status(), 0, "{}", run.explain());
        let stdout = run.stdout();
        let report = of(&stdout, "taskalisk.doctor.repositories")[0];
        assert_eq!(report["discovery"], coverage, "{}", run.explain());
        let archive = report["repositories"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["requested"] == "flyingrobots/archive")
            .expect("archive row");
        assert!(archive["locations"].as_array().expect("locations").contains(&json!({
            "issue":"flyingrobots/closed#2", "field":".blocked_by", "reference":"flyingrobots/archive#3"
        })));
    }
}

#[test]
fn doctor_repository_moves_refuses_a_rejected_capture_before_metadata_reads() {
    let state = repository_move_state();
    let capture = Fixture::new(&state);
    let original = fs::read_to_string(repository_move_bundle(&capture)).expect("captured bundle");
    let unsupported = changed_state(&original, |bundle| {
        bundle["parameters"]["trust"]["policy"] = json!("unknown-policy");
    });
    let fixture = Fixture::new(&state);
    let path = fixture.dir.join("bundle.json");
    fs::write(&path, unsupported).expect("bundle");
    let run = fixture.run_in(
        "moves",
        &[
            "doctor",
            "--repo",
            HOME,
            "--repository-moves",
            "--bundle",
            path.to_str().expect("path"),
        ],
    );
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert_eq!(
        of(&run.stdout(), "taskalisk.doctor.repositories"),
        [] as [&Value; 0]
    );
    assert_eq!(
        fs::read_to_string(fixture.dir.join("log")).expect("GitHub log"),
        ""
    );
    assert_valid(&run.stderr());
}

/// The skill's result lines for `create`: `taskalisk.create` with `status`
/// `approval_required` (the draft and its `approval` digest), before any
/// GitHub request, or, approved, `created` (the `issue`).
#[test]
fn skill_claim_create_lines() {
    let fixture = Fixture::new(RICH_STATE);
    fs::write(fixture.dir.join("task.md"), CREATE_BODY).expect("draft");
    let preview = create_task(&fixture, None);
    assert_eq!(preview.status(), 0, "{}", preview.explain());
    let lines = preview.stdout();
    let results: Vec<&str> = lines
        .iter()
        .map(schema)
        .filter(|id| id.starts_with("taskalisk."))
        .collect();
    assert_eq!(results, ["taskalisk.create"], "{}", preview.explain());
    let draft = of(&lines, "taskalisk.create")[0];
    assert_eq!(draft["status"], "approval_required");
    assert_eq!(draft["repository"], "flyingrobots/geordi");
    assert_eq!(draft["title"], "Add one task");
    assert_eq!(draft["body"], CREATE_BODY);
    let digest = draft["approval"].as_str().expect("approval").to_owned();
    assert!(
        digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit()),
        "{digest}"
    );
    assert!(draft.get("issue").is_none(), "{draft}");
    assert_eq!(
        fs::read_to_string(fixture.dir.join("log")).expect("GitHub log"),
        ""
    );

    let applied = create_task(&fixture, Some(&digest));
    assert_eq!(applied.status(), 0, "{}", applied.explain());
    let lines = applied.stdout();
    let created = of(&lines, "taskalisk.create");
    assert_eq!(created.len(), 1, "{}", applied.explain());
    assert_eq!(created[0]["status"], "created");
    let issue = created[0]["issue"].as_str().expect("the issue");
    assert!(issue.starts_with("flyingrobots/geordi#"), "{issue}");
    assert_valid(&lines);
}

/// The skill's result lines for `execute --dry-run`: `taskalisk.preflight`
/// with the tasks it would start with the configured agent, the reason for
/// each exclusion, local branches with commits on no remote and worktrees
/// whose directory or branch is gone. It writes nothing to GitHub, and it
/// refuses (`preflight.*` errors) unless the operator settings configure the
/// sandbox and its broker; where no production sandbox exists it always
/// refuses.
#[test]
fn skill_claim_execute_dry_run_lines() {
    // Refused without the sandbox, and without its broker.
    for (settings, reason) in [
        (EXECUTOR_AGENT.to_owned(), "sandbox-not-configured"),
        (
            format!("{EXECUTOR_AGENT}{EXECUTOR_SANDBOX}"),
            "broker-not-configured",
        ),
    ] {
        let fixture = executor_fixture(|_| {}, None);
        fs::write(fixture.dir.join("operator/settings.toml"), settings)
            .expect("operator settings without a complete sandbox");
        let run = executor_preflight(&fixture, &["--approved-body", EXECUTOR_APPROVED_BODY]);
        assert_sandbox_refusal(&run, reason);
    }
    let fixture = recovery_fixture();
    let run = executor_preflight(
        &fixture,
        &[
            "--approve",
            EXECUTOR_ISSUE,
            "--approved-body",
            EXECUTOR_APPROVED_BODY,
        ],
    );
    if !cfg!(target_os = "macos") {
        assert_sandbox_refusal(&run, "platform-unsupported");
        return;
    }
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let results: Vec<&str> = lines
        .iter()
        .map(schema)
        .filter(|id| id.starts_with("taskalisk."))
        .collect();
    assert_eq!(results, ["taskalisk.preflight"], "{}", run.explain());
    let result = of(&lines, "taskalisk.preflight")[0];
    assert_eq!(result["selected"][0]["issue"], EXECUTOR_ISSUE, "{result}");
    assert_eq!(result["selected"][0]["agent"], "fixture-agent", "{result}");
    assert!(result["excluded"].is_array(), "{result}");
    assert_eq!(
        result["unpushed_branches"],
        json!([{"branch": "local-only", "commits": 1}]),
        "{result}"
    );
    let stale = result["stale_worktrees"]
        .as_array()
        .expect("stale worktrees");
    let reasons: Vec<&Value> = stale.iter().map(|w| &w["reasons"]).collect();
    assert_eq!(
        reasons,
        [&json!(["branch-missing"]), &json!(["directory-missing"])],
        "{result}"
    );

    // An excluded task carries its reason.
    let fixture = executor_fixture(
        |state| {
            state["issues"][EXECUTOR_ISSUE]["author"] = json!("stranger");
            state["issues"][EXECUTOR_ISSUE]["association"] = json!("NONE");
        },
        None,
    );
    let run = executor_preflight(&fixture, &["--approve", EXECUTOR_ISSUE]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let result = of(&lines, "taskalisk.preflight")[0];
    assert_eq!(result["selected"], json!([]), "{result}");
    assert!(
        result["excluded"]
            .as_array()
            .expect("excluded")
            .iter()
            .any(|row| row["issue"] == EXECUTOR_ISSUE && row["reason"] == "untrusted"),
        "{result}"
    );
}

/// The skill's result lines for `doctor`: `taskalisk.doctor` (`outcome`,
/// `errors`, `warnings`, `strict`, `ok`), then one `taskalisk.doctor.issue`
/// for each subject that has findings, with its `findings`;
/// `taskalisk.doctor.repositories` reports repository identity and never
/// approves an alias: it writes no setting and no GitHub state.
#[test]
fn skill_claim_doctor_lines() {
    let fixture = Fixture::new(RICH_STATE);
    let run = fixture.run_in("doctor", &["doctor", "--repo", HOME]);
    let lines = run.stdout();
    let results: Vec<&str> = lines
        .iter()
        .map(schema)
        .filter(|id| id.starts_with("taskalisk."))
        .collect();
    assert_eq!(
        results.first(),
        Some(&"taskalisk.doctor"),
        "{}",
        run.explain()
    );
    assert!(
        results[1..]
            .iter()
            .all(|id| *id == "taskalisk.doctor.issue"),
        "{results:?}"
    );
    let summary = of(&lines, "taskalisk.doctor")[0];
    for field in ["outcome", "errors", "warnings", "strict", "ok"] {
        assert!(summary.get(field).is_some(), "no {field}: {summary}");
    }
    let groups = of(&lines, "taskalisk.doctor.issue");
    assert!(
        !groups.is_empty(),
        "the fixture has findings: {}",
        run.explain()
    );
    let mut subjects = std::collections::BTreeSet::new();
    let mut counted = 0;
    for group in &groups {
        let findings = group["findings"].as_array().expect("findings");
        assert!(!findings.is_empty(), "a subject without findings: {group}");
        counted += findings.len();
        let subject = group["subject"].as_str().expect("a subject").to_owned();
        assert!(subjects.insert(subject), "a subject twice: {group}");
    }
    let total = summary["errors"].as_u64().expect("errors")
        + summary["warnings"].as_u64().expect("warnings");
    assert_eq!(
        u64::try_from(counted).expect("a count"),
        total,
        "{}",
        run.explain()
    );

    let state = repository_move_state();
    let fixture = Fixture::new(&state);
    let run = fixture.run_in("moves", &["doctor", "--repo", HOME, "--repository-moves"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let lines = run.stdout();
    let reports = of(&lines, "taskalisk.doctor.repositories");
    assert_eq!(reports.len(), 1, "{}", run.explain());
    assert!(reports[0]["repositories"].is_array(), "{}", reports[0]);
    let text = reports[0].to_string();
    assert!(
        !text.contains("approv"),
        "an approval in the report: {text}"
    );
    assert_eq!(
        fs::read_to_string(fixture.dir.join("state.json")).expect("state"),
        state,
        "GitHub state changed"
    );
    assert!(
        !fixture.dir.join("moves/.taskalisk").exists(),
        "a setting was written"
    );
}
