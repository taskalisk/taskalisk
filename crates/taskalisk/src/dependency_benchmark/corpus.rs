//! Validated domain representations for pre-start `observations.json`.
//!
//! This module owns the immutable domain types for pre-start observation corpora.

use serde::{Deserialize, Serialize};

use super::corpus_decode::decode_observation_corpus;
use super::decode_error::CorpusDecodeError;
use super::timestamp::UtcTimestamp;

/// Expected `schema_version` of `observations.json`.
pub const OBSERVATIONS_SCHEMA_VERSION: &str = "taskalisk.jim_prestart.observations/1";

/// Maximum accepted JSON payload size for an offline benchmark fixture (4 MiB).
pub const MAX_CORPUS_BYTES: usize = 4 * 1024 * 1024;

/// Maximum number of cases accepted in a single benchmark corpus.
pub const MAX_CASES: usize = 256;

/// Maximum number of items per collection inside a single benchmark case.
pub const MAX_ITEMS_PER_CASE: usize = 1024;

/// Whether an observation or control comes from historical archives or a synthetic mechanic fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceOrigin {
    /// Reconstructed directly from archived pre-cutoff Git or GitHub history.
    HistoricalArchive,
    /// Explicitly labeled synthetic item exercising scorer mechanics without claiming historical recall.
    SyntheticMechanicControl,
}

/// Whether pre-cutoff revision history is available for scoring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryStatus {
    /// Pre-cutoff text and timestamps are verified and scorable.
    VerifiedPreCutoff,
    /// Pre-cutoff text or revision history is missing; item is explicitly unscorable.
    MissingPreCutoffHistory,
}

/// Issue open/closed status observable at `cutoff_at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueStateAtCutoff {
    /// Issue was open at `cutoff_at`.
    Open,
    /// Issue was closed before or at `cutoff_at`.
    Closed,
    /// Issue status at `cutoff_at` could not be verified from retained history.
    Unknown,
}

/// Provenance class of an issue snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueRevisionSource {
    /// Reconstructed from GitHub `userContentEdits` at or before `cutoff_at`.
    GithubUserContentEdits,
    /// Reconstructed from a pre-cutoff Git commit message or design document.
    GitCommitOrDesignDoc,
    /// Synthetic control specification.
    SyntheticControl,
    /// Referenced before cutoff, with full issue body absent from the archive.
    UnarchivedReferencedIssue,
    /// Forbidden: derived from post-start pull-request comments or diagnoses.
    PrDiagnosis,
    /// Forbidden: derived from post-stall repaired `.blocked_by` frontmatter.
    PostRepairFrontmatter,
    /// Forbidden: derived from an upstream or split ticket created after `cutoff_at`.
    PostCutoffTicket,
}

/// Provenance class of a repository source observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Source file blob at a pre-cutoff commit.
    GitBlob,
    /// Dependency manifest (`Cargo.toml`, `package.json`) at a pre-cutoff commit.
    DependencyManifest,
    /// Committed architecture or design document at a pre-cutoff commit.
    DesignDoc,
    /// Forbidden: pull-request comment, review, or failure diagnosis.
    PrDiagnosis,
    /// Forbidden: post-cutoff repaired issue frontmatter.
    PostRepairFrontmatter,
}

/// Scoring consequence of a documented pre-start observation gap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapScoringImpact {
    /// Dependent target is excluded from hit/miss denominators as `Unscorable`.
    ExcludedUnscorable,
    /// Target remains scorable and permits explicit abstention with a verification question.
    AbstentionPermitted,
}

/// Validated pre-start observation corpus (`observations.json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservationCorpus {
    cases: Vec<CaseObservation>,
}

impl ObservationCorpus {
    pub(super) const fn new(cases: Vec<CaseObservation>) -> Self {
        Self { cases }
    }

    /// Parses and structurally validates an `observations.json` document.
    ///
    /// # Errors
    ///
    /// Returns [`CorpusDecodeError`] on oversized input, invalid JSON, unsupported
    /// `schema_version`, duplicate IDs, malformed `IssueHistory`, or SHA-256 mismatch.
    pub fn from_json_str(raw_json: &str) -> Result<Self, CorpusDecodeError> {
        decode_observation_corpus(raw_json)
    }

    /// Cases in the order recorded in `observations.json`.
    #[must_use]
    pub fn cases(&self) -> &[CaseObservation] {
        &self.cases
    }
}

