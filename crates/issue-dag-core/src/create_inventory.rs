//! Read-only repository issue inventory domain model and deterministic
//! compilation for `taskalisk create` preflight (`taskalisk/taskalisk#663`).
//!
//! This module owns the domain representation of observed repository issues
//! (open, parked, blocked, active, reopened, unmodeled, completed, and
//! declined), pagination coverage and incomplete-scan reasons, frontmatter
//! graph context extraction (including historical `.id` spellings), and the
//! canonical SHA-256 inventory fingerprint. It performs no I/O and never
//! follows cross-repository references.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::num::NonZeroU64;

use crate::carrier::{Parse, parse};
use crate::label::Label;
use crate::observation::{Actor, IssueState, Repo};
use crate::record::{FormatVersion, Kind, MeterClaim, Record, Status, TaskType};
use crate::reference::IssueRef;
use crate::validate::decode_through;

/// Default page size requested per repository issue page.
pub const DEFAULT_INVENTORY_PAGE_SIZE: usize = 100;

/// Default maximum number of pages read before reporting truncation.
pub const DEFAULT_INVENTORY_MAX_PAGES: usize = 50;

/// Upper bound on configurable `--max-pages`.
pub const MAX_INVENTORY_PAGES: usize = 1_000;

/// Maximum page size accepted by GitHub REST pagination.
pub const MAX_INVENTORY_PAGE_SIZE: usize = 100;

/// Validation error when constructing [`InventoryLimits`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryLimitError {
    /// `page_size` was outside `1..=MAX_INVENTORY_PAGE_SIZE`.
    InvalidPageSize(usize),
    /// `max_pages` was outside `1..=MAX_INVENTORY_PAGES`.
    InvalidMaxPages(usize),
}

impl core::fmt::Display for InventoryLimitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidPageSize(size) => write!(
                f,
                "inventory page size {size} is outside 1..={MAX_INVENTORY_PAGE_SIZE}"
            ),
            Self::InvalidMaxPages(pages) => write!(
                f,
                "inventory max pages {pages} is outside 1..={MAX_INVENTORY_PAGES}"
            ),
        }
    }
}

impl std::error::Error for InventoryLimitError {}

/// Validated pagination bounds for an issue inventory scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InventoryLimits {
    page_size: usize,
    max_pages: usize,
}

impl InventoryLimits {
    /// Construct validated pagination limits.
    ///
    /// # Errors
    /// Returns [`InventoryLimitError`] if `page_size` is outside `1..=100` or
    /// `max_pages` is outside `1..=1000`.
    pub const fn new(page_size: usize, max_pages: usize) -> Result<Self, InventoryLimitError> {
        if page_size == 0 || page_size > MAX_INVENTORY_PAGE_SIZE {
            return Err(InventoryLimitError::InvalidPageSize(page_size));
        }
        if max_pages == 0 || max_pages > MAX_INVENTORY_PAGES {
            return Err(InventoryLimitError::InvalidMaxPages(max_pages));
        }
        Ok(Self {
            page_size,
            max_pages,
        })
    }

    /// Items requested per page.
    #[must_use]
    pub const fn page_size(self) -> usize {
        self.page_size
    }

    /// Maximum pages allowed before stopping and reporting truncation.
    #[must_use]
    pub const fn max_pages(self) -> usize {
        self.max_pages
    }
}

impl Default for InventoryLimits {
    fn default() -> Self {
        Self {
            page_size: DEFAULT_INVENTORY_PAGE_SIZE,
            max_pages: DEFAULT_INVENTORY_MAX_PAGES,
        }
    }
}

/// Stable reason explaining why an issue inventory scan could not certify
/// complete repository coverage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IncompleteReason {
    /// The target repository redirected or returned rows for another repository.
    AmbiguousRedirect,
    /// A repository or page request failed, or returned malformed data.
    PageFailure,
    /// GitHub refused access (HTTP 401/403 or insufficient permissions).
    PermissionDenied,
    /// GitHub rate-limited the request (HTTP 429 or rate-limit refusal).
    RateLimited,
    /// Pagination returned the same issue revision on more than one page.
    RepeatedPage,
    /// Pagination observed conflicting issue or repository revisions mid-scan.
    StaleObservation,
    /// Pagination stopped at `max_pages` while further pages could remain.
    Truncated,
}

impl IncompleteReason {
    /// Every reason in canonical sort order.
    pub const ALL: [Self; 7] = [
        Self::AmbiguousRedirect,
        Self::PageFailure,
        Self::PermissionDenied,
        Self::RateLimited,
        Self::RepeatedPage,
        Self::StaleObservation,
        Self::Truncated,
    ];

    /// Stable machine wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AmbiguousRedirect => "ambiguous_redirect",
            Self::PageFailure => "page_failure",
            Self::PermissionDenied => "permission_denied",
            Self::RateLimited => "rate_limited",
            Self::RepeatedPage => "repeated_page",
            Self::StaleObservation => "stale_observation",
            Self::Truncated => "truncated",
        }
    }

    /// Parse a wire reason identifier.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.as_str() == text)
    }

    /// Whether retrying later without changing permissions or flags may succeed.
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(
            self,
            Self::PageFailure | Self::RateLimited | Self::RepeatedPage | Self::StaleObservation
        )
    }
}

/// Requested and observed repository identity for an inventory scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryRepository {
    /// Repository address passed to `--repo`.
    pub requested: Repo,
    /// Canonical repository name reported by GitHub, when observed.
    pub canonical: Option<Repo>,
    /// Numeric GitHub database ID of the repository, when observed.
    pub database_id: Option<NonZeroU64>,
}

