//! Time-bounded pre-start capability audit evaluator over [`ObservationCorpus`]
//! (`taskalisk/taskalisk#667`).
//!
//! This module evaluates historical pre-start observation snapshots without
//! consulting [`super::AdjudicationKey`] or any post-cutoff artifact, separates
//! questions answerable from pre-start contract evidence from questions that
//! require unarchived upstream observations or missing issue history, and
//! compares accuracy and work counters directly against
//! [`super::evaluate_declared_edge_baseline`].

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;
use std::time::Instant;

use issue_dag_core::capability_audit::{
    BaselineCapability, CapabilityAuditContext, CapabilityAuditInput, CapabilityAuditLimits,
    EvidenceLocation, ExternalObservationGap, RULE_CAP_INSUFFICIENT, RULE_CAP_MISSING_EDGE,
    RULE_CAP_NO_PROVIDER, RULE_CAP_SATISFIED, audit_backlog_capabilities,
};
use issue_dag_core::{
    Actor, CreateInventory, InventoryLimits, InventoryRepository, IssueRef, IssueState,
    PairRelation, RawInventoryIssue, RawInventoryObservation, Repo, SectionField,
    analyze_clause_tokens, compare_pair_direction, compile_inventory, normalize_content_word,
};
use serde::{Deserialize, Serialize};

use super::adjudication::AdjudicationKey;
use super::admission::BenchmarkError;
use super::baseline::{DeclaredEdgeBaselineReport, evaluate_declared_edge_baseline};
use super::corpus::{
    CaseObservation, EvaluationTarget, GapScoringImpact, HistoryStatus, IssueHistory,
    IssueSnapshot, IssueStateAtCutoff, ObservationCorpus, ObservationGap,
};
use super::leakage::{LeakageError, validate_no_leakage};
use super::scoring::{DependencyDirection, Prediction, ScoreCard, score_predictions};

/// Classification of what pre-cutoff evidence alone establishes for an evaluation target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreStartEvidenceClass {
    /// Pre-cutoff requirement and baseline/port observations positively establish an unmet prerequisite gap.
    DetectableFromPreStartContractGap,
    /// Pre-cutoff evidence raises a concrete verification question, while confirming the defect requires unarchived upstream source.
    AbstainedRequiresUnarchivedUpstreamSource,
    /// Referenced issue lacks archived pre-cutoff text; excluded from hit/miss denominators.
    ExcludedMissingPreCutoffHistory,
    /// Pre-cutoff completed provider or pinned baseline contract satisfies the required capability.
    SatisfiedBeforeCutoff,
    /// Candidate issue is independent of the consumer's required capabilities at cutoff.
    IndependentAtCutoff,
}

/// Per-target pre-start audit classification and generated prediction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JimTargetQuestionOutcome {
    /// Case identifier.
    pub case_id: String,
    /// Evaluation target identifier.
    pub target_id: String,
    /// Consumer issue identifier.
    pub consumer_issue_id: String,
    /// Provider or peer scope evaluated.
    pub provider_or_peer_scope: String,
    /// Pre-start detectability / evidence class derived strictly from `ObservationCorpus`.
    pub evidence_class: PreStartEvidenceClass,
    /// Rule identifier that produced the decision.
    pub rule_id: String,
    /// Concrete pre-start verification question when abstaining or holding.
    pub pre_start_question: Option<String>,
    /// Submitted benchmark prediction.
    pub prediction: Prediction,
}

/// Deterministic structural work counters for runtime cost reporting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditWorkCounters {
    /// Cases evaluated.
    pub cases_evaluated: usize,
    /// Verified pre-cutoff issues compiled into backlog inventories.
    pub issues_indexed: usize,
    /// Baseline source observations indexed.
    pub source_observations_indexed: usize,
    /// Pairwise issue/clause comparisons executed across all cases.
    pub pair_comparisons: usize,
    /// Evaluation targets classified.
    pub targets_evaluated: usize,
}

/// Complete time-bounded pre-start capability audit output produced from [`ObservationCorpus`] alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JimPrestartAuditReport {
    /// Canonical `(case_id, target_id)`-ordered outcomes.
    pub outcomes: Vec<JimTargetQuestionOutcome>,
    /// Predictions ready for [`score_predictions`].
    pub predictions: Vec<Prediction>,
    /// Structural work counters.
    pub work_counters: AuditWorkCounters,
}

