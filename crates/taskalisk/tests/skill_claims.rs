//! Each factual claim the Taskalisk skills make about the binary's output,
//! checked by running the binary (flyingrobots/taskalisk#261).
//!
//! A claim is marked in `skills/taskalisk/SKILL.md`,
//! `skills/taskalisk-execute/SKILL.md`, or `skills/taskalisk-explorer/SKILL.md` with an HTML comment,
//! `<!-- claim: ID -->`, placed at the end of the sentence or table row that
//! makes it, so the rendered text reads the same. `ID` is lower-case letters,
//! digits and `-`, and one claim may be marked in multiple skills. The test for
//! `ID` is the `#[test]` function `skill_claim_ID`, with each `-` written as `_`,
//! in one test file of this crate (`crates/taskalisk/tests/*.rs`): a claim
//! about one command is tested beside that command's other tests, with
//! their fixtures. A marked claim without that test fails
//! `every_marked_claim_has_a_test`, which lists every such claim as
//! unverified; a claim test whose claim is not marked fails
//! `every_claim_test_names_a_marked_claim`, and a claim tested in two files
//! fails `each_claim_is_tested_once`.
//!
//! A claim that holds only on one platform keeps one test, which checks the
//! claim there and its converse elsewhere (see `skill_claim_progress_macos`).
//!
//! Plans replay a saved bundle with reads disabled where they can; `--explain`
//! needs a live plan, so those runs use the fake `gh` (`tests/fake_gh.py`)
//! and a temporary git repository, as `tests/cli.rs` does.
#![cfg(unix)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use taskalisk::parley::{Run as Writer, Start};

mod fixture_executable;

const SKILLS: [&str; 3] = [
    "skills/taskalisk/SKILL.md",
    "skills/taskalisk-execute/SKILL.md",
    "skills/taskalisk-explorer/SKILL.md",
];

/// This file, read for its `skill_claim_*` tests.
const SOURCE: &str = include_str!("skill_claims.rs");

/// Each test file of this crate, by name, with its text.
fn test_sources() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut sources: Vec<(String, String)> = fs::read_dir(&dir)
        .expect("the tests directory")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|x| x == "rs"))
        .map(|path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .expect("a UTF-8 name")
                .to_owned();
            (name, fs::read_to_string(&path).expect("a test file"))
        })
        .collect();
    sources.sort();
    sources
}

/// Every claim ID with a `#[test] fn skill_claim_*` in any test file.
fn tested_anywhere() -> BTreeSet<String> {
    test_sources()
        .iter()
        .flat_map(|(_, text)| tested(text))
        .collect()
}

const MARKER: &str = "<!-- claim: ";

const PLAN_STATE: &str = include_str!("../../../tests/fixtures/live/plan.json");
const RICH_STATE: &str = include_str!("../../../tests/fixtures/live/rich.json");

const TOKEN_NAMES: [&str; 4] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

fn skill(path: &str) -> String {
    fs::read_to_string(root().join(path)).expect("the skill")
}

// ---------------------------------------------------------------------------
// Markers and the tests that check them
// ---------------------------------------------------------------------------

/// The claim IDs marked in `text`, in order, or the first malformed marker.
fn markers(text: &str) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(MARKER) {
        let after = &rest[start + MARKER.len()..];
        let Some(end) = after.find(" -->") else {
            return Err(format!("an unterminated marker: {}", &rest[start..]));
        };
        let id = &after[..end];
        let well_formed = !id.is_empty()
            && !id.starts_with('-')
            && !id.ends_with('-')
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !well_formed {
            return Err(format!("a malformed claim id: {id:?}"));
        }
        ids.push(id.to_owned());
        rest = &after[end..];
    }
    Ok(ids)
}

/// The claim IDs with a `#[test] fn skill_claim_*` in `source`.
fn tested(source: &str) -> BTreeSet<String> {
    let lines: Vec<&str> = source.lines().collect();
    lines
        .windows(2)
        .filter(|pair| pair[0] == "#[test]")
        .filter_map(|pair| {
            let name = pair[1].strip_prefix("fn skill_claim_")?;
            let name = name.split_once('(')?.0;
            Some(name.replace('_', "-"))
        })
        .collect()
}

/// The marked claims that have no test, each once, in marking order.
fn unverified(marked: &[String], tested: &BTreeSet<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    marked
        .iter()
        .filter(|id| !tested.contains(*id) && seen.insert((*id).clone()))
        .cloned()
        .collect()
}

fn all_markers() -> Vec<String> {
    SKILLS
        .iter()
        .flat_map(|path| markers(&skill(path)).unwrap_or_else(|e| panic!("{path}: {e}")))
        .collect()
}

