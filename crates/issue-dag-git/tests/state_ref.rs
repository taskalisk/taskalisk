//! The state-branch write helpers over real temporary repositories
//! (flyingrobots/taskalisk#378): exact ref reads, files read from a commit,
//! commits built without the index or the work tree, and fast-forward-only
//! ref updates that refuse a competing change.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use issue_dag_git::{GitError, GitRepository};

const STATE: &str = "refs/heads/taskalisk/views-state";

/// A directory that is removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "issue-dag-git-state-{label}-{}-{n}",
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
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(name);
        }
    }
    let output = command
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
        .output()
        .expect("run git");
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

/// A repository with one commit on `main` and an untracked file, opened.
fn fixture(scratch: &Scratch) -> (PathBuf, GitRepository) {
    let repo = scratch.0.join("repo");
    fs::create_dir(&repo).expect("create repo dir");
    git(&repo, &["init", "-q"]);
    fs::write(repo.join("a.txt"), "a\n").expect("write");
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    fs::write(repo.join("untracked.txt"), "u\n").expect("write");
    let opened = GitRepository::open(&repo).expect("open");
    (repo, opened)
}

#[test]
fn a_missing_ref_reads_as_none_and_an_exact_ref_as_its_commit() {
    let scratch = Scratch::new("read-ref");
    let (repo, opened) = fixture(&scratch);
    assert_eq!(opened.read_ref(STATE), Ok(None));
    let head = git(&repo, &["rev-parse", "HEAD"]);
    git(
        &repo,
        &["update-ref", "refs/heads/taskalisk/views-statex", &head],
    );
    assert_eq!(
        opened.read_ref(STATE),
        Ok(None),
        "a longer ref name is another ref"
    );
    git(&repo, &["update-ref", STATE, &head]);
    assert_eq!(opened.read_ref(STATE), Ok(Some(head)));
}