/// Side-by-side comparison of capability audit vs declared-edge baseline (`#667` Definition of Done).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JimPrestartComparisonReport {
    /// Declared-edge baseline report.
    pub declared_edge_baseline: DeclaredEdgeBaselineReport,
    /// Capability audit pre-start outcomes and structural work counters.
    pub capability_audit: JimPrestartAuditReport,
    /// Adjudicated scorecard for `capability_audit.predictions`.
    pub capability_score: ScoreCard,
    /// Measured wall-clock microseconds for the declared-edge baseline in this run.
    pub baseline_elapsed_micros: u128,
    /// Measured wall-clock microseconds for the capability audit in this run.
    pub capability_elapsed_micros: u128,
}

/// Evaluate pre-start capability audit predictions strictly from `corpus`
/// without reading `AdjudicationKey` or any post-cutoff state.
///
/// # Errors
/// Returns [`LeakageError`] if `corpus` fails intrinsic pre-cutoff leakage validation.
pub fn evaluate_jim_prestart_capabilities(
    corpus: &ObservationCorpus,
) -> Result<JimPrestartAuditReport, LeakageError> {
    validate_no_leakage(corpus)?;

    let mut cases: Vec<&CaseObservation> = corpus.cases().iter().collect();
    cases.sort_by_key(|c| c.case_id());

    let mut outcomes = Vec::new();
    let mut predictions = Vec::new();
    let mut counters = AuditWorkCounters::default();

    for case in cases {
        counters.cases_evaluated = counters.cases_evaluated.saturating_add(1);
        let case_eval = evaluate_single_case(case, &mut counters);
        for item in case_eval {
            predictions.push(item.prediction.clone());
            outcomes.push(item);
        }
    }

    Ok(JimPrestartAuditReport {
        outcomes,
        predictions,
        work_counters: counters,
    })
}

/// Run both `evaluate_declared_edge_baseline` and `evaluate_jim_prestart_capabilities`
/// and score them side-by-side against `adjudication`.
///
/// # Errors
/// Returns [`BenchmarkError`] on leakage, corpus mismatch, or scoring error.
pub fn compare_jim_prestart_against_baseline(
    corpus: &ObservationCorpus,
    adjudication: &AdjudicationKey,
) -> Result<JimPrestartComparisonReport, BenchmarkError> {
    let t0 = Instant::now();
    let declared_edge_baseline = evaluate_declared_edge_baseline(corpus, adjudication)?;
    let baseline_elapsed_micros = t0.elapsed().as_micros();

    let t1 = Instant::now();
    let capability_audit =
        evaluate_jim_prestart_capabilities(corpus).map_err(BenchmarkError::Leakage)?;
    let capability_elapsed_micros = t1.elapsed().as_micros();

    let capability_score = score_predictions(corpus, adjudication, &capability_audit.predictions)?;

    Ok(JimPrestartComparisonReport {
        declared_edge_baseline,
        capability_audit,
        capability_score,
        baseline_elapsed_micros,
        capability_elapsed_micros,
    })
}

fn build_case_inventory<'a>(
    case: &'a CaseObservation,
    counters: &mut AuditWorkCounters,
) -> (CreateInventory, BTreeMap<&'a str, &'a IssueSnapshot>) {
    let repo = Repo::parse(case.repository()).unwrap_or_else(|| {
        Repo::parse("unknown/repository").expect("fallback repo literal parses")
    });

    let mut sorted_issues: Vec<&IssueSnapshot> = case.issues().iter().collect();
    sorted_issues.sort_by_key(|i| i.issue_id());
    let issues_by_id: BTreeMap<&str, &IssueSnapshot> =
        sorted_issues.iter().map(|i| (i.issue_id(), *i)).collect();

    let mut raw_issues = Vec::new();
    for snap in &sorted_issues {
        let IssueHistory::VerifiedPreCutoff {
            created_at,
            revision_observed_at,
            title,
            body_markdown,
            ..
        } = snap.history()
        else {
            continue;
        };
        let Some(parsed_id) = IssueRef::parse(snap.issue_id()) else {
            continue;
        };
        if Repo::of(&parsed_id) != repo {
            continue;
        }
        let (state, state_reason) = match snap.state_at_cutoff() {
            IssueStateAtCutoff::Closed => (IssueState::Closed, Some("completed".to_owned())),
            IssueStateAtCutoff::Open | IssueStateAtCutoff::Unknown => (IssueState::Open, None),
        };
        raw_issues.push(RawInventoryIssue {
            number: u64::from(parsed_id.number()),
            repository: Some(repo.clone()),
            database_id: None,
            title: title.clone(),
            body: body_markdown.clone(),
            state,
            state_reason,
            reopened: false,
            created_at: Some(created_at.to_string()),
            updated_at: Some(revision_observed_at.to_string()),
            closed_at: None,
            author: Some(Actor {
                login: "archived".to_owned(),
                actor_type: "User".to_owned(),
            }),
            author_association: Some("OWNER".to_owned()),
        });
    }
    counters.issues_indexed = counters.issues_indexed.saturating_add(raw_issues.len());

    let observation = RawInventoryObservation {
        repository: InventoryRepository {
            requested: repo.clone(),
            canonical: Some(repo),
            database_id: NonZeroU64::new(1),
        },
        post_scan_canonical: None,
        post_scan_database_id: None,
        limits: InventoryLimits::default(),
        pages_read: 1,
        total_reported: Some(u64::try_from(raw_issues.len()).unwrap_or(0)),
        excluded_pull_requests: 0,
        truncated_by_limit: false,
        transport_reasons: BTreeSet::new(),
        raw_issues,
    };
    (compile_inventory(&observation), issues_by_id)
}

