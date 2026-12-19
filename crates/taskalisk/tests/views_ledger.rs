//! The view publication ledger on `refs/heads/taskalisk/views-state` over a
//! real temporary repository (flyingrobots/taskalisk#378, ADR 0017
//! sections 3 and 4): initial capture, a write-ahead intent, settlement,
//! no commit for an unchanged run, reconciliation of the four
//! interrupted-write states, and fast-forward-only updates. Nothing here
//! talks to GitHub or pushes a ref anywhere.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use issue_dag_git::GitRepository;
use taskalisk::views_ledger::{
    BASELINE_REF, Baseline, CommentIdentity, Digest, IntentDecision, Ledger, LedgerEntry,
    LedgerError, Observation, ProfileIdentity, Publication, PublicationOutcome, RendererIdentity,
    RunIdentity, STATE_REF, Settlement, TIP_REF, classify,
};

/// A directory that is removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "taskalisk-views-ledger-{label}-{}-{n}",
            std::process::id()
        ));
        if base.exists() {
            fs::remove_dir_all(&base).expect("clear a stale scratch directory");
        }
        fs::create_dir_all(&base).expect("create a scratch directory");
        Self(base.canonicalize().expect("canonical scratch path"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs git for the fixture, isolated from the caller's configuration.
fn git(dir: &Path, args: &[&str]) -> String {
    git_with_input(dir, args, None)
}

fn git_with_input(dir: &Path, args: &[&str], input: Option<&[u8]>) -> String {
    use std::io::Write as _;
    use std::process::Stdio;
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(name);
        }
    }
    let mut child = command
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run git");
    let mut stdin = child.stdin.take().expect("stdin");
    if let Some(input) = input {
        stdin.write_all(input).expect("write stdin");
    }
    drop(stdin);
    let output = child.wait_with_output().expect("wait for git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("utf-8")
        .trim()
        .to_owned()
}

/// A consumer repository with one commit on `main`, opened.
fn fixture(scratch: &Scratch) -> (PathBuf, GitRepository) {
    let repo = scratch.0.join("repo");
    fs::create_dir(&repo).expect("create repo dir");
    git(&repo, &["init", "-q"]);
    fs::write(repo.join("README.md"), "consumer\n").expect("write");
    git(&repo, &["add", "README.md"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    let opened = GitRepository::open(&repo).expect("open");
    (repo, opened)
}

fn target(comment_id: u64) -> CommentIdentity {
    CommentIdentity::new("owner/repo", 146, comment_id, "github-actions[bot]").expect("target")
}

fn publication(target: CommentIdentity, run: &str) -> Publication {
    Publication {
        target,
        view_digest: Digest::of(b"view inputs"),
        renderer: RendererIdentity::new(1),
        profile: ProfileIdentity::new("taskalisk/cross-repository-pull-requests/1"),
        run: RunIdentity::new(run),
    }
}

/// The number of commits on the state branch.
fn ledger_commits(repo: &Path) -> usize {
    let tip = git(repo, &["for-each-ref", "--format=%(objectname)", STATE_REF]);
    if tip.is_empty() {
        return 0;
    }
    git(repo, &["rev-list", "--count", &tip])
        .parse()
        .expect("a count")
}

fn state_tip(repo: &Path) -> String {
    git(repo, &["rev-parse", STATE_REF])
}

/// Body digests: the prior comment, the intended one, and an edit.
fn bodies() -> (Digest, Digest, Digest) {
    (
        Digest::of(b"<!-- taskalisk:view v1 --> previous body"),
        Digest::of(b"<!-- taskalisk:view v1 --> intended body"),
        Digest::of(b"edited by someone else"),
    )
}

/// A ledger with the target captured at `previous` and an intent towards
/// `intended` recorded and not settled.
fn interrupted(repo: &GitRepository) -> (Digest, Digest, Digest) {
    let (previous, intended, other) = bodies();
    let mut ledger = Ledger::open_unchecked(repo).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    assert_eq!(
        ledger
            .record_intent(&publication(target(1), "run-1"), Some(&previous), &intended)
            .expect("intent"),
        IntentDecision::Recorded
    );
    (previous, intended, other)
}

/// The issue's golden case: the initial capture is one commit, the intent
/// and its settlement are two more, and an unchanged re-run adds none, so
/// the branch ends with three commits.
#[test]
fn golden_intent_then_settlement_then_unchanged_rerun_commits_twice_then_never() {
    let scratch = Scratch::new("golden");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let head = git(&repo, &["rev-parse", "HEAD"]);

    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("initial capture");
    let captured = ledger_commits(&repo);
    assert_eq!(captured, 1, "the initial capture is the first commit");

    // Run 1: intent, then settlement through observation.
    let first = publication(target(1), "run-1");
    assert_eq!(
        ledger
            .record_intent(&first, Some(&previous), &intended)
            .expect("intent"),
        IntentDecision::Recorded
    );
    assert_eq!(
        ledger
            .settle(&first.target, Some(&intended))
            .expect("settle"),
        Settlement::Settled
    );
    assert_eq!(ledger_commits(&repo) - captured, 2);

    // Run 2, a fresh process: nothing changed, so nothing is committed.
    let tip = state_tip(&repo);
    let mut again = Ledger::open_unchecked(&opened).expect("reopen");
    let second = publication(target(1), "run-2");
    assert_eq!(
        again
            .settle(&second.target, Some(&intended))
            .expect("nothing pending"),
        Settlement::NothingPending
    );
    assert_eq!(
        again
            .record_intent(&second, Some(&intended), &intended)
            .expect("unchanged"),
        IntentDecision::Unchanged
    );
    assert_eq!(state_tip(&repo), tip, "an unchanged run makes no commit");
    assert_eq!(ledger_commits(&repo) - captured, 2);

    // The settled receipt binds every field ADR 0017 names.
    let log = again.log(&first.target).expect("log");
    assert_eq!(log.verified(), Some(&intended));
    assert_eq!(log.pending(), None);
    let Some(LedgerEntry::Receipt(receipt)) = log.entries().last() else {
        panic!("the last entry is not a receipt: {:?}", log.entries());
    };
    assert_eq!(receipt.target, first.target);
    assert_eq!(receipt.previous_body_digest, previous);
    assert_eq!(receipt.intended_body_digest, intended);
    assert_eq!(receipt.observed_body_digest, Some(intended.clone()));
    assert_eq!(receipt.view_digest, first.view_digest);
    assert_eq!(receipt.renderer, first.renderer);
    assert_eq!(receipt.profile, first.profile);
    assert_eq!(receipt.run, first.run);
    assert_eq!(receipt.outcome, PublicationOutcome::WrittenAndVerified);

    // The consumer's branch, index and work tree are never touched.
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&repo, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");
}

#[test]
fn the_ledger_file_is_one_json_log_per_target() {
    let scratch = Scratch::new("layout");
    let (repo, opened) = fixture(&scratch);
    let (previous, _, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1234), "run-0"), &previous)
        .expect("capture");
    let tree = git(&repo, &["ls-tree", "--name-only", STATE_REF]);
    assert_eq!(tree, "owner~repo~146~1234.json");
    let text = git(
        &repo,
        &["show", &format!("{STATE_REF}:owner~repo~146~1234.json")],
    );
    let json: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(json["version"], 1);
    assert_eq!(json["target"]["repository"], "owner/repo");
    assert_eq!(json["target"]["issue"], 146);
    assert_eq!(json["target"]["comment_id"], 1234);
    assert_eq!(json["target"]["expected_author"], "github-actions[bot]");
    assert_eq!(json["entries"][0]["receipt"]["outcome"], "captured");
}

#[test]
fn a_captured_target_is_never_captured_again() {
    let scratch = Scratch::new("recapture");
    let (repo, opened) = fixture(&scratch);
    let (previous, _, other) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let tip = state_tip(&repo);
    let refused = ledger.capture(&publication(target(1), "run-1"), &other);
    assert!(
        matches!(refused, Err(LedgerError::Recapture { .. })),
        "{refused:?}"
    );
    assert_eq!(state_tip(&repo), tip);
}

#[test]
fn classify_maps_the_four_observations() {
    let (previous, intended, other) = bodies();
    assert_eq!(
        classify(&previous, &intended, Some(&previous)),
        Observation::Previous
    );
    assert_eq!(
        classify(&previous, &intended, Some(&intended)),
        Observation::Intended
    );
    assert_eq!(
        classify(&previous, &intended, Some(&other)),
        Observation::Neither
    );
    assert_eq!(
        classify(&previous, &intended, None),
        Observation::CannotObserve
    );
}

#[test]
fn reconcile_previous_closes_the_intent_and_keeps_the_previous_baseline() {
    let scratch = Scratch::new("reconcile-previous");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = interrupted(&opened);
    let before = ledger_commits(&repo);
    let mut next_run = Ledger::open_unchecked(&opened).expect("open");
    assert_eq!(
        next_run
            .settle(&target(1), Some(&previous))
            .expect("reconcile"),
        Settlement::NotVisible
    );
    assert_eq!(ledger_commits(&repo), before + 1);
    let log = next_run.log(&target(1)).expect("log");
    assert_eq!(log.verified(), Some(&previous));
    assert_eq!(log.pending(), None);
    let Some(LedgerEntry::Receipt(receipt)) = log.entries().last() else {
        panic!("no receipt");
    };
    assert_eq!(receipt.outcome, PublicationOutcome::Failed);
    assert_eq!(receipt.observed_body_digest, Some(previous.clone()));
    // A new publication may now be attempted.
    assert_eq!(
        next_run
            .record_intent(&publication(target(1), "run-2"), Some(&previous), &intended)
            .expect("new intent"),
        IntentDecision::Recorded
    );
}

#[test]
fn reconcile_intended_settles_through_observation() {
    let scratch = Scratch::new("reconcile-intended");
    let (repo, opened) = fixture(&scratch);
    let (_, intended, _) = interrupted(&opened);
    let before = ledger_commits(&repo);
    let mut next_run = Ledger::open_unchecked(&opened).expect("open");
    assert_eq!(
        next_run
            .settle(&target(1), Some(&intended))
            .expect("reconcile"),
        Settlement::Settled
    );
    assert_eq!(ledger_commits(&repo), before + 1);
    let log = next_run.log(&target(1)).expect("log");
    assert_eq!(log.verified(), Some(&intended));
    assert_eq!(log.pending(), None);
    let Some(LedgerEntry::Receipt(receipt)) = log.entries().last() else {
        panic!("no receipt");
    };
    assert_eq!(receipt.outcome, PublicationOutcome::WrittenAndVerified);
    assert_eq!(receipt.run, RunIdentity::new("run-1"), "the intent's run");
}

#[test]
fn reconcile_neither_records_the_mismatch_and_refuses_as_drift() {
    let scratch = Scratch::new("reconcile-neither");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, other) = interrupted(&opened);
    let before = ledger_commits(&repo);
    let mut next_run = Ledger::open_unchecked(&opened).expect("open");
    let refused = next_run.settle(&target(1), Some(&other));
    assert!(
        matches!(&refused, Err(LedgerError::Drifted { observed, .. }) if *observed == other),
        "{refused:?}"
    );
    assert_eq!(refused.unwrap_err().finding(), Some("view.drifted"));
    assert_eq!(
        ledger_commits(&repo),
        before + 1,
        "the mismatch is evidence"
    );
    let log = next_run.log(&target(1)).expect("log");
    assert_eq!(log.pending(), None);
    let Some(LedgerEntry::Receipt(receipt)) = log.entries().last() else {
        panic!("no receipt");
    };
    assert_eq!(receipt.outcome, PublicationOutcome::Mismatch);
    assert_eq!(receipt.observed_body_digest, Some(other.clone()));

    // The drift is never adopted: every later write is refused, whatever
    // the comment shows, and a repeated settlement commits nothing.
    let tip = state_tip(&repo);
    for observed in [&previous, &intended, &other] {
        let refused =
            next_run.record_intent(&publication(target(1), "run-2"), Some(observed), &intended);
        assert!(
            matches!(refused, Err(LedgerError::Drifted { .. })),
            "{refused:?}"
        );
    }
    assert!(matches!(
        next_run.settle(&target(1), Some(&other)),
        Err(LedgerError::Drifted { .. })
    ));
    assert_eq!(state_tip(&repo), tip);
}

