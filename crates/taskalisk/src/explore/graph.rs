//! This module owns the explorer snapshot of a `taskalisk.dag` graph.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::plan::{self, Success};

const STATES: [&str; 7] = [
    "open", "blocked", "wip", "active", "parked", "review", "done",
];

/// Build the viewer snapshot.
///
/// # Errors
///
/// The graph is not a consistent `taskalisk.dag` 1.0.0 document.
pub fn snapshot(
    graph: &Value,
    observed: Option<&Success>,
    guide: Option<&Value>,
) -> Result<Value, String> {
    check_schema(graph)?;
    if let Some(observed) = observed
        && graph["artifact_hash"] != observed.plan["artifact_hash"]
    {
        return Err("plan and graph hashes differ".to_owned());
    }
    let nodes = nodes(graph, observed)?;
    let index: BTreeMap<_, _> = nodes
        .iter()
        .filter_map(|node| node["id"].as_str().map(|id| (id.to_owned(), node.clone())))
        .collect();
    if index.len() != nodes.len() {
        return Err("duplicate node reference".to_owned());
    }
    let (edges, declared, parents) = edges(graph, &index)?;
    let frontier = frontier(graph, &index, &nodes)?;
    let batch = batch(observed, &frontier, &index)?;
    let steps = advice(
        guide,
        graph["artifact_hash"].as_str().unwrap_or(""),
        &index,
        &parents,
    )?;
    Ok(json!({
        "artifact_hash": graph["artifact_hash"],
        "repository": graph["source"]["repository"],
        "roots": graph["source"]["roots"],
        "nodes": nodes,
        "edges": edges,
        "critical_path": path(&graph["critical_path"], &index, &declared)?,
        "weighted_critical_path": weighted(graph, &index, &declared)?,
        "frontier": frontier,
        "batch": batch,
        "steps": steps,
        "proposal": proposal(guide, graph, &steps),
        "estimate": estimate(&nodes, observed),
        "impact": {},
    }))
}

fn check_schema(graph: &Value) -> Result<(), String> {
    if graph["_schema"]["id"] != "taskalisk.dag" || graph["_schema"]["version"] != "1.0.0" {
        return Err("expected graph schema taskalisk.dag 1.0.0".to_owned());
    }
    let hash = graph["artifact_hash"].as_str().unwrap_or("");
    let repo = graph["source"]["repository"].as_str().unwrap_or("");
    if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err("invalid graph hash or repository".to_owned());
    }
    if !plan::reference(&format!("{repo}#1")) {
        return Err("invalid graph hash or repository".to_owned());
    }
    let roots = graph["source"]["roots"]
        .as_array()
        .ok_or_else(|| "missing graph roots".to_owned())?;
    if roots
        .iter()
        .any(|id| id.as_str().is_none_or(|id| !plan::reference(id)))
    {
        return Err("invalid graph roots".to_owned());
    }
    Ok(())
}

fn nodes(graph: &Value, observed: Option<&Success>) -> Result<Vec<Value>, String> {
    graph["nodes"]
        .as_array()
        .ok_or_else(|| "missing graph nodes".to_owned())?
        .iter()
        .map(|node| project(node, observed))
        .collect()
}

fn project(node: &Value, observed: Option<&Success>) -> Result<Value, String> {
    let id = node["id"]
        .as_str()
        .filter(|id| plan::reference(id))
        .ok_or_else(|| "invalid node identity or state in graph".to_owned())?;
    let state = node["state"]
        .as_str()
        .filter(|state| STATES.contains(state))
        .ok_or_else(|| "invalid node identity or state in graph".to_owned())?;
    let done = state == "done";
    if done {
        if !node["wave"].is_null() {
            return Err("invalid node wave".to_owned());
        }
    } else if node["wave"].as_u64().is_none() {
        return Err("invalid node wave".to_owned());
    }
    if !node["rank"].is_null() && node["rank"].as_u64().is_none_or(|rank| rank == 0) {
        return Err("invalid node rank".to_owned());
    }
    let untrusted = flag(node, "untrusted", done)?;
    let opaque = flag(node, "opaque", done)?;
    let limited = done || untrusted || opaque;
    let issue = if limited {
        None
    } else {
        observed.and_then(|plan| plan.details.get(id))
    };
    Ok(json!({
        "id": id,
        "state": state,
        "rank": node["rank"],
        "wave": node["wave"],
        "opaque": opaque,
        "untrusted": untrusted,
        "warning": warning(node, observed.and_then(|plan| plan.sections.get(id))),
        "title": title(node, untrusted, done),
        "milestone": if limited { Value::Null } else { text_or_null(&node["milestone"]) },
        "workstream": issue.and_then(|row| row["workstream"].as_str()).map_or(Value::Null, |text| json!(text)),
        "size": issue.and_then(|row| row["size_hours"].as_u64()),
    }))
}

