//! This module owns reading a plan stdout capture and a capture bundle.

use std::collections::{BTreeMap, BTreeSet};

use issue_dag_core::{IssueRef, IssueState, Observed, Repo};
use serde_json::Value;

/// A successful plan and the graph artifact it named.
pub struct Success {
    /// The `taskalisk.plan` line.
    pub plan: Value,
    /// The graph artifact line.
    pub file: Value,
    /// Frontier and blocked nodes by id.
    pub details: BTreeMap<String, Value>,
    /// Section-warning names by issue.
    pub sections: BTreeMap<String, BTreeSet<String>>,
}

/// A complete failed repository-wide plan.
pub struct Failure {
    /// Home repository.
    pub repository: String,
    /// Plan run id.
    pub run: String,
    /// Structural error codes.
    pub errors: Vec<String>,
    /// Plan end time used to check inventory freshness.
    pub time_ms: u64,
    /// Finding lines.
    pub findings: Vec<Value>,
}

fn lines(stdout: &str) -> Result<Vec<Value>, &'static str> {
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).map_err(|_| "invalid plan JSON"))
        .collect()
}

fn schema(line: &Value) -> &str {
    line["_schema"]["id"].as_str().unwrap_or("")
}

fn same_run(lines: &[Value], run: &str) -> bool {
    !run.trim().is_empty()
        && lines.iter().all(|line| line["run"] == run)
        && lines
            .iter()
            .filter(|line| schema(line) == "parley.run.bootstrap")
            .count()
            == 1
        && lines
            .iter()
            .filter(|line| schema(line) == "parley.end")
            .count()
            == 1
}

/// Read a complete successful plan.
///
/// # Errors
///
/// The capture is not one successful plan with one graph artifact.
pub fn success(stdout: &str) -> Result<Success, &'static str> {
    let lines = lines(stdout)?;
    let start = lines.first().ok_or("empty plan capture")?;
    let end = lines.last().ok_or("empty plan capture")?;
    let run = start["run"].as_str().ok_or("plan capture has no run")?;
    let plans: Vec<_> = lines
        .iter()
        .filter(|line| schema(line) == "taskalisk.plan")
        .collect();
    let files: Vec<_> = lines
        .iter()
        .filter(|line| schema(line) == "taskalisk.artifact" && line["kind"] == "graph")
        .collect();
    if schema(start) != "parley.run.bootstrap"
        || !same_run(&lines, run)
        || schema(end) != "parley.end"
        || end["status"] != 0
        || plans.len() != 1
        || plans[0]["ok"] != true
        || files.len() != 1
    {
        return Err("expected one complete successful plan with a graph artifact");
    }
    Ok(Success {
        plan: plans[0].clone(),
        file: files[0].clone(),
        details: details(&lines),
        sections: sections(&lines),
    })
}

fn details(lines: &[Value]) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for line in lines {
        if matches!(schema(line), "taskalisk.frontier_node" | "taskalisk.node")
            && let Some(id) = line["id"].as_str()
        {
            out.insert(id.to_owned(), line.clone());
        }
    }
    out
}

fn sections(lines: &[Value]) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in lines {
        if schema(line) != "taskalisk.finding" || line["severity"] != "warning" {
            continue;
        }
        let Some(section) = section_name(line["code"].as_str().unwrap_or("")) else {
            continue;
        };
        let Some(subject) = line["subject"].as_str().filter(|id| reference(id)) else {
            continue;
        };
        out.entry(subject.to_owned())
            .or_default()
            .insert(section.to_owned());
    }
    out
}

fn section_name(code: &str) -> Option<&'static str> {
    match code {
        "taskalisk.outcome-missing" | "taskalisk.outcome-empty" => Some("Outcome"),
        "taskalisk.scope-missing" => Some("Scope"),
        "taskalisk.acceptance-missing" => Some("Acceptance"),
        _ => None,
    }
}

