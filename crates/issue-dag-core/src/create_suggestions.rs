//! Deterministic, zero-model duplicate, prerequisite (`blocked_by`),
//! dependent (`blocks`), and directional-abstention suggestions for
//! `taskalisk create` preflight (`taskalisk/taskalisk#664`).
//!
//! This module owns ranking how a task draft relates to a compiled
//! [`CreateInventory`] without network calls, model inference, or graph
//! mutations. Every actionable dependency suggestion is expressed solely in the
//! dependent issue's `.blocked_by` list (`<DRAFT>.blocked_by += <EXISTING>` or
//! `<EXISTING>.blocked_by += <DRAFT>`), never introducing a `.blocks`
//! frontmatter key. Its normalized evidence extractor and directional comparator
//! are also exposed for backlog-wide missing-prerequisite capability auditing
//! (`taskalisk/taskalisk#667`).

use std::cmp::Reverse;
use std::collections::BTreeSet;

use crate::create_inventory::{
    CreateInventory, FrontmatterState, InventoryIssue, InventoryWorkState, normalize_lf,
};
use crate::observation::{IssueState, Repo};
use crate::reference::IssueRef;

mod evidence;
mod graph_safety;
mod matcher;
mod tokens;

pub use evidence::{
    CapabilityClause, ExplicitReference, IssueEvidenceProfile, OrderedClausePair, ReferenceRole,
    extract_issue_evidence,
};
pub use graph_safety::InventoryPrecedenceGraph;
pub use matcher::{
    AmbiguousMatch, DirectionalMatch, DuplicateMatch, KnownIssueIds, PairRelation,
    compare_pair_direction,
};
pub use tokens::{ClauseTokens, CorpusFrequency, analyze_clause_tokens, normalize_content_word};

/// Structured field or section of a task draft or existing issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SectionField {
    /// Issue title.
    Title,
    /// `## Outcome`.
    Outcome,
    /// `## Scope`.
    Scope,
    /// `## Out of scope`.
    OutOfScope,
    /// `## Prerequisites`.
    Prerequisites,
    /// `## Safe intermediate state`.
    SafeIntermediateState,
    /// `## Acceptance`.
    Acceptance,
    /// `## Background`.
    Background,
    /// `## Approach`.
    Approach,
    /// `## Test plan`.
    TestPlan,
    /// `## Contracts touched`.
    ContractsTouched,
    /// Unmodeled or freeform body prose outside recognized headings.
    Body,
    /// Frontmatter `.blocked_by` declaration.
    FrontmatterBlockedBy,
}

impl SectionField {
    /// Canonical display and wire name of the field.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Outcome => "Outcome",
            Self::Scope => "Scope",
            Self::OutOfScope => "Out of scope",
            Self::Prerequisites => "Prerequisites",
            Self::SafeIntermediateState => "Safe intermediate state",
            Self::Acceptance => "Acceptance",
            Self::Background => "Background",
            Self::Approach => "Approach",
            Self::TestPlan => "Test plan",
            Self::ContractsTouched => "Contracts touched",
            Self::Body => "Body",
            Self::FrontmatterBlockedBy => "Frontmatter .blocked_by",
        }
    }

    /// Map a level-1 or level-2 Markdown heading to a [`SectionField`].
    #[must_use]
    pub fn from_heading(heading: &str) -> Self {
        match heading.trim().to_ascii_lowercase().as_str() {
            "outcome" => Self::Outcome,
            "scope" => Self::Scope,
            "out of scope" | "exclusions" | "non-goals" => Self::OutOfScope,
            "prerequisites" | "dependencies" => Self::Prerequisites,
            "safe intermediate state" => Self::SafeIntermediateState,
            "acceptance" | "acceptance criteria" => Self::Acceptance,
            "background" | "context" => Self::Background,
            "approach" | "design" => Self::Approach,
            "test plan" | "testing" => Self::TestPlan,
            "contracts touched" | "contracts" => Self::ContractsTouched,
            _ => Self::Body,
        }
    }
}

/// Constructive vs restrictive/negated polarity of a clause.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionPolarity {
    /// Establishes, enables, supplies, embeds, or verifies a capability.
    Constructive,
    /// Disables, removes, forbids, or negates a capability.
    Restrictive,
}

/// Pipeline stage implied by an issue's primary action verb.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VerbStage {
    /// Supplies, builds, defines, or implements a capability.
    Supply,
    /// Embeds, integrates, wires, mounts, or consumes an existing capability.
    Integrate,
    /// Tests, exercises, benchmarks, or fuzzes a capability.
    Verify,
    /// No specific pipeline verb classified.
    Neutral,
}

/// Delivery environment scope qualifier used to separate same-component tasks
/// that target disjoint outcomes (for example, `"trusted demo"` vs `"client distribution"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeliveryTarget {
    /// Internal demo, prototype, spike, mock, or staging target.
    DemoOrPrototype,
    /// Client, distribution, production, or customer release target.
    ClientOrDistribution,
}