fn flag(node: &Value, name: &str, done: bool) -> Result<bool, String> {
    match &node[name] {
        Value::Bool(value) => Ok(*value),
        Value::Null if done => Ok(false),
        _ => Err("invalid node trust flags".to_owned()),
    }
}

fn warning(node: &Value, sections: Option<&BTreeSet<String>>) -> Value {
    if node["state"] == "done" {
        return Value::Null;
    }
    if node["untrusted"] == true {
        return json!({"title": "Untrusted issue"});
    }
    if node["opaque"] == true {
        return json!({"title": "Missing Taskalisk front matter"});
    }
    match sections {
        Some(sections) if !sections.is_empty() => {
            json!({"title": "Incomplete issue description", "sections": sections})
        }
        _ => Value::Null,
    }
}

fn title(node: &Value, untrusted: bool, done: bool) -> Value {
    if untrusted {
        json!("Untrusted issue")
    } else if done {
        json!("Completed prerequisite")
    } else if let Some(title) = node["title"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
    {
        json!(title)
    } else {
        json!("Untitled issue")
    }
}

fn text_or_null(value: &Value) -> Value {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map_or(Value::Null, |text| json!(text))
}

type EdgeIndex = (Value, BTreeSet<String>, BTreeMap<String, Vec<String>>);

fn edges(graph: &Value, index: &BTreeMap<String, Value>) -> Result<EdgeIndex, String> {
    let mut edges = serde_json::Map::new();
    let mut declared = BTreeSet::new();
    let mut classified = BTreeSet::new();
    let mut parents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for kind in ["declared", "reduced", "completed", "redundant"] {
        let list = graph["edges"][kind]
            .as_array()
            .ok_or_else(|| "missing edge list".to_owned())?;
        let mut rows = Vec::new();
        for edge in list {
            let row = edge_row(kind, edge, index, &declared, &mut parents)?;
            let key = format!(
                "{} {}",
                row["from"].as_str().unwrap_or(""),
                row["to"].as_str().unwrap_or("")
            );
            let unique = if kind == "declared" {
                declared.insert(key)
            } else {
                classified.insert(key)
            };
            if !unique {
                return Err("duplicate edge in graph".to_owned());
            }
            rows.push(row);
        }
        edges.insert(kind.to_owned(), Value::Array(rows));
    }
    if classified != declared {
        return Err("unclassified declared edge".to_owned());
    }
    Ok((Value::Object(edges), declared, parents))
}

fn edge_row(
    kind: &str,
    edge: &Value,
    index: &BTreeMap<String, Value>,
    declared: &BTreeSet<String>,
    parents: &mut BTreeMap<String, Vec<String>>,
) -> Result<Value, String> {
    let from = edge["from"].as_str().unwrap_or("");
    let to = edge["to"].as_str().unwrap_or("");
    let (Some(a), Some(b)) = (index.get(from), index.get(to)) else {
        return Err("edge has an unknown node or contradicts graph order".to_owned());
    };
    if b["wave"].is_null() || wave(a) >= wave(b) {
        return Err("edge has an unknown node or contradicts graph order".to_owned());
    }
    let key = format!("{from} {to}");
    if kind == "declared" {
        parents
            .entry(to.to_owned())
            .or_default()
            .push(from.to_owned());
    } else if !declared.contains(&key) || (kind == "completed") != (a["state"] == "done") {
        return Err("edge absent from declared edges or wrong kind".to_owned());
    }
    let mut row = json!({"from": from, "to": to});
    if kind == "redundant" {
        let via = edge["implied_via"].as_str().unwrap_or("");
        if !index.contains_key(via) {
            return Err("invalid redundant edge".to_owned());
        }
        row["implied_via"] = json!(via);
    }
    Ok(row)
}

fn wave(node: &Value) -> i64 {
    node["wave"].as_i64().unwrap_or(-1)
}

fn frontier(
    graph: &Value,
    index: &BTreeMap<String, Value>,
    nodes: &[Value],
) -> Result<Vec<String>, String> {
    let frontier = unique_ids(&graph["frontier"], "invalid graph frontier")?;
    let wave0 = nodes.iter().filter(|node| node["wave"] == 0).count();
    if frontier.len() != wave0
        || frontier.iter().enumerate().any(|(i, id)| {
            index
                .get(id)
                .is_none_or(|node| node["wave"] != 0 || node["rank"] != i + 1)
        })
    {
        return Err("inconsistent graph frontier".to_owned());
    }
    Ok(frontier)
}

fn batch(
    observed: Option<&Success>,
    frontier: &[String],
    index: &BTreeMap<String, Value>,
) -> Result<Value, String> {
    let Some(observed) = observed else {
        return Ok(Value::Null);
    };
    let batch = unique_ids(&observed.plan["batch"], "invalid plan batch")?;
    if batch.iter().any(|id| {
        !frontier.contains(id)
            || index
                .get(id)
                .is_none_or(|node| node["opaque"] == true || node["untrusted"] == true)
    }) {
        return Err("invalid plan batch member".to_owned());
    }
    Ok(json!(batch))
}

fn unique_ids(value: &Value, why: &str) -> Result<Vec<String>, String> {
    let ids = value
        .as_array()
        .ok_or_else(|| why.to_owned())?
        .iter()
        .map(|id| id.as_str().map(str::to_owned).ok_or_else(|| why.to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    let unique: BTreeSet<_> = ids.iter().cloned().collect();
    if unique.len() != ids.len() {
        return Err(why.to_owned());
    }
    Ok(ids)
}

fn path(
    ids: &Value,
    index: &BTreeMap<String, Value>,
    declared: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let ids = unique_ids(ids, "invalid critical path")?;
    for (i, id) in ids.iter().enumerate() {
        let Some(node) = index.get(id) else {
            return Err("critical path does not follow graph edges".to_owned());
        };
        if node["state"] == "done" {
            return Err("critical path does not follow graph edges".to_owned());
        }
        if i > 0 && !declared.contains(&format!("{} {id}", ids[i - 1])) {
            return Err("critical path does not follow graph edges".to_owned());
        }
    }
    Ok(ids)
}

fn weighted(
    graph: &Value,
    index: &BTreeMap<String, Value>,
    declared: &BTreeSet<String>,
) -> Result<Value, String> {
    if graph.get("weighted_critical_path").is_none() {
        return Ok(Value::Null);
    }
    Ok(json!(path(
        &graph["weighted_critical_path"],
        index,
        declared
    )?))
}

fn advice(
    guide: Option<&Value>,
    hash: &str,
    index: &BTreeMap<String, Value>,
    parents: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<Value>, String> {
    let Some(guide) = guide else {
        return Ok(Vec::new());
    };
    if guide["author"]
        .as_str()
        .is_none_or(|text| text.trim().is_empty())
        || guide["objective"]
            .as_str()
            .is_none_or(|text| text.trim().is_empty())
    {
        return Err("the guide needs an author and objective".to_owned());
    }
    if guide["artifact_hash"] != hash {
        return Err("guide belongs to a different graph. Review the new plan first.".to_owned());
    }
    let steps = guide["steps"]
        .as_array()
        .filter(|steps| !steps.is_empty())
        .ok_or_else(|| "the guide needs one or more steps".to_owned())?;
    let selected = unique_ids(
        &Value::Array(steps.iter().map(|step| step["id"].clone()).collect()),
        "duplicate guide step",
    )?;
    let selected: BTreeSet<_> = selected.into_iter().collect();
    let mut earlier = BTreeSet::new();
    let mut out = Vec::new();
    for step in steps {
        out.push(guide_step(step, index, parents, &selected, &earlier)?);
        if let Some(id) = step["id"].as_str() {
            earlier.insert(id.to_owned());
        }
    }
    Ok(out)
}

fn guide_step(
    step: &Value,
    index: &BTreeMap<String, Value>,
    parents: &BTreeMap<String, Vec<String>>,
    selected: &BTreeSet<String>,
    earlier: &BTreeSet<String>,
) -> Result<Value, String> {
    let id = step["id"].as_str().unwrap_or("");
    let why = step["why"].as_str().map_or("", str::trim);
    let Some(node) = index.get(id) else {
        return Err(
            "invalid guide step. Use open modeled tasks and give each a reason.".to_owned(),
        );
    };
    if node["untrusted"] == true
        || node["opaque"] == true
        || node["state"] == "done"
        || why.is_empty()
    {
        return Err(
            "invalid guide step. Use open modeled tasks and give each a reason.".to_owned(),
        );
    }
    let mut queue = parents.get(id).cloned().unwrap_or_default();
    let mut seen = BTreeSet::new();
    while let Some(parent) = queue.pop() {
        if !seen.insert(parent.clone()) {
            continue;
        }
        if selected.contains(&parent) && !earlier.contains(&parent) {
            return Err("guide puts a dependent before its prerequisite".to_owned());
        }
        queue.extend(parents.get(&parent).cloned().unwrap_or_default());
    }
    Ok(json!({"id": id, "why": why}))
}

fn proposal(guide: Option<&Value>, graph: &Value, steps: &[Value]) -> Value {
    match guide {
        Some(guide) if !steps.is_empty() => json!({
            "author": guide["author"].as_str().unwrap_or("").trim(),
            "objective": guide["objective"].as_str().unwrap_or("").trim(),
            "artifact_hash": graph["artifact_hash"],
        }),
        _ => Value::Null,
    }
}

fn estimate(nodes: &[Value], observed: Option<&Success>) -> Value {
    let remaining: Vec<_> = nodes
        .iter()
        .filter(|node| node["state"] != "done")
        .collect();
    json!({
        "known": remaining.iter().filter_map(|node| node["size"].as_u64()).sum::<u64>(),
        "missing": remaining.iter().filter(|node| node["size"].is_null()).count(),
        "weighted": observed.and_then(|plan| plan.plan["metrics"]["weighted_critical_path_hours"].as_u64()),
        "withPlan": observed.is_some(),
    })
}
