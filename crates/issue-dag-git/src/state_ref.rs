//! State-branch helpers: exact ref reads, files read from a commit's flat
//! tree, commits built from objects alone, and fast-forward-only ref
//! updates (flyingrobots/taskalisk#378).
//!
//! A state branch, such as Taskalisk's view publication ledger on
//! `refs/heads/taskalisk/views-state` (ADR 0017), holds one flat tree of
//! files. These helpers read and extend it without a checkout: a commit is
//! built with `hash-object -w`, `mktree` and `commit-tree`, so `HEAD`, the
//! index and every work tree stay as they were. A ref moves only through
//! [`GitRepository::update_ref_fast_forward`], which checks ancestry and
//! then updates by compare-and-swap (`update-ref --stdin`), so a competing
//! writer or a rewound history is refused, never overwritten.
//!
//! Every name and revision is checked before git sees it: a ref must lie
//! under `refs/heads/` or Taskalisk's own `refs/taskalisk/`, a remote must
//! be a name `git remote` lists that has a URL in the configuration and
//! does not start with `-`, a file name must be one plain path
//! component, and a revision must be a full object ID, so no argument can
//! be read as an option, a range, a URL or a path.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{At, GitError, GitRepository, git, git_with, text};

/// The identity of every commit the helpers make: the author and committer
/// are fixed, so a commit never depends on, or fails for want of, a
/// configured `user.name`.
const IDENTITY: &[(&str, &str)] = &[
    ("GIT_AUTHOR_NAME", "taskalisk"),
    ("GIT_AUTHOR_EMAIL", "taskalisk@users.noreply.invalid"),
    ("GIT_COMMITTER_NAME", "taskalisk"),
    ("GIT_COMMITTER_EMAIL", "taskalisk@users.noreply.invalid"),
];