fn build_case_baselines<'a>(
    case: &'a CaseObservation,
    counters: &mut AuditWorkCounters,
) -> (
    Vec<BaselineCapability>,
    Vec<&'a ObservationGap>,
    Vec<ExternalObservationGap>,
) {
    let mut sorted_sources: Vec<_> = case.source_observations().iter().collect();
    sorted_sources.sort_by_key(|s| s.observation_id());
    counters.source_observations_indexed = counters
        .source_observations_indexed
        .saturating_add(sorted_sources.len());

    let baseline_capabilities: Vec<BaselineCapability> = sorted_sources
        .iter()
        .map(|src| {
            let short_commit = src.commit().get(..8).unwrap_or_else(|| src.commit());
            BaselineCapability {
                id: src.observation_id().to_owned(),
                scope: src.repository().to_owned(),
                summary: src.excerpt().to_owned(),
                target: None,
                version: Some(short_commit.to_owned()),
                available: true,
                limitations: Vec::new(),
                location: EvidenceLocation {
                    source: format!("source:{}@{short_commit}", src.path()),
                    section: format!("{:?}", src.source_kind()).to_ascii_lowercase(),
                    line: Some(1),
                    excerpt: src.path().to_owned(),
                },
            }
        })
        .collect();

    let mut sorted_gaps: Vec<&ObservationGap> = case.observation_gaps().iter().collect();
    sorted_gaps.sort_by_key(|g| g.gap_id());

    let external_gaps: Vec<ExternalObservationGap> = sorted_gaps
        .iter()
        .filter(|g| g.scoring_impact() == GapScoringImpact::AbstentionPermitted)
        .map(|g| ExternalObservationGap {
            id: g.gap_id().to_owned(),
            scope: g.subject().to_owned(),
            reason: g.reason().to_owned(),
        })
        .collect();
    (baseline_capabilities, sorted_gaps, external_gaps)
}

fn evaluate_single_case(
    case: &CaseObservation,
    counters: &mut AuditWorkCounters,
) -> Vec<JimTargetQuestionOutcome> {
    let (inventory, issues_by_id) = build_case_inventory(case, counters);
    let (baseline_capabilities, sorted_gaps, external_gaps) = build_case_baselines(case, counters);

    let audit_input = CapabilityAuditInput {
        inventory,
        limits: CapabilityAuditLimits::default(),
        active_pull_requests: Vec::new(),
        pull_requests_complete: true,
        baseline_capabilities,
        observation_gaps: external_gaps,
    };

    // Execute the core backlog capability audit engine and build the shared context.
    let audit_report = audit_backlog_capabilities(&audit_input);
    counters.pair_comparisons = counters
        .pair_comparisons
        .saturating_add(audit_report.coverage.comparisons_run);
    let ctx = CapabilityAuditContext::new(&audit_input);

    let mut targets: Vec<&EvaluationTarget> = case.evaluation_targets().iter().collect();
    targets.sort_by_key(|t| t.target_id());

    let mut case_outcomes = Vec::with_capacity(targets.len());
    for target in targets {
        counters.targets_evaluated = counters.targets_evaluated.saturating_add(1);
        case_outcomes.push(classify_target(
            case,
            target,
            &issues_by_id,
            &sorted_gaps,
            &ctx,
            counters,
        ));
    }
    case_outcomes
}

