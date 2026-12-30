//! Bounded read-only GitHub collection of a repository's issue inventory
//! before task creation (`taskalisk/taskalisk#663`).
//!
//! This module reads repository metadata and paginated `/issues?state=all`
//! pages through `gh api`, filters out pull requests, refuses to follow
//! unverified repository redirects, and translates transport or shape failures
//! into typed [`IncompleteReason`] coverage flags without making any write.

use std::collections::BTreeSet;
use std::num::NonZeroU64;

use issue_dag_core::{
    Actor, IncompleteReason, InventoryLimits, InventoryRepository, IssueState, RawInventoryIssue,
    RawInventoryObservation, Repo,
};
use serde_json::{Map, Value};

use crate::GhForge;
use crate::error::GhError;
use crate::read::{args, json};
use crate::run::{Refusal, Runner};

const REPO_SOURCE: &str = "GitHub create inventory repository metadata";
const PAGE_SOURCE: &str = "GitHub create inventory issue page";

impl GhForge {
    /// Collect a bounded, read-only issue inventory for this forge's home
    /// repository using `limits`.
    ///
    /// Never writes to GitHub and never follows cross-repository references or
    /// unverified redirects.
    #[must_use]
    pub fn collect_create_inventory(&self, limits: InventoryLimits) -> RawInventoryObservation {
        collect_create_inventory(&self.runner, &self.home, limits)
    }
}

/// Collect a bounded, read-only issue inventory for `requested` through `runner`.
#[must_use]
pub fn collect_create_inventory(
    runner: &Runner,
    requested: &Repo,
    limits: InventoryLimits,
) -> RawInventoryObservation {
    let mut transport_reasons = BTreeSet::new();
    let mut repository = InventoryRepository {
        requested: requested.clone(),
        canonical: None,
        database_id: None,
    };

    match read_repo_identity(runner, requested) {
        Ok((canonical, database_id)) => {
            let redirected = canonical != *requested;
            repository.canonical = Some(canonical);
            repository.database_id = Some(database_id);
            if redirected {
                transport_reasons.insert(IncompleteReason::AmbiguousRedirect);
                return empty_observation(repository, limits, transport_reasons);
            }
        }
        Err(reason) => {
            transport_reasons.insert(reason);
            return empty_observation(repository, limits, transport_reasons);
        }
    }

    let mut pages_read: usize = 0;
    let mut excluded_pull_requests: u64 = 0;
    let mut truncated_by_limit = false;
    let mut raw_issues = Vec::new();
    let mut boundary_anchors: Vec<(usize, BoundaryAnchor)> = Vec::new();

    for page in 1..=limits.max_pages() {
        let path = format!(
            "repos/{}/{}/issues?state=all&sort=created&direction=asc&per_page={}&page={page}",
            requested.owner(),
            requested.name(),
            limits.page_size()
        );
        let bytes = match runner.run(PAGE_SOURCE, &args(&["api", &path])) {
            Ok(bytes) => bytes,
            Err(Refusal::NotFound) => {
                transport_reasons.insert(IncompleteReason::PageFailure);
                break;
            }
            Err(Refusal::Failed(error)) => {
                transport_reasons.insert(classify_gh_error(&error));
                break;
            }
        };
        let decoded = match parse_issue_page(&bytes, limits.page_size()) {
            Ok(decoded) => decoded,
            Err(reason) => {
                transport_reasons.insert(reason);
                break;
            }
        };
        pages_read = pages_read.saturating_add(1);
        excluded_pull_requests =
            excluded_pull_requests.saturating_add(decoded.excluded_pull_requests);
        let mut foreign_row = false;
        for issue in decoded.issues {
            if issue
                .repository
                .as_ref()
                .is_some_and(|repo| repo != requested)
            {
                transport_reasons.insert(IncompleteReason::AmbiguousRedirect);
                foreign_row = true;
                break;
            }
            raw_issues.push(issue);
        }
        if foreign_row || decoded.raw_item_count < limits.page_size() {
            break;
        }
        if page == limits.max_pages() {
            truncated_by_limit = true;
        } else if let Some(anchor) = decoded.last_anchor {
            boundary_anchors.push((limits.page_size().saturating_mul(page), anchor));
        }
    }

    if pages_read > 1 && transport_reasons.is_empty() && !truncated_by_limit {
        verify_boundary_anchors(runner, requested, &boundary_anchors, &mut transport_reasons);
    }

    let should_recheck_repo = (pages_read > 1 || (pages_read == 1 && raw_issues.is_empty()))
        && transport_reasons.is_empty()
        && !truncated_by_limit;
    let (post_scan_canonical, post_scan_database_id) = recheck_repo_identity(
        runner,
        requested,
        should_recheck_repo,
        &mut transport_reasons,
    );

    RawInventoryObservation {
        repository,
        post_scan_canonical,
        post_scan_database_id,
        limits,
        pages_read,
        total_reported: None,
        excluded_pull_requests,
        truncated_by_limit,
        transport_reasons,
        raw_issues,
    }
}

