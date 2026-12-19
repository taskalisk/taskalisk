//! This module owns the command line of `taskalisk views render`
//! (flyingrobots/taskalisk#277): it plans exactly as `plan` does, renders
//! the generated comments of the named ROADMAP and its milestones from that
//! compile ([`crate::view_comments`]), and writes one `taskalisk.view` line
//! for each. It writes nothing to GitHub.

use std::path::Path;

use issue_dag_core::{IssueRef, Outcome, plan_with_profile};
use issue_dag_gh::GhForge;
use serde_json::{Value, json};

use crate::cli::{self, Arguments, Failure, SECRETS};
use crate::human::hs;
use crate::parley::{Run, schema_ref, schemas};
use crate::render::{self, Display};
use crate::view_comments::{self, Comment, Input, Refusal};

/// The command's name, as `--help` lists it; its one subcommand is
/// `render`.
pub const COMMAND: &str = "views";
/// The subcommand.
pub const SUBCOMMAND: &str = "render";
/// The result line's schema.
const RESULT: (&str, &str) = ("taskalisk.view", "1.0.0");
const SCHEMA: &str = include_str!("../../../skills/taskalisk/schemas/taskalisk.view.schema.json");
const ERROR_SCHEMA: &str = include_str!("../schemas/parley.error.schema.json");
const STARTUP_SCHEMA: &str = include_str!("../schemas/parley.startup.failed.schema.json");
const INTENT: &str = "views render --roadmap OWNER/REPO#N: render the generated comment of the named ROADMAP and of each of its milestones (summary, table board, status-coloured Mermaid dependency graph and first-line record, docs/views.md) from the same compile as plan (read-only). Takes the plan's discovery, trust and --profile flags.";

/// The plan flags `views render` refuses: each changes what a plan writes
/// or where it reads from.
pub const REFUSED: [&str; 9] = crate::parked::REFUSED;

/// What the command reads and writes: the reads of a live plan, no write.
pub fn effects(reads: &[&str]) -> Value {
    json!({"reads": reads, "writes": [], "network": true, "idempotent": true})
}

/// `views --help`: the command, then the schemas of its result and, with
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

/// Reports a refusal as an error line.
fn refuse(run: &mut Run<'_>, refusal: &Refusal) {
    run.error(
        refusal.code,
        &refusal.message,
        Some(remedy(refusal.code)),
        Some(false),
        Some(json!({"subject": refusal.subject, "concerns": refusal.concerns})),
    );
}

const fn remedy(code: &str) -> &'static str {
    match code.as_bytes() {
        b"roadmap.none" => {
            "name one admitted container of the home repository with --roadmap OWNER/REPO#N"
        }
        b"roadmap.multiple" => "give --roadmap once",
        b"view.size" => {
            "split the milestone into smaller ones: even its counts do not fit the comment's budget"
        }
        b"view.secret" => "unset the secret's variable, or change the text that spells its value",
        b"view.unclassified" => {
            "fix the member's state; a closed member must be closed as completed or not planned"
        }
        _ => {
            "give the ROADMAP the shape root, milestones, tasks, each in the home repository, with each task in one milestone"
        }
    }
}

/// The one ROADMAP the run names, or `None` after reporting why there is
/// not one (`roadmap.none`, `roadmap.multiple`).
fn named_roadmap(run: &mut Run<'_>, arguments: &Arguments) -> Option<IssueRef> {
    let (code, problem, detail) = match arguments.roadmaps.as_slice() {
        // `parse` checked that every --roadmap is a reference.
        [one] => match IssueRef::parse(one) {
            Some(roadmap) => return Some(roadmap),
            None => (
                "roadmap.none",
                "the named ROADMAP is not a reference".to_owned(),
                None,
            ),
        },
        [] => ("roadmap.none", "no ROADMAP is named".to_owned(), None),
        many => (
            "roadmap.multiple",
            format!("{} ROADMAPs are named; a run renders one", many.len()),
            Some(json!({"roadmaps": many})),
        ),
    };
    run.error(code, &problem, Some(remedy(code)), Some(false), detail);
    None
}

