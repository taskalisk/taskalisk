//! Pre-start cutoff and post-cutoff leakage rejection.
//!
//! This module owns time-boundary validation for [`super::ObservationCorpus`]
//! both standalone and cross-checked against [`super::AdjudicationKey`] sentinels.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use issue_dag_core::{Parse, Slot, Value, parse};

use super::adjudication::{AdjudicationKey, CaseAdjudication};
use super::corpus::{
    CaseObservation, IssueHistory, IssueRevisionSource, IssueSnapshot, IssueStateAtCutoff,
    ObservationCorpus, SourceKind, SourceObservation,
};
use super::timestamp::UtcTimestamp;

/// Specific post-cutoff leakage or time-ordering violation detected in pre-start observations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeakageError {
    /// `cutoff_at` was not strictly before `work_started_at`, or `work_started_at > pr_created_at`.
    InvalidCaseTimeline {
        /// Case identifier.
        case_id: String,
        /// Recorded `cutoff_at`.
        cutoff_at: UtcTimestamp,
        /// Recorded `work_started_at`.
        work_started_at: UtcTimestamp,
        /// Recorded `pr_created_at`.
        pr_created_at: UtcTimestamp,
    },
    /// `base_committed_at` postdated `cutoff_at`.
    BaseCommitAfterCutoff {
        /// Case identifier.
        case_id: String,
        /// Base commit timestamp.
        base_committed_at: UtcTimestamp,
        /// Case cutoff timestamp.
        cutoff_at: UtcTimestamp,
    },
    /// An issue included in pre-start observations was created after `cutoff_at`.
    IssueCreatedAfterCutoff {
        /// Case identifier.
        case_id: String,
        /// Issue identifier.
        issue_id: String,
        /// Issue creation timestamp.
        created_at: UtcTimestamp,
        /// Case cutoff timestamp.
        cutoff_at: UtcTimestamp,
    },
    /// An issue revision or missing-history reference timestamp postdated `cutoff_at`.
    IssueRevisionAfterCutoff {
        /// Case identifier.
        case_id: String,
        /// Issue identifier.
        issue_id: String,
        /// Observed edit or reference timestamp.
        observed_at: UtcTimestamp,
        /// Case cutoff timestamp.
        cutoff_at: UtcTimestamp,
    },
    /// A closed issue snapshot had `closed_at > cutoff_at` or `closed_at < created_at`.
    IssueClosedAfterCutoff {
        /// Case identifier.
        case_id: String,
        /// Issue identifier.
        issue_id: String,
        /// Recorded closure timestamp.
        closed_at: UtcTimestamp,
        /// Case cutoff timestamp.
        cutoff_at: UtcTimestamp,
    },
    /// `primary_issue_id` on the case was absent from the case's `issues` list.
    MissingPrimaryIssue {
        /// Case identifier.
        case_id: String,
        /// Missing `primary_issue_id`.
        primary_issue_id: String,
    },
    /// `declared_blocked_by` omitted a prerequisite present in pre-cutoff frontmatter `.blocked_by`.
    DeclaredBlockedByMismatch {
        /// Case identifier.
        case_id: String,
        /// Dependent issue identifier.
        issue_id: String,
        /// Omitted canonical prerequisite identifier.
        missing_blocker_id: String,
    },
    /// An issue snapshot carried a forbidden post-start source (`pr_diagnosis`, `post_repair_frontmatter`, `post_cutoff_ticket`).
    ForbiddenIssueSource {
        /// Case identifier.
        case_id: String,
        /// Issue identifier.
        issue_id: String,
        /// Forbidden provenance kind.
        source: IssueRevisionSource,
    },
    /// An issue's `declared_blocked_by` referenced an issue ID absent from the case's pre-start issue table.
    UndeclaredBlockedByReference {
        /// Case identifier.
        case_id: String,
        /// Dependent issue identifier.
        dependent_issue_id: String,
        /// Unverified blocker issue identifier.
        blocker_issue_id: String,
    },
    /// A repository source observation postdated `cutoff_at`.
    SourceObservedAfterCutoff {
        /// Case identifier.
        case_id: String,
        /// Source observation identifier.
        observation_id: String,
        /// Source observation timestamp.
        observed_at: UtcTimestamp,
        /// Case cutoff timestamp.
        cutoff_at: UtcTimestamp,
    },
    /// A repository source observation carried a forbidden source kind (`pr_diagnosis`, `post_repair_frontmatter`).
    ForbiddenSourceKind {
        /// Case identifier.
        case_id: String,
        /// Source observation identifier.
        observation_id: String,
        /// Forbidden source kind.
        kind: SourceKind,
    },
    /// A post-repair `.blocked_by` edge from `adjudication.json` appeared inside pre-start `declared_blocked_by`.
    LateRepairedEdgeInPreStart {
        /// Case identifier.
        case_id: String,
        /// Dependent issue identifier.
        dependent_issue_id: String,
        /// Late blocker issue identifier.
        blocker_issue_id: String,
    },
    /// A forbidden post-cutoff artifact ID or token from `adjudication.json` appeared in pre-start observations.
    PostCutoffArtifactReferenced {
        /// Case identifier.
        case_id: String,
        /// Post-cutoff artifact identifier.
        artifact_id: String,
        /// Field location where the forbidden token was found.
        location: String,
    },
}

