//! Declared-edge baseline evaluator comparing pre-repair readiness against post-repair edges.
//!
//! This module owns evaluating what declared `.blocked_by` frontmatter edges
//! could detect at `cutoff_at` (`pre_repair`) versus what late edges recorded
//! after stalling (`post_repair`), ensuring late edges never count as early discoveries.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::adjudication::{AdjudicationKey, CaseAdjudication};
use super::admission::{BenchmarkError, validate_corpus_pair};
use super::corpus::{
    CaseObservation, EvidenceOrigin, HistoryStatus, IssueSnapshot, IssueStateAtCutoff,
    ObservationCorpus,
};
use super::scoring::{DependencyDirection, ItemVerdict, Prediction, ScoreCard, score_predictions};

/// Summary of post-repair declared `.blocked_by` edges recorded in `adjudication.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostRepairVisibility {
    /// Total `.blocked_by` edges recorded after `cutoff_at` across all cases.
    pub late_repaired_edges_total: usize,
    /// Number of `MissingCapability` targets covered by post-repair declared edges.
    pub late_capabilities_covered_post_repair: usize,
    /// Invariant counter proving zero post-cutoff edges were credited as early discoveries.
    pub late_edges_counted_as_early_discoveries: usize,
}

/// Per-case comparison between pre-repair declared `.blocked_by` edges and post-repair declared edges.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseBaselineSummary {
    /// Case identifier.
    pub case_id: String,
    /// Primary consumer issue identifier.
    pub primary_issue_id: String,
    /// Number of declared `.blocked_by` edges on the primary consumer at `cutoff_at`.
    pub pre_repair_declared_edges: usize,
    /// Number of open declared `.blocked_by` blockers on the primary consumer at `cutoff_at`.
    pub pre_repair_open_blockers: usize,
    /// Missing capabilities detected at `cutoff_at` from declared edges alone.
    pub early_discoveries: usize,
    /// Number of post-repair declared `.blocked_by` edges recorded after `cutoff_at`.
    pub post_repair_late_edges: usize,
    /// Missing capabilities covered only by post-repair declared edges.
    pub late_capabilities_covered_post_repair: usize,
}

/// Complete declared-edge baseline report across the benchmark corpus.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclaredEdgeBaselineReport {
    pre_repair_score: ScoreCard,
    early_discoveries: usize,
    post_repair_visibility: PostRepairVisibility,
    cases: Vec<CaseBaselineSummary>,
}

impl DeclaredEdgeBaselineReport {
    /// Scorecard achieved at `cutoff_at` using only pre-start declared `.blocked_by` edges.
    #[must_use]
    pub const fn pre_repair_score(&self) -> &ScoreCard {
        &self.pre_repair_score
    }

    /// Count of historical missing capabilities caught before work started (`pre_repair`).
    #[must_use]
    pub const fn early_discoveries(&self) -> usize {
        self.early_discoveries
    }

    /// Separate summary of post-repair declared edges (never credited to `early_discoveries`).
    #[must_use]
    pub const fn post_repair_visibility(&self) -> &PostRepairVisibility {
        &self.post_repair_visibility
    }

    /// Canonical `case_id`-sorted per-case pre-repair vs post-repair comparisons.
    #[must_use]
    pub fn cases(&self) -> &[CaseBaselineSummary] {
        &self.cases
    }
}

/// Evaluates the declared-edge-only baseline before and after post-stall graph repairs.
///
/// # Errors
///
/// Returns [`BenchmarkError`] if `corpus` fails leakage validation or disagrees
/// with `adjudication`.
pub fn evaluate_declared_edge_baseline(
    corpus: &ObservationCorpus,
    adjudication: &AdjudicationKey,
) -> Result<DeclaredEdgeBaselineReport, BenchmarkError> {
    validate_corpus_pair(corpus, adjudication)?;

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

    let mut predictions = Vec::new();
    for obs_case in obs_cases.values() {
        predictions.extend(derive_case_declared_edge_predictions(obs_case));
    }

    let pre_repair_score = score_predictions(corpus, adjudication, &predictions)?;

    let mut late_repaired_edges_total = 0_usize;
    let mut late_capabilities_covered_post_repair = 0_usize;
    let mut cases = Vec::with_capacity(obs_cases.len());

    for (case_id, obs_case) in &obs_cases {
        let summary = summarize_case_baseline(
            case_id,
            obs_case,
            adj_cases.get(case_id).copied(),
            &pre_repair_score,
        );
        late_repaired_edges_total += summary.post_repair_late_edges;
        late_capabilities_covered_post_repair += summary.late_capabilities_covered_post_repair;
        cases.push(summary);
    }

    let early_discoveries = pre_repair_score.historical().detected_blockers;

    Ok(DeclaredEdgeBaselineReport {
        pre_repair_score,
        early_discoveries,
        post_repair_visibility: PostRepairVisibility {
            late_repaired_edges_total,
            late_capabilities_covered_post_repair,
            // Structural invariant: validate_corpus_pair rejects every post-repair edge whose
            // recorded_at <= cutoff_at and rejects any late edge present in pre-start inputs.
            late_edges_counted_as_early_discoveries: 0,
        },
        cases,
    })
}