fn verify_boundary_anchors(
    runner: &Runner,
    requested: &Repo,
    boundary_anchors: &[(usize, BoundaryAnchor)],
    transport_reasons: &mut BTreeSet<IncompleteReason>,
) {
    for (offset_1_based, expected_anchor) in boundary_anchors {
        match verify_boundary_anchor(runner, requested, *offset_1_based, *expected_anchor) {
            Ok(true) => {}
            Ok(false) => {
                transport_reasons.insert(IncompleteReason::StaleObservation);
                break;
            }
            Err(reason) => {
                transport_reasons.insert(reason);
                break;
            }
        }
    }
}

fn recheck_repo_identity(
    runner: &Runner,
    requested: &Repo,
    should_recheck: bool,
    transport_reasons: &mut BTreeSet<IncompleteReason>,
) -> (Option<Repo>, Option<NonZeroU64>) {
    if !should_recheck {
        return (None, None);
    }
    match read_repo_identity(runner, requested) {
        Ok((canonical, database_id)) => (Some(canonical), Some(database_id)),
        Err(reason) => {
            transport_reasons.insert(reason);
            (None, None)
        }
    }
}

const fn empty_observation(
    repository: InventoryRepository,
    limits: InventoryLimits,
    transport_reasons: BTreeSet<IncompleteReason>,
) -> RawInventoryObservation {
    RawInventoryObservation {
        repository,
        post_scan_canonical: None,
        post_scan_database_id: None,
        limits,
        pages_read: 0,
        total_reported: None,
        excluded_pull_requests: 0,
        truncated_by_limit: false,
        transport_reasons,
        raw_issues: Vec::new(),
    }
}

fn valid_repo_segments(repo: &Repo) -> bool {
    !matches!(repo.owner(), "." | "..") && !matches!(repo.name(), "." | "..")
}