/// Deterministic rule identifier backing a candidate suggestion or abstention.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MatchRuleId {
    /// Both issues promise the same primary outcome.
    DuplicateOutcome,
    /// Draft frontmatter `.blocked_by` explicitly lists the existing issue.
    ExplicitBlockedBy,
    /// Consumer explicitly cites Producer as a prerequisite in prose.
    ExplicitPrerequisiteRef,
    /// Producer explicitly cites Consumer as a downstream dependent in prose.
    ExplicitDependentRef,
    /// Consumer's `## Prerequisites` matches Producer's supplied outcome.
    PrerequisiteMatchesOutcome,
    /// Reversed passive ordering clause (`"A is required before B"`).
    ReversedOrderClause,
    /// Active ordering clause (`"B requires A"` / `"B waits until A"`).
    ConsumerClauseMatchesSupply,
    /// Verb-stage hierarchy (`Supply -> Integrate -> Verify`).
    StageHierarchy,
    /// Conflicting prerequisite signals in both directions.
    ConflictingDirectionAmbiguous,
    /// Shared contract coordination without unambiguous producer-consumer direction.
    CoupledContractAmbiguous,
}

impl MatchRuleId {
    /// Stable wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DuplicateOutcome => "duplicate_outcome",
            Self::ExplicitBlockedBy => "explicit_blocked_by",
            Self::ExplicitPrerequisiteRef => "explicit_prerequisite_ref",
            Self::ExplicitDependentRef => "explicit_dependent_ref",
            Self::PrerequisiteMatchesOutcome => "prerequisite_matches_outcome",
            Self::ReversedOrderClause => "reversed_order_clause",
            Self::ConsumerClauseMatchesSupply => "consumer_clause_matches_supply",
            Self::StageHierarchy => "stage_hierarchy",
            Self::ConflictingDirectionAmbiguous => "conflicting_direction_ambiguous",
            Self::CoupledContractAmbiguous => "coupled_contract_ambiguous",
        }
    }
}

/// Qualitative uncertainty attached to a suggestion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UncertaintyLevel {
    /// Direct explicit reference or high-coverage multi-section match.
    Low,
    /// Moderate prose overlap or implicit stage-hierarchy inference.
    Medium,
    /// Partial inventory coverage, low-overlap match, or directional abstention.
    High,
}

impl UncertaintyLevel {
    /// Stable wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Dependency direction relative to the proposed draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SuggestionDirection {
    /// Existing issue is a prerequisite of the draft (`<DRAFT>.blocked_by += <EXISTING>`).
    BlockedBy,
    /// Draft is a prerequisite of the existing issue (`<EXISTING>.blocked_by += <DRAFT>`).
    Blocks,
}

impl SuggestionDirection {
    /// Stable wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BlockedBy => "blocked_by",
            Self::Blocks => "blocks",
        }
    }
}

/// Graph-safety classification checked before proposing any `.blocked_by +=` edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GraphStatus {
    /// Valid modeled open task where `.blocked_by +=` is safe to propose.
    Actionable,
    /// Direct `.blocked_by` edge is already declared.
    AlreadyDeclared,
    /// Transitive path of length >= 2 already exists in committed `.blocked_by` edges.
    RedundantPath,
    /// Adding the edge would close a cycle with declared `.blocked_by` edges.
    WouldCycle,
    /// Prerequisite issue is already closed as `completed`.
    CompletedPrerequisite,
    /// Issue is closed without `completed` (`not_planned`, `duplicate`, or unspecified close).
    ClosedNotPlanned,
    /// Existing issue has `.kind: container`, which can never block or be blocked.
    Container,
    /// Existing issue has invalid frontmatter or participates in an invalid/cyclic graph region.
    InvalidGraphRegion,
    /// Target issue has no `issue-dag` frontmatter block yet (`unmodeled`).
    UnmodeledTarget,
    /// Inventory coverage is incomplete (`coverage.complete == false`), withholding actionable edits.
    IncompleteInventory,
}

impl GraphStatus {
    /// Stable wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Actionable => "actionable",
            Self::AlreadyDeclared => "already_declared",
            Self::RedundantPath => "redundant_path",
            Self::WouldCycle => "would_cycle",
            Self::CompletedPrerequisite => "completed_prerequisite",
            Self::ClosedNotPlanned => "closed_not_planned",
            Self::Container => "container",
            Self::InvalidGraphRegion => "invalid_graph_region",
            Self::UnmodeledTarget => "unmodeled_target",
            Self::IncompleteInventory => "incomplete_inventory",
        }
    }

    /// Whether a concrete `.blocked_by +=` edit may be proposed.
    #[must_use]
    pub const fn is_actionable(self) -> bool {
        matches!(self, Self::Actionable)
    }
}