impl LeakageError {
    fn fmt_timeline_and_issue(&self, f: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
        match self {
            Self::InvalidCaseTimeline {
                case_id,
                cutoff_at,
                work_started_at,
                pr_created_at,
            } => Some(write!(
                f,
                "case {case_id} timeline invalid: cutoff {cutoff_at}, work_started {work_started_at}, pr_created {pr_created_at}"
            )),
            Self::BaseCommitAfterCutoff {
                case_id,
                base_committed_at,
                cutoff_at,
            } => Some(write!(
                f,
                "case {case_id} base commit {base_committed_at} exceeds cutoff {cutoff_at}"
            )),
            Self::IssueCreatedAfterCutoff {
                case_id,
                issue_id,
                created_at,
                cutoff_at,
            } => Some(write!(
                f,
                "case {case_id} issue {issue_id} created_at {created_at} exceeds cutoff {cutoff_at}"
            )),
            Self::IssueRevisionAfterCutoff {
                case_id,
                issue_id,
                observed_at,
                cutoff_at,
            } => Some(write!(
                f,
                "case {case_id} issue {issue_id} revision {observed_at} exceeds cutoff {cutoff_at}"
            )),
            Self::IssueClosedAfterCutoff {
                case_id,
                issue_id,
                closed_at,
                cutoff_at,
            } => Some(write!(
                f,
                "case {case_id} issue {issue_id} closed_at {closed_at} invalid against cutoff {cutoff_at}"
            )),
            Self::MissingPrimaryIssue {
                case_id,
                primary_issue_id,
            } => Some(write!(
                f,
                "case {case_id} primary_issue_id {primary_issue_id} absent from pre-start issues"
            )),
            _ => None,
        }
    }
}

