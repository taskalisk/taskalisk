//! The view publication ledger on `refs/heads/taskalisk/views-state`
//! (flyingrobots/taskalisk#378; ADR 0017, sections 3 and 4).
//!
//! Prior-content evidence for a generated view comment lives outside the
//! comment, on a state branch of the consumer repository. The branch holds
//! one flat tree with one JSON log per enrolled target, named
//! `OWNER~REPO~ISSUE~COMMENT_ID.json` (`~` appears in no GitHub owner or
//! repository name). A log is the ordered list of the target's
//! [`LedgerEntry`] records: the initial capture, then each publication
//! intent followed by its receipt.
//!
//! Publication is a write-ahead protocol. [`Ledger::record_intent`] binds
//! the previous and intended body digests on the branch before GitHub is
//! touched; [`Ledger::settle`] records what was observed afterwards, in the
//! same run or, after an interruption, in the next one, and maps the
//! observation to ADR 0017's four outcomes ([`classify`]):
//!
//! | Observed | Outcome |
//! | --- | --- |
//! | the previous digest | the intended change is not visible: a `failed` receipt closes the intent and the previous body stays the verified one ([`Settlement::NotVisible`]) |
//! | the intended digest | settled through observation: a `written-and-verified` receipt ([`Settlement::Settled`]) |
//! | neither | an unexpected mutation: a `mismatch` receipt is kept as evidence and the run is refused as drift ([`LedgerError::Drifted`]) |
//! | cannot observe | the outcome remains unknown: nothing is written, the intent stays open and the run is refused ([`LedgerError::Unverified`]) |
//!
//! An unchanged run commits nothing: an intent whose intended body is the
//! verified one is [`IntentDecision::Unchanged`], and settling with no open
//! intent is [`Settlement::NothingPending`].
//!
//! A `failed` receipt closes the intent with the previous body still
//! verified. If the write it recorded as not visible shows up later, the
//! next intent sees a body that is not the verified one and is refused as
//! drift, although Taskalisk made the write: a late write is treated as an
//! unauthorized change and needs repair. This fails closed, as ADR 0017's
//! Amendment, item 2, records.
//!
//! Within one open [`Ledger`], every read is fast-forward-only: each
//! operation re-reads the branch and refuses
//! ([`LedgerError::NotFastForward`]) when it no longer descends from the
//! commit this ledger last saw. Every commit is a compare-and-swap
//! fast-forward through [`GitRepository::update_ref_fast_forward`], so a
//! writer that moved the branch first is refused
//! ([`LedgerError::Contended`]), never overwritten. A git failure while
//! reading evidence (a symbolic or dangling branch, a branch naming a
//! missing or non-commit object, a missing or irregular log) is
//! `view.unverified`, never an empty ledger. A failure while writing, such
//! as a ref lock another process holds, is [`LedgerError::Git`].
//!
//! # Trust boundary
//!
//! The ledger's content is not authenticated. [`Ledger::open`] refuses a
//! local branch that does not descend from the tip the last ledger commit
//! left, recorded in [`TIP_REF`], or from the remote's
//! ([`LedgerError::Diverged`], flyingrobots/taskalisk#456). [`TIP_REF`] is
//! a local ref that default refspecs neither fetch nor push. Every ledger
//! commit also records the tip it leaves in [`BASELINE_REF`], a branch
//! the publisher pushes so a fresh clone can read it
//! (taskalisk/taskalisk#495). [`Ledger::open`] reads that remote baseline
//! before any write. The remote state branch must descend from it. A
//! missing remote state branch is a first run only when no baseline
//! exists anywhere. An unreadable baseline, including a symbolic one, is
//! `view.unverified`, never a first run. A remote branch rewound to a
//! commit the published baseline does not ancestor is refused even when
//! the local branch descends from that rewound tip. Before automatic
//! publication the views-state ruleset (flyingrobots/taskalisk#455) is
//! still owed. The check cannot see a descendant either: any job with
//! `contents: write` or any collaborator with write access can append a
//! descendant commit that replaces a target's log, erasing a `mismatch`
//! receipt or an open intent, and this module cannot tell. The guarantees
//! here hold only while Taskalisk alone writes the branch. A ruleset that
//! restricts updates to `refs/heads/taskalisk/views-state` is a separate
//! task (flyingrobots/taskalisk#455); the owner's ruling of 2026-12-07 (M2) requires it before automatic publication.
//!
//! This module reads and writes the local state branch, [`TIP_REF`] and
//! [`BASELINE_REF`], and reads the remote's branch tips with
//! `git ls-remote`, which fetches nothing. Fetching and pushing the
//! branches, the comment preflight and the comment writes belong to the
//! publisher (flyingrobots/taskalisk#279) and its workflow.

use core::fmt;

use issue_dag_git::{GitError, GitRepository};
use serde::{Deserialize, Serialize};

use crate::sha256;

/// The state branch that holds the ledger.
pub const STATE_REF: &str = "refs/heads/taskalisk/views-state";

/// The local ref that records the state branch's tip as the last ledger
/// commit left it (flyingrobots/taskalisk#456). It is outside `refs/heads/`,
/// so default refspecs neither fetch nor push it.
pub const TIP_REF: &str = "refs/taskalisk/views-state-tip";

/// The last published views-state tip (taskalisk/taskalisk#495).
///
/// The publisher pushes this branch after the state branch, so a fresh
/// checkout can read it. [`Ledger::open`] reads the remote's copy with
/// `git ls-remote` and never peels a symbolic ref.
pub const BASELINE_REF: &str = "refs/heads/taskalisk/views-baseline";

/// The version of a target's log file.
pub const LOG_VERSION: u64 = 1;

/// A SHA-256 digest, as 64 lower-case hexadecimal digits.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Digest(String);

impl Digest {
    /// The digest of `bytes`, such as an entire comment body.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(sha256::hex(bytes))
    }

    /// The digest as hexadecimal text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Digest {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let hex = text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if hex && text.len() == 64 {
            Ok(Self(text))
        } else {
            Err(format!("{text:?} is not a SHA-256 digest"))
        }
    }
}

impl From<Digest> for String {
    fn from(digest: Digest) -> Self {
        digest.0
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The enrolled comment a log is about: its repository, parent issue,
/// comment ID and expected author (ADR 0017, section 7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawIdentity")]
pub struct CommentIdentity {
    repository: String,
    issue: u64,
    comment_id: u64,
    expected_author: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIdentity {
    repository: String,
    issue: u64,
    comment_id: u64,
    expected_author: String,
}

impl TryFrom<RawIdentity> for CommentIdentity {
    type Error = String;

    fn try_from(raw: RawIdentity) -> Result<Self, String> {
        Self::new(
            &raw.repository,
            raw.issue,
            raw.comment_id,
            &raw.expected_author,
        )
    }
}

/// Whether `name` is a GitHub owner (`owner`) or repository name.
fn is_github_name(name: &str, repository: bool) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric() || b == b'-' || (repository && matches!(b, b'.' | b'_'))
        })
}

