//! Published default-branch read scope (RFC-0020).
//!
//! A live run reads `.taskalisk/scope.toml` only as the regular-file blob
//! named by the home repository's default-branch commit. The working tree
//! and any `settings.toml` are never authority.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use issue_dag_core::{IssueRef, Repo, is_name};
use issue_dag_gh::{Refusal, Runner};
use serde::Deserialize;
use serde_json::Value;

use crate::sha256;

const PATH: &str = ".taskalisk/scope.toml";
const SIZE_LIMIT: usize = 16 * 1024;

/// The published grant and the receipt facts of one live read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedScope {
    /// Default branch name observed on the home repository.
    pub default_branch: String,
    /// Default-branch commit the blob was read from.
    pub commit: String,
    /// Whether a regular-file blob was present.
    pub present: bool,
    /// SHA-256 of the bytes parsed, when a file was present.
    pub digest: Option<String>,
    /// Published owner grants, lower case.
    pub owners: BTreeSet<String>,
    /// Published repository grants, lower case.
    pub repositories: BTreeSet<Repo>,
    /// A working-tree copy existed and was not authority.
    pub ignored_working_tree: bool,
}

/// Why a published scope could not be admitted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScopeError {
    /// Stable error code.
    pub code: &'static str,
    /// What failed.
    pub problem: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopeFile {
    version: i64,
    owners: Vec<String>,
    repositories: Vec<String>,
}

/// Reads the published scope for `home`, ignoring any working-tree copy in `dir`.
///
/// # Errors
///
/// Returns [`ScopeError`] when the default-branch commit cannot be read, or
/// the published path is present and is not a valid regular-file allowlist.
pub fn load(home: &Repo, dir: &Path) -> Result<PublishedScope, ScopeError> {
    let ignored_working_tree = working_tree_copy(dir);
    let runner = Runner {
        program: OsString::from("gh"),
        env: Vec::new(),
        dir: Some(dir.to_path_buf()),
    };
    let mut scope = fetch(&runner, home)?;
    scope.ignored_working_tree = ignored_working_tree;
    Ok(scope)
}

/// Parses one published allowlist.
///
/// # Errors
///
/// Returns [`ScopeError`] when the bytes are oversized, not UTF-8, or not a
/// version 1 allowlist in the `--trust-owner` and `--trust-repo` grammar.
pub fn parse(bytes: &[u8]) -> Result<(BTreeSet<String>, BTreeSet<Repo>), ScopeError> {
    if bytes.len() > SIZE_LIMIT {
        return Err(invalid("the published scope file is larger than 16 KiB"));
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| invalid("the published scope file is not UTF-8"))?;
    let file: ScopeFile = toml::from_str(text)
        .map_err(|_| invalid("the published scope file is not a version 1 allowlist"))?;
    if file.version != 1 {
        return Err(invalid("the published scope file version is not 1"));
    }
    let mut owners = BTreeSet::new();
    for owner in &file.owners {
        if !is_name(owner) {
            return Err(invalid("a published owner is not an owner name"));
        }
        owners.insert(owner.to_ascii_lowercase());
    }
    let mut repositories = BTreeSet::new();
    for repository in &file.repositories {
        let Some(parsed) = Repo::parse(repository) else {
            return Err(invalid("a published repository is not owner/repo"));
        };
        repositories.insert(parsed);
    }
    Ok((owners, repositories))
}