impl fmt::Display for LeakageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(res) = self.fmt_timeline_and_issue(f) {
            return res;
        }
        match self {
            Self::DeclaredBlockedByMismatch {
                case_id,
                issue_id,
                missing_blocker_id,
            } => write!(
                f,
                "case {case_id} issue {issue_id} declared_blocked_by omits frontmatter prerequisite {missing_blocker_id}"
            ),
            Self::ForbiddenIssueSource {
                case_id,
                issue_id,
                source,
            } => write!(
                f,
                "case {case_id} issue {issue_id} uses forbidden post-start source {source:?}"
            ),
            Self::UndeclaredBlockedByReference {
                case_id,
                dependent_issue_id,
                blocker_issue_id,
            } => write!(
                f,
                "case {case_id} issue {dependent_issue_id} declares unverified blocker {blocker_issue_id}"
            ),
            Self::SourceObservedAfterCutoff {
                case_id,
                observation_id,
                observed_at,
                cutoff_at,
            } => write!(
                f,
                "case {case_id} observation {observation_id} timestamp {observed_at} exceeds cutoff {cutoff_at}"
            ),
            Self::ForbiddenSourceKind {
                case_id,
                observation_id,
                kind,
            } => write!(
                f,
                "case {case_id} observation {observation_id} uses forbidden source kind {kind:?}"
            ),
            Self::LateRepairedEdgeInPreStart {
                case_id,
                dependent_issue_id,
                blocker_issue_id,
            } => write!(
                f,
                "case {case_id} pre-start issue {dependent_issue_id} contains late repaired edge to {blocker_issue_id}"
            ),
            Self::PostCutoffArtifactReferenced {
                case_id,
                artifact_id,
                location,
            } => write!(
                f,
                "case {case_id} pre-start {location} leaks post-cutoff artifact {artifact_id}"
            ),
            Self::InvalidCaseTimeline { .. }
            | Self::BaseCommitAfterCutoff { .. }
            | Self::IssueCreatedAfterCutoff { .. }
            | Self::IssueRevisionAfterCutoff { .. }
            | Self::IssueClosedAfterCutoff { .. }
            | Self::MissingPrimaryIssue { .. } => unreachable!(),
        }
    }
}

impl std::error::Error for LeakageError {}

/// Checks intrinsic pre-start cutoff, source-kind, and referential closure rules on `corpus`.
///
/// # Errors
///
/// Returns [`LeakageError`] if any timestamp exceeds `cutoff_at`, any forbidden
/// post-start source kind appears, or a `declared_blocked_by` target lacks a
/// pre-cutoff entry in the case's issue table.
pub fn validate_no_leakage(corpus: &ObservationCorpus) -> Result<(), LeakageError> {
    let cases_by_id: BTreeMap<&str, &CaseObservation> = corpus
        .cases()
        .iter()
        .map(|case| (case.case_id(), case))
        .collect();
    for case in cases_by_id.values() {
        validate_case_no_leakage(case)?;
    }
    Ok(())
}

fn validate_case_no_leakage(case: &CaseObservation) -> Result<(), LeakageError> {
    let cutoff = case.cutoff_at();
    if cutoff >= case.work_started_at() || case.work_started_at() > case.pr_created_at() {
        return Err(LeakageError::InvalidCaseTimeline {
            case_id: case.case_id().to_owned(),
            cutoff_at: cutoff,
            work_started_at: case.work_started_at(),
            pr_created_at: case.pr_created_at(),
        });
    }
    if case.base_committed_at() > cutoff {
        return Err(LeakageError::BaseCommitAfterCutoff {
            case_id: case.case_id().to_owned(),
            base_committed_at: case.base_committed_at(),
            cutoff_at: cutoff,
        });
    }

    let issues_by_id: BTreeMap<&str, &IssueSnapshot> = case
        .issues()
        .iter()
        .map(|issue| (issue.issue_id(), issue))
        .collect();

    if !issues_by_id.contains_key(case.primary_issue_id()) {
        return Err(LeakageError::MissingPrimaryIssue {
            case_id: case.case_id().to_owned(),
            primary_issue_id: case.primary_issue_id().to_owned(),
        });
    }

    let mut slug_to_canonical_lower: BTreeMap<String, String> = BTreeMap::new();
    for issue in issues_by_id.values() {
        let canon = issue.issue_id().to_ascii_lowercase();
        slug_to_canonical_lower
            .entry(canon.clone())
            .or_insert_with(|| canon.clone());
        slug_to_canonical_lower
            .entry(issue.observed_slug_at_cutoff().to_ascii_lowercase())
            .or_insert(canon);
    }

    for issue in issues_by_id.values() {
        validate_issue_no_leakage(
            case.case_id(),
            cutoff,
            issue,
            &issues_by_id,
            &slug_to_canonical_lower,
        )?;
    }

    let obs_by_id: BTreeMap<&str, &SourceObservation> = case
        .source_observations()
        .iter()
        .map(|obs| (obs.observation_id(), obs))
        .collect();
    for obs in obs_by_id.values() {
        match obs.source_kind() {
            SourceKind::PrDiagnosis | SourceKind::PostRepairFrontmatter => {
                return Err(LeakageError::ForbiddenSourceKind {
                    case_id: case.case_id().to_owned(),
                    observation_id: obs.observation_id().to_owned(),
                    kind: obs.source_kind(),
                });
            }
            SourceKind::GitBlob | SourceKind::DependencyManifest | SourceKind::DesignDoc => {}
        }
        if obs.observed_at() > cutoff {
            return Err(LeakageError::SourceObservedAfterCutoff {
                case_id: case.case_id().to_owned(),
                observation_id: obs.observation_id().to_owned(),
                observed_at: obs.observed_at(),
                cutoff_at: cutoff,
            });
        }
    }

    Ok(())
}

