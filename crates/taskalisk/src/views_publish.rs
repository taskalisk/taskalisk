//! `taskalisk views publish` (taskalisk/taskalisk#279): write each enrolled
//! container's generated comment under the write protocol of
//! `docs/views.md` and ADR 0017. The writer updates designated comments
//! only. It never writes an issue body, never writes a human-authored
//! comment, and never creates or deletes a comment.

use std::path::Path;
use std::process::Command;

use issue_dag_core::{IssueRef, Outcome, Repo, plan_with_profile};
use issue_dag_gh::{GhForge, IssueComment};
use issue_dag_git::GitRepository;
use serde_json::{Value, json};

use crate::cli::{self, Arguments, Failure, SECRETS};
use crate::parley::{Run, schema_ref, schemas};
use crate::render::{self, Display};
use crate::view_comments::{self, Comment, Input, RENDERER, Refusal};
use crate::views_enroll::{self, Enrollment, Inventory};
use crate::views_ledger::{
    BASELINE_REF, Digest, IntentDecision, Ledger, LedgerError, ProfileIdentity, Publication,
    RendererIdentity, RunIdentity, STATE_REF, Settlement,
};

/// The subcommand.
pub const SUBCOMMAND: &str = "publish";
/// The result line's schema.
const RESULT: (&str, &str) = ("taskalisk.publication", "1.0.0");
const SCHEMA: &str =
    include_str!("../../../skills/taskalisk/schemas/taskalisk.publication.schema.json");
const ERROR_SCHEMA: &str = include_str!("../schemas/parley.error.schema.json");
const STARTUP_SCHEMA: &str = include_str!("../schemas/parley.startup.failed.schema.json");
/// The remote whose `refs/heads/taskalisk/views-state` the writer fetches
/// and pushes.
const REMOTE: &str = "origin";

/// What `views publish` reads and writes.
pub fn effects(reads: &[&str]) -> Value {
    let mut reads: Vec<&str> = reads.to_vec();
    reads.extend([
        "github:enrolled issue comments",
        ".taskalisk/views/enrollments.json",
        "git:refs/heads/taskalisk/views-state",
    ]);
    json!({
        "reads": reads,
        "writes": [
            "github:enrolled generated comments",
            "git:refs/heads/taskalisk/views-state",
        ],
        "network": true,
        "idempotent": true,
    })
}

/// The intent line of `views publish`.
pub const INTENT: &str = "views publish --roadmap OWNER/REPO#N: write each enrolled container's generated comment under the write protocol of docs/views.md. Never writes an issue body or a human-authored comment. --reviewed marks an explicit reviewed run for a renderer or profile change.";

/// `views publish --help`: the command, then the publication schema and,
/// with `include_errors`, the shared error schemas.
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
            "event": "command", "name": crate::views_command::COMMAND, "intent": INTENT,
            "effects": effect, "secrets": SECRETS, "emits": emits,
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

/// One target's outcome in the run report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutcomeKind {
    Unchanged,
    WrittenAndVerified,
    Refused,
    Failed,
    Mismatch,
    OutcomeUnknown,
}

impl OutcomeKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::WrittenAndVerified => "written-and-verified",
            Self::Refused => "refused",
            Self::Failed => "failed",
            Self::Mismatch => "mismatch",
            Self::OutcomeUnknown => "outcome-unknown",
        }
    }

    const fn unsuccessful(self) -> bool {
        !matches!(self, Self::Unchanged | Self::WrittenAndVerified)
    }
}

/// A parsed first-line record.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    protocol: String,
    kind: String,
    renderer: u64,
    profile: String,
    digest: String,
}

enum LocalRefusal {
    Malformed,
    Version,
    Size,
}

struct ObservedTarget<'a> {
    comment: &'a Comment,
    enrollment: &'a Enrollment,
    body: String,
}

enum TargetError {
    Identity(String),
    Unverified(String),
}

enum Class {
    Unchanged,
    Write,
    Upgrade,
    Divergence,
}