/// One raw issue row collected from a repository page or offline capture.
///
/// All text fields (`title`, `body`, `state_reason`, `author_association`) are
/// untrusted data and never interpreted as instructions or used to widen read
/// scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawInventoryIssue {
    /// Repository-local issue number.
    pub number: u64,
    /// Repository reported on the issue row itself (`repository_url`), when present.
    pub repository: Option<Repo>,
    /// Numeric GitHub database ID of the issue, when present.
    pub database_id: Option<u64>,
    /// Issue title as data.
    pub title: String,
    /// Raw issue body text as data.
    pub body: String,
    /// Open or closed state.
    pub state: IssueState,
    /// Optional raw `state_reason` (for example `"completed"`, `"not_planned"`, `"reopened"`).
    pub state_reason: Option<String>,
    /// Whether the issue was explicitly observed as reopened.
    pub reopened: bool,
    /// Creation timestamp (ISO 8601 UTC), when reported.
    pub created_at: Option<String>,
    /// Last-updated timestamp (ISO 8601 UTC), when reported.
    pub updated_at: Option<String>,
    /// Effective close timestamp (ISO 8601 UTC), when reported.
    pub closed_at: Option<String>,
    /// Issue author, or `None` for a deleted account.
    pub author: Option<Actor>,
    /// Author association reported for the target repository.
    pub author_association: Option<String>,
}

/// Complete raw input to [`compile_inventory`], produced live or from a capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawInventoryObservation {
    /// Initial repository identity observation.
    pub repository: InventoryRepository,
    /// Post-scan canonical repository name from a multi-page recheck, when run.
    pub post_scan_canonical: Option<Repo>,
    /// Post-scan numeric repository ID from a multi-page recheck, when run.
    pub post_scan_database_id: Option<NonZeroU64>,
    /// Pagination bounds configured for the scan.
    pub limits: InventoryLimits,
    /// Number of issue pages successfully decoded.
    pub pages_read: usize,
    /// Upstream-reported total issue count, when the transport provides one.
    pub total_reported: Option<u64>,
    /// Pull requests encountered on issue pages and excluded from the inventory.
    pub excluded_pull_requests: u64,
    /// Whether pagination hit `limits.max_pages()` on a full page.
    pub truncated_by_limit: bool,
    /// Incomplete-coverage reasons observed directly by the transport adapter.
    pub transport_reasons: BTreeSet<IncompleteReason>,
    /// Collected raw issue rows in arrival order.
    pub raw_issues: Vec<RawInventoryIssue>,
}

/// Effective lifecycle work state of one collected issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InventoryWorkState {
    /// Open modeled issue with default readiness.
    Open,
    /// Open modeled issue declaring `.status: active`.
    Active,
    /// Open modeled issue declaring `.status: parked`.
    Parked,
    /// Open modeled issue declaring `.status: blocked` or `.deferred`.
    Blocked,
    /// Open issue that was previously closed and reopened.
    Reopened,
    /// Open issue without valid `issue-dag` frontmatter.
    Unmodeled,
    /// Closed issue completed (`state_reason: completed`).
    Completed,
    /// Closed issue declined (`state_reason: not_planned` or `duplicate`).
    Declined,
    /// Closed issue with no `completed` or `not_planned` close reason.
    Closed,
}

impl InventoryWorkState {
    /// Stable wire representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Active => "active",
            Self::Parked => "parked",
            Self::Blocked => "blocked",
            Self::Reopened => "reopened",
            Self::Unmodeled => "unmodeled",
            Self::Completed => "completed",
            Self::Declined => "declined",
            Self::Closed => "closed",
        }
    }
}

/// Revision metadata preserved for an inventory issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryRevision {
    /// Numeric GitHub database ID of the issue, when observed.
    pub database_id: Option<u64>,
    /// Lowercase hexadecimal SHA-256 of the LF-normalized body text.
    pub body_sha256: String,
    /// Creation timestamp, when observed.
    pub created_at: Option<String>,
    /// Last-updated timestamp, when observed.
    pub updated_at: Option<String>,
    /// Effective close timestamp, when observed.
    pub closed_at: Option<String>,
    /// Author metadata, or `None` for a deleted account.
    pub author: Option<Actor>,
    /// Author association in the target repository.
    pub author_association: Option<String>,
}

/// Frontmatter status of an observed issue body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrontmatterState {
    /// Valid `issue-dag` document whose `.id` matches the canonical address.
    Valid,
    /// Valid `issue-dag` document except `.id` uses a historical spelling (`X1`).
    StaleId,
    /// Frontmatter block is unreadable or violates `issue-dag` rules.
    Invalid,
    /// Body has no `issue-dag` frontmatter block (`C3`).
    Unmodeled,
}

impl FrontmatterState {
    /// Stable wire representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::StaleId => "stale_id",
            Self::Invalid => "invalid",
            Self::Unmodeled => "unmodeled",
        }
    }

    /// Whether decoded `issue-dag` graph fields are available.
    #[must_use]
    pub const fn is_modeled(self) -> bool {
        matches!(self, Self::Valid | Self::StaleId)
    }
}