fn validate_issue_no_leakage(
    case_id: &str,
    cutoff: UtcTimestamp,
    issue: &IssueSnapshot,
    issues_by_id: &BTreeMap<&str, &IssueSnapshot>,
    slug_to_canonical_lower: &BTreeMap<String, String>,
) -> Result<(), LeakageError> {
    match issue.revision_source() {
        IssueRevisionSource::PrDiagnosis
        | IssueRevisionSource::PostRepairFrontmatter
        | IssueRevisionSource::PostCutoffTicket => {
            return Err(LeakageError::ForbiddenIssueSource {
                case_id: case_id.to_owned(),
                issue_id: issue.issue_id().to_owned(),
                source: issue.revision_source(),
            });
        }
        IssueRevisionSource::GithubUserContentEdits
        | IssueRevisionSource::GitCommitOrDesignDoc
        | IssueRevisionSource::SyntheticControl
        | IssueRevisionSource::UnarchivedReferencedIssue => {}
    }

    let mut verified_created_at = None;
    let mut verified_body = None;
    match issue.history() {
        IssueHistory::VerifiedPreCutoff {
            created_at,
            revision_observed_at,
            body_markdown,
            ..
        } => {
            if *created_at > cutoff {
                return Err(LeakageError::IssueCreatedAfterCutoff {
                    case_id: case_id.to_owned(),
                    issue_id: issue.issue_id().to_owned(),
                    created_at: *created_at,
                    cutoff_at: cutoff,
                });
            }
            if *revision_observed_at > cutoff {
                return Err(LeakageError::IssueRevisionAfterCutoff {
                    case_id: case_id.to_owned(),
                    issue_id: issue.issue_id().to_owned(),
                    observed_at: *revision_observed_at,
                    cutoff_at: cutoff,
                });
            }
            verified_created_at = Some(*created_at);
            verified_body = Some(body_markdown.as_str());
        }
        IssueHistory::MissingPreCutoffHistory {
            first_referenced_at,
            ..
        } => {
            if *first_referenced_at > cutoff {
                return Err(LeakageError::IssueRevisionAfterCutoff {
                    case_id: case_id.to_owned(),
                    issue_id: issue.issue_id().to_owned(),
                    observed_at: *first_referenced_at,
                    cutoff_at: cutoff,
                });
            }
        }
    }

    if issue.state_at_cutoff() == IssueStateAtCutoff::Closed {
        let Some(closed_at) = issue.closed_at() else {
            return Err(LeakageError::IssueClosedAfterCutoff {
                case_id: case_id.to_owned(),
                issue_id: issue.issue_id().to_owned(),
                closed_at: cutoff,
                cutoff_at: cutoff,
            });
        };
        if closed_at > cutoff || verified_created_at.is_some_and(|created| closed_at < created) {
            return Err(LeakageError::IssueClosedAfterCutoff {
                case_id: case_id.to_owned(),
                issue_id: issue.issue_id().to_owned(),
                closed_at,
                cutoff_at: cutoff,
            });
        }
    }

    let sorted_blockers: BTreeSet<&str> = issue
        .declared_blocked_by()
        .iter()
        .map(String::as_str)
        .collect();
    for blocker_id in &sorted_blockers {
        if !issues_by_id.contains_key(blocker_id) {
            return Err(LeakageError::UndeclaredBlockedByReference {
                case_id: case_id.to_owned(),
                dependent_issue_id: issue.issue_id().to_owned(),
                blocker_issue_id: (*blocker_id).to_owned(),
            });
        }
    }

    validate_frontmatter_blocked_by_sync(
        case_id,
        issue.issue_id(),
        verified_body,
        &sorted_blockers,
        slug_to_canonical_lower,
    )
}