fn read_repo_identity(
    runner: &Runner,
    requested: &Repo,
) -> Result<(Repo, NonZeroU64), IncompleteReason> {
    if !valid_repo_segments(requested) {
        return Err(IncompleteReason::PageFailure);
    }
    let path = format!("repos/{requested}");
    let bytes = match runner.run(REPO_SOURCE, &args(&["api", &path])) {
        Ok(bytes) => bytes,
        Err(Refusal::NotFound) => return Err(IncompleteReason::PageFailure),
        Err(Refusal::Failed(error)) => return Err(classify_gh_error(&error)),
    };
    let value = json(REPO_SOURCE, &bytes).map_err(|_| IncompleteReason::PageFailure)?;
    let canonical = value
        .get("full_name")
        .and_then(Value::as_str)
        .and_then(Repo::parse)
        .filter(valid_repo_segments)
        .ok_or(IncompleteReason::PageFailure)?;
    let database_id = value
        .get("id")
        .and_then(Value::as_u64)
        .and_then(NonZeroU64::new)
        .ok_or(IncompleteReason::PageFailure)?;
    Ok((canonical, database_id))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BoundaryAnchor {
    number: u64,
    database_id: Option<u64>,
    is_pull_request: bool,
}

struct DecodedPage {
    raw_item_count: usize,
    excluded_pull_requests: u64,
    issues: Vec<RawInventoryIssue>,
    last_anchor: Option<BoundaryAnchor>,
}

fn parse_boundary_anchor(obj: &Map<String, Value>) -> Result<BoundaryAnchor, IncompleteReason> {
    let number = obj
        .get("number")
        .and_then(Value::as_u64)
        .filter(|num| *num > 0)
        .ok_or(IncompleteReason::PageFailure)?;
    let database_id = match obj.get("id") {
        None | Some(Value::Null) => None,
        Some(val) => Some(
            val.as_u64()
                .filter(|id| *id > 0)
                .ok_or(IncompleteReason::PageFailure)?,
        ),
    };
    let is_pull_request = obj.get("pull_request").is_some_and(|pr| !pr.is_null());
    Ok(BoundaryAnchor {
        number,
        database_id,
        is_pull_request,
    })
}

fn verify_boundary_anchor(
    runner: &Runner,
    requested: &Repo,
    offset_1_based: usize,
    expected: BoundaryAnchor,
) -> Result<bool, IncompleteReason> {
    let path = format!(
        "repos/{}/{}/issues?state=all&sort=created&direction=asc&per_page=1&page={offset_1_based}",
        requested.owner(),
        requested.name(),
    );
    let bytes = match runner.run(PAGE_SOURCE, &args(&["api", &path])) {
        Ok(bytes) => bytes,
        Err(Refusal::NotFound) => return Err(IncompleteReason::PageFailure),
        Err(Refusal::Failed(error)) => return Err(classify_gh_error(&error)),
    };
    let value = json(PAGE_SOURCE, &bytes).map_err(|_| IncompleteReason::PageFailure)?;
    let items = value.as_array().ok_or(IncompleteReason::PageFailure)?;
    match items.as_slice() {
        [] => Ok(false),
        [item] => {
            let obj = item.as_object().ok_or(IncompleteReason::PageFailure)?;
            let observed = parse_boundary_anchor(obj)?;
            Ok(observed == expected)
        }
        _ => Err(IncompleteReason::PageFailure),
    }
}

fn parse_issue_page(bytes: &[u8], page_size: usize) -> Result<DecodedPage, IncompleteReason> {
    let value = json(PAGE_SOURCE, bytes).map_err(|_| IncompleteReason::PageFailure)?;
    let items = value.as_array().ok_or(IncompleteReason::PageFailure)?;
    if items.len() > page_size {
        return Err(IncompleteReason::PageFailure);
    }
    let mut excluded_pull_requests: u64 = 0;
    let mut issues = Vec::new();
    let mut last_anchor = None;
    for item in items {
        let obj = item.as_object().ok_or(IncompleteReason::PageFailure)?;
        last_anchor = Some(parse_boundary_anchor(obj)?);
        if obj.get("pull_request").is_some_and(|pr| !pr.is_null()) {
            excluded_pull_requests = excluded_pull_requests.saturating_add(1);
            continue;
        }
        issues.push(parse_rest_issue(obj)?);
    }
    Ok(DecodedPage {
        raw_item_count: items.len(),
        excluded_pull_requests,
        issues,
        last_anchor,
    })
}

fn parse_rest_issue(obj: &Map<String, Value>) -> Result<RawInventoryIssue, IncompleteReason> {
    let number = obj
        .get("number")
        .and_then(Value::as_u64)
        .filter(|num| *num > 0)
        .ok_or(IncompleteReason::PageFailure)?;
    let repository = match optional_string(obj, "repository_url")? {
        Some(url) => Some(repo_from_api_url(&url).ok_or(IncompleteReason::PageFailure)?),
        None => optional_string(obj, "html_url")?
            .as_deref()
            .and_then(repo_from_html_url),
    };
    let database_id = match obj.get("id") {
        None | Some(Value::Null) => None,
        Some(val) => Some(
            val.as_u64()
                .filter(|id| *id > 0)
                .ok_or(IncompleteReason::PageFailure)?,
        ),
    };
    let title = optional_string(obj, "title")?.ok_or(IncompleteReason::PageFailure)?;
    let body = optional_string(obj, "body")?.unwrap_or_default();
    let state = match optional_string(obj, "state")?.as_deref() {
        Some("open" | "OPEN") => IssueState::Open,
        Some("closed" | "CLOSED") => IssueState::Closed,
        _ => return Err(IncompleteReason::PageFailure),
    };
    let state_reason = optional_string(obj, "state_reason")?;
    let reopened = match obj.get("reopened") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err(IncompleteReason::PageFailure),
    };
    let created_at = optional_string(obj, "created_at")?;
    let updated_at = optional_string(obj, "updated_at")?;
    let closed_at = optional_string(obj, "closed_at")?;
    let author = parse_author(obj.get("user"))?;
    let author_association = optional_string(obj, "author_association")?;

    Ok(RawInventoryIssue {
        number,
        repository,
        database_id,
        title,
        body,
        state,
        state_reason,
        reopened,
        created_at,
        updated_at,
        closed_at,
        author,
        author_association,
    })
}