/// Refuses a ref outside `refs/heads/` and `refs/taskalisk/`, or one
/// `git check-ref-format` would refuse. `refs/taskalisk/` holds Taskalisk's
/// own local records, such as the tip a views run left
/// (flyingrobots/taskalisk#456); default refspecs neither fetch nor push it.
fn check_ref(reference: &str) -> Result<(), GitError> {
    let invalid = || GitError::InvalidName {
        name: reference.to_owned(),
    };
    let rest = reference
        .strip_prefix("refs/heads/")
        .or_else(|| reference.strip_prefix("refs/taskalisk/"))
        .ok_or_else(invalid)?;
    let bad_component = |component: &str| {
        component.is_empty()
            || component.starts_with('.')
            || component.ends_with('.')
            // git refuses exactly `.lock`, case-sensitively.
            || component.as_bytes().ends_with(b".lock")
    };
    if rest.split('/').any(bad_component)
        || reference.contains("..")
        || reference.contains("@{")
        || reference
            .chars()
            .any(|c| c.is_control() || matches!(c, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\'))
    {
        return Err(invalid());
    }
    Ok(())
}

/// The local repository `url` names, when the remote is a path this
/// process can inspect. `None` means the remote is not a local
/// repository. A URL that names a local path which is not a directory is
/// an error: an empty listing must not become a missing ref.
fn local_remote_directory(url: &str, base: &Path) -> Result<Option<PathBuf>, String> {
    let raw = if let Some(rest) = url.strip_prefix("file://") {
        rest.strip_prefix("localhost").unwrap_or(rest)
    } else if url.contains("://") {
        return Ok(None);
    } else if !url.starts_with('/') && !url.starts_with('.') && url.contains(':') {
        // `host:path` and `user@host:path`, which are not local paths.
        return Ok(None);
    } else if url.starts_with('/')
        || url.starts_with('.')
        || url.contains('/')
        || Path::new(url).is_dir()
    {
        url
    } else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Err(format!("local remote URL {url:?} names no path"));
    }
    let path = Path::new(raw);
    let resolved = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    if resolved.is_dir() {
        Ok(Some(resolved))
    } else {
        Err(format!(
            "local remote {} is not a directory",
            resolved.display()
        ))
    }
}

/// The commit `reference` points at in the repository at `directory`, or
/// `None` when that repository has no such ref. A symbolic ref is
/// unreadable, including a dangling one, which `for-each-ref` omits.
fn read_direct_ref_in(directory: &Path, reference: &str) -> Result<Option<String>, GitError> {
    let at = At::Discover(directory);
    let symbolic = ["symbolic-ref", "--quiet", reference];
    match git(at, &symbolic) {
        Ok(target) => {
            return Err(GitError::Unreadable {
                command: super::command_line(at, &symbolic),
                why: format!(
                    "{reference} is a symbolic ref to {}",
                    String::from_utf8_lossy(&target).trim_end()
                ),
            });
        }
        Err(GitError::Failed {
            status: Some(1), ..
        }) => {}
        Err(other) => return Err(other),
    }
    let args = [
        "for-each-ref",
        "--format=%(refname)%00%(objectname)%00%(objecttype)%00%(symref)",
        reference,
    ];
    let out = text(at, &args, git(at, &args)?)?;
    for line in out.lines() {
        let fields: Vec<&str> = line.split('\0').collect();
        let [name, oid, kind, symref] = fields[..] else {
            return Err(GitError::Unreadable {
                command: super::command_line(at, &args),
                why: format!("{line:?} is not four fields"),
            });
        };
        if name != reference {
            continue;
        }
        if !symref.is_empty() {
            return Err(GitError::Unreadable {
                command: super::command_line(at, &args),
                why: format!("{reference} is a symbolic ref to {symref}"),
            });
        }
        if kind != "commit" {
            return Err(GitError::Unreadable {
                command: super::command_line(at, &args),
                why: format!("{reference} points at a {kind}, not a commit"),
            });
        }
        check_oid(oid)?;
        return Ok(Some(oid.to_owned()));
    }
    Ok(None)
}

/// Refuses a file name that is not one plain path component, or that a
/// checkout must never meet: any dot file (`.git` in any case,
/// `.gitmodules`) and `.git`'s NTFS short name `GIT~1`.
fn check_name(name: &str) -> Result<(), GitError> {
    if name.is_empty()
        || name.starts_with('.')
        || name.eq_ignore_ascii_case("git~1")
        || name.contains('/')
        || name.chars().any(char::is_control)
    {
        return Err(GitError::InvalidName {
            name: name.to_owned(),
        });
    }
    Ok(())
}

/// Refuses a revision that is not a full object ID in lower-case hex.
fn check_oid(revision: &str) -> Result<(), GitError> {
    let hex = revision
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if hex && matches!(revision.len(), 40 | 64) {
        Ok(())
    } else {
        Err(GitError::InvalidRevision {
            revision: revision.to_owned(),
        })
    }
}

/// The object ID `ls-remote` listed for exactly `reference`, or `None`
/// when no line names it. `ls-remote` matches a pattern by its trailing
/// path components, so a line can name another ref; such a line is passed
/// over once it splits at a tab, and its object ID is not checked.
///
/// # Errors
///
/// Why the listing cannot be read: a line has no tab, or the line that
/// names `reference` does not start with a full object ID.
fn remote_tip(listing: &str, reference: &str) -> Result<Option<String>, String> {
    for line in listing.lines() {
        let unreadable = || format!("{line:?} is not an object ID and a ref");
        let (oid, name) = line.split_once('\t').ok_or_else(unreadable)?;
        if name == reference {
            check_oid(oid).map_err(|_| unreadable())?;
            return Ok(Some(oid.to_owned()));
        }
    }
    Ok(None)
}

/// One entry of a flat tree: the `mktree` line without its name, and the
/// object ID and type.
struct Entry {
    mode: String,
    kind: String,
    oid: String,
}

impl GitRepository {
    /// The commit `reference` points at, or `None` when it does not exist
    /// (`git for-each-ref`, matched exactly, so `refs/heads/a` never reads
    /// `refs/heads/a/b`). A symbolic ref is refused, never followed, so an
    /// update through it can never move the ref it names.
    ///
    /// # Errors
    ///
    /// [`GitError::InvalidName`] for a ref outside `refs/heads/` and
    /// `refs/taskalisk/`;
    /// [`GitError::Unreadable`] when the ref is symbolic or points at
    /// something other than a commit; another [`GitError`] when git fails
    /// or its output cannot be read.
    pub fn read_ref(&self, reference: &str) -> Result<Option<String>, GitError> {
        check_ref(reference)?;
        let at = self.at();
        // `for-each-ref` omits a dangling symbolic ref, which would read as
        // absent; `symbolic-ref --quiet` exits 0 for any symbolic ref and 1
        // for one that is not symbolic or does not exist.
        let symbolic = ["symbolic-ref", "--quiet", reference];
        match git(at, &symbolic) {
            Ok(target) => {
                return Err(GitError::Unreadable {
                    command: super::command_line(at, &symbolic),
                    why: format!(
                        "{reference} is a symbolic ref to {}",
                        String::from_utf8_lossy(&target).trim_end()
                    ),
                });
            }
            Err(GitError::Failed {
                status: Some(1), ..
            }) => {}
            Err(other) => return Err(other),
        }
        let args = [
            "for-each-ref",
            "--format=%(refname)%00%(objectname)%00%(objecttype)%00%(symref)",
            reference,
        ];
        let out = text(at, &args, git(at, &args)?)?;
        for line in out.lines() {
            let fields: Vec<&str> = line.split('\0').collect();
            let [name, oid, kind, symref] = fields[..] else {
                return Err(GitError::Unreadable {
                    command: super::command_line(at, &args),
                    why: format!("{line:?} is not four fields"),
                });
            };
            if name != reference {
                continue;
            }
            if !symref.is_empty() {
                return Err(GitError::Unreadable {
                    command: super::command_line(at, &args),
                    why: format!("{reference} is a symbolic ref to {symref}"),
                });
            }
            if kind != "commit" {
                return Err(GitError::Unreadable {
                    command: super::command_line(at, &args),
                    why: format!("{reference} points at a {kind}, not a commit"),
                });
            }
            check_oid(oid)?;
            return Ok(Some(oid.to_owned()));
        }
        Ok(None)
    }

    /// The bytes of the file `name` at the top of `commit`'s tree, or
    /// `None` when there is no such entry.
    ///
    /// # Errors
    ///
    /// [`GitError::InvalidRevision`] when `commit` is not a full object ID;
    /// [`GitError::InvalidName`] when `name` is not one path component;
    /// another [`GitError`] when git fails, the commit does not exist, or
    /// the entry is not a regular file.
    pub fn read_file_at(&self, commit: &str, name: &str) -> Result<Option<Vec<u8>>, GitError> {
        check_oid(commit)?;
        check_name(name)?;
        let entries = self.read_flat_tree(commit)?;
        let Some(entry) = entries.get(name) else {
            return Ok(None);
        };
        if entry.kind != "blob" || entry.mode != "100644" {
            return Err(GitError::Unreadable {
                command: format!("git ls-tree {commit}"),
                why: format!("{name:?} is a {} with mode {}", entry.kind, entry.mode),
            });
        }
        check_oid(&entry.oid)?;
        git(self.at(), &["cat-file", "blob", &entry.oid]).map(Some)
    }

    /// The names of the entries at the top of `commit`'s tree, in byte
    /// order.
    ///
    /// # Errors
    ///
    /// [`GitError::InvalidRevision`] when `commit` is not a full object ID;
    /// another [`GitError`] when git fails or the commit does not exist.
    pub fn read_file_names_at(&self, commit: &str) -> Result<Vec<String>, GitError> {
        check_oid(commit)?;
        Ok(self.read_flat_tree(commit)?.into_keys().collect())
    }

    /// Makes a commit whose tree is `parent`'s tree (empty without a
    /// parent) with each of `files` added or replaced, and whose only
    /// parent is `parent`, and returns its object ID. It moves no ref and
    /// touches neither `HEAD`, the index nor a work tree. A later file of
    /// the same name replaces an earlier one.
    ///
    /// # Errors
    ///
    /// [`GitError::InvalidRevision`] when `parent` is not a full object ID;
    /// [`GitError::InvalidName`] for a file name that is not one path
    /// component; another [`GitError`] when git fails.
    pub fn commit_files(
        &self,
        parent: Option<&str>,
        files: &[(&str, &[u8])],
        message: &str,
    ) -> Result<String, GitError> {
        if let Some(parent) = parent {
            check_oid(parent)?;
        }
        for (name, _) in files {
            check_name(name)?;
        }
        let mut entries = match parent {
            Some(parent) => self.read_flat_tree(parent)?,
            None => BTreeMap::new(),
        };
        let at = self.at();
        for (name, bytes) in files {
            let args = ["hash-object", "-w", "--stdin"];
            let oid = self.oid(&args, git_with(at, &args, Some(bytes), &[])?)?;
            entries.insert(
                (*name).to_owned(),
                Entry {
                    mode: "100644".to_owned(),
                    kind: "blob".to_owned(),
                    oid,
                },
            );
        }
        let mut listing = Vec::new();
        for (name, entry) in &entries {
            listing.extend_from_slice(
                format!("{} {} {}\t{name}\0", entry.mode, entry.kind, entry.oid).as_bytes(),
            );
        }
        let args = ["mktree", "-z"];
        let tree = self.oid(&args, git_with(at, &args, Some(&listing), &[])?)?;
        let mut args = vec!["commit-tree", "--no-gpg-sign", "-m", message];
        if let Some(parent) = parent {
            args.extend(["-p", parent]);
        }
        args.push(&tree);
        self.oid(&args, git_with(at, &args, None, IDENTITY)?)
    }

    /// Moves `reference` to `new` only as a fast-forward from `old`, its
    /// current commit (`None`: create it, refused when it exists). `new`
    /// must descend from `old` (`merge-base --is-ancestor`), and the update
    /// is a compare-and-swap (`update-ref --no-deref --stdin`), so a writer
    /// that moved the ref first is never overwritten and a symbolic ref is
    /// never followed. The update runs the repository's
    /// `reference-transaction` hook, as every ref update does.
    ///
    /// # Errors
    ///
    /// [`GitError::InvalidName`] or [`GitError::InvalidRevision`] for an
    /// unaccepted ref or revision; [`GitError::Unreadable`] when the ref is
    /// symbolic or not a commit; [`GitError::NotFastForward`] when `new`
    /// does not descend from `old`; [`GitError::RefMoved`] when the ref is
    /// not at `old` (exists, for a create); another [`GitError`] when git
    /// fails. The ref is unchanged after every error.
    pub fn update_ref_fast_forward(
        &self,
        reference: &str,
        new: &str,
        old: Option<&str>,
    ) -> Result<(), GitError> {
        check_ref(reference)?;
        check_oid(new)?;
        if let Some(old) = old {
            check_oid(old)?;
        }
        // Refuses a symbolic ref; `--no-deref` below keeps one created
        // after this read from being followed.
        self.read_ref(reference)?;
        let at = self.at();
        let commit = format!("{new}^{{commit}}");
        git(at, &["rev-parse", "--verify", "--quiet", &commit])?;
        if let Some(old) = old {
            match git(at, &["merge-base", "--is-ancestor", old, new]) {
                Ok(_) => {}
                Err(GitError::Failed {
                    status: Some(1), ..
                }) => {
                    return Err(GitError::NotFastForward {
                        reference: reference.to_owned(),
                        old: old.to_owned(),
                        new: new.to_owned(),
                    });
                }
                Err(other) => return Err(other),
            }
        }
        let instruction = old.map_or_else(
            || format!("create {reference} {new}\n"),
            |old| format!("update {reference} {new} {old}\n"),
        );
        match git_with(
            at,
            &["update-ref", "--no-deref", "--stdin"],
            Some(instruction.as_bytes()),
            &[],
        ) {
            Ok(_) => Ok(()),
            Err(failed @ GitError::Failed { .. }) => {
                if self.read_ref(reference)?.as_deref() == old {
                    Err(failed)
                } else {
                    Err(GitError::RefMoved {
                        reference: reference.to_owned(),
                        expected: old.map(str::to_owned),
                    })
                }
            }
            Err(other) => Err(other),
        }
    }

    /// The commit branch `reference` points at on `remote`, or `None` when
    /// the remote has no such branch (`git ls-remote --refs`, matched by
    /// exact name). It only reads: no object is fetched and no ref, local
    /// or remote-tracking, moves. `remote` must be a name `git remote`
    /// lists, must not start with `-`, and must have a `remote.<name>.url`
    /// that is not empty, so git reads it as that remote and never as
    /// an option, a URL or a path. The call runs the remote's transport
    /// commands (the crate's module comment lists them) and has no
    /// deadline: it waits as long as the transport does.
    ///
    /// # Errors
    ///
    /// [`GitError::InvalidName`] for a ref that is outside `refs/heads/`
    /// or that `git check-ref-format` would refuse, and for a remote that
    /// fails any of the three conditions above; another [`GitError`] when
    /// git fails, including when the remote cannot be reached, or its
    /// answer cannot be read. A remote that cannot be read is never a
    /// missing branch.
    pub fn read_remote_ref(
        &self,
        remote: &str,
        reference: &str,
    ) -> Result<Option<String>, GitError> {
        check_ref(reference)?;
        if !reference.starts_with("refs/heads/") {
            return Err(GitError::InvalidName {
                name: reference.to_owned(),
            });
        }
        let at = self.at();
        let not_a_remote = || GitError::InvalidName {
            name: remote.to_owned(),
        };
        let configured = text(at, &["remote"], git(at, &["remote"])?)?;
        if remote.starts_with('-') || !configured.lines().any(|name| name == remote) {
            return Err(not_a_remote());
        }
        // `git remote` also lists a section that sets no URL, and git reads
        // such a name as the URL itself. An empty value clears the URLs set
        // before it, so the last value, which `--get` answers, decides.
        let key = format!("remote.{remote}.url");
        let lookup = ["config", "--default", "", "--get", key.as_str()];
        let url = text(at, &lookup, git(at, &lookup)?)?;
        if url.trim_end_matches('\n').is_empty() {
            return Err(not_a_remote());
        }
        let args = ["ls-remote", "--refs", remote, reference];
        let out = text(at, &args, git(at, &args)?)?;
        remote_tip(&out, reference).map_err(|why| GitError::Unreadable {
            command: super::command_line(at, &args),
            why,
        })
    }

    /// The commit `reference` points at on `remote`, or `None` when the
    /// remote has no such branch. Unlike [`read_remote_ref`](Self::read_remote_ref),
    /// a symbolic remote ref is unreadable, never peeled: a baseline that
    /// follows another branch would hide a rewind of that branch
    /// (taskalisk/taskalisk#495). It only reads: no object is fetched and
    /// no ref moves. The remote-name rules are those of
    /// [`read_remote_ref`](Self::read_remote_ref).
    ///
    /// # Errors
    ///
    /// The same errors as [`read_remote_ref`](Self::read_remote_ref), and
    /// [`GitError::Unreadable`] when the remote ref is symbolic. Git omits
    /// a dangling symbolic ref from `ls-remote`; when the remote URL is a
    /// local repository, that repository is inspected so the dangling ref
    /// is still unreadable rather than absent.
    pub fn read_remote_direct_ref(
        &self,
        remote: &str,
        reference: &str,
    ) -> Result<Option<String>, GitError> {
        check_ref(reference)?;
        if !reference.starts_with("refs/heads/") {
            return Err(GitError::InvalidName {
                name: reference.to_owned(),
            });
        }
        let at = self.at();
        let not_a_remote = || GitError::InvalidName {
            name: remote.to_owned(),
        };
        let configured = text(at, &["remote"], git(at, &["remote"])?)?;
        if remote.starts_with('-') || !configured.lines().any(|name| name == remote) {
            return Err(not_a_remote());
        }
        let key = format!("remote.{remote}.url");
        let lookup = ["config", "--default", "", "--get", key.as_str()];
        let url = text(at, &lookup, git(at, &lookup)?)?;
        if url.trim_end_matches('\n').is_empty() {
            return Err(not_a_remote());
        }
        let args = ["ls-remote", "--symref", "--refs", remote, reference];
        let out = text(at, &args, git(at, &args)?)?;
        for line in out.lines() {
            let unreadable = || GitError::Unreadable {
                command: super::command_line(at, &args),
                why: format!("{line:?} is not an object ID and a ref"),
            };
            let (left, name) = line.split_once('\t').ok_or_else(unreadable)?;
            if name == reference
                && let Some(target) = left.strip_prefix("ref: ")
            {
                return Err(GitError::Unreadable {
                    command: super::command_line(at, &args),
                    why: format!("{reference} on {remote} is a symbolic ref to {target}"),
                });
            }
        }
        let commits = out
            .lines()
            .filter(|line| !line.starts_with("ref: "))
            .collect::<Vec<_>>()
            .join("\n");
        // Git omits a dangling symbolic ref from every `ls-remote` form, so
        // an empty listing is not proof of absence when the remote is a
        // local repository whose refs can be inspected.
        remote_tip(&commits, reference)
            .map_err(|why| GitError::Unreadable {
                command: super::command_line(at, &args),
                why,
            })?
            .map_or_else(
                || self.direct_ref_hidden_from_listing(remote, reference),
                |oid| Ok(Some(oid)),
            )
    }

    /// When `ls-remote` listed no `reference`, decide whether that absence
    /// is real. A local remote is inspected directly, because git hides a
    /// dangling symbolic ref from the listing. A remote that is not a
    /// local repository cannot show that ref over the wire, so an empty
    /// listing stays a missing ref.
    fn direct_ref_hidden_from_listing(
        &self,
        remote: &str,
        reference: &str,
    ) -> Result<Option<String>, GitError> {
        let at = self.at();
        let args = ["remote", "get-url", remote];
        let url = text(at, &args, git(at, &args)?)?;
        let Some(directory) = local_remote_directory(url.trim(), self.path()).map_err(|why| {
            GitError::Unreadable {
                command: super::command_line(at, &args),
                why,
            }
        })?
        else {
            return Ok(None);
        };
        read_direct_ref_in(&directory, reference)
    }

    /// Whether commit `ancestor` is `descendant` or one of its ancestors
    /// (`merge-base --is-ancestor`). An `ancestor` the object store does
    /// not hold is not an ancestor of anything it holds: `false`.
    ///
    /// # Errors
    ///
    /// [`GitError::InvalidRevision`] when either is not a full object ID;
    /// another [`GitError`] when `descendant` is not a commit or git fails.
    pub fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool, GitError> {
        check_oid(ancestor)?;
        check_oid(descendant)?;
        let at = self.at();
        let held = format!("{ancestor}^{{commit}}");
        match git(at, &["rev-parse", "--verify", "--quiet", &held]) {
            Ok(_) => {}
            Err(GitError::Failed {
                status: Some(1), ..
            }) => return Ok(false),
            Err(other) => return Err(other),
        }
        match git(at, &["merge-base", "--is-ancestor", ancestor, descendant]) {
            Ok(_) => Ok(true),
            Err(GitError::Failed {
                status: Some(1), ..
            }) => Ok(false),
            Err(other) => Err(other),
        }
    }

    /// The entries at the top of `commit`'s tree (`ls-tree -z`), by name.
    fn read_flat_tree(&self, commit: &str) -> Result<BTreeMap<String, Entry>, GitError> {
        let tree = format!("{commit}^{{tree}}");
        let args = ["ls-tree", "-z", tree.as_str()];
        let at = self.at();
        let out = text(at, &args, git(at, &args)?)?;
        let mut entries = BTreeMap::new();
        for record in out.split_terminator('\0') {
            let unreadable = || GitError::Unreadable {
                command: super::command_line(at, &args),
                why: format!("{record:?} is not a tree entry"),
            };
            let (meta, name) = record.split_once('\t').ok_or_else(unreadable)?;
            let fields: Vec<&str> = meta.split(' ').collect();
            let [mode, kind, oid] = fields[..] else {
                return Err(unreadable());
            };
            entries.insert(
                name.to_owned(),
                Entry {
                    mode: mode.to_owned(),
                    kind: kind.to_owned(),
                    oid: oid.to_owned(),
                },
            );
        }
        Ok(entries)
    }

    /// Reads one object ID from a call's output.
    fn oid(&self, args: &[&str], out: Vec<u8>) -> Result<String, GitError> {
        let at = self.at();
        let out = text(at, args, out)?;
        let oid = out.trim_end();
        check_oid(oid).map_err(|_| GitError::Unreadable {
            command: super::command_line(at, args),
            why: format!("{oid:?} is not an object ID"),
        })?;
        Ok(oid.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{check_name, check_oid, check_ref, remote_tip};

    /// git never prints a listing like the bad ones here, so only this
    /// test can reach the two refusals.
    #[test]
    fn a_remote_listing_is_matched_by_exact_name_and_refused_when_malformed() {
        let wanted = "refs/heads/taskalisk/views-state";
        let (tip, other) = ("a".repeat(40), "b".repeat(40));
        assert_eq!(remote_tip("", wanted), Ok(None));
        assert_eq!(
            remote_tip(
                &format!("{other}\trefs/heads/x/{wanted}\n{tip}\t{wanted}\n"),
                wanted
            ),
            Ok(Some(tip.clone())),
            "the line that names the ref exactly, not the one before it"
        );
        assert_eq!(
            remote_tip(&format!("{other}\trefs/heads/x/{wanted}\n"), wanted),
            Ok(None)
        );
        assert_eq!(
            remote_tip(&format!("{}\t{wanted}\n", "c".repeat(64)), wanted),
            Ok(Some("c".repeat(64))),
            "a SHA-256 object ID"
        );
        for oid in ["", "abc123", "HEAD", &"A".repeat(40), &"a".repeat(41)] {
            let refused = remote_tip(&format!("{oid}\t{wanted}\n"), wanted);
            assert!(
                matches!(&refused, Err(why) if why.contains("is not an object ID and a ref")),
                "{oid:?}: {refused:?}"
            );
        }
        let refused = remote_tip(&format!("{tip} {wanted}\n"), wanted);
        assert!(refused.is_err(), "a line with no tab: {refused:?}");
    }

    #[test]
    fn accepts_plain_heads_and_refuses_the_rest() {
        assert!(check_ref("refs/heads/taskalisk/views-state").is_ok());
        assert!(check_ref("refs/taskalisk/views-state-tip").is_ok());
        for bad in [
            "refs/heads/",
            "refs/taskalisk/",
            "refs/taskalisk/a..b",
            "refs/taskalisks/a",
            "refs/heads/a//b",
            "refs/heads/.a",
            "refs/heads/a.lock",
            "refs/heads/a..b",
            "refs/heads/a@{1}",
            "refs/heads/a b",
            "refs/heads/a:b",
            "refs/tags/a",
            "HEAD",
        ] {
            assert!(check_ref(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn names_are_one_component_and_oids_full_hex() {
        assert!(check_name("owner~repo~1~2.json").is_ok());
        assert!(check_name("a\tb").is_err());
        assert!(check_oid(&"a".repeat(40)).is_ok());
        assert!(check_oid(&"0".repeat(64)).is_ok());
        assert!(check_oid(&"A".repeat(40)).is_err());
        assert!(check_oid(&"a".repeat(41)).is_err());
    }
}
