//! Serialization, capture, and offline replay for `taskalisk.create_inventory`
//! (`taskalisk/taskalisk#663`).

use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::{Read as _, Write as _};
use std::num::NonZeroU64;
use std::path::Path;

use issue_dag_core::{
    Actor, CreateInventory, IncompleteReason, InventoryIssue, InventoryLimits, InventoryRepository,
    IssueState, Kind, RawInventoryIssue, RawInventoryObservation, Repo, Status, TaskType,
};
use serde_json::{Map, Value, json};

use crate::render;

/// Version identifier of a captured create-inventory bundle.
pub const CAPTURE_BUNDLE_VERSION: &str = "taskalisk-create-inventory/1";

/// Maximum captured inventory size accepted on `--from-inventory` (64 MiB).
const MAX_CAPTURE_BYTES: u64 = 64 * 1024 * 1024;

/// Render a compiled [`CreateInventory`] as a `taskalisk.create_inventory` 1.0.0 line.
#[must_use]
pub fn render_inventory_message(inventory: &CreateInventory, source: &str) -> Value {
    let reasons: Vec<&str> = inventory
        .coverage
        .reasons
        .iter()
        .map(|reason| reason.as_str())
        .collect();
    let status = if inventory.coverage.complete {
        "complete"
    } else {
        "incomplete"
    };
    let issues: Vec<Value> = inventory.issues.iter().map(render_issue).collect();
    render::message(
        "create_inventory",
        render::object(json!({
            "source": source,
            "repository": {
                "requested": inventory.repository.requested.to_string(),
                "canonical": inventory.repository.canonical.as_ref().map(ToString::to_string),
                "database_id": inventory.repository.database_id.map(NonZeroU64::get),
            },
            "limits": {
                "page_size": inventory.limits.page_size(),
                "max_pages": inventory.limits.max_pages(),
            },
            "coverage": {
                "complete": inventory.coverage.complete,
                "status": status,
                "pages_read": inventory.coverage.pages_read,
                "max_pages": inventory.coverage.max_pages,
                "total_reported": inventory.coverage.total_reported,
                "issues_collected": inventory.coverage.issues_collected,
                "excluded_pull_requests": inventory.coverage.excluded_pull_requests,
                "reasons": reasons,
            },
            "inventory_fingerprint": inventory.inventory_fingerprint,
            "counts": {
                "total": inventory.counts.total,
                "open": inventory.counts.open,
                "closed": inventory.counts.closed,
                "modeled": inventory.counts.modeled,
                "unmodeled": inventory.counts.unmodeled,
                "parked": inventory.counts.parked,
                "completed": inventory.counts.completed,
                "declined": inventory.counts.declined,
                "reopened": inventory.counts.reopened,
            },
            "issues": issues,
            "forge_writes": 0,
        })),
    )
}

fn render_issue(issue: &InventoryIssue) -> Value {
    let author = issue.revision.author.as_ref().map(|actor| {
        json!({
            "login": actor.login,
            "type": actor.actor_type,
        })
    });
    let blocked_by: Vec<String> = issue
        .graph
        .blocked_by
        .iter()
        .map(ToString::to_string)
        .collect();
    let children: Vec<String> = issue
        .graph
        .children
        .iter()
        .map(ToString::to_string)
        .collect();
    let blocks_in_inventory: Vec<String> = issue
        .graph
        .blocks_in_inventory
        .iter()
        .map(ToString::to_string)
        .collect();
    json!({
        "id": issue.id.to_string(),
        "number": issue.number,
        "title": issue.title,
        "state": match issue.state {
            IssueState::Open => "open",
            IssueState::Closed => "closed",
        },
        "state_reason": issue.state_reason,
        "reopened": issue.reopened,
        "modeled": issue.modeled,
        "work_state": issue.work_state.as_str(),
        "revision": {
            "database_id": issue.revision.database_id,
            "body_sha256": issue.revision.body_sha256,
            "created_at": issue.revision.created_at,
            "updated_at": issue.revision.updated_at,
            "closed_at": issue.revision.closed_at,
            "author": author,
            "author_association": issue.revision.author_association,
        },
        "graph": {
            "frontmatter": issue.graph.frontmatter.as_str(),
            "format": issue.graph.format,
            "authored_id": issue.graph.authored_id.as_ref().map(ToString::to_string),
            "id_matches_canonical": issue.graph.id_matches_canonical,
            "kind": issue.graph.kind.map(Kind::as_str),
            "task_type": issue.graph.task_type.map(TaskType::as_str),
            "declared_status": issue.graph.declared_status.map(Status::as_str),
            "deferred": issue.graph.deferred,
            "size_hours": issue.graph.size_hours,
            "blocked_by": blocked_by,
            "children": children,
            "blocks_in_inventory": blocks_in_inventory,
            "violations": issue.graph.violations,
        }
    })
}