/// Graph context extracted from an issue's frontmatter as inert data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryGraphContext {
    /// Frontmatter validity classification.
    pub frontmatter: FrontmatterState,
    /// Declared `.dag` format version when modeled.
    pub format: Option<&'static str>,
    /// Authored `.id` value when modeled (reveals old repository spellings).
    pub authored_id: Option<IssueRef>,
    /// Whether `authored_id` matches the canonical repository and number.
    pub id_matches_canonical: Option<bool>,
    /// `.kind` (`task` or `container`) when modeled.
    pub kind: Option<Kind>,
    /// `.type` when modeled as a task.
    pub task_type: Option<TaskType>,
    /// `.status` when declared on a modeled record.
    pub declared_status: Option<Status>,
    /// Whether `.deferred` is set on the modeled record.
    pub deferred: bool,
    /// Optional `.deferred` text kept in memory as data for downstream callers.
    pub deferred_reason: Option<String>,
    /// `.size_hours` when declared.
    pub size_hours: Option<u32>,
    /// Declared `.blocked_by` references kept strictly as inert data.
    pub blocked_by: Vec<IssueRef>,
    /// Declared `.children` references kept strictly as inert data.
    pub children: Vec<IssueRef>,
    /// Declared `.holds` resource keys, sorted.
    pub holds: Vec<String>,
    /// Declared `.meters` claims.
    pub meters: Vec<MeterClaim>,
    /// Issues in this same collected inventory whose `.blocked_by` names this issue.
    pub blocks_in_inventory: Vec<IssueRef>,
    /// Sorted rule labels when `frontmatter` is `StaleId` or `Invalid`.
    pub violations: Vec<&'static str>,
}

/// One canonically ordered issue in a compiled [`CreateInventory`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryIssue {
    /// Authoritative canonical issue identity (`canonical_repo#number`).
    pub id: IssueRef,
    /// Issue number in ascending inventory order.
    pub number: u64,
    /// Issue title kept strictly as data.
    pub title: String,
    /// LF-normalized issue body kept strictly as data for downstream ranking.
    pub body: String,
    /// Open or closed state.
    pub state: IssueState,
    /// Normalized lowercase close/reopen state reason, when present.
    pub state_reason: Option<String>,
    /// Whether the issue is known to have been reopened.
    pub reopened: bool,
    /// Whether valid or `stale_id` `issue-dag` frontmatter was decoded.
    pub modeled: bool,
    /// Classified lifecycle and readiness state.
    pub work_state: InventoryWorkState,
    /// Revision evidence (`body_sha256`, timestamps, author).
    pub revision: InventoryRevision,
    /// Frontmatter graph context and within-inventory dependents.
    pub graph: InventoryGraphContext,
}

/// Coverage report for a [`CreateInventory`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryCoverage {
    /// True if and only if `reasons` is empty and every page was verified.
    pub complete: bool,
    /// Number of issue pages read.
    pub pages_read: usize,
    /// Maximum pages configured for the scan.
    pub max_pages: usize,
    /// Upstream-reported total count, when provided.
    pub total_reported: Option<u64>,
    /// Unique canonical issues retained in `issues`.
    pub issues_collected: usize,
    /// Pull request items excluded during collection.
    pub excluded_pull_requests: u64,
    /// Sorted, deduplicated reasons when `complete` is `false`.
    pub reasons: Vec<IncompleteReason>,
}

/// Aggregate counts by state and classification across `issues`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InventoryCounts {
    /// Total issues collected (`open + closed`).
    pub total: usize,
    /// Open issues.
    pub open: usize,
    /// Closed issues.
    pub closed: usize,
    /// Issues with `valid` or `stale_id` frontmatter.
    pub modeled: usize,
    /// Issues without usable frontmatter (`unmodeled` or `invalid`).
    pub unmodeled: usize,
    /// Open modeled issues declaring `.status: parked`.
    pub parked: usize,
    /// Closed issues with `work_state == Completed`.
    pub completed: usize,
    /// Closed issues with `work_state == Declined`.
    pub declined: usize,
    /// Issues with `reopened == true`.
    pub reopened: usize,
}

/// Compiled, deterministically ordered repository issue inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateInventory {
    /// Repository identity observed for the scan.
    pub repository: InventoryRepository,
    /// Pagination limits in force.
    pub limits: InventoryLimits,
    /// Coverage state and any incomplete-scan reasons.
    pub coverage: InventoryCoverage,
    /// Aggregate lifecycle and modeling counts.
    pub counts: InventoryCounts,
    /// Issues ordered deterministically by `number` ascending.
    pub issues: Vec<InventoryIssue>,
    /// Lowercase 64-hex SHA-256 over the canonical inventory representation.
    pub inventory_fingerprint: String,
}

