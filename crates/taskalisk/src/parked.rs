//! This module owns `taskalisk parked` (flyingrobots/taskalisk#228): the
//! deliberately held tasks of the live plan's compile.
//!
//! The command plans exactly as `plan` does, with the same arguments and
//! reads, and projects the compiled graph: every open, trusted task held by
//! `.status: parked`, `.status: blocked` or an `issue-dag/3` `.deferred`
//! reason, with the reason the format carries, the recoverable branches
//! and linked pull requests that exist, and whether open prerequisites hold
//! it too. It adds no observation and makes no GitHub write. An untrusted
//! issue is never a task here (threat model C3), and a closed one is
//! complete whatever its frontmatter says.

use std::path::Path;

use issue_dag_core::{
    Graph, IssueRef, Node, Outcome, PARKED_WITHOUT_WORK, PlanningProfile, Repo, Status,
    plan_with_profile,
};
use issue_dag_gh::GhForge;
use serde_json::{Value, json};

use crate::cli::{self, Arguments, Failure, SECRETS};
use crate::human::{hs, texts};
use crate::parley::{Run, schema_ref, schemas};
use crate::render::{self, Display};

/// The command's name.
pub const COMMAND: &str = "parked";
/// The result line's schema.
const RESULT: (&str, &str) = ("taskalisk.parked", "1.0.0");
const SCHEMA: &str = include_str!("../../../skills/taskalisk/schemas/taskalisk.parked.schema.json");
const ERROR_SCHEMA: &str = include_str!("../schemas/parley.error.schema.json");
const STARTUP_SCHEMA: &str = include_str!("../schemas/parley.startup.failed.schema.json");
const INTENT: &str = "List every deliberately held task of the live plan (.status: parked, .status: blocked or an issue-dag/3 .deferred reason) with its reason, its recoverable branches and linked pull requests, and whether open prerequisites hold it too (read-only). Takes the plan's discovery, trust and --profile flags; use --profile issue-dag-planning/3 to read .deferred.";
/// The fixed message of [`PARKED_WITHOUT_WORK`]. It never carries issue text.
const WITHOUT_WORK: &str = "The task declares .status: parked, but no recoverable branch or linked pull request shows that it was started.";

/// The plan flags `parked` refuses: each changes what a plan writes or
/// where it reads from, and `parked` writes one result from a live read.
pub const REFUSED: [&str; 9] = [
    "--explain",
    "--emit-roadmap",
    "--emit-mermaid",
    "--alias-settings",
    "--check-alias-destination",
    "--capture-bundle",
    "--from-bundle",
    "--from-record",
    "--offline",
];

/// What the command reads and writes: the reads of a live plan, no write.
pub fn effects(reads: &[&str]) -> Value {
    json!({"reads": reads, "writes": [], "network": true, "idempotent": true})
}

/// `parked --help`: the command, then the schemas of its result and, with
/// `include_errors`, of its errors.
pub fn describe(run: &mut Run<'_>, reads: &[&str], include_errors: bool) {
    let mut effect = effects(reads);
    effect["bookkeeping"] = run.bookkeeping();
    let findings = cli::finding_schemas();
    let emits: Vec<Value> = [RESULT, schemas::ERROR, schemas::STARTUP_FAILED]
        .into_iter()
        .map(|(id, version)| (id, version.to_owned()))
        .chain(
            findings
                .iter()
                .map(|(id, text)| (*id, cli::schema_version(text))),
        )
        .map(|(id, version)| json!({"id": id, "version": version}))
        .collect();
    run.describe(
        json!({
            "event": "command", "name": COMMAND, "intent": INTENT, "effects": effect,
            "secrets": SECRETS,
            "emits": emits,
        }),
        schemas::COMMAND,
    );
    let output = [
        (RESULT, SCHEMA),
        (schemas::ERROR, ERROR_SCHEMA),
        (schemas::STARTUP_FAILED, STARTUP_SCHEMA),
    ];
    for ((id, version), text) in output.into_iter().take(if include_errors { 3 } else { 1 }) {
        let schema = serde_json::from_str::<Value>(text).unwrap_or_default();
        run.describe(
            json!({"event": "schema", "id": id, "version": version, "schema": schema}),
            schemas::SCHEMA,
        );
    }
    if include_errors {
        for (id, text) in findings {
            let schema = serde_json::from_str::<Value>(text).unwrap_or_default();
            run.describe(
                json!({"event": "schema", "id": id, "version": cli::schema_version(text), "schema": schema}),
                schemas::SCHEMA,
            );
        }
    }
}