impl CommentIdentity {
    /// The identity of comment `comment_id` on issue `issue` of
    /// `repository` (`OWNER/REPO`), written by `expected_author`.
    ///
    /// GitHub owner, repository and login names are case-insensitive, so
    /// all three are kept in lower case, as `issue_dag_core` keeps issue
    /// references: `Owner/Repo` and `owner/repo` are one target.
    ///
    /// # Errors
    ///
    /// A sentence when the repository is not `OWNER/REPO` in GitHub's
    /// characters, the issue or comment ID is zero, or the author is empty
    /// or holds whitespace or a control character.
    pub fn new(
        repository: &str,
        issue: u64,
        comment_id: u64,
        expected_author: &str,
    ) -> Result<Self, String> {
        let valid_repository = repository.split_once('/').is_some_and(|(owner, repo)| {
            is_github_name(owner, false) && is_github_name(repo, true)
        });
        if !valid_repository {
            return Err(format!("{repository:?} is not OWNER/REPO"));
        }
        if issue == 0 || comment_id == 0 {
            return Err("an issue number and a comment ID are positive".to_owned());
        }
        if expected_author.is_empty()
            || expected_author
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(format!("{expected_author:?} is not a login"));
        }
        Ok(Self {
            repository: repository.to_ascii_lowercase(),
            issue,
            comment_id,
            expected_author: expected_author.to_ascii_lowercase(),
        })
    }

    /// The repository, `OWNER/REPO`.
    #[must_use]
    pub fn repository(&self) -> &str {
        &self.repository
    }

    /// The parent issue's number.
    #[must_use]
    pub const fn issue(&self) -> u64 {
        self.issue
    }

    /// The comment's immutable ID.
    #[must_use]
    pub const fn comment_id(&self) -> u64 {
        self.comment_id
    }

    /// The login the comment must be written by.
    #[must_use]
    pub fn expected_author(&self) -> &str {
        &self.expected_author
    }

    /// The name of the target's log file on the state branch.
    #[must_use]
    pub fn file_name(&self) -> String {
        format!(
            "{}~{}~{}.json",
            self.repository.replace('/', "~"),
            self.issue,
            self.comment_id
        )
    }
}

impl fmt::Display for CommentIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}#{} comment {}",
            self.repository, self.issue, self.comment_id
        )
    }
}

/// The renderer version that produced a view (the record's `renderer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RendererIdentity(u64);

impl RendererIdentity {
    /// Renderer version `version`.
    #[must_use]
    pub const fn new(version: u64) -> Self {
        Self(version)
    }
}

/// The planning profile a view was rendered under (the record's `profile`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProfileIdentity(String);

impl ProfileIdentity {
    /// Profile `identity`, such as `taskalisk/cross-repository-pull-requests/1`.
    #[must_use]
    pub fn new(identity: impl Into<String>) -> Self {
        Self(identity.into())
    }
}

/// The run that published, such as its Parley run ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RunIdentity(String);

impl RunIdentity {
    /// Run `identity`.
    #[must_use]
    pub fn new(identity: impl Into<String>) -> Self {
        Self(identity.into())
    }
}

impl fmt::Display for RunIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a receipt records about a publication.
///
/// Only outcomes that change a target's evidence are recorded. A run
/// report's other per-target outcomes (`unchanged`, `refused`,
/// `outcome-unknown`) write nothing: an unchanged run avoids a commit, and
/// an unknown outcome leaves the intent open, which is its record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PublicationOutcome {
    /// The enrolled comment's initial body, captured and verified before
    /// its enrolment is admitted.
    Captured,
    /// The intended body was observed.
    WrittenAndVerified,
    /// The previous body was observed: the intended change is not visible.
    Failed,
    /// Neither the previous nor the intended body was observed.
    Mismatch,
}

/// A publication intent, recorded before the comment is written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationIntent {
    /// The comment to be written.
    pub target: CommentIdentity,
    /// The digest of the entire verified body it replaces.
    pub previous_body_digest: Digest,
    /// The digest of the entire body to be written.
    pub intended_body_digest: Digest,
    /// The view digest of the intended body.
    pub view_digest: Digest,
    /// The renderer of the intended body.
    pub renderer: RendererIdentity,
    /// The profile of the intended body.
    pub profile: ProfileIdentity,
    /// The run that publishes.
    pub run: RunIdentity,
}

/// A publication receipt: an intent and what was observed (ADR 0017,
/// section 3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationReceipt {
    /// The comment.
    pub target: CommentIdentity,
    /// The digest of the entire verified body before the publication.
    pub previous_body_digest: Digest,
    /// The digest of the entire body the publication intended.
    pub intended_body_digest: Digest,
    /// The digest of the entire body observed afterwards.
    pub observed_body_digest: Option<Digest>,
    /// The view digest of the intended body.
    pub view_digest: Digest,
    /// The renderer of the intended body.
    pub renderer: RendererIdentity,
    /// The profile of the intended body.
    pub profile: ProfileIdentity,
    /// The run that published.
    pub run: RunIdentity,
    /// What the receipt records.
    pub outcome: PublicationOutcome,
}

impl PublicationReceipt {
    fn of(intent: &PublicationIntent, observed: &Digest, outcome: PublicationOutcome) -> Self {
        Self {
            target: intent.target.clone(),
            previous_body_digest: intent.previous_body_digest.clone(),
            intended_body_digest: intent.intended_body_digest.clone(),
            observed_body_digest: Some(observed.clone()),
            view_digest: intent.view_digest.clone(),
            renderer: intent.renderer,
            profile: intent.profile.clone(),
            run: intent.run.clone(),
            outcome,
        }
    }

    fn settles(&self, intent: &PublicationIntent) -> bool {
        self.target == intent.target
            && self.previous_body_digest == intent.previous_body_digest
            && self.intended_body_digest == intent.intended_body_digest
            && self.view_digest == intent.view_digest
            && self.renderer == intent.renderer
            && self.profile == intent.profile
            && self.run == intent.run
    }
}

/// One record of a target's log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LedgerEntry {
    /// A publication intent.
    Intent(PublicationIntent),
    /// A publication receipt.
    Receipt(PublicationReceipt),
}