/// One paired snippet of matched source evidence kept strictly as bounded data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldEvidence {
    /// Field on the draft (`left`) side.
    pub draft_field: SectionField,
    /// Bounded snippet from the draft.
    pub draft_snippet: String,
    /// Field on the existing (`right`) issue.
    pub existing_field: SectionField,
    /// Bounded snippet from the existing issue.
    pub existing_snippet: String,
}

/// Source fields matched on both sides of a candidate comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchedFields {
    /// Canonical fields matched on the draft.
    pub draft: Vec<SectionField>,
    /// Canonical fields matched on the existing issue.
    pub existing: Vec<SectionField>,
    /// Representative paired snippets.
    pub evidence: Vec<FieldEvidence>,
}

/// A checkable requirement on the draft that an existing duplicate candidate
/// leaves uncovered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UncoveredItem {
    /// Section on the draft (`Acceptance` or `Scope`).
    pub field: SectionField,
    /// Bounded requirement text remaining uncovered.
    pub text: String,
}

/// Compact revision evidence copied from [`InventoryIssue`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateRevision {
    /// Numeric GitHub database ID of the existing issue, when observed.
    pub database_id: Option<u64>,
    /// Lowercase 64-hex SHA-256 of the LF-normalized body text.
    pub body_sha256: String,
    /// Last-updated timestamp, when observed.
    pub updated_at: Option<String>,
}

impl CandidateRevision {
    fn from_issue(issue: &InventoryIssue) -> Self {
        Self {
            database_id: issue.revision.database_id,
            body_sha256: issue.revision.body_sha256.clone(),
            updated_at: issue.revision.updated_at.clone(),
        }
    }
}

/// One candidate in the `duplicates` group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateCandidate {
    /// Canonical `owner/repo#N` identity.
    pub issue: IssueRef,
    /// Authored `.id` value from frontmatter (reveals `stale_id` historical spellings).
    pub authored_id: Option<IssueRef>,
    /// Frontmatter classification (`valid`, `stale_id`, `invalid`, `unmodeled`).
    pub frontmatter: FrontmatterState,
    /// Existing issue title as data.
    pub title: String,
    /// Effective lifecycle work state (`open`, `parked`, `completed`, `unmodeled`, ...).
    pub work_state: InventoryWorkState,
    /// Rule identifier (`MatchRuleId::DuplicateOutcome`).
    pub rule_id: MatchRuleId,
    /// Deterministic score (`0..=10_000`).
    pub score: u32,
    /// Uncertainty level.
    pub uncertainty: UncertaintyLevel,
    /// Deterministic explanation built from rule and canonical identity.
    pub reason: String,
    /// Matched fields and bounded snippets on both sides.
    pub matched_fields: MatchedFields,
    /// Checkable acceptance or scope items in the draft that remain uncovered.
    pub uncovered: Vec<UncoveredItem>,
    /// Revision evidence for the existing issue.
    pub revision: CandidateRevision,
}

/// One candidate in `blocked_by` (prerequisites) or `blocks` (dependents).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DependencyCandidate {
    /// Canonical `owner/repo#N` identity.
    pub issue: IssueRef,
    /// Authored `.id` value from frontmatter when modeled.
    pub authored_id: Option<IssueRef>,
    /// Frontmatter classification.
    pub frontmatter: FrontmatterState,
    /// Existing issue title as data.
    pub title: String,
    /// Effective lifecycle work state.
    pub work_state: InventoryWorkState,
    /// `BlockedBy` (`existing -> draft`) or `Blocks` (`draft -> existing`).
    pub direction: SuggestionDirection,
    /// Rule that established direction.
    pub rule_id: MatchRuleId,
    /// Deterministic score (`0..=10_000`).
    pub score: u32,
    /// Uncertainty level.
    pub uncertainty: UncertaintyLevel,
    /// Deterministic explanation built from rule, canonical identity, and graph status.
    pub reason: String,
    /// Pre-edit graph-safety classification.
    pub graph_status: GraphStatus,
    /// True if and only if `graph_status == GraphStatus::Actionable`.
    pub actionable: bool,
    /// Symbolic `.blocked_by +=` edit when `actionable` is true, or `None` otherwise.
    pub proposed_edit: Option<String>,
    /// Matched fields and bounded snippets on both sides.
    pub matched_fields: MatchedFields,
    /// Revision evidence for the existing issue.
    pub revision: CandidateRevision,
}