#[test]
fn reconcile_cannot_observe_keeps_the_intent_open_and_refuses_as_unverified() {
    let scratch = Scratch::new("reconcile-unknown");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = interrupted(&opened);
    let tip = state_tip(&repo);
    let mut next_run = Ledger::open_unchecked(&opened).expect("open");
    let refused = next_run.settle(&target(1), None);
    assert!(
        matches!(&refused, Err(LedgerError::Unverified { .. })),
        "{refused:?}"
    );
    assert_eq!(refused.unwrap_err().finding(), Some("view.unverified"));
    assert_eq!(state_tip(&repo), tip, "an unknown outcome commits nothing");
    let log = next_run.log(&target(1)).expect("log");
    assert!(log.pending().is_some(), "the outcome remains unknown");
    assert_eq!(log.verified(), Some(&previous));
    // No new publication is attempted while the intent is open.
    let refused =
        next_run.record_intent(&publication(target(1), "run-2"), Some(&previous), &intended);
    assert!(
        matches!(refused, Err(LedgerError::Unverified { .. })),
        "{refused:?}"
    );
    assert_eq!(state_tip(&repo), tip);
}

#[test]
fn an_intent_is_refused_unless_the_observed_body_is_the_verified_one() {
    let scratch = Scratch::new("preflight");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, other) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let tip = state_tip(&repo);
    let drifted = ledger.record_intent(&publication(target(1), "run-1"), Some(&other), &intended);
    assert!(
        matches!(&drifted, Err(LedgerError::Drifted { verified, observed, .. })
            if *verified == previous && *observed == other),
        "{drifted:?}"
    );
    let unobserved = ledger.record_intent(&publication(target(1), "run-1"), None, &intended);
    assert!(
        matches!(unobserved, Err(LedgerError::Unverified { .. })),
        "{unobserved:?}"
    );
    assert_eq!(state_tip(&repo), tip);
}

#[test]
fn a_missing_state_branch_is_unverified() {
    let scratch = Scratch::new("missing-branch");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    for refused in [
        ledger
            .record_intent(&publication(target(1), "run-1"), Some(&previous), &intended)
            .map(|_| ()),
        ledger.settle(&target(1), Some(&previous)).map(|_| ()),
        ledger.log(&target(1)).map(|_| ()),
    ] {
        let error = refused.expect_err("refused");
        assert!(matches!(error, LedgerError::Unverified { .. }), "{error:?}");
        assert_eq!(error.finding(), Some("view.unverified"));
    }
    assert_eq!(ledger_commits(&repo), 0, "nothing is created");
}