/// Reads the backlog, runs preflight, and publishes.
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
    let inventory = match views_enroll::load(&resolved.dir, &home) {
        Ok(inventory) => inventory,
        Err(error) => {
            return refuse(run, error.code, &home.to_string(), &error.message);
        }
    };
    if let Err(error) = fetch_ledger(&resolved.dir) {
        return refuse(run, "view.unverified", STATE_REF, &error);
    }
    let opened = match GitRepository::open(&resolved.dir) {
        Ok(opened) => opened,
        Err(error) => {
            return refuse(run, "view.unverified", STATE_REF, &error.to_string());
        }
    };
    let mut ledger = match Ledger::open(&opened, REMOTE) {
        Ok(ledger) => ledger,
        Err(error) => return ledger_refuse(run, &error),
    };
    let forge = GhForge::new(home.clone()).current_dir(&resolved.dir);

    // Reconciliation and settlement may have committed even when a later
    // step refused, so the state branch is pushed after the opened ledger
    // is dropped.
    {
        if let Err(error) = reconcile(&forge, &home, &inventory, &mut ledger) {
            ledger_refuse(run, &error);
        } else if let Some(prepared) = compile_views(
            run,
            arguments,
            &resolved.dir,
            &home,
            &roadmap,
            &branches,
            &forge,
        ) {
            let mut session = Session {
                home: &home,
                roadmap: &roadmap,
                inventory: &inventory,
                forge: &forge,
                ledger: &mut ledger,
            };
            publish_prepared(run, arguments, &mut session, &prepared);
        }
    }
    if let Err(error) = push_ledger(&resolved.dir) {
        refuse(run, "view.unverified", STATE_REF, &error);
    }
}

struct Session<'a> {
    home: &'a Repo,
    roadmap: &'a IssueRef,
    inventory: &'a Inventory,
    forge: &'a GhForge,
    ledger: &'a mut Ledger<'a>,
}

struct Prepared {
    comments: Vec<Comment>,
    render_local: Vec<Refusal>,
    profile: issue_dag_core::PlanningProfile,
}

fn compile_views(
    run: &mut Run<'_>,
    arguments: &Arguments,
    dir: &Path,
    home: &Repo,
    roadmap: &IssueRef,
    branches: &[String],
    forge: &GhForge,
) -> Option<Prepared> {
    let parameters = cli::live_parameters(run, arguments, home.clone(), dir)?;
    let profile = arguments.profile;
    let outcome = plan_with_profile(&parameters, forge, profile);
    let failures = forge.failures();
    let observations = forge.observations();
    let mut display = cli::display(forge.shown(), &observations, &parameters, branches);
    display.profile = profile;
    if failures.is_empty() {
        cli::observed(run, &observations, &display);
    }
    let outcome = match &outcome {
        Ok(outcome) => outcome,
        Err(missing) => {
            run.error(
                "plan.observation_missing",
                &format!("the planner read a slot the forge did not record: {missing}"),
                Some("report this defect with the receipt"),
                Some(false),
                None,
            );
            return None;
        }
    };
    cli::record_with_profile(run, &parameters, outcome, profile);
    if !failures.is_empty() || !matches!(outcome, Outcome::Planned { .. } | Outcome::Invalid { .. })
    {
        cli::conclude(
            run,
            &parameters,
            outcome,
            &failures,
            &display,
            None,
            cli::Artifacts::Skip,
        );
        return None;
    }
    let lines = match render::lines(&parameters, outcome, Some(&display)) {
        Ok(lines) => lines,
        Err(why) => {
            run.error(
                "plan.not_rendered",
                &format!("the plan could not be rendered: {why:?}"),
                Some("report this defect with the receipt"),
                Some(false),
                None,
            );
            return None;
        }
    };
    let ok = lines.first().is_some_and(|plan| plan["ok"] == true);
    if !ok || !matches!(outcome, Outcome::Planned { .. }) {
        not_ok(run, &lines);
        return None;
    }
    render_prepared(run, &parameters, outcome, &display, home, roadmap, profile)
}

fn render_prepared(
    run: &mut Run<'_>,
    parameters: &issue_dag_core::Parameters,
    outcome: &Outcome,
    display: &Display,
    home: &Repo,
    roadmap: &IssueRef,
    profile: issue_dag_core::PlanningProfile,
) -> Option<Prepared> {
    let Outcome::Planned { graph, .. } = outcome else {
        return None;
    };
    let document = match render::result_document(parameters, outcome, Some(display)) {
        Ok(document) => document,
        Err(why) => {
            run.error(
                "plan.not_rendered",
                &format!("the plan could not be rendered: {why:?}"),
                Some("report this defect with the receipt"),
                Some(false),
                None,
            );
            return None;
        }
    };
    let mut dag = crate::artifacts::project(&document);
    let display = redacted(run, display, &mut dag);
    let input = Input {
        graph,
        display: &display,
        profile,
        home,
        roadmap,
        dag: &dag,
    };
    let rendered = match view_comments::render(&input) {
        Ok(views) => views,
        Err(refusals) => {
            for refusal in &refusals {
                refuse_render(run, refusal);
            }
            return None;
        }
    };
    let mut comments = Vec::new();
    let mut render_local = Vec::new();
    for view in rendered {
        match view {
            Ok(comment) => comments.push(comment),
            Err(refusal) if refusal.code == "view.size" || refusal.code == "view.secret" => {
                render_local.push(refusal);
            }
            Err(refusal) => {
                refuse_render(run, &refusal);
                return None;
            }
        }
    }
    Some(Prepared {
        comments,
        render_local,
        profile,
    })
}

