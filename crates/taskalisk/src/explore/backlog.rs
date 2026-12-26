//! This module owns the failed-plan diagnostic backlog.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::plan::{self, Failure};
use super::time::{iso_time, parse_rfc3339_ms};

const INVALID: [&str; 7] = [
    "identity",
    "missingId",
    "transfer",
    "scope",
    "invalid",
    "unknown",
    "cycle",
];

/// Build the backlog page data.
///
/// # Errors
///
/// The capture does not match the plan inventory, or a later issue appeared.
pub fn build(failure: &Failure, capture: &Value, home: &BTreeSet<String>) -> Result<Value, String> {
    if capture["repository"] != failure.repository {
        return Err("issue capture must cover the full plan repository".to_owned());
    }
    let issues = capture["issues"]
        .as_array()
        .ok_or_else(|| "issue capture must cover the full plan repository".to_owned())?;
    if capture["totalCount"] != issues.len() {
        return Err("issue capture must cover the full plan repository".to_owned());
    }
    let groups = collect(&failure.findings);
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for row in issues {
        rows.push(issue_row(failure, row, home, &groups, &mut seen)?);
    }
    if &seen != home {
        return Err("open issues differ from this plan. Refresh both captures.".to_owned());
    }
    refuse_missing_home(&groups, &seen, &failure.repository)?;
    rows.sort_by_key(|row| std::cmp::Reverse(issue_number(row["id"].as_str().unwrap_or(""))));
    Ok(json!({
        "view": "backlog",
        "repository": failure.repository,
        "run": failure.run,
        "time": iso_time(failure.time_ms),
        "errors": failure.errors,
        "issues": rows,
        "externalCount": external_count(&groups, &failure.repository),
    }))
}

fn issue_row(
    failure: &Failure,
    row: &Value,
    home: &BTreeSet<String>,
    groups: &BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    seen: &mut BTreeSet<String>,
) -> Result<Value, String> {
    let number = row["number"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(|| "expected unique open issues in the capture".to_owned())?;
    if row["state"] != "OPEN" {
        return Err("expected unique open issues in the capture".to_owned());
    }
    let id = format!("{}#{number}", failure.repository);
    if !seen.insert(id.clone()) {
        return Err("expected unique open issues in the capture".to_owned());
    }
    if !home.contains(&id) {
        return Err("open issues differ from this plan. Refresh both captures.".to_owned());
    }
    let found = groups.get(&id).cloned().unwrap_or_default();
    if found.contains_key("untrusted") {
        return Ok(json!({
            "id": id, "state": "untrusted", "title": "Untrusted issue",
            "milestone": null, "findings": [{"kind": "untrusted", "refs": []}]
        }));
    }
    let title = row["title"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
        .ok_or_else(|| "missing GitHub issue title".to_owned())?;
    refuse_stale(failure.time_ms, row.get("updatedAt"))?;
    let findings: Vec<Value> = found
        .iter()
        .map(|(kind, refs)| json!({"kind": kind, "refs": refs}))
        .collect();
    Ok(json!({
        "id": id,
        "title": title,
        "state": state(&found, &findings),
        "findings": findings,
        "milestone": row["milestone"]["title"].as_str(),
    }))
}

fn refuse_stale(plan_ms: u64, updated: Option<&Value>) -> Result<(), String> {
    let Some(updated) = updated else {
        return Ok(());
    };
    let updated_ms = updated
        .as_str()
        .and_then(parse_rfc3339_ms)
        .ok_or_else(|| "invalid issue update time".to_owned())?;
    if updated_ms > plan_ms {
        return Err("an issue has changed since this plan. Refresh both captures.".to_owned());
    }
    Ok(())
}

fn state(found: &BTreeMap<String, BTreeSet<String>>, findings: &[Value]) -> &'static str {
    if found.contains_key("opaque") {
        "opaque"
    } else if found.contains_key("unmodeled") {
        "unmodeled"
    } else if findings.iter().any(|finding| {
        finding["kind"]
            .as_str()
            .is_some_and(|kind| INVALID.contains(&kind))
    }) {
        "invalid"
    } else {
        "other"
    }
}

fn refuse_missing_home(
    groups: &BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    seen: &BTreeSet<String>,
    repository: &str,
) -> Result<(), String> {
    for (id, found) in groups {
        if id.starts_with(&format!("{repository}#"))
            && (found.contains_key("unmodeled") || found.contains_key("opaque"))
            && !seen.contains(id)
        {
            return Err("open issues differ from this plan. Refresh both captures.".to_owned());
        }
    }
    Ok(())
}

fn external_count(
    groups: &BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    repository: &str,
) -> usize {
    groups
        .iter()
        .filter(|(id, found)| {
            !id.starts_with(&format!("{repository}#"))
                && found.keys().any(|kind| INVALID.contains(&kind.as_str()))
        })
        .count()
}

fn collect(findings: &[Value]) -> BTreeMap<String, BTreeMap<String, BTreeSet<String>>> {
    let mut groups = BTreeMap::new();
    for finding in findings {
        let Some(kind) = kind(finding) else {
            continue;
        };
        let Some(subject) = finding["subject"].as_str().filter(|id| plan::reference(id)) else {
            continue;
        };
        let entry = groups
            .entry(subject.to_owned())
            .or_insert_with(BTreeMap::new)
            .entry(kind.to_owned())
            .or_insert_with(BTreeSet::new);
        for reference in refs(kind, finding) {
            if plan::reference(&reference) {
                entry.insert(reference);
            }
        }
    }
    groups
}

fn kind(finding: &Value) -> Option<&'static str> {
    if finding["code"] == "frontmatter.violation" {
        return Some(match finding["message"].as_str() {
            Some(".id is not the address of the issue that holds the document") => "identity",
            Some(".id is absent or is not a string") => "missingId",
            Some("a reference names an issue that was transferred; name its new address") => {
                "transfer"
            }
            Some("a reference names a repository outside the read scope; it was not read") => {
                "scope"
            }
            _ => "invalid",
        });
    }
    match finding["code"].as_str()? {
        "issue.untrusted" => Some("untrusted"),
        "issue.opaque" => Some("opaque"),
        "issue.unmodeled" => Some("unmodeled"),
        "container.excluded" => Some("container"),
        "prerequisite.unknown" => Some("unknown"),
        "frontmatter.warning" => Some("metadataWarning"),
        "taskalisk.outcome-missing" | "taskalisk.outcome-empty" => Some("outcome"),
        "taskalisk.scope-missing" => Some("scopeSection"),
        "taskalisk.acceptance-missing" => Some("acceptance"),
        "taskalisk.title-joins" => Some("title"),
        "taskalisk.estimate-missing" => Some("estimate"),
        "graph.cycle" | "graph.cyclic_node" => Some("cycle"),
        _ => None,
    }
}

fn refs(kind: &str, finding: &Value) -> Vec<String> {
    match kind {
        "unknown" => finding["detail"]["unknown_prerequisite"]
            .as_str()
            .map_or_default(|id| vec![id.to_owned()]),
        "opaque" => finding["detail"]["referenced_by"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn issue_number(id: &str) -> u64 {
    id.rsplit_once('#')
        .and_then(|(_, number)| number.parse().ok())
        .unwrap_or(0)
}