/// What a publication is about: the target and the identities of the view
/// to be published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publication {
    /// The enrolled comment.
    pub target: CommentIdentity,
    /// The view digest of the body to be published.
    pub view_digest: Digest,
    /// The renderer of that body.
    pub renderer: RendererIdentity,
    /// The profile of that body.
    pub profile: ProfileIdentity,
    /// The run that publishes.
    pub run: RunIdentity,
}

/// One target's log file, with the state its entries establish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetLog {
    target: CommentIdentity,
    entries: Vec<LedgerEntry>,
    verified: Digest,
    pending: Option<PublicationIntent>,
    drifted: Option<Digest>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LogFile {
    version: u64,
    target: CommentIdentity,
    entries: Vec<LedgerEntry>,
}

impl TargetLog {
    /// Replays `entries` and refuses any history the protocol cannot
    /// produce, with a sentence saying why.
    fn replay(target: CommentIdentity, entries: Vec<LedgerEntry>) -> Result<Self, String> {
        let mut entries_iter = entries.iter();
        let verified = match entries_iter.next() {
            Some(LedgerEntry::Receipt(capture))
                if capture.outcome == PublicationOutcome::Captured
                    && capture.target == target
                    && capture.intended_body_digest == capture.previous_body_digest
                    && capture.observed_body_digest.as_ref()
                        == Some(&capture.previous_body_digest) =>
            {
                capture.previous_body_digest.clone()
            }
            _ => return Err("the log does not start with a capture".to_owned()),
        };
        let mut log = Self {
            target,
            entries: Vec::new(),
            verified,
            pending: None,
            drifted: None,
        };
        for entry in entries_iter {
            log.apply(entry)?;
        }
        log.entries = entries;
        Ok(log)
    }

    fn apply(&mut self, entry: &LedgerEntry) -> Result<(), String> {
        if self.drifted.is_some() {
            return Err("an entry follows a mismatch".to_owned());
        }
        match entry {
            LedgerEntry::Intent(intent) => {
                if intent.target != self.target
                    || self.pending.is_some()
                    || intent.previous_body_digest != self.verified
                    || intent.intended_body_digest == intent.previous_body_digest
                {
                    return Err("an intent that does not follow the verified body".to_owned());
                }
                self.pending = Some(intent.clone());
            }
            LedgerEntry::Receipt(receipt) => {
                let intent = self
                    .pending
                    .take()
                    .filter(|intent| receipt.settles(intent))
                    .ok_or("a receipt that settles no open intent")?;
                let observed = receipt.observed_body_digest.as_ref();
                match receipt.outcome {
                    PublicationOutcome::WrittenAndVerified
                        if observed == Some(&intent.intended_body_digest) =>
                    {
                        self.verified = intent.intended_body_digest;
                    }
                    PublicationOutcome::Failed
                        if observed == Some(&intent.previous_body_digest) => {}
                    PublicationOutcome::Mismatch => match observed {
                        Some(seen)
                            if *seen != intent.previous_body_digest
                                && *seen != intent.intended_body_digest =>
                        {
                            self.drifted = Some(seen.clone());
                        }
                        _ => return Err("a mismatch that observed no other body".to_owned()),
                    },
                    _ => return Err("a receipt whose outcome does not match".to_owned()),
                }
            }
        }
        Ok(())
    }

    /// Appends `entry`, refusing one the protocol cannot produce.
    fn push(&mut self, entry: LedgerEntry) -> Result<(), LedgerError> {
        self.apply(&entry)
            .map_err(|why| unverified(&self.target, &why))?;
        self.entries.push(entry);
        Ok(())
    }

    fn file(&self) -> Result<Vec<u8>, LedgerError> {
        let file = LogFile {
            version: LOG_VERSION,
            target: self.target.clone(),
            entries: self.entries.clone(),
        };
        let mut bytes = serde_json::to_vec_pretty(&file)
            .map_err(|error| unverified(&self.target, &error.to_string()))?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// The target.
    #[must_use]
    pub const fn target(&self) -> &CommentIdentity {
        &self.target
    }

    /// The entries, oldest first.
    #[must_use]
    pub fn entries(&self) -> &[LedgerEntry] {
        &self.entries
    }

    /// The digest of the last verified body.
    #[must_use]
    pub const fn verified(&self) -> Option<&Digest> {
        Some(&self.verified)
    }

    /// The open intent, when a publication has not been settled.
    #[must_use]
    pub const fn pending(&self) -> Option<&PublicationIntent> {
        self.pending.as_ref()
    }

    /// The unexpected body a `mismatch` receipt observed, when the target
    /// has drifted.
    #[must_use]
    pub const fn drifted(&self) -> Option<&Digest> {
        self.drifted.as_ref()
    }
}

/// What an observed body digest is, against an intent's (ADR 0017,
/// section 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation {
    /// The previous body: the intended change is not presently visible.
    Previous,
    /// The intended body: the change is present.
    Intended,
    /// Neither: an unexpected mutation.
    Neither,
    /// The comment could not be observed: the outcome remains unknown.
    CannotObserve,
}

/// Classifies `observed` against an intent's `previous` and `intended`
/// digests.
#[must_use]
pub fn classify(previous: &Digest, intended: &Digest, observed: Option<&Digest>) -> Observation {
    match observed {
        None => Observation::CannotObserve,
        Some(seen) if seen == intended => Observation::Intended,
        Some(seen) if seen == previous => Observation::Previous,
        Some(_) => Observation::Neither,
    }
}

/// What [`Ledger::record_intent`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentDecision {
    /// The intent is on the state branch; the comment may be written.
    Recorded,
    /// The intended body is the verified one: nothing to write, and
    /// nothing was committed.
    Unchanged,
}

/// What [`Ledger::settle`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settlement {
    /// No intent was open; nothing was committed.
    NothingPending,
    /// The previous body was observed: a `failed` receipt closed the
    /// intent, and the previous body stays the verified one.
    NotVisible,
    /// The intended body was observed: a `written-and-verified` receipt
    /// made it the verified one.
    Settled,
}