/// Write a deterministic JSON capture bundle with `O_EXCL` (`create_new`),
/// Return a copy of `observation` with declared secret values scrubbed from all
/// free-text issue fields (`title`, `body`, `state_reason`, `author`, and
/// `author_association`), so live compilation and captured files hash identical
/// text.
#[must_use]
pub fn scrub_observation(
    observation: &RawInventoryObservation,
    secrets: &[String],
) -> RawInventoryObservation {
    if secrets.iter().all(String::is_empty) {
        return observation.clone();
    }
    let raw_issues = observation
        .raw_issues
        .iter()
        .map(|raw| RawInventoryIssue {
            number: raw.number,
            repository: raw.repository.clone(),
            database_id: raw.database_id,
            title: scrub_text(&raw.title, secrets),
            body: scrub_text(&raw.body, secrets),
            state: raw.state,
            state_reason: raw.state_reason.as_deref().map(|s| scrub_text(s, secrets)),
            reopened: raw.reopened,
            created_at: raw.created_at.clone(),
            updated_at: raw.updated_at.clone(),
            closed_at: raw.closed_at.clone(),
            author: raw.author.as_ref().map(|actor| Actor {
                login: scrub_text(&actor.login, secrets),
                actor_type: scrub_text(&actor.actor_type, secrets),
            }),
            author_association: raw
                .author_association
                .as_deref()
                .map(|s| scrub_text(s, secrets)),
        })
        .collect();
    RawInventoryObservation {
        repository: observation.repository.clone(),
        post_scan_canonical: observation.post_scan_canonical.clone(),
        post_scan_database_id: observation.post_scan_database_id,
        limits: observation.limits,
        pages_read: observation.pages_read,
        total_reported: observation.total_reported,
        excluded_pull_requests: observation.excluded_pull_requests,
        truncated_by_limit: observation.truncated_by_limit,
        transport_reasons: observation.transport_reasons.clone(),
        raw_issues,
    }
}

/// Write `observation` as a deterministic `taskalisk-create-inventory/1` JSON
/// file using exclusive file creation (`O_EXCL`, never overwriting),
/// scrubbing any declared secret values before writing.
pub fn write_capture_file(
    path: &Path,
    observation: &RawInventoryObservation,
    secrets: &[String],
) -> Result<(), String> {
    let serialized = serialize_capture_payload(observation, secrets)?;
    let total_bytes = u64::try_from(serialized.len())
        .ok()
        .and_then(|len| len.checked_add(1))
        .unwrap_or(u64::MAX);
    if total_bytes > MAX_CAPTURE_BYTES {
        return Err(format!(
            "inventory capture size ({total_bytes} bytes) exceeds maximum replay limit ({MAX_CAPTURE_BYTES} bytes)"
        ));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("could not create capture parent directory: {err}"))?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|err| format!("could not create new inventory capture file: {err}"))?;
    file.write_all(serialized.as_bytes())
        .and_then(|()| file.write_all(b"\n"))
        .map_err(|err| format!("could not write inventory capture file: {err}"))
}