#[test]
fn commits_files_without_touching_head_index_or_work_tree() {
    let scratch = Scratch::new("commit");
    let (repo, opened) = fixture(&scratch);
    let head = git(&repo, &["rev-parse", "HEAD"]);
    let status = git(&repo, &["status", "--porcelain"]);

    let first = opened
        .commit_files(None, &[("a~b.json", b"one\n".as_slice())], "views: first")
        .expect("root commit");
    assert_eq!(git(&repo, &["rev-list", "--count", &first]), "1");
    assert_eq!(
        opened.read_file_at(&first, "a~b.json"),
        Ok(Some(b"one\n".to_vec()))
    );
    assert_eq!(opened.read_file_at(&first, "missing.json"), Ok(None));

    let second = opened
        .commit_files(
            Some(&first),
            &[
                ("c~d.json", b"two\n".as_slice()),
                ("a~b.json", b"three\n".as_slice()),
            ],
            "views: second",
        )
        .expect("child commit");
    assert_eq!(git(&repo, &["rev-parse", &format!("{second}^")]), first);
    assert_eq!(
        opened.read_file_at(&second, "a~b.json"),
        Ok(Some(b"three\n".to_vec()))
    );
    assert_eq!(
        opened.read_file_at(&second, "c~d.json"),
        Ok(Some(b"two\n".to_vec()))
    );
    assert_eq!(
        git(&repo, &["log", "-1", "--format=%s", &second]),
        "views: second"
    );

    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head, "HEAD never moves");
    assert_eq!(git(&repo, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(
        git(&repo, &["status", "--porcelain"]),
        status,
        "the index and work tree are untouched"
    );
    assert_eq!(opened.read_ref(STATE), Ok(None), "a commit moves no ref");
}

#[test]
fn creates_and_fast_forwards_the_ref() {
    let scratch = Scratch::new("fast-forward");
    let (repo, opened) = fixture(&scratch);
    let first = opened
        .commit_files(None, &[("a.json", b"1".as_slice())], "one")
        .expect("commit");
    opened
        .update_ref_fast_forward(STATE, &first, None)
        .expect("create");
    assert_eq!(opened.read_ref(STATE), Ok(Some(first.clone())));
    let second = opened
        .commit_files(Some(&first), &[("a.json", b"2".as_slice())], "two")
        .expect("commit");
    opened
        .update_ref_fast_forward(STATE, &second, Some(&first))
        .expect("fast-forward");
    assert_eq!(opened.read_ref(STATE), Ok(Some(second)));
    assert_eq!(git(&repo, &["symbolic-ref", "HEAD"]), "refs/heads/main");
}

#[test]
fn a_create_over_an_existing_ref_is_refused() {
    let scratch = Scratch::new("create-exists");
    let (_repo, opened) = fixture(&scratch);
    let first = opened
        .commit_files(None, &[("a.json", b"1".as_slice())], "one")
        .expect("commit");
    opened
        .update_ref_fast_forward(STATE, &first, None)
        .expect("create");
    let other = opened
        .commit_files(None, &[("a.json", b"other".as_slice())], "other")
        .expect("commit");
    let refused = opened.update_ref_fast_forward(STATE, &other, None);
    assert!(
        matches!(refused, Err(GitError::RefMoved { .. })),
        "{refused:?}"
    );
    assert_eq!(opened.read_ref(STATE), Ok(Some(first)));
}

#[test]
fn a_competing_update_is_refused_and_leaves_the_ref() {
    let scratch = Scratch::new("competing");
    let (repo, opened) = fixture(&scratch);
    let base = opened
        .commit_files(None, &[("a.json", b"base".as_slice())], "base")
        .expect("commit");
    opened
        .update_ref_fast_forward(STATE, &base, None)
        .expect("create");
    // Two writers read `base`; the other one lands first.
    let theirs = opened
        .commit_files(Some(&base), &[("a.json", b"theirs".as_slice())], "theirs")
        .expect("commit");
    let ours = opened
        .commit_files(Some(&base), &[("a.json", b"ours".as_slice())], "ours")
        .expect("commit");
    git(&repo, &["update-ref", STATE, &theirs, &base]);
    let refused = opened.update_ref_fast_forward(STATE, &ours, Some(&base));
    assert!(
        matches!(refused, Err(GitError::RefMoved { .. })),
        "{refused:?}"
    );
    assert_eq!(opened.read_ref(STATE), Ok(Some(theirs)));
}

#[test]
fn a_non_fast_forward_update_is_refused_even_from_the_current_value() {
    let scratch = Scratch::new("non-ff");
    let (_repo, opened) = fixture(&scratch);
    let base = opened
        .commit_files(None, &[("a.json", b"base".as_slice())], "base")
        .expect("commit");
    let tip = opened
        .commit_files(Some(&base), &[("a.json", b"tip".as_slice())], "tip")
        .expect("commit");
    opened
        .update_ref_fast_forward(STATE, &tip, None)
        .expect("create");
    let unrelated = opened
        .commit_files(None, &[("a.json", b"unrelated".as_slice())], "unrelated")
        .expect("commit");
    for target in [&base, &unrelated] {
        let refused = opened.update_ref_fast_forward(STATE, target, Some(&tip));
        assert!(
            matches!(refused, Err(GitError::NotFastForward { .. })),
            "{refused:?}"
        );
        assert_eq!(opened.read_ref(STATE), Ok(Some(tip.clone())));
    }
}

#[test]
fn names_and_revisions_that_are_not_plain_are_refused() {
    let scratch = Scratch::new("names");
    let (_repo, opened) = fixture(&scratch);
    let first = opened
        .commit_files(None, &[("a.json", b"1".as_slice())], "one")
        .expect("commit");
    for reference in [
        "HEAD",
        "refs/tags/x",
        "refs/heads/a..b",
        "-x",
        "refs/heads/",
    ] {
        assert!(
            matches!(
                opened.read_ref(reference),
                Err(GitError::InvalidName { .. })
            ),
            "{reference}"
        );
        assert!(
            matches!(
                opened.update_ref_fast_forward(reference, &first, None),
                Err(GitError::InvalidName { .. })
            ),
            "{reference}"
        );
    }
    // `.git` in any case, any other dot file (`.gitmodules`), and the
    // NTFS short name of `.git` are names a checkout must never meet.
    for name in [
        "",
        ".",
        "..",
        "a/b",
        "a\0b",
        "a\nb",
        ".git",
        ".GIT",
        ".Git",
        ".gitmodules",
        "GIT~1",
        "git~1",
    ] {
        assert!(
            matches!(
                opened.commit_files(None, &[(name, b"x".as_slice())], "bad"),
                Err(GitError::InvalidName { .. })
            ),
            "{name:?}"
        );
        assert!(
            matches!(
                opened.read_file_at(&first, name),
                Err(GitError::InvalidName { .. })
            ),
            "{name:?}"
        );
    }
    for revision in ["--all", "HEAD", "main", "", "abc"] {
        assert!(
            matches!(
                opened.update_ref_fast_forward(STATE, revision, None),
                Err(GitError::InvalidRevision { .. })
            ),
            "{revision}"
        );
        assert!(
            matches!(
                opened.read_file_at(revision, "a.json"),
                Err(GitError::InvalidRevision { .. })
            ),
            "{revision}"
        );
    }
    assert_eq!(opened.read_ref(STATE), Ok(None));
}

#[test]
fn a_symbolic_ref_is_refused_and_its_target_never_moves() {
    let scratch = Scratch::new("symref");
    let (repo, opened) = fixture(&scratch);
    let main = git(&repo, &["rev-parse", "main"]);
    git(&repo, &["symbolic-ref", STATE, "refs/heads/main"]);
    let read = opened.read_ref(STATE);
    assert!(matches!(read, Err(GitError::Unreadable { .. })), "{read:?}");
    let child = opened
        .commit_files(Some(&main), &[("a.json", b"1".as_slice())], "child")
        .expect("commit");
    let refused = opened.update_ref_fast_forward(STATE, &child, Some(&main));
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(git(&repo, &["rev-parse", "main"]), main, "main never moves");
    assert_eq!(
        git(&repo, &["symbolic-ref", STATE]),
        "refs/heads/main",
        "the symbolic ref is left as it was"
    );
}

#[test]
fn a_dangling_symbolic_ref_is_refused_not_absent() {
    let scratch = Scratch::new("dangling");
    let (repo, opened) = fixture(&scratch);
    git(&repo, &["symbolic-ref", STATE, "refs/heads/nothere"]);
    let read = opened.read_ref(STATE);
    assert!(matches!(read, Err(GitError::Unreadable { .. })), "{read:?}");
    let first = opened
        .commit_files(None, &[("a.json", b"1".as_slice())], "one")
        .expect("commit");
    assert!(opened.update_ref_fast_forward(STATE, &first, None).is_err());
    assert_eq!(
        git(&repo, &["symbolic-ref", STATE]),
        "refs/heads/nothere",
        "the symbolic ref is left as it was"
    );
}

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

#[test]
fn a_remote_branch_is_read_exactly_and_without_fetching() {
    let scratch = Scratch::new("remote-ref");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    assert_eq!(opened.read_remote_ref("origin", STATE), Ok(None));

    let head = git(&repo, &["rev-parse", "HEAD"]);
    git(
        &repo,
        &[
            "push",
            "-q",
            "origin",
            &format!("{head}:refs/heads/x/taskalisk/views-state"),
        ],
    );
    assert_eq!(
        opened.read_remote_ref("origin", STATE),
        Ok(None),
        "a ref that only ends with the name is another ref"
    );

    // A commit only the remote holds: reading its branch fetches nothing.
    let tree = git(&remote, &["rev-parse", &format!("{head}^{{tree}}")]);
    let theirs = git(
        &remote,
        &["commit-tree", &tree, "-p", &head, "-m", "theirs"],
    );
    git(&remote, &["update-ref", STATE, &theirs]);
    let refs = || {
        git(
            &repo,
            &["for-each-ref", "--format=%(refname) %(objectname)"],
        )
    };
    let before = refs();
    assert_eq!(
        opened.read_remote_ref("origin", STATE),
        Ok(Some(theirs.clone()))
    );
    assert_eq!(opened.read_ref(STATE), Ok(None), "no local branch is made");
    assert_eq!(
        opened.is_ancestor(&theirs, &head),
        Ok(false),
        "the remote's commit was never fetched"
    );
    assert_eq!(refs(), before, "no ref, remote-tracking or local, moves");
}

/// A symbolic remote ref is unreadable for a direct read, never peeled to
/// the branch it names (taskalisk/taskalisk#495).
#[test]
fn a_symbolic_remote_ref_is_unreadable_when_read_directly() {
    const BASELINE: &str = "refs/heads/taskalisk/views-baseline";
    let scratch = Scratch::new("remote-symref");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let head = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["push", "-q", "origin", &format!("{head}:{STATE}")]);
    git(&remote, &["symbolic-ref", BASELINE, STATE]);

    assert_eq!(
        opened.read_remote_ref("origin", BASELINE),
        Ok(Some(head.clone())),
        "a peeling read follows the symbolic ref"
    );
    let refused = opened.read_remote_direct_ref("origin", BASELINE);
    assert!(
        matches!(&refused, Err(GitError::Unreadable { .. })),
        "{refused:?}"
    );
    git(&remote, &["update-ref", "--no-deref", BASELINE, &head]);
    assert_eq!(
        opened.read_remote_direct_ref("origin", BASELINE),
        Ok(Some(head))
    );
}

