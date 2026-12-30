//! Deterministic, read-only backlog prerequisite capability audit
//! (`taskalisk/taskalisk#667`).
//!
//! This module owns evaluating required prerequisite capabilities across an
//! existing repository backlog (including apparent frontier tasks, parked or
//! blocked tasks, and active pull requests) without mutating `issue-dag/2`
//! frontmatter or scheduling decisions. It separates recorded `observed_edges`
//! from `proposed_edges`, bounds pairwise comparisons, reports incomplete
//! coverage explicitly, and exposes a modular [`CapabilityAuditRule`] plugin
//! boundary for downstream multi-step workflow, interface, behavioral,
//! structural, and verification rules (`#698`–`#702`).

mod context;
mod evidence;
pub mod rules;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::create_inventory::{CreateInventory, IncompleteReason, InventoryWorkState};
use crate::observation::Repo;
use crate::reference::IssueRef;

pub use context::CapabilityAuditContext;
pub use evidence::{
    AuditedClause, AuditedIssueProfile, RequiredCapabilitySpec, RequirementOrigin,
    SuppliedCapabilitySpec, extract_audited_issue_profile, extract_runtime_profiles,
    extract_version_pin, format_target_label,
};
pub use rules::{
    CORE_CAPABILITY_RULE, CapabilityAuditRule, RULE_CAP_CONFLICT, RULE_CAP_INSUFFICIENT,
    RULE_CAP_MISSING_EDGE, RULE_CAP_NO_PROVIDER, RULE_CAP_SATISFIED, default_rules,
};

/// Versioned rule-set identifier for capability audit reports.
pub const CAPABILITY_AUDIT_RULESET: &str = "taskalisk/capability-audit/1";

/// Maximum backlog issues indexed in one capability audit pass before reporting truncation.
pub const MAX_BACKLOG_ISSUES: usize = 2_000;

/// Default upper bound on pairwise capability comparisons per audit run.
pub const DEFAULT_MAX_PAIR_COMPARISONS: usize = 50_000;

/// Hard upper bound on configurable `--max-comparisons`.
pub const MAX_PAIR_COMPARISONS: usize = 500_000;

/// Validation error when constructing [`CapabilityAuditLimits`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityAuditLimitError {
    /// `max_issues` was outside `1..=MAX_BACKLOG_ISSUES`.
    InvalidMaxIssues(usize),
    /// `max_comparisons` was outside `1..=MAX_PAIR_COMPARISONS`.
    InvalidMaxComparisons(usize),
}

impl fmt::Display for CapabilityAuditLimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMaxIssues(n) => {
                write!(f, "max issues {n} is outside 1..={MAX_BACKLOG_ISSUES}")
            }
            Self::InvalidMaxComparisons(n) => write!(
                f,
                "max comparisons {n} is outside 1..={MAX_PAIR_COMPARISONS}"
            ),
        }
    }
}

impl std::error::Error for CapabilityAuditLimitError {}

/// Bounded work budgets for a backlog capability audit run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapabilityAuditLimits {
    max_issues: usize,
    max_comparisons: usize,
}

impl CapabilityAuditLimits {
    /// Construct validated issue and pairwise-comparison bounds.
    ///
    /// # Errors
    /// Returns [`CapabilityAuditLimitError`] if either bound is zero or exceeds
    /// its hard ceiling.
    pub const fn new(
        max_issues: usize,
        max_comparisons: usize,
    ) -> Result<Self, CapabilityAuditLimitError> {
        if max_issues == 0 || max_issues > MAX_BACKLOG_ISSUES {
            return Err(CapabilityAuditLimitError::InvalidMaxIssues(max_issues));
        }
        if max_comparisons == 0 || max_comparisons > MAX_PAIR_COMPARISONS {
            return Err(CapabilityAuditLimitError::InvalidMaxComparisons(
                max_comparisons,
            ));
        }
        Ok(Self {
            max_issues,
            max_comparisons,
        })
    }