/// Reads the backlog as `plan` does, plans it, and writes the held tasks of
/// a compiled plan, or the errors of a run that has none.
pub fn live(run: &mut Run<'_>, arguments: &Arguments, cwd: &Path) {
    let resolved = match cli::live_home(cwd, arguments.repo.as_deref()) {
        Ok(resolved) => resolved,
        Err(error) => return Failure::gh(&error).report(run),
    };
    cli::report_live_home(run, &resolved);
    let Some(branches) = cli::listed_branches(run, &resolved.dir) else {
        return;
    };
    let Some(parameters) =
        cli::live_parameters(run, arguments, resolved.home.clone(), &resolved.dir)
    else {
        return;
    };
    let forge = GhForge::new(resolved.home).current_dir(&resolved.dir);
    let profile = arguments.profile;
    let outcome = plan_with_profile(&parameters, &forge, profile);
    let failures = forge.failures();
    let observations = forge.observations();
    let mut display = cli::display(forge.shown(), &observations, &parameters, &branches);
    display.profile = profile;
    if failures.is_empty() {
        cli::observed(run, &observations, &display);
    }
    let outcome = match &outcome {
        Ok(outcome) => outcome,
        Err(missing) => {
            return run.error(
                "plan.observation_missing",
                &format!("the planner read a slot the forge did not record: {missing}"),
                Some("report this defect with the receipt"),
                Some(false),
                None,
            );
        }
    };
    cli::record_with_profile(run, &parameters, outcome, profile);
    if !failures.is_empty() || !matches!(outcome, Outcome::Planned { .. } | Outcome::Invalid { .. })
    {
        // `parked` declares and writes no build artifacts.
        return cli::conclude(
            run,
            &parameters,
            outcome,
            &failures,
            &display,
            None,
            cli::Artifacts::Skip,
        );
    }
    let lines = match render::lines(&parameters, outcome, Some(&display)) {
        Ok(lines) => lines,
        Err(why) => {
            return run.error(
                "plan.not_rendered",
                &format!("the plan could not be rendered: {why:?}"),
                Some("report this defect with the receipt"),
                Some(false),
                None,
            );
        }
    };
    // Only a compiled plan is projected; an invalid one lists nothing (fail
    // closed). It reports why as `plan` does: the same finding lines, which
    // the errors below name, then the errors.
    let failed = lines.first().is_some_and(|plan| {
        plan["error_codes"]
            .as_array()
            .is_some_and(|c| !c.is_empty())
    });
    if failed || matches!(outcome, Outcome::Invalid { .. }) {
        for line in lines.iter().filter(|l| l["event"] == "finding") {
            run.result(line.clone());
        }
    }
    if let (Outcome::Planned { graph, .. }, Some(plan)) = (outcome, lines.first()) {
        run.result(line(graph, &display, plan, profile));
    }
    cli::plan_errors(run, &lines);
}

/// The result line: each held task of `graph` and its warnings.
fn line(graph: &Graph, display: &Display, plan: &Value, profile: PlanningProfile) -> Value {
    let mut tasks = Vec::new();
    let mut warnings = Vec::new();
    for (id, node) in &graph.nodes {
        let Some(task) = held(graph, display, id, node) else {
            continue;
        };
        if without_work(node, &task) {
            warnings.push(json!({
                "code": PARKED_WITHOUT_WORK, "subject": id.to_string(),
                "severity": "warning", "message": WITHOUT_WORK,
            }));
        }
        tasks.push(task);
    }
    json!({
        "event": "parked", "_schema": schema_ref(RESULT),
        "artifact_hash": plan["artifact_hash"], "planning_profile": profile.id(),
        "tasks": tasks, "warnings": warnings,
    })
}

/// The entry of `id` when it is an open, trusted task held by a declaration.
fn held(graph: &Graph, display: &Display, id: &IssueRef, node: &Node) -> Option<Value> {
    if node.complete || node.opaque || node.untrusted {
        return None;
    }
    let declared = node
        .declared_status
        .filter(|status| matches!(status, Status::Parked | Status::Blocked));
    if declared.is_none() && node.deferred.is_none() {
        return None;
    }
    let open: Vec<String> = graph
        .edges
        .iter()
        .filter(|edge| edge.to == *id && !graph.satisfied.contains(edge))
        .map(|edge| edge.from.to_string())
        .collect();
    // Branches are read from the home checkout alone.
    let branches = (display.home.as_ref() == Some(&Repo::of(id))).then(|| {
        display
            .recoverable_branches
            .get(id)
            .cloned()
            .unwrap_or_default()
    });
    let pulls: Vec<Value> = node
        .pull_requests
        .iter()
        .map(|pull| {
            json!({"repository": pull.repository.to_string(), "number": pull.number, "draft": pull.draft})
        })
        .collect();
    Some(json!({
        "id": id.to_string(),
        "title": display.titles.get(id),
        "url": display.urls.get(id),
        "declared_status": declared.map(Status::as_str),
        "reason": node.deferred,
        "held_by": if open.is_empty() { "declaration" } else { "prerequisites" },
        "open_prerequisites": open,
        "recoverable_branches": branches,
        "linked_pull_requests": pulls,
    }))
}

/// Whether a held task declares `parked` with no work to resume: no linked
/// pull request and, in the home repository, no recoverable branch.
fn without_work(node: &Node, task: &Value) -> bool {
    node.declared_status == Some(Status::Parked)
        && node.pull_requests.is_empty()
        && task["recoverable_branches"]
            .as_array()
            .is_some_and(Vec::is_empty)
}