fn publish_prepared<'a>(
    run: &mut Run<'_>,
    arguments: &Arguments,
    session: &mut Session<'a>,
    prepared: &'a Prepared,
) {
    let Some(targets) = observe_prepared(run, session, &prepared.comments) else {
        return;
    };
    if refuse_recorded_drift(run, session.inventory, session.ledger) {
        return;
    }
    let Some((writes, local, mut reports)) = classify_targets(
        run,
        arguments,
        prepared.profile.id(),
        session.ledger,
        &targets,
    ) else {
        return;
    };
    for refusal in &prepared.render_local {
        refuse_render(run, refusal);
    }
    let would_write = writes.len() + local.len() + prepared.render_local.len();
    if would_write > session.inventory.bound() {
        return refuse(
            run,
            "view.bulk",
            &session.roadmap.to_string(),
            "the run would write more comments than the enrolment inventory allows",
        );
    }
    let mut unsuccessful = !prepared.render_local.is_empty();
    for (comment, enrollment, code) in local {
        refuse(
            run,
            code,
            &comment.container.to_string(),
            "the verified comment cannot be published",
        );
        reports.push(report(comment, enrollment, OutcomeKind::Refused));
        unsuccessful = true;
    }
    write_targets(
        run,
        session,
        prepared.profile,
        writes,
        &mut reports,
        &mut unsuccessful,
    );
    for line in reports {
        run.result(line);
    }
    if unsuccessful {
        run.error(
            "view.publication_failed",
            "the publication run did not settle every target as unchanged or written-and-verified",
            Some("read the per-target outcomes, then reconcile before any retry"),
            Some(false),
            None,
        );
    }
}

fn observe_prepared<'a>(
    run: &mut Run<'_>,
    session: &mut Session<'a>,
    comments: &'a [Comment],
) -> Option<Vec<ObservedTarget<'a>>> {
    let mut observed = Vec::new();
    for enrollment in &session.inventory.enrollments {
        match observe_target(session.forge, session.home, enrollment) {
            Ok(comment) => observed.push((enrollment, comment.body)),
            Err(TargetError::Identity(message)) => {
                refuse(
                    run,
                    "view.identity",
                    &enrollment.container.to_string(),
                    &message,
                );
                return None;
            }
            Err(TargetError::Unverified(message)) => {
                refuse(
                    run,
                    "view.unverified",
                    &enrollment.container.to_string(),
                    &message,
                );
                return None;
            }
        }
    }
    for (enrollment, body) in &observed {
        let log = match session.ledger.log(&enrollment.target) {
            Ok(log) => log,
            Err(error) => {
                ledger_refuse(run, &error);
                return None;
            }
        };
        let Some(verified) = log.verified() else {
            refuse(
                run,
                "view.unverified",
                &enrollment.container.to_string(),
                "the ledger has no verified digest for this target",
            );
            return None;
        };
        if Digest::of(body.as_bytes()) != *verified {
            refuse(
                run,
                "view.drifted",
                &enrollment.container.to_string(),
                "the observed comment bytes differ from the ledger's last verified digest",
            );
            return None;
        }
    }
    let mut targets = Vec::new();
    for comment in comments {
        let Some(enrollment) = session.inventory.get(&comment.container) else {
            refuse(
                run,
                "view.identity",
                &comment.container.to_string(),
                "the container is not enrolled",
            );
            return None;
        };
        let Some((_, body)) = observed
            .iter()
            .find(|(entry, _)| entry.container == comment.container)
        else {
            refuse(
                run,
                "view.identity",
                &comment.container.to_string(),
                "the container is not enrolled",
            );
            return None;
        };
        targets.push(ObservedTarget {
            comment,
            enrollment,
            body: body.clone(),
        });
    }
    Some(targets)
}

fn refuse_recorded_drift(
    run: &mut Run<'_>,
    inventory: &Inventory,
    ledger: &mut Ledger<'_>,
) -> bool {
    for enrollment in &inventory.enrollments {
        let log = match ledger.log(&enrollment.target) {
            Ok(log) => log,
            Err(error) => {
                ledger_refuse(run, &error);
                return true;
            }
        };
        if let (Some(verified), Some(observed)) = (log.verified(), log.drifted()) {
            ledger_refuse(
                run,
                &LedgerError::Drifted {
                    subject: enrollment.target.to_string(),
                    verified: verified.clone(),
                    observed: observed.clone(),
                },
            );
            return true;
        }
        if log.drifted().is_some() || log.verified().is_none() {
            refuse(
                run,
                "view.unverified",
                &enrollment.container.to_string(),
                "the ledger has no verified digest for this target",
            );
            return true;
        }
    }
    false
}