fn classify_target(
    case: &CaseObservation,
    target: &EvaluationTarget,
    issues_by_id: &BTreeMap<&str, &IssueSnapshot>,
    gaps: &[&ObservationGap],
    ctx: &CapabilityAuditContext<'_>,
    counters: &mut AuditWorkCounters,
) -> JimTargetQuestionOutcome {
    // 1. Missing pre-cutoff history -> Unscorable abstention.
    let cand_missing_history = target
        .candidate_existing_issue_id()
        .and_then(|id| issues_by_id.get(id))
        .is_some_and(|snap| snap.history_status() == HistoryStatus::MissingPreCutoffHistory);
    let excluded_by_gap = gaps.iter().any(|g| {
        g.scoring_impact() == GapScoringImpact::ExcludedUnscorable
            && (g.subject() == target.provider_or_peer_scope()
                || target
                    .candidate_existing_issue_id()
                    .is_some_and(|id| g.subject() == id))
    });

    if target.history_status() == HistoryStatus::MissingPreCutoffHistory
        || cand_missing_history
        || excluded_by_gap
    {
        let question = format!(
            "Recover archived pre-cutoff issue text for '{}' before evaluating '{}'.",
            target.provider_or_peer_scope(),
            target.consumer_issue_id()
        );
        return JimTargetQuestionOutcome {
            case_id: case.case_id().to_owned(),
            target_id: target.target_id().to_owned(),
            consumer_issue_id: target.consumer_issue_id().to_owned(),
            provider_or_peer_scope: target.provider_or_peer_scope().to_owned(),
            evidence_class: PreStartEvidenceClass::ExcludedMissingPreCutoffHistory,
            rule_id: RULE_CAP_INSUFFICIENT.to_owned(),
            pre_start_question: Some(question.clone()),
            prediction: Prediction::abstain(case.case_id(), target.target_id(), question),
        };
    }

    // 2. Existing pre-cutoff candidate issue relationship.
    if let Some(candidate_id) = target.candidate_existing_issue_id() {
        counters.pair_comparisons = counters.pair_comparisons.saturating_add(1);
        return classify_existing_issue_target(case, target, candidate_id, issues_by_id, ctx);
    }

    // 3. External or baseline capability question.
    counters.pair_comparisons = counters.pair_comparisons.saturating_add(1);
    classify_external_capability_target(case, target, gaps, ctx)
}