fn fetch(runner: &Runner, home: &Repo) -> Result<PublishedScope, ScopeError> {
    let metadata = api_json(runner, &format!("repos/{home}"))?;
    let default_branch = metadata["default_branch"]
        .as_str()
        .filter(|branch| branch_name(branch))
        .ok_or_else(|| unreadable("the home repository default branch could not be read"))?
        .to_owned();
    let commit_doc = api_json(
        runner,
        &format!("repos/{home}/commits/{}", path_segment(&default_branch)),
    )?;
    let commit = sha(commit_doc["sha"].as_str())
        .ok_or_else(|| unreadable("the default-branch commit could not be read"))?;
    let tree = sha(commit_doc["commit"]["tree"]["sha"].as_str())
        .ok_or_else(|| unreadable("the default-branch tree could not be read"))?;
    let root = tree_entries(runner, home, &tree)?;
    let Some(taskalisk) = root.iter().find(|entry| entry.path == ".taskalisk") else {
        return Ok(absent(default_branch, commit));
    };
    if taskalisk.mode != "040000" || taskalisk.kind != "tree" {
        return Err(invalid(
            ".taskalisk on the default branch is not a directory",
        ));
    }
    let nested = tree_entries(runner, home, &taskalisk.sha)?;
    let Some(file) = nested.iter().find(|entry| entry.path == "scope.toml") else {
        return Ok(absent(default_branch, commit));
    };
    if file.kind != "blob" || !matches!(file.mode.as_str(), "100644" | "100755") {
        return Err(invalid(
            "the published .taskalisk/scope.toml is not a regular file",
        ));
    }
    if file.size.is_some_and(|size| size > SIZE_LIMIT) {
        return Err(invalid("the published scope file is larger than 16 KiB"));
    }
    let bytes = api_raw(runner, &format!("repos/{home}/git/blobs/{}", file.sha))?;
    let (owners, repositories) = parse(&bytes)?;
    Ok(PublishedScope {
        default_branch,
        commit,
        present: true,
        digest: Some(format!("sha256:{}", sha256::hex(&bytes))),
        owners,
        repositories,
        ignored_working_tree: false,
    })
}

const fn absent(default_branch: String, commit: String) -> PublishedScope {
    PublishedScope {
        default_branch,
        commit,
        present: false,
        digest: None,
        owners: BTreeSet::new(),
        repositories: BTreeSet::new(),
        ignored_working_tree: false,
    }
}

struct TreeEntry {
    path: String,
    mode: String,
    kind: String,
    sha: String,
    size: Option<usize>,
}

fn tree_entries(runner: &Runner, home: &Repo, tree: &str) -> Result<Vec<TreeEntry>, ScopeError> {
    let document = api_json(runner, &format!("repos/{home}/git/trees/{tree}"))?;
    if document["truncated"] == true {
        return Err(unreadable("the default-branch tree listing was truncated"));
    }
    let Some(entries) = document["tree"].as_array() else {
        return Err(unreadable("the default-branch tree listing was not a tree"));
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = entry["path"]
            .as_str()
            .ok_or_else(|| unreadable("a tree entry had no path"))?;
        let mode = entry["mode"]
            .as_str()
            .ok_or_else(|| unreadable("a tree entry had no mode"))?;
        let kind = entry["type"]
            .as_str()
            .ok_or_else(|| unreadable("a tree entry had no type"))?;
        let sha = sha(entry["sha"].as_str())
            .ok_or_else(|| unreadable("a tree entry had no object id"))?;
        let size = entry["size"]
            .as_u64()
            .and_then(|size| usize::try_from(size).ok());
        out.push(TreeEntry {
            path: path.to_owned(),
            mode: mode.to_owned(),
            kind: kind.to_owned(),
            sha,
            size,
        });
    }
    Ok(out)
}

fn api_json(runner: &Runner, path: &str) -> Result<Value, ScopeError> {
    let bytes = api(runner, path, false)?;
    serde_json::from_slice(&bytes).map_err(|_| unreadable("a GitHub scope read was not JSON"))
}

fn api_raw(runner: &Runner, path: &str) -> Result<Vec<u8>, ScopeError> {
    api(runner, path, true)
}

fn api(runner: &Runner, path: &str, raw: bool) -> Result<Vec<u8>, ScopeError> {
    let source = format!("gh api {path}");
    let mut argv = vec!["api".to_owned(), path.to_owned()];
    if raw {
        argv.push("-H".to_owned());
        argv.push("Accept: application/vnd.github.raw".to_owned());
    }
    match runner.run(&source, &argv) {
        Ok(bytes) => Ok(bytes),
        Err(Refusal::NotFound | Refusal::Failed(_)) => Err(unreadable(
            "the published read scope could not be read from the default branch",
        )),
    }
}

