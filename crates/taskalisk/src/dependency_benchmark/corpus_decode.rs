//! Bounded JSON decoding and structural validation for `observations.json`.
//!
//! This module owns parsing untrusted `observations.json` text into validated
//! [`super::corpus::ObservationCorpus`] values.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::corpus::{
    CaseObservation, EvaluationTarget, EvidenceOrigin, GapScoringImpact, HistoryStatus,
    IssueHistory, IssueRevisionSource, IssueSnapshot, IssueStateAtCutoff, MAX_CASES,
    MAX_CORPUS_BYTES, MAX_ITEMS_PER_CASE, OBSERVATIONS_SCHEMA_VERSION, ObservationCorpus,
    ObservationGap, SourceKind, SourceObservation,
};
use super::decode_error::CorpusDecodeError;
use super::timestamp::UtcTimestamp;
use crate::sha256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawObservationCorpus {
    schema_version: String,
    cases: Vec<RawCaseObservation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCaseObservation {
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
    issues: Vec<RawIssueSnapshot>,
    source_observations: Vec<RawSourceObservation>,
    evaluation_targets: Vec<RawEvaluationTarget>,
    observation_gaps: Vec<RawObservationGap>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIssueSnapshot {
    issue_id: String,
    observed_slug_at_cutoff: String,
    evidence_origin: EvidenceOrigin,
    history_status: HistoryStatus,
    state_at_cutoff: IssueStateAtCutoff,
    closed_at: Option<UtcTimestamp>,
    revision_source: IssueRevisionSource,
    created_at: Option<UtcTimestamp>,
    revision_observed_at: Option<UtcTimestamp>,
    first_referenced_at: Option<UtcTimestamp>,
    first_referenced_by: Option<String>,
    revision_sha256: Option<String>,
    declared_blocked_by: Vec<String>,
    title: Option<String>,
    body_markdown: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSourceObservation {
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEvaluationTarget {
    target_id: String,
    consumer_issue_id: String,
    candidate_existing_issue_id: Option<String>,
    provider_or_peer_scope: String,
    capability_question: String,
    shared_vocabulary: Vec<String>,
    evidence_origin: EvidenceOrigin,
    history_status: HistoryStatus,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawObservationGap {
    gap_id: String,
    subject: String,
    reason: String,
    scoring_impact: GapScoringImpact,
}

pub(super) const fn check_byte_limit(raw_json: &str) -> Result<(), CorpusDecodeError> {
    if raw_json.len() > MAX_CORPUS_BYTES {
        Err(CorpusDecodeError::InputTooLarge {
            observed_bytes: raw_json.len(),
            limit_bytes: MAX_CORPUS_BYTES,
        })
    } else {
        Ok(())
    }
}

pub(super) const fn check_cardinality(
    collection: &'static str,
    observed: usize,
    max: usize,
) -> Result<(), CorpusDecodeError> {
    if observed == 0 || observed > max {
        Err(CorpusDecodeError::CollectionCardinality {
            collection,
            observed,
            max,
        })
    } else {
        Ok(())
    }
}

pub(super) fn decode_observation_corpus(
    raw_json: &str,
) -> Result<ObservationCorpus, CorpusDecodeError> {
    check_byte_limit(raw_json)?;
    let raw: RawObservationCorpus =
        serde_json::from_str(raw_json).map_err(CorpusDecodeError::Json)?;
    if raw.schema_version != OBSERVATIONS_SCHEMA_VERSION {
        return Err(CorpusDecodeError::UnsupportedSchemaVersion {
            expected: OBSERVATIONS_SCHEMA_VERSION,
            observed: raw.schema_version,
        });
    }
    check_cardinality("cases", raw.cases.len(), MAX_CASES)?;
    let mut seen_cases = BTreeSet::new();
    let mut cases = Vec::with_capacity(raw.cases.len());
    for raw_case in raw.cases {
        if !seen_cases.insert(raw_case.case_id.clone()) {
            return Err(CorpusDecodeError::DuplicateIdentifier {
                kind: "case_id",
                id: raw_case.case_id,
            });
        }
        cases.push(validate_case_observation(raw_case)?);
    }
    Ok(ObservationCorpus::new(cases))
}

fn validate_lower_hex(
    case_id: &str,
    field: &'static str,
    expected_hex_len: usize,
    value: &str,
) -> Result<(), CorpusDecodeError> {
    if value.len() == expected_hex_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        Ok(())
    } else {
        Err(CorpusDecodeError::InvalidHexIdentity {
            case_id: case_id.to_owned(),
            field,
            expected_hex_len,
            observed: value.to_owned(),
        })
    }
}

fn validate_case_observation(
    raw: RawCaseObservation,
) -> Result<CaseObservation, CorpusDecodeError> {
    let case_id = raw.case_id;
    validate_lower_hex(&case_id, "work_start_commit", 40, &raw.work_start_commit)?;
    validate_lower_hex(&case_id, "base_commit", 40, &raw.base_commit)?;
    let issues = validate_case_issues(&case_id, raw.issues)?;
    let source_observations = validate_source_observations(&case_id, raw.source_observations)?;
    let evaluation_targets = validate_evaluation_targets(raw.evaluation_targets)?;
    let observation_gaps = validate_observation_gaps(raw.observation_gaps)?;

    Ok(CaseObservation::new(
        case_id,
        raw.repository,
        raw.stalled_pull_request,
        raw.primary_issue_id,
        raw.cutoff_at,
        raw.work_started_at,
        raw.work_start_commit,
        raw.pr_created_at,
        raw.base_commit,
        raw.base_committed_at,
        issues,
        source_observations,
        evaluation_targets,
        observation_gaps,
    ))
}

fn validate_case_issues(
    case_id: &str,
    raw_issues: Vec<RawIssueSnapshot>,
) -> Result<Vec<IssueSnapshot>, CorpusDecodeError> {
    check_cardinality("case.issues", raw_issues.len(), MAX_ITEMS_PER_CASE)?;
    let mut seen_issues = BTreeSet::new();
    let mut slug_to_canonical_lower: BTreeMap<String, String> = BTreeMap::new();
    let mut issues = Vec::with_capacity(raw_issues.len());
    for raw_issue in raw_issues {
        if !seen_issues.insert(raw_issue.issue_id.clone()) {
            return Err(CorpusDecodeError::DuplicateIdentifier {
                kind: "issue_id",
                id: raw_issue.issue_id,
            });
        }
        let canon_lower = raw_issue.issue_id.to_ascii_lowercase();
        for alias_lower in [
            canon_lower.clone(),
            raw_issue.observed_slug_at_cutoff.to_ascii_lowercase(),
        ] {
            if let Some(existing_canon) = slug_to_canonical_lower.get(&alias_lower) {
                if existing_canon != &canon_lower {
                    return Err(CorpusDecodeError::DuplicateIdentifier {
                        kind: "issue_alias",
                        id: alias_lower,
                    });
                }
            } else {
                slug_to_canonical_lower.insert(alias_lower, canon_lower.clone());
            }
        }
        issues.push(validate_issue_snapshot(case_id, raw_issue)?);
    }
    Ok(issues)
}

fn validate_source_observations(
    case_id: &str,
    raw_observations: Vec<RawSourceObservation>,
) -> Result<Vec<SourceObservation>, CorpusDecodeError> {
    check_cardinality(
        "case.source_observations",
        raw_observations.len(),
        MAX_ITEMS_PER_CASE,
    )?;
    let mut seen_obs = BTreeSet::new();
    let mut source_observations = Vec::with_capacity(raw_observations.len());
    for raw_obs in raw_observations {
        if !seen_obs.insert(raw_obs.observation_id.clone()) {
            return Err(CorpusDecodeError::DuplicateIdentifier {
                kind: "observation_id",
                id: raw_obs.observation_id,
            });
        }
        validate_lower_hex(case_id, "source_observation.commit", 40, &raw_obs.commit)?;
        validate_lower_hex(
            case_id,
            "source_observation.blob_sha256",
            64,
            &raw_obs.blob_sha256,
        )?;
        let observed_sha = sha256::hex(raw_obs.excerpt.as_bytes());
        if observed_sha != raw_obs.excerpt_sha256 {
            return Err(CorpusDecodeError::DigestMismatch {
                case_id: case_id.to_owned(),
                subject: raw_obs.observation_id,
                declared: raw_obs.excerpt_sha256,
                observed: observed_sha,
            });
        }
        source_observations.push(SourceObservation::new(
            raw_obs.observation_id,
            raw_obs.evidence_origin,
            raw_obs.source_kind,
            raw_obs.repository,
            raw_obs.commit,
            raw_obs.path,
            raw_obs.observed_at,
            raw_obs.blob_sha256,
            raw_obs.excerpt,
            raw_obs.excerpt_sha256,
        ));
    }
    Ok(source_observations)
}

fn validate_evaluation_targets(
    raw_targets: Vec<RawEvaluationTarget>,
) -> Result<Vec<EvaluationTarget>, CorpusDecodeError> {
    check_cardinality(
        "case.evaluation_targets",
        raw_targets.len(),
        MAX_ITEMS_PER_CASE,
    )?;
    let mut seen_targets = BTreeSet::new();
    let mut evaluation_targets = Vec::with_capacity(raw_targets.len());
    for raw_target in raw_targets {
        if !seen_targets.insert(raw_target.target_id.clone()) {
            return Err(CorpusDecodeError::DuplicateIdentifier {
                kind: "target_id",
                id: raw_target.target_id,
            });
        }
        check_cardinality(
            "target.shared_vocabulary",
            raw_target.shared_vocabulary.len(),
            MAX_ITEMS_PER_CASE,
        )?;
        evaluation_targets.push(EvaluationTarget::new(
            raw_target.target_id,
            raw_target.consumer_issue_id,
            raw_target.candidate_existing_issue_id,
            raw_target.provider_or_peer_scope,
            raw_target.capability_question,
            raw_target.shared_vocabulary,
            raw_target.evidence_origin,
            raw_target.history_status,
        ));
    }
    Ok(evaluation_targets)
}

fn validate_observation_gaps(
    raw_gaps: Vec<RawObservationGap>,
) -> Result<Vec<ObservationGap>, CorpusDecodeError> {
    check_cardinality("case.observation_gaps", raw_gaps.len(), MAX_ITEMS_PER_CASE)?;
    let mut seen_gaps = BTreeSet::new();
    let mut observation_gaps = Vec::with_capacity(raw_gaps.len());
    for raw_gap in raw_gaps {
        if !seen_gaps.insert(raw_gap.gap_id.clone()) {
            return Err(CorpusDecodeError::DuplicateIdentifier {
                kind: "gap_id",
                id: raw_gap.gap_id,
            });
        }
        observation_gaps.push(ObservationGap::new(
            raw_gap.gap_id,
            raw_gap.subject,
            raw_gap.reason,
            raw_gap.scoring_impact,
        ));
    }
    Ok(observation_gaps)
}

fn validate_issue_snapshot(
    case_id: &str,
    raw: RawIssueSnapshot,
) -> Result<IssueSnapshot, CorpusDecodeError> {
    let bad = |reason: &'static str| CorpusDecodeError::InvalidIssueHistoryRepresentation {
        case_id: case_id.to_owned(),
        issue_id: raw.issue_id.clone(),
        reason,
    };

    match (raw.state_at_cutoff, raw.closed_at) {
        (IssueStateAtCutoff::Closed, None) => {
            return Err(bad("closed state_at_cutoff requires closed_at"));
        }
        (IssueStateAtCutoff::Open | IssueStateAtCutoff::Unknown, Some(_)) => {
            return Err(bad("non-closed state_at_cutoff forbids closed_at"));
        }
        (IssueStateAtCutoff::Closed, Some(_))
        | (IssueStateAtCutoff::Open | IssueStateAtCutoff::Unknown, None) => {}
    }

    let history = match raw.history_status {
        HistoryStatus::VerifiedPreCutoff => {
            if raw.first_referenced_at.is_some() || raw.first_referenced_by.is_some() {
                return Err(bad(
                    "verified_pre_cutoff forbids first_referenced_at and first_referenced_by",
                ));
            }
            let created_at = raw
                .created_at
                .ok_or_else(|| bad("verified_pre_cutoff requires created_at"))?;
            let revision_observed_at = raw
                .revision_observed_at
                .ok_or_else(|| bad("verified_pre_cutoff requires revision_observed_at"))?;
            let revision_sha256 = raw
                .revision_sha256
                .ok_or_else(|| bad("verified_pre_cutoff requires revision_sha256"))?;
            let title = raw
                .title
                .ok_or_else(|| bad("verified_pre_cutoff requires title"))?;
            let body_markdown = raw
                .body_markdown
                .ok_or_else(|| bad("verified_pre_cutoff requires body_markdown"))?;
            let observed_sha = sha256::hex(body_markdown.as_bytes());
            if observed_sha != revision_sha256 {
                return Err(CorpusDecodeError::DigestMismatch {
                    case_id: case_id.to_owned(),
                    subject: raw.issue_id,
                    declared: revision_sha256,
                    observed: observed_sha,
                });
            }
            IssueHistory::VerifiedPreCutoff {
                created_at,
                revision_observed_at,
                revision_sha256,
                title,
                body_markdown,
            }
        }
        HistoryStatus::MissingPreCutoffHistory => {
            if raw.body_markdown.is_some()
                || raw.revision_sha256.is_some()
                || raw.created_at.is_some()
                || raw.revision_observed_at.is_some()
                || raw.title.is_some()
            {
                return Err(bad(
                    "missing_pre_cutoff_history forbids created_at, revision_observed_at, revision_sha256, title, and body_markdown",
                ));
            }
            let first_referenced_at = raw
                .first_referenced_at
                .ok_or_else(|| bad("missing_pre_cutoff_history requires first_referenced_at"))?;
            let first_referenced_by = raw
                .first_referenced_by
                .ok_or_else(|| bad("missing_pre_cutoff_history requires first_referenced_by"))?;
            IssueHistory::MissingPreCutoffHistory {
                first_referenced_at,
                first_referenced_by,
            }
        }
    };

    Ok(IssueSnapshot::new(
        raw.issue_id,
        raw.observed_slug_at_cutoff,
        raw.evidence_origin,
        raw.state_at_cutoff,
        raw.closed_at,
        raw.revision_source,
        raw.declared_blocked_by,
        history,
    ))
}