#[expect(
    clippy::too_many_lines,
    reason = "pre-start existing-issue disposition branches keep declared, independent, runtime-disjoint, and pair-relation paths explicit"
)]
fn classify_existing_issue_target(
    case: &CaseObservation,
    target: &EvaluationTarget,
    candidate_id: &str,
    issues_by_id: &BTreeMap<&str, &IssueSnapshot>,
    ctx: &CapabilityAuditContext<'_>,
) -> JimTargetQuestionOutcome {
    let consumer_snap = issues_by_id.get(target.consumer_issue_id()).copied();
    let candidate_snap = issues_by_id.get(candidate_id).copied();

    let consumer_ref = IssueRef::parse(target.consumer_issue_id());
    let candidate_ref = IssueRef::parse(candidate_id);
    let consumer_prof = consumer_ref.as_ref().and_then(|r| ctx.issue_by_ref(r));
    let candidate_prof = candidate_ref.as_ref().and_then(|r| ctx.issue_by_ref(r));

    let is_declared =
        consumer_snap.is_some_and(|cs| cs.declared_blocked_by().iter().any(|b| b == candidate_id));

    if is_declared {
        if candidate_snap.is_some_and(|cand| cand.state_at_cutoff() == IssueStateAtCutoff::Closed)
            && candidate_prof.is_none_or(|p| !p.provider_unavailable)
        {
            return JimTargetQuestionOutcome {
                case_id: case.case_id().to_owned(),
                target_id: target.target_id().to_owned(),
                consumer_issue_id: target.consumer_issue_id().to_owned(),
                provider_or_peer_scope: target.provider_or_peer_scope().to_owned(),
                evidence_class: PreStartEvidenceClass::SatisfiedBeforeCutoff,
                rule_id: RULE_CAP_SATISFIED.to_owned(),
                pre_start_question: None,
                prediction: Prediction::ready(case.case_id(), target.target_id()),
            };
        }
        if candidate_snap.is_some_and(|cand| cand.state_at_cutoff() == IssueStateAtCutoff::Open) {
            return JimTargetQuestionOutcome {
                case_id: case.case_id().to_owned(),
                target_id: target.target_id().to_owned(),
                consumer_issue_id: target.consumer_issue_id().to_owned(),
                provider_or_peer_scope: target.provider_or_peer_scope().to_owned(),
                evidence_class: PreStartEvidenceClass::DetectableFromPreStartContractGap,
                rule_id: RULE_CAP_MISSING_EDGE.to_owned(),
                pre_start_question: None,
                prediction: Prediction::hold(
                    case.case_id(),
                    target.target_id(),
                    DependencyDirection::ConsumerRequiresProvider,
                    Some(format!("open pre-cutoff declared blocker {candidate_id}")),
                ),
            };
        }
    }

    if let (Some(cons), Some(cand)) = (consumer_prof, candidate_prof) {
        // Explicit independence declaration on consumer mentioning candidate.
        let explicitly_independent = cons.clauses.iter().any(|cl| {
            cl.explicit_independent
                && cl
                    .excerpt
                    .to_ascii_lowercase()
                    .contains(&candidate_id.to_ascii_lowercase())
        });
        let runtime_disjoint = !cons.runtime_profiles.is_empty()
            && !cand.runtime_profiles.is_empty()
            && cons.runtime_profiles.is_disjoint(&cand.runtime_profiles);

        if !explicitly_independent && !runtime_disjoint {
            let relation = compare_pair_direction(
                &cons.evidence,
                &cons.known_ids,
                &cand.evidence,
                &cand.known_ids,
                ctx.frequencies(),
            );
            if matches!(relation, PairRelation::RightPrecedesLeft(_)) {
                if cand.issue.state == IssueState::Open {
                    return JimTargetQuestionOutcome {
                        case_id: case.case_id().to_owned(),
                        target_id: target.target_id().to_owned(),
                        consumer_issue_id: target.consumer_issue_id().to_owned(),
                        provider_or_peer_scope: target.provider_or_peer_scope().to_owned(),
                        evidence_class: PreStartEvidenceClass::DetectableFromPreStartContractGap,
                        rule_id: RULE_CAP_MISSING_EDGE.to_owned(),
                        pre_start_question: None,
                        prediction: Prediction::hold(
                            case.case_id(),
                            target.target_id(),
                            DependencyDirection::ConsumerRequiresProvider,
                            Some(format!("missing .blocked_by edge to {candidate_id}")),
                        ),
                    };
                }
                return JimTargetQuestionOutcome {
                    case_id: case.case_id().to_owned(),
                    target_id: target.target_id().to_owned(),
                    consumer_issue_id: target.consumer_issue_id().to_owned(),
                    provider_or_peer_scope: target.provider_or_peer_scope().to_owned(),
                    evidence_class: PreStartEvidenceClass::SatisfiedBeforeCutoff,
                    rule_id: RULE_CAP_SATISFIED.to_owned(),
                    pre_start_question: None,
                    prediction: Prediction::ready(case.case_id(), target.target_id()),
                };
            }
        }
    }

    JimTargetQuestionOutcome {
        case_id: case.case_id().to_owned(),
        target_id: target.target_id().to_owned(),
        consumer_issue_id: target.consumer_issue_id().to_owned(),
        provider_or_peer_scope: target.provider_or_peer_scope().to_owned(),
        evidence_class: PreStartEvidenceClass::IndependentAtCutoff,
        rule_id: RULE_CAP_SATISFIED.to_owned(),
        pre_start_question: None,
        prediction: Prediction::ready(case.case_id(), target.target_id()),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "external capability target evaluation keeps baseline matching, unarchived-gap abstention, and strict contract-gap hold paths explicit"
)]
fn classify_external_capability_target(
    case: &CaseObservation,
    target: &EvaluationTarget,
    gaps: &[&ObservationGap],
    ctx: &CapabilityAuditContext<'_>,
) -> JimTargetQuestionOutcome {
    let scope = target.provider_or_peer_scope();
    let scope_base = scope
        .split('@')
        .find(|part| !part.is_empty())
        .unwrap_or(scope);
    let scope_lower = if scope.starts_with('@') {
        scope.to_ascii_lowercase()
    } else {
        scope_base.to_ascii_lowercase()
    };
    let scope_short = scope_lower
        .rsplit('/')
        .next()
        .unwrap_or(&scope_lower)
        .to_owned();

    // Check which archived repository source observations actually witness `scope`.
    let matching_sources: Vec<_> = case
        .source_observations()
        .iter()
        .filter(|src| {
            let ex = src.excerpt().to_ascii_lowercase();
            let path = src.path().to_ascii_lowercase();
            ex.contains(&scope_lower) || ex.contains(&scope_short) || path.contains(&scope_short)
        })
        .collect();

    let consumer_prof =
        IssueRef::parse(target.consumer_issue_id()).and_then(|r| ctx.issue_by_ref(&r));

    // Also gather baseline capability clauses from consumer's Background/Approach that cite `scope`.
    let mut positive_baseline_tokens: BTreeSet<String> = BTreeSet::new();
    let mut has_contract_limitation_evidence = false;

    for src in &matching_sources {
        let lower = src.excerpt().to_ascii_lowercase();
        if lower.contains("trusted_runtime")
            || lower.contains("committed edits only")
            || lower.contains("cannot establish")
        {
            has_contract_limitation_evidence = true;
        }
        extend_expanded_stems(&mut positive_baseline_tokens, src.excerpt());
    }

    if let Some(cons) = consumer_prof {
        for cl in &cons.clauses {
            let lower = cl.excerpt.to_ascii_lowercase();
            if lower.contains("missing upstream capability")
                || lower.contains("keep implementation on hold")
                || lower.contains("cannot establish")
                || lower.contains("committed edits only")
            {
                has_contract_limitation_evidence = true;
            }
            if matches!(cl.field, SectionField::Background | SectionField::Approach)
                && !lower.contains("cannot establish")
                && !lower.contains("committed edits only")
            {
                extend_expanded_stems(&mut positive_baseline_tokens, &cl.excerpt);
            }
        }
    }

    // If zero archived source observations witness this upstream package/scope AND an
    // `AbstentionPermitted` observation gap covers it, abstain with a concrete pre-start question!
    let matching_abstention_gap = gaps.iter().copied().find(|g| {
        g.scoring_impact() == GapScoringImpact::AbstentionPermitted
            && g.subject().to_ascii_lowercase().contains(&scope_lower)
    });

    if matching_sources.is_empty()
        && let Some(gap) = matching_abstention_gap
    {
        let question = format!(
            "Inspect unarchived upstream {} source before starting {} to verify: {} ({})",
            scope,
            target.consumer_issue_id(),
            target.capability_question(),
            gap.reason()
        );
        return JimTargetQuestionOutcome {
            case_id: case.case_id().to_owned(),
            target_id: target.target_id().to_owned(),
            consumer_issue_id: target.consumer_issue_id().to_owned(),
            provider_or_peer_scope: scope.to_owned(),
            evidence_class: PreStartEvidenceClass::AbstainedRequiresUnarchivedUpstreamSource,
            rule_id: RULE_CAP_INSUFFICIENT.to_owned(),
            pre_start_question: Some(question.clone()),
            prediction: Prediction::abstain(case.case_id(), target.target_id(), question),
        };
    }

    // Otherwise compare the capability question's required stems and strict contract qualifiers
    // against positive baseline tokens and explicit contract-limitation evidence.
    let q_tokens = extract_question_stems(target.capability_question());
    let strict_qualifiers = extract_strict_boundary_qualifiers(target.capability_question());
    let unmet_strict: Vec<String> = strict_qualifiers
        .into_iter()
        .filter(|qual| !positive_baseline_tokens.contains(qual))
        .collect();

    let shared_count = q_tokens
        .iter()
        .filter(|qt| token_satisfied_by_baseline(qt, &positive_baseline_tokens))
        .count();
    if unmet_strict.is_empty() && !q_tokens.is_empty() && shared_count * 2 >= q_tokens.len() {
        return JimTargetQuestionOutcome {
            case_id: case.case_id().to_owned(),
            target_id: target.target_id().to_owned(),
            consumer_issue_id: target.consumer_issue_id().to_owned(),
            provider_or_peer_scope: scope.to_owned(),
            evidence_class: PreStartEvidenceClass::SatisfiedBeforeCutoff,
            rule_id: RULE_CAP_SATISFIED.to_owned(),
            pre_start_question: None,
            prediction: Prediction::ready(case.case_id(), target.target_id()),
        };
    }

    if !unmet_strict.is_empty() && has_contract_limitation_evidence {
        let note = format!(
            "Pre-cutoff contract gap on {scope}: required qualifiers [{}] are absent from pinned baseline interfaces and open issues.",
            unmet_strict.join(", ")
        );
        return JimTargetQuestionOutcome {
            case_id: case.case_id().to_owned(),
            target_id: target.target_id().to_owned(),
            consumer_issue_id: target.consumer_issue_id().to_owned(),
            provider_or_peer_scope: scope.to_owned(),
            evidence_class: PreStartEvidenceClass::DetectableFromPreStartContractGap,
            rule_id: RULE_CAP_NO_PROVIDER.to_owned(),
            pre_start_question: Some(target.capability_question().to_owned()),
            prediction: Prediction::hold(
                case.case_id(),
                target.target_id(),
                DependencyDirection::ConsumerRequiresProvider,
                Some(note),
            ),
        };
    }

    if let Some(gap) = matching_abstention_gap {
        let question = format!(
            "Verify upstream {} contract before starting {}: {} ({})",
            scope,
            target.consumer_issue_id(),
            target.capability_question(),
            gap.reason()
        );
        return JimTargetQuestionOutcome {
            case_id: case.case_id().to_owned(),
            target_id: target.target_id().to_owned(),
            consumer_issue_id: target.consumer_issue_id().to_owned(),
            provider_or_peer_scope: scope.to_owned(),
            evidence_class: PreStartEvidenceClass::AbstainedRequiresUnarchivedUpstreamSource,
            rule_id: RULE_CAP_INSUFFICIENT.to_owned(),
            pre_start_question: Some(question.clone()),
            prediction: Prediction::abstain(case.case_id(), target.target_id(), question),
        };
    }

    JimTargetQuestionOutcome {
        case_id: case.case_id().to_owned(),
        target_id: target.target_id().to_owned(),
        consumer_issue_id: target.consumer_issue_id().to_owned(),
        provider_or_peer_scope: scope.to_owned(),
        evidence_class: PreStartEvidenceClass::SatisfiedBeforeCutoff,
        rule_id: RULE_CAP_SATISFIED.to_owned(),
        pre_start_question: None,
        prediction: Prediction::ready(case.case_id(), target.target_id()),
    }
}

