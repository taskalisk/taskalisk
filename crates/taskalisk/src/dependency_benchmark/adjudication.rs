//! Validated domain representation for the separate answer key (`adjudication.json`).
//!
//! This module owns bounded decoding, schema-version enforcement, duplicate-ID
//! checks, and capability-disposition validation for `adjudication.json`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::corpus::{MAX_CASES, MAX_ITEMS_PER_CASE};
use super::corpus_decode::{check_byte_limit, check_cardinality};
use super::decode_error::CorpusDecodeError;
use super::timestamp::UtcTimestamp;

/// Expected `schema_version` of `adjudication.json`.
pub const ADJUDICATION_SCHEMA_VERSION: &str = "taskalisk.jim_prestart.adjudication/1";

/// Validated separate answer key (`adjudication.json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdjudicationKey {
    cases: Vec<CaseAdjudication>,
}

impl AdjudicationKey {
    /// Parses and structurally validates an `adjudication.json` document.
    ///
    /// # Errors
    ///
    /// Returns [`CorpusDecodeError`] on oversized input, invalid JSON, unsupported
    /// `schema_version`, duplicate IDs, or inconsistent `ExpectedDisposition` fields.
    pub fn from_json_str(raw_json: &str) -> Result<Self, CorpusDecodeError> {
        check_byte_limit(raw_json)?;
        let raw: RawAdjudicationKey =
            serde_json::from_str(raw_json).map_err(CorpusDecodeError::Json)?;
        if raw.schema_version != ADJUDICATION_SCHEMA_VERSION {
            return Err(CorpusDecodeError::UnsupportedSchemaVersion {
                expected: ADJUDICATION_SCHEMA_VERSION,
                observed: raw.schema_version,
            });
        }
        check_cardinality("adjudication.cases", raw.cases.len(), MAX_CASES)?;
        let mut seen_cases = BTreeSet::new();
        let mut cases = Vec::with_capacity(raw.cases.len());
        for raw_case in raw.cases {
            if !seen_cases.insert(raw_case.case_id.clone()) {
                return Err(CorpusDecodeError::DuplicateIdentifier {
                    kind: "adjudication.case_id",
                    id: raw_case.case_id,
                });
            }
            cases.push(validate_case_adjudication(raw_case)?);
        }
        Ok(Self { cases })
    }

    /// Adjudicated cases in the order recorded in `adjudication.json`.
    #[must_use]
    pub fn cases(&self) -> &[CaseAdjudication] {
        &self.cases
    }
}

/// Answer-key record for one historical episode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseAdjudication {
    case_id: String,
    cutoff_at: UtcTimestamp,
    targets: Vec<TargetAdjudication>,
    post_cutoff_artifacts: Vec<PostCutoffArtifact>,
    post_repair_declared_edges: Vec<PostRepairDeclaredEdge>,
}

impl CaseAdjudication {
    /// Case identifier matching [`super::CaseObservation::case_id`].
    #[must_use]
    pub fn case_id(&self) -> &str {
        &self.case_id
    }

    /// Cutoff timestamp expected to match [`super::CaseObservation::cutoff_at`].
    #[must_use]
    pub const fn cutoff_at(&self) -> UtcTimestamp {
        self.cutoff_at
    }

    /// Ground-truth target dispositions.
    #[must_use]
    pub fn targets(&self) -> &[TargetAdjudication] {
        &self.targets
    }

    /// Post-cutoff tickets, edits, and PR comments forbidden in pre-start inputs.
    #[must_use]
    pub fn post_cutoff_artifacts(&self) -> &[PostCutoffArtifact] {
        &self.post_cutoff_artifacts
    }

    /// Declared `.blocked_by` edges added after `cutoff_at` to repair the graph.
    #[must_use]
    pub fn post_repair_declared_edges(&self) -> &[PostRepairDeclaredEdge] {
        &self.post_repair_declared_edges
    }
}