/// Why the ledger refused an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LedgerError {
    /// Required evidence is missing or unreadable, an interrupted
    /// publication is unresolved, or the comment cannot be observed.
    Unverified {
        /// The target, or the state branch.
        subject: String,
        /// Why.
        why: String,
    },
    /// The observed body is not the verified one, or a mismatch was
    /// recorded: the comment changed outside an authorized publication.
    Drifted {
        /// The target.
        subject: String,
        /// The digest of the last verified body.
        verified: Digest,
        /// The digest observed.
        observed: Digest,
    },
    /// The target, or another target with the same comment ID, already has
    /// evidence: capturing again could adopt a drifted comment as the
    /// baseline or bind one comment to two targets.
    Recapture {
        /// The target.
        subject: String,
    },
    /// The state branch no longer descends from the commit this ledger
    /// last read: its history was rewritten or it was deleted. Not
    /// retryable: the evidence this run read can no longer be trusted, so
    /// the run stops and the branch is investigated.
    NotFastForward {
        /// The commit last read.
        from: String,
        /// The branch's commit now, `None` when it is gone or could not be
        /// read.
        to: Option<String>,
    },
    /// Another writer moved the state branch between this ledger's read
    /// and its update; nothing was written. Retryable: calling the
    /// operation again re-reads the branch (refused if that is not a
    /// fast-forward) and checks the target's evidence again before any
    /// commit. A run that stops here instead reports `view.unverified`
    /// ([`LedgerError::finding`]).
    Contended {
        /// The commit the update expected, `None` for a create.
        expected: Option<String>,
    },
    /// The local state branch does not descend from a commit it must
    /// before a new ledger opens: the tip an earlier run left
    /// ([`TIP_REF`]), or the remote's. Nothing was written. A missing
    /// local branch descends from nothing, and a missing remote branch is
    /// consistent only when neither a local branch nor a recorded tip
    /// exists, so neither is read as agreement.
    Diverged {
        /// What the branch was checked against.
        against: Baseline,
        /// The local branch's commit, `None` when it is missing.
        local: Option<String>,
    },
    /// git failed.
    Git(GitError),
}

/// What a new [`Ledger`] checks the local state branch against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Baseline {
    /// The tip the last ledger commit left, recorded in [`TIP_REF`].
    EarlierRun(String),
    /// The state branch on a remote.
    Remote {
        /// The remote's name.
        remote: String,
        /// Its state branch's commit, `None` when it has none.
        tip: Option<String>,
    },
    /// The last published views-state tip on the remote baseline branch
    /// (taskalisk/taskalisk#495).
    Published {
        /// The remote's name.
        remote: String,
        /// The baseline commit, `None` when the remote has no baseline.
        tip: Option<String>,
        /// The remote state branch's commit, `None` when it has none.
        state: Option<String>,
    },
}

impl LedgerError {
    /// The `docs/views.md` finding this refusal is, when it is one:
    /// `view.drifted`, or `view.unverified` for missing, unreadable or
    /// unresolved evidence and for a branch that moved other than by this
    /// ledger's own fast-forward. [`LedgerError::Contended`] is
    /// `view.unverified` only for a run that stops on it: a run may instead
    /// retry the operation, and a retry that succeeds leaves no finding. A
    /// recapture and a git failure while writing are the caller's own
    /// errors.
    #[must_use]
    pub const fn finding(&self) -> Option<&'static str> {
        match self {
            Self::Unverified { .. }
            | Self::NotFastForward { .. }
            | Self::Contended { .. }
            | Self::Diverged { .. } => Some("view.unverified"),
            Self::Drifted { .. } => Some("view.drifted"),
            Self::Recapture { .. } | Self::Git(_) => None,
        }
    }
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unverified { subject, why } => write!(f, "{subject} is unverified: {why}"),
            Self::Drifted {
                subject,
                verified,
                observed,
            } => write!(
                f,
                "{subject} has drifted: the verified body is {verified}, the observed body is {observed}"
            ),
            Self::Recapture { subject } => {
                write!(f, "{subject} already has evidence on {STATE_REF}")
            }
            Self::NotFastForward { from, to: Some(to) } => write!(
                f,
                "{STATE_REF} moved from {from} to {to}, which is not a fast-forward"
            ),
            Self::NotFastForward { from, to: None } => {
                write!(f, "{STATE_REF} was at {from} and is gone")
            }
            Self::Contended { .. } => {
                write!(
                    f,
                    "another writer moved {STATE_REF} first; nothing was written"
                )
            }
            Self::Diverged { against, local } => {
                let local = local.as_deref().unwrap_or("missing");
                match against {
                    Baseline::EarlierRun(expected) => write!(
                        f,
                        "{STATE_REF} ({local}) does not descend from {expected}, the tip an \
                         earlier run left in {TIP_REF}; restore the branch, or, after a \
                         deliberate repair, record the repaired tip with \
                         `git update-ref {TIP_REF} <commit>`"
                    ),
                    Baseline::Remote {
                        remote,
                        tip: Some(expected),
                    } => write!(
                        f,
                        "{STATE_REF} ({local}) does not descend from {expected}, its tip on \
                         {remote}; fetch it and fast-forward the local branch"
                    ),
                    Baseline::Remote { remote, tip: None } => write!(
                        f,
                        "{remote} has no {STATE_REF}, but the local branch ({local}) or an \
                         earlier run's tip in {TIP_REF} exists; push the branch to {remote} \
                         or restore it there"
                    ),
                    Baseline::Published {
                        remote,
                        tip: Some(baseline),
                        state: None,
                    } => write!(
                        f,
                        "{remote} has no {STATE_REF}, but a published baseline {baseline} \
                         exists on {BASELINE_REF}; restore {STATE_REF} from that baseline, \
                         or, after a deliberate repair, re-initialise the baseline"
                    ),
                    Baseline::Published {
                        remote,
                        tip: Some(baseline),
                        state: Some(state),
                    } => write!(
                        f,
                        "{remote}'s {STATE_REF} ({state}) does not descend from {baseline}, \
                         the last published tip on {BASELINE_REF}; restore the branch from \
                         that baseline, or, after a deliberate repair, re-initialise the \
                         baseline"
                    ),
                    Baseline::Published {
                        remote, tip: None, ..
                    } => write!(
                        f,
                        "{remote} has no {BASELINE_REF}, but a views-state ledger already \
                         exists; a first publication has no baseline anywhere. Re-initialise \
                         the baseline after verifying {STATE_REF}"
                    ),
                }
            }
            Self::Git(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for LedgerError {}

impl From<GitError> for LedgerError {
    /// An answer git gave in a shape the ledger cannot read (a symbolic or
    /// non-commit state ref, a log that is not a regular file) is
    /// unreadable evidence, `view.unverified`; any other failure is git's.
    fn from(error: GitError) -> Self {
        match error {
            GitError::Unreadable { .. } => Self::Unverified {
                subject: STATE_REF.to_owned(),
                why: error.to_string(),
            },
            other => Self::Git(other),
        }
    }
}

/// Maps any git failure while reading the ledger's evidence (a symbolic or
/// dangling state ref, a ref to a missing or non-commit object, a missing
/// or irregular log, git that cannot run) to `view.unverified`: evidence
/// that cannot be read is never verified.
fn evidence<T>(read: Result<T, GitError>) -> Result<T, LedgerError> {
    read.map_err(|error| LedgerError::Unverified {
        subject: STATE_REF.to_owned(),
        why: error.to_string(),
    })
}

fn unverified(subject: impl fmt::Display, why: &str) -> LedgerError {
    LedgerError::Unverified {
        subject: subject.to_string(),
        why: why.to_owned(),
    }
}

/// The publication ledger of one repository's state branch.
pub struct Ledger<'a> {
    repo: &'a GitRepository,
    tip: Option<String>,
    /// A test seam: runs after a commit is built and before the branch is
    /// updated, so a unit test can move the branch in between.
    #[cfg(test)]
    before_update: Option<Box<dyn FnMut()>>,
    /// A test seam: runs in [`record_tip`](Self::record_tip) after
    /// [`TIP_REF`] is read and before it is updated, so a unit test can
    /// move the recorded tip in between.
    #[cfg(test)]
    before_tip_update: Option<Box<dyn Fn()>>,
}