fn extend_expanded_stems(into: &mut BTreeSet<String>, text: &str) {
    for tok in analyze_clause_tokens(text).constructive {
        if tok.contains('-') {
            for part in tok.split('-') {
                if let Some(stem) = normalize_content_word(part) {
                    into.insert(stem);
                }
            }
        }
        into.insert(tok);
    }
}

fn token_satisfied_by_baseline(query_tok: &str, baseline_tokens: &BTreeSet<String>) -> bool {
    if baseline_tokens.contains(query_tok) {
        return true;
    }
    // Match 7+ char hex commit prefixes against full 40-char commit OIDs.
    if query_tok.len() >= 7
        && query_tok.chars().all(|c| c.is_ascii_hexdigit())
        && baseline_tokens
            .iter()
            .any(|bt| bt.len() >= query_tok.len() && bt.starts_with(query_tok))
    {
        return true;
    }
    false
}

fn extract_question_stems(question: &str) -> BTreeSet<String> {
    let mut raw_stems = BTreeSet::new();
    extend_expanded_stems(&mut raw_stems, question);
    raw_stems
        .into_iter()
        .filter(|tok| {
            !tok.contains('-')
                && !matches!(
                    tok.as_str(),
                    "doe"
                        | "did"
                        | "target"
                        | "pinned"
                        | "dependenc"
                        | "expos"
                        | "alreadi"
                        | "suppli"
                        | "preserv"
                        | "requir"
                        | "befor"
                        | "cutoff"
                        | "revis"
                        | "raw"
                        | "wide"
                        | "per"
                )
        })
        .collect()
}

fn extract_strict_boundary_qualifiers(question: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for raw in question.split(|c: char| !c.is_alphanumeric() && c != '-') {
        let lower = raw.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "authorized"
                | "public"
                | "single-buffer-scoped"
                | "buffer-scoped"
                | "synchronous"
                | "hidpi"
        ) && let Some(stem) = normalize_content_word(&lower)
        {
            out.insert(stem);
        }
    }
    out
}