fn optional_string(
    obj: &Map<String, Value>,
    key: &str,
) -> Result<Option<String>, IncompleteReason> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(IncompleteReason::PageFailure),
    }
}

fn parse_author(user: Option<&Value>) -> Result<Option<Actor>, IncompleteReason> {
    match user {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let obj = value.as_object().ok_or(IncompleteReason::PageFailure)?;
            let login = optional_string(obj, "login")?
                .filter(|s| !s.is_empty())
                .ok_or(IncompleteReason::PageFailure)?;
            let actor_type = match optional_string(obj, "type")? {
                None => "User".to_owned(),
                Some(kind) if !kind.is_empty() => kind,
                Some(_) => return Err(IncompleteReason::PageFailure),
            };
            Ok(Some(Actor { login, actor_type }))
        }
    }
}

fn repo_from_api_url(url: &str) -> Option<Repo> {
    let mut parts = url.trim_end_matches('/').rsplit('/');
    let name = parts.next()?;
    let owner = parts.next()?;
    (parts.next()? == "repos")
        .then(|| Repo::parse(&format!("{owner}/{name}")))
        .flatten()
        .filter(valid_repo_segments)
}

fn repo_from_html_url(url: &str) -> Option<Repo> {
    let path = url.strip_prefix("https://github.com/")?;
    let (repo_part, _) = path.split_once("/issues/")?;
    Repo::parse(repo_part).filter(valid_repo_segments)
}

/// Classify a failed `gh` command into the most specific [`IncompleteReason`].
#[must_use]
pub fn classify_gh_error(error: &GhError) -> IncompleteReason {
    match error {
        GhError::ListLimitReached { .. } => IncompleteReason::Truncated,
        GhError::ResponseInvalid { .. } | GhError::RelationshipPagesChanged { .. } => {
            IncompleteReason::PageFailure
        }
        GhError::CommandFailed { detail, .. } => {
            let lower = detail.to_ascii_lowercase();
            if lower.contains("http 429")
                || lower.contains("rate limit")
                || lower.contains("abuse detection")
            {
                IncompleteReason::RateLimited
            } else if lower.contains("http 401")
                || lower.contains("http 403")
                || lower.contains("forbidden")
                || lower.contains("resource not accessible")
                || lower.contains("requires authentication")
                || lower.contains("bad credentials")
            {
                IncompleteReason::PermissionDenied
            } else {
                IncompleteReason::PageFailure
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_gh_error_separates_rate_limit_permission_and_page_failures() {
        let rate_403 = GhError::CommandFailed {
            source: "gh".to_owned(),
            detail: "API rate limit exceeded (HTTP 403)".to_owned(),
        };
        assert_eq!(classify_gh_error(&rate_403), IncompleteReason::RateLimited);

        let forbidden = GhError::CommandFailed {
            source: "gh".to_owned(),
            detail: "Resource not accessible by integration (HTTP 403)".to_owned(),
        };
        assert_eq!(
            classify_gh_error(&forbidden),
            IncompleteReason::PermissionDenied
        );

        let server = GhError::CommandFailed {
            source: "gh".to_owned(),
            detail: "Bad Gateway (HTTP 502)".to_owned(),
        };
        assert_eq!(classify_gh_error(&server), IncompleteReason::PageFailure);
    }
}