type WritePlan<'a> = (
    Vec<(&'a Comment, &'a Enrollment, String)>,
    Vec<(&'a Comment, &'a Enrollment, &'static str)>,
    Vec<Value>,
);

fn classify_targets<'a>(
    run: &mut Run<'_>,
    arguments: &Arguments,
    profile: &str,
    ledger: &mut Ledger<'_>,
    targets: &'a [ObservedTarget<'a>],
) -> Option<WritePlan<'a>> {
    let mut writes = Vec::new();
    let mut local = Vec::new();
    let mut reports = Vec::new();
    for target in targets {
        let log = match ledger.log(&target.enrollment.target) {
            Ok(log) => log,
            Err(error) => {
                ledger_refuse(run, &error);
                return None;
            }
        };
        let Some(verified) = log.verified() else {
            refuse(
                run,
                "view.unverified",
                &target.comment.container.to_string(),
                "the ledger has no verified digest for this target",
            );
            return None;
        };
        if Digest::of(target.body.as_bytes()) != *verified {
            refuse(
                run,
                "view.drifted",
                &target.comment.container.to_string(),
                "the observed comment bytes differ from the ledger's last verified digest",
            );
            return None;
        }
        match classify_local(target.comment, &target.body) {
            Err(LocalRefusal::Malformed) => {
                local.push((target.comment, target.enrollment, "view.malformed"));
            }
            Err(LocalRefusal::Version) => {
                local.push((target.comment, target.enrollment, "view.version"));
            }
            Err(LocalRefusal::Size) => {
                local.push((target.comment, target.enrollment, "view.size"));
            }
            Ok(record) => match classify_change(
                target.comment,
                &record,
                &target.body,
                profile,
                arguments.reviewed(),
            ) {
                Class::Unchanged => reports.push(report(
                    target.comment,
                    target.enrollment,
                    OutcomeKind::Unchanged,
                )),
                Class::Write => {
                    writes.push((target.comment, target.enrollment, target.body.clone()));
                }
                Class::Upgrade => {
                    refuse(
                        run,
                        "view.upgrade",
                        &target.comment.container.to_string(),
                        "a renderer or profile change needs an explicit reviewed run",
                    );
                    return None;
                }
                Class::Divergence => {
                    refuse(
                        run,
                        "view.divergence",
                        &target.comment.container.to_string(),
                        "identical rendering inputs produced different text",
                    );
                    return None;
                }
            },
        }
    }
    Some((writes, local, reports))
}

fn write_targets(
    run: &mut Run<'_>,
    session: &mut Session<'_>,
    profile: issue_dag_core::PlanningProfile,
    writes: Vec<(&Comment, &Enrollment, String)>,
    reports: &mut Vec<Value>,
    unsuccessful: &mut bool,
) {
    let mut pending_writes = Vec::new();
    for (comment, enrollment, previous) in writes {
        let Ok(view_digest) = Digest::try_from(comment.digest.clone()) else {
            refuse(
                run,
                "view.unverified",
                &comment.container.to_string(),
                "the rendered view digest is not a SHA-256 digest",
            );
            *unsuccessful = true;
            return;
        };
        let publication = Publication {
            target: enrollment.target.clone(),
            view_digest,
            renderer: RendererIdentity::new(RENDERER),
            profile: ProfileIdentity::new(profile.id()),
            run: RunIdentity::new(run.id()),
        };
        let previous_digest = Digest::of(previous.as_bytes());
        let intended = Digest::of(comment.text.as_bytes());
        match session
            .ledger
            .record_intent(&publication, Some(&previous_digest), &intended)
        {
            Ok(IntentDecision::Unchanged) => {
                reports.push(report(comment, enrollment, OutcomeKind::Unchanged));
            }
            Ok(IntentDecision::Recorded) => {
                pending_writes.push((comment, enrollment, previous_digest));
            }
            Err(error) => {
                ledger_refuse(run, &error);
                *unsuccessful = true;
                return;
            }
        }
    }
    let mut stop_writes = false;
    let mut written = Vec::new();
    for (comment, enrollment, previous_digest) in pending_writes {
        if stop_writes {
            reports.push(report(comment, enrollment, OutcomeKind::OutcomeUnknown));
            *unsuccessful = true;
            continue;
        }
        match recheck_target(session, enrollment, &previous_digest) {
            Recheck::Ready => {
                let _ = session.forge.replace_comment(
                    session.home,
                    enrollment.target.comment_id(),
                    &comment.text,
                );
                written.push((comment, enrollment));
            }
            Recheck::Changed(body) => {
                let outcome = settle_observed(session.ledger, enrollment, Some(&body));
                reports.push(report(comment, enrollment, outcome));
                *unsuccessful = true;
                stop_writes = outcome == OutcomeKind::Mismatch;
            }
            Recheck::Unknown => {
                reports.push(report(comment, enrollment, OutcomeKind::OutcomeUnknown));
                *unsuccessful = true;
            }
        }
    }
    for (comment, enrollment) in written {
        let outcome = settle_write(session, comment, enrollment);
        reports.push(report(comment, enrollment, outcome));
        *unsuccessful |= outcome.unsuccessful();
    }
}