    /// Maximum issues audited before reporting [`AuditIncompleteReason::IssueLimitReached`].
    #[must_use]
    pub const fn max_issues(self) -> usize {
        self.max_issues
    }

    /// Maximum pairwise comparisons allowed before reporting [`AuditIncompleteReason::ComparisonLimitReached`].
    #[must_use]
    pub const fn max_comparisons(self) -> usize {
        self.max_comparisons
    }
}

impl Default for CapabilityAuditLimits {
    fn default() -> Self {
        Self {
            max_issues: MAX_BACKLOG_ISSUES,
            max_comparisons: DEFAULT_MAX_PAIR_COMPARISONS,
        }
    }
}

/// Reason why a capability audit run could not certify complete backlog coverage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AuditIncompleteReason {
    /// Underlying issue inventory reported an incomplete-scan reason.
    Inventory(IncompleteReason),
    /// Inventory contained more issues than `limits.max_issues()`.
    IssueLimitReached,
    /// Pairwise comparison budget reached `limits.max_comparisons()`.
    ComparisonLimitReached,
    /// Open pull request associations could not be observed completely.
    PullRequestInventoryUnavailable,
    /// An explicit external package or repository source observation gap was declared.
    ExternalObservationGap,
}

impl AuditIncompleteReason {
    /// Stable wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inventory(reason) => reason.as_str(),
            Self::IssueLimitReached => "issue_limit_reached",
            Self::ComparisonLimitReached => "comparison_limit_reached",
            Self::PullRequestInventoryUnavailable => "pull_request_inventory_unavailable",
            Self::ExternalObservationGap => "external_observation_gap",
        }
    }
}

/// Execution or platform runtime target extracted from a capability statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuntimeProfile {
    /// Web / DOM / Canvas browser runtime.
    Browser,
    /// Native host binary or CLI runtime.
    Native,
    /// Linux OS / seccomp / epoll target.
    Linux,
    /// macOS / Darwin / Seatbelt target.
    Macos,
    /// Windows OS target.
    Windows,
    /// WebAssembly (`wasm` / `wasm32`) target.
    Wasm,
}

impl RuntimeProfile {
    /// Canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Browser => "browser",
            Self::Native => "native",
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Wasm => "wasm",
        }
    }
}

/// Availability state observed for a required or supplied capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AvailabilityState {
    /// Verified available in baseline observations or a completed provider without unavailability caveats.
    Available,
    /// Promised by an open, non-declined provider task not yet completed.
    PlannedOpen,
    /// Candidate provider was closed as `not_planned` or `duplicate`.
    Declined,
    /// Explicitly marked unavailable, deferred, or absent across complete observations.
    Unavailable,
    /// Coverage or closure state is incomplete; availability cannot be proved or refuted.
    Unverified,
}

impl AvailabilityState {
    /// Stable wire representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::PlannedOpen => "planned_open",
            Self::Declined => "declined",
            Self::Unavailable => "unavailable",
            Self::Unverified => "unverified",
        }
    }
}

/// Explicit condition qualifiers evaluated for a required capability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityCondition {
    /// Logical component, package, or repository scope.
    pub scope: String,
    /// Runtime and delivery target profile (for example `"any"`, `"client"`, `"macos"`, `"browser+client"`).
    pub target: String,
    /// Pinned contract, package, or commit version when specified.
    pub version: Option<String>,
    /// Observed availability classification.
    pub availability: AvailabilityState,
}

/// Bounded source span locating a consumer requirement or provider/baseline witness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceLocation {
    /// Artifact identifier (`"issue:owner/repo#N"` or `"baseline:path"`).
    pub source: String,
    /// Section or source kind (`"Prerequisites"`, `"Acceptance"`, `"Outcome"`, `"dependency_manifest"`, ...).
    pub section: String,
    /// 1-based line number when known.
    pub line: Option<usize>,
    /// Cleaned, bounded single-line excerpt kept strictly as inert data.
    pub excerpt: String,
}