#[test]
fn a_target_without_evidence_is_unverified() {
    let scratch = Scratch::new("missing-target");
    let (_repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let refused =
        ledger.record_intent(&publication(target(2), "run-1"), Some(&previous), &intended);
    assert!(
        matches!(refused, Err(LedgerError::Unverified { .. })),
        "{refused:?}"
    );
}

/// Replaces the target's file on the state branch with `bytes`, as a
/// fast-forward commit someone else made.
fn overwrite_log(repo: &Path, bytes: &[u8]) {
    let tip = state_tip(repo);
    let blob = git_with_input(repo, &["hash-object", "-w", "--stdin"], Some(bytes));
    let entry = format!("100644 blob {blob}\towner~repo~146~1.json\n");
    let tree = git_with_input(repo, &["mktree"], Some(entry.as_bytes()));
    let commit = git(repo, &["commit-tree", &tree, "-p", &tip, "-m", "tamper"]);
    git(repo, &["update-ref", STATE_REF, &commit, &tip]);
}

#[test]
fn a_corrupted_receipt_log_is_unverified() {
    let scratch = Scratch::new("corrupt");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let original = git(
        &repo,
        &["show", &format!("{STATE_REF}:owner~repo~146~1.json")],
    );
    let corruptions = [
        b"{not json".to_vec(),
        b"{}".to_vec(),
        original.replace("captured", "invented").into_bytes(),
        original
            .replace("\"issue\": 146", "\"issue\": 147")
            .into_bytes(),
        original
            .replace(&previous.to_string(), "not-a-digest")
            .into_bytes(),
        format!("{original}{original}").into_bytes(),
    ];
    for corrupt in corruptions {
        assert_ne!(
            corrupt,
            original.as_bytes(),
            "each corruption changes the log"
        );
        overwrite_log(&repo, &corrupt);
        let tip = state_tip(&repo);
        let refused =
            ledger.record_intent(&publication(target(1), "run-1"), Some(&previous), &intended);
        assert!(
            matches!(refused, Err(LedgerError::Unverified { .. })),
            "{:?}: {refused:?}",
            String::from_utf8_lossy(&corrupt)
        );
        assert_eq!(state_tip(&repo), tip);
    }
}

#[test]
fn a_rewritten_state_branch_is_refused_as_non_fast_forward() {
    let scratch = Scratch::new("rewritten");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    // Someone force-moves the branch to an unrelated history.
    let forged = git(
        &repo,
        &[
            "commit-tree",
            &git(&repo, &["rev-parse", "HEAD^{tree}"]),
            "-m",
            "forged",
        ],
    );
    git(&repo, &["update-ref", STATE_REF, &forged]);
    let refused =
        ledger.record_intent(&publication(target(1), "run-1"), Some(&previous), &intended);
    let error = refused.expect_err("refused");
    assert!(
        matches!(error, LedgerError::NotFastForward { .. }),
        "{error:?}"
    );
    assert_eq!(error.finding(), Some("view.unverified"));
    assert_eq!(state_tip(&repo), forged, "the ledger never moves it back");
}

#[test]
fn a_competing_fast_forward_is_read_and_built_on() {
    let scratch = Scratch::new("competing");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let mut theirs = Ledger::open_unchecked(&opened).expect("open a second writer");
    let mut ours = Ledger::open_unchecked(&opened).expect("open a third writer");
    theirs
        .capture(&publication(target(2), "run-a"), &previous)
        .expect("their capture");
    let after_theirs = state_tip(&repo);
    assert_eq!(
        ours.record_intent(&publication(target(1), "run-b"), Some(&previous), &intended)
            .expect("our intent on top of theirs"),
        IntentDecision::Recorded
    );
    assert_eq!(
        git(&repo, &["rev-parse", &format!("{STATE_REF}^")]),
        after_theirs,
        "our commit's parent is their commit, never a sibling"
    );
    assert!(
        ours.log(&target(2))
            .expect("their target")
            .verified()
            .is_some()
    );
}

/// Builds well-formed log files whose histories the protocol cannot
/// produce, so each reaches the replay rather than failing to decode.
mod forged {
    use super::{
        CommentIdentity, Digest, LedgerEntry, ProfileIdentity, PublicationOutcome,
        RendererIdentity, RunIdentity, bodies, publication, target,
    };
    use taskalisk::views_ledger::{PublicationIntent, PublicationReceipt};

    /// The same comment with another expected author: the same file name,
    /// another target.
    pub fn other_author() -> CommentIdentity {
        CommentIdentity::new("owner/repo", 146, 1, "someone-else").expect("target")
    }

    /// An intent, after `bend` changes it.
    pub fn intent_with(
        previous: &Digest,
        intended: &Digest,
        bend: impl FnOnce(&mut PublicationIntent),
    ) -> LedgerEntry {
        let p = publication(target(1), "run-1");
        let mut intent = PublicationIntent {
            target: p.target,
            previous_body_digest: previous.clone(),
            intended_body_digest: intended.clone(),
            view_digest: p.view_digest,
            renderer: p.renderer,
            profile: p.profile,
            run: p.run,
        };
        bend(&mut intent);
        LedgerEntry::Intent(intent)
    }

    pub fn intent(previous: &Digest, intended: &Digest) -> LedgerEntry {
        intent_with(previous, intended, |_| {})
    }

    /// A receipt observing `observed` (nothing, when `None`), after `bend`
    /// changes it.
    pub fn receipt_with(
        previous: &Digest,
        intended: &Digest,
        observed: Option<&Digest>,
        outcome: PublicationOutcome,
        bend: impl FnOnce(&mut PublicationReceipt),
    ) -> LedgerEntry {
        let p = publication(target(1), "run-1");
        let mut receipt = PublicationReceipt {
            target: p.target,
            previous_body_digest: previous.clone(),
            intended_body_digest: intended.clone(),
            observed_body_digest: observed.cloned(),
            view_digest: p.view_digest,
            renderer: p.renderer,
            profile: p.profile,
            run: p.run,
            outcome,
        };
        bend(&mut receipt);
        LedgerEntry::Receipt(receipt)
    }

    pub fn receipt(
        previous: &Digest,
        intended: &Digest,
        observed: &Digest,
        outcome: PublicationOutcome,
    ) -> LedgerEntry {
        receipt_with(previous, intended, Some(observed), outcome, |_| {})
    }

    pub fn capture(body: &Digest) -> LedgerEntry {
        receipt(body, body, body, PublicationOutcome::Captured)
    }

    pub fn file(entries: &[LedgerEntry]) -> Vec<u8> {
        file_version(1, entries)
    }

    pub fn file_version(version: u64, entries: &[LedgerEntry]) -> Vec<u8> {
        let json = serde_json::json!({
            "version": version,
            "target": target(1),
            "entries": entries,
        });
        serde_json::to_vec_pretty(&json).expect("serialize")
    }

    /// A capture, an intent from `p` to `i`, and a `written-and-verified`
    /// receipt observing `i` that `bend` unbinds from the intent.
    fn unbound(
        p: &Digest,
        i: &Digest,
        bend: impl FnOnce(&mut PublicationReceipt),
    ) -> Vec<LedgerEntry> {
        vec![
            capture(p),
            intent(p, i),
            receipt_with(p, i, Some(i), PublicationOutcome::WrittenAndVerified, bend),
        ]
    }

    /// Each impossible history, named, as a list of entries.
    #[allow(clippy::too_many_lines)]
    pub fn impossible() -> Vec<(&'static str, Vec<LedgerEntry>)> {
        use PublicationOutcome::{Captured, Failed, Mismatch, WrittenAndVerified};
        let (p, i, o) = bodies();
        vec![
            (
                "a capture for another author",
                vec![receipt_with(&p, &p, Some(&p), Captured, |r| {
                    r.target = other_author();
                })],
            ),
            (
                "a capture whose intended body is not its previous body",
                vec![receipt_with(&p, &i, Some(&p), Captured, |_| {})],
            ),
            (
                "a capture that observed another body",
                vec![receipt_with(&p, &p, Some(&o), Captured, |_| {})],
            ),
            (
                "a capture that observed nothing",
                vec![receipt_with(&p, &p, None, Captured, |_| {})],
            ),
            (
                "an intent for another author",
                vec![
                    capture(&p),
                    intent_with(&p, &i, |intent| intent.target = other_author()),
                ],
            ),
            (
                "an intent that changes nothing",
                vec![capture(&p), intent(&p, &p)],
            ),
            (
                "a receipt for another author",
                unbound(&p, &i, |r| r.target = other_author()),
            ),
            (
                "a receipt from another previous body",
                unbound(&p, &i, |r| r.previous_body_digest = o.clone()),
            ),
            (
                "a receipt towards another intended body",
                unbound(&p, &i, |r| r.intended_body_digest = o.clone()),
            ),
            (
                "a receipt for another view",
                unbound(&p, &i, |r| r.view_digest = Digest::of(b"another view")),
            ),
            (
                "a receipt from another renderer",
                unbound(&p, &i, |r| r.renderer = RendererIdentity::new(2)),
            ),
            (
                "a receipt under another profile",
                unbound(&p, &i, |r| r.profile = ProfileIdentity::new("another")),
            ),
            (
                "a receipt from another run",
                unbound(&p, &i, |r| r.run = RunIdentity::new("another run")),
            ),
            (
                "written-and-verified that observed nothing",
                vec![
                    capture(&p),
                    intent(&p, &i),
                    receipt_with(&p, &i, None, WrittenAndVerified, |_| {}),
                ],
            ),
            (
                "failed that observed nothing",
                vec![
                    capture(&p),
                    intent(&p, &i),
                    receipt_with(&p, &i, None, Failed, |_| {}),
                ],
            ),
            (
                "mismatch that observed nothing",
                vec![
                    capture(&p),
                    intent(&p, &i),
                    receipt_with(&p, &i, None, Mismatch, |_| {}),
                ],
            ),
            (
                "mismatch observing the intended body",
                vec![capture(&p), intent(&p, &i), receipt(&p, &i, &i, Mismatch)],
            ),
            ("no leading capture", vec![intent(&p, &i)]),
            ("two captures", vec![capture(&p), capture(&p)]),
            (
                "an intent from a body that is not the verified one",
                vec![capture(&p), intent(&o, &i)],
            ),
            (
                "a receipt with no open intent",
                vec![capture(&p), receipt(&p, &i, &i, WrittenAndVerified)],
            ),
            (
                "written-and-verified observing a third body",
                vec![
                    capture(&p),
                    intent(&p, &i),
                    receipt(&p, &i, &o, WrittenAndVerified),
                ],
            ),
            (
                "failed observing the intended body",
                vec![capture(&p), intent(&p, &i), receipt(&p, &i, &i, Failed)],
            ),
            (
                "mismatch observing the previous body",
                vec![capture(&p), intent(&p, &i), receipt(&p, &i, &p, Mismatch)],
            ),
            (
                "an entry after a mismatch",
                vec![
                    capture(&p),
                    intent(&p, &i),
                    receipt(&p, &i, &o, Mismatch),
                    intent(&p, &i),
                ],
            ),
            (
                "two open intents",
                vec![capture(&p), intent(&p, &i), intent(&p, &i)],
            ),
        ]
    }
}

#[test]
fn a_well_formed_history_the_protocol_cannot_produce_is_unverified() {
    let scratch = Scratch::new("forged");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");

    // The control: the same builder's valid history replays, so every case
    // below decodes and is refused by the replay, not by the decoder.
    overwrite_log(
        &repo,
        &forged::file(&[
            forged::capture(&previous),
            forged::intent(&previous, &intended),
            forged::receipt(
                &previous,
                &intended,
                &intended,
                PublicationOutcome::WrittenAndVerified,
            ),
        ]),
    );
    assert_eq!(
        ledger.log(&target(1)).expect("a valid history").verified(),
        Some(&intended)
    );

    for (name, entries) in forged::impossible() {
        overwrite_log(&repo, &forged::file(&entries));
        let refused = ledger.log(&target(1));
        assert!(
            matches!(&refused, Err(LedgerError::Unverified { why, .. }) if why.contains("corrupt")),
            "{name}: {refused:?}"
        );
    }

    // The valid history under any other log version.
    for version in [0, 2] {
        overwrite_log(
            &repo,
            &forged::file_version(version, &[forged::capture(&previous)]),
        );
        let refused = ledger.log(&target(1));
        assert!(
            matches!(&refused, Err(LedgerError::Unverified { why, .. }) if why.contains("version")),
            "version {version}: {refused:?}"
        );
    }
}

/// A log is evidence for the target it names, author included: the same
/// comment under another expected author shares the file but is not the
/// same target, and is never read as one.
#[test]
fn a_log_is_never_read_for_another_author() {
    let scratch = Scratch::new("author");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let tip = state_tip(&repo);
    let other = forged::other_author();
    let read = ledger.log(&other);
    assert!(
        matches!(&read, Err(LedgerError::Unverified { .. })),
        "log: {read:?}"
    );
    let settled = ledger.settle(&other, Some(&previous));
    assert!(
        matches!(&settled, Err(LedgerError::Unverified { .. })),
        "settle: {settled:?}"
    );
    let intent = ledger.record_intent(&publication(other, "run-1"), Some(&previous), &intended);
    assert!(
        matches!(&intent, Err(LedgerError::Unverified { .. })),
        "record_intent: {intent:?}"
    );
    assert_eq!(state_tip(&repo), tip);
}

#[test]
fn comment_identities_outside_github_names_are_refused() {
    for (repository, issue, comment_id, author) in [
        ("ownerrepo", 146, 1, "a"),
        ("owner/", 146, 1, "a"),
        ("/repo", 146, 1, "a"),
        ("own er/repo", 146, 1, "a"),
        ("owner/repo", 0, 1, "a"),
        ("owner/repo", 146, 0, "a"),
        ("owner/repo", 146, 1, ""),
        ("owner/repo", 146, 1, "some one"),
        ("owner/repo", 146, 1, "some\none"),
    ] {
        assert!(
            CommentIdentity::new(repository, issue, comment_id, author).is_err(),
            "{repository}#{issue} comment {comment_id} by {author:?}"
        );
    }
    assert_eq!(
        CommentIdentity::new("owner/repo", 146, 1, "GitHub-Actions[bot]").expect("target"),
        target(1),
        "a login is compared in lower case"
    );
}

#[test]
fn a_digest_is_exactly_64_lower_case_hexadecimal_digits() {
    assert!(Digest::try_from("a".repeat(64)).is_ok());
    for text in [
        "a".repeat(63),
        "a".repeat(65),
        "A".repeat(64),
        "g".repeat(64),
    ] {
        assert!(Digest::try_from(text.clone()).is_err(), "{text}");
    }
}

/// One open ledger never re-creates a branch deleted under it: capture,
/// `record_intent` and `settle` each refuse, and the branch stays absent.
#[test]
fn a_deleted_state_branch_is_never_recreated_by_an_open_ledger() {
    let scratch = Scratch::new("deleted");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    git(&repo, &["update-ref", "-d", STATE_REF]);
    let refusals = [
        ledger
            .capture(&publication(target(2), "run-1"), &previous)
            .map(|()| "captured"),
        ledger
            .record_intent(&publication(target(1), "run-1"), Some(&previous), &intended)
            .map(|_| "recorded"),
        ledger
            .settle(&target(1), Some(&previous))
            .map(|_| "settled"),
    ];
    for refused in refusals {
        assert!(
            matches!(&refused, Err(LedgerError::NotFastForward { to: None, .. })),
            "{refused:?}"
        );
        assert_eq!(
            git(&repo, &["for-each-ref", "--format=%(refname)", STATE_REF]),
            "",
            "the branch stays absent"
        );
    }
}

#[test]
fn owner_and_repository_case_never_make_a_second_target() {
    assert_eq!(
        CommentIdentity::new("Owner/Repo", 146, 1, "github-actions[bot]").expect("target"),
        target(1)
    );
    let scratch = Scratch::new("case");
    let (repo, opened) = fixture(&scratch);
    let (previous, _, other) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let tip = state_tip(&repo);
    let variant =
        CommentIdentity::new("OWNER/Repo", 146, 1, "github-actions[bot]").expect("target");
    let refused = ledger.capture(&publication(variant, "run-1"), &other);
    assert!(
        matches!(refused, Err(LedgerError::Recapture { .. })),
        "{refused:?}"
    );
    assert_eq!(state_tip(&repo), tip);
}

#[test]
fn a_comment_id_is_captured_for_one_target_only() {
    let scratch = Scratch::new("comment-id");
    let (repo, opened) = fixture(&scratch);
    let (previous, _, other) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let tip = state_tip(&repo);
    for (repository, issue, author) in [
        ("owner/repo", 147, "github-actions[bot]"),
        ("other/repo", 146, "github-actions[bot]"),
        ("owner/repo", 146, "someone-else"),
    ] {
        let rebound = CommentIdentity::new(repository, issue, 1, author).expect("target");
        let refused = ledger.capture(&publication(rebound, "run-1"), &other);
        assert!(
            matches!(refused, Err(LedgerError::Recapture { .. })),
            "{repository}#{issue} by {author}: {refused:?}"
        );
    }
    assert_eq!(state_tip(&repo), tip);
    ledger
        .capture(&publication(target(2), "run-2"), &previous)
        .expect("another comment is another target");
}

#[test]
fn a_symbolic_state_ref_is_unverified_and_never_moves_its_target() {
    let scratch = Scratch::new("symref");
    let (repo, opened) = fixture(&scratch);
    let (previous, _, _) = bodies();
    let main = git(&repo, &["rev-parse", "main"]);
    git(&repo, &["symbolic-ref", STATE_REF, "refs/heads/main"]);
    let error = Ledger::open_unchecked(&opened)
        .and_then(|mut ledger| ledger.capture(&publication(target(1), "run-0"), &previous))
        .expect_err("refused");
    assert!(matches!(error, LedgerError::Unverified { .. }), "{error:?}");
    assert_eq!(error.finding(), Some("view.unverified"));
    assert_eq!(git(&repo, &["rev-parse", "main"]), main, "main never moves");
}

/// Replaces the state branch's tree with the one `mktree` builds from
/// `listing`, as a fast-forward commit someone else made.
fn overwrite_tree(repo: &Path, listing: &str) {
    let tip = state_tip(repo);
    let tree = git_with_input(repo, &["mktree"], Some(listing.as_bytes()));
    let commit = git(repo, &["commit-tree", &tree, "-p", &tip, "-m", "tamper"]);
    git(repo, &["update-ref", STATE_REF, &commit, &tip]);
}

#[test]
fn unreadable_evidence_is_unverified() {
    let scratch = Scratch::new("unreadable");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let log = git(
        &repo,
        &["rev-parse", &format!("{STATE_REF}:owner~repo~146~1.json")],
    );
    let empty_tree = git_with_input(&repo, &["mktree"], Some(b""));
    for (case, listing) in [
        (
            "an executable log",
            format!("100755 blob {log}\towner~repo~146~1.json\n"),
        ),
        (
            "a tree at the log's path",
            format!("040000 tree {empty_tree}\towner~repo~146~1.json\n"),
        ),
    ] {
        overwrite_tree(&repo, &listing);
        let refused =
            ledger.record_intent(&publication(target(1), "run-1"), Some(&previous), &intended);
        assert!(
            matches!(&refused, Err(error) if error.finding() == Some("view.unverified")),
            "{case}: {refused:?}"
        );
    }

    // A branch that points at a blob, written past git's own check.
    let blob = git_with_input(
        &repo,
        &["hash-object", "-w", "--stdin"],
        Some(b"not a commit"),
    );
    let git_dir = git(&repo, &["rev-parse", "--absolute-git-dir"]);
    git(&repo, &["update-ref", "-d", STATE_REF]);
    let loose = Path::new(&git_dir).join(STATE_REF);
    fs::create_dir_all(loose.parent().expect("parent")).expect("ref directory");
    fs::write(&loose, format!("{blob}\n")).expect("write the loose ref");
    let Err(error) = Ledger::open_unchecked(&opened) else {
        panic!("a blob is not a ledger");
    };
    assert_eq!(error.finding(), Some("view.unverified"), "{error:?}");
}

/// Pins current behaviour (Baker Street F-3 on flyingrobots/taskalisk#406):
/// a write that becomes visible only after its intent was closed with a
/// `failed` receipt is refused as drift, though Taskalisk made it, as ADR
/// 0017's Amendment, item 2, records.
#[test]
fn a_write_visible_after_a_failed_receipt_is_refused_as_drift() {
    let scratch = Scratch::new("late-write");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = interrupted(&opened);
    let mut next_run = Ledger::open_unchecked(&opened).expect("open");
    assert_eq!(
        next_run
            .settle(&target(1), Some(&previous))
            .expect("reconcile"),
        Settlement::NotVisible
    );
    // The delayed write now shows.
    let tip = state_tip(&repo);
    let refused =
        next_run.record_intent(&publication(target(1), "run-2"), Some(&intended), &intended);
    assert!(
        matches!(&refused, Err(LedgerError::Drifted { verified, observed, .. })
            if *verified == previous && *observed == intended),
        "{refused:?}"
    );
    assert_eq!(state_tip(&repo), tip);
}

#[test]
fn evidence_git_cannot_read_is_unverified() {
    let scratch = Scratch::new("git-cannot-read");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let git_dir = PathBuf::from(git(&repo, &["rev-parse", "--absolute-git-dir"]));

    // A dangling symbolic state ref is not an absent branch.
    git(&repo, &["symbolic-ref", STATE_REF, "refs/heads/nothere"]);
    let Err(error) = Ledger::open_unchecked(&opened) else {
        panic!("a dangling symbolic ref is not a ledger");
    };
    assert_eq!(error.finding(), Some("view.unverified"), "{error:?}");
    git(&repo, &["update-ref", "-d", "--no-deref", STATE_REF]);

    // A log whose blob is missing from the object store.
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    overwrite_tree_missing(
        &repo,
        &format!("100644 blob {}\towner~repo~146~1.json\n", "1".repeat(40)),
    );
    let refused =
        ledger.record_intent(&publication(target(1), "run-1"), Some(&previous), &intended);
    assert!(
        matches!(&refused, Err(error) if error.finding() == Some("view.unverified")),
        "a missing log blob: {refused:?}"
    );

    // A state branch that names an object the store does not hold.
    let loose = git_dir.join(STATE_REF);
    git(&repo, &["update-ref", "-d", STATE_REF]);
    fs::create_dir_all(loose.parent().expect("parent")).expect("ref directory");
    fs::write(&loose, format!("{}\n", "2".repeat(40))).expect("write the loose ref");
    let Err(error) = Ledger::open_unchecked(&opened) else {
        panic!("a missing object is not a ledger");
    };
    assert_eq!(error.finding(), Some("view.unverified"), "{error:?}");
}

/// Like `overwrite_tree`, but the listing may name objects the store does
/// not hold (`mktree --missing`).
fn overwrite_tree_missing(repo: &Path, listing: &str) {
    let tip = state_tip(repo);
    let tree = git_with_input(repo, &["mktree", "--missing"], Some(listing.as_bytes()));
    let commit = git(repo, &["commit-tree", &tree, "-p", &tip, "-m", "tamper"]);
    git(repo, &["update-ref", STATE_REF, &commit, &tip]);
}

#[test]
fn a_capture_over_a_corrupt_log_is_unverified() {
    let scratch = Scratch::new("capture-corrupt");
    let (repo, opened) = fixture(&scratch);
    let (previous, _, other) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    overwrite_log(&repo, b"{not json");
    let tip = state_tip(&repo);
    let refused = ledger.capture(&publication(target(1), "run-1"), &other);
    assert!(
        matches!(refused, Err(LedgerError::Unverified { .. })),
        "{refused:?}"
    );
    assert_eq!(state_tip(&repo), tip);
}

/// A ref lock another process holds fails the update as git's error, with
/// no finding: the caller reports it or retries. Nothing is written.
#[test]
fn a_held_ref_lock_is_a_git_error_and_writes_nothing() {
    let scratch = Scratch::new("ref-lock");
    let (repo, opened) = fixture(&scratch);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open_unchecked(&opened).expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let tip = state_tip(&repo);
    let git_dir = PathBuf::from(git(&repo, &["rev-parse", "--absolute-git-dir"]));
    fs::write(git_dir.join(format!("{STATE_REF}.lock")), "").expect("hold the lock");
    let refused =
        ledger.record_intent(&publication(target(1), "run-1"), Some(&previous), &intended);
    assert!(matches!(&refused, Err(LedgerError::Git(_))), "{refused:?}");
    assert_eq!(refused.unwrap_err().finding(), None);
    assert_eq!(state_tip(&repo), tip);
}

// A new ledger checks the local state branch against the tip an earlier run
// left and the remote's before it opens (flyingrobots/taskalisk#456).

/// A bare repository at `scratch/remote.git`, configured in `repo` as
/// `origin`.
fn with_remote(scratch: &Scratch, repo: &Path) -> PathBuf {
    let remote = scratch.0.join("remote.git");
    fs::create_dir(&remote).expect("create remote dir");
    git(&remote, &["init", "-q", "--bare"]);
    let url = remote.to_str().expect("utf-8 path");
    git(repo, &["remote", "add", "origin", url]);
    remote
}

/// Pushes the local state branch to `origin` as it is.
fn push_state(repo: &Path) {
    git(
        repo,
        &["push", "-q", "origin", &format!("{STATE_REF}:{STATE_REF}")],
    );
}

fn recorded_tip(repo: &Path) -> String {
    git(repo, &["for-each-ref", "--format=%(objectname)", TIP_REF])
}

/// The state branch, the recorded tip and the commit count, to show a
/// refusal wrote nothing.
fn ledger_state(repo: &Path) -> (String, String, usize) {
    (
        git(repo, &["for-each-ref", "--format=%(objectname)", STATE_REF]),
        recorded_tip(repo),
        ledger_commits(repo),
    )
}

/// Golden: a branch that descends from the earlier run's tip and the
/// remote's opens as before, and every commit records the tip it leaves.
#[test]
fn a_ledger_that_descends_from_the_earlier_run_and_the_remote_opens() {
    let scratch = Scratch::new("tip-golden");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    let (previous, intended, _) = bodies();

    let mut first = Ledger::open(&opened, "origin")
        .expect("the first run opens: no branch, no recorded tip, no remote branch");
    first
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    assert_eq!(
        recorded_tip(&repo),
        state_tip(&repo),
        "the tip the run leaves is recorded"
    );
    push_state(&repo);
    push_baseline(&repo);

    let mut second = Ledger::open(&opened, "origin").expect("descends from both");
    assert_eq!(
        second
            .record_intent(&publication(target(1), "run-1"), Some(&previous), &intended)
            .expect("intent"),
        IntentDecision::Recorded
    );
    assert_eq!(recorded_tip(&repo), state_tip(&repo), "recorded again");
    Ledger::open(&opened, "origin").expect("a local branch ahead of the remote opens");
}

/// A local branch behind the remote is refused before any write, whether
/// or not the remote's commit was fetched; fast-forwarding it opens.
#[test]
fn a_local_branch_behind_the_remote_is_refused_before_any_write() {
    let scratch = Scratch::new("tip-behind");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();
    Ledger::open(&opened, "origin")
        .expect("open")
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    push_state(&repo);
    push_baseline(&repo);
    let ours = state_tip(&repo);

    // Another writer advances the remote with a commit this clone lacks.
    let tree = git(&remote, &["rev-parse", &format!("{ours}^{{tree}}")]);
    let theirs = git(
        &remote,
        &["commit-tree", &tree, "-p", &ours, "-m", "theirs"],
    );
    git(&remote, &["update-ref", STATE_REF, &theirs, &ours]);

    let before = ledger_state(&repo);
    for fetched in [false, true] {
        if fetched {
            git(&repo, &["fetch", "-q", "origin", STATE_REF]);
        }
        let refused = Ledger::open(&opened, "origin").err();
        assert_eq!(
            refused,
            Some(LedgerError::Diverged {
                against: Baseline::Remote {
                    remote: "origin".to_owned(),
                    tip: Some(theirs.clone()),
                },
                local: Some(ours.clone()),
            }),
            "fetched: {fetched}"
        );
        let refused = refused.expect("refused");
        assert_eq!(refused.finding(), Some("view.unverified"));
        assert!(refused.to_string().contains("fast-forward"), "{refused}");
        assert_eq!(ledger_state(&repo), before, "nothing is written");
    }

    git(&repo, &["update-ref", STATE_REF, &theirs, &ours]);
    Ledger::open(&opened, "origin").expect("the fast-forwarded branch opens");
}

/// A local branch rewritten after the last run no longer descends from the
/// tip that run recorded, and is refused before any write even when the
/// remote holds the rewrite. Recording the repaired tip by hand opens it.
#[test]
fn a_local_branch_rewritten_after_the_last_run_is_refused_before_any_write() {
    let scratch = Scratch::new("tip-rewritten");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();
    Ledger::open(&opened, "origin")
        .expect("open")
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let left = state_tip(&repo);

    let tree = git(&repo, &["rev-parse", &format!("{left}^{{tree}}")]);
    let rewritten = git(&repo, &["commit-tree", &tree, "-m", "rewritten"]);
    git(&repo, &["update-ref", STATE_REF, &rewritten, &left]);
    push_state(&repo);

    let before = ledger_state(&repo);
    let refused = Ledger::open(&opened, "origin").err();
    assert_eq!(
        refused,
        Some(LedgerError::Diverged {
            against: Baseline::EarlierRun(left.clone()),
            local: Some(rewritten.clone()),
        })
    );
    let refused = refused.expect("refused");
    assert_eq!(refused.finding(), Some("view.unverified"));
    assert!(
        refused
            .to_string()
            .contains(&format!("git update-ref {TIP_REF} <commit>")),
        "the remedy names the step: {refused}"
    );
    assert_eq!(ledger_state(&repo), before, "nothing is written");

    git(&repo, &["update-ref", TIP_REF, &rewritten, &left]);
    git(&repo, &["update-ref", BASELINE_REF, &rewritten]);
    push_baseline(&repo);
    Ledger::open(&opened, "origin").expect("the recorded repair opens");
}

/// Fail-closed: a missing remote branch is agreement only on the first
/// run, before any local branch or recorded tip exists.
#[test]
fn a_missing_remote_branch_is_refused_once_a_ledger_exists() {
    let scratch = Scratch::new("tip-no-remote");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();
    Ledger::open(&opened, "origin")
        .expect("open")
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let local = state_tip(&repo);
    let missing = LedgerError::Diverged {
        against: Baseline::Remote {
            remote: "origin".to_owned(),
            tip: None,
        },
        local: Some(local),
    };

    let before = ledger_state(&repo);
    assert_eq!(Ledger::open(&opened, "origin").err(), Some(missing.clone()));
    assert_eq!(ledger_state(&repo), before, "nothing is written");

    // A local branch with no recorded tip is no first run either.
    git(&repo, &["update-ref", "-d", TIP_REF]);
    assert_eq!(Ledger::open(&opened, "origin").err(), Some(missing));
}

/// A missing local branch descends from nothing: it is refused after an
/// earlier run, and while the remote has a branch.
#[test]
fn a_missing_local_branch_is_refused_after_an_earlier_run_or_against_the_remote() {
    let scratch = Scratch::new("tip-no-local");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();
    Ledger::open(&opened, "origin")
        .expect("open")
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    push_state(&repo);
    let left = state_tip(&repo);
    git(&repo, &["update-ref", "-d", STATE_REF]);

    assert_eq!(
        Ledger::open(&opened, "origin").err(),
        Some(LedgerError::Diverged {
            against: Baseline::EarlierRun(left.clone()),
            local: None,
        })
    );
    git(&repo, &["update-ref", "-d", TIP_REF]);
    assert_eq!(
        Ledger::open(&opened, "origin").err(),
        Some(LedgerError::Diverged {
            against: Baseline::Remote {
                remote: "origin".to_owned(),
                tip: Some(left),
            },
            local: None,
        })
    );
    assert_eq!(ledger_state(&repo), (String::new(), String::new(), 0));
}

/// A remote that is not configured or cannot be read is unverified,
/// never a missing remote branch.
#[test]
fn a_remote_that_cannot_be_read_is_unverified() {
    let scratch = Scratch::new("tip-unreadable");
    let (repo, opened) = fixture(&scratch);
    let refused = Ledger::open(&opened, "origin").err();
    assert!(
        matches!(&refused, Some(LedgerError::Unverified { .. })),
        "an unconfigured remote: {refused:?}"
    );

    let remote = with_remote(&scratch, &repo);
    let url = format!("{}-missing", remote.to_str().expect("utf-8 path"));
    git(&repo, &["remote", "set-url", "origin", &url]);
    let refused = Ledger::open(&opened, "origin").err();
    assert!(
        matches!(&refused, Some(LedgerError::Unverified { .. })),
        "an unreachable remote: {refused:?}"
    );
    assert_eq!(
        refused.and_then(|error| error.finding()),
        Some("view.unverified")
    );
}

/// Where `docs/views.md` and the module comment describe the durable
/// baseline, each names taskalisk/taskalisk#495.
#[test]
fn the_durable_baseline_names_the_issue_that_owns_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for relative in ["../../docs/views.md", "src/views_ledger.rs"] {
        let path = root.join(relative);
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .replace("//! ", "")
            .replace("//!", "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("taskalisk/taskalisk#495"),
            "{relative} must cite taskalisk/taskalisk#495 where it names the durable baseline"
        );
    }
}