enum Recheck {
    Ready,
    Changed(String),
    Unknown,
}

/// Rechecks the comment immediately before the write. A failed read is
/// observed once more; the write proceeds only when the body is still the
/// previous verified body and the four identities still match.
fn recheck_target(session: &Session<'_>, enrollment: &Enrollment, previous: &Digest) -> Recheck {
    let first = session
        .forge
        .issue_comment(session.home, enrollment.target.comment_id());
    let observed = match first {
        Ok(Some(comment)) => Some(comment),
        Ok(None) | Err(_) => match session
            .forge
            .issue_comment(session.home, enrollment.target.comment_id())
        {
            Ok(Some(comment)) => Some(comment),
            Ok(None) | Err(_) => None,
        },
    };
    let Some(comment) = observed else {
        return Recheck::Unknown;
    };
    if Digest::of(comment.body.as_bytes()) == *previous && identity_matches(&comment, enrollment) {
        Recheck::Ready
    } else {
        Recheck::Changed(comment.body)
    }
}

fn settle_write(
    session: &mut Session<'_>,
    comment: &Comment,
    enrollment: &Enrollment,
) -> OutcomeKind {
    let _ = comment;
    let observed = read_back(session.forge, session.home, enrollment.target.comment_id());
    let outcome = settle_observed(session.ledger, enrollment, observed.as_deref());
    if outcome != OutcomeKind::OutcomeUnknown {
        return outcome;
    }
    // Step 13: observe again before the run ends. Never retry the write.
    let again = read_back(session.forge, session.home, enrollment.target.comment_id());
    settle_observed(session.ledger, enrollment, again.as_deref())
}

fn settle_observed(
    ledger: &mut Ledger<'_>,
    enrollment: &Enrollment,
    observed: Option<&str>,
) -> OutcomeKind {
    let digest = observed.map(|body| Digest::of(body.as_bytes()));
    match ledger.settle(&enrollment.target, digest.as_ref()) {
        Ok(Settlement::Settled) => OutcomeKind::WrittenAndVerified,
        Ok(Settlement::NotVisible) => OutcomeKind::Failed,
        Ok(Settlement::NothingPending) => OutcomeKind::Unchanged,
        Err(LedgerError::Drifted { .. }) => OutcomeKind::Mismatch,
        Err(_) => OutcomeKind::OutcomeUnknown,
    }
}

fn named_roadmap(run: &mut Run<'_>, arguments: &Arguments) -> Option<IssueRef> {
    match arguments.roadmaps.as_slice() {
        [one] => IssueRef::parse(one).or_else(|| {
            run.error(
                "roadmap.none",
                "the named ROADMAP is not a reference",
                Some("name one admitted container of the home repository with --roadmap OWNER/REPO#N"),
                Some(false),
                None,
            );
            None
        }),
        [] => {
            run.error(
                "roadmap.none",
                "no ROADMAP is named",
                Some("name one admitted container of the home repository with --roadmap OWNER/REPO#N"),
                Some(false),
                None,
            );
            None
        }
        many => {
            run.error(
                "roadmap.multiple",
                &format!("{} ROADMAPs are named; a run publishes one", many.len()),
                Some("give --roadmap once"),
                Some(false),
                Some(json!({"roadmaps": many})),
            );
            None
        }
    }
}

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
            "a declared secret's value is redacted from the titles before the comments are rendered and hashed",
            Some(json!({"redacted": found})),
        );
    }
    out
}

fn not_ok(run: &mut Run<'_>, lines: &[Value]) {
    for line in lines.iter().filter(|l| l["event"] == "finding") {
        run.result(line.clone());
    }
    cli::plan_errors(run, lines);
}