#[test]
fn every_marked_claim_has_a_test() {
    let marked = all_markers();
    let missing = unverified(&marked, &tested_anywhere());
    assert!(
        missing.is_empty(),
        "unverified skill claims (no `#[test] fn skill_claim_*` in crates/taskalisk/tests/):\n{}",
        missing
            .iter()
            .map(|id| format!("  - {id}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn every_claim_test_names_a_marked_claim() {
    let marked: BTreeSet<String> = all_markers().into_iter().collect();
    let stale: Vec<String> = tested_anywhere().difference(&marked).cloned().collect();
    assert!(
        stale.is_empty(),
        "claim tests whose claim no skill marks: {stale:?}"
    );
}

/// One claim, one test: the same `skill_claim_*` in two test files is refused.
#[test]
fn each_claim_is_tested_once() {
    let mut files: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for (name, text) in test_sources() {
        for id in tested(&text) {
            files.entry(id).or_default().push(name.clone());
        }
    }
    let twice: Vec<_> = files.iter().filter(|(_, names)| names.len() > 1).collect();
    assert!(
        twice.is_empty(),
        "claims tested in more than one file: {twice:?}"
    );
}

/// The known failure mode: a marker without a test is listed by ID, once,
/// however often it is marked, and a malformed marker is refused.
#[test]
fn the_suite_lists_a_marked_claim_without_a_test() {
    let text = "A. <!-- claim: run-end-last --> B. <!-- claim: no-such-claim --> \
                C. <!-- claim: no-such-claim -->";
    let marked = markers(text).expect("well-formed markers");
    assert_eq!(
        unverified(&marked, &tested(SOURCE)),
        vec!["no-such-claim".to_owned()]
    );
    for bad in [
        "<!-- claim: Upper -->",
        "<!-- claim:  -->",
        "<!-- claim: a b -->",
        "<!-- claim: -lead -->",
        "<!-- claim: open",
    ] {
        assert!(markers(bad).is_err(), "accepted {bad:?}");
    }
    let source = "#[test]\nfn skill_claim_some_claim() {}\nfn skill_claim_not_a_test() {}\n\
                  #[test]\nfn claim_a_task_lease() {}\n";
    assert_eq!(
        tested(source),
        BTreeSet::from(["some-claim".to_owned()]),
        "only a #[test] skill_claim_ function counts"
    );
}

/// The definition of done: every row of the run-line table in *The shape of
/// a run* carries a claim, so every one of them has a passing test.
#[test]
fn every_row_of_the_run_line_table_carries_a_claim() {
    let rows = shape_table("| Line (`_schema.id`) | Answers |");
    assert_eq!(rows.len(), 6, "the run-line table: {rows:#?}");
    for row in rows {
        let ids = markers(&row).expect("well-formed markers");
        assert_eq!(ids.len(), 1, "a row without exactly one claim: {row}");
    }
}

#[test]
fn standalone_compat_is_outside_the_ordinary_run_table() {
    let rows = shape_table("| Command | Result lines |");
    assert!(rows.iter().all(|row| !row.contains("compat --contract")));
    let text = skill(SKILLS[0]);
    let (standalone, _) = text.split_once("### The shape of a run").unwrap();
    assert!(standalone.contains("<!-- claim: compat-lines -->"));
}

/// Every row of the result-lines table in *The shape of a run* carries a
/// claim for each statement it makes: one per row, two on `plan` (`--explain`
/// and `--check-alias-destination`), and two on `compare-repo-moves`
/// (comparison and `--rewrite-preflight`).
#[test]
fn every_row_of_the_result_lines_table_carries_a_claim() {
    let rows = shape_table("| Command | Result lines |");
    assert_eq!(rows.len(), 23, "the result-lines table: {rows:#?}");
    let unmarked: Vec<&String> = rows
        .iter()
        .filter(|row| {
            let ids = markers(row).expect("well-formed markers");
            let wanted = if row.starts_with("| `plan` |")
                || row.starts_with("| `create` |")
                || row.starts_with("| `compare-repo-moves` |")
            {
                2
            } else {
                1
            };
            ids.len() != wanted
        })
        .collect();
    assert!(
        unmarked.is_empty(),
        "result-lines rows without their claims:\n{}",
        unmarked
            .iter()
            .map(|row| format!("  - {}", row.split(" | ").next().unwrap_or(row)))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The rows of the table in *The shape of a run* whose header is `header`.
fn shape_table(header: &str) -> Vec<String> {
    let text = skill(SKILLS[0]);
    let section = text
        .split_once("### The shape of a run\n")
        .expect("the section")
        .1;
    let table = section
        .split_once(&format!("{header}\n| --- | --- |\n"))
        .unwrap_or_else(|| panic!("the table {header}"))
        .1;
    table
        .lines()
        .take_while(|line| line.starts_with('|'))
        .map(str::to_owned)
        .collect()
}

// ---------------------------------------------------------------------------
// Running the binary
// ---------------------------------------------------------------------------

struct Run {
    output: Output,
    cwd: PathBuf,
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

    fn out_text(&self) -> String {
        String::from_utf8(self.output.stdout.clone()).expect("UTF-8")
    }

    fn err_text(&self) -> String {
        String::from_utf8(self.output.stderr.clone()).expect("UTF-8")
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

fn lines(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is JSON"))
        .collect()
}

fn schema(line: &Value) -> &str {
    line["_schema"]["id"].as_str().unwrap_or_default()
}

fn ids(lines: &[Value]) -> Vec<&str> {
    lines.iter().map(schema).collect()
}

fn of<'a>(lines: &'a [Value], id: &str) -> Vec<&'a Value> {
    lines.iter().filter(|l| schema(l) == id).collect()
}

fn bundle(path: &str) -> String {
    root().join(path).display().to_string()
}

/// The repository's own backlog: a plan that is `ok`.
fn backlog() -> String {
    bundle("tests/fixtures/bundles/flyingrobots-taskalisk.bundle.json")
}

/// The corpus case `graph-cycle`: a plan that is not `ok`, with a
/// `graph.cycle` error.
fn cyclic() -> String {
    bundle("tests/fixtures/issue-dag/corpus/cases/graph/graph-cycle/bundle.json")
}

/// A scratch working directory and, for live runs, a fake `gh` and a git
/// repository.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    /// A working directory for runs that read nothing.
    fn offline() -> Self {
        Self {
            dir: tempfile::tempdir().expect("a scratch directory"),
        }
    }

    /// A fake GitHub answering from `state`, and a git repository.
    fn live(state: &str) -> Self {
        let fixture = Self::offline();
        let dir = fixture.path();
        fs::create_dir_all(dir.join("bin")).expect("the bin directory");
        fixture_executable::write(
            &dir.join("bin/gh"),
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
        fixture
    }

    fn path(&self) -> PathBuf {
        self.dir
            .path()
            .canonicalize()
            .expect("a canonical directory")
    }

    /// The binary with `args` and the extra `env`, from a fresh working
    /// directory `cwd` inside the fixture.
    fn run_with(&self, cwd: &str, args: &[&str], env: &[(&str, &str)]) -> Run {
        let dir = self.path();
        let cwd = dir.join(cwd);
        fs::create_dir_all(&cwd).expect("the working directory");
        let mut path = dir.join("bin").into_os_string();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        let mut command = Command::new(env!("CARGO_BIN_EXE_taskalisk"));
        command
            .current_dir(&cwd)
            .args(args)
            .env("PATH", path)
            .env("FAKE_GH_STATE", dir.join("state.json"))
            .env("FAKE_GH_LOG", dir.join("log"))
            .env("XDG_STATE_HOME", dir.join("state"))
            .env_remove("GIT_LOCKS_STORE")
            .env_remove("TASKALISK_BROKER_SOCKET")
            .env_remove("TASKALISK_RECEIPT_ARCHIVE")
            .stdin(Stdio::null());
        for name in TOKEN_NAMES {
            command.env_remove(name);
        }
        for (name, value) in env {
            command.env(name, value);
        }
        let output = command.output().expect("the binary runs");
        Run { output, cwd }
    }

    fn run(&self, cwd: &str, args: &[&str]) -> Run {
        self.run_with(cwd, args, &[])
    }

    /// A live `plan` of the fixture's repository with `args`.
    fn plan(&self, cwd: &str, args: &[&str]) -> Run {
        let repo = self.path().join("repo");
        let mut all = vec!["plan", "--repo", repo.to_str().expect("UTF-8")];
        all.extend_from_slice(args);
        self.run(cwd, &all)
    }
}

/// An offline replay of `bundle` with `args`, from a fresh directory.
fn replay(fixture: &Fixture, cwd: &str, bundle: &str, args: &[&str]) -> Run {
    let mut all = vec!["plan", "--offline", "--from-bundle", bundle];
    all.extend_from_slice(args);
    fixture.run(cwd, &all)
}

fn changed_state(state: &str, change: impl FnOnce(&mut Value)) -> String {
    let mut state = serde_json::from_str(state).expect("fixture JSON");
    change(&mut state);
    state.to_string()
}

/// The first line of a receipt file, its `parley.receipt.head`.
fn receipt_head(path: &str) -> Value {
    let text = fs::read_to_string(path).expect("the receipt");
    serde_json::from_str(text.lines().next().expect("a head line")).expect("JSON")
}

// ---------------------------------------------------------------------------
// The run-line table (skills/taskalisk/SKILL.md, *The shape of a run*)
// ---------------------------------------------------------------------------

/// `parley.run.bootstrap` is the first line of stdout, with `run` and
/// `paths.receipt`, on success and on failure.
#[test]
fn skill_claim_run_bootstrap_first() {
    let fixture = Fixture::offline();
    for (cwd, bundle, status) in [("ok", backlog(), 0), ("cyclic", cyclic(), 2)] {
        let run = replay(&fixture, cwd, &bundle, &[]);
        assert_eq!(run.status(), status, "{}", run.explain());
        let out = run.stdout();
        let boot = &out[0];
        assert_eq!(schema(boot), "parley.run.bootstrap", "{}", run.explain());
        assert!(boot["run"].as_str().is_some_and(|r| !r.is_empty()));
        let receipt = boot["paths"]["receipt"].as_str().expect("paths.receipt");
        assert!(Path::new(receipt).is_file(), "{receipt}");
        assert_eq!(of(&out, "parley.run.bootstrap").len(), 1);
    }
}

/// `parley.command` and `parley.schema` appear only under `--help`.
#[test]
fn skill_claim_run_help_schemas() {
    let fixture = Fixture::offline();
    let help = fixture.run("help", &["plan", "--help"]);
    assert_eq!(help.status(), 0, "{}", help.explain());
    let out = help.stdout();
    let command = of(&out, "parley.command");
    assert_eq!(command.len(), 1, "{}", help.explain());
    assert!(command[0]["emits"].is_array(), "{}", command[0]);
    assert!(!of(&out, "parley.schema").is_empty(), "{}", help.explain());

    for (cwd, bundle) in [("ok", backlog()), ("cyclic", cyclic())] {
        let run = replay(&fixture, cwd, &bundle, &[]);
        for line in run.stdout().iter().chain(run.stderr().iter()) {
            assert!(
                !["parley.command", "parley.schema"].contains(&schema(line)),
                "outside --help: {line}"
            );
        }
    }
}

/// The command's result lines come between the bootstrap and the end, on
/// stdout: for `plan`, `taskalisk.plan` once and right after the bootstrap.
#[test]
fn skill_claim_run_result_lines() {
    let fixture = Fixture::offline();
    let run = replay(&fixture, "ok", &backlog(), &[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let out = run.stdout();
    let ids = ids(&out);
    assert_eq!(ids[1], "taskalisk.plan", "{ids:?}");
    assert_eq!(of(&out, "taskalisk.plan").len(), 1);
    assert_eq!(of(&out, "taskalisk.plan")[0]["ok"], true);
    assert_eq!(*ids.last().expect("a line"), "parley.end");
    assert!(run.stderr().is_empty(), "{}", run.explain());
}

/// An error is a `parley.error` line on stderr, with `code`, `problem`,
/// `remedy`, `retryable` and `detail`, and never on stdout.
#[test]
fn skill_claim_run_error_stderr() {
    let fixture = Fixture::offline();
    let run = replay(&fixture, "cyclic", &cyclic(), &[]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let err = run.stderr();
    let errors = of(&err, "parley.error");
    assert!(!errors.is_empty(), "{}", run.explain());
    for error in errors {
        for field in ["code", "problem", "remedy", "retryable", "detail"] {
            assert!(error.get(field).is_some(), "no {field}: {error}");
        }
    }
    assert_eq!(of(&err, "parley.error")[0]["code"], "graph.cycle");
    assert!(
        of(&run.stdout(), "parley.error").is_empty(),
        "{}",
        run.explain()
    );
}

/// A run that cannot start exits `3` with one `parley.startup.failed` line on
/// stderr, nothing on stdout, and no receipt, for each cause the skill
/// names: invalid arguments, a receipt location that is unwritable or would
/// be staged by git, an unreadable working directory, and a declared secret
/// in a path.
#[test]
fn skill_claim_run_startup_failed() {
    let fixture = Fixture::offline();
    let assert_refused = |run: &Run, code: &str| {
        assert_eq!(run.status(), 3, "{code}: {}", run.explain());
        assert!(run.output.stdout.is_empty(), "{code}: {}", run.explain());
        let err = run.stderr();
        assert_eq!(
            ids(&err),
            vec!["parley.startup.failed"],
            "{code}: {}",
            run.explain()
        );
        assert_eq!(err[0]["code"], code, "{}", run.explain());
        assert!(run.receipts().is_empty(), "{code}: {:?}", run.receipts());
    };
    let bundle = backlog();
    let plan = ["plan", "--offline", "--from-bundle", bundle.as_str()];

    // Invalid arguments.
    let run = fixture.run("bad", &["plan", "--no-such-flag"]);
    assert_refused(&run, "startup.arguments_invalid");

    // A receipt location that cannot be written: `.parley` is a file.
    let unwritable = fixture.path().join("unwritable");
    fs::create_dir_all(&unwritable).expect("the working directory");
    fs::write(unwritable.join(".parley"), "not a directory").expect("a file");
    let run = fixture.run("unwritable", &plan);
    assert_refused(&run, "startup.receipt_unwritable");

    // A receipt location git would stage: a `.parley/.gitignore` that
    // ignores nothing, in a git work tree.
    let stageable = fixture.path().join("stageable");
    fs::create_dir_all(stageable.join(".parley")).expect("the working directory");
    fs::write(stageable.join(".parley/.gitignore"), "").expect("a .gitignore");
    let status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&stageable)
        .status()
        .expect("git runs");
    assert!(status.success());
    let run = fixture.run("stageable", &plan);
    assert_refused(&run, "startup.receipt_stageable");

    // An unreadable working directory: the shell enters it, removes it
    // (it is empty), and only then starts the binary there.
    let gone = fixture.path().join("gone");
    fs::create_dir_all(&gone).expect("the working directory");
    let output = Command::new("sh")
        .arg("-c")
        .arg("cd \"$1\" && rmdir \"$1\" && exec \"$2\" plan --offline --from-bundle \"$3\"")
        .arg("sh")
        .arg(&gone)
        .arg(env!("CARGO_BIN_EXE_taskalisk"))
        .arg(&bundle)
        .stdin(Stdio::null())
        .output()
        .expect("the shell runs");
    assert!(!gone.exists(), "the working directory was removed");
    let run = Run { output, cwd: gone };
    assert_refused(&run, "startup.cwd_unreadable");

    // A declared secret in a path: the working directory names the token.
    let run = fixture.run_with(
        "cwd-tok_start_51c2",
        &plan,
        &[("GH_TOKEN", "tok_start_51c2")],
    );
    assert_refused(&run, "startup.secret_in_path");
    assert!(
        !run.err_text().contains("tok_start_51c2"),
        "{}",
        run.explain()
    );
}

/// `parley.end` is the last line of stdout: its `status` is the exit status,
/// its `receipt` the bootstrap's `paths.receipt`, and `redacted` a boolean.
#[test]
fn skill_claim_run_end_last() {
    let fixture = Fixture::offline();
    for (cwd, bundle) in [("ok", backlog()), ("cyclic", cyclic())] {
        let run = replay(&fixture, cwd, &bundle, &[]);
        let out = run.stdout();
        let end = out.last().expect("a line");
        assert_eq!(schema(end), "parley.end", "{}", run.explain());
        assert_eq!(of(&out, "parley.end").len(), 1);
        assert_eq!(end["status"], json!(run.status()));
        assert_eq!(end["receipt"], out[0]["paths"]["receipt"]);
        assert!(end["redacted"].is_boolean(), "{end}");
    }
}

// ---------------------------------------------------------------------------
// Result lines by command
// ---------------------------------------------------------------------------

/// `plan --explain`: `taskalisk.explanation` alone in place of the plan lines;
/// with a blocking error finding, the full plan lines (`ok: false`) and no
/// explanation.
#[test]
fn skill_claim_plan_explain_lines() {
    let fixture = Fixture::live(RICH_STATE);
    let run = fixture.plan("explain", &["--explain", "flyingrobots/geordi#4"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert_eq!(
        ids(&run.stdout()),
        vec![
            "parley.run.bootstrap",
            "taskalisk.explanation",
            "parley.end"
        ],
        "{}",
        run.explain()
    );

    let fixture = Fixture::live(&changed_state(PLAN_STATE, |state| {
        state["issues"]["flyingrobots/echo#5"]["body"] = json!(concat!(
            "```yaml\n.dag: issue-dag/2\n.id: flyingrobots/echo#5\n.kind: task\n.type: feature\n",
            ".blocked_by: [flyingrobots/geordi#2]\n```\n"
        ));
    }));
    let run = fixture.plan(
        "fallback",
        &[
            "--root",
            "flyingrobots/geordi#9",
            "--explain",
            "flyingrobots/echo#5",
        ],
    );
    let out = run.stdout();
    let plans = of(&out, "taskalisk.plan");
    assert_eq!(plans.len(), 1, "{}", run.explain());
    assert_eq!(plans[0]["ok"], false);
    assert!(
        of(&out, "taskalisk.explanation").is_empty(),
        "{}",
        run.explain()
    );
}

/// `progress` exists only on macOS, where its result is the receipt step
/// `parley.receipt.step` that records a progress comment the broker
/// confirmed, and no step when the broker refuses. Elsewhere the command
/// does not start.
#[test]
fn skill_claim_progress_macos() {
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
    let fixture = Fixture::offline();
    if !cfg!(target_os = "macos") {
        let run = fixture.run("progress", &["progress", COMMIT]);
        assert_eq!(run.status(), 3, "{}", run.explain());
        assert_eq!(ids(&run.stderr()), vec!["parley.startup.failed"]);
        return;
    }
    let help = fixture.run("help", &["progress", "--help"]);
    assert_eq!(help.status(), 0, "{}", help.explain());
    let out = help.stdout();
    let command = of(&out, "parley.command");
    assert_eq!(command.len(), 1, "{}", help.explain());
    assert_eq!(command[0]["name"], "progress");
    let emits = command[0]["emits"].as_array().expect("emits");
    assert!(
        emits.iter().any(|e| e["id"] == "parley.receipt.step"),
        "{emits:?}"
    );

    // A fake agent broker that answers one request with `reply`, and
    // returns the request it read.
    let broker = |name: &str, reply: Value| {
        let socket = fixture.path().join(name);
        let listener = std::os::unix::net::UnixListener::bind(&socket).expect("the broker socket");
        let served = std::thread::spawn(move || {
            use std::io::{BufRead as _, Write as _};
            let (stream, _) = listener.accept().expect("a connection");
            let mut request = String::new();
            std::io::BufReader::new(&stream)
                .read_line(&mut request)
                .expect("a request");
            (&stream)
                .write_all(format!("{reply}\n").as_bytes())
                .expect("the reply");
            request
        });
        (socket, served)
    };
    let step = |run: &Run| {
        let path = run.stdout()[0]["paths"]["receipt"]
            .as_str()
            .expect("a receipt")
            .to_owned();
        fs::read_to_string(path)
            .expect("the receipt")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("JSON"))
            .find(|line| {
                schema(line) == "parley.receipt.step" && line["decision"] == "progress recorded"
            })
    };

    let (socket, served) = broker(
        "confirm.sock",
        json!({"status": "progress", "commit": COMMIT}),
    );
    let socket_arg = socket.to_str().expect("UTF-8").to_owned();
    let run = fixture.run_with(
        "confirmed",
        &["progress", COMMIT],
        &[("TASKALISK_BROKER_SOCKET", &socket_arg)],
    );
    let request: Value =
        serde_json::from_str(&served.join().expect("the broker")).expect("a JSON request");
    assert_eq!(request, json!({"commit": COMMIT}));
    assert_eq!(run.status(), 0, "{}", run.explain());
    let recorded = step(&run).unwrap_or_else(|| panic!("no progress step: {}", run.explain()));
    assert_eq!(recorded["detail"]["commit"], COMMIT, "{recorded}");

    let (socket, served) = broker("deny.sock", json!({"status": "denied"}));
    let socket_arg = socket.to_str().expect("UTF-8").to_owned();
    let run = fixture.run_with(
        "denied",
        &["progress", COMMIT],
        &[("TASKALISK_BROKER_SOCKET", &socket_arg)],
    );
    served.join().expect("the broker");
    assert_eq!(run.status(), 2, "{}", run.explain());
    assert_eq!(
        of(&run.stderr(), "parley.error")[0]["code"],
        "progress.refused"
    );
    assert!(step(&run).is_none(), "an unconfirmed comment was recorded");
}

// ---------------------------------------------------------------------------
// --human
// ---------------------------------------------------------------------------

/// A successful `--human` run prints neither the bootstrap nor `parley.end`
/// and ends with `run RUN; receipt at PATH`, PATH the run's absolute receipt;
/// a plan prints each artifact path before it.
#[test]
fn skill_claim_human_success_end() {
    let fixture = Fixture::offline();
    let run = replay(&fixture, "human", &backlog(), &["--human"]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let text = run.out_text();
    for line in text.lines() {
        if let Ok(value) = serde_json::from_str::<Value>(line) {
            assert!(
                !["parley.run.bootstrap", "parley.end"].contains(&schema(&value)),
                "{line}"
            );
        }
    }
    let last = text.lines().last().expect("a line");
    let (id, path) = last
        .strip_prefix("run ")
        .and_then(|rest| rest.split_once("; receipt at "))
        .unwrap_or_else(|| panic!("the end line: {last:?}"));
    assert!(Path::new(path).is_absolute(), "{path}");
    assert_eq!(receipt_head(path)["run"], id, "{last}");
    assert_eq!(run.receipts(), vec![PathBuf::from(path)]);
    // It prints each build artifact's path before that line.
    for kind in ["graph", "mermaid", "dot", "html", "manifest"] {
        let prefix = format!("artifact {kind}: ");
        let artifact = text
            .lines()
            .find_map(|l| l.strip_prefix(prefix.as_str()))
            .unwrap_or_else(|| panic!("no {kind} artifact line: {text}"));
        assert!(Path::new(artifact).is_file(), "{artifact}");
    }
}

/// A failed `--human` run ends with `end: status N; receipt at PATH`.
#[test]
fn skill_claim_human_failure_end() {
    let fixture = Fixture::offline();
    let run = replay(&fixture, "human", &cyclic(), &["--human"]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let text = run.out_text();
    let last = text.lines().last().expect("a line");
    let path = last
        .strip_prefix("end: status 2; receipt at ")
        .unwrap_or_else(|| panic!("the end line: {last:?}"));
    assert!(Path::new(path).is_absolute(), "{path}");
    assert_eq!(run.receipts(), vec![PathBuf::from(path)]);
}

/// A failed `--human` run whose receipt was redacted ends with
/// `end: status N, receipt redacted; receipt at PATH`.
#[test]
fn skill_claim_human_redacted_end() {
    let fixture = Fixture::live(&changed_state(PLAN_STATE, |state| {
        state["issues_list_fail_message"] = json!("bad credentials ${GH_TOKEN}");
    }));
    let repo = fixture.path().join("repo");
    let run = fixture.run_with(
        "redacted",
        &["plan", "--repo", repo.to_str().expect("UTF-8"), "--human"],
        &[("GH_TOKEN", "tok_claim_7d1e")],
    );
    assert_eq!(run.status(), 2, "{}", run.explain());
    let text = run.out_text();
    let last = text.lines().last().expect("a line");
    let path = last
        .strip_prefix("end: status 2, receipt redacted; receipt at ")
        .unwrap_or_else(|| panic!("the end line: {last:?}"));
    assert_eq!(run.receipts(), vec![PathBuf::from(path)]);
    assert!(!run.err_text().contains("tok_claim_7d1e"));
}

/// Under `--human` a startup failure prints `startup failed CODE: ...` on
/// stderr, and nothing on stdout.
#[test]
fn skill_claim_human_startup_failed() {
    let fixture = Fixture::offline();
    let run = fixture.run("bad", &["plan", "--no-such-flag", "--human"]);
    assert_eq!(run.status(), 3, "{}", run.explain());
    assert!(run.output.stdout.is_empty(), "{}", run.explain());
    let err = run.err_text();
    assert!(
        err.starts_with("startup failed startup.arguments_invalid: "),
        "{err:?}"
    );
    assert_eq!(err.lines().count(), 1, "{err:?}");
}

/// Under `--human` an error is a prose line `error CODE: ...` on stderr.
#[test]
fn skill_claim_human_error_line() {
    let fixture = Fixture::offline();
    let run = replay(&fixture, "human", &cyclic(), &["--human"]);
    assert_eq!(run.status(), 2, "{}", run.explain());
    let err = run.err_text();
    assert!(
        err.lines().any(|l| l.starts_with("error graph.cycle: ")),
        "{err:?}"
    );
    assert!(!run.out_text().contains("error graph.cycle: "));
}

/// Under `--human` a plan that is not ok prints
/// `NOT OK (codes): do not dispatch from this plan`.
#[test]
fn skill_claim_human_not_ok() {
    let fixture = Fixture::offline();
    let run = replay(&fixture, "human", &cyclic(), &["--human"]);
    assert!(
        run.out_text()
            .lines()
            .any(|l| l == "NOT OK (graph.cycle): do not dispatch from this plan"),
        "{}",
        run.explain()
    );
    let ok = replay(&fixture, "ok", &backlog(), &["--human"]);
    assert!(!ok.out_text().contains("NOT OK"), "{}", ok.explain());
}

// ---------------------------------------------------------------------------
// --explain
// ---------------------------------------------------------------------------

/// `plan --explain` on an unknown issue reports `status: unknown` and exits
/// `1`.
#[test]
fn skill_claim_explain_unknown() {
    let fixture = Fixture::live(RICH_STATE);
    let run = fixture.plan("unknown", &["--explain", "flyingrobots/geordi#9999"]);
    assert_eq!(run.status(), 1, "{}", run.explain());
    let out = run.stdout();
    let explained = of(&out, "taskalisk.explanation");
    assert_eq!(explained.len(), 1, "{}", run.explain());
    assert_eq!(explained[0]["status"], "unknown");
    assert_eq!(out.last().expect("a line")["status"], 1);
}

// ---------------------------------------------------------------------------
// The receipt
// ---------------------------------------------------------------------------

/// The receipt lines of the run whose bootstrap is `run`'s first line.
fn receipt_of(run: &Run) -> Vec<Value> {
    let path = run.stdout()[0]["paths"]["receipt"]
        .as_str()
        .expect("paths.receipt")
        .to_owned();
    lines(&fs::read(path).expect("the receipt"))
}

/// The receipt is `.parley/receipts/<run>.jsonl` in the working directory,
/// not in `--repo`, and git-ignored; every run there writes into the same
/// directory.
#[test]
fn skill_claim_receipt_location() {
    let fixture = Fixture::live(PLAN_STATE);
    let work = fixture.path().join("work");
    fs::create_dir_all(&work).expect("the working directory");
    let status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&work)
        .status()
        .expect("git runs");
    assert!(status.success());
    let first = fixture.plan("work", &[]);
    assert_eq!(first.status(), 0, "{}", first.explain());
    let boot = &first.stdout()[0];
    let run = boot["run"].as_str().expect("a run id");
    let receipt = work.join(".parley/receipts").join(format!("{run}.jsonl"));
    assert_eq!(boot["paths"]["receipt"], receipt.display().to_string());
    assert!(receipt.is_file(), "{}", receipt.display());
    assert!(
        !fixture.path().join("repo/.parley").exists(),
        "a receipt was written in --repo"
    );
    let ignored = Command::new("git")
        .args(["check-ignore", "-q"])
        .arg(&receipt)
        .current_dir(&work)
        .status()
        .expect("git runs");
    assert!(ignored.success(), "git would stage {}", receipt.display());

    let second = fixture.plan("work", &[]);
    assert_eq!(second.status(), 0, "{}", second.explain());
    let other = second.stdout()[0]["run"]
        .as_str()
        .expect("a run id")
        .to_owned();
    assert_ne!(other, run);
    let mut receipts = first.receipts();
    receipts.sort();
    let mut expected = vec![
        receipt,
        work.join(".parley/receipts").join(format!("{other}.jsonl")),
    ];
    expected.sort();
    assert_eq!(receipts, expected, "both runs share one receipt directory");
}

/// The receipt holds a `parley.receipt.head` (the argument vector, resolved
/// options, input paths, effects), the `parley.receipt.step` lines (each a
/// `decision` with its `because`), the result lines,
/// `parley.receipt.inputs` (input paths and digests), and `parley.end`.
#[test]
fn skill_claim_receipt_contents() {
    let fixture = Fixture::offline();
    let bundle = backlog();
    let run = replay(&fixture, "contents", &bundle, &[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let receipt = receipt_of(&run);
    let head = &receipt[0];
    assert_eq!(schema(head), "parley.receipt.head", "{head}");
    for field in ["argv", "resolved", "inputs", "effects"] {
        assert!(head.get(field).is_some(), "no {field}: {head}");
    }
    let steps = of(&receipt, "parley.receipt.step");
    assert!(!steps.is_empty(), "no step");
    for step in steps {
        assert!(step["decision"].is_string(), "{step}");
        assert!(step["because"].is_string(), "{step}");
    }
    let out = run.stdout();
    let plan = of(&out, "taskalisk.plan")[0];
    assert!(
        receipt.iter().any(|line| line == plan),
        "the result line is not in the receipt"
    );
    let n = receipt.len();
    assert_eq!(schema(&receipt[n - 2]), "parley.receipt.inputs");
    let inputs = &receipt[n - 2]["inputs"][0];
    assert!(inputs["path"].is_string(), "{inputs}");
    assert_eq!(
        inputs["sha256"].as_str().map(str::len),
        Some(64),
        "{inputs}"
    );
    assert_eq!(schema(&receipt[n - 1]), "parley.end");
}

/// The `receipt` in `parley.end` and `paths.receipt` in the bootstrap are
/// absolute machine-local paths.
#[test]
fn skill_claim_receipt_absolute() {
    let fixture = Fixture::offline();
    for (cwd, bundle) in [("ok", backlog()), ("cyclic", cyclic())] {
        let run = replay(&fixture, cwd, &bundle, &[]);
        let out = run.stdout();
        for path in [&out[0]["paths"]["receipt"], &out[out.len() - 1]["receipt"]] {
            let path = Path::new(path.as_str().expect("a path"));
            assert!(path.is_absolute(), "{}", path.display());
            assert!(path.starts_with(fixture.path()), "{}", path.display());
            assert!(path.is_file(), "{}", path.display());
        }
    }
}

/// A receipt's `parley.receipt.head` holds the run ID and the argument
/// vector.
#[test]
fn skill_claim_receipt_head_run_argv() {
    let fixture = Fixture::offline();
    let bundle = backlog();
    let run = replay(&fixture, "head", &bundle, &[]);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let head = &receipt_of(&run)[0];
    assert_eq!(head["run"], run.stdout()[0]["run"], "{head}");
    assert_eq!(
        head["argv"],
        json!(["taskalisk", "plan", "--offline", "--from-bundle", bundle]),
        "{head}"
    );
}

/// `parley.end` carries `redacted: true` when any declared token variable is
/// set, even empty, or a value was scrubbed, and `false` otherwise.
#[test]
fn skill_claim_redacted_true() {
    let fixture = Fixture::offline();
    let end = |run: &Run| run.stdout().last().expect("a line")["redacted"].clone();
    let bundle = backlog();
    let plain = replay(&fixture, "plain", &bundle, &[]);
    assert_eq!(plain.status(), 0, "{}", plain.explain());
    assert_eq!(end(&plain), false, "{}", plain.explain());
    for name in TOKEN_NAMES {
        for value in ["", "tok_unused_93ab"] {
            let run = fixture.run_with(
                &format!("set-{name}-{}", value.len()),
                &["plan", "--offline", "--from-bundle", &bundle],
                &[(name, value)],
            );
            assert_eq!(run.status(), 0, "{name}={value:?}: {}", run.explain());
            assert_eq!(end(&run), true, "{name}={value:?}: {}", run.explain());
        }
    }
    // A scrubbed value: the token is in the input path.
    let dir = fixture.path().join("in-tok_path_44f0");
    fs::create_dir_all(&dir).expect("a directory");
    let copy = dir.join("bundle.json");
    fs::copy(&bundle, &copy).expect("a copy");
    let run = fixture.run_with(
        "scrubbed",
        &[
            "plan",
            "--offline",
            "--from-bundle",
            copy.to_str().expect("UTF-8"),
        ],
        &[("GH_TOKEN", "tok_path_44f0")],
    );
    assert_eq!(run.status(), 0, "{}", run.explain());
    assert_eq!(end(&run), true, "{}", run.explain());
    assert_eq!(receipt_of(&run)[0]["redacted"]["argv"], json!([4]));
}

/// A token, a longer token that contains it, and the first 16 characters of
/// the saved backlog's digest as a third declared secret.
const SHORT: &str = "tok_rule_6e2";
const LONG: &str = "tok_rule_6e2_longer";

fn sha256_of(path: &str) -> String {
    let output = Command::new("shasum")
        .args(["-a", "256", path])
        .output()
        .expect("shasum runs");
    String::from_utf8(output.stdout).expect("UTF-8")[..64].to_owned()
}

/// A replay of the saved backlog copied to `in-LONG/b.json` under `cwd`,
/// given by that relative path, with `GH_TOKEN` SHORT, `GITHUB_TOKEN` LONG
/// and `GH_ENTERPRISE_TOKEN` a part of the bundle's digest.
fn replay_with_secrets(fixture: &Fixture, cwd: &str, long: &str) -> Run {
    let dir = fixture.path().join(cwd).join(format!("in-{long}"));
    fs::create_dir_all(&dir).expect("a directory");
    fs::copy(backlog(), dir.join("b.json")).expect("a copy");
    let digest = sha256_of(&backlog());
    let path = format!("in-{long}/b.json");
    fixture.run_with(
        cwd,
        &["plan", "--offline", "--from-bundle", &path],
        &[
            ("GH_TOKEN", SHORT),
            ("GITHUB_TOKEN", long),
            ("GH_ENTERPRISE_TOKEN", &digest[..16]),
        ],
    )
}

/// The redaction rules, on the binary and on the writer it uses: each set
/// declared secret is replaced with `[redacted]` in every string value of
/// every line, the longest value first, including the receipt head's
/// `argv`, `resolved`, input paths and `effects`, and all of
/// `parley.receipt.inputs`; object keys and the pointers that name them are
/// kept, and so is a string under `sha256`, `inv`, `tool`, `v`, `name`,
/// `id`, `version`, `code`, `op` or `error` in the head and the inputs
/// line; the head's `redacted` names the replaced `argv` indexes,
/// `resolved` pointers and `inputs` indexes, and each replaced effect has a
/// `parley.redaction` line.
#[test]
fn skill_claim_redaction_rules() {
    let fixture = Fixture::offline();
    let run = replay_with_secrets(&fixture, "binary", LONG);
    assert_eq!(run.status(), 0, "{}", run.explain());
    let receipt = receipt_of(&run);
    for text in [
        run.out_text(),
        run.err_text(),
        fs::read_to_string(run.receipts()[0].clone()).expect("the receipt"),
    ] {
        assert!(!text.contains(SHORT), "a token reached a line: {text}");
    }
    let shown = "in-[redacted]/b.json";
    let head = &receipt[0];
    assert_eq!(head["argv"][4], shown, "longest first: {head}");
    assert_eq!(head["inputs"][0]["path"], shown, "{head}");
    assert_eq!(head["effects"]["reads"][0], shown, "{head}");
    assert_eq!(head["redacted"]["argv"], json!([4]), "{head}");
    assert_eq!(head["redacted"]["inputs"], json!([0]), "{head}");
    assert!(
        head["redacted"]["resolved"]
            .as_array()
            .is_some_and(|p| !p.is_empty()),
        "{head}"
    );
    let effect = of(&receipt, "parley.redaction")
        .into_iter()
        .find(|line| line["at"] == "/effects/reads/0")
        .unwrap_or_else(|| panic!("no redaction line for the effect: {receipt:?}"));
    assert_eq!(effect["in"], head["seq"], "{effect}");
    let inputs = of(&receipt, "parley.receipt.inputs")[0];
    assert_eq!(inputs["inputs"][0]["path"], shown, "{inputs}");
    // The digest holds the third secret's value and is kept as written.
    assert_eq!(
        inputs["inputs"][0]["sha256"],
        sha256_of(&backlog()),
        "{inputs}"
    );

    // The writer: a key holding a token, and the pointer naming it, are
    // kept.
    let dir = fixture.path().join("writer");
    fs::create_dir_all(&dir).expect("a directory");
    let key = format!("key-{SHORT}");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let start = Start {
        tool: "taskalisk",
        v: "0",
        command: "doctor",
        cwd: &dir,
        argv: vec!["taskalisk".into(), format!("a-{LONG}-b")],
        resolved: json!({"question": {"k": SHORT}, key.clone(): SHORT}),
        inputs: Vec::new(),
        effects: json!({"reads": [format!("r-{SHORT}")], "writes": [], "network": false, "idempotent": true}),
        secrets: vec![SHORT.to_owned(), LONG.to_owned()],
        secret_names: vec!["GH_TOKEN".to_owned(), "GITHUB_TOKEN".to_owned()],
        human: None,
        retention: 50,
    };
    let mut writer = Writer::start(start, &mut out, &mut err).expect("a run");
    writer.result(json!({
        "event": "fixture", "_schema": {"id": "fixture.result", "version": "1.0.0"},
        key.clone(): format!("v {SHORT}"), "name": SHORT,
    }));
    let receipt_path = writer.receipt_path().to_owned();
    assert_eq!(writer.end(), 0);
    let stdout = lines(&out);
    let result = stdout
        .iter()
        .find(|l| schema(l) == "fixture.result")
        .expect("the result");
    assert_eq!(
        result[key.as_str()],
        "v [redacted]",
        "a key is kept: {result}"
    );
    assert_eq!(
        result["name"], "[redacted]",
        "kept only in the head and inputs: {result}"
    );
    let receipt = lines(&fs::read(&receipt_path).expect("the receipt"));
    let head = of(&receipt, "parley.receipt.head")[0];
    assert_eq!(head["argv"][1], "a-[redacted]-b", "longest first: {head}");
    assert_eq!(head["resolved"]["question"]["k"], "[redacted]", "{head}");
    assert_eq!(head["resolved"][key.as_str()], "[redacted]", "{head}");
    let pointers = head["redacted"]["resolved"].as_array().expect("pointers");
    assert!(pointers.contains(&json!(format!("/{key}"))), "{head}");
    assert!(pointers.contains(&json!("/question/k")), "{head}");
    let ats: Vec<&Value> = of(&receipt, "parley.redaction")
        .into_iter()
        .map(|l| &l["at"])
        .collect();
    assert!(ats.contains(&&json!("/effects/reads/0")), "{ats:?}");
    assert!(ats.contains(&&json!(format!("/{key}"))), "{ats:?}");
}

/// An input's `sha256` is its content's digest and does not change; `inv`
/// covers the redacted paths, so two runs whose paths differ only in the
/// secret's value share it; and replay reads the path it is given, never
/// the recorded one.
#[test]
fn skill_claim_redaction_input_digest() {
    let fixture = Fixture::offline();
    let inputs = |run: &Run| of(&receipt_of(run), "parley.receipt.inputs")[0].clone();
    let one = replay_with_secrets(&fixture, "one", LONG);
    let two = replay_with_secrets(&fixture, "two", "tok_rule_6e2_other");
    for run in [&one, &two] {
        assert_eq!(run.status(), 0, "{}", run.explain());
    }
    let (a, b) = (inputs(&one), inputs(&two));
    assert_eq!(a["inputs"][0]["sha256"], sha256_of(&backlog()), "{a}");
    assert_eq!(a["inputs"][0]["path"], "in-[redacted]/b.json", "{a}");
    assert_eq!(a["inv"], b["inv"], "inv covers the redacted path");
    let plain = replay(&fixture, "plain", &backlog(), &[]);
    assert_ne!(a["inv"], inputs(&plain)["inv"], "inv covers the path");

    // The recorded path does not exist; the given one is read.
    assert!(!fixture.path().join("one/in-[redacted]/b.json").exists());
    let again = fixture.run(
        "one",
        &[
            "plan",
            "--offline",
            "--from-bundle",
            &format!("in-{LONG}/b.json"),
        ],
    );
    assert_eq!(again.status(), 0, "{}", again.explain());
    assert_eq!(
        inputs(&again)["inputs"][0]["path"],
        format!("in-{LONG}/b.json")
    );
}