impl<'a> Ledger<'a> {
    /// Opens the ledger of `repo` after checking its local state branch
    /// (flyingrobots/taskalisk#456) and the durable published baseline
    /// (taskalisk/taskalisk#495). The branch must descend from the tip
    /// the last ledger commit left, recorded in [`TIP_REF`], and from the
    /// state branch on `remote`, the name of a remote the configuration
    /// gives a URL, read with
    /// `git ls-remote`, which fetches nothing and moves no ref. A remote
    /// commit the local object store does not hold is one the local branch
    /// does not descend from.
    ///
    /// [`Ledger::open`] also reads the remote's [`BASELINE_REF`] before
    /// any write. When that baseline exists, the remote state branch must
    /// exist and descend from it, so a rewound, rewritten or deleted
    /// remote is refused even from a fresh clone. A missing remote
    /// baseline is a first run only when neither the local branch, a
    /// recorded tip, nor the remote state branch exists. An unreadable
    /// baseline, including a symbolic one, is never read as absent.
    ///
    /// With no earlier run recorded, the remote state branch and the
    /// baseline are checked. A missing remote branch opens only when
    /// neither the local branch nor a recorded tip exists and no baseline
    /// exists, which it reads as the first run; otherwise a missing
    /// remote branch is refused, never read as agreement. A missing local
    /// branch descends from nothing, so it opens only when the remote has
    /// no branch, no tip is recorded, and no baseline exists.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Diverged`] when the branch does not descend from the
    /// recorded tip, or does not descend from the remote's tip, or the
    /// remote has no branch while a local branch or a recorded tip
    /// exists, or the remote state branch was rewound, rewritten or
    /// deleted since the published baseline; [`LedgerError::Unverified`]
    /// when the branch, [`TIP_REF`] or the remote baseline cannot be read
    /// as a commit, `remote` is not a name
    /// [`GitRepository::read_remote_ref`] accepts,
    /// or the remote cannot be read.
    pub fn open(repo: &'a GitRepository, remote: &str) -> Result<Self, LedgerError> {
        let ledger = Self::open_unchecked(repo)?;
        ledger.check_baselines(remote)?;
        Ok(ledger)
    }

    /// Refuses a local branch that does not descend from the recorded tip
    /// or the remote's, and a remote branch that does not descend from
    /// the published baseline, as [`open`](Self::open) describes.
    fn check_baselines(&self, remote: &str) -> Result<(), LedgerError> {
        let local = self.tip.as_deref();
        let recorded = evidence(self.repo.read_ref(TIP_REF))?;
        let remote_tip = evidence(self.repo.read_remote_ref(remote, STATE_REF))?;
        let published = evidence(self.repo.read_remote_direct_ref(remote, BASELINE_REF))?;
        // A missing local branch descends from nothing.
        let descends = |from: &str| {
            local.map_or(Ok(false), |local| {
                evidence(self.repo.is_ancestor(from, local))
            })
        };
        let diverged = |against: Baseline| LedgerError::Diverged {
            against,
            local: local.map(str::to_owned),
        };
        if let Some(recorded) = &recorded
            && !descends(recorded)?
        {
            return Err(diverged(Baseline::EarlierRun(recorded.clone())));
        }
        let consistent = match &remote_tip {
            Some(tip) => descends(tip)?,
            None => local.is_none() && recorded.is_none(),
        };
        if !consistent {
            return Err(diverged(Baseline::Remote {
                remote: remote.to_owned(),
                tip: remote_tip,
            }));
        }
        match &published {
            None if remote_tip.is_none() && local.is_none() && recorded.is_none() => Ok(()),
            None => Err(diverged(Baseline::Published {
                remote: remote.to_owned(),
                tip: None,
                state: remote_tip,
            })),
            Some(baseline) => {
                let descends_from_baseline = match &remote_tip {
                    Some(tip) => evidence(self.repo.is_ancestor(baseline, tip))?,
                    None => false,
                };
                if descends_from_baseline {
                    Ok(())
                } else {
                    Err(diverged(Baseline::Published {
                        remote: remote.to_owned(),
                        tip: Some(baseline.clone()),
                        state: remote_tip,
                    }))
                }
            }
        }
    }

    /// Records `commit`, the tip this ledger just left, in [`TIP_REF`],
    /// as a fast-forward of the tip recorded there. A recorded tip that
    /// already descends from `commit`, left by a later commit of another
    /// ledger, is kept. The commit is on the branch whatever this returns:
    /// an error here is [`LedgerError::Git`], never a refusal of the
    /// commit, and a tip left unrecorded only makes the next check weaker,
    /// never wrong.
    fn record_tip(&self, commit: &str) -> Result<(), LedgerError> {
        let mut attempts = 3;
        loop {
            let recorded = self.repo.read_ref(TIP_REF).map_err(LedgerError::Git)?;
            if let Some(recorded) = &recorded
                && self
                    .repo
                    .is_ancestor(commit, recorded)
                    .map_err(LedgerError::Git)?
            {
                return Ok(());
            }
            #[cfg(test)]
            if let Some(seam) = self.before_tip_update.as_ref() {
                seam();
            }
            attempts -= 1;
            match self
                .repo
                .update_ref_fast_forward(TIP_REF, commit, recorded.as_deref())
            {
                Err(GitError::RefMoved { .. }) if attempts > 0 => {}
                other => return other.map_err(LedgerError::Git),
            }
        }
    }

