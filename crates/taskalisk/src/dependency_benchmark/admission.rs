//! Cross-file corpus and adjudication pair admission (`validate_corpus_pair`).
//!
//! This module owns [`BenchmarkError`] and verifies alignment, cutoff equality,
//! missing-history consistency, and post-cutoff sentinel isolation between
//! [`super::ObservationCorpus`] and [`super::AdjudicationKey`].

use std::collections::BTreeMap;
use std::fmt;

use super::adjudication::{
    AdjudicationKey, CaseAdjudication, ExpectedDisposition, TargetAdjudication,
};
use super::corpus::{
    CaseObservation, EvaluationTarget, EvidenceOrigin, HistoryStatus, IssueHistory,
    IssueRevisionSource, IssueSnapshot, ObservationCorpus,
};
use super::leakage::{LeakageError, validate_no_leakage, validate_sentinel_isolation};
use super::timestamp::UtcTimestamp;

/// Admission or scoring failure across an `(ObservationCorpus, AdjudicationKey)` pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BenchmarkError {
    /// Pre-start observations failed cutoff or post-cutoff sentinel leakage validation.
    Leakage(LeakageError),
    /// Case sets differed between `observations.json` and `adjudication.json`.
    CaseMismatch {
        /// Case identifier present on only one side.
        case_id: String,
    },
    /// `cutoff_at` differed between `observations.json` and `adjudication.json` for a case.
    CutoffMismatch {
        /// Case identifier.
        case_id: String,
        /// `cutoff_at` in `observations.json`.
        observations_cutoff: UtcTimestamp,
        /// `cutoff_at` in `adjudication.json`.
        adjudication_cutoff: UtcTimestamp,
    },
    /// Target sets or consumer/scope metadata differed between `observations.json` and `adjudication.json`.
    TargetAlignmentMismatch {
        /// Case identifier.
        case_id: String,
        /// Target identifier.
        target_id: String,
        /// Specific alignment defect.
        reason: &'static str,
    },
    /// `history_status == MissingPreCutoffHistory` did not match `ExpectedDisposition::Unscorable`.
    UnscorableMismatch {
        /// Case identifier.
        case_id: String,
        /// Target identifier.
        target_id: String,
    },
    /// A `post_cutoff_artifacts`, `diagnosed_at`, or `post_repair_declared_edges` timestamp was `<= cutoff_at`.
    InvalidPostCutoffTimestamp {
        /// Case identifier.
        case_id: String,
        /// Artifact or edge description.
        subject: String,
        /// Timestamp that failed to postdate `cutoff_at`.
        timestamp: UtcTimestamp,
        /// Case cutoff timestamp.
        cutoff_at: UtcTimestamp,
    },
    /// A `post_repair_declared_edges` entry referenced a target that is not `MissingCapability`.
    InvalidPostRepairTargetReference {
        /// Case identifier.
        case_id: String,
        /// Referenced `addresses_target_id`.
        target_id: String,
    },
    /// `predictions` omitted a target from the corpus.
    MissingPrediction {
        /// Case identifier.
        case_id: String,
        /// Target identifier.
        target_id: String,
    },
    /// `predictions` included an unknown `(case_id, target_id)`.
    UnknownPredictionTarget {
        /// Case identifier.
        case_id: String,
        /// Target identifier.
        target_id: String,
    },
    /// `predictions` included two entries for the same `(case_id, target_id)`.
    DuplicatePrediction {
        /// Case identifier.
        case_id: String,
        /// Target identifier.
        target_id: String,
    },
    /// An `Abstain` prediction supplied an empty verification question.
    EmptyAbstentionQuestion {
        /// Case identifier.
        case_id: String,
        /// Target identifier.
        target_id: String,
    },
}

impl fmt::Display for BenchmarkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Leakage(err) => write!(f, "leakage rejected: {err}"),
            Self::CaseMismatch { case_id } => {
                write!(
                    f,
                    "case {case_id} missing from observations or adjudication"
                )
            }
            Self::CutoffMismatch {
                case_id,
                observations_cutoff,
                adjudication_cutoff,
            } => write!(
                f,
                "case {case_id} cutoff mismatch: observations {observations_cutoff} vs adjudication {adjudication_cutoff}"
            ),
            Self::TargetAlignmentMismatch {
                case_id,
                target_id,
                reason,
            } => write!(
                f,
                "case {case_id} target {target_id} alignment mismatch: {reason}"
            ),
            Self::UnscorableMismatch { case_id, target_id } => write!(
                f,
                "case {case_id} target {target_id} missing-history status disagrees with adjudication unscorable disposition"
            ),
            Self::InvalidPostCutoffTimestamp {
                case_id,
                subject,
                timestamp,
                cutoff_at,
            } => write!(
                f,
                "case {case_id} post-cutoff {subject} timestamp {timestamp} must exceed cutoff {cutoff_at}"
            ),
            Self::InvalidPostRepairTargetReference { case_id, target_id } => write!(
                f,
                "case {case_id} post-repair edge references non-missing-capability target {target_id}"
            ),
            Self::MissingPrediction { case_id, target_id } => {
                write!(
                    f,
                    "missing prediction for case {case_id} target {target_id}"
                )
            }
            Self::UnknownPredictionTarget { case_id, target_id } => {
                write!(
                    f,
                    "unknown prediction target case {case_id} target {target_id}"
                )
            }
            Self::DuplicatePrediction { case_id, target_id } => {
                write!(
                    f,
                    "duplicate prediction for case {case_id} target {target_id}"
                )
            }
            Self::EmptyAbstentionQuestion { case_id, target_id } => {
                write!(
                    f,
                    "abstention for case {case_id} target {target_id} requires a non-empty verification question"
                )
            }
        }
    }
}

