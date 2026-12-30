//! Structural and cryptographic decode errors for offline benchmark fixtures.
//!
//! This module owns [`CorpusDecodeError`] returned by [`super::ObservationCorpus::from_json_str`]
//! and [`super::AdjudicationKey::from_json_str`].

use std::fmt;

/// Structural or cryptographic validation error while decoding a benchmark fixture.
#[derive(Debug)]
pub enum CorpusDecodeError {
    /// Input exceeded [`super::MAX_CORPUS_BYTES`].
    InputTooLarge {
        /// Observed byte length.
        observed_bytes: usize,
        /// Configured byte limit.
        limit_bytes: usize,
    },
    /// JSON syntax or field type error.
    Json(serde_json::Error),
    /// `schema_version` did not match the supported version string.
    UnsupportedSchemaVersion {
        /// Expected version string.
        expected: &'static str,
        /// Observed version string.
        observed: String,
    },
    /// Required collection was empty or exceeded [`super::MAX_CASES`] / [`super::MAX_ITEMS_PER_CASE`].
    CollectionCardinality {
        /// Collection path.
        collection: &'static str,
        /// Observed element count.
        observed: usize,
        /// Maximum permitted count.
        max: usize,
    },
    /// Duplicate identifier within a case or corpus.
    DuplicateIdentifier {
        /// Domain kind (`case_id`, `issue_id`, `observation_id`, `target_id`, `gap_id`).
        kind: &'static str,
        /// Duplicate identifier value.
        id: String,
    },
    /// `history_status` and optional fields disagreed on an issue snapshot.
    InvalidIssueHistoryRepresentation {
        /// Case identifier.
        case_id: String,
        /// Issue identifier.
        issue_id: String,
        /// Explanation of the missing or forbidden field.
        reason: &'static str,
    },
    /// `expected_disposition` and `required_capability` disagreed in `adjudication.json`.
    InvalidTargetAdjudication {
        /// Case identifier.
        case_id: String,
        /// Target identifier.
        target_id: String,
        /// Explanation of the mismatch.
        reason: &'static str,
    },
    /// A `post_cutoff_artifacts` sentinel had an empty `artifact_id` or `forbidden_token`.
    InvalidPostCutoffArtifact {
        /// Case identifier.
        case_id: String,
        /// Explanation of the invalid sentinel field.
        reason: &'static str,
    },
    /// Recomputed SHA-256 digest did not match the recorded digest.
    DigestMismatch {
        /// Case identifier.
        case_id: String,
        /// Subject (`issue_id` or `observation_id`).
        subject: String,
        /// Declared 64-character hex digest.
        declared: String,
        /// Recomputed 64-character hex digest.
        observed: String,
    },
    /// Commit or blob digest field violated its fixed-length lowercase hexadecimal contract.
    InvalidHexIdentity {
        /// Case identifier.
        case_id: String,
        /// Field name (`work_start_commit`, `base_commit`, `source_observation.commit`, `source_observation.blob_sha256`).
        field: &'static str,
        /// Required hexadecimal character length (`40` or `64`).
        expected_hex_len: usize,
        /// Observed invalid string.
        observed: String,
    },
}

impl fmt::Display for CorpusDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLarge {
                observed_bytes,
                limit_bytes,
            } => write!(
                f,
                "fixture length {observed_bytes} bytes exceeds limit {limit_bytes} bytes"
            ),
            Self::Json(err) => write!(f, "failed to decode fixture JSON: {err}"),
            Self::UnsupportedSchemaVersion { expected, observed } => {
                write!(
                    f,
                    "expected schema_version {expected:?}, observed {observed:?}"
                )
            }
            Self::CollectionCardinality {
                collection,
                observed,
                max,
            } => write!(
                f,
                "collection {collection} count {observed} outside 1..={max}"
            ),
            Self::DuplicateIdentifier { kind, id } => {
                write!(f, "duplicate {kind}: {id}")
            }
            Self::InvalidIssueHistoryRepresentation {
                case_id,
                issue_id,
                reason,
            } => write!(
                f,
                "case {case_id} issue {issue_id} invalid history fields: {reason}"
            ),
            Self::InvalidTargetAdjudication {
                case_id,
                target_id,
                reason,
            } => write!(
                f,
                "case {case_id} target {target_id} invalid adjudication: {reason}"
            ),
            Self::InvalidPostCutoffArtifact { case_id, reason } => {
                write!(
                    f,
                    "case {case_id} invalid post-cutoff artifact sentinel: {reason}"
                )
            }
            Self::DigestMismatch {
                case_id,
                subject,
                declared,
                observed,
            } => write!(
                f,
                "case {case_id} {subject} sha256 mismatch: declared {declared}, observed {observed}"
            ),
            Self::InvalidHexIdentity {
                case_id,
                field,
                expected_hex_len,
                observed,
            } => write!(
                f,
                "case {case_id} {field} expected {expected_hex_len}-character lowercase hex, observed {observed:?}"
            ),
        }
    }
}

impl std::error::Error for CorpusDecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(err) => Some(err),
            _ => None,
        }
    }
}