    /// Records `commit`, the tip this ledger just left, in
    /// [`BASELINE_REF`], as a fast-forward of the baseline recorded
    /// there. The publisher pushes this branch after the state branch.
    /// A recorded baseline that already descends from `commit` is kept.
    fn record_baseline(&self, commit: &str) -> Result<(), LedgerError> {
        let mut attempts = 3;
        loop {
            let recorded = self.repo.read_ref(BASELINE_REF).map_err(LedgerError::Git)?;
            if let Some(recorded) = &recorded
                && self
                    .repo
                    .is_ancestor(commit, recorded)
                    .map_err(LedgerError::Git)?
            {
                return Ok(());
            }
            attempts -= 1;
            match self
                .repo
                .update_ref_fast_forward(BASELINE_REF, commit, recorded.as_deref())
            {
                Err(GitError::RefMoved { .. }) if attempts > 0 => {}
                other => return other.map_err(LedgerError::Git),
            }
        }
    }

    /// Opens the ledger of `repo` and reads where its state branch is,
    /// without [`open`](Self::open)'s check against an earlier run and the
    /// remote. A missing branch opens: [`capture`](Self::capture) creates
    /// it, and every other operation refuses it as `view.unverified`. No
    /// views command opens a ledger yet; one that does must open through
    /// [`open`](Self::open). This is for a
    /// caller that has checked the branch itself, and for tests of the
    /// ledger's own protocol.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Unverified`] when the branch cannot be read as a
    /// commit: it is symbolic (dangling or not), names a missing or
    /// non-commit object, or git fails reading it.
    pub fn open_unchecked(repo: &'a GitRepository) -> Result<Self, LedgerError> {
        Ok(Self {
            repo,
            tip: evidence(repo.read_ref(STATE_REF))?,
            #[cfg(test)]
            before_update: None,
            #[cfg(test)]
            before_tip_update: None,
        })
    }

    /// The state branch's commit as this ledger last read or wrote it.
    #[must_use]
    pub fn tip(&self) -> Option<&str> {
        self.tip.as_deref()
    }

    /// Re-reads the state branch, accepting only a fast-forward from the
    /// commit last read.
    fn refresh(&mut self) -> Result<(), LedgerError> {
        let current = evidence(self.repo.read_ref(STATE_REF))?;
        if let Some(from) = &self.tip {
            let forward = match &current {
                None => false,
                Some(to) if to == from => true,
                Some(to) => evidence(self.repo.read_ahead_behind(to, from))?.behind == 0,
            };
            if !forward {
                return Err(LedgerError::NotFastForward {
                    from: from.clone(),
                    to: current,
                });
            }
        }
        self.tip = current;
        Ok(())
    }

    /// The target's log at the commit last read, `None` when the branch or
    /// the target's file is missing.
    fn read(&self, target: &CommentIdentity) -> Result<Option<TargetLog>, LedgerError> {
        let log = self.read_named(target)?;
        if log.as_ref().is_some_and(|log| log.target != *target) {
            return Err(unverified(
                target,
                "its receipt log is corrupt: it names another target",
            ));
        }
        Ok(log)
    }

    /// The log in `target`'s file, decoded and replayed, whatever target
    /// it names, provided that target's file is this file.
    fn read_named(&self, target: &CommentIdentity) -> Result<Option<TargetLog>, LedgerError> {
        let Some(tip) = &self.tip else {
            return Ok(None);
        };
        let Some(bytes) = evidence(self.repo.read_file_at(tip, &target.file_name()))? else {
            return Ok(None);
        };
        let corrupt =
            |why: String| unverified(target, &format!("its receipt log is corrupt: {why}"));
        let file: LogFile =
            serde_json::from_slice(&bytes).map_err(|error| corrupt(error.to_string()))?;
        if file.version != LOG_VERSION {
            return Err(corrupt(format!(
                "version {} is not {LOG_VERSION}",
                file.version
            )));
        }
        if file.target.file_name() != target.file_name() {
            return Err(corrupt("it names another target".to_owned()));
        }
        TargetLog::replay(file.target, file.entries)
            .map(Some)
            .map_err(corrupt)
    }

    /// Whether any target's log on the branch names comment `comment_id`.
    /// A GitHub comment ID is unique across GitHub, so it identifies one
    /// target: the same comment under another issue, repository or author
    /// is a rebinding, never a new target.
    fn comment_has_evidence(&self, comment_id: u64) -> Result<bool, LedgerError> {
        let Some(tip) = &self.tip else {
            return Ok(false);
        };
        let suffix = format!("~{comment_id}.json");
        Ok(evidence(self.repo.read_file_names_at(tip))?
            .iter()
            .any(|name| name.ends_with(&suffix)))
    }

    /// The target's log, which must exist.
    fn require(&mut self, target: &CommentIdentity) -> Result<TargetLog, LedgerError> {
        self.refresh()?;
        if self.tip.is_none() {
            return Err(unverified(target, &format!("{STATE_REF} does not exist")));
        }
        self.read(target)?
            .ok_or_else(|| unverified(target, "the ledger holds no evidence for it"))
    }

    /// Commits `log` as a fast-forward of the commit last read.
    fn commit(&mut self, log: &TargetLog, message: &str) -> Result<(), LedgerError> {
        let file = log.file()?;
        let name = log.target.file_name();
        let parent = self.tip.as_deref();
        let commit =
            self.repo
                .commit_files(parent, &[(name.as_str(), file.as_slice())], message)?;
        #[cfg(test)]
        if let Some(seam) = self.before_update.as_mut() {
            seam();
        }
        match self
            .repo
            .update_ref_fast_forward(STATE_REF, &commit, parent)
        {
            Ok(()) => {
                self.tip = Some(commit.clone());
                self.record_tip(&commit)?;
                self.record_baseline(&commit)
            }
            Err(GitError::RefMoved { expected, .. }) => Err(LedgerError::Contended { expected }),
            Err(GitError::NotFastForward { old, .. }) => Err(LedgerError::NotFastForward {
                from: old,
                to: self.repo.read_ref(STATE_REF).ok().flatten(),
            }),
            Err(other) => Err(other.into()),
        }
    }

    /// The target's log.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Unverified`] when the branch or the target's evidence
    /// is missing, unreadable or corrupt; [`LedgerError::NotFastForward`]
    /// when the branch is no longer a fast-forward of the last read.
    pub fn log(&mut self, target: &CommentIdentity) -> Result<TargetLog, LedgerError> {
        self.require(target)
    }