fn serialize_capture_payload(
    observation: &RawInventoryObservation,
    secrets: &[String],
) -> Result<String, String> {
    let post_scan = match (
        &observation.post_scan_canonical,
        observation.post_scan_database_id,
    ) {
        (None, None) => Value::Null,
        (canonical, database_id) => json!({
            "canonical": canonical.as_ref().map(ToString::to_string),
            "database_id": database_id.map(NonZeroU64::get),
        }),
    };
    let transport_reasons: Vec<&str> = observation
        .transport_reasons
        .iter()
        .map(|reason| reason.as_str())
        .collect();
    let issues: Vec<Value> = observation
        .raw_issues
        .iter()
        .map(|raw| {
            json!({
                "number": raw.number,
                "repository": raw.repository.as_ref().map(ToString::to_string),
                "database_id": raw.database_id,
                "title": scrub_text(&raw.title, secrets),
                "body": scrub_text(&raw.body, secrets),
                "state": match raw.state {
                    IssueState::Open => "open",
                    IssueState::Closed => "closed",
                },
                "state_reason": raw.state_reason.as_deref().map(|s| scrub_text(s, secrets)),
                "reopened": raw.reopened,
                "created_at": raw.created_at,
                "updated_at": raw.updated_at,
                "closed_at": raw.closed_at,
                "author": raw.author.as_ref().map(|actor| json!({
                    "login": scrub_text(&actor.login, secrets),
                    "type": scrub_text(&actor.actor_type, secrets),
                })),
                "author_association": raw.author_association.as_deref().map(|s| scrub_text(s, secrets)),
            })
        })
        .collect();
    let payload = Value::Object(render::object(json!({
        "bundle": CAPTURE_BUNDLE_VERSION,
        "repository": {
            "requested": observation.repository.requested.to_string(),
            "canonical": observation.repository.canonical.as_ref().map(ToString::to_string),
            "database_id": observation.repository.database_id.map(NonZeroU64::get),
        },
        "post_scan_repository": post_scan,
        "limits": {
            "page_size": observation.limits.page_size(),
            "max_pages": observation.limits.max_pages(),
        },
        "scan": {
            "pages_read": observation.pages_read,
            "total_reported": observation.total_reported,
            "excluded_pull_requests": observation.excluded_pull_requests,
            "truncated_by_limit": observation.truncated_by_limit,
            "transport_reasons": transport_reasons,
        },
        "issues": issues,
    })));
    let serialized = serde_json::to_string_pretty(&payload)
        .map_err(|err| format!("could not serialize inventory capture: {err}"))?;
    if secrets
        .iter()
        .any(|secret| !secret.is_empty() && serialized.contains(secret.as_str()))
    {
        return Err("inventory capture would retain a declared secret".to_owned());
    }
    Ok(serialized)
}

fn scrub_text(text: &str, secrets: &[String]) -> String {
    if secrets.is_empty() {
        return text.to_owned();
    }
    let mut ordered: Vec<&String> = secrets.iter().filter(|s| !s.is_empty()).collect();
    ordered.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut out = text.to_owned();
    for secret in ordered {
        out = out.replace(secret.as_str(), "[redacted]");
    }
    out
}

/// Failure loading or validating an offline `--from-inventory` file.
pub enum ReplayLoadError {
    /// File could not be read as UTF-8 within 64 MiB.
    Unreadable(String),
    /// JSON shape, version, or fields were invalid.
    Invalid(String),
    /// Captured `repository.requested` does not match `--repo`.
    RepositoryMismatch { captured: Repo, requested: Repo },
}

/// Read and decode a captured [`RawInventoryObservation`] from `path`,
/// verifying it belongs to `expected_repo`.
pub fn load_capture_file(
    path: &Path,
    expected_repo: &Repo,
) -> Result<(String, RawInventoryObservation), ReplayLoadError> {
    let mut raw_text = String::new();
    let file = std::fs::File::open(path).map_err(|err| {
        ReplayLoadError::Unreadable(format!("could not open inventory file: {err}"))
    })?;
    file.take(MAX_CAPTURE_BYTES + 1)
        .read_to_string(&mut raw_text)
        .map_err(|err| {
            ReplayLoadError::Unreadable(format!("could not read UTF-8 inventory file: {err}"))
        })?;
    if u64::try_from(raw_text.len()).unwrap_or(u64::MAX) > MAX_CAPTURE_BYTES {
        return Err(ReplayLoadError::Unreadable(
            "the inventory file exceeds 64 MiB".to_owned(),
        ));
    }
    let value: Value = serde_json::from_str(&raw_text)
        .map_err(|err| ReplayLoadError::Invalid(format!("unparseable inventory JSON: {err}")))?;
    let root = value
        .as_object()
        .ok_or_else(|| ReplayLoadError::Invalid("inventory file must be a JSON object".into()))?;
    if root.get("bundle").and_then(Value::as_str) != Some(CAPTURE_BUNDLE_VERSION) {
        return Err(ReplayLoadError::Invalid(format!(
            "unsupported inventory bundle format; expected {CAPTURE_BUNDLE_VERSION}"
        )));
    }
    let observation = decode_observation(root)?;
    if observation.repository.requested != *expected_repo {
        return Err(ReplayLoadError::RepositoryMismatch {
            captured: observation.repository.requested,
            requested: expected_repo.clone(),
        });
    }
    Ok((raw_text, observation))
}