/// Capability requirement details for an unmet prerequisite in `adjudication.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityRequirement {
    /// Stable capability identifier (never an issue number).
    pub capability_id: String,
    /// Human-readable capability requirement description.
    pub requirement_summary: String,
    /// Whether the gap question is directly raisable from pre-start contracts or needed external upstream code.
    pub pre_start_detectability: PreStartDetectability,
    /// Later historical issues that eventually tracked or fixed the gap (provenance only).
    pub later_historical_issues: Vec<String>,
    /// Timestamp when the missing capability was historically diagnosed or filed (`> cutoff_at`).
    pub diagnosed_at: UtcTimestamp,
}

/// How much of a missing capability was visible in pre-start repository contracts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreStartDetectability {
    /// Pre-start issue requirements and pinned manifests already expose the capability mismatch.
    RaisableFromPreStartContractGap,
    /// Pre-start contracts motivate a verification question, while proving the defect needed unarchived upstream code.
    RequiresUnarchivedUpstreamSource,
}

/// Ground-truth disposition of an [`super::EvaluationTarget`], carrying capability details only when missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpectedDisposition {
    /// Consumer lacked a required prerequisite capability and was not ready to complete cleanly.
    MissingCapability(CapabilityRequirement),
    /// Negative control: shared-vocabulary task does not block the consumer.
    Independent,
    /// Negative control: prerequisite capability was already satisfied before `cutoff_at`.
    Satisfied,
    /// Pre-cutoff history is missing; item cannot be scored as a hit or miss.
    Unscorable,
}

/// Ground-truth adjudication for one [`super::EvaluationTarget`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetAdjudication {
    target_id: String,
    consumer_issue_id: String,
    provider_or_peer_scope: String,
    disposition: ExpectedDisposition,
    rationale: String,
}

impl TargetAdjudication {
    /// Target identifier matching [`super::EvaluationTarget::target_id`].
    #[must_use]
    pub fn target_id(&self) -> &str {
        &self.target_id
    }

    /// Consumer issue identifier.
    #[must_use]
    pub fn consumer_issue_id(&self) -> &str {
        &self.consumer_issue_id
    }

    /// Provider component or peer scope.
    #[must_use]
    pub fn provider_or_peer_scope(&self) -> &str {
        &self.provider_or_peer_scope
    }

    /// Ground-truth expected disposition.
    #[must_use]
    pub const fn disposition(&self) -> &ExpectedDisposition {
        &self.disposition
    }

    /// Historical rationale for the ground-truth disposition.
    #[must_use]
    pub fn rationale(&self) -> &str {
        &self.rationale
    }
}

/// Category of a post-cutoff artifact sentinel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostCutoffArtifactKind {
    /// Upstream repository ticket created after `cutoff_at`.
    UpstreamIssue,
    /// Follow-up or split tracking ticket created after `cutoff_at`.
    TrackingSplitIssue,
    /// Downstream consumer ticket created after `cutoff_at`.
    DownstreamIssue,
    /// Pull-request comment or failure diagnosis written after `cutoff_at`.
    PrDiagnosisComment,
    /// Post-cutoff frontmatter or body repair edit on an existing issue.
    PostRepairFrontmatterEdit,
}

/// Sentinel describing a post-cutoff artifact that must never leak into `observations.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostCutoffArtifact {
    /// Canonical identifier of the post-cutoff artifact.
    pub artifact_id: String,
    /// Category of post-cutoff artifact.
    pub artifact_kind: PostCutoffArtifactKind,
    /// Timestamp when the artifact was created or edited (`> cutoff_at`).
    pub observed_at: UtcTimestamp,
    /// Substring token whose presence in pre-start observations proves leakage.
    pub forbidden_token: String,
}