/// Reads the backlog as `plan` does, plans it, and writes the views of a
/// compiled plan, or the errors of a run that has none.
pub fn live(run: &mut Run<'_>, arguments: &Arguments, cwd: &Path) {
    let Some(roadmap) = named_roadmap(run, arguments) else {
        return;
    };
    let resolved = match cli::live_home(cwd, arguments.repo.as_deref()) {
        Ok(resolved) => resolved,
        Err(error) => return Failure::gh(&error).report(run),
    };
    cli::report_live_home(run, &resolved);
    let Some(branches) = cli::listed_branches(run, &resolved.dir) else {
        return;
    };
    let home = resolved.home.clone();
    let Some(parameters) = cli::live_parameters(run, arguments, home.clone(), &resolved.dir) else {
        return;
    };
    let forge = GhForge::new(home.clone()).current_dir(&resolved.dir);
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
    // A view is rendered only from a plan that is `ok`: anything else
    // renders nothing and reports why, as `plan` does (fail closed).
    let ok = lines.first().is_some_and(|plan| plan["ok"] == true);
    let (Outcome::Planned { graph, .. }, Some(plan), true) = (outcome, lines.first(), ok) else {
        return not_ok(run, &lines);
    };
    let document = match render::result_document(&parameters, outcome, Some(&display)) {
        Ok(document) => document,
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
    let mut dag = crate::artifacts::project(&document);
    let display = redacted(run, &display, &mut dag);
    let input = Input {
        graph,
        display: &display,
        profile,
        home: &home,
        roadmap: &roadmap,
        dag: &dag,
    };
    write_views(run, &input, plan);
}

/// The display input and the `dag.json` projection with each declared
/// secret's value redacted, as the build artifacts are, before any comment
/// is rendered or hashed: the writer would otherwise redact the finished
/// line, and the text would no longer match its own record, `text_sha256`
/// and `characters`.
fn redacted(run: &mut Run<'_>, display: &Display, dag: &mut Value) -> Display {
    let mut titles = Value::Object(
        display
            .titles
            .iter()
            .map(|(id, title)| (id.to_string(), Value::String(title.clone())))
            .collect(),
    );
    let mut found = run.redact(&mut titles);
    found.extend(run.redact(dag).into_iter().map(|p| format!("/dag{p}")));
    let mut out = display.clone();
    for (id, title) in &mut out.titles {
        if let Some(text) = titles[id.to_string()].as_str() {
            text.clone_into(title);
        }
    }
    if !found.is_empty() {
        run.step(
            "redacted declared secrets from the view inputs",
            "a declared secret's value is redacted from the titles before the comments are rendered and hashed, so each comment matches its own record (flyingrobots/taskalisk#277)",
            Some(json!({"redacted": found})),
        );
    }
    out
}

/// One `taskalisk.view` line per rendered comment, or the refusals.
fn write_views(run: &mut Run<'_>, input: &Input<'_>, plan: &Value) {
    match view_comments::render(input) {
        Err(refusals) => {
            for refusal in &refusals {
                refuse(run, refusal);
            }
        }
        Ok(views) => {
            for view in views {
                match view {
                    Ok(comment) => {
                        let line = line(&comment, plan, input.profile.id());
                        // A secret the inputs did not hold whole, formed
                        // only by the rendered text, would be redacted
                        // from the line and break its hashes: refuse.
                        if run.redact(&mut line.clone()).is_empty() {
                            run.result(line);
                        } else {
                            refuse(run, &secret_refusal(&comment));
                        }
                    }
                    Err(refusal) => refuse(run, &refusal),
                }
            }
        }
    }
}

/// The findings and errors of a plan that is not `ok`, which renders no
/// view.
fn not_ok(run: &mut Run<'_>, lines: &[Value]) {
    for line in lines.iter().filter(|l| l["event"] == "finding") {
        run.result(line.clone());
    }
    cli::plan_errors(run, lines);
    if !run_has_errors(lines) {
        run.error(
            "plan.not_ok",
            "the plan is not ok, so no view is rendered",
            Some("fix the findings the plan reports, then render again"),
            Some(false),
            None,
        );
    }
}

/// The refusal of a comment whose rendered text holds a declared secret.
fn secret_refusal(comment: &Comment) -> Refusal {
    Refusal {
        code: "view.secret",
        subject: comment.container.to_string(),
        concerns: None,
        message: "the rendered comment holds a declared secret's value, so it is not printed"
            .to_owned(),
    }
}

/// Whether the plan's lines name an error code `plan_errors` reports.
fn run_has_errors(lines: &[Value]) -> bool {
    lines.first().is_some_and(|plan| {
        plan["error_codes"]
            .as_array()
            .is_some_and(|c| !c.is_empty())
    })
}

/// The `taskalisk.view` line of a rendered comment.
fn line(comment: &Comment, plan: &Value, profile: &str) -> Value {
    let board: Option<Vec<Value>> = (comment.kind == view_comments::Kind::Milestone).then(|| {
        comment
            .board
            .iter()
            .map(|(id, column)| json!({"id": id.to_string(), "column": column.key()}))
            .collect()
    });
    let milestones: Option<Vec<Value>> =
        (comment.kind == view_comments::Kind::Roadmap).then(|| {
            comment
                .milestones
                .iter()
                .map(|(id, open, counts, estimate)| {
                    json!({
                        "id": id.to_string(),
                        "state": if *open { "open" } else { "closed" },
                        "counts": counts.json(),
                        "estimate": estimate.json(),
                    })
                })
                .collect()
        });
    json!({
        "event": "view", "_schema": schema_ref(RESULT),
        "artifact_hash": plan["artifact_hash"],
        "planning_profile": profile,
        "container": comment.container.to_string(),
        "kind": comment.kind.as_str(),
        "renderer": view_comments::RENDERER,
        "profile": profile,
        "digest": comment.digest,
        "text_sha256": comment.text_sha256(),
        "characters": comment.text.chars().count(),
        "degraded": comment.degraded,
        "counts": comment.counts.json(),
        "estimate": comment.estimate.json(),
        "board": board,
        "milestones": milestones,
        "text": comment.text,
        "full_text": comment.full_text,
    })
}

/// `--human`: the comment as written, each of its lines made safe.
pub fn prose(line: &Value) -> String {
    line["text"]
        .as_str()
        .unwrap_or_default()
        .trim_end_matches('\n')
        .split('\n')
        .map(|part| hs(&Value::String(part.to_owned())))
        .collect::<Vec<_>>()
        .join("\n")
}