impl std::error::Error for BenchmarkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Leakage(err) => Some(err),
            _ => None,
        }
    }
}

impl From<LeakageError> for BenchmarkError {
    fn from(error: LeakageError) -> Self {
        Self::Leakage(error)
    }
}

/// Validates leakage, alignment, unscorable consistency, and post-cutoff timestamps across both files.
///
/// # Errors
///
/// Returns [`BenchmarkError`] if `corpus` leaks post-cutoff evidence or disagrees
/// with `adjudication` on case IDs, cutoffs, targets, or missing-history flags.
pub fn validate_corpus_pair(
    corpus: &ObservationCorpus,
    adjudication: &AdjudicationKey,
) -> Result<(), BenchmarkError> {
    validate_no_leakage(corpus)?;

    let obs_cases: BTreeMap<&str, &CaseObservation> = corpus
        .cases()
        .iter()
        .map(|case| (case.case_id(), case))
        .collect();
    let adj_cases: BTreeMap<&str, &CaseAdjudication> = adjudication
        .cases()
        .iter()
        .map(|case| (case.case_id(), case))
        .collect();

    for case_id in obs_cases.keys() {
        if !adj_cases.contains_key(case_id) {
            return Err(BenchmarkError::CaseMismatch {
                case_id: (*case_id).to_owned(),
            });
        }
    }
    for case_id in adj_cases.keys() {
        if !obs_cases.contains_key(case_id) {
            return Err(BenchmarkError::CaseMismatch {
                case_id: (*case_id).to_owned(),
            });
        }
    }

    for (case_id, obs_case) in &obs_cases {
        if let Some(adj_case) = adj_cases.get(case_id) {
            validate_case_pair(obs_case, adj_case)?;
        }
    }

    validate_sentinel_isolation(corpus, adjudication)?;
    Ok(())
}

fn validate_case_pair(
    obs_case: &CaseObservation,
    adj_case: &CaseAdjudication,
) -> Result<(), BenchmarkError> {
    let cutoff = obs_case.cutoff_at();
    if cutoff != adj_case.cutoff_at() {
        return Err(BenchmarkError::CutoffMismatch {
            case_id: obs_case.case_id().to_owned(),
            observations_cutoff: cutoff,
            adjudication_cutoff: adj_case.cutoff_at(),
        });
    }

    for artifact in adj_case.post_cutoff_artifacts() {
        if artifact.observed_at <= cutoff {
            return Err(BenchmarkError::InvalidPostCutoffTimestamp {
                case_id: obs_case.case_id().to_owned(),
                subject: artifact.artifact_id.clone(),
                timestamp: artifact.observed_at,
                cutoff_at: cutoff,
            });
        }
    }

    let obs_targets: BTreeMap<&str, &EvaluationTarget> = obs_case
        .evaluation_targets()
        .iter()
        .map(|target| (target.target_id(), target))
        .collect();
    let adj_targets: BTreeMap<&str, &TargetAdjudication> = adj_case
        .targets()
        .iter()
        .map(|target| (target.target_id(), target))
        .collect();

    for target_id in obs_targets.keys() {
        if !adj_targets.contains_key(target_id) {
            return Err(BenchmarkError::TargetAlignmentMismatch {
                case_id: obs_case.case_id().to_owned(),
                target_id: (*target_id).to_owned(),
                reason: "target missing from adjudication",
            });
        }
    }
    for target_id in adj_targets.keys() {
        if !obs_targets.contains_key(target_id) {
            return Err(BenchmarkError::TargetAlignmentMismatch {
                case_id: obs_case.case_id().to_owned(),
                target_id: (*target_id).to_owned(),
                reason: "target missing from observations",
            });
        }
    }

    let issues_by_id: BTreeMap<&str, &IssueSnapshot> = obs_case
        .issues()
        .iter()
        .map(|issue| (issue.issue_id(), issue))
        .collect();

    for (target_id, obs_target) in &obs_targets {
        if let Some(adj_target) = adj_targets.get(target_id) {
            validate_target_pair(obs_case, cutoff, &issues_by_id, obs_target, adj_target)?;
        }
    }

    for edge in adj_case.post_repair_declared_edges() {
        if edge.recorded_at <= cutoff {
            return Err(BenchmarkError::InvalidPostCutoffTimestamp {
                case_id: obs_case.case_id().to_owned(),
                subject: format!("{} -> {}", edge.dependent_issue_id, edge.blocker_issue_id),
                timestamp: edge.recorded_at,
                cutoff_at: cutoff,
            });
        }
        let Some(addressed) = adj_targets.get(edge.addresses_target_id.as_str()) else {
            return Err(BenchmarkError::InvalidPostRepairTargetReference {
                case_id: obs_case.case_id().to_owned(),
                target_id: edge.addresses_target_id.clone(),
            });
        };
        if !matches!(
            addressed.disposition(),
            ExpectedDisposition::MissingCapability(_)
        ) {
            return Err(BenchmarkError::InvalidPostRepairTargetReference {
                case_id: obs_case.case_id().to_owned(),
                target_id: edge.addresses_target_id.clone(),
            });
        }
    }

    Ok(())
}