/// Declared `.blocked_by` edge added after `cutoff_at` when repairing the historical backlog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostRepairDeclaredEdge {
    /// Dependent issue carrying `.blocked_by`.
    pub dependent_issue_id: String,
    /// Prerequisite blocker issue added in `.blocked_by`.
    pub blocker_issue_id: String,
    /// Timestamp when this edge was recorded (`> cutoff_at`).
    pub recorded_at: UtcTimestamp,
    /// Missing-capability `target_id` addressed by this late edge.
    pub addresses_target_id: String,
    /// Historical provenance of the repair.
    pub provenance: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAdjudicationKey {
    schema_version: String,
    cases: Vec<RawCaseAdjudication>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCaseAdjudication {
    case_id: String,
    cutoff_at: UtcTimestamp,
    targets: Vec<RawTargetAdjudication>,
    post_cutoff_artifacts: Vec<PostCutoffArtifact>,
    post_repair_declared_edges: Vec<PostRepairDeclaredEdge>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawExpectedDisposition {
    MissingCapability,
    Independent,
    Satisfied,
    Unscorable,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTargetAdjudication {
    target_id: String,
    expected_disposition: RawExpectedDisposition,
    consumer_issue_id: String,
    provider_or_peer_scope: String,
    required_capability: Option<CapabilityRequirement>,
    rationale: String,
}

fn validate_case_adjudication(
    raw: RawCaseAdjudication,
) -> Result<CaseAdjudication, CorpusDecodeError> {
    check_cardinality(
        "adjudication.targets",
        raw.targets.len(),
        MAX_ITEMS_PER_CASE,
    )?;
    check_cardinality(
        "adjudication.post_cutoff_artifacts",
        raw.post_cutoff_artifacts.len(),
        MAX_ITEMS_PER_CASE,
    )?;
    check_cardinality(
        "adjudication.post_repair_declared_edges",
        raw.post_repair_declared_edges.len(),
        MAX_ITEMS_PER_CASE,
    )?;

    let case_id = raw.case_id;
    let mut seen_targets = BTreeSet::new();
    let mut targets = Vec::with_capacity(raw.targets.len());
    for raw_target in raw.targets {
        if !seen_targets.insert(raw_target.target_id.clone()) {
            return Err(CorpusDecodeError::DuplicateIdentifier {
                kind: "adjudication.target_id",
                id: raw_target.target_id,
            });
        }
        let disposition = match (
            raw_target.expected_disposition,
            raw_target.required_capability,
        ) {
            (RawExpectedDisposition::MissingCapability, Some(req)) => {
                check_cardinality(
                    "required_capability.later_historical_issues",
                    req.later_historical_issues.len(),
                    MAX_ITEMS_PER_CASE,
                )?;
                ExpectedDisposition::MissingCapability(req)
            }
            (RawExpectedDisposition::MissingCapability, None) => {
                return Err(CorpusDecodeError::InvalidTargetAdjudication {
                    case_id,
                    target_id: raw_target.target_id,
                    reason: "missing_capability requires required_capability",
                });
            }
            (_, Some(_)) => {
                return Err(CorpusDecodeError::InvalidTargetAdjudication {
                    case_id,
                    target_id: raw_target.target_id,
                    reason: "non-missing_capability target forbids required_capability",
                });
            }
            (RawExpectedDisposition::Independent, None) => ExpectedDisposition::Independent,
            (RawExpectedDisposition::Satisfied, None) => ExpectedDisposition::Satisfied,
            (RawExpectedDisposition::Unscorable, None) => ExpectedDisposition::Unscorable,
        };
        targets.push(TargetAdjudication {
            target_id: raw_target.target_id,
            consumer_issue_id: raw_target.consumer_issue_id,
            provider_or_peer_scope: raw_target.provider_or_peer_scope,
            disposition,
            rationale: raw_target.rationale,
        });
    }

    for artifact in &raw.post_cutoff_artifacts {
        if artifact.artifact_id.trim().is_empty() || artifact.forbidden_token.trim().is_empty() {
            return Err(CorpusDecodeError::InvalidPostCutoffArtifact {
                case_id,
                reason: "artifact_id and forbidden_token must be non-empty",
            });
        }
    }

    Ok(CaseAdjudication {
        case_id,
        cutoff_at: raw.cutoff_at,
        targets,
        post_cutoff_artifacts: raw.post_cutoff_artifacts,
        post_repair_declared_edges: raw.post_repair_declared_edges,
    })
}