/// Whether the checkout that contains `dir` has a working-tree
/// `.taskalisk/scope.toml`.
///
/// The lookup uses the worktree root when `dir` is inside a checkout, so a
/// run started in a subdirectory still sees the root copy. The copy is never
/// authority. A run reports it when it exists.
#[must_use]
pub fn working_tree_copy(dir: &Path) -> bool {
    let root = crate::cli::open_worktree(dir).map_or_else(
        |_| dir.to_path_buf(),
        |repository| repository.path().to_path_buf(),
    );
    fs::symlink_metadata(root.join(PATH)).is_ok()
}

/// The out-of-scope finding text: the unread reference and the grant.
///
/// Plan names the published file and the flags that widen that command.
/// Doctor names only the published file, because live doctor rejects those flags.
#[must_use]
pub fn out_of_scope_finding(message: &str, concerns: Option<&IssueRef>, flags: bool) -> String {
    let grant = match concerns {
        Some(reference) => {
            let repo = format!("{}/{}", reference.owner(), reference.repo());
            let owner = reference.owner();
            if flags {
                format!(
                    "Publish {repo} in .taskalisk/scope.toml on the default branch, or pass --trust-repo {repo} or --trust-owner {owner}."
                )
            } else {
                format!("Publish {repo} in .taskalisk/scope.toml on the default branch.")
            }
        }
        None if flags => {
            "Publish the repository in .taskalisk/scope.toml on the default branch, or pass --trust-repo or --trust-owner.".to_owned()
        }
        None => "Publish the repository in .taskalisk/scope.toml on the default branch.".to_owned(),
    };
    concerns.map_or_else(
        || format!("{message} {grant}"),
        |reference| format!("{message}: {reference}. {grant}"),
    )
}

fn branch_name(branch: &str) -> bool {
    // Git accepts non-ASCII branch names. `path_segment` percent-encodes
    // every byte that is not unreserved, so the commit lookup stays one path
    // segment. `..` is rejected because `.` is unreserved and would survive
    // that encoding.
    !branch.is_empty() && !branch.contains("..") && branch.chars().all(|ch| !ch.is_control())
}

fn path_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn sha(value: Option<&str>) -> Option<String> {
    let value = value?;
    (matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

fn invalid(problem: &str) -> ScopeError {
    ScopeError {
        code: "scope.published_invalid",
        problem: problem.to_owned(),
    }
}

fn unreadable(problem: &str) -> ScopeError {
    ScopeError {
        code: "scope.published_unreadable",
        problem: problem.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_version_one_repository_list_parses() {
        let (owners, repositories) =
            parse(b"version = 1\nrepositories = [\"FlyingRobots/Baker-Street\"]\nowners = []\n")
                .expect("valid");
        assert!(owners.is_empty());
        assert_eq!(
            repositories
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["flyingrobots/baker-street"]
        );
    }

    #[test]
    fn an_unknown_key_is_rejected() {
        assert!(parse(b"version = 1\nrepositories = []\nowners = []\ncommand = \"no\"\n").is_err());
    }

    #[test]
    fn oversized_and_non_utf8_files_are_rejected() {
        let oversized = vec![b'a'; super::SIZE_LIMIT + 1];
        assert!(parse(&oversized).is_err());
        assert!(parse(&[0xff, 0xfe]).is_err());
    }

    #[test]
    fn a_default_branch_name_may_be_non_ascii_and_must_not_contain_dot_dot() {
        assert!(super::branch_name("main"));
        assert!(super::branch_name("主线"));
        assert!(super::branch_name("release/1"));
        assert!(!super::branch_name(""));
        assert!(!super::branch_name(".."));
        assert!(!super::branch_name("main\n"));
    }

    #[test]
    fn sha_accepts_sha1_and_sha256_hex_oids_only() {
        let sha1 = "0123456789abcdef0123456789ABCDEF01234567";
        let sha256 = "5993beddcd610deebf55069dc30794aa89c36eaf7473b2fad0ce36b6cfadb24c";
        assert_eq!(super::sha(Some(sha1)), Some(sha1.to_ascii_lowercase()));
        assert_eq!(super::sha(Some(sha256)), Some(sha256.to_owned()));
        assert_eq!(super::sha(Some("deadbeef")), None);
        assert_eq!(super::sha(Some(&"g".repeat(40))), None);
        assert_eq!(super::sha(Some(&"a".repeat(63))), None);
        assert_eq!(super::sha(Some(&"a".repeat(65))), None);
    }
}