/// Primary capability audit classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapabilityDisposition {
    /// Verified baseline or reachable/completed compatible provider satisfies the requirement.
    Satisfied,
    /// Existing open compatible provider supplies the capability without a recorded `.blocked_by` path.
    MissingEdge,
    /// Complete observations contain explicit requirement evidence with no admissible provider.
    NoKnownProvider,
    /// Explicit contradiction (cycle, reverse reachability, or contradictory guarantees).
    ConflictingEvidence,
    /// Incomplete coverage, unarchived external contract, or ambiguous direction prevents proof or refutation.
    InsufficientInformation,
}

impl CapabilityDisposition {
    /// Stable wire representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Satisfied => "satisfied",
            Self::MissingEdge => "missing_edge",
            Self::NoKnownProvider => "no_known_provider",
            Self::ConflictingEvidence => "conflicting_evidence",
            Self::InsufficientInformation => "insufficient_information",
        }
    }

    /// Whether this finding indicates an unresolved gap, conflict, or verification need.
    #[must_use]
    pub const fn needs_attention(self) -> bool {
        !matches!(self, Self::Satisfied)
    }
}

/// Reachability between consumer and candidate provider in the recorded `.blocked_by` graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObservedReachability {
    /// `provider` is directly listed in `consumer.blocked_by`.
    Direct,
    /// `provider ->+ consumer` holds via a path of length >= 2.
    Transitive,
    /// Neither task reaches the other in recorded `.blocked_by` edges.
    None,
    /// Recorded `.blocked_by` edges run in the opposite direction (`consumer ->+ provider`).
    Reverse,
}

impl ObservedReachability {
    /// Stable wire representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Transitive => "transitive",
            Self::None => "none",
            Self::Reverse => "reverse",
        }
    }
}

/// Reason an inspected existing issue was rejected as a valid capability provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RejectionKind {
    /// Provider targets a disjoint runtime/OS profile (for example `linux` vs `macos`).
    RuntimeProfileMismatch,
    /// Provider covers only a demo/prototype while consumer requires client/production delivery.
    DemoOnly,
    /// Provider specifies an incompatible contract or package version.
    VersionMismatch,
    /// Provider issue was closed as `not_planned` or `duplicate`.
    ProviderDeclined,
    /// Provider issue is closed while explicit evidence marks its capability unavailable.
    ProviderUnavailable,
}

impl RejectionKind {
    /// Stable wire representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RuntimeProfileMismatch => "runtime_profile_mismatch",
            Self::DemoOnly => "demo_only",
            Self::VersionMismatch => "version_mismatch",
            Self::ProviderDeclined => "provider_declined",
            Self::ProviderUnavailable => "provider_unavailable",
        }
    }
}

/// Record of a real existing issue inspected and rejected as an admissible provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RejectedCandidate {
    /// Canonical `owner/repo#N` identity of the rejected issue.
    pub issue: IssueRef,
    /// Lifecycle work state of the rejected issue.
    pub work_state: InventoryWorkState,
    /// Specific condition failure that disqualified the issue.
    pub rejection_kind: RejectionKind,
    /// Human-readable deterministic explanation.
    pub reason: String,
    /// Source span in the rejected issue witnessing the mismatch or unavailability.
    pub location: EvidenceLocation,
}

/// Proposed `.blocked_by +=` repair for a [`CapabilityDisposition::MissingEdge`] finding.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProposedCapabilityEdge {
    /// Upstream provider task (`parent`).
    pub blocker: IssueRef,
    /// Downstream consumer task (`child`).
    pub dependent: IssueRef,
    /// Symbolic edit (`"<dependent>.blocked_by += <blocker>"`).
    pub edit: String,
}

/// One recorded `.blocked_by` edge observed in input frontmatter (left untouched).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObservedGraphEdge {
    /// Declared blocker (`parent`).
    pub blocker: IssueRef,
    /// Declared dependent (`child`).
    pub dependent: IssueRef,
}