    /// Captures an enrolled comment's initial body (`observed`, the digest
    /// of the entire body) as its first verified evidence, creating the
    /// state branch when it does not exist.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Unverified`] when the target's file holds a log that
    /// cannot be read, decoded or replayed (checked first);
    /// [`LedgerError::Recapture`] when that file holds a valid log, for any
    /// author, or another target's file names the same comment ID; a
    /// branch error, or [`LedgerError::Git`] for a failed write, otherwise.
    /// Nothing is written after an error, except that a
    /// [`LedgerError::Git`] can come after the commit landed, while
    /// recording its tip in [`TIP_REF`]: the branch has then already
    /// moved, so the caller re-reads the ledger rather than assume nothing
    /// was written.
    pub fn capture(
        &mut self,
        publication: &Publication,
        observed: &Digest,
    ) -> Result<(), LedgerError> {
        self.refresh()?;
        let target = &publication.target;
        // The target's own file first, so a corrupt log is unverified; a
        // valid one, even for another author, is a recapture.
        if self.read_named(target)?.is_some() || self.comment_has_evidence(target.comment_id())? {
            return Err(LedgerError::Recapture {
                subject: target.to_string(),
            });
        }
        let receipt = PublicationReceipt {
            target: target.clone(),
            previous_body_digest: observed.clone(),
            intended_body_digest: observed.clone(),
            observed_body_digest: Some(observed.clone()),
            view_digest: publication.view_digest.clone(),
            renderer: publication.renderer,
            profile: publication.profile.clone(),
            run: publication.run.clone(),
            outcome: PublicationOutcome::Captured,
        };
        let log = TargetLog::replay(target.clone(), vec![LedgerEntry::Receipt(receipt)])
            .map_err(|why| unverified(target, &why))?;
        self.commit(
            &log,
            &format!("views: capture {target} ({})", publication.run),
        )
    }

    /// Records the intent to replace the target's body with `intended`
    /// before the comment is written. `observed` is the digest of the
    /// entire body read now, `None` when it could not be read.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Unverified`] when evidence is missing or corrupt, an
    /// earlier intent is open (settle it first), or the body could not be
    /// observed; [`LedgerError::Drifted`] when the observed body is not the
    /// verified one or a mismatch was recorded; a branch or git error
    /// otherwise. Nothing is written after an error, except that a
    /// [`LedgerError::Git`] can come after the commit landed, while
    /// recording its tip in [`TIP_REF`]: the branch has then already
    /// moved, so the caller re-reads the ledger rather than assume nothing
    /// was written.
    pub fn record_intent(
        &mut self,
        publication: &Publication,
        observed: Option<&Digest>,
        intended: &Digest,
    ) -> Result<IntentDecision, LedgerError> {
        let target = &publication.target;
        let mut log = self.require(target)?;
        if let Some(seen) = log.drifted() {
            return Err(LedgerError::Drifted {
                subject: target.to_string(),
                verified: log.verified.clone(),
                observed: seen.clone(),
            });
        }
        if log.pending.is_some() {
            return Err(unverified(
                target,
                "an interrupted publication is unresolved; settle it first",
            ));
        }
        let Some(observed) = observed else {
            return Err(unverified(target, "its comment could not be observed"));
        };
        if *observed != log.verified {
            return Err(LedgerError::Drifted {
                subject: target.to_string(),
                verified: log.verified.clone(),
                observed: observed.clone(),
            });
        }
        if *intended == log.verified {
            return Ok(IntentDecision::Unchanged);
        }
        log.push(LedgerEntry::Intent(PublicationIntent {
            target: target.clone(),
            previous_body_digest: log.verified.clone(),
            intended_body_digest: intended.clone(),
            view_digest: publication.view_digest.clone(),
            renderer: publication.renderer,
            profile: publication.profile.clone(),
            run: publication.run.clone(),
        }))?;
        self.commit(
            &log,
            &format!("views: intent {target} ({})", publication.run),
        )?;
        Ok(IntentDecision::Recorded)
    }

    /// Settles the target's open intent from `observed`, the digest of the
    /// entire body read back (`None` when it could not be read): after a
    /// write in the same run, or as the next run's reconciliation of an
    /// interrupted one. See the module's table for the four outcomes.
    ///
    /// With no open intent it returns [`Settlement::NothingPending`]
    /// before comparing `observed` with anything: it does not detect drift.
    /// The drift comparison against the verified body belongs to
    /// [`record_intent`](Self::record_intent), which every publication
    /// passes first.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Drifted`] when neither digest was observed (after
    /// recording the mismatch) or a mismatch was already recorded;
    /// [`LedgerError::Unverified`] when evidence is missing or corrupt or
    /// the body could not be observed (nothing is written; the intent stays
    /// open); a branch or git error otherwise. A [`LedgerError::Git`] can
    /// come after the settlement's commit landed, while recording its tip
    /// in [`TIP_REF`]: the branch has then already moved, so the caller
    /// re-reads the ledger rather than assume the intent is still open.
    pub fn settle(
        &mut self,
        target: &CommentIdentity,
        observed: Option<&Digest>,
    ) -> Result<Settlement, LedgerError> {
        let mut log = self.require(target)?;
        if let Some(seen) = log.drifted() {
            return Err(LedgerError::Drifted {
                subject: target.to_string(),
                verified: log.verified.clone(),
                observed: seen.clone(),
            });
        }
        let Some(intent) = log.pending.clone() else {
            return Ok(Settlement::NothingPending);
        };
        let previous = &intent.previous_body_digest;
        let intended = &intent.intended_body_digest;
        let (outcome, settlement) = match (classify(previous, intended, observed), observed) {
            (Observation::Previous, Some(seen)) => (
                PublicationReceipt::of(&intent, seen, PublicationOutcome::Failed),
                Ok(Settlement::NotVisible),
            ),
            (Observation::Intended, Some(seen)) => (
                PublicationReceipt::of(&intent, seen, PublicationOutcome::WrittenAndVerified),
                Ok(Settlement::Settled),
            ),
            (Observation::Neither, Some(seen)) => (
                PublicationReceipt::of(&intent, seen, PublicationOutcome::Mismatch),
                Err(LedgerError::Drifted {
                    subject: target.to_string(),
                    verified: previous.clone(),
                    observed: seen.clone(),
                }),
            ),
            _ => {
                return Err(unverified(
                    target,
                    "its comment could not be observed; the publication's outcome remains unknown",
                ));
            }
        };
        let word = match outcome.outcome {
            PublicationOutcome::Captured => "capture",
            PublicationOutcome::WrittenAndVerified => "settle",
            PublicationOutcome::Failed => "not visible",
            PublicationOutcome::Mismatch => "mismatch",
        };
        let message = format!("views: {word} {target} ({})", intent.run);
        log.push(LedgerEntry::Receipt(outcome))?;
        self.commit(&log, &message)?;
        settlement
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use issue_dag_git::GitRepository;

    use super::{
        CommentIdentity, Digest, IntentDecision, Ledger, LedgerError, ProfileIdentity, Publication,
        RendererIdentity, RunIdentity, STATE_REF, TIP_REF,
    };

    /// A scratch directory that is removed when the test ends.
    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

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
        assert!(output.status.success(), "git {args:?} failed");
        String::from_utf8(output.stdout)
            .expect("utf-8")
            .trim()
            .to_owned()
    }