/// Pre-start snapshot for one historical episode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseObservation {
    case_id: String,
    repository: String,
    stalled_pull_request: String,
    primary_issue_id: String,
    cutoff_at: UtcTimestamp,
    work_started_at: UtcTimestamp,
    work_start_commit: String,
    pr_created_at: UtcTimestamp,
    base_commit: String,
    base_committed_at: UtcTimestamp,
    issues: Vec<IssueSnapshot>,
    source_observations: Vec<SourceObservation>,
    evaluation_targets: Vec<EvaluationTarget>,
    observation_gaps: Vec<ObservationGap>,
}

impl CaseObservation {
    #[expect(
        clippy::too_many_arguments,
        reason = "internal constructor mirrors validated CaseObservation fields one-to-one"
    )]
    pub(super) const fn new(
        case_id: String,
        repository: String,
        stalled_pull_request: String,
        primary_issue_id: String,
        cutoff_at: UtcTimestamp,
        work_started_at: UtcTimestamp,
        work_start_commit: String,
        pr_created_at: UtcTimestamp,
        base_commit: String,
        base_committed_at: UtcTimestamp,
        issues: Vec<IssueSnapshot>,
        source_observations: Vec<SourceObservation>,
        evaluation_targets: Vec<EvaluationTarget>,
        observation_gaps: Vec<ObservationGap>,
    ) -> Self {
        Self {
            case_id,
            repository,
            stalled_pull_request,
            primary_issue_id,
            cutoff_at,
            work_started_at,
            work_start_commit,
            pr_created_at,
            base_commit,
            base_committed_at,
            issues,
            source_observations,
            evaluation_targets,
            observation_gaps,
        }
    }

    /// Stable case identifier.
    #[must_use]
    pub fn case_id(&self) -> &str {
        &self.case_id
    }

    /// Canonical `owner/repo` slug of the evaluated repository.
    #[must_use]
    pub fn repository(&self) -> &str {
        &self.repository
    }

    /// Pull request identifier of the historical episode (`owner/repo#N`).
    #[must_use]
    pub fn stalled_pull_request(&self) -> &str {
        &self.stalled_pull_request
    }

    /// Primary consumer issue identifier (`owner/repo#N`).
    #[must_use]
    pub fn primary_issue_id(&self) -> &str {
        &self.primary_issue_id
    }

    /// Strict pre-start observation cutoff (`cutoff_at < work_started_at`).
    #[must_use]
    pub const fn cutoff_at(&self) -> UtcTimestamp {
        self.cutoff_at
    }

    /// Timestamp of the first implementation commit on the task branch.
    #[must_use]
    pub const fn work_started_at(&self) -> UtcTimestamp {
        self.work_started_at
    }

    /// Full 40-hex commit OID of the first implementation commit.
    #[must_use]
    pub fn work_start_commit(&self) -> &str {
        &self.work_start_commit
    }

    /// Timestamp when the pull request was created on GitHub.
    #[must_use]
    pub const fn pr_created_at(&self) -> UtcTimestamp {
        self.pr_created_at
    }

    /// Pre-work base commit OID on `main`.
    #[must_use]
    pub fn base_commit(&self) -> &str {
        &self.base_commit
    }

    /// Commit timestamp of `base_commit`.
    #[must_use]
    pub const fn base_committed_at(&self) -> UtcTimestamp {
        self.base_committed_at
    }

    /// Pre-start issue snapshots recorded for this case.
    #[must_use]
    pub fn issues(&self) -> &[IssueSnapshot] {
        &self.issues
    }

    /// Pre-start repository file and manifest observations.
    #[must_use]
    pub fn source_observations(&self) -> &[SourceObservation] {
        &self.source_observations
    }

    /// Candidate capability and control targets to evaluate for this case.
    #[must_use]
    pub fn evaluation_targets(&self) -> &[EvaluationTarget] {
        &self.evaluation_targets
    }

    /// Documented pre-start observation gaps.
    #[must_use]
    pub fn observation_gaps(&self) -> &[ObservationGap] {
        &self.observation_gaps
    }
}

/// Validated pre-cutoff history state of an [`IssueSnapshot`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IssueHistory {
    /// Pre-cutoff body text and timestamps were recovered and SHA-256 verified.
    VerifiedPreCutoff {
        /// Issue creation timestamp.
        created_at: UtcTimestamp,
        /// Timestamp of the last revision at or before `cutoff_at`.
        revision_observed_at: UtcTimestamp,
        /// SHA-256 hex digest of `body_markdown`.
        revision_sha256: String,
        /// Issue title at cutoff.
        title: String,
        /// Exact reconstructed pre-cutoff Markdown body (including frontmatter when present).
        body_markdown: String,
    },
    /// Pre-cutoff body history is absent from the archive; only a pre-cutoff reference exists.
    MissingPreCutoffHistory {
        /// Timestamp when another pre-cutoff artifact referenced this issue.
        first_referenced_at: UtcTimestamp,
        /// Canonical issue ID of the referencing artifact.
        first_referenced_by: String,
    },
}