/// Deduplicated proposed edge in the audit summary, strictly separate from [`ObservedGraphEdge`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProposedGraphEdge {
    /// Proposed blocker (`parent`).
    pub blocker: IssueRef,
    /// Proposed dependent (`child`).
    pub dependent: IssueRef,
    /// Symbolic `.blocked_by +=` edit.
    pub edit: String,
    /// First rule ID that proposed this edge.
    pub rule_id: String,
}

/// Dependency-free structured detail value for rule-specific witnesses (`#667` and `#698`–`#702`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuditDetailValue {
    /// Null value.
    Null,
    /// Boolean witness.
    Bool(bool),
    /// Signed 64-bit integer witness.
    Int(i64),
    /// UTF-8 string witness.
    Text(String),
    /// Ordered list of detail values.
    List(Vec<Self>),
    /// Canonically sorted key-value map.
    Map(BTreeMap<String, Self>),
}

/// Verified baseline capability or contract observation supplied alongside the issue backlog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaselineCapability {
    /// Stable observation identifier.
    pub id: String,
    /// Component, package, or repository scope.
    pub scope: String,
    /// Verbatim or normalized summary of what the baseline artifact supplies.
    pub summary: String,
    /// Optional target qualifier (`"browser"`, `"native"`, `"client"`, `"demo"`, ...).
    pub target: Option<String>,
    /// Optional pinned version or commit revision.
    pub version: Option<String>,
    /// True when the capability is verified available; false when explicitly observed unavailable.
    pub available: bool,
    /// Explicit scope limitations observed on this baseline interface.
    pub limitations: Vec<String>,
    /// Source span of the baseline observation.
    pub location: EvidenceLocation,
}

/// Documented gap in external or upstream contract observations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalObservationGap {
    /// Stable gap identifier.
    pub id: String,
    /// Package, repository, or contract scope lacking complete observations.
    pub scope: String,
    /// Explanation of what upstream artifact could not be observed.
    pub reason: String,
}

/// Active open pull request linked to one or more tasks in the audited backlog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivePullRequestLink {
    /// Pull request identity (`owner/repo#N`).
    pub pull_request: IssueRef,
    /// Task issues referenced/closed by this open pull request.
    pub closes: Vec<IssueRef>,
}

/// Complete read-only input bundle for [`audit_backlog_capabilities`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityAuditInput {
    /// Compiled repository issue inventory.
    pub inventory: CreateInventory,
    /// Issue and pairwise-comparison bounds.
    pub limits: CapabilityAuditLimits,
    /// Optional active pull requests linked to issues.
    pub active_pull_requests: Vec<ActivePullRequestLink>,
    /// Whether active pull request associations were observed completely.
    pub pull_requests_complete: bool,
    /// Optional pinned repository/contract baseline observations.
    pub baseline_capabilities: Vec<BaselineCapability>,
    /// Optional documented gaps in upstream or external observations.
    pub observation_gaps: Vec<ExternalObservationGap>,
}

impl CapabilityAuditInput {
    /// Construct a backlog capability audit input from a compiled [`CreateInventory`]
    /// with default bounds and no external observations.
    #[must_use]
    pub fn from_inventory(inventory: CreateInventory) -> Self {
        Self {
            inventory,
            limits: CapabilityAuditLimits::default(),
            active_pull_requests: Vec::new(),
            pull_requests_complete: true,
            baseline_capabilities: Vec::new(),
            observation_gaps: Vec::new(),
        }
    }
}