/// A recorded tip that cannot be read as a commit is unverified, never
/// read as no earlier run: here it is symbolic, and everything else agrees.
#[test]
fn a_recorded_tip_that_cannot_be_read_is_unverified() {
    let scratch = Scratch::new("tip-symbolic");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();
    Ledger::open(&opened, "origin")
        .expect("open")
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    push_state(&repo);
    push_baseline(&repo);
    Ledger::open(&opened, "origin").expect("the branch, the tip and the remote agree");

    git(&repo, &["update-ref", "-d", TIP_REF]);
    git(&repo, &["symbolic-ref", TIP_REF, STATE_REF]);
    let commits = ledger_commits(&repo);
    let refused = Ledger::open(&opened, "origin").err();
    assert!(
        matches!(&refused, Some(LedgerError::Unverified { .. })),
        "{refused:?}"
    );
    assert_eq!(
        refused.and_then(|error| error.finding()),
        Some("view.unverified")
    );
    assert_eq!(ledger_commits(&repo), commits, "nothing is written");
}

/// A local branch rewound after the last run is an ancestor of the
/// recorded tip, not a descendant, and is refused before any write even
/// though it shares history with the remote.
#[test]
fn a_local_branch_rewound_after_the_last_run_is_refused_before_any_write() {
    let scratch = Scratch::new("tip-rewound");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open(&opened, "origin").expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let earlier = state_tip(&repo);
    ledger
        .record_intent(&publication(target(1), "run-1"), Some(&previous), &intended)
        .expect("intent");
    let left = state_tip(&repo);
    assert_ne!(earlier, left);
    push_state(&repo);

    git(&repo, &["update-ref", STATE_REF, &earlier, &left]);
    let before = ledger_state(&repo);
    assert_eq!(
        Ledger::open(&opened, "origin").err(),
        Some(LedgerError::Diverged {
            against: Baseline::EarlierRun(left),
            local: Some(earlier),
        })
    );
    assert_eq!(ledger_state(&repo), before, "nothing is written");
}