fn refuse(run: &mut Run<'_>, code: &str, subject: &str, message: &str) {
    run.error(
        code,
        message,
        Some(remedy(code)),
        Some(false),
        Some(json!({"subject": subject})),
    );
}

fn refuse_render(run: &mut Run<'_>, refusal: &Refusal) {
    refuse(run, refusal.code, &refusal.subject, &refusal.message);
}

fn ledger_refuse(run: &mut Run<'_>, error: &LedgerError) {
    let code = error.finding().unwrap_or("view.unverified");
    refuse(run, code, STATE_REF, &error.to_string());
}

const fn remedy(code: &str) -> &'static str {
    match code.as_bytes() {
        b"view.drifted" => "run taskalisk views repair after reviewing the drifted comment",
        b"view.unverified" => "restore the publication ledger, then publish again",
        b"view.upgrade" => "rerun with --reviewed after reviewing the renderer or profile change",
        b"view.identity" => {
            "fix the enrolment inventory or restore the designated comment; never rebind"
        }
        b"view.divergence" => "investigate and fix the renderer; do not repair the comment",
        _ => "fix the finding the run reports, then publish again",
    }
}

fn identity_matches(comment: &IssueComment, enrollment: &Enrollment) -> bool {
    comment.id == enrollment.target.comment_id()
        && comment.issue == enrollment.target.issue()
        && comment
            .repository
            .eq_ignore_ascii_case(enrollment.target.repository())
        && comment
            .author
            .eq_ignore_ascii_case(enrollment.target.expected_author())
}

fn observe_target(
    forge: &GhForge,
    home: &Repo,
    enrollment: &Enrollment,
) -> Result<IssueComment, TargetError> {
    match forge.issue_comment(home, enrollment.target.comment_id()) {
        Ok(Some(comment)) => {
            if identity_matches(&comment, enrollment) {
                Ok(comment)
            } else {
                Err(TargetError::Identity(
                    "the comment's repository, parent, ID or author does not match the enrolment"
                        .to_owned(),
                ))
            }
        }
        Ok(None) => Err(TargetError::Identity(
            "the designated comment is missing".to_owned(),
        )),
        Err(error) => Err(TargetError::Unverified(error.to_string())),
    }
}