/// One candidate where Taskalisk declined to infer dependency direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbstainedCandidate {
    /// Canonical `owner/repo#N` identity.
    pub issue: IssueRef,
    /// Authored `.id` value from frontmatter when modeled.
    pub authored_id: Option<IssueRef>,
    /// Frontmatter classification.
    pub frontmatter: FrontmatterState,
    /// Existing issue title as data.
    pub title: String,
    /// Effective lifecycle work state.
    pub work_state: InventoryWorkState,
    /// Rule explaining why direction was withheld.
    pub rule_id: MatchRuleId,
    /// Coupling score (`0..=10_000`).
    pub score: u32,
    /// Uncertainty level (always [`UncertaintyLevel::High`]).
    pub uncertainty: UncertaintyLevel,
    /// Deterministic explanation for abstaining.
    pub reason: String,
    /// Matched fields and bounded snippets on both sides.
    pub matched_fields: MatchedFields,
    /// Revision evidence for the existing issue.
    pub revision: CandidateRevision,
}

/// Summary counts across the four candidate buckets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SuggestionCounts {
    /// Number of possible duplicate candidates.
    pub duplicates: usize,
    /// Number of prerequisite (`blocked_by`) candidates.
    pub blocked_by: usize,
    /// Number of dependent (`blocks`) candidates.
    pub blocks: usize,
    /// Number of direction-ambiguous abstentions.
    pub abstained: usize,
}

/// Proposed task draft evaluated against a [`CreateInventory`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftSuggestionInput<'a> {
    /// Target repository passed to `--repo`.
    pub repo: &'a Repo,
    /// Proposed draft title.
    pub title: &'a str,
    /// Proposed draft body (omitting `.id`).
    pub body: &'a str,
}

/// Deterministically ranked `create` suggestions report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateSuggestionsReport {
    /// Target canonical (when verified) or requested repository.
    pub repository: Repo,
    /// Symbolic draft reference (`"<repository>#DRAFT"`).
    pub draft_reference: String,
    /// Canonical SHA-256 fingerprint of the evaluated [`CreateInventory`].
    pub inventory_fingerprint: String,
    /// Whether `inventory.coverage.complete` held.
    pub coverage_complete: bool,
    /// Candidate counts per group.
    pub counts: SuggestionCounts,
    /// Possible duplicates ordered by `(score desc, issue asc)`.
    pub duplicates: Vec<DuplicateCandidate>,
    /// Suggested prerequisites ordered by `(score desc, issue asc)`.
    pub blocked_by: Vec<DependencyCandidate>,
    /// Suggested downstream dependents ordered by `(score desc, issue asc)`.
    pub blocks: Vec<DependencyCandidate>,
    /// Ambiguous-direction abstentions ordered by `(score desc, issue asc)`.
    pub abstained: Vec<AbstainedCandidate>,
}