/// Read a complete failed repository-wide plan.
///
/// # Errors
///
/// The capture is not a structural repository-wide failure.
pub fn failure(stdout: &str, status: Option<i32>) -> Result<Failure, &'static str> {
    let lines = lines(stdout)?;
    let start = lines.first().ok_or("empty plan capture")?;
    let end = lines.last().ok_or("empty plan capture")?;
    let run = start["run"].as_str().ok_or("plan capture has no run")?;
    let plans: Vec<_> = lines
        .iter()
        .filter(|line| schema(line) == "taskalisk.plan")
        .collect();
    let errors = plans
        .first()
        .and_then(|plan| plan["error_codes"].as_array())
        .cloned()
        .unwrap_or_default();
    let eligible = errors.iter().all(|code| {
        matches!(
            code.as_str(),
            Some("frontmatter.invalid" | "graph.unresolved_prerequisites" | "graph.cycle")
        )
    });
    if schema(start) != "parley.run.bootstrap"
        || !same_run(&lines, run)
        || !run
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        || schema(end) != "parley.end"
        || !matches!(end["status"].as_u64(), Some(1 | 2))
        || status.is_some_and(|code| end["status"] != code)
        || plans.len() != 1
        || plans[0]["ok"] != false
        || plans[0]["source"]["roots"]
            .as_array()
            .is_none_or(|roots| !roots.is_empty())
        || errors.is_empty()
        || !eligible
        || lines
            .iter()
            .any(|line| schema(line) == "taskalisk.artifact" && line["kind"] == "graph")
    {
        return Err(
            "backlog requires a complete failed repository-wide plan with structural errors",
        );
    }
    let repository = plans[0]["source"]["repository"]
        .as_str()
        .filter(|name| reference(&format!("{name}#1")))
        .ok_or("failed plan has no home repository")?
        .to_owned();
    Ok(Failure {
        repository,
        run: run.to_owned(),
        errors: errors
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        time_ms: end["t"].as_u64().ok_or("failed plan has no end time")?,
        findings: lines
            .iter()
            .filter(|line| schema(line) == "taskalisk.finding")
            .cloned()
            .collect(),
    })
}

/// Replay through the planner's trust gate before consulting inventory metadata.
pub(super) fn home_issues(
    run: &mut crate::parley::Run<'_>,
    text: &str,
    failure: &Failure,
) -> Result<BTreeSet<String>, &'static str> {
    let (bundle, outcome, profile) = crate::replay::planned(run, "--bundle", text)
        .ok_or("invalid or incomplete capture bundle")?;
    let params = &bundle.parameters;
    if params.home.to_string() != failure.repository || !params.roots.is_empty() {
        return Err("capture bundle scope differs from the plan");
    }
    let observations = &bundle.observations;
    let Some(Observed::Value(issues)) = &observations.home_open_issues else {
        return Err("capture bundle has no home open-issue list");
    };
    let mut home = BTreeSet::new();
    for id in issues {
        let Some(Observed::Value(issue)) = observations.issues.get(id) else {
            return Err("missing home issue observation");
        };
        if Repo::of(id) != params.home
            || issue.address != *id
            || issue.pull_request
            || issue.state != IssueState::Open
            || !home.insert(id.to_string())
        {
            return Err("contradictory home issue observation");
        }
    }
    let mut display =
        crate::cli::display(issue_dag_gh::Shown::default(), observations, params, &[]);
    display.profile = profile;
    display.body_findings =
        crate::task_body::for_plan(observations, &outcome, None, profile.latest_format());
    let lines = crate::render::lines(params, &outcome, Some(&display))
        .map_err(|_| "capture bundle could not reproduce the failed plan")?;
    if lines.first().is_none_or(|plan| {
        plan["ok"] != false || plan["error_codes"] != serde_json::json!(failure.errors)
    }) || !evidence(&lines).eq(evidence(&failure.findings))
    {
        return Err("capture bundle findings differ from the failed plan");
    }
    Ok(home)
}

// The bundle omits live titles and URLs, including title-only editorial warnings.
// Compare every reproducible finding without its per-run Parley envelope.
fn evidence(lines: &[Value]) -> impl Iterator<Item = Value> {
    lines
        .iter()
        .filter(|line| {
            schema(line) == "taskalisk.finding" && line["code"] != "taskalisk.title-joins"
        })
        .cloned()
        .map(|mut line| {
            if let Some(fields) = line.as_object_mut() {
                for key in ["t", "seq", "run"] {
                    fields.remove(key);
                }
            }
            if let Some(detail) = line.get_mut("detail").and_then(Value::as_object_mut) {
                detail.remove("title");
                detail.remove("url");
            }
            line
        })
}

/// Whether `id` is a qualified issue reference.
#[must_use]
pub fn reference(id: &str) -> bool {
    IssueRef::parse(id).is_some()
}
