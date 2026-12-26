//! RFC-0021 TD04. Check real effects and the operation's own Parley receipt.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const TASK: &[u8] = include_bytes!("../../../skills/taskalisk/templates/issue/task.md");
const BUNDLE: &[u8] = include_bytes!("../fixtures/capabilities/plan-replay-v1.json");
const INSTALL: &[&str] = &["templates", "install", "--to", "store 雪"];
const REPLAY: &[&str] = &["plan", "--offline", "--from-bundle", "bundle.json"];
const FLAG: &str = "--skill-contract=contract.json";

fn contract(range: &str, ids: &[&str]) -> String {
    let pairs: Vec<_> = ids.iter().map(|id| json!({"id":id, "version":1})).collect();
    let doc = json!({
        "contract_version":1, "skill":"taskalisk", "skill_version":"1.0.0",
        "requires":{"taskalisk":range, "capabilities":pairs}
    });
    format!("  {doc}\n")
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut text, byte| {
            write!(text, "{byte:02x}").unwrap();
            text
        })
}

fn fixture(input: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let store = root.path().join("store 雪");
    fs::create_dir(&store).unwrap();
    fs::write(store.join("other.md"), "keep").unwrap();
    fs::write(root.path().join("contract.json"), input).unwrap();
    fs::write(root.path().join("bundle.json"), BUNDLE).unwrap();
    root
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(snapshot(&path));
            files.insert(path, None);
        } else {
            files.insert(path.clone(), Some(fs::read(path).unwrap()));
        }
    }
    files
}

fn binary(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_taskalisk"));
    cmd.current_dir(dir).env_clear().env("PATH", dir);
    cmd
}

