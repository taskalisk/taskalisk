//! The enrolment inventory `.taskalisk/views/enrollments.json`
//! (taskalisk/taskalisk#279, `docs/views.md` *Enrolment*, ADR 0017
//! section 7). Enrolment is what makes a comment a publication target.
//! Regeneration never writes this file.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use issue_dag_core::{IssueRef, Repo};
use serde::Deserialize;

use crate::views_ledger::CommentIdentity;

/// The inventory's path in the home repository.
pub const PATH: &str = ".taskalisk/views/enrollments.json";

/// The inventory version this binary reads.
pub const VERSION: u64 = 1;

/// One enrolled container and its designated comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enrollment {
    /// The container, `owner/repo#N` in the home repository.
    pub container: IssueRef,
    /// The designated comment and the four identities it must match.
    pub target: CommentIdentity,
}

/// The reviewed enrolment list of one home repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    /// Every enrolment, in file order.
    pub enrollments: Vec<Enrollment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInventory {
    version: u64,
    enrollments: Vec<RawEnrollment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEnrollment {
    container: String,
    comment_id: u64,
    expected_author: String,
}

/// Why the inventory could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryError {
    /// The finding: `view.identity` for an ambiguous or foreign enrolment,
    /// otherwise a sentence about the file.
    pub code: &'static str,
    /// What is wrong.
    pub message: String,
}

impl Inventory {
    /// The enrolment of `container`, if the list names it once.
    #[must_use]
    pub fn get(&self, container: &IssueRef) -> Option<&Enrollment> {
        self.enrollments
            .iter()
            .find(|entry| entry.container == *container)
    }

    /// The bulk-write backstop: one comment per enrolled container.
    #[must_use]
    pub const fn bound(&self) -> usize {
        self.enrollments.len()
    }
}

/// Reads the inventory from the default branch of the checkout at `dir`.
/// The default branch is the one `origin` names. The working tree, a
/// feature-branch `HEAD`, and a rewritten local `origin/HEAD` are not
/// authority: enrolment changes only through a reviewed commit on the
/// default branch.
///
/// # Errors
///
/// [`InventoryError`] when the default branch cannot be named, the file is
/// missing or unreadable there, the inventory is not version 1, or it names
/// an ambiguous, foreign or malformed enrolment.
pub fn load(dir: &Path, home: &Repo) -> Result<Inventory, InventoryError> {
    let text = show_default_branch(dir)?;
    parse(&text, home)
}

/// Parses inventory text for `home`.
///
/// # Errors
///
/// As [`load`].
pub fn parse(text: &str, home: &Repo) -> Result<Inventory, InventoryError> {
    let raw: RawInventory = serde_json::from_str(text).map_err(|error| InventoryError {
        code: "view.identity",
        message: format!("{PATH} is not a valid enrolment inventory: {error}"),
    })?;
    if raw.version != VERSION {
        return Err(InventoryError {
            code: "view.identity",
            message: format!("{PATH} version {} is not {VERSION}", raw.version),
        });
    }
    let mut enrollments = Vec::new();
    let mut containers = BTreeSet::new();
    let mut comments = BTreeSet::new();
    for entry in raw.enrollments {
        let Some(container) = IssueRef::parse(&entry.container) else {
            return Err(InventoryError {
                code: "view.identity",
                message: format!("{} is not a container reference", entry.container),
            });
        };
        if Repo::of(&container) != *home {
            return Err(InventoryError {
                code: "view.identity",
                message: format!("{container} is not in the home repository {home}"),
            });
        }
        if !containers.insert(container.clone()) {
            return Err(InventoryError {
                code: "view.identity",
                message: format!("{container} is enrolled more than once"),
            });
        }
        if !comments.insert(entry.comment_id) {
            return Err(InventoryError {
                code: "view.identity",
                message: format!(
                    "comment {} is enrolled for more than one target",
                    entry.comment_id
                ),
            });
        }
        let target = CommentIdentity::new(
            &home.to_string(),
            u64::from(container.number()),
            entry.comment_id,
            &entry.expected_author,
        )
        .map_err(|why| InventoryError {
            code: "view.identity",
            message: why,
        })?;
        enrollments.push(Enrollment { container, target });
    }
    Ok(Inventory { enrollments })
}