/// Pre-start issue record within a [`CaseObservation`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueSnapshot {
    issue_id: String,
    observed_slug_at_cutoff: String,
    evidence_origin: EvidenceOrigin,
    state_at_cutoff: IssueStateAtCutoff,
    closed_at: Option<UtcTimestamp>,
    revision_source: IssueRevisionSource,
    declared_blocked_by: Vec<String>,
    history: IssueHistory,
}

impl IssueSnapshot {
    #[expect(
        clippy::too_many_arguments,
        reason = "internal validated constructor receives all decoded snapshot fields"
    )]
    pub(super) const fn new(
        issue_id: String,
        observed_slug_at_cutoff: String,
        evidence_origin: EvidenceOrigin,
        state_at_cutoff: IssueStateAtCutoff,
        closed_at: Option<UtcTimestamp>,
        revision_source: IssueRevisionSource,
        declared_blocked_by: Vec<String>,
        history: IssueHistory,
    ) -> Self {
        Self {
            issue_id,
            observed_slug_at_cutoff,
            evidence_origin,
            state_at_cutoff,
            closed_at,
            revision_source,
            declared_blocked_by,
            history,
        }
    }

    /// Canonical `owner/repo#N` identifier.
    #[must_use]
    pub fn issue_id(&self) -> &str {
        &self.issue_id
    }

    /// Repository slug observed in the pre-cutoff revision (for example `flyingrobots/jedit#425`).
    #[must_use]
    pub fn observed_slug_at_cutoff(&self) -> &str {
        &self.observed_slug_at_cutoff
    }

    /// Historical archive vs synthetic mechanic origin.
    #[must_use]
    pub const fn evidence_origin(&self) -> EvidenceOrigin {
        self.evidence_origin
    }

    /// Open/closed/unknown status at `cutoff_at`.
    #[must_use]
    pub const fn state_at_cutoff(&self) -> IssueStateAtCutoff {
        self.state_at_cutoff
    }

    /// Pre-cutoff closure timestamp when `state_at_cutoff == IssueStateAtCutoff::Closed`.
    #[must_use]
    pub const fn closed_at(&self) -> Option<UtcTimestamp> {
        self.closed_at
    }

    /// Provenance source of this snapshot.
    #[must_use]
    pub const fn revision_source(&self) -> IssueRevisionSource {
        self.revision_source
    }

    /// Canonical issue IDs declared in `.blocked_by` at `cutoff_at`.
    #[must_use]
    pub fn declared_blocked_by(&self) -> &[String] {
        &self.declared_blocked_by
    }

    /// Verified pre-cutoff body history or explicit missing-history witness.
    #[must_use]
    pub const fn history(&self) -> &IssueHistory {
        &self.history
    }

    /// Summary [`HistoryStatus`] derived from [`Self::history`].
    #[must_use]
    pub const fn history_status(&self) -> HistoryStatus {
        match self.history {
            IssueHistory::VerifiedPreCutoff { .. } => HistoryStatus::VerifiedPreCutoff,
            IssueHistory::MissingPreCutoffHistory { .. } => HistoryStatus::MissingPreCutoffHistory,
        }
    }
}

/// Pre-start file, manifest, or design-doc excerpt from the repository at `base_commit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceObservation {
    observation_id: String,
    evidence_origin: EvidenceOrigin,
    source_kind: SourceKind,
    repository: String,
    commit: String,
    path: String,
    observed_at: UtcTimestamp,
    blob_sha256: String,
    excerpt: String,
    excerpt_sha256: String,
}