/// Each refusal's message names its remedy: pushing or restoring a branch
/// the remote lacks, and that a missing local branch is missing.
#[test]
fn a_refusal_against_the_remote_names_its_remedy() {
    let scratch = Scratch::new("tip-remedy");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();
    Ledger::open(&opened, "origin")
        .expect("open")
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");

    let lacks = Ledger::open(&opened, "origin")
        .err()
        .expect("the remote has no branch")
        .to_string();
    assert!(
        lacks.contains(&format!("origin has no {STATE_REF}"))
            && lacks.contains("push the branch to origin or restore it there"),
        "{lacks}"
    );

    push_state(&repo);
    git(&repo, &["update-ref", "-d", STATE_REF]);
    git(&repo, &["update-ref", "-d", TIP_REF]);
    let missing = Ledger::open(&opened, "origin")
        .err()
        .expect("the local branch is missing")
        .to_string();
    assert!(
        missing.contains(&format!("{STATE_REF} (missing) does not descend from"))
            && missing.contains("fetch it and fast-forward the local branch"),
        "{missing}"
    );
}

/// The witness list of the check in `docs/views.md` stays true: every
/// test it names exists in one of the three files it cites, and it names
/// every test of the check in this file (those after
/// `with_remote`, less the two that guard documents).
#[test]
fn the_documented_witnesses_of_the_check_exist_and_are_complete() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |relative: &str| {
        let path = root.join(relative);
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    let docs = read("../../docs/views.md");
    let bullet = docs
        .lines()
        .find(|line| {
            line.starts_with("- **Checked against the earlier run and the remote before opening**")
        })
        .expect("the check's bullet");
    let (_, witnesses) = bullet
        .split_once("Witnesses: ")
        .expect("the bullet lists its witnesses");
    let named: Vec<&str> = witnesses
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|name| !name.contains('/'))
        .collect();
    assert!(!named.is_empty(), "the bullet names no witness");

    let this_file = read("tests/views_ledger.rs");
    let sources = [
        this_file.clone(),
        read("src/views_ledger.rs"),
        read("../issue-dag-git/tests/state_ref.rs"),
        read("../issue-dag-git/src/state_ref.rs"),
    ];
    for name in &named {
        let definition = format!("fn {name}()");
        assert!(
            sources.iter().any(|source| source.contains(&definition)),
            "docs/views.md names {name}, which no cited file defines"
        );
    }

    let (_, section) = this_file
        .split_once("\nfn with_remote(")
        .expect("the check's tests start at with_remote");
    let guards = [
        "the_durable_baseline_names_the_issue_that_owns_it",
        "the_documented_witnesses_of_the_check_exist_and_are_complete",
    ];
    let mut tests = 0;
    for (attribute, _) in section.match_indices("#[test]\nfn ") {
        let rest = &section[attribute + "#[test]\nfn ".len()..];
        let name = rest.split('(').next().expect("a name");
        if guards.contains(&name) {
            continue;
        }
        tests += 1;
        assert!(
            named.contains(&name),
            "docs/views.md does not list {name} among the check's witnesses"
        );
    }
    assert!(tests > 0, "found no test of the check in this file");
}