/// `--human`: the held tasks, each with what holds it and the work that
/// exists, then the warnings. Every GitHub or local text is made safe ([`hs`]).
pub fn prose(line: &Value) -> String {
    let tasks = line["tasks"].as_array().map_or(&[][..], Vec::as_slice);
    let mut out = vec![format!(
        "{} held task(s) in plan {} ({})",
        tasks.len(),
        hs(&line["artifact_hash"]),
        hs(&line["planning_profile"])
    )];
    for task in tasks {
        out.extend(task_prose(task));
    }
    for warning in line["warnings"].as_array().into_iter().flatten() {
        out.push(format!(
            "warning {} {}: {}",
            hs(&warning["code"]),
            hs(&warning["subject"]),
            hs(&warning["message"])
        ));
    }
    out.join("\n")
}

/// One held task as prose: what holds it, its reason, branches and pull
/// requests.
fn task_prose(task: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let declared = match (task["declared_status"].as_str(), task["reason"].is_string()) {
        (Some(status), true) => format!("{status}, deferred"),
        (Some(status), false) => status.to_owned(),
        (None, _) => "deferred".to_owned(),
    };
    let held = if task["held_by"] == "prerequisites" {
        format!(
            "waiting on {}",
            texts(&task["open_prerequisites"]).join(", ")
        )
    } else {
        "held by its declaration".to_owned()
    };
    let title = if task["title"].is_string() {
        format!(": {}", hs(&task["title"]))
    } else {
        String::new()
    };
    out.push(format!(
        "{} {} ({held}){title}",
        hs(&task["id"]),
        hs(&Value::String(declared)),
    ));
    if task["reason"].is_string() {
        out.push(format!("  reason: {}", hs(&task["reason"])));
    }
    out.push(match task["recoverable_branches"].as_array() {
        None => "  branches: not read outside the home repository".to_owned(),
        Some(branches) if branches.is_empty() => "  branches: none".to_owned(),
        Some(_) => format!(
            "  branches: {}",
            texts(&task["recoverable_branches"]).join(", ")
        ),
    });
    let pulls: Vec<String> = task["linked_pull_requests"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|pull| {
            let state = if pull["draft"] == true {
                "draft"
            } else {
                "ready"
            };
            format!("{}#{} ({state})", hs(&pull["repository"]), pull["number"])
        })
        .collect();
    out.push(if pulls.is_empty() {
        "  pull requests: none".to_owned()
    } else {
        format!("  pull requests: {}", pulls.join(", "))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::{held, prose};
    use crate::render::Display;
    use issue_dag_core::{Graph, IssueRef, Node, Status};
    use serde_json::json;

    /// A node the trust gate kept out, or an opaque one, is never held, even
    /// if it were to carry a declaration (C3): the planner gives such a node
    /// none, so only this guard is exercised here.
    #[test]
    fn an_untrusted_or_opaque_node_is_never_held() {
        let (graph, display) = (Graph::default(), Display::default());
        let id = IssueRef::parse("o/r#1").expect("a reference");
        let declared = |opaque, untrusted| Node {
            opaque,
            untrusted,
            declared_status: Some(Status::Parked),
            deferred: Some("reason".to_owned()),
            ..Node::default()
        };
        for (opaque, untrusted) in [(false, true), (true, false), (true, true)] {
            let node = declared(opaque, untrusted);
            assert_eq!(held(&graph, &display, &id, &node), None, "{node:?}");
        }
        assert!(held(&graph, &display, &id, &declared(false, false)).is_some());
    }

    #[test]
    fn a_held_task_prints_each_text_made_safe() {
        let line = json!({"event": "parked", "artifact_hash": "h", "planning_profile": "p",
            "tasks": [{"id": "o/r#1", "title": "t\u{202e}", "declared_status": "parked",
                       "reason": "r\n", "held_by": "prerequisites", "open_prerequisites": ["o/r#2"],
                       "recoverable_branches": ["task/1-\u{1b}x"],
                       "linked_pull_requests": [{"repository": "o/r", "number": 3, "draft": false}]},
                      {"id": "x/y#4", "title": null, "declared_status": null, "reason": "later",
                       "held_by": "declaration", "open_prerequisites": [],
                       "recoverable_branches": null, "linked_pull_requests": []}],
            "warnings": []});
        assert_eq!(
            Some(prose(&line)).as_deref(),
            Some(
                "2 held task(s) in plan h (p)\n\
                 o/r#1 parked, deferred (waiting on o/r#2): t\\u202e\n  reason: r\\u000a\n  \
                 branches: task/1-\\u001bx\n  pull requests: o/r#3 (ready)\n\
                 x/y#4 deferred (held by its declaration)\n  reason: later\n  \
                 branches: not read outside the home repository\n  pull requests: none"
            )
        );
    }
}