/// One deterministic prerequisite capability finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityFinding {
    /// Rule-set identifier (`CAPABILITY_AUDIT_RULESET`).
    pub rule_set: &'static str,
    /// Specific versioned rule identifier (`"CA-CAP-..."`, `"CA-WORKFLOW-..."`, ...).
    pub rule_id: String,
    /// Consumer issue requiring the capability.
    pub consumer: IssueRef,
    /// Consumer lifecycle work state.
    pub consumer_work_state: InventoryWorkState,
    /// Whether the consumer has zero open declared `.blocked_by` blockers in the inventory.
    pub consumer_in_apparent_frontier: bool,
    /// Active open pull requests linked to `consumer`, sorted canonically.
    pub consumer_active_prs: Vec<IssueRef>,
    /// Normalized summary of the required capability.
    pub required_capability: String,
    /// Evaluated scope, target, version, and availability condition.
    pub condition: CapabilityCondition,
    /// Source span on `consumer` establishing the requirement.
    pub consumer_location: EvidenceLocation,
    /// Matched or conflicting existing provider issue (`None` when no admissible provider exists; never fabricated).
    pub candidate_provider: Option<IssueRef>,
    /// Source span on the provider issue, baseline observation, or near-miss witness when present.
    pub provider_location: Option<EvidenceLocation>,
    /// Existing issues inspected and rejected due to target, version, or availability mismatch.
    pub rejected_candidates: Vec<RejectedCandidate>,
    /// Evaluated disposition.
    pub disposition: CapabilityDisposition,
    /// Reachability in the recorded `.blocked_by` graph.
    pub observed_reachability: ObservedReachability,
    /// Proposed `.blocked_by +=` repair when `disposition == MissingEdge` and target is actionable.
    pub proposed_edge: Option<ProposedCapabilityEdge>,
    /// Deterministic explanation of the result.
    pub reason: String,
    /// Actionable verification question when evidence stops (`Some` on `InsufficientInformation`).
    pub verification_question: Option<String>,
    /// Rule-specific structured witness fields.
    pub details: BTreeMap<String, AuditDetailValue>,
}

/// Aggregate finding counts by [`CapabilityDisposition`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CapabilityDispositionCounts {
    /// Total findings emitted.
    pub total: usize,
    /// `satisfied` count.
    pub satisfied: usize,
    /// `missing_edge` count.
    pub missing_edge: usize,
    /// `no_known_provider` count.
    pub no_known_provider: usize,
    /// `conflicting_evidence` count.
    pub conflicting_evidence: usize,
    /// `insufficient_information` count.
    pub insufficient_information: usize,
}

/// Coverage and bounded-comparison telemetry for a capability audit run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityAuditCoverage {
    /// True if and only if `reasons` is empty.
    pub complete: bool,
    /// Sorted, deduplicated reasons when `complete` is `false`.
    pub reasons: Vec<AuditIncompleteReason>,
    /// Number of backlog issues indexed within `max_issues`.
    pub issues_audited: usize,
    /// Configured `max_issues` bound.
    pub max_issues: usize,
    /// Number of pairwise comparisons executed.
    pub comparisons_run: usize,
    /// Configured `max_comparisons` bound.
    pub max_comparisons: usize,
}

/// Complete deterministic backlog capability audit report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityAuditReport {
    /// Canonical (when verified) or requested repository identity.
    pub repository: Repo,
    /// Rule-set identifier (`CAPABILITY_AUDIT_RULESET`).
    pub rule_set: &'static str,
    /// Canonical SHA-256 fingerprint of the audited [`CreateInventory`].
    pub inventory_fingerprint: String,
    /// Completeness and comparison budget report.
    pub coverage: CapabilityAuditCoverage,
    /// Recorded `.blocked_by` edges observed in input frontmatter (unchanged).
    pub observed_edges: Vec<ObservedGraphEdge>,
    /// Proposed `.blocked_by +=` edges derived from `missing_edge` findings.
    pub proposed_edges: Vec<ProposedGraphEdge>,
    /// Canonically ordered capability findings.
    pub findings: Vec<CapabilityFinding>,
    /// Counts by disposition.
    pub counts: CapabilityDispositionCounts,
}

/// Run the default `taskalisk/capability-audit/1` rule set over `input`.
#[must_use]
pub fn audit_backlog_capabilities(input: &CapabilityAuditInput) -> CapabilityAuditReport {
    let rules = default_rules();
    audit_backlog_capabilities_with_rules(input, &rules)
}