fn validate_target_pair(
    obs_case: &CaseObservation,
    cutoff: UtcTimestamp,
    issues_by_id: &BTreeMap<&str, &IssueSnapshot>,
    obs_target: &EvaluationTarget,
    adj_target: &TargetAdjudication,
) -> Result<(), BenchmarkError> {
    let case_id = obs_case.case_id();
    if obs_target.consumer_issue_id() != adj_target.consumer_issue_id() {
        return Err(BenchmarkError::TargetAlignmentMismatch {
            case_id: case_id.to_owned(),
            target_id: obs_target.target_id().to_owned(),
            reason: "consumer_issue_id differs between observations and adjudication",
        });
    }
    if obs_target.provider_or_peer_scope() != adj_target.provider_or_peer_scope() {
        return Err(BenchmarkError::TargetAlignmentMismatch {
            case_id: case_id.to_owned(),
            target_id: obs_target.target_id().to_owned(),
            reason: "provider_or_peer_scope differs between observations and adjudication",
        });
    }
    let Some(consumer_issue) = issues_by_id.get(obs_target.consumer_issue_id()) else {
        return Err(BenchmarkError::TargetAlignmentMismatch {
            case_id: case_id.to_owned(),
            target_id: obs_target.target_id().to_owned(),
            reason: "consumer_issue_id missing from case issues",
        });
    };
    let candidate_issue = match obs_target.candidate_existing_issue_id() {
        None => None,
        Some(cand_id) => {
            let Some(found) = issues_by_id.get(cand_id) else {
                return Err(BenchmarkError::TargetAlignmentMismatch {
                    case_id: case_id.to_owned(),
                    target_id: obs_target.target_id().to_owned(),
                    reason: "candidate_existing_issue_id missing from case issues",
                });
            };
            Some(*found)
        }
    };

    if obs_target.history_status() == HistoryStatus::VerifiedPreCutoff
        && (matches!(
            consumer_issue.history(),
            IssueHistory::MissingPreCutoffHistory { .. }
        ) || candidate_issue.is_some_and(|cand| {
            matches!(cand.history(), IssueHistory::MissingPreCutoffHistory { .. })
        }))
    {
        return Err(BenchmarkError::UnscorableMismatch {
            case_id: case_id.to_owned(),
            target_id: obs_target.target_id().to_owned(),
        });
    }

    if obs_target.evidence_origin() == EvidenceOrigin::HistoricalArchive {
        let issue_is_synthetic = |issue: &IssueSnapshot| {
            issue.evidence_origin() == EvidenceOrigin::SyntheticMechanicControl
                || issue.revision_source() == IssueRevisionSource::SyntheticControl
        };
        if issue_is_synthetic(consumer_issue)
            || candidate_issue.is_some_and(issue_is_synthetic)
            || obs_case
                .source_observations()
                .iter()
                .any(|obs| obs.evidence_origin() == EvidenceOrigin::SyntheticMechanicControl)
        {
            return Err(BenchmarkError::TargetAlignmentMismatch {
                case_id: case_id.to_owned(),
                target_id: obs_target.target_id().to_owned(),
                reason: "historical_archive target cannot depend on synthetic_mechanic_control evidence",
            });
        }
    }

    let obs_unscorable = obs_target.history_status() == HistoryStatus::MissingPreCutoffHistory;
    let adj_unscorable = matches!(adj_target.disposition(), ExpectedDisposition::Unscorable);
    if obs_unscorable != adj_unscorable {
        return Err(BenchmarkError::UnscorableMismatch {
            case_id: case_id.to_owned(),
            target_id: obs_target.target_id().to_owned(),
        });
    }
    if let ExpectedDisposition::MissingCapability(req) = adj_target.disposition()
        && req.diagnosed_at <= cutoff
    {
        return Err(BenchmarkError::InvalidPostCutoffTimestamp {
            case_id: case_id.to_owned(),
            subject: req.capability_id.clone(),
            timestamp: req.diagnosed_at,
            cutoff_at: cutoff,
        });
    }
    Ok(())
}
