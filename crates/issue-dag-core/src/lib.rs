//! The `issue-dag/2` document core.
//!
//! A hand-written reader for the `issue-dag/2` format: the carrier
//! ([`parse`]), validity ([`validate`]), the decoded record ([`admit`]), and
//! the `.blocked_by` rewrite of the edge-edit contract ([`rewrite_blocked_by`])
//! and the checks of an edge edit before its write ([`check_edit`], [`recheck`])
//! through the forge write port ([`ForgeWrite`]),
//! and a planning run under `issue-dag-planning/2` ([`plan`]) over the
//! observations a [`Forge`] answers with, admission included, with the
//! ranking of its graph ([`rank`]) and its batch ([`select`]).
//! A body becomes findings with stable codes ([`findings`]); the codes
//! are tabled on [`code`]. A task body also gets Taskalisk's own body
//! warnings ([`body_warnings`]). The issues and pull requests the trust gate
//! kept out of a run's graph are reported with why ([`trust_findings`]).
//! The crate performs no I/O and depends only on `pulldown-cmark`.
mod admission;
mod batch;
mod body;
pub mod capability_audit;
mod carrier;
mod create;
pub mod create_inventory;
pub mod create_suggestions;
mod edit;
mod finding;
mod forge;
mod label;
pub mod lifecycle_audit;
mod local;
mod observation;
mod plan;
mod plan_warning;
mod rank;
mod record;
mod reference;
mod repository_aliases;
mod rewrite;
mod shape;
mod title_join;
mod trust;
mod validate;

use std::collections::BTreeSet;

pub use admission::{
    Admission, Distrust, Distrusted, Identity, NotAdmitted, PullNotAdmitted, Undecided,
    codeowners_persons,
};
pub use batch::{
    Batch, HoldConflict, Skip, keys_conflict, meter_needs, select, select_with_profile,
    separated_hold_conflicts,
};
pub use body::{BODY_WARNINGS, BodyWarning, body_warnings, body_warnings_through};
pub use carrier::{Block, Entry, Integer, Parse, Slot, Value, parse, trim};
pub use create::{CreateFailure, ForgeCreate, TaskDraft};
pub use create_inventory::{
    CreateInventory, DEFAULT_INVENTORY_MAX_PAGES, DEFAULT_INVENTORY_PAGE_SIZE, FrontmatterState,
    IncompleteReason, InventoryCounts, InventoryCoverage, InventoryGraphContext, InventoryIssue,
    InventoryLimitError, InventoryLimits, InventoryRepository, InventoryRevision,
    InventoryWorkState, MAX_INVENTORY_PAGE_SIZE, MAX_INVENTORY_PAGES, RawInventoryIssue,
    RawInventoryObservation, compile_inventory,
};
pub use create_suggestions::{
    AbstainedCandidate, ActionPolarity, AmbiguousMatch, CandidateRevision, CapabilityClause,
    ClauseTokens, CorpusFrequency, CreateSuggestionsReport, DeliveryTarget, DependencyCandidate,
    DirectionalMatch, DraftSuggestionInput, DuplicateCandidate, DuplicateMatch, ExplicitReference,
    FieldEvidence, GraphStatus, InventoryPrecedenceGraph, IssueEvidenceProfile, KnownIssueIds,
    MatchRuleId, MatchedFields, OrderedClausePair, PairRelation, ReferenceRole, SectionField,
    SuggestionCounts, SuggestionDirection, UncertaintyLevel, UncoveredItem, VerbStage,
    analyze_clause_tokens, compare_pair_direction, extract_issue_evidence, normalize_content_word,
    suggest_for_draft,
};
pub use edit::{
    AliasEditRefusal, Checked, Conflict, EditRefusal, ForgeWrite, Proposed, check_alias_edit,
    check_edit, check_edit_with_profile, recheck, reread_edit_body, writer_admitted,
    writer_admitted_in,
};
pub use finding::{
    CODES, Code, ESTIMATE_TOO_LARGE, Finding, LABELS, PARKED_WITHOUT_WORK, PROFILE_RULES,
    RELATIONSHIP_DRIFT, Rule, Severity, code, findings,
};
pub use forge::{Bundle, Forge, LocalRepository, NoLocalRepository, Observations, RecordedForge};
pub use label::Label;
pub use local::{AheadBehind, Branch, BranchScope, Checkout, Worktree};
pub use observation::{
    Actor, Body, Cause, CodeownersFile, Issue, IssueState, Lookup, Missing, NotFound, Observed,
    Parameters, PullRequest, ReadScope, Repo, TRUST_POLICY, TrustParameters,
};
pub use plan::{
    CloseReason, Discovered, Edge, Graph, LinkedPullRequest, Node, NodeStatus, Outcome,
    PlanningProfile, Rejection, UntrustedIssue, UntrustedPullRequest, plan, plan_with_profile,
};
pub use plan_warning::{
    DENSITY_BAND, PLAN_WARNINGS, PlanDetail, PlanWarning, edge_density, plan_warnings,
};
pub use rank::{Ranking, Terms, WeightedCriticalPath, rank, rank_with_profile};
pub use record::{FormatVersion, Kind, MeterClaim, Record, Status, TaskType, VERSION};
pub use reference::{IssueRef, MAX_NUMBER, is_name};
pub use repository_aliases::{
    AliasRefusal, AliasedPlan, ReferenceResolution, RepositoryAlias, RepositoryAliasForge,
    RepositoryAliasInputs, RepositoryBinding, VERIFIED_REPOSITORY_ALIASES_PROFILE,
    plan_with_repository_aliases, verified_alias_home,
};
pub use rewrite::{EdgeEdit, Refusal, Rewrite, rewrite_blocked_by};
pub use shape::{Detail, SHAPE_WARNINGS, ShapeFinding, ShapeWarning, shape_warnings};
pub use title_join::{Joiner, TitleJoin, title_join};
pub use trust::{TRUST_WARNINGS, TrustFinding, TrustSubject, trust_findings};
pub use validate::{Validation, decode, validate};

/// The judgement of one body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Judgement {
    /// The body has no frontmatter block (rule C3).
    NoDocument,
    /// A valid document, its record and its warnings.
    Valid {
        /// The decoded record (rule M4).
        record: Record,
        /// The labels of its warnings (rule V10).
        warnings: BTreeSet<Label>,
    },
    /// An invalid document.
    Invalid(Validation),
}

/// Reads a body and judges it: no document, a valid document with its
/// record, or an invalid document with its violations. With an address,
/// `.id` is also judged under profile rule X1.
#[must_use]
pub fn admit(body: &str, address: Option<&IssueRef>) -> Judgement {
    admit_through(body, address, FormatVersion::V4)
}

/// Judge a document using accepted formats through `latest`.
#[must_use]
pub fn admit_through(body: &str, address: Option<&IssueRef>, latest: FormatVersion) -> Judgement {
    judge_through(&parse(body), address, latest)
}

/// Judge a body already parsed, without reading the same text twice.
pub(crate) fn judge_through(
    parsed: &Parse,
    address: Option<&IssueRef>,
    latest: FormatVersion,
) -> Judgement {
    match parsed {
        Parse::NoDocument => Judgement::NoDocument,
        Parse::Unreadable => Judgement::Invalid(Validation {
            violations: BTreeSet::from([Label::C4]),
            warnings: BTreeSet::new(),
        }),
        Parse::Block(block) => match validate::decode_through(block, address, latest) {
            (validation, Some(record)) if validation.violations.is_empty() => Judgement::Valid {
                record,
                warnings: validation.warnings,
            },
            (validation, _) => Judgement::Invalid(validation),
        },
    }
}