/// Rank duplicate, `blocked_by`, `blocks`, and `abstained` candidates for
/// `draft` against `inventory`.
///
/// Replaying the same `draft` and `inventory` produces the exact same candidate
/// groups and order without contacting a model or external service.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "coordinates corpus IDF indexing, pairwise classification, explicit frontmatter .blocked_by checks, graph-safety validation, and deterministic sorting"
)]
pub fn suggest_for_draft(
    draft: &DraftSuggestionInput<'_>,
    inventory: &CreateInventory,
) -> CreateSuggestionsReport {
    let target_repo = match &inventory.repository.canonical {
        Some(canonical) if *canonical == inventory.repository.requested => canonical.clone(),
        _ => draft.repo.clone(),
    };
    let draft_reference = format!("{target_repo}#DRAFT");
    let normalized_body = normalize_lf(draft.body);
    let draft_profile = extract_issue_evidence(draft.title, &normalized_body);

    let existing_profiles: Vec<(&InventoryIssue, IssueEvidenceProfile)> = inventory
        .issues
        .iter()
        .map(|issue| (issue, extract_issue_evidence(&issue.title, &issue.body)))
        .collect();

    let mut doc_sets: Vec<BTreeSet<String>> = Vec::with_capacity(existing_profiles.len() + 1);
    doc_sets.push(draft_profile.all_content_tokens.clone());
    for (_, profile) in &existing_profiles {
        doc_sets.push(profile.all_content_tokens.clone());
    }
    let frequencies = CorpusFrequency::from_document_sets(&doc_sets);
    let graph = InventoryPrecedenceGraph::from_inventory(inventory);

    let draft_declared_blockers: BTreeSet<IssueRef> = draft_profile
        .declared_blocked_by
        .iter()
        .map(|item| graph.canonicalize_ref(item))
        .collect();
    let draft_ids = KnownIssueIds::default();

    let mut duplicates = Vec::new();
    let mut blocked_by = Vec::new();
    let mut blocks = Vec::new();
    let mut abstained = Vec::new();

    for (issue, profile) in &existing_profiles {
        let existing_ids = KnownIssueIds {
            canonical: Some(issue.id.clone()),
            authored: (issue.graph.frontmatter == FrontmatterState::StaleId
                && issue
                    .graph
                    .authored_id
                    .as_ref()
                    .is_some_and(|a| u64::from(a.number()) == issue.number))
            .then(|| issue.graph.authored_id.clone())
            .flatten(),
        };

        let relation = compare_pair_direction(
            &draft_profile,
            &draft_ids,
            profile,
            &existing_ids,
            &frequencies,
        );

        match relation {
            PairRelation::Duplicate(dup) => {
                let uncertainty = elevate_uncertainty(dup.uncertainty, inventory.coverage.complete);
                duplicates.push(DuplicateCandidate {
                    issue: issue.id.clone(),
                    authored_id: issue.graph.authored_id.clone(),
                    frontmatter: issue.graph.frontmatter,
                    title: issue.title.clone(),
                    work_state: issue.work_state,
                    rule_id: dup.rule_id,
                    score: dup.score,
                    uncertainty,
                    reason: format!(
                        "Existing issue covers the same primary outcome (rule {}).",
                        dup.rule_id.as_str()
                    ),
                    matched_fields: dup.matched_fields,
                    uncovered: dup.uncovered_left,
                    revision: CandidateRevision::from_issue(issue),
                });
            }
            PairRelation::RightPrecedesLeft(dir) => {
                let (graph_status, proposed_edit) = graph.classify_draft_edge(
                    &draft_reference,
                    &draft_declared_blockers,
                    issue,
                    SuggestionDirection::BlockedBy,
                );
                let uncertainty = elevate_uncertainty(dir.uncertainty, inventory.coverage.complete);
                blocked_by.push(DependencyCandidate {
                    issue: issue.id.clone(),
                    authored_id: issue.graph.authored_id.clone(),
                    frontmatter: issue.graph.frontmatter,
                    title: issue.title.clone(),
                    work_state: issue.work_state,
                    direction: SuggestionDirection::BlockedBy,
                    rule_id: dir.rule_id,
                    score: dir.score,
                    uncertainty,
                    reason: format_directional_reason(
                        SuggestionDirection::BlockedBy,
                        dir.rule_id,
                        &issue.id,
                    ),
                    graph_status,
                    actionable: graph_status.is_actionable(),
                    proposed_edit,
                    matched_fields: dir.matched_fields,
                    revision: CandidateRevision::from_issue(issue),
                });
            }
            PairRelation::LeftPrecedesRight(dir) => {
                // Closed issues that have no cycle conflict with the draft do not
                // have pending acceptance checks waiting on a new draft.
                let (graph_status, proposed_edit) = graph.classify_draft_edge(
                    &draft_reference,
                    &draft_declared_blockers,
                    issue,
                    SuggestionDirection::Blocks,
                );
                if issue.state == IssueState::Closed && graph_status != GraphStatus::WouldCycle {
                    continue;
                }
                let uncertainty = elevate_uncertainty(dir.uncertainty, inventory.coverage.complete);
                blocks.push(DependencyCandidate {
                    issue: issue.id.clone(),
                    authored_id: issue.graph.authored_id.clone(),
                    frontmatter: issue.graph.frontmatter,
                    title: issue.title.clone(),
                    work_state: issue.work_state,
                    direction: SuggestionDirection::Blocks,
                    rule_id: dir.rule_id,
                    score: dir.score,
                    uncertainty,
                    reason: format_directional_reason(
                        SuggestionDirection::Blocks,
                        dir.rule_id,
                        &issue.id,
                    ),
                    graph_status,
                    actionable: graph_status.is_actionable(),
                    proposed_edit,
                    matched_fields: dir.matched_fields,
                    revision: CandidateRevision::from_issue(issue),
                });
            }
            PairRelation::Ambiguous(amb) => {
                let reason = match amb.rule_id {
                    MatchRuleId::CoupledContractAmbiguous => format!(
                        "Both tasks couple on shared contract terms without unambiguous producer-consumer direction; abstaining from proposing an edge (rule {}).",
                        amb.rule_id.as_str()
                    ),
                    _ => format!(
                        "Both tasks contain prerequisite signals pointing in opposite directions; abstaining from proposing an edge (rule {}).",
                        amb.rule_id.as_str()
                    ),
                };
                abstained.push(AbstainedCandidate {
                    issue: issue.id.clone(),
                    authored_id: issue.graph.authored_id.clone(),
                    frontmatter: issue.graph.frontmatter,
                    title: issue.title.clone(),
                    work_state: issue.work_state,
                    rule_id: amb.rule_id,
                    score: amb.score,
                    uncertainty: UncertaintyLevel::High,
                    reason,
                    matched_fields: amb.matched_fields,
                    revision: CandidateRevision::from_issue(issue),
                });
            }
            PairRelation::Unrelated => {
                // If the draft's frontmatter `.blocked_by` explicitly declares this
                // issue even without prose repetition, classify its graph status!
                if draft_declared_blockers.contains(&issue.id) {
                    let (graph_status, proposed_edit) = graph.classify_draft_edge(
                        &draft_reference,
                        &draft_declared_blockers,
                        issue,
                        SuggestionDirection::BlockedBy,
                    );
                    let uncertainty =
                        elevate_uncertainty(UncertaintyLevel::Low, inventory.coverage.complete);
                    blocked_by.push(DependencyCandidate {
                        issue: issue.id.clone(),
                        authored_id: issue.graph.authored_id.clone(),
                        frontmatter: issue.graph.frontmatter,
                        title: issue.title.clone(),
                        work_state: issue.work_state,
                        direction: SuggestionDirection::BlockedBy,
                        rule_id: MatchRuleId::ExplicitBlockedBy,
                        score: 10_000,
                        uncertainty,
                        reason: format_directional_reason(
                            SuggestionDirection::BlockedBy,
                            MatchRuleId::ExplicitBlockedBy,
                            &issue.id,
                        ),
                        graph_status,
                        actionable: graph_status.is_actionable(),
                        proposed_edit,
                        matched_fields: MatchedFields {
                            draft: vec![SectionField::FrontmatterBlockedBy],
                            existing: vec![SectionField::Title],
                            evidence: vec![FieldEvidence {
                                draft_field: SectionField::FrontmatterBlockedBy,
                                draft_snippet: format!(".blocked_by: {}", issue.id),
                                existing_field: SectionField::Title,
                                existing_snippet: tokens::clean_snippet(&issue.title),
                            }],
                        },
                        revision: CandidateRevision::from_issue(issue),
                    });
                }
            }
        }
    }

    duplicates.sort_by(|a, b| (Reverse(a.score), &a.issue).cmp(&(Reverse(b.score), &b.issue)));
    blocked_by.sort_by(|a, b| (Reverse(a.score), &a.issue).cmp(&(Reverse(b.score), &b.issue)));
    blocks.sort_by(|a, b| (Reverse(a.score), &a.issue).cmp(&(Reverse(b.score), &b.issue)));
    abstained.sort_by(|a, b| (Reverse(a.score), &a.issue).cmp(&(Reverse(b.score), &b.issue)));

    let counts = SuggestionCounts {
        duplicates: duplicates.len(),
        blocked_by: blocked_by.len(),
        blocks: blocks.len(),
        abstained: abstained.len(),
    };

    CreateSuggestionsReport {
        repository: target_repo,
        draft_reference,
        inventory_fingerprint: inventory.inventory_fingerprint.clone(),
        coverage_complete: inventory.coverage.complete,
        counts,
        duplicates,
        blocked_by,
        blocks,
        abstained,
    }
}