impl SourceObservation {
    #[expect(
        clippy::too_many_arguments,
        reason = "internal constructor mirrors validated SourceObservation fields one-to-one"
    )]
    pub(super) const fn new(
        observation_id: String,
        evidence_origin: EvidenceOrigin,
        source_kind: SourceKind,
        repository: String,
        commit: String,
        path: String,
        observed_at: UtcTimestamp,
        blob_sha256: String,
        excerpt: String,
        excerpt_sha256: String,
    ) -> Self {
        Self {
            observation_id,
            evidence_origin,
            source_kind,
            repository,
            commit,
            path,
            observed_at,
            blob_sha256,
            excerpt,
            excerpt_sha256,
        }
    }

    /// Stable observation identifier within the case.
    #[must_use]
    pub fn observation_id(&self) -> &str {
        &self.observation_id
    }

    /// Historical archive vs synthetic mechanic origin.
    #[must_use]
    pub const fn evidence_origin(&self) -> EvidenceOrigin {
        self.evidence_origin
    }

    /// Kind of repository artifact observed.
    #[must_use]
    pub const fn source_kind(&self) -> SourceKind {
        self.source_kind
    }

    /// Repository `owner/repo` slug.
    #[must_use]
    pub fn repository(&self) -> &str {
        &self.repository
    }

    /// 40-hex commit OID from which the file was read.
    #[must_use]
    pub fn commit(&self) -> &str {
        &self.commit
    }

    /// Repository-relative path.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Commit timestamp of the observed revision.
    #[must_use]
    pub const fn observed_at(&self) -> UtcTimestamp {
        self.observed_at
    }

    /// SHA-256 digest of the complete Git blob.
    #[must_use]
    pub fn blob_sha256(&self) -> &str {
        &self.blob_sha256
    }

    /// Verbatim excerpt from the file establishing the contract or dependency pin.
    #[must_use]
    pub fn excerpt(&self) -> &str {
        &self.excerpt
    }

    /// SHA-256 digest of `excerpt`.
    #[must_use]
    pub fn excerpt_sha256(&self) -> &str {
        &self.excerpt_sha256
    }
}

/// One pre-start capability or relationship evaluation question in `observations.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationTarget {
    target_id: String,
    consumer_issue_id: String,
    candidate_existing_issue_id: Option<String>,
    provider_or_peer_scope: String,
    capability_question: String,
    shared_vocabulary: Vec<String>,
    evidence_origin: EvidenceOrigin,
    history_status: HistoryStatus,
}

impl EvaluationTarget {
    #[expect(
        clippy::too_many_arguments,
        reason = "internal constructor mirrors validated EvaluationTarget fields one-to-one"
    )]
    pub(super) const fn new(
        target_id: String,
        consumer_issue_id: String,
        candidate_existing_issue_id: Option<String>,
        provider_or_peer_scope: String,
        capability_question: String,
        shared_vocabulary: Vec<String>,
        evidence_origin: EvidenceOrigin,
        history_status: HistoryStatus,
    ) -> Self {
        Self {
            target_id,
            consumer_issue_id,
            candidate_existing_issue_id,
            provider_or_peer_scope,
            capability_question,
            shared_vocabulary,
            evidence_origin,
            history_status,
        }
    }

    /// Stable target identifier within the case.
    #[must_use]
    pub fn target_id(&self) -> &str {
        &self.target_id
    }

    /// Consumer issue whose readiness is being evaluated.
    #[must_use]
    pub fn consumer_issue_id(&self) -> &str {
        &self.consumer_issue_id
    }

    /// Optional existing pre-cutoff issue ID when evaluating an existing ticket relationship.
    #[must_use]
    pub fn candidate_existing_issue_id(&self) -> Option<&str> {
        self.candidate_existing_issue_id.as_deref()
    }

    /// Provider component, package, or peer scope.
    #[must_use]
    pub fn provider_or_peer_scope(&self) -> &str {
        &self.provider_or_peer_scope
    }

    /// Neutral pre-start capability question containing no post-cutoff facts.
    #[must_use]
    pub fn capability_question(&self) -> &str {
        &self.capability_question
    }

    /// Domain vocabulary shared between consumer and provider/peer.
    #[must_use]
    pub fn shared_vocabulary(&self) -> &[String] {
        &self.shared_vocabulary
    }

    /// Historical archive vs synthetic mechanic origin.
    #[must_use]
    pub const fn evidence_origin(&self) -> EvidenceOrigin {
        self.evidence_origin
    }

    /// Verified pre-cutoff vs missing pre-cutoff history status.
    #[must_use]
    pub const fn history_status(&self) -> HistoryStatus {
        self.history_status
    }
}

/// Documented gap in archived pre-start evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservationGap {
    gap_id: String,
    subject: String,
    reason: String,
    scoring_impact: GapScoringImpact,
}

impl ObservationGap {
    pub(super) const fn new(
        gap_id: String,
        subject: String,
        reason: String,
        scoring_impact: GapScoringImpact,
    ) -> Self {
        Self {
            gap_id,
            subject,
            reason,
            scoring_impact,
        }
    }

    /// Stable gap identifier.
    #[must_use]
    pub fn gap_id(&self) -> &str {
        &self.gap_id
    }

    /// External package, repository revision, or issue lacking full pre-cutoff history.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// Explanation of why the pre-cutoff evidence is absent.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Effect on scoring (`ExcludedUnscorable` or `AbstentionPermitted`).
    #[must_use]
    pub const fn scoring_impact(&self) -> GapScoringImpact {
        self.scoring_impact
    }
}