/// Git omits a dangling symbolic ref from `ls-remote`, so an empty listing
/// is not proof that the remote baseline is absent
/// (taskalisk/taskalisk#495).
#[test]
fn a_dangling_symbolic_remote_ref_is_unreadable_when_read_directly() {
    const BASELINE: &str = "refs/heads/taskalisk/views-baseline";
    let scratch = Scratch::new("remote-dangling-symref");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let head = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["push", "-q", "origin", &format!("{head}:{STATE}")]);
    git(
        &remote,
        &["symbolic-ref", BASELINE, "refs/heads/taskalisk/missing"],
    );

    let listed = git(
        &repo,
        &["ls-remote", "--symref", "--refs", "origin", BASELINE],
    );
    assert!(
        listed.is_empty(),
        "the fixture must hide the dangling baseline from ls-remote: {listed:?}"
    );
    assert_eq!(
        git(&remote, &["symbolic-ref", "--quiet", BASELINE]),
        "refs/heads/taskalisk/missing",
        "the dangling baseline is present on the remote repository"
    );
    let refused = opened.read_remote_direct_ref("origin", BASELINE);
    assert!(
        matches!(&refused, Err(GitError::Unreadable { .. })),
        "a dangling remote baseline must be unreadable, not absent: {refused:?}"
    );
    assert_eq!(
        opened.read_remote_direct_ref("origin", "refs/heads/taskalisk/never-created"),
        Ok(None),
        "a baseline the remote does not hold is still absent"
    );
}