fn decode_observation(
    root: &Map<String, Value>,
) -> Result<RawInventoryObservation, ReplayLoadError> {
    let repo_obj = field_object(root, "repository")?;
    let requested = required_str(repo_obj, "requested").and_then(|s| {
        Repo::parse(&s)
            .ok_or_else(|| ReplayLoadError::Invalid("invalid repository.requested".into()))
    })?;
    let canonical = match optional_str(repo_obj, "canonical")? {
        None => None,
        Some(s) => Some(
            Repo::parse(&s)
                .ok_or_else(|| ReplayLoadError::Invalid("invalid repository.canonical".into()))?,
        ),
    };
    let database_id = optional_nonzero_u64(repo_obj, "database_id")?;

    let (post_scan_canonical, post_scan_database_id) = match root.get("post_scan_repository") {
        None | Some(Value::Null) => (None, None),
        Some(val) => {
            let obj = val.as_object().ok_or_else(|| {
                ReplayLoadError::Invalid("post_scan_repository must be an object or null".into())
            })?;
            let can = match optional_str(obj, "canonical")? {
                None => None,
                Some(s) => Some(Repo::parse(&s).ok_or_else(|| {
                    ReplayLoadError::Invalid("invalid post_scan_repository.canonical".into())
                })?),
            };
            let id = optional_nonzero_u64(obj, "database_id")?;
            (can, id)
        }
    };

    let limits_obj = field_object(root, "limits")?;
    let page_size = required_usize(limits_obj, "page_size")?;
    let max_pages = required_usize(limits_obj, "max_pages")?;
    let limits = InventoryLimits::new(page_size, max_pages)
        .map_err(|err| ReplayLoadError::Invalid(err.to_string()))?;

    let scan_obj = field_object(root, "scan")?;
    let pages_read = required_usize(scan_obj, "pages_read")?;
    if pages_read > limits.max_pages() {
        return Err(ReplayLoadError::Invalid(
            "scan.pages_read exceeds limits.max_pages".into(),
        ));
    }
    let total_reported = optional_u64(scan_obj, "total_reported")?;
    let excluded_pull_requests = required_u64(scan_obj, "excluded_pull_requests")?;
    let truncated_by_limit = required_bool(scan_obj, "truncated_by_limit")?;
    let reasons_arr = scan_obj
        .get("transport_reasons")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            ReplayLoadError::Invalid("scan.transport_reasons must be an array".into())
        })?;
    let mut transport_reasons = BTreeSet::new();
    for entry in reasons_arr {
        let reason = entry
            .as_str()
            .and_then(IncompleteReason::parse)
            .ok_or_else(|| ReplayLoadError::Invalid("unrecognized transport reason".into()))?;
        transport_reasons.insert(reason);
    }

    let issues_arr = root
        .get("issues")
        .and_then(Value::as_array)
        .ok_or_else(|| ReplayLoadError::Invalid("issues must be an array".into()))?;
    let mut raw_issues = Vec::with_capacity(issues_arr.len());
    for entry in issues_arr {
        let obj = entry
            .as_object()
            .ok_or_else(|| ReplayLoadError::Invalid("each issue must be an object".into()))?;
        raw_issues.push(decode_raw_issue(obj)?);
    }

    Ok(RawInventoryObservation {
        repository: InventoryRepository {
            requested,
            canonical,
            database_id,
        },
        post_scan_canonical,
        post_scan_database_id,
        limits,
        pages_read,
        total_reported,
        excluded_pull_requests,
        truncated_by_limit,
        transport_reasons,
        raw_issues,
    })
}

fn decode_raw_issue(obj: &Map<String, Value>) -> Result<RawInventoryIssue, ReplayLoadError> {
    let number = required_u64(obj, "number")?;
    if number == 0 {
        return Err(ReplayLoadError::Invalid(
            "issue number must be positive".into(),
        ));
    }
    let repository = match optional_str(obj, "repository")? {
        None => None,
        Some(s) => Some(
            Repo::parse(&s)
                .ok_or_else(|| ReplayLoadError::Invalid("invalid issue repository".into()))?,
        ),
    };
    let database_id = optional_nonzero_u64(obj, "database_id")?.map(NonZeroU64::get);
    let title = required_str(obj, "title")?;
    let body = required_str(obj, "body")?;
    let state = match required_str(obj, "state")?.as_str() {
        "open" => IssueState::Open,
        "closed" => IssueState::Closed,
        _ => {
            return Err(ReplayLoadError::Invalid(
                "issue state must be open or closed".into(),
            ));
        }
    };
    let state_reason = optional_str(obj, "state_reason")?;
    let reopened = required_bool(obj, "reopened")?;
    let created_at = optional_str(obj, "created_at")?;
    let updated_at = optional_str(obj, "updated_at")?;
    let closed_at = optional_str(obj, "closed_at")?;
    let author = match obj.get("author") {
        None | Some(Value::Null) => None,
        Some(val) => {
            let actor_obj = val.as_object().ok_or_else(|| {
                ReplayLoadError::Invalid("issue.author must be an object or null".into())
            })?;
            let login = required_str(actor_obj, "login")?;
            let actor_type = required_str(actor_obj, "type")?;
            if login.is_empty() || actor_type.is_empty() {
                return Err(ReplayLoadError::Invalid(
                    "issue.author login and type must be non-empty".into(),
                ));
            }
            Some(Actor { login, actor_type })
        }
    };
    let author_association = optional_str(obj, "author_association")?;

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

fn field_object<'a>(
    obj: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a Map<String, Value>, ReplayLoadError> {
    obj.get(key)
        .and_then(Value::as_object)
        .ok_or_else(|| ReplayLoadError::Invalid(format!("{key} must be a JSON object")))
}

fn optional_str(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, ReplayLoadError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(ReplayLoadError::Invalid(format!(
            "{key} must be a string or null"
        ))),
    }
}