fn reconcile(
    forge: &GhForge,
    home: &Repo,
    inventory: &Inventory,
    ledger: &mut Ledger<'_>,
) -> Result<(), LedgerError> {
    for enrollment in &inventory.enrollments {
        let log = match ledger.log(&enrollment.target) {
            Ok(log) => log,
            Err(LedgerError::Unverified { .. }) => continue,
            Err(error) => return Err(error),
        };
        if log.pending().is_none() {
            continue;
        }
        let observed = match forge.issue_comment(home, enrollment.target.comment_id()) {
            Ok(Some(comment)) if identity_matches(&comment, enrollment) => {
                Some(Digest::of(comment.body.as_bytes()))
            }
            Ok(Some(_) | None) | Err(_) => None,
        };
        match ledger.settle(&enrollment.target, observed.as_ref()) {
            Ok(_) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn classify_local(comment: &Comment, body: &str) -> Result<Record, LocalRefusal> {
    if comment.text.chars().count() > view_comments::COMMENT_BUDGET {
        return Err(LocalRefusal::Size);
    }
    let record = parse_record(body).map_err(|()| LocalRefusal::Malformed)?;
    if record.protocol != "v1" {
        return Err(LocalRefusal::Malformed);
    }
    parse_sections(body, &record.kind).map_err(|()| LocalRefusal::Malformed)?;
    if record.renderer > RENDERER {
        return Err(LocalRefusal::Version);
    }
    Ok(record)
}

fn classify_change(
    comment: &Comment,
    record: &Record,
    body: &str,
    profile: &str,
    reviewed: bool,
) -> Class {
    let version_changed = record.renderer != RENDERER || record.profile != profile;
    if version_changed && !reviewed {
        return Class::Upgrade;
    }
    if !version_changed && record.digest == comment.digest {
        if body == comment.text {
            return Class::Unchanged;
        }
        return Class::Divergence;
    }
    Class::Write
}

fn parse_record(body: &str) -> Result<Record, ()> {
    let line = body.lines().next().ok_or(())?;
    let inner = line
        .strip_prefix("<!-- taskalisk:view ")
        .and_then(|rest| rest.strip_suffix(" -->"))
        .ok_or(())?;
    let mut parts = inner.split_whitespace();
    let protocol = parts.next().ok_or(())?.to_owned();
    let mut kind = None;
    let mut renderer = None;
    let mut profile = None;
    let mut digest = None;
    for part in parts {
        if let Some(value) = part.strip_prefix("kind=") {
            kind = Some(value.to_owned());
        } else if let Some(value) = part.strip_prefix("renderer=") {
            renderer = value.parse().ok();
        } else if let Some(value) = part.strip_prefix("profile=") {
            profile = Some(value.to_owned());
        } else if let Some(value) = part.strip_prefix("digest=") {
            digest = Some(value.to_owned());
        }
    }
    Ok(Record {
        protocol,
        kind: kind.ok_or(())?,
        renderer: renderer.ok_or(())?,
        profile: profile.ok_or(())?,
        digest: digest.ok_or(())?,
    })
}

/// Parses the generated sections of a comment whose first-line record named
/// `kind`. A comment that presents itself as a generated view must carry the
/// renderer's heading, any remaining sections, and the generated footer.
fn parse_sections(body: &str, kind: &str) -> Result<(), ()> {
    let after = body.split_once('\n').ok_or(())?.1;
    let heading = match kind {
        "roadmap" => "## Roadmap view",
        "milestone" => "## Milestone view",
        _ => return Err(()),
    };
    let rest = after.strip_prefix(heading).ok_or(())?;
    let rest = rest.strip_prefix("\n\n").ok_or(())?;
    let (middle, footer) = rest.split_once("\n---\n\n").ok_or(())?;
    if !footer.starts_with("<sub>Generated by Taskalisk renderer ")
        || !footer.trim_end().ends_with("</sub>")
    {
        return Err(());
    }
    parse_section_middle(middle, kind)
}

fn parse_section_middle(middle: &str, kind: &str) -> Result<(), ()> {
    let mut rest = middle;
    let mut omitted = false;
    if let Some(after) = rest.strip_prefix("_Omitted to stay within the comment budget:") {
        omitted = true;
        rest = after
            .split_once("\n\n")
            .map_or("", |(_, remainder)| remainder);
    }
    let markers: &[&str] = match kind {
        "milestone" => &["| Members |", "### Board", "### Dependency graph"],
        "roadmap" => &[" milestone(s).", "### Milestones"],
        _ => return Err(()),
    };
    for (index, marker) in markers.iter().enumerate() {
        let present = if *marker == " milestone(s)." {
            rest.contains(" milestone(s).") && !rest.starts_with("### ")
        } else {
            rest.starts_with(marker)
        };
        if present {
            rest = consume_section(rest, markers.get(index + 1..).unwrap_or(&[]));
        } else if !omitted {
            return Err(());
        }
    }
    if rest.is_empty() { Ok(()) } else { Err(()) }
}

fn consume_section<'a>(rest: &'a str, later: &[&str]) -> &'a str {
    let mut cut = rest.len();
    for marker in later {
        if *marker == " milestone(s)." {
            continue;
        }
        let needle = format!("\n\n{marker}");
        if let Some(at) = rest.find(&needle) {
            cut = cut.min(at);
        }
    }
    rest.get(cut..)
        .map_or("", |tail| tail.strip_prefix("\n\n").unwrap_or(tail))
}

fn read_back(forge: &GhForge, home: &Repo, id: u64) -> Option<String> {
    forge
        .issue_comment(home, id)
        .ok()
        .flatten()
        .map(|comment| comment.body)
}

fn report(comment: &Comment, enrollment: &Enrollment, outcome: OutcomeKind) -> Value {
    json!({
        "event": "publication",
        "_schema": schema_ref(RESULT),
        "container": comment.container.to_string(),
        "comment_id": enrollment.target.comment_id(),
        "outcome": outcome.as_str(),
        "digest": comment.digest,
        "unsuccessful": outcome.unsuccessful(),
    })
}

fn fetch_ledger(dir: &Path) -> Result<(), String> {
    let remote = git(dir, &["ls-remote", "--heads", REMOTE, STATE_REF])?;
    if remote.trim().is_empty() {
        return Ok(());
    }
    git(
        dir,
        &["fetch", "-q", REMOTE, &format!("{STATE_REF}:{STATE_REF}")],
    )?;
    Ok(())
}

fn push_ledger(dir: &Path) -> Result<(), String> {
    let local = git(dir, &["for-each-ref", "--format=%(objectname)", STATE_REF])?;
    if local.trim().is_empty() {
        return Ok(());
    }
    git(
        dir,
        &["push", "-q", REMOTE, &format!("{STATE_REF}:{STATE_REF}")],
    )?;
    // The publisher pushes the baseline after the state branch, so a later
    // open can refuse a remote rewind. A missing local baseline after a
    // published state tip is unverified evidence, not a skipped push.
    let baseline = git(
        dir,
        &["for-each-ref", "--format=%(objectname)", BASELINE_REF],
    )?;
    if baseline.trim().is_empty() {
        return Err(format!(
            "{BASELINE_REF} is missing after {STATE_REF} was published"
        ));
    }
    git(
        dir,
        &[
            "push",
            "-q",
            REMOTE,
            &format!("{BASELINE_REF}:{BASELINE_REF}"),
        ],
    )?;
    Ok(())
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(name);
        }
    }
    let output = command
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