#[test]
fn a_remote_ref_that_ls_remote_matches_by_its_tail_is_never_the_branch() {
    let scratch = Scratch::new("remote-tail");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let head = git(&repo, &["rev-parse", "HEAD"]);

    // `git ls-remote origin refs/heads/taskalisk/views-state` also returns
    // this ref, because its name ends with the pattern's path components,
    // and it sorts before the real branch.
    let decoy = format!("refs/heads/a/{STATE}");
    git(&repo, &["push", "-q", "origin", &format!("{head}:{decoy}")]);
    let listed = git(&repo, &["ls-remote", "--refs", "origin", STATE]);
    assert!(
        listed.contains(&decoy),
        "the decoy must reach the exact-name check: {listed:?}"
    );
    assert_eq!(
        opened.read_remote_ref("origin", STATE),
        Ok(None),
        "a ref ls-remote matches only by its tail is not the branch"
    );

    let tree = git(&remote, &["rev-parse", &format!("{head}^{{tree}}")]);
    let tip = git(&remote, &["commit-tree", &tree, "-p", &head, "-m", "tip"]);
    git(&remote, &["update-ref", STATE, &tip]);
    assert_eq!(
        opened.read_remote_ref("origin", STATE),
        Ok(Some(tip)),
        "the real branch's tip, never the older decoy's"
    );
}