// A durable baseline survives a fresh checkout (taskalisk/taskalisk#495).
// The recorded tip of #456 is local. These cases plant or require a remote
// baseline, then open a ledger from a fresh clone.

fn push_baseline(repo: &Path) {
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

fn remote_oid(remote: &Path, reference: &str) -> String {
    git(
        remote,
        &["for-each-ref", "--format=%(objectname)", reference],
    )
}

fn set_remote_ref(remote: &Path, reference: &str, oid: &str) {
    git(remote, &["update-ref", reference, oid]);
}

fn delete_remote_ref(remote: &Path, reference: &str) {
    git(remote, &["update-ref", "-d", reference]);
}

/// Publishes one capture to `origin` and records `tip` as the remote
/// baseline, as the publisher will after a successful run.
fn publish_capture(repo: &Path, opened: &GitRepository, previous: &Digest) -> String {
    Ledger::open(opened, "origin")
        .expect("open")
        .capture(&publication(target(1), "run-0"), previous)
        .expect("capture");
    let tip = state_tip(repo);
    push_state(repo);
    push_baseline(repo);
    tip
}

/// A fresh clone of `remote`. Fetches the state branch when the remote
/// still has it. The local recorded tip of #456 does not survive.
fn fresh_clone(scratch: &Scratch, remote: &Path, label: &str) -> (PathBuf, GitRepository) {
    let clone = scratch.0.join(label);
    git(
        &scratch.0,
        &[
            "clone",
            "-q",
            remote.to_str().expect("utf-8 path"),
            clone.to_str().expect("utf-8 path"),
        ],
    );
    let listed = git(&clone, &["ls-remote", "--refs", "origin", STATE_REF]);
    if !listed.is_empty() {
        git(
            &clone,
            &["fetch", "-q", "origin", &format!("{STATE_REF}:{STATE_REF}")],
        );
    }
    assert!(
        git(&clone, &["for-each-ref", "--format=%(objectname)", TIP_REF]).is_empty(),
        "a fresh clone keeps no recorded tip"
    );
    let opened = GitRepository::open(&clone).expect("open clone");
    (clone, opened)
}

fn assert_refused_before_write(opened: &GitRepository, repo: &Path) -> LedgerError {
    let before = ledger_state(repo);
    let refused = Ledger::open(opened, "origin").err().expect(
        "Ledger::open succeeded; a rewound, rewritten, deleted or unreadable remote must be refused before any write",
    );
    assert_eq!(refused.finding(), Some("view.unverified"));
    assert_eq!(ledger_state(repo), before, "nothing is written");
    refused
}

/// After a publication, the ledger records the tip it left in the
/// baseline ref the publisher pushes. A later fresh clone can read it.
#[test]
fn publication_records_a_durable_baseline_the_publisher_can_push() {
    let scratch = Scratch::new("baseline-record");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();

    Ledger::open(&opened, "origin")
        .expect("the first run opens: no baseline anywhere")
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let tip = state_tip(&repo);
    assert_eq!(
        git(
            &repo,
            &["for-each-ref", "--format=%(objectname)", BASELINE_REF]
        ),
        tip,
        "publication records the tip it left as the durable baseline"
    );
    push_state(&repo);
    push_baseline(&repo);
}

/// Golden: publication from a fresh clone over an unchanged remote
/// succeeds when the remote baseline matches the published tip.
#[test]
fn a_fresh_clone_opens_over_an_unchanged_remote() {
    let scratch = Scratch::new("baseline-golden");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let (previous, intended, _) = bodies();
    publish_capture(&repo, &opened, &previous);

    let (clone, cloned) = fresh_clone(&scratch, &remote, "golden-clone");
    let mut ledger =
        Ledger::open(&cloned, "origin").expect("an unchanged remote opens from a fresh clone");
    assert_eq!(
        ledger
            .record_intent(&publication(target(1), "run-1"), Some(&previous), &intended)
            .expect("intent"),
        IntentDecision::Recorded
    );
    assert_eq!(ledger_commits(&clone), 2);
}

/// A fresh clone after the remote branch was rewound past the baseline
/// is refused before any write. The local branch fetched from that
/// remote descends from it, so the #456 check alone would open.
#[test]
fn a_fresh_clone_is_refused_when_the_remote_was_rewound_past_the_baseline() {
    let scratch = Scratch::new("baseline-rewound");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let (previous, intended, _) = bodies();
    let mut ledger = Ledger::open(&opened, "origin").expect("open");
    ledger
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("capture");
    let earlier = state_tip(&repo);
    ledger
        .record_intent(&publication(target(1), "run-1"), Some(&previous), &intended)
        .expect("intent");
    let published = state_tip(&repo);
    assert_ne!(earlier, published);
    push_state(&repo);
    set_remote_ref(&remote, BASELINE_REF, &published);

    git(&remote, &["update-ref", STATE_REF, &earlier, &published]);
    assert_eq!(remote_oid(&remote, STATE_REF), earlier);
    assert_eq!(remote_oid(&remote, BASELINE_REF), published);

    let (clone, cloned) = fresh_clone(&scratch, &remote, "rewound-clone");
    assert_eq!(state_tip(&clone), earlier, "the clone fetched the rewind");
    assert_refused_before_write(&cloned, &clone);
}

/// A fresh clone after the remote branch was rewritten since the
/// baseline is refused before any write.
#[test]
fn a_fresh_clone_is_refused_when_the_remote_was_rewritten_since_the_baseline() {
    let scratch = Scratch::new("baseline-rewritten");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();
    let published = publish_capture(&repo, &opened, &previous);

    let tree = git(&remote, &["rev-parse", &format!("{published}^{{tree}}")]);
    let rewritten = git(&remote, &["commit-tree", &tree, "-m", "rewritten"]);
    git(&remote, &["update-ref", STATE_REF, &rewritten, &published]);
    assert_eq!(remote_oid(&remote, BASELINE_REF), published);

    let (clone, cloned) = fresh_clone(&scratch, &remote, "rewritten-clone");
    assert_eq!(state_tip(&clone), rewritten);
    assert_refused_before_write(&cloned, &clone);
}

/// A genuine first publication, with no baseline anywhere, succeeds.
/// Once a baseline exists, a deleted remote branch is refused. The
/// missing remote branch is a first run only when no baseline exists.
#[test]
fn a_first_publication_is_told_apart_from_a_deleted_remote_branch() {
    let scratch = Scratch::new("baseline-first-or-deleted");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();

    assert!(
        remote_oid(&remote, STATE_REF).is_empty(),
        "no state branch yet"
    );
    assert!(
        remote_oid(&remote, BASELINE_REF).is_empty(),
        "no baseline anywhere"
    );
    let (first_clone, first) = fresh_clone(&scratch, &remote, "first-clone");
    Ledger::open(&first, "origin")
        .expect("no baseline anywhere is a first publication")
        .capture(&publication(target(1), "run-0"), &previous)
        .expect("the first publication writes");
    assert_eq!(ledger_commits(&first_clone), 1);

    let published = publish_capture(&repo, &opened, &previous);
    delete_remote_ref(&remote, STATE_REF);
    assert_eq!(remote_oid(&remote, STATE_REF), "");
    assert_eq!(remote_oid(&remote, BASELINE_REF), published);

    let (deleted_clone, deleted) = fresh_clone(&scratch, &remote, "deleted-clone");
    assert!(
        git(
            &deleted_clone,
            &["for-each-ref", "--format=%(objectname)", STATE_REF]
        )
        .is_empty(),
        "the deleted branch is absent locally too"
    );
    assert_refused_before_write(&deleted, &deleted_clone);
}

/// An unreadable baseline is never read as absent. Here the remote
/// baseline is a symbolic ref, which `ls-remote --refs` would peel to
/// the current state tip and hide a rewind.
#[test]
fn an_unreadable_baseline_fails_closed() {
    let scratch = Scratch::new("baseline-unreadable");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();
    publish_capture(&repo, &opened, &previous);

    git(&remote, &["symbolic-ref", BASELINE_REF, STATE_REF]);

    let (clone, cloned) = fresh_clone(&scratch, &remote, "unreadable-clone");
    assert_refused_before_write(&cloned, &clone);
}

/// A dangling remote baseline is unreadable, not absent. Git hides that
/// ref from `ls-remote`, so after the state branch is deleted a fresh
/// clone must still refuse rather than treat the remote as a first run.
#[test]
fn a_dangling_remote_baseline_fails_closed() {
    let scratch = Scratch::new("baseline-dangling");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let (previous, _, _) = bodies();
    publish_capture(&repo, &opened, &previous);

    delete_remote_ref(&remote, STATE_REF);
    git(
        &remote,
        &["symbolic-ref", BASELINE_REF, "refs/heads/taskalisk/missing"],
    );
    assert_eq!(
        git(&remote, &["symbolic-ref", "--quiet", BASELINE_REF]),
        "refs/heads/taskalisk/missing"
    );
    let listed = git(
        &repo,
        &["ls-remote", "--symref", "--refs", "origin", BASELINE_REF],
    );
    assert!(
        listed.is_empty(),
        "the fixture must hide the dangling baseline from ls-remote: {listed:?}"
    );

    let (clone, cloned) = fresh_clone(&scratch, &remote, "dangling-clone");
    assert_refused_before_write(&cloned, &clone);
}

/// Acceptance: `docs/views.md` no longer says a fresh clone cannot
/// detect a rewound remote.
#[test]
fn docs_no_longer_say_a_fresh_clone_cannot_detect_a_rewound_remote() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let docs = fs::read_to_string(root.join("../../docs/views.md")).expect("docs/views.md");
    let flat = docs.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        !flat.contains("a rewound, rewritten or deleted remote branch is not detected"),
        "docs/views.md still says a fresh clone cannot detect a rewound remote"
    );
    assert!(
        !flat.contains("Where no tip survives, as in each workflow job"),
        "docs/views.md still says no tip survives in each workflow job"
    );
}