/// `--human`: one line per target.
#[must_use]
pub fn prose(line: &Value) -> String {
    format!(
        "{} comment {}: {}",
        line["container"].as_str().unwrap_or("?"),
        line["comment_id"],
        line["outcome"].as_str().unwrap_or("?")
    )
}

#[cfg(test)]
mod tests {
    use super::{parse_record, parse_sections};

    const RECORD: &str = "<!-- taskalisk:view v1 container=o/r#1 kind=roadmap renderer=1 profile=taskalisk/cross-repository-pull-requests/1 digest=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa text=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb -->";

    #[test]
    fn a_v1_record_names_its_renderer_profile_and_digest() {
        let body = format!("{RECORD}\nBody.\n");
        let record = parse_record(&body).expect("record");
        assert_eq!(record.protocol, "v1");
        assert_eq!(record.kind, "roadmap");
        assert_eq!(record.renderer, 1);
        assert_eq!(record.digest.len(), 64);
    }

    #[test]
    fn a_body_without_a_record_is_malformed() {
        assert!(parse_record("no record\n").is_err());
    }

    #[test]
    fn generated_roadmap_sections_parse_and_a_record_with_broken_sections_does_not() {
        let generated = format!(
            "{RECORD}\n## Roadmap view\n\n2 milestone(s).\n\n| Members | Open |\n| ---: | ---: |\n| 1 | 1 |\n\n**Open estimate:** 1 h; no open member is without one\n\n### Milestones\n\n| Milestone | State |\n| --- | --- |\n| o/r#10 | open |\n\n---\n\n<sub>Generated by Taskalisk renderer 1 under `taskalisk/cross-repository-pull-requests/1` from one compile; view digest `aaaaaaaaaaaaaaaa`. It describes the observation it was rendered from, and a failed refresh leaves the previous view in place. [Workflow status](https://github.com/o/r/actions).</sub>\n"
        );
        parse_sections(&generated, "roadmap").expect("generated sections");
        let broken = format!("{RECORD}\nBroken sections that cannot be parsed.\n");
        assert!(parse_sections(&broken, "roadmap").is_err());
        let planted = format!("{RECORD}\nPlanted o/r#1.\n");
        assert!(parse_sections(&planted, "roadmap").is_err());
        let milestone_record = "<!-- taskalisk:view v1 container=o/r#10 kind=milestone renderer=1 profile=taskalisk/cross-repository-pull-requests/1 digest=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa text=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb -->";
        let milestone = format!(
            "{milestone_record}\n## Milestone view\n\n| Members | Open |\n| ---: | ---: |\n| 1 | 1 |\n\n**Open estimate:** 1 h; no open member is without one\n\n### Board\n\n| Column | Issue | Title | Estimate |\n| --- | --- | --- | ---: |\n| Ready | o/r#11 | Issue 11 | 1 h |\n\n### Dependency graph\n\nThe milestone has no members.\n\n---\n\n<sub>Generated by Taskalisk renderer 1 under `taskalisk/cross-repository-pull-requests/1` from one compile; view digest `aaaaaaaaaaaaaaaa`. It describes the observation it was rendered from, and a failed refresh leaves the previous view in place. [Workflow status](https://github.com/o/r/actions).</sub>\n"
        );
        parse_sections(&milestone, "milestone").expect("generated milestone sections");
        let omitted = format!(
            "{milestone_record}\n## Milestone view\n\n_Omitted to stay within the comment budget: graph._\n\n| Members | Open |\n| ---: | ---: |\n| 1 | 1 |\n\n**Open estimate:** 1 h; no open member is without one\n\n### Board\n\nThe milestone has no members.\n\n---\n\n<sub>Generated by Taskalisk renderer 1 under `taskalisk/cross-repository-pull-requests/1` from one compile; view digest `aaaaaaaaaaaaaaaa`. It describes the observation it was rendered from, and a failed refresh leaves the previous view in place. [Workflow status](https://github.com/o/r/actions).</sub>\n"
        );
        parse_sections(&omitted, "milestone").expect("degraded milestone sections");
    }
}