#[test]
fn a_remote_that_is_not_configured_or_cannot_be_read_is_never_a_missing_branch() {
    let scratch = Scratch::new("remote-bad");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let url = remote.to_str().expect("utf-8 path");
    for name in ["upstream", url, "--upload-pack=touch x", "-x", ""] {
        assert!(
            matches!(
                opened.read_remote_ref(name, STATE),
                Err(GitError::InvalidName { .. })
            ),
            "{name:?}"
        );
    }
    for reference in ["refs/taskalisk/views-state-tip", "refs/tags/x", "HEAD"] {
        assert!(
            matches!(
                opened.read_remote_ref("origin", reference),
                Err(GitError::InvalidName { .. })
            ),
            "{reference}"
        );
    }
    git(
        &repo,
        &["remote", "set-url", "origin", &format!("{url}-missing")],
    );
    let unreachable = opened.read_remote_ref("origin", STATE);
    assert!(
        matches!(unreachable, Err(GitError::Failed { .. })),
        "{unreachable:?}"
    );
}

#[test]
fn a_configured_remote_whose_name_is_an_option_is_never_passed_to_git() {
    let scratch = Scratch::new("remote-dash");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let url = remote.to_str().expect("utf-8 path");
    let marker = scratch.0.join("pwned");
    let name = format!(
        "--upload-pack=touch {}",
        marker.to_str().expect("utf-8 path")
    );
    git(&repo, &["config", &format!("remote.{name}.url"), url]);
    let listed = git(&repo, &["remote"]);
    assert!(
        listed.lines().any(|line| line == name),
        "the dash-led name must pass the configured-name check: {listed:?}"
    );
    let read = opened.read_remote_ref(&name, STATE);
    assert!(
        matches!(read, Err(GitError::InvalidName { .. })),
        "{read:?}"
    );
    assert!(
        !marker.exists(),
        "the remote's name ran as an upload-pack command"
    );
}

/// A remote section with no `url` is listed by `git remote`, yet git reads
/// such a name as the URL itself. It is refused, so a name is
/// never read as a URL.
#[test]
fn a_listed_remote_without_a_url_is_never_read_as_a_url() {
    let scratch = Scratch::new("remote-no-url");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    // git ignores a remote section whose name starts with `/`, so the
    // name is the repository's `file://` URL.
    let url = &format!("file://{}", remote.to_str().expect("utf-8 path"));
    let head = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["push", "-q", "origin", &format!("{head}:{STATE}")]);

    // A section named for the URL, with a refspec and no `url`.
    git(
        &repo,
        &[
            "config",
            &format!("remote.{url}.fetch"),
            "+refs/heads/*:refs/remotes/by-path/*",
        ],
    );
    let listed = git(&repo, &["remote"]);
    assert!(
        listed.lines().any(|line| line == url),
        "the name must pass the listed-name check: {listed:?}"
    );
    let as_url = git(&repo, &["ls-remote", "--refs", url, STATE]);
    assert!(
        as_url.starts_with(&head),
        "git reads the name as a URL: {as_url:?}"
    );
    let read = opened.read_remote_ref(url, STATE);
    assert!(
        matches!(read, Err(GitError::InvalidName { .. })),
        "{read:?}"
    );
    assert_eq!(
        opened.read_remote_ref("origin", STATE),
        Ok(Some(head)),
        "a remote with a configured URL is still read"
    );
}

/// Two more names git reads as a URL or a path while a `url` key exists:
/// a section whose URLs a later empty value cleared, and a section whose
/// name starts with `/`, which git ignores. Both are refused.
#[test]
fn a_remote_whose_url_git_does_not_use_is_never_read_as_a_url() {
    let scratch = Scratch::new("remote-unused-url");
    let (repo, opened) = fixture(&scratch);
    let remote = with_remote(&scratch, &repo);
    let path = remote.to_str().expect("utf-8 path");
    let head = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["push", "-q", "origin", &format!("{head}:{STATE}")]);

    // Cleared: git 2.46 and later drop the first URL and read the name;
    // an earlier git keeps the first URL, which names no repository.
    let cleared = format!("file://{path}");
    let key = format!("remote.{cleared}.url");
    git(
        &repo,
        &["config", "--add", &key, &format!("{path}-missing")],
    );
    git(&repo, &["config", "--add", &key, ""]);
    let listed = git(&repo, &["remote"]);
    assert!(listed.lines().any(|line| line == cleared), "{listed:?}");
    let read = opened.read_remote_ref(&cleared, STATE);
    assert!(
        matches!(read, Err(GitError::InvalidName { .. })),
        "cleared: {read:?}"
    );

    // Slash-led: the section has a URL, git ignores it, and the name is
    // a path to the repository.
    git(
        &repo,
        &[
            "config",
            &format!("remote.{path}.url"),
            &format!("{path}-missing"),
        ],
    );
    let listed = git(&repo, &["remote"]);
    assert!(
        !listed.lines().any(|line| line == path),
        "git must ignore the slash-led section: {listed:?}"
    );
    let as_path = git(&repo, &["ls-remote", "--refs", path, STATE]);
    assert!(
        as_path.starts_with(&head),
        "git reads the name as a path: {as_path:?}"
    );
    let read = opened.read_remote_ref(path, STATE);
    assert!(
        matches!(read, Err(GitError::InvalidName { .. })),
        "slash-led: {read:?}"
    );
}