fn required_str(obj: &Map<String, Value>, key: &str) -> Result<String, ReplayLoadError> {
    optional_str(obj, key)?
        .ok_or_else(|| ReplayLoadError::Invalid(format!("missing string field {key}")))
}

fn required_bool(obj: &Map<String, Value>, key: &str) -> Result<bool, ReplayLoadError> {
    obj.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| ReplayLoadError::Invalid(format!("{key} must be a boolean")))
}

fn optional_u64(obj: &Map<String, Value>, key: &str) -> Result<Option<u64>, ReplayLoadError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(val) => val.as_u64().map(Some).ok_or_else(|| {
            ReplayLoadError::Invalid(format!("{key} must be a non-negative integer"))
        }),
    }
}

fn required_u64(obj: &Map<String, Value>, key: &str) -> Result<u64, ReplayLoadError> {
    optional_u64(obj, key)?
        .ok_or_else(|| ReplayLoadError::Invalid(format!("missing integer field {key}")))
}

fn required_usize(obj: &Map<String, Value>, key: &str) -> Result<usize, ReplayLoadError> {
    let val = required_u64(obj, key)?;
    usize::try_from(val)
        .map_err(|_| ReplayLoadError::Invalid(format!("{key} overflows platform usize")))
}

fn optional_nonzero_u64(
    obj: &Map<String, Value>,
    key: &str,
) -> Result<Option<NonZeroU64>, ReplayLoadError> {
    optional_u64(obj, key)?.map_or(Ok(None), |raw| {
        NonZeroU64::new(raw)
            .map(Some)
            .ok_or_else(|| ReplayLoadError::Invalid(format!("{key} must be positive")))
    })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code fails loudly"
)]
mod tests {
    use super::*;

    #[test]
    fn write_capture_file_rejects_oversized_payload_before_creating_file() {
        let dir = std::env::temp_dir().join(format!(
            "taskalisk-capture-limit-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let nested_parent = dir.join("nested");
        let capture_path = nested_parent.join("oversized.json");
        let repo = Repo::parse("example/tasks").expect("repo");
        let oversized_body =
            "a".repeat(usize::try_from(MAX_CAPTURE_BYTES).expect("64 MiB fits in usize"));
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
            total_reported: None,
            excluded_pull_requests: 0,
            truncated_by_limit: false,
            transport_reasons: BTreeSet::new(),
            raw_issues: vec![RawInventoryIssue {
                number: 1,
                repository: None,
                database_id: Some(10),
                title: "Oversized body".to_owned(),
                body: oversized_body,
                state: IssueState::Open,
                state_reason: None,
                reopened: false,
                created_at: Some("2026-10-01T00:00:00Z".to_owned()),
                updated_at: Some("2026-10-01T00:00:00Z".to_owned()),
                closed_at: None,
                author: None,
                author_association: None,
            }],
        };

        let result = write_capture_file(&capture_path, &observation, &[]);
        let existed = capture_path.exists();
        let parent_existed = nested_parent.exists();
        let _ = std::fs::remove_dir_all(&dir);

        assert!(
            result.is_err(),
            "capture exceeding MAX_CAPTURE_BYTES must return Err"
        );
        assert!(
            !existed,
            "oversized capture must not leave an unreadable file on disk"
        );
        assert!(
            !parent_existed,
            "oversized capture must fail before creating parent directories"
        );
    }
}