fn canonicalize_issue_alias(
    raw_ref: &str,
    slug_to_canonical_lower: &BTreeMap<String, String>,
) -> String {
    let low = raw_ref.to_ascii_lowercase();
    slug_to_canonical_lower.get(&low).cloned().unwrap_or(low)
}

fn validate_frontmatter_blocked_by_sync(
    case_id: &str,
    issue_id: &str,
    verified_body: Option<&str>,
    sorted_blockers: &BTreeSet<&str>,
    slug_to_canonical_lower: &BTreeMap<String, String>,
) -> Result<(), LeakageError> {
    let Some(body) = verified_body else {
        return Ok(());
    };
    let Parse::Block(block) = parse(body) else {
        return Ok(());
    };
    let frontmatter_items: &[String] = match block.slot(".blocked_by") {
        Slot::One(Value::List(items)) => items,
        Slot::Absent => &[],
        _ => return Ok(()),
    };

    let declared_lower: BTreeSet<String> = sorted_blockers
        .iter()
        .map(|id| canonicalize_issue_alias(id, slug_to_canonical_lower))
        .collect();
    let mut frontmatter_lower = BTreeSet::new();
    for raw_item in frontmatter_items {
        let trimmed = raw_item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let canonical = canonicalize_issue_alias(trimmed, slug_to_canonical_lower);
        if !declared_lower.contains(&canonical) {
            return Err(LeakageError::DeclaredBlockedByMismatch {
                case_id: case_id.to_owned(),
                issue_id: issue_id.to_owned(),
                missing_blocker_id: trimmed.to_owned(),
            });
        }
        frontmatter_lower.insert(canonical);
    }
    for declared_id in sorted_blockers {
        let canonical = canonicalize_issue_alias(declared_id, slug_to_canonical_lower);
        if !frontmatter_lower.contains(&canonical) {
            return Err(LeakageError::DeclaredBlockedByMismatch {
                case_id: case_id.to_owned(),
                issue_id: issue_id.to_owned(),
                missing_blocker_id: (*declared_id).to_owned(),
            });
        }
    }

    Ok(())
}

pub(super) fn validate_sentinel_isolation(
    corpus: &ObservationCorpus,
    adjudication: &AdjudicationKey,
) -> Result<(), LeakageError> {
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

    let all_post_cutoff_artifacts: Vec<_> = adjudication
        .cases()
        .iter()
        .flat_map(|case| case.post_cutoff_artifacts().iter())
        .collect();

    for (case_id, obs_case) in &obs_cases {
        if let Some(adj_case) = adj_cases.get(case_id) {
            check_case_sentinels(obs_case, adj_case, &all_post_cutoff_artifacts)?;
        }
    }
    Ok(())
}