fn show_default_branch(dir: &Path) -> Result<String, InventoryError> {
    let branch = default_branch_name(dir)?;
    fetch_default_branch(dir, &branch)?;
    let spec = format!("refs/remotes/origin/{branch}:{PATH}");
    let output = git(dir, &["show", &spec]).map_err(|error| InventoryError {
        code: "view.identity",
        message: format!("{PATH} could not be read from the default branch: {error}"),
    })?;
    if !output.status.success() {
        return Err(InventoryError {
            code: "view.identity",
            message: format!("{PATH} is not on the default branch of the home repository"),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| InventoryError {
        code: "view.identity",
        message: format!("{PATH} is not UTF-8"),
    })
}

fn default_branch_name(dir: &Path) -> Result<String, InventoryError> {
    // The remote names its default branch. A local rewrite of
    // refs/remotes/origin/HEAD is not authority.
    let output =
        git(dir, &["ls-remote", "--symref", "origin", "HEAD"]).map_err(|error| InventoryError {
            code: "view.identity",
            message: format!("the default branch could not be named: {error}"),
        })?;
    if !output.status.success() {
        return Err(InventoryError {
            code: "view.identity",
            message: "the default branch could not be named from origin".to_owned(),
        });
    }
    let named = String::from_utf8(output.stdout).map_err(|_| InventoryError {
        code: "view.identity",
        message: "the default branch name is not UTF-8".to_owned(),
    })?;
    let branch = named.lines().find_map(|line| {
        let rest = line.strip_prefix("ref: refs/heads/")?;
        let (branch, head) = rest.split_once('\t')?;
        (head == "HEAD").then_some(branch)
    });
    let Some(branch) = branch else {
        return Err(InventoryError {
            code: "view.identity",
            message: "origin does not name a default branch".to_owned(),
        });
    };
    if !branch_name(branch) {
        return Err(InventoryError {
            code: "view.identity",
            message: "the default branch name is not a plain branch name".to_owned(),
        });
    }
    Ok(branch.to_owned())
}

fn fetch_default_branch(dir: &Path, branch: &str) -> Result<(), InventoryError> {
    let spec = format!("refs/heads/{branch}:refs/remotes/origin/{branch}");
    let output = git(dir, &["fetch", "-q", "origin", &spec]).map_err(|error| InventoryError {
        code: "view.identity",
        message: format!("the default branch could not be fetched: {error}"),
    })?;
    if !output.status.success() {
        return Err(InventoryError {
            code: "view.identity",
            message: "the default-branch inventory could not be read".to_owned(),
        });
    }
    Ok(())
}

fn branch_name(branch: &str) -> bool {
    !branch.is_empty()
        && !branch.starts_with('-')
        && !branch.contains("..")
        && !branch.contains('\\')
        && branch.bytes().all(|byte| {
            byte != b' ' && byte != b'~' && byte != b'^' && byte != b':' && byte != b'?'
        })
}

fn git(dir: &Path, args: &[&str]) -> Result<std::process::Output, std::io::Error> {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(name);
        }
    }
    command.arg("-C").arg(dir).args(args).output()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> Repo {
        Repo::parse("o/r").expect("home")
    }

    #[test]
    fn a_valid_inventory_names_each_container_once() {
        let text = r#"{
            "version": 1,
            "enrollments": [
                {"container": "o/r#1", "comment_id": 1001, "expected_author": "github-actions[bot]"}
            ]
        }"#;
        let inventory = parse(text, &home()).expect("inventory");
        assert_eq!(inventory.bound(), 1);
        assert_eq!(
            inventory
                .get(&IssueRef::parse("o/r#1").unwrap())
                .unwrap()
                .target
                .comment_id(),
            1001
        );
    }

    #[test]
    fn a_duplicate_container_or_comment_is_ambiguous() {
        let duplicate_container = r#"{
            "version": 1,
            "enrollments": [
                {"container": "o/r#1", "comment_id": 1, "expected_author": "bot"},
                {"container": "o/r#1", "comment_id": 2, "expected_author": "bot"}
            ]
        }"#;
        assert!(parse(duplicate_container, &home()).is_err());
        let duplicate_comment = r#"{
            "version": 1,
            "enrollments": [
                {"container": "o/r#1", "comment_id": 1, "expected_author": "bot"},
                {"container": "o/r#2", "comment_id": 1, "expected_author": "bot"}
            ]
        }"#;
        assert!(parse(duplicate_comment, &home()).is_err());
    }

    #[test]
    fn a_foreign_container_is_refused() {
        let text = r#"{
            "version": 1,
            "enrollments": [
                {"container": "other/repo#1", "comment_id": 1, "expected_author": "bot"}
            ]
        }"#;
        let error = parse(text, &home()).expect_err("foreign");
        assert_eq!(error.code, "view.identity");
    }
}