/// Run an explicit slice of [`CapabilityAuditRule`] implementations over `input`.
///
/// Findings and proposed edges are sorted canonically so permuted input or
/// pagination order always produces identical output.
#[must_use]
pub fn audit_backlog_capabilities_with_rules(
    input: &CapabilityAuditInput,
    rules: &[&dyn CapabilityAuditRule],
) -> CapabilityAuditReport {
    let ctx = CapabilityAuditContext::new(input);
    let mut findings = Vec::new();
    for rule in rules {
        rule.evaluate(&ctx, &mut findings);
    }

    findings.sort_by(|a, b| {
        (
            &a.consumer,
            a.consumer_location.line.unwrap_or(0),
            &a.consumer_location.section,
            &a.required_capability,
            &a.rule_id,
            a.disposition,
            &a.candidate_provider,
        )
            .cmp(&(
                &b.consumer,
                b.consumer_location.line.unwrap_or(0),
                &b.consumer_location.section,
                &b.required_capability,
                &b.rule_id,
                b.disposition,
                &b.candidate_provider,
            ))
    });

    let mut counts = CapabilityDispositionCounts {
        total: findings.len(),
        ..CapabilityDispositionCounts::default()
    };
    let mut proposed_map: BTreeMap<(IssueRef, IssueRef), ProposedGraphEdge> = BTreeMap::new();
    for finding in &findings {
        match finding.disposition {
            CapabilityDisposition::Satisfied => {
                counts.satisfied = counts.satisfied.saturating_add(1);
            }
            CapabilityDisposition::MissingEdge => {
                counts.missing_edge = counts.missing_edge.saturating_add(1);
            }
            CapabilityDisposition::NoKnownProvider => {
                counts.no_known_provider = counts.no_known_provider.saturating_add(1);
            }
            CapabilityDisposition::ConflictingEvidence => {
                counts.conflicting_evidence = counts.conflicting_evidence.saturating_add(1);
            }
            CapabilityDisposition::InsufficientInformation => {
                counts.insufficient_information = counts.insufficient_information.saturating_add(1);
            }
        }
        if let Some(edge) = &finding.proposed_edge {
            proposed_map
                .entry((edge.blocker.clone(), edge.dependent.clone()))
                .or_insert_with(|| ProposedGraphEdge {
                    blocker: edge.blocker.clone(),
                    dependent: edge.dependent.clone(),
                    edit: edge.edit.clone(),
                    rule_id: finding.rule_id.clone(),
                });
        }
    }

    let mut reasons: BTreeSet<AuditIncompleteReason> = input
        .inventory
        .coverage
        .reasons
        .iter()
        .copied()
        .map(AuditIncompleteReason::Inventory)
        .collect();
    if ctx.issue_limit_reached() {
        reasons.insert(AuditIncompleteReason::IssueLimitReached);
    }
    if ctx.comparison_limit_reached() {
        reasons.insert(AuditIncompleteReason::ComparisonLimitReached);
    }
    if !input.pull_requests_complete {
        reasons.insert(AuditIncompleteReason::PullRequestInventoryUnavailable);
    }
    if !input.observation_gaps.is_empty() {
        reasons.insert(AuditIncompleteReason::ExternalObservationGap);
    }

    let reasons_vec: Vec<AuditIncompleteReason> = reasons.into_iter().collect();
    let coverage = CapabilityAuditCoverage {
        complete: reasons_vec.is_empty(),
        reasons: reasons_vec,
        issues_audited: ctx.issues().len(),
        max_issues: input.limits.max_issues(),
        comparisons_run: ctx.comparisons_run(),
        max_comparisons: input.limits.max_comparisons(),
    };

    CapabilityAuditReport {
        repository: ctx.repository().clone(),
        rule_set: CAPABILITY_AUDIT_RULESET,
        inventory_fingerprint: input.inventory.inventory_fingerprint.clone(),
        coverage,
        observed_edges: ctx.observed_edges().to_vec(),
        proposed_edges: proposed_map.into_values().collect(),
        findings,
        counts,
    }
}