fn check_case_sentinels(
    obs_case: &CaseObservation,
    adj_case: &CaseAdjudication,
    all_post_cutoff_artifacts: &[&super::adjudication::PostCutoffArtifact],
) -> Result<(), LeakageError> {
    let late_edges: BTreeSet<(String, String)> = adj_case
        .post_repair_declared_edges()
        .iter()
        .map(|edge| {
            (
                edge.dependent_issue_id.to_ascii_lowercase(),
                edge.blocker_issue_id.to_ascii_lowercase(),
            )
        })
        .collect();

    let issues_by_id: BTreeMap<&str, &IssueSnapshot> = obs_case
        .issues()
        .iter()
        .map(|issue| (issue.issue_id(), issue))
        .collect();

    for issue in issues_by_id.values() {
        let dep_lower = issue.issue_id().to_ascii_lowercase();
        let dep_slug_lower = issue.observed_slug_at_cutoff().to_ascii_lowercase();
        let blockers: BTreeSet<&str> = issue
            .declared_blocked_by()
            .iter()
            .map(String::as_str)
            .collect();
        for blocker in blockers {
            let blk_lower = blocker.to_ascii_lowercase();
            if late_edges.contains(&(dep_lower.clone(), blk_lower.clone()))
                || late_edges.contains(&(dep_slug_lower.clone(), blk_lower))
            {
                return Err(LeakageError::LateRepairedEdgeInPreStart {
                    case_id: obs_case.case_id().to_owned(),
                    dependent_issue_id: issue.issue_id().to_owned(),
                    blocker_issue_id: blocker.to_owned(),
                });
            }
        }
    }

    let cutoff = obs_case.cutoff_at();
    let mut sentinels: Vec<(&str, &str)> = all_post_cutoff_artifacts
        .iter()
        .filter(|art| art.observed_at > cutoff)
        .map(|art| (art.artifact_id.as_str(), art.forbidden_token.as_str()))
        .collect();
    sentinels.sort_unstable();
    sentinels.dedup();

    for (artifact_id, forbidden_token) in sentinels {
        if let Some(location) = find_token_in_case(obs_case, artifact_id, forbidden_token) {
            return Err(LeakageError::PostCutoffArtifactReferenced {
                case_id: obs_case.case_id().to_owned(),
                artifact_id: artifact_id.to_owned(),
                location,
            });
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct SentinelNeedle {
    pattern: String,
    require_right_identifier_boundary: bool,
}

fn parse_issue_or_comment_ref(lower: &str) -> Option<(&str, &str, Option<&str>)> {
    if let Some(digits) = lower.strip_prefix('#')
        && !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Some(("", digits, None));
    }
    if let Some((prefix, rest)) = lower.split_once('#')
        && !prefix.is_empty()
        && !prefix.bytes().any(|byte| byte.is_ascii_whitespace())
    {
        if !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()) {
            return Some((prefix, rest, None));
        }
        if let Some((digits, fragment)) = rest.split_once('#')
            && !digits.is_empty()
            && digits.bytes().all(|byte| byte.is_ascii_digit())
            && !fragment.is_empty()
            && !fragment.bytes().any(|byte| byte.is_ascii_whitespace())
        {
            return Some((prefix, digits, Some(fragment)));
        }
    }
    None
}

fn sentinel_needles(artifact_id: &str, forbidden_token: &str) -> Vec<SentinelNeedle> {
    let mut needles = BTreeSet::new();
    for raw in [artifact_id, forbidden_token] {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        if let Some((prefix, num, fragment)) = parse_issue_or_comment_ref(&lower) {
            if !prefix.is_empty() {
                let suffix = fragment.map_or_else(String::new, |frag| format!("#{frag}"));
                if fragment.is_some() {
                    needles.insert(SentinelNeedle {
                        pattern: format!("#{num}{suffix}"),
                        require_right_identifier_boundary: true,
                    });
                }
                for route in ["issues", "pull"] {
                    needles.insert(SentinelNeedle {
                        pattern: format!("{prefix}/{route}/{num}{suffix}"),
                        require_right_identifier_boundary: true,
                    });
                    if let Some((_, repo_only)) = prefix.rsplit_once('/')
                        && !repo_only.is_empty()
                    {
                        needles.insert(SentinelNeedle {
                            pattern: format!("{repo_only}/{route}/{num}{suffix}"),
                            require_right_identifier_boundary: true,
                        });
                    }
                }
            }
            needles.insert(SentinelNeedle {
                pattern: lower,
                require_right_identifier_boundary: true,
            });
        } else {
            needles.insert(SentinelNeedle {
                pattern: lower,
                require_right_identifier_boundary: false,
            });
        }
    }
    needles.into_iter().collect()
}

fn needle_matches(needle: &SentinelNeedle, lower_text: &str) -> bool {
    if !needle.require_right_identifier_boundary {
        return lower_text.contains(needle.pattern.as_str());
    }
    lower_text
        .match_indices(needle.pattern.as_str())
        .any(|(start, matched)| {
            let end = start.saturating_add(matched.len());
            !lower_text
                .as_bytes()
                .get(end)
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
        })
}

fn find_token_in_case(
    obs_case: &CaseObservation,
    artifact_id: &str,
    forbidden_token: &str,
) -> Option<String> {
    let needles = sentinel_needles(artifact_id, forbidden_token);
    let matches_sentinel = |text: &str| {
        let lower = text.to_ascii_lowercase();
        needles
            .iter()
            .any(|needle| needle_matches(needle, lower.as_str()))
    };

    let issues_by_id: BTreeMap<&str, &IssueSnapshot> = obs_case
        .issues()
        .iter()
        .map(|issue| (issue.issue_id(), issue))
        .collect();
    for issue in issues_by_id.values() {
        if matches_sentinel(issue.issue_id()) || matches_sentinel(issue.observed_slug_at_cutoff()) {
            return Some(format!("issue[{}].id", issue.issue_id()));
        }
        for blocker in issue.declared_blocked_by() {
            if matches_sentinel(blocker) {
                return Some(format!("issue[{}].declared_blocked_by", issue.issue_id()));
            }
        }
        match issue.history() {
            IssueHistory::VerifiedPreCutoff {
                title,
                body_markdown,
                ..
            } => {
                if matches_sentinel(title) || matches_sentinel(body_markdown) {
                    return Some(format!("issue[{}].body", issue.issue_id()));
                }
            }
            IssueHistory::MissingPreCutoffHistory {
                first_referenced_by,
                ..
            } => {
                if matches_sentinel(first_referenced_by) {
                    return Some(format!("issue[{}].first_referenced_by", issue.issue_id()));
                }
            }
        }
    }

    let obs_by_id: BTreeMap<&str, &SourceObservation> = obs_case
        .source_observations()
        .iter()
        .map(|obs| (obs.observation_id(), obs))
        .collect();
    for obs in obs_by_id.values() {
        if matches_sentinel(obs.observation_id())
            || matches_sentinel(obs.repository())
            || matches_sentinel(obs.path())
            || matches_sentinel(obs.excerpt())
        {
            return Some(format!("source_observation[{}]", obs.observation_id()));
        }
    }

    let mut targets: Vec<_> = obs_case.evaluation_targets().iter().collect();
    targets.sort_by_key(|target| target.target_id());
    for target in targets {
        if matches_sentinel(target.target_id())
            || matches_sentinel(target.consumer_issue_id())
            || matches_sentinel(target.provider_or_peer_scope())
            || matches_sentinel(target.capability_question())
            || target
                .candidate_existing_issue_id()
                .is_some_and(matches_sentinel)
            || target
                .shared_vocabulary()
                .iter()
                .any(|term| matches_sentinel(term))
        {
            return Some(format!("evaluation_target[{}]", target.target_id()));
        }
    }

    let mut gaps: Vec<_> = obs_case.observation_gaps().iter().collect();
    gaps.sort_by_key(|gap| gap.gap_id());
    for gap in gaps {
        if matches_sentinel(gap.gap_id())
            || matches_sentinel(gap.subject())
            || matches_sentinel(gap.reason())
        {
            return Some(format!("observation_gap[{}]", gap.gap_id()));
        }
    }

    None
}