const fn elevate_uncertainty(base: UncertaintyLevel, coverage_complete: bool) -> UncertaintyLevel {
    if coverage_complete {
        base
    } else {
        UncertaintyLevel::High
    }
}

fn format_directional_reason(
    direction: SuggestionDirection,
    rule: MatchRuleId,
    issue: &IssueRef,
) -> String {
    let rule_name = rule.as_str();
    match (direction, rule) {
        (SuggestionDirection::BlockedBy, MatchRuleId::ExplicitBlockedBy) => {
            format!("Draft frontmatter .blocked_by explicitly declares {issue} (rule {rule_name}).")
        }
        (SuggestionDirection::BlockedBy, MatchRuleId::ExplicitPrerequisiteRef) => {
            format!("Draft cites {issue} as a required prerequisite (rule {rule_name}).")
        }
        (SuggestionDirection::BlockedBy, MatchRuleId::ExplicitDependentRef) => {
            format!("{issue} declares itself required before the draft (rule {rule_name}).")
        }
        (SuggestionDirection::BlockedBy, MatchRuleId::PrerequisiteMatchesOutcome) => {
            format!("Draft prerequisite capability is supplied by {issue} (rule {rule_name}).")
        }
        (SuggestionDirection::BlockedBy, MatchRuleId::ReversedOrderClause) => {
            format!(
                "Ordering clause requires {issue} capability before draft outcome (rule {rule_name})."
            )
        }
        (SuggestionDirection::BlockedBy, MatchRuleId::ConsumerClauseMatchesSupply) => {
            format!("Draft consumes capability supplied by {issue} (rule {rule_name}).")
        }
        (SuggestionDirection::BlockedBy, _) => {
            format!(
                "Draft integrates or verifies capability supplied by {issue} (rule {rule_name})."
            )
        }
        (SuggestionDirection::Blocks, MatchRuleId::ExplicitPrerequisiteRef) => {
            format!("{issue} cites the draft capability as a prerequisite (rule {rule_name}).")
        }
        (SuggestionDirection::Blocks, MatchRuleId::ExplicitDependentRef) => {
            format!("Draft cites {issue} as a downstream dependent (rule {rule_name}).")
        }
        (SuggestionDirection::Blocks, MatchRuleId::PrerequisiteMatchesOutcome) => {
            format!(
                "Existing issue prerequisite capability is supplied by draft (rule {rule_name})."
            )
        }
        (SuggestionDirection::Blocks, MatchRuleId::ReversedOrderClause) => {
            format!(
                "Ordering clause requires draft outcome before {issue} capability (rule {rule_name})."
            )
        }
        (SuggestionDirection::Blocks, MatchRuleId::ConsumerClauseMatchesSupply) => {
            format!("Existing issue consumes capability supplied by draft (rule {rule_name}).")
        }
        (SuggestionDirection::Blocks, _) => {
            format!(
                "Existing issue integrates or verifies capability supplied by draft (rule {rule_name})."
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::num::NonZeroU64;

    use crate::create_inventory::{
        InventoryLimits, InventoryRepository, RawInventoryIssue, RawInventoryObservation,
        compile_inventory,
    };
    use crate::observation::{Actor, IssueState, Repo};
    use crate::reference::IssueRef;

    use super::*;

    fn make_raw_issue(
        number: u64,
        title: &str,
        body: &str,
        state: IssueState,
    ) -> RawInventoryIssue {
        RawInventoryIssue {
            number,
            repository: Some(Repo::parse("example/tasks").expect("repo")),
            database_id: Some(1000 + number),
            title: title.to_owned(),
            body: body.to_owned(),
            state,
            state_reason: (state == IssueState::Closed).then(|| "completed".to_owned()),
            reopened: false,
            created_at: Some("2026-11-01T09:00:00Z".to_owned()),
            updated_at: Some("2026-11-01T10:00:00Z".to_owned()),
            closed_at: (state == IssueState::Closed).then(|| "2026-11-01T10:00:00Z".to_owned()),
            author: Some(Actor {
                login: "maintainer".to_owned(),
                actor_type: "User".to_owned(),
            }),
            author_association: Some("OWNER".to_owned()),
        }
    }

    fn compile_test_inventory(raw_issues: Vec<RawInventoryIssue>) -> CreateInventory {
        let repo = Repo::parse("example/tasks").expect("repo");
        compile_inventory(&RawInventoryObservation {
            repository: InventoryRepository {
                requested: repo.clone(),
                canonical: Some(repo),
                database_id: NonZeroU64::new(42),
            },
            post_scan_canonical: None,
            post_scan_database_id: None,
            limits: InventoryLimits::default(),
            pages_read: 1,
            total_reported: None,
            excluded_pull_requests: 0,
            truncated_by_limit: false,
            transport_reasons: BTreeSet::new(),
            raw_issues,
        })
    }

    #[test]
    fn minimal_stage_hierarchy_infers_a_to_b_to_c_even_without_prerequisites_sections() {
        let inv = compile_test_inventory(vec![
            make_raw_issue(
                1,
                "Supply deterministic Wasm sandbox runtime",
                "```yaml\n.dag: issue-dag/2\n.id: example/tasks#1\n.kind: task\n.type: feature\n.blocked_by: []\n```\n\n## Outcome\nSupply the deterministic Wasm sandbox runtime.\n",
                IssueState::Open,
            ),
            make_raw_issue(
                3,
                "Test deterministic Wasm sandbox runtime embedding",
                "```yaml\n.dag: issue-dag/2\n.id: example/tasks#3\n.kind: task\n.type: feature\n.blocked_by: []\n```\n\n## Outcome\nTest the deterministic Wasm sandbox runtime embedding.\n",
                IssueState::Open,
            ),
        ]);
        let repo = Repo::parse("example/tasks").expect("repo");
        let report = suggest_for_draft(
            &DraftSuggestionInput {
                repo: &repo,
                title: "Embed deterministic Wasm sandbox runtime",
                body: "```yaml\n.dag: issue-dag/2\n.kind: task\n.type: feature\n.blocked_by: []\n```\n\n## Outcome\nEmbed the deterministic Wasm sandbox runtime in the worker.\n",
            },
            &inv,
        );
        assert_eq!(report.duplicates.len(), 0);
        assert_eq!(report.blocked_by.len(), 1);
        assert_eq!(report.blocked_by[0].issue.to_string(), "example/tasks#1");
        assert_eq!(
            report.blocked_by[0].proposed_edit.as_deref(),
            Some("example/tasks#DRAFT.blocked_by += example/tasks#1")
        );
        assert_eq!(report.blocks.len(), 1);
        assert_eq!(report.blocks[0].issue.to_string(), "example/tasks#3");
        assert_eq!(
            report.blocks[0].proposed_edit.as_deref(),
            Some("example/tasks#3.blocked_by += example/tasks#DRAFT")
        );
    }

    #[test]
    fn bidirectional_conflicting_prerequisites_abstain_instead_of_guessing_direction() {
        let inv = compile_test_inventory(vec![make_raw_issue(
            1,
            "Supply binary protocol frame decoder",
            concat!(
                "```yaml\n.dag: issue-dag/2\n.id: example/tasks#1\n.kind: task\n.type: feature\n.blocked_by: []\n```\n\n",
                "## Outcome\nSupply the binary protocol frame decoder.\n\n",
                "## Prerequisites\nBinary protocol frame encoder is implemented.\n",
            ),
            IssueState::Open,
        )]);
        let repo = Repo::parse("example/tasks").expect("repo");
        let report = suggest_for_draft(
            &DraftSuggestionInput {
                repo: &repo,
                title: "Supply binary protocol frame encoder",
                body: concat!(
                    "```yaml\n.dag: issue-dag/2\n.kind: task\n.type: feature\n.blocked_by: []\n```\n\n",
                    "## Outcome\nSupply the binary protocol frame encoder.\n\n",
                    "## Prerequisites\nBinary protocol frame decoder is implemented.\n",
                ),
            },
            &inv,
        );
        assert_eq!(report.blocked_by.len(), 0);
        assert_eq!(report.blocks.len(), 0);
        assert_eq!(report.abstained.len(), 1);
        assert_eq!(
            report.abstained[0].rule_id,
            MatchRuleId::ConflictingDirectionAmbiguous
        );
        assert_eq!(report.abstained[0].uncertainty, UncertaintyLevel::High);
    }

    #[test]
    fn existing_cycle_in_inventory_marks_participants_as_invalid_graph_region() {
        let inv = compile_test_inventory(vec![
            make_raw_issue(
                1,
                "Supply cyclic capability alpha",
                "```yaml\n.dag: issue-dag/2\n.id: example/tasks#1\n.kind: task\n.type: feature\n.blocked_by: [example/tasks#2]\n```\n\n## Outcome\nSupply cyclic capability alpha.\n",
                IssueState::Open,
            ),
            make_raw_issue(
                2,
                "Supply cyclic capability beta",
                "```yaml\n.dag: issue-dag/2\n.id: example/tasks#2\n.kind: task\n.type: feature\n.blocked_by: [example/tasks#1]\n```\n\n## Outcome\nSupply cyclic capability beta.\n",
                IssueState::Open,
            ),
        ]);
        let graph = InventoryPrecedenceGraph::from_inventory(&inv);
        let id1 = IssueRef::parse("example/tasks#1").expect("id1");
        let id2 = IssueRef::parse("example/tasks#2").expect("id2");
        assert!(graph.is_in_invalid_region(&id1));
        assert!(graph.is_in_invalid_region(&id2));
        let (status, edit) = graph.classify_existing_pair_edge(&id1, &id2);
        assert_eq!(status, GraphStatus::InvalidGraphRegion);
        assert!(edit.is_none());
    }

    #[test]
    fn pairwise_existing_edge_safety_distinguishes_direct_redundant_cycle_and_actionable() {
        let inv = compile_test_inventory(vec![
            make_raw_issue(
                1,
                "Task one",
                "```yaml\n.dag: issue-dag/2\n.id: example/tasks#1\n.kind: task\n.type: feature\n.blocked_by: []\n```\n\n## Outcome\nDeliver one.\n",
                IssueState::Open,
            ),
            make_raw_issue(
                2,
                "Task two",
                "```yaml\n.dag: issue-dag/2\n.id: example/tasks#2\n.kind: task\n.type: feature\n.blocked_by: [example/tasks#1]\n```\n\n## Outcome\nDeliver two.\n",
                IssueState::Open,
            ),
            make_raw_issue(
                3,
                "Task three",
                "```yaml\n.dag: issue-dag/2\n.id: example/tasks#3\n.kind: task\n.type: feature\n.blocked_by: [example/tasks#2]\n```\n\n## Outcome\nDeliver three.\n",
                IssueState::Open,
            ),
            make_raw_issue(
                4,
                "Task four",
                "```yaml\n.dag: issue-dag/2\n.id: example/tasks#4\n.kind: task\n.type: feature\n.blocked_by: []\n```\n\n## Outcome\nDeliver four.\n",
                IssueState::Open,
            ),
        ]);
        let graph = InventoryPrecedenceGraph::from_inventory(&inv);
        let id1 = IssueRef::parse("example/tasks#1").expect("id1");
        let id2 = IssueRef::parse("example/tasks#2").expect("id2");
        let id3 = IssueRef::parse("example/tasks#3").expect("id3");
        let id4 = IssueRef::parse("example/tasks#4").expect("id4");

        assert_eq!(
            graph.classify_existing_pair_edge(&id1, &id2),
            (GraphStatus::AlreadyDeclared, None)
        );
        assert_eq!(
            graph.classify_existing_pair_edge(&id1, &id3),
            (GraphStatus::RedundantPath, None)
        );
        assert_eq!(
            graph.classify_existing_pair_edge(&id3, &id1),
            (GraphStatus::WouldCycle, None)
        );
        assert_eq!(
            graph.classify_existing_pair_edge(&id1, &id4),
            (
                GraphStatus::Actionable,
                Some("example/tasks#4.blocked_by += example/tasks#1".to_owned())
            )
        );
    }
}