    fn publication(run: &str) -> Publication {
        Publication {
            target: CommentIdentity::new("owner/repo", 146, 1, "github-actions[bot]")
                .expect("target"),
            view_digest: Digest::of(b"view"),
            renderer: RendererIdentity::new(1),
            profile: ProfileIdentity::new("profile"),
            run: RunIdentity::new(run),
        }
    }

    /// Another writer fast-forwards the branch between this ledger's read
    /// and its update: the update is refused as `Contended`, nothing is
    /// overwritten, and a retry re-reads the branch and succeeds.
    #[test]
    fn a_writer_that_moves_the_branch_first_makes_the_update_contended() {
        let base = std::env::temp_dir().join(format!(
            "taskalisk-views-ledger-unit-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("scratch");
        let scratch = Scratch(base.canonicalize().expect("canonical"));
        let repo = scratch.0.clone();
        git(&repo, &["init", "-q"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "first"]);
        let opened = GitRepository::open(&repo).expect("open");
        let (previous, intended) = (Digest::of(b"previous"), Digest::of(b"intended"));

        let mut ledger = Ledger::open_unchecked(&opened).expect("open");
        ledger
            .capture(&publication("run-0"), &previous)
            .expect("capture");
        let theirs_dir = repo.clone();
        ledger.before_update = Some(Box::new(move || {
            let tip = git(&theirs_dir, &["rev-parse", STATE_REF]);
            let tree = git(&theirs_dir, &["rev-parse", &format!("{tip}^{{tree}}")]);
            let theirs = git(
                &theirs_dir,
                &["commit-tree", &tree, "-p", &tip, "-m", "theirs"],
            );
            git(&theirs_dir, &["update-ref", STATE_REF, &theirs, &tip]);
        }));
        let refused = ledger.record_intent(&publication("run-1"), Some(&previous), &intended);
        assert!(
            matches!(&refused, Err(LedgerError::Contended { .. })),
            "{refused:?}"
        );
        assert_eq!(refused.unwrap_err().finding(), Some("view.unverified"));
        assert_eq!(
            git(&repo, &["log", "-1", "--format=%s", STATE_REF]),
            "theirs",
            "their commit is never overwritten"
        );

        ledger.before_update = None;
        assert_eq!(
            ledger
                .record_intent(&publication("run-1"), Some(&previous), &intended)
                .expect("the retry"),
            IntentDecision::Recorded
        );
        assert_eq!(
            git(
                &repo,
                &["log", "-1", "--format=%s", &format!("{STATE_REF}^")]
            ),
            "theirs",
            "the retry builds on their commit"
        );
    }

    /// A fresh repository with one commit on `main`, in a scratch
    /// directory named for `name` and this process.
    fn scratch_repo(name: &str) -> Scratch {
        let base = std::env::temp_dir().join(format!(
            "taskalisk-views-ledger-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("scratch");
        let scratch = Scratch(base.canonicalize().expect("canonical"));
        git(&scratch.0, &["init", "-q"]);
        git(
            &scratch.0,
            &["commit", "-q", "--allow-empty", "-m", "first"],
        );
        scratch
    }

    /// A commit with `parent`'s tree whose only parent is `parent`.
    fn child_of(repo: &Path, parent: &str, message: &str) -> String {
        let tree = git(repo, &["rev-parse", &format!("{parent}^{{tree}}")]);
        git(repo, &["commit-tree", &tree, "-p", parent, "-m", message])
    }

    /// Another ledger's later commit recorded a tip that descends from the
    /// one this ledger is recording: the later tip is kept, and recording
    /// the earlier one is not an error.
    #[test]
    fn a_later_recorded_tip_is_kept() {
        let scratch = scratch_repo("later-tip");
        let repo = scratch.0.clone();
        let opened = GitRepository::open(&repo).expect("open");
        let mut ledger = Ledger::open_unchecked(&opened).expect("open");
        ledger
            .capture(&publication("run-0"), &Digest::of(b"previous"))
            .expect("capture");
        let ours = git(&repo, &["rev-parse", STATE_REF]);
        assert_eq!(git(&repo, &["rev-parse", TIP_REF]), ours);
        let later = child_of(&repo, &ours, "later");
        git(&repo, &["update-ref", TIP_REF, &later, &ours]);

        ledger
            .record_tip(&ours)
            .expect("an earlier tip is not an error");
        assert_eq!(
            git(&repo, &["rev-parse", TIP_REF]),
            later,
            "the later recorded tip is kept"
        );
    }

    /// The recorded tip moves between this ledger's read and its update:
    /// the update is retried against the tip now recorded, and the new tip
    /// is recorded.
    #[test]
    fn a_recorded_tip_that_moves_during_the_update_is_retried() {
        use std::cell::Cell;
        use std::rc::Rc;

        let scratch = scratch_repo("moved-tip");
        let repo = scratch.0.clone();
        let opened = GitRepository::open(&repo).expect("open");
        let mut ledger = Ledger::open_unchecked(&opened).expect("open");
        ledger
            .capture(&publication("run-0"), &Digest::of(b"previous"))
            .expect("capture");
        let recorded = git(&repo, &["rev-parse", STATE_REF]);
        let theirs = child_of(&repo, &recorded, "theirs");
        let ours = child_of(&repo, &theirs, "ours");
        let moves = Rc::new(Cell::new(0_u32));
        let (seam_repo, seam_moves, seam_from, seam_to) =
            (repo.clone(), Rc::clone(&moves), recorded, theirs);
        ledger.before_tip_update = Some(Box::new(move || {
            if seam_moves.get() == 0 {
                git(&seam_repo, &["update-ref", TIP_REF, &seam_to, &seam_from]);
            }
            seam_moves.set(seam_moves.get() + 1);
        }));

        ledger.record_tip(&ours).expect("the retry records the tip");
        assert_eq!(moves.get(), 2, "the update was tried twice");
        assert_eq!(git(&repo, &["rev-parse", TIP_REF]), ours);
    }
}