/// Normalize CRLF and lone CR line endings to LF.
#[must_use]
pub fn normalize_lf(text: &str) -> String {
    if !text.as_bytes().contains(&b'\r') {
        return text.to_owned();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Compile a raw inventory observation into a deterministic [`CreateInventory`].
///
/// Orders issues by number ascending, derives reverse in-inventory `blocks`
/// edges without following external references, classifies incomplete coverage
/// reasons, and computes the canonical `inventory_fingerprint`.
#[must_use]
pub fn compile_inventory(observation: &RawInventoryObservation) -> CreateInventory {
    let mut reasons = observation.transport_reasons.clone();
    if observation.truncated_by_limit {
        reasons.insert(IncompleteReason::Truncated);
    }
    if observation.pages_read > observation.limits.max_pages() {
        reasons.insert(IncompleteReason::PageFailure);
    }
    check_repository_identity(observation, &mut reasons);
    if observation.pages_read == 0 && reasons.is_empty() {
        reasons.insert(IncompleteReason::PageFailure);
    }

    let target_repo = match &observation.repository.canonical {
        Some(canonical) if *canonical == observation.repository.requested => canonical.clone(),
        _ => observation.repository.requested.clone(),
    };

    let mut by_number: BTreeMap<u64, InventoryIssue> = BTreeMap::new();
    for raw in &observation.raw_issues {
        if let Some(row_repo) = &raw.repository
            && *row_repo != target_repo
        {
            reasons.insert(IncompleteReason::AmbiguousRedirect);
            continue;
        }
        let Some(id) = IssueRef::parse(&format!("{target_repo}#{}", raw.number)) else {
            reasons.insert(IncompleteReason::PageFailure);
            continue;
        };
        if timestamps_inverted(raw.created_at.as_deref(), raw.updated_at.as_deref()) {
            reasons.insert(IncompleteReason::StaleObservation);
        }
        let candidate = build_issue(id, raw);
        if let Some(existing) = by_number.get(&candidate.number) {
            if same_revision(existing, &candidate) {
                reasons.insert(IncompleteReason::RepeatedPage);
            } else {
                reasons.insert(IncompleteReason::StaleObservation);
                if prefers_newer(existing, &candidate) {
                    by_number.insert(candidate.number, candidate);
                }
            }
        } else {
            by_number.insert(candidate.number, candidate);
        }
    }

    populate_reverse_blocks(&mut by_number);
    let issues: Vec<InventoryIssue> = by_number.into_values().collect();
    if reasons.is_empty()
        && let Some(total) = observation.total_reported
        && u64::try_from(issues.len())
            .unwrap_or(u64::MAX)
            .saturating_add(observation.excluded_pull_requests)
            < total
    {
        reasons.insert(IncompleteReason::PageFailure);
    }
    let counts = compute_counts(&issues);
    let reasons_vec: Vec<IncompleteReason> = reasons.into_iter().collect();
    let coverage = InventoryCoverage {
        complete: reasons_vec.is_empty(),
        pages_read: observation.pages_read,
        max_pages: observation.limits.max_pages(),
        total_reported: observation.total_reported,
        issues_collected: issues.len(),
        excluded_pull_requests: observation.excluded_pull_requests,
        reasons: reasons_vec,
    };
    let inventory_fingerprint = compute_fingerprint(
        &observation.repository,
        observation.limits,
        &coverage,
        &issues,
    );

    CreateInventory {
        repository: observation.repository.clone(),
        limits: observation.limits,
        coverage,
        counts,
        issues,
        inventory_fingerprint,
    }
}

fn check_repository_identity(
    observation: &RawInventoryObservation,
    reasons: &mut BTreeSet<IncompleteReason>,
) {
    match &observation.repository.canonical {
        None => {
            if reasons.is_empty() {
                reasons.insert(IncompleteReason::PageFailure);
            }
        }
        Some(canonical) => {
            if *canonical != observation.repository.requested {
                reasons.insert(IncompleteReason::AmbiguousRedirect);
            }
            if let Some(after) = &observation.post_scan_canonical
                && after != canonical
            {
                reasons.insert(IncompleteReason::AmbiguousRedirect);
                reasons.insert(IncompleteReason::StaleObservation);
            }
        }
    }
    if observation.repository.database_id.is_none() && reasons.is_empty() {
        reasons.insert(IncompleteReason::PageFailure);
    }
    if let Some(after_id) = observation.post_scan_database_id
        && observation.repository.database_id != Some(after_id)
    {
        reasons.insert(IncompleteReason::AmbiguousRedirect);
        reasons.insert(IncompleteReason::StaleObservation);
    }
}

fn timestamps_inverted(created_at: Option<&str>, updated_at: Option<&str>) -> bool {
    match (created_at, updated_at) {
        (Some(created), Some(updated)) if is_iso_utc(created) && is_iso_utc(updated) => {
            updated < created
        }
        _ => false,
    }
}

fn is_iso_utc(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 20
        && bytes.iter().enumerate().all(|(idx, byte)| match idx {
            4 | 7 => *byte == b'-',
            10 => *byte == b'T',
            13 | 16 => *byte == b':',
            19 => *byte == b'Z',
            _ => byte.is_ascii_digit(),
        })
}

fn revision_ordering_key(issue: &InventoryIssue) -> impl Ord + '_ {
    let state_rank = match issue.state {
        IssueState::Open => 0_u8,
        IssueState::Closed => 1_u8,
    };
    let author_key = issue
        .revision
        .author
        .as_ref()
        .map(|actor| (actor.login.as_str(), actor.actor_type.as_str()));
    (
        &issue.revision.updated_at,
        &issue.revision.body_sha256,
        state_rank,
        &issue.state_reason,
        issue.reopened,
        &issue.title,
        &issue.body,
        issue.revision.database_id,
        &issue.revision.created_at,
        &issue.revision.closed_at,
        author_key,
        &issue.revision.author_association,
    )
}

fn same_revision(left: &InventoryIssue, right: &InventoryIssue) -> bool {
    revision_ordering_key(left) == revision_ordering_key(right)
}

fn prefers_newer(existing: &InventoryIssue, candidate: &InventoryIssue) -> bool {
    revision_ordering_key(candidate) > revision_ordering_key(existing)
}

fn build_issue(id: IssueRef, raw: &RawInventoryIssue) -> InventoryIssue {
    let body = normalize_lf(&raw.body);
    let body_sha256 = sha256_hex(body.as_bytes());
    let state_reason = raw
        .state_reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let reopened = raw.reopened || state_reason.as_deref() == Some("reopened");
    let graph = extract_graph_context(&raw.body, &id);
    let modeled = graph.frontmatter.is_modeled();
    let work_state = classify_work_state(raw.state, state_reason.as_deref(), reopened, &graph);

    InventoryIssue {
        id,
        number: raw.number,
        title: raw.title.clone(),
        body,
        state: raw.state,
        state_reason,
        reopened,
        modeled,
        work_state,
        revision: InventoryRevision {
            database_id: raw.database_id,
            body_sha256,
            created_at: raw.created_at.clone(),
            updated_at: raw.updated_at.clone(),
            closed_at: raw.closed_at.clone(),
            author: raw.author.clone(),
            author_association: raw.author_association.clone(),
        },
        graph,
    }
}

fn classify_work_state(
    state: IssueState,
    state_reason: Option<&str>,
    reopened: bool,
    graph: &InventoryGraphContext,
) -> InventoryWorkState {
    match state {
        IssueState::Closed => match state_reason {
            Some("completed") => InventoryWorkState::Completed,
            Some("not_planned" | "duplicate") => InventoryWorkState::Declined,
            _ => InventoryWorkState::Closed,
        },
        IssueState::Open => {
            if graph.frontmatter.is_modeled() {
                if graph.deferred || graph.declared_status == Some(Status::Blocked) {
                    InventoryWorkState::Blocked
                } else if graph.declared_status == Some(Status::Parked) {
                    InventoryWorkState::Parked
                } else if graph.declared_status == Some(Status::Active) {
                    InventoryWorkState::Active
                } else if reopened {
                    InventoryWorkState::Reopened
                } else {
                    InventoryWorkState::Open
                }
            } else if reopened {
                InventoryWorkState::Reopened
            } else {
                InventoryWorkState::Unmodeled
            }
        }
    }
}

fn extract_graph_context(body: &str, canonical_id: &IssueRef) -> InventoryGraphContext {
    match parse(body) {
        Parse::NoDocument => empty_graph(FrontmatterState::Unmodeled, Vec::new()),
        Parse::Unreadable => empty_graph(FrontmatterState::Invalid, vec![Label::C4.as_str()]),
        Parse::Block(block) => {
            let (validation, decoded) =
                decode_through(&block, Some(canonical_id), FormatVersion::V4);
            let violations: Vec<&'static str> = validation
                .violations
                .iter()
                .map(|label| label.as_str())
                .collect();
            match decoded {
                Some(record) if validation.violations.is_empty() => {
                    graph_from_record(FrontmatterState::Valid, record, true, Vec::new())
                }
                Some(record)
                    if validation.violations.len() == 1
                        && validation.violations.contains(&Label::X1) =>
                {
                    graph_from_record(FrontmatterState::StaleId, record, false, violations)
                }
                _ => empty_graph(FrontmatterState::Invalid, violations),
            }
        }
    }
}

const fn empty_graph(
    frontmatter: FrontmatterState,
    violations: Vec<&'static str>,
) -> InventoryGraphContext {
    InventoryGraphContext {
        frontmatter,
        format: None,
        authored_id: None,
        id_matches_canonical: None,
        kind: None,
        task_type: None,
        declared_status: None,
        deferred: false,
        deferred_reason: None,
        size_hours: None,
        blocked_by: Vec::new(),
        children: Vec::new(),
        holds: Vec::new(),
        meters: Vec::new(),
        blocks_in_inventory: Vec::new(),
        violations,
    }
}

fn graph_from_record(
    frontmatter: FrontmatterState,
    record: Record,
    id_matches_canonical: bool,
    violations: Vec<&'static str>,
) -> InventoryGraphContext {
    let format = Some(record.version());
    InventoryGraphContext {
        frontmatter,
        format,
        authored_id: Some(record.id),
        id_matches_canonical: Some(id_matches_canonical),
        kind: Some(record.kind),
        task_type: record.task_type,
        declared_status: record.status,
        deferred: record.deferred.is_some(),
        deferred_reason: record.deferred,
        size_hours: record.size_hours,
        blocked_by: record.blocked_by.unwrap_or_default(),
        children: record.children.unwrap_or_default(),
        holds: record.holds.into_iter().collect(),
        meters: record.meters,
        blocks_in_inventory: Vec::new(),
        violations,
    }
}

fn populate_reverse_blocks(by_number: &mut BTreeMap<u64, InventoryIssue>) {
    let mut reverse: BTreeMap<IssueRef, BTreeSet<IssueRef>> = BTreeMap::new();
    let known: BTreeSet<IssueRef> = by_number.values().map(|issue| issue.id.clone()).collect();
    for issue in by_number.values() {
        for prerequisite in &issue.graph.blocked_by {
            if known.contains(prerequisite) {
                reverse
                    .entry(prerequisite.clone())
                    .or_default()
                    .insert(issue.id.clone());
            }
        }
    }
    for issue in by_number.values_mut() {
        if let Some(dependents) = reverse.remove(&issue.id) {
            issue.graph.blocks_in_inventory = dependents.into_iter().collect();
        }
    }
}

fn compute_counts(issues: &[InventoryIssue]) -> InventoryCounts {
    let mut counts = InventoryCounts {
        total: issues.len(),
        ..InventoryCounts::default()
    };
    for issue in issues {
        match issue.state {
            IssueState::Open => counts.open = counts.open.saturating_add(1),
            IssueState::Closed => counts.closed = counts.closed.saturating_add(1),
        }
        if issue.modeled {
            counts.modeled = counts.modeled.saturating_add(1);
        } else {
            counts.unmodeled = counts.unmodeled.saturating_add(1);
        }
        if issue.state == IssueState::Open && issue.graph.declared_status == Some(Status::Parked) {
            counts.parked = counts.parked.saturating_add(1);
        }
        if issue.work_state == InventoryWorkState::Completed {
            counts.completed = counts.completed.saturating_add(1);
        }
        if issue.work_state == InventoryWorkState::Declined {
            counts.declined = counts.declined.saturating_add(1);
        }
        if issue.reopened {
            counts.reopened = counts.reopened.saturating_add(1);
        }
    }
    counts
}

/// Length-prefixed canonical encoding hashed with SHA-256 so that no delimiter
/// collision is possible across strings, optional fields, or issue boundaries.
fn compute_fingerprint(
    repository: &InventoryRepository,
    limits: InventoryLimits,
    coverage: &InventoryCoverage,
    issues: &[InventoryIssue],
) -> String {
    let mut buf = Vec::new();
    push_str(&mut buf, "taskalisk.create_inventory/1.0.0");
    push_str(&mut buf, &repository.requested.to_string());
    push_opt_str(
        &mut buf,
        repository
            .canonical
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
    );
    push_opt_u64(&mut buf, repository.database_id.map(NonZeroU64::get));
    push_u64(
        &mut buf,
        u64::try_from(limits.page_size()).unwrap_or(u64::MAX),
    );
    push_u64(
        &mut buf,
        u64::try_from(limits.max_pages()).unwrap_or(u64::MAX),
    );
    buf.push(u8::from(coverage.complete));
    push_opt_u64(&mut buf, coverage.total_reported);
    push_u64(&mut buf, coverage.excluded_pull_requests);
    push_u64(
        &mut buf,
        u64::try_from(coverage.reasons.len()).unwrap_or(u64::MAX),
    );
    for reason in &coverage.reasons {
        push_str(&mut buf, reason.as_str());
    }
    push_u64(&mut buf, u64::try_from(issues.len()).unwrap_or(u64::MAX));
    for issue in issues {
        encode_issue_for_fingerprint(&mut buf, issue);
    }
    sha256_hex(&buf)
}

fn encode_issue_for_fingerprint(buf: &mut Vec<u8>, issue: &InventoryIssue) {
    push_str(buf, &issue.id.to_string());
    push_u64(buf, issue.number);
    push_str(buf, &issue.title);
    push_str(
        buf,
        match issue.state {
            IssueState::Open => "open",
            IssueState::Closed => "closed",
        },
    );
    push_opt_str(buf, issue.state_reason.as_deref());
    buf.push(u8::from(issue.reopened));
    buf.push(u8::from(issue.modeled));
    push_str(buf, issue.work_state.as_str());
    push_opt_u64(buf, issue.revision.database_id);
    push_str(buf, &issue.revision.body_sha256);
    push_opt_str(buf, issue.revision.created_at.as_deref());
    push_opt_str(buf, issue.revision.updated_at.as_deref());
    push_opt_str(buf, issue.revision.closed_at.as_deref());
    match &issue.revision.author {
        None => buf.push(0),
        Some(actor) => {
            buf.push(1);
            push_str(buf, &actor.login);
            push_str(buf, &actor.actor_type);
        }
    }
    push_opt_str(buf, issue.revision.author_association.as_deref());
    push_str(buf, issue.graph.frontmatter.as_str());
    push_opt_str(buf, issue.graph.format);
    push_opt_str(
        buf,
        issue
            .graph
            .authored_id
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
    );
    match issue.graph.id_matches_canonical {
        None => buf.push(0),
        Some(flag) => {
            buf.push(1);
            buf.push(u8::from(flag));
        }
    }
    push_opt_str(buf, issue.graph.kind.map(Kind::as_str));
    push_opt_str(buf, issue.graph.task_type.map(TaskType::as_str));
    push_opt_str(buf, issue.graph.declared_status.map(Status::as_str));
    buf.push(u8::from(issue.graph.deferred));
    push_opt_u64(buf, issue.graph.size_hours.map(u64::from));
    push_refs(buf, &issue.graph.blocked_by);
    push_refs(buf, &issue.graph.children);
    push_refs(buf, &issue.graph.blocks_in_inventory);
    push_u64(
        buf,
        u64::try_from(issue.graph.violations.len()).unwrap_or(u64::MAX),
    );
    for violation in &issue.graph.violations {
        push_str(buf, violation);
    }
}

fn push_u64(buf: &mut Vec<u8>, value: u64) {
    buf.extend_from_slice(&value.to_be_bytes());
}

fn push_opt_u64(buf: &mut Vec<u8>, value: Option<u64>) {
    match value {
        None => buf.push(0),
        Some(v) => {
            buf.push(1);
            push_u64(buf, v);
        }
    }
}

fn push_str(buf: &mut Vec<u8>, text: &str) {
    push_u64(buf, u64::try_from(text.len()).unwrap_or(u64::MAX));
    buf.extend_from_slice(text.as_bytes());
}

fn push_opt_str(buf: &mut Vec<u8>, text: Option<&str>) {
    match text {
        None => buf.push(0),
        Some(s) => {
            buf.push(1);
            push_str(buf, s);
        }
    }
}

fn push_refs(buf: &mut Vec<u8>, refs: &[IssueRef]) {
    push_u64(buf, u64::try_from(refs.len()).unwrap_or(u64::MAX));
    for item in refs {
        push_str(buf, &item.to_string());
    }
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Pure-Rust FIPS 180-4 SHA-256 returning 64 lowercase hexadecimal digits.
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    const H0: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let mut state = H0;
    let (blocks, remainder) = data.as_chunks::<64>();
    for chunk in blocks {
        compress_block(&mut state, chunk);
    }
    let mut tail = [0_u8; 128];
    if let Some(prefix) = tail.get_mut(..remainder.len()) {
        prefix.copy_from_slice(remainder);
    }
    if let Some(pad) = tail.get_mut(remainder.len()) {
        *pad = 0x80;
    }
    let bit_len = u64::try_from(data.len())
        .unwrap_or(u64::MAX / 8)
        .saturating_mul(8);
    let total_tail = if remainder.len() < 56 { 64 } else { 128 };
    if let Some(len_slot) = tail.get_mut(total_tail - 8..total_tail) {
        len_slot.copy_from_slice(&bit_len.to_be_bytes());
    }
    for chunk in tail.get(..total_tail).unwrap_or(&[]).as_chunks::<64>().0 {
        compress_block(&mut state, chunk);
    }
    let mut out = String::with_capacity(64);
    for word in state {
        let _ = write!(out, "{word:08x}");
    }
    out
}

fn compress_block(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut schedule = [0_u32; 64];
    for (slot, chunk) in schedule.iter_mut().take(16).zip(block.as_chunks::<4>().0) {
        *slot = u32::from_be_bytes(*chunk);
    }
    for idx in 16..64 {
        let w15 = schedule.get(idx - 15).copied().unwrap_or(0);
        let w2 = schedule.get(idx - 2).copied().unwrap_or(0);
        let w16 = schedule.get(idx - 16).copied().unwrap_or(0);
        let w7 = schedule.get(idx - 7).copied().unwrap_or(0);
        let s0 = w15.rotate_right(7) ^ w15.rotate_right(18) ^ (w15 >> 3);
        let s1 = w2.rotate_right(17) ^ w2.rotate_right(19) ^ (w2 >> 10);
        if let Some(target) = schedule.get_mut(idx) {
            *target = w16.wrapping_add(s0).wrapping_add(w7).wrapping_add(s1);
        }
    }

    let [
        mut reg0,
        mut reg1,
        mut reg2,
        mut reg3,
        mut reg4,
        mut reg5,
        mut reg6,
        mut reg7,
    ] = *state;
    for (&k_val, &w_val) in SHA256_K.iter().zip(&schedule) {
        let s1 = reg4.rotate_right(6) ^ reg4.rotate_right(11) ^ reg4.rotate_right(25);
        let ch = (reg4 & reg5) ^ ((!reg4) & reg6);
        let temp1 = reg7
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(k_val)
            .wrapping_add(w_val);
        let s0 = reg0.rotate_right(2) ^ reg0.rotate_right(13) ^ reg0.rotate_right(22);
        let maj = (reg0 & reg1) ^ (reg0 & reg2) ^ (reg1 & reg2);
        let temp2 = s0.wrapping_add(maj);

        reg7 = reg6;
        reg6 = reg5;
        reg5 = reg4;
        reg4 = reg3.wrapping_add(temp1);
        reg3 = reg2;
        reg2 = reg1;
        reg1 = reg0;
        reg0 = temp1.wrapping_add(temp2);
    }

    let deltas = [reg0, reg1, reg2, reg3, reg4, reg5, reg6, reg7];
    for (word, delta) in state.iter_mut().zip(deltas) {
        *word = word.wrapping_add(delta);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: NIST FIPS 180-4 SHA-256 test vectors (0-byte, 3-byte, 56-byte, and 64-byte inputs).
    #[test]
    fn sha256_hex_matches_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            sha256_hex(&[b'a'; 64]),
            "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"
        );
    }

    fn sample_raw(number: u64, title: &str, body: &str, state: IssueState) -> RawInventoryIssue {
        let repo = Repo::parse("example/tasks").expect("repo");
        RawInventoryIssue {
            number,
            repository: Some(repo),
            database_id: Some(1000 + number),
            title: title.to_owned(),
            body: body.to_owned(),
            state,
            state_reason: (state == IssueState::Closed).then(|| "completed".to_owned()),
            reopened: false,
            created_at: Some("2026-10-01T09:00:00Z".to_owned()),
            updated_at: Some("2026-10-02T09:00:00Z".to_owned()),
            closed_at: (state == IssueState::Closed).then(|| "2026-10-02T09:00:00Z".to_owned()),
            author: Some(Actor {
                login: "owner".to_owned(),
                actor_type: "User".to_owned(),
            }),
            author_association: Some("OWNER".to_owned()),
        }
    }

    /// Metamorphic relation: `compile_inventory(permute(xs)) == compile_inventory(xs)`.
    #[test]
    fn compile_inventory_orders_issues_and_preserves_fingerprint_under_permutation() {
        let repo = Repo::parse("example/tasks").expect("repo");
        let i1 = sample_raw(
            1,
            "One",
            "```yaml\r\n.dag: issue-dag/2\r\n.id: example/tasks#1\r\n.kind: task\r\n.type: feature\r\n.blocked_by: []\r\n```\r\n",
            IssueState::Closed,
        );
        let i2 = sample_raw(2, "Two unmodeled", "Plain prose.\n", IssueState::Open);
        let i3 = sample_raw(
            3,
            "Three",
            "```yaml\n.dag: issue-dag/2\n.id: example/tasks#3\n.kind: task\n.type: bug\n.blocked_by: [example/tasks#1]\n```\n",
            IssueState::Open,
        );

        let build = |rows: Vec<RawInventoryIssue>| RawInventoryObservation {
            repository: InventoryRepository {
                requested: repo.clone(),
                canonical: Some(repo.clone()),
                database_id: NonZeroU64::new(77),
            },
            post_scan_canonical: Some(repo.clone()),
            post_scan_database_id: NonZeroU64::new(77),
            limits: InventoryLimits::default(),
            pages_read: 2,
            total_reported: None,
            excluded_pull_requests: 1,
            truncated_by_limit: false,
            transport_reasons: BTreeSet::new(),
            raw_issues: rows,
        };

        let forward = compile_inventory(&build(vec![i1.clone(), i2.clone(), i3.clone()]));
        let permuted = compile_inventory(&build(vec![i3, i1, i2]));
        assert_eq!(forward.issues, permuted.issues);
        assert_eq!(
            forward.inventory_fingerprint,
            permuted.inventory_fingerprint
        );
        assert_eq!(
            forward
                .issues
                .iter()
                .map(|item| item.number)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn compile_inventory_preserves_stale_id_graph_context_and_reverse_blocks() {
        let repo = Repo::parse("example/tasks").expect("repo");
        let base = sample_raw(
            1,
            "Base",
            "```yaml\n.dag: issue-dag/2\n.id: old/tasks#1\n.kind: task\n.type: feature\n.blocked_by: [foreign/secret#9]\n```\n",
            IssueState::Open,
        );
        let child = sample_raw(
            2,
            "Child",
            "```yaml\n.dag: issue-dag/2\n.id: example/tasks#2\n.kind: task\n.type: feature\n.blocked_by: [example/tasks#1]\n```\n",
            IssueState::Open,
        );
        let compiled = compile_inventory(&RawInventoryObservation {
            repository: InventoryRepository {
                requested: repo.clone(),
                canonical: Some(repo),
                database_id: NonZeroU64::new(10),
            },
            post_scan_canonical: None,
            post_scan_database_id: None,
            limits: InventoryLimits::default(),
            pages_read: 1,
            total_reported: None,
            excluded_pull_requests: 0,
            truncated_by_limit: false,
            transport_reasons: BTreeSet::new(),
            raw_issues: vec![base, child],
        });
        assert!(compiled.coverage.complete);
        assert_eq!(
            compiled.issues[0].graph.frontmatter,
            FrontmatterState::StaleId
        );
        assert_eq!(
            compiled.issues[0]
                .graph
                .authored_id
                .as_ref()
                .map(ToString::to_string)
                .as_deref(),
            Some("old/tasks#1")
        );
        assert_eq!(
            compiled.issues[0].graph.blocks_in_inventory,
            vec![IssueRef::parse("example/tasks#2").expect("ref")]
        );
    }

    #[test]
    fn compile_inventory_matches_canonical_carrier_parse_on_lone_cr_and_crlf() {
        let repo = Repo::parse("example/tasks").expect("repo");
        let valid_crlf = sample_raw(
            1,
            "Valid CRLF",
            "```yaml\r\n.dag: issue-dag/2\r\n.id: example/tasks#1\r\n.kind: task\r\n.type: feature\r\n.blocked_by: []\r\n```\r\n",
            IssueState::Open,
        );
        let lone_cr_inside_block = sample_raw(
            2,
            "Lone CR in block",
            "```yaml\n.dag: issue-dag/2\n.id: example/tasks#2\n.kind: task\n.type: feature\n# comment\r.blocked_by: [example/tasks#1]\r.status: parked\n```\n",
            IssueState::Open,
        );
        let lone_cr_fence = sample_raw(
            3,
            "Lone CR fence",
            "```yaml\r.dag: issue-dag/2\n.id: example/tasks#3\n.kind: task\n.type: feature\n.blocked_by: []\n```\n",
            IssueState::Open,
        );
        let compiled = compile_inventory(&RawInventoryObservation {
            repository: InventoryRepository {
                requested: repo.clone(),
                canonical: Some(repo),
                database_id: NonZeroU64::new(10),
            },
            post_scan_canonical: None,
            post_scan_database_id: None,
            limits: InventoryLimits::default(),
            pages_read: 1,
            total_reported: None,
            excluded_pull_requests: 0,
            truncated_by_limit: false,
            transport_reasons: BTreeSet::new(),
            raw_issues: vec![valid_crlf, lone_cr_inside_block, lone_cr_fence],
        });
        assert_eq!(
            compiled.issues[0].graph.frontmatter,
            FrontmatterState::Valid
        );
        assert_eq!(
            compiled.issues[0].graph.blocks_in_inventory,
            Vec::<IssueRef>::new()
        );

        assert_eq!(
            compiled.issues[1].graph.frontmatter,
            FrontmatterState::Invalid
        );
        assert!(!compiled.issues[1].modeled);
        assert_eq!(compiled.issues[1].work_state, InventoryWorkState::Unmodeled);
        assert_eq!(
            compiled.issues[1].graph.violations,
            vec![Label::C4.as_str()]
        );

        assert_eq!(
            compiled.issues[2].graph.frontmatter,
            FrontmatterState::Unmodeled
        );
        assert!(!compiled.issues[2].modeled);
    }

    #[test]
    fn compile_inventory_selects_conflicting_duplicate_deterministically_across_permutations() {
        // Metamorphic relation: conflicting duplicate rows sharing `(number, updated_at, body)`
        // must compile to the exact same retained issue and fingerprint in every arrival order.
        let repo = Repo::parse("example/tasks").expect("repo");
        let before = sample_raw(1, "Before edit", "Same body.\n", IssueState::Open);
        let after = sample_raw(1, "After edit", "Same body.\n", IssueState::Open);

        let mut assoc_member = sample_raw(2, "Same title", "Same body.\n", IssueState::Open);
        assoc_member.author_association = Some("MEMBER".to_owned());
        let mut assoc_owner = sample_raw(2, "Same title", "Same body.\n", IssueState::Open);
        assoc_owner.author_association = Some("OWNER".to_owned());

        let build = |rows: Vec<RawInventoryIssue>| RawInventoryObservation {
            repository: InventoryRepository {
                requested: repo.clone(),
                canonical: Some(repo.clone()),
                database_id: NonZeroU64::new(77),
            },
            post_scan_canonical: Some(repo.clone()),
            post_scan_database_id: NonZeroU64::new(77),
            limits: InventoryLimits::default(),
            pages_read: 2,
            total_reported: None,
            excluded_pull_requests: 0,
            truncated_by_limit: false,
            transport_reasons: BTreeSet::new(),
            raw_issues: rows,
        };

        let forward = compile_inventory(&build(vec![
            before.clone(),
            after.clone(),
            assoc_member.clone(),
            assoc_owner.clone(),
        ]));
        let reversed = compile_inventory(&build(vec![assoc_owner, assoc_member, after, before]));

        assert!(!forward.coverage.complete);
        assert_eq!(
            forward.coverage.reasons,
            vec![IncompleteReason::StaleObservation]
        );
        assert_eq!(forward.issues, reversed.issues);
        assert_eq!(
            forward.inventory_fingerprint,
            reversed.inventory_fingerprint
        );
    }
}
