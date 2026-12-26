//! This module owns `--what-if` neighborhood queries for the explorer page.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

/// Neighborhood answers for modeled open tasks that have captured dependents.
///
/// # Errors
///
/// A neighborhood query fails or returns a mismatched report.
pub fn answers(data: &Value, bytes: &[u8], binary: &Path) -> Result<Value, String> {
    let dir =
        tempfile::tempdir().map_err(|_| "could not create neighborhood scratch".to_owned())?;
    let dag = dir.path().join("dag.json");
    fs::write(&dag, bytes).map_err(|_| "could not write neighborhood scratch".to_owned())?;
    let ids: BTreeMap<_, _> = data["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| node["id"].as_str().map(|id| (id.to_owned(), node.clone())))
        .collect();
    let mut children: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for edge in data["edges"]["declared"].as_array().into_iter().flatten() {
        let from = edge["from"].as_str().unwrap_or("");
        let to = edge["to"].as_str().unwrap_or("");
        let Some(node) = ids.get(from) else {
            continue;
        };
        if node["state"] == "done" || node["opaque"] == true || node["untrusted"] == true {
            continue;
        }
        children
            .entry(from.to_owned())
            .or_default()
            .insert(to.to_owned());
    }
    let mut answers = serde_json::Map::new();
    let hash = data["artifact_hash"].as_str().unwrap_or("");
    for (id, targets) in children {
        answers.insert(
            id.clone(),
            query(dir.path(), binary, &id, hash, targets, &ids)?,
        );
    }
    Ok(Value::Object(answers))
}

fn query(
    dir: &Path,
    binary: &Path,
    id: &str,
    hash: &str,
    neighbors: BTreeSet<String>,
    by_id: &BTreeMap<String, Value>,
) -> Result<Value, String> {
    let output = Command::new(binary)
        .current_dir(dir)
        .args([
            "neighborhood",
            "--from-dag",
            "dag.json",
            "--focus",
            id,
            "--limit",
            "50",
        ])
        .output()
        .map_err(|_| {
            format!(
                "Taskalisk neighborhood failed for {id}. Check that the binary supports neighborhood or omit --what-if."
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "Taskalisk neighborhood failed for {id}. Check that the binary supports neighborhood or omit --what-if."
        ));
    }
    let rows = lines(&output.stdout)?;
    let row = report(&rows, id, hash)?;
    project(row, neighbors, by_id)
}

fn report<'a>(rows: &'a [Value], id: &str, hash: &str) -> Result<&'a Value, String> {
    let results: Vec<_> = rows
        .iter()
        .filter(|line| line["_schema"]["id"] == "taskalisk.neighborhood")
        .collect();
    let Some(row) = results.first().copied() else {
        return Err("Incomplete or mismatched neighborhood report.".to_owned());
    };
    let run = row["run"].as_str().unwrap_or("");
    if results.len() != 1
        || row["_schema"]["version"] != "1.0.0"
        || row["artifact_hash"] != hash
        || row["focus"]["id"] != id
        || run.is_empty()
        || rows.iter().any(|line| line["run"] != run)
        || rows
            .last()
            .is_none_or(|end| end["_schema"]["id"] != "parley.end" || end["status"] != 0)
    {
        return Err("Incomplete or mismatched neighborhood report.".to_owned());
    }
    Ok(row)
}

fn project(
    row: &Value,
    mut neighbors: BTreeSet<String>,
    by_id: &BTreeMap<String, Value>,
) -> Result<Value, String> {
    let successors = &row["successors"];
    let items = successors["items"]
        .as_array()
        .ok_or_else(|| "Invalid neighborhood coverage.".to_owned())?;
    let observed = successors["observed"].as_u64().unwrap_or(u64::MAX);
    let truncated = successors["truncated"].as_bool();
    let count = u64::try_from(items.len()).unwrap_or(u64::MAX);
    let expected = u64::try_from(neighbors.len()).unwrap_or(u64::MAX);
    if !matches!(
        successors["coverage"].as_str(),
        Some("complete" | "unknown")
    ) || truncated.is_none()
        || observed != expected
        || truncated.is_some_and(|flag| {
            if flag {
                count >= observed
            } else {
                count != observed
            }
        })
    {
        return Err("Invalid neighborhood coverage.".to_owned());
    }
    let mut projected = Vec::new();
    for item in items {
        projected.push(project_item(item, &mut neighbors, by_id)?);
    }
    Ok(json!({
        "coverage": successors["coverage"],
        "truncated": successors["truncated"],
        "observed": successors["observed"],
        "items": projected,
    }))
}

fn project_item(
    item: &Value,
    neighbors: &mut BTreeSet<String>,
    by_id: &BTreeMap<String, Value>,
) -> Result<Value, String> {
    let successor = item["id"].as_str().unwrap_or("");
    if !neighbors.remove(successor)
        || !matches!(
            item["after_completion"].as_str(),
            Some("blocked" | "held" | "unblocked")
        )
    {
        return Err("Unexpected successor.".to_owned());
    }
    let rest = &item["remaining_blockers"];
    if rest["items"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|blocker| blocker.as_str().is_none_or(|id| !by_id.contains_key(id)))
        || rest["observed"].as_u64().is_none()
        || rest["truncated"].as_bool().is_none()
        || item["hold_reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|reason| !reason.is_string())
    {
        return Err("Unknown neighborhood evidence.".to_owned());
    }
    Ok(json!({
        "id": successor,
        "after_completion": item["after_completion"],
        "hold_reasons": item["hold_reasons"],
        "remaining_blockers": {
            "items": rest["items"],
            "observed": rest["observed"],
            "truncated": rest["truncated"],
        },
    }))
}

fn lines(bytes: &[u8]) -> Result<Vec<Value>, String> {
    std::str::from_utf8(bytes)
        .map_err(|_| "Incomplete or mismatched neighborhood report.".to_owned())?
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .map_err(|_| "Incomplete or mismatched neighborhood report.".to_owned())
        })
        .collect()
}