fn lines(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn validate(value: &Value) {
    let mut validator = Command::new("python3")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests"))
        .arg("validate_lines.py")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(validator.stdin.take().unwrap(), "{value}").unwrap();
    let output = validator.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

fn refused(dir: &Path, command: &mut Command, exit: i32) -> Value {
    let before = snapshot(dir);
    let output = command.output().unwrap();
    assert_eq!(
        before,
        snapshot(dir),
        "no files, receipts or directories changed"
    );
    assert_eq!(output.status.code(), Some(exit), "{command:?}");
    let result: Value =
        serde_json::from_slice(&output.stdout).expect("one compatibility result before dispatch");
    assert_eq!(
        result["_schema"],
        json!({"id":"parley.compat","version":"1.0.0"})
    );
    assert_eq!(result["compatible"], false);
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "compat.refused");
    assert_eq!(error["run"], result["run"]);
    result
}

fn admitted(output: &Output, input: &str, status: i32) -> Vec<Value> {
    assert_eq!(
        output.status.code(),
        Some(status),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = lines(&output.stdout);
    assert_eq!(stdout[0]["event"], "run");
    assert_eq!(stdout.last().unwrap()["status"], status);
    assert!(stdout.iter().all(|row| row["event"] != "compat"));
    let receipt = lines(&fs::read(stdout[0]["paths"]["receipt"].as_str().unwrap()).unwrap());
    let decisions: Vec<_> = receipt
        .iter()
        .filter(|line| line["detail"]["compat"].is_object())
        .collect();
    assert_eq!(decisions.len(), 1);
    let step = decisions[0];
    assert_eq!(step["event"], "receipt.step");
    let result = &step["detail"]["compat"];
    validate(result);
    assert_eq!(result["run"], stdout[0]["run"]);
    assert_eq!(result["contract_digest"], digest(input.as_bytes()));
    assert_eq!(result["status"], "compatible");
    assert_eq!(result["compatible"], true);
    assert_eq!(result["capabilities_ok"], true);
    assert_eq!(result["version_ok"], true);
    stdout
}

#[test]
fn declared_install_creates_only_the_canonical_task_template() {
    let input = contract("=0.1.0", &["templates.install"]);
    let root = fixture(&input);
    let store = root.path().join("store 雪");
    let mut expected = snapshot(&store);
    expected.insert(store.join("task.md"), Some(TASK.to_vec()));
    let output = binary(root.path())
        .args(["--skill-contract", "contract.json"])
        .args(INSTALL)
        .output()
        .unwrap();
    admitted(&output, &input, 0);
    assert_eq!(snapshot(&store), expected);
}

#[test]
fn installed_file_is_never_overwritten_on_an_admitted_conflict() {
    let input = contract("=0.1.0", &["templates.install"]);
    let root = fixture(&input);
    let store = root.path().join("store 雪");
    fs::write(store.join("task.md"), b"operator content").unwrap();
    let before = snapshot(&store);
    let output = binary(root.path())
        .args(INSTALL)
        .arg(FLAG)
        .output()
        .unwrap();
    admitted(&output, &input, 2);
    assert_eq!(snapshot(&store), before);
}

#[test]
fn replay_only_contract_cannot_install_even_after_a_successful_standalone_check() {
    let input = contract("=0.1.0", &["plan.replay"]);
    let root = fixture(&input);
    let check = binary(root.path())
        .args(["compat", "--contract", "contract.json"])
        .output()
        .unwrap();
    assert!(check.status.success());
    let result = refused(root.path(), binary(root.path()).args(INSTALL).arg(FLAG), 3);
    validate(&result);
    assert_eq!(result["contract_digest"], digest(input.as_bytes()));
    assert_eq!(result["capabilities_ok"], false);
    assert_eq!(
        result["missing"],
        json!([{"id":"templates.install","version":1}])
    );
}

#[test]
fn replay_retains_the_plan_and_embeds_the_admitted_contract() {
    let input = contract("=0.1.0", &["templates.install", "plan.replay"]);
    let root = fixture(&input);
    let output = binary(root.path()).arg(FLAG).args(REPLAY).output().unwrap();
    let stdout = admitted(&output, &input, 0);
    assert_eq!(stdout[1]["frontier"], json!(["example/tasks#1"]));
}

#[test]
fn malformed_bundle_does_not_reclassify_an_admitted_inferred_replay() {
    let input = contract("=0.1.0", &["plan.replay"]);
    let root = fixture(&input);
    fs::write(root.path().join("bundle.json"), "{}").unwrap();
    let output = binary(root.path())
        .args(["--offline", FLAG, "--from-bundle=bundle.json"])
        .output()
        .unwrap();
    admitted(&output, &input, 2);
    assert_eq!(lines(&output.stderr)[0]["event"], "error");
}

#[test]
fn install_only_contract_cannot_replay_an_inferred_plan() {
    let root = fixture(&contract("=0.1.0", &["templates.install"]));
    let result = refused(
        root.path(),
        binary(root.path()).arg(FLAG).args(&REPLAY[1..]),
        3,
    );
    assert_eq!(result["missing"], json!([{"id":"plan.replay","version":1}]));
}

#[test]
fn direct_commands_and_live_planning_cannot_reuse_replay_permission() {
    let root = fixture(&contract("=0.1.0", &["plan.replay"]));
    for args in [
        &["create", "--help", FLAG][..],
        &[
            "explore",
            "--bundle",
            "bundle.json",
            "--out",
            "viewer.html",
            FLAG,
        ],
        &[FLAG, "capabilities", "--json"],
        &["plan", "--from-github", FLAG],
        &[FLAG, "--from-github"],
        &["plan", "--alias-settings", "none", FLAG],
        &["plan", "--from-record", "none", "--offline", FLAG],
    ] {
        let result = refused(root.path(), binary(root.path()).args(args), 3);
        assert_eq!(result["capabilities_ok"], false);
    }
}

#[test]
fn refusal_checks_the_entire_contract_before_mutation() {
    for (range, ids, exit) in [
        (">9.0.0", &["templates.install"][..], 2),
        ("=0.1.0", &["templates.install", "unsupported"], 3),
        (">9.0.0", &["plan.replay"], 4),
    ] {
        let root = fixture(&contract(range, ids));
        let result = refused(
            root.path(),
            binary(root.path()).arg(FLAG).args(INSTALL),
            exit,
        );
        assert_eq!(result["status"], "incompatible");
        assert_eq!(result["version_ok"], exit == 3);
        assert_eq!(result["capabilities_ok"], exit == 2);
    }
}

#[test]
fn invalid_guard_syntax_never_starts_a_run() {
    let root = fixture(&contract("=0.1.0", &["plan.replay"]));
    for args in [
        &[FLAG, FLAG, "plan"][..],
        &["plan", "--offline", "--from-bundle", "--skill-contract"],
        &[FLAG, "plan", "--offline", "--from-bundle"],
        &["--skill-contract=", "create", "--help"],
        &[FLAG, "templates", "install", "--to"],
    ] {
        let result = refused(root.path(), binary(root.path()).args(args), 5);
        assert_eq!(result["status"], "invalid_request");
        assert!(result["contract_digest"].is_null());
    }
}

#[test]
fn contract_redaction_cannot_allow_an_unverifiable_mutation() {
    let root = fixture(&contract("=0.1.0", &["templates.install"]));
    let result = refused(
        root.path(),
        binary(root.path())
            .env("GH_TOKEN", "taskalisk")
            .arg(FLAG)
            .args(INSTALL),
        6,
    );
    assert_eq!(result["status"], "indeterminate");
    assert!(result["skill"].is_null());
}

#[test]
fn catalog_install_vector_identifies_the_exact_file_to_inspect() {
    let dir = tempfile::tempdir().unwrap();
    let output = binary(dir.path())
        .args(["capabilities", "--json"])
        .output()
        .unwrap();
    let rows = lines(&output.stdout);
    let operation = rows[1]["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == "templates.install" && entry["version"] == 1)
        .expect("install capability");
    assert_eq!(
        operation["operation"],
        "templates install --to DIR [--repo OWNER/REPO]"
    );
    let vector = &operation["fixtures"][0];
    let scenario: Value = serde_json::from_str(vector["bundle_json"].as_str().unwrap()).unwrap();
    assert_eq!(scenario["expected_file"], "task.md");
    assert_eq!(scenario["sha256"], digest(TASK));
    assert_eq!(vector["expected_exit"], 0);
}

#[test]
fn a_different_revision_does_not_declare_the_install_operation() {
    let mut document: Value =
        serde_json::from_str(&contract("=0.1.0", &["templates.install"])).unwrap();
    document["requires"]["capabilities"][0]["version"] = json!(2);
    let root = fixture(&document.to_string());
    let result = refused(root.path(), binary(root.path()).arg(FLAG).args(INSTALL), 3);
    assert_eq!(
        result["missing"],
        json!([
            {"id":"templates.install","version":1},
            {"id":"templates.install","version":2}
        ])
    );
}

#[test]
fn malformed_contract_records_the_rejected_bytes_before_dispatch() {
    let root = fixture("{");
    let result = refused(root.path(), binary(root.path()).arg(FLAG).args(INSTALL), 5);
    assert_eq!(result["contract_digest"], digest(b"{"));
    assert_eq!(result["status"], "invalid_request");
}

#[test]
fn unreadable_contract_prevents_receipt_creation_for_a_direct_command() {
    let root = fixture(&contract("=0.1.0", &["plan.replay"]));
    let result = refused(
        root.path(),
        binary(root.path()).args(["create", "--help", "--skill-contract=missing.json"]),
        6,
    );
    assert_eq!(result["status"], "indeterminate");
    assert!(result["contract_digest"].is_null());
}

#[test]
fn empty_replay_source_is_invalid_before_capability_checks() {
    let root = fixture(&contract("=0.1.0", &["plan.replay"]));
    for args in [
        &[FLAG, "plan", "--offline", "--from-bundle="][..],
        &[
            "--skill-contract",
            "contract.json",
            "plan",
            "--offline",
            "--from-bundle",
            "",
        ],
    ] {
        let result = refused(root.path(), binary(root.path()).args(args), 5);
        assert_eq!(result["status"], "invalid_request");
    }
}

#[test]
fn create_treats_guard_shaped_titles_as_values() {
    let root = fixture(&contract("=0.1.0", &["plan.replay"]));
    fs::write(
        root.path().join("draft.md"),
        "```yaml\n.dag: issue-dag/2\n.kind: task\n.type: feature\n.blocked_by: []\n```\n",
    )
    .unwrap();
    for title in [FLAG, "--skill-contract"] {
        let output = binary(root.path())
            .args([
                "create",
                "--title",
                title,
                "--repo",
                "a/b",
                "--body-file",
                "draft.md",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{title}");
        let events = lines(&output.stdout);
        let preview = events
            .iter()
            .find(|event| event["status"] == "approval_required")
            .unwrap();
        assert_eq!(preview["title"], title);
    }
}

#[cfg(unix)]
#[test]
fn install_prunes_completed_receipts_when_output_does_not_yet_exist() {
    let input = contract("=0.1.0", &["templates.install"]);
    let root = fixture(&input);
    let receipts = root.path().join(".parley/receipts");
    fs::create_dir_all(&receipts).unwrap();
    for id in 0..50 {
        fs::write(
            receipts.join(format!("{id}.jsonl")),
            "{\"event\":\"receipt.head\",\"tool\":\"taskalisk\"}\n{\"event\":\"end\"}\n",
        )
        .unwrap();
    }
    let output = binary(root.path())
        .arg(FLAG)
        .args(INSTALL)
        .output()
        .unwrap();
    admitted(&output, &input, 0);
    let count = fs::read_dir(receipts)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .count();
    assert_eq!(count, 50);
}

#[test]
fn create_title_does_not_displace_a_separate_guard() {
    let root = fixture(&contract("=0.1.0", &["plan.replay"]));
    for args in [
        [
            FLAG,
            "create",
            "--title",
            "--skill-contract=literal",
            "--help",
        ],
        [
            "create",
            "--title",
            "--skill-contract=literal",
            "--help",
            FLAG,
        ],
    ] {
        let result = refused(root.path(), binary(root.path()).args(args), 3);
        assert_eq!(result["capabilities_ok"], false);
    }
}

#[path = "skill_dispatch/preflight.rs"]
mod preflight;

// TD05P. Read the tracked canonical inputs independently of the binary's
// inventory, including config.yml. Exercise the binary from a fresh directory.
#[test]
fn repository_install_matches_the_whole_canonical_directory() {
    let input = contract("=0.1.0", &["templates.install"]);
    let root = fixture(&input);
    let store = root.path().join("store 雪");
    let mut expected = snapshot(&store);
    let canonical =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/taskalisk/templates/issue");
    for entry in fs::read_dir(canonical).unwrap() {
        let entry = entry.unwrap();
        if !entry.file_name().to_string_lossy().starts_with('.') {
            let bytes = fs::read_to_string(entry.path())
                .unwrap()
                .replace("OWNER/REPO#NEW", "Example/Repo_1.2#NEW")
                .into_bytes();
            expected.insert(store.join(entry.file_name()), Some(bytes));
        }
    }
    let output = binary(root.path())
        .arg(FLAG)
        .args(INSTALL)
        .args(["--repo", "Example/Repo_1.2"])
        .output()
        .unwrap();
    admitted(&output, &input, 0);
    assert_eq!(snapshot(&store), expected);
}

#[test]
fn repository_install_checks_even_the_last_name_before_writing() {
    let input = contract("=0.1.0", &["templates.install"]);
    let root = fixture(&input);
    let store = root.path().join("store 雪");
    fs::write(store.join("workstream.md"), "local copy").unwrap();
    let before = snapshot(&store);
    let output = binary(root.path())
        .arg(FLAG)
        .args(INSTALL)
        .args(["--repo", "a/b"])
        .output()
        .unwrap();
    admitted(&output, &input, 2);
    assert_eq!(snapshot(&store), before);
}

#[test]
fn repository_install_requires_the_pair_even_with_a_valid_repository() {
    let root = fixture(&contract("=0.1.0", &["plan.replay"]));
    let result = refused(
        root.path(),
        binary(root.path())
            .arg(FLAG)
            .args(INSTALL)
            .args(["--repo", "a/b"]),
        3,
    );
    assert_eq!(
        result["missing"],
        json!([{"id":"templates.install","version":1}])
    );
}

#[test]
fn repository_install_rejects_invalid_names_before_starting() {
    let root = fixture(&contract("=0.1.0", &["templates.install"]));
    for repo in [
        "", "no-slash", "/repo", "a/b/c", "a/..", "./b", "a/b#1", "a/b\n",
    ] {
        let result = refused(
            root.path(),
            binary(root.path())
                .arg(FLAG)
                .args(INSTALL)
                .args(["--repo", repo]),
            5,
        );
        assert_eq!(result["status"], "invalid_request");
    }
}

#[cfg(unix)]
#[test]
fn repository_install_respects_dangling_symlinks_before_writing() {
    let input = contract("=0.1.0", &["templates.install"]);
    let root = fixture(&input);
    let store = root.path().join("store 雪");
    let link = store.join("workstream.md");
    std::os::unix::fs::symlink("missing", &link).unwrap();
    let output = binary(root.path())
        .arg(FLAG)
        .args(INSTALL)
        .args(["--repo", "a/b"])
        .output()
        .unwrap();
    admitted(&output, &input, 2);
    assert_eq!(fs::read_link(link).unwrap(), Path::new("missing"));
    assert_eq!(fs::read_dir(&store).unwrap().count(), 2);
    assert_eq!(fs::read(store.join("other.md")).unwrap(), b"keep");
}

// Python builds and inspects the archive. The operations inside the extracted
// skill get only the copied Taskalisk executable on their search path.
#[test]
fn planning_archive_uses_the_guarded_binary_without_a_runtime_interpreter() {
    check_archive("tests/planning_archive.py");
}

#[test]
fn skill_claim_execution_preflight() {
    check_archive("tests/execution_archive.py");
}

fn check_archive(script: &str) {
    let output = Command::new("python3")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args([script, env!("CARGO_BIN_EXE_taskalisk"), "HEAD"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn combined_candidate_requires_all_three_guarded_skill_workflows() {
    check_archive("tests/skill_candidate.py");
}