/// A branch name `git check-ref-format` would refuse never reaches
/// `ls-remote`, which would read it as a pattern.
#[test]
fn a_malformed_remote_branch_name_is_refused_before_git_sees_it() {
    let scratch = Scratch::new("remote-bad-ref");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    for reference in [
        "refs/heads/*",
        "refs/heads/a..b",
        "refs/heads/a b",
        "refs/heads/",
        "refs/heads/a.lock",
    ] {
        let read = opened.read_remote_ref("origin", reference);
        assert!(
            matches!(read, Err(GitError::InvalidName { .. })),
            "{reference}: {read:?}"
        );
    }
}

/// The module comment's accepted risk, shown: `ls-remote` runs the
/// transport command the user's own configuration names for the remote.
/// If this stops holding, the comment in `src/lib.rs` must change with it.
#[test]
fn reading_a_remote_runs_the_transport_command_the_users_configuration_names() {
    let scratch = Scratch::new("remote-transport");
    let (repo, opened) = fixture(&scratch);
    with_remote(&scratch, &repo);
    let marker = scratch.0.join("ran");
    git(
        &repo,
        &[
            "config",
            "remote.origin.uploadpack",
            &format!(
                "touch '{}'; git-upload-pack",
                marker.to_str().expect("utf-8 path")
            ),
        ],
    );
    assert_eq!(opened.read_remote_ref("origin", STATE), Ok(None));
    assert!(
        marker.exists(),
        "remote.origin.uploadpack did not run: the module comment is out of date"
    );
    let comment = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"))
        .expect("read src/lib.rs");
    for named in ["`remote.<name>.uploadpack`", "`core.sshCommand`"] {
        assert!(
            comment.contains(named),
            "the module comment must name {named} among the commands ls-remote runs"
        );
    }
}

#[test]
fn ancestry_is_read_between_full_commit_ids() {
    let scratch = Scratch::new("ancestry");
    let (repo, opened) = fixture(&scratch);
    let first = git(&repo, &["rev-parse", "HEAD"]);
    let child = opened
        .commit_files(Some(&first), &[("a.json", b"1".as_slice())], "child")
        .expect("commit");
    let unrelated = opened
        .commit_files(None, &[("a.json", b"1".as_slice())], "unrelated")
        .expect("commit");
    assert_eq!(opened.is_ancestor(&first, &child), Ok(true));
    assert_eq!(opened.is_ancestor(&child, &child), Ok(true));
    assert_eq!(opened.is_ancestor(&child, &first), Ok(false));
    assert_eq!(opened.is_ancestor(&unrelated, &child), Ok(false));
    assert_eq!(
        opened.is_ancestor(&"0".repeat(40), &child),
        Ok(false),
        "a commit the store does not hold is no ancestor"
    );
    assert!(opened.is_ancestor(&child, &"0".repeat(40)).is_err());
    for revision in ["HEAD", "main", "--all", ""] {
        assert!(
            matches!(
                opened.is_ancestor(revision, &child),
                Err(GitError::InvalidRevision { .. })
            ),
            "{revision}"
        );
        assert!(
            matches!(
                opened.is_ancestor(&child, revision),
                Err(GitError::InvalidRevision { .. })
            ),
            "{revision}"
        );
    }
}