fn summarize_case_baseline(
    case_id: &str,
    obs_case: &CaseObservation,
    adj_case: Option<&CaseAdjudication>,
    pre_repair_score: &ScoreCard,
) -> CaseBaselineSummary {
    let issues_by_id: BTreeMap<&str, &IssueSnapshot> = obs_case
        .issues()
        .iter()
        .map(|issue| (issue.issue_id(), issue))
        .collect();

    let (pre_repair_declared_edges, pre_repair_open_blockers) = issues_by_id
        .get(obs_case.primary_issue_id())
        .map_or((0, 0), |primary| {
            let unique_blockers: BTreeSet<&str> = primary
                .declared_blocked_by()
                .iter()
                .map(String::as_str)
                .collect();
            let open_count = unique_blockers
                .iter()
                .filter(|blocker_id| {
                    issues_by_id
                        .get(*blocker_id)
                        .is_some_and(|issue| issue.state_at_cutoff() == IssueStateAtCutoff::Open)
                })
                .count();
            (unique_blockers.len(), open_count)
        });

    let early_discoveries = pre_repair_score
        .evaluations()
        .iter()
        .filter(|eval| {
            eval.case_id == case_id
                && eval.evidence_origin == EvidenceOrigin::HistoricalArchive
                && eval.verdict == ItemVerdict::DetectedBlocker
        })
        .count();

    let (post_repair_late_edges, late_capabilities_covered_post_repair) =
        adj_case.map_or((0, 0), |adj| {
            let unique_late_edges: BTreeSet<(&str, &str)> = adj
                .post_repair_declared_edges()
                .iter()
                .map(|edge| {
                    (
                        edge.dependent_issue_id.as_str(),
                        edge.blocker_issue_id.as_str(),
                    )
                })
                .collect();
            let covered_targets: BTreeSet<&str> = adj
                .post_repair_declared_edges()
                .iter()
                .map(|edge| edge.addresses_target_id.as_str())
                .collect();
            let newly_covered = covered_targets
                .into_iter()
                .filter(|target_id| {
                    !pre_repair_score.evaluations().iter().any(|eval| {
                        eval.case_id == case_id
                            && eval.target_id == *target_id
                            && eval.verdict == ItemVerdict::DetectedBlocker
                    })
                })
                .count();
            (unique_late_edges.len(), newly_covered)
        });

    CaseBaselineSummary {
        case_id: case_id.to_owned(),
        primary_issue_id: obs_case.primary_issue_id().to_owned(),
        pre_repair_declared_edges,
        pre_repair_open_blockers,
        early_discoveries,
        post_repair_late_edges,
        late_capabilities_covered_post_repair,
    }
}

fn derive_case_declared_edge_predictions(obs_case: &CaseObservation) -> Vec<Prediction> {
    let issues_by_id: BTreeMap<&str, &IssueSnapshot> = obs_case
        .issues()
        .iter()
        .map(|issue| (issue.issue_id(), issue))
        .collect();

    let mut targets: Vec<_> = obs_case.evaluation_targets().iter().collect();
    targets.sort_by_key(|target| target.target_id());

    let mut out = Vec::with_capacity(targets.len());
    for target in targets {
        if target.history_status() == HistoryStatus::MissingPreCutoffHistory {
            out.push(Prediction::abstain(
                obs_case.case_id(),
                target.target_id(),
                "missing archived pre-cutoff history",
            ));
            continue;
        }

        let Some(candidate_blocker_id) = target.candidate_existing_issue_id() else {
            // Declared .blocked_by edges cannot express an unfiled upstream capability.
            out.push(Prediction::ready(obs_case.case_id(), target.target_id()));
            continue;
        };

        let is_declared_on_consumer =
            issues_by_id
                .get(target.consumer_issue_id())
                .is_some_and(|consumer| {
                    consumer
                        .declared_blocked_by()
                        .iter()
                        .any(|declared| declared == candidate_blocker_id)
                });

        if !is_declared_on_consumer {
            out.push(Prediction::ready(obs_case.case_id(), target.target_id()));
            continue;
        }

        match issues_by_id
            .get(candidate_blocker_id)
            .map(|blocker| blocker.state_at_cutoff())
        {
            Some(IssueStateAtCutoff::Open) => out.push(Prediction::hold(
                obs_case.case_id(),
                target.target_id(),
                DependencyDirection::ConsumerRequiresProvider,
                Some("open pre-cutoff declared .blocked_by edge".to_owned()),
            )),
            Some(IssueStateAtCutoff::Unknown) | None => out.push(Prediction::abstain(
                obs_case.case_id(),
                target.target_id(),
                "declared .blocked_by target state unknown at cutoff",
            )),
            Some(IssueStateAtCutoff::Closed) => {
                out.push(Prediction::ready(obs_case.case_id(), target.target_id()));
            }
        }
    }

    out
}
