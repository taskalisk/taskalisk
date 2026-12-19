//! Read-only diagnostics from GitHub or a recorded observation bundle.
//!
//! The report groups findings by issue and uses the same evaluator for both
//! sources. Live diagnostics resolve the home repository with `gh`, unless
//! the caller supplies `--repo`. Any failed live read ends with status 2.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::num::NonZeroU32;
use std::path::Path;

use issue_dag_core::{
    BodyWarning, Bundle, Cause, Detail, Discovered, Finding, FormatVersion, Graph, IssueRef,
    LABELS, Outcome, PlanDetail, PlanningProfile, Repo, Severity, code, plan_warnings,
    plan_with_profile, shape_warnings, trust_findings,
};
use issue_dag_gh::{GhForge, repository_of};
use serde_json::{Value, json};

use crate::cli::{self, SECRETS, TOOL, VERSION};
use crate::parley::{self, Run, Start, StartupFailure, schemas};
use crate::{human, not_found, replay};

mod estimates;
mod issue_transfers;
mod relationships;
mod repository_moves;

/// How many receipts of this tool to keep, as `plan` keeps them.
const RETENTION: usize = 50;

const INTENT: &str = "Report findings grouped by issue from live GitHub or a recorded observation bundle (read-only). Use --require-size-below HOURS to warn on open tasks with missing estimates or estimates at or above a positive whole-hour limit. Use --strict to exit 1 on any warning. Use --issue-transfers to preview reference repairs from observed issue transfers. Use --profile for a published live planning profile or --relationships for live native-link drift. Use --repository-moves with --repo to capture or compare repository identities and an optional --bundle for issue locations.";
const GITHUB_INPUT: &str = "github:issues";
const RELATIONSHIPS_INPUT: &str = "github:relationships";

/// The message schemas `doctor --help` describes.
const DESCRIBED: [(&str, &str); 11] = [
    (
        "taskalisk.doctor",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.doctor.schema.json"),
    ),
    (
        "taskalisk.doctor.issue",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.doctor.issue.schema.json"),
    ),
    (
        "taskalisk.doctor.issue",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.doctor.issue.v1.1.0.schema.json"),
    ),
    (
        "taskalisk.doctor.issue",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.doctor.issue.v1.2.0.schema.json"),
    ),
    (
        "taskalisk.doctor.issue",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.doctor.issue.v1.3.0.schema.json"),
    ),
    (
        "taskalisk.doctor.issue",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.doctor.issue.v1.4.0.schema.json"),
    ),
    (
        "taskalisk.doctor.issue",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.doctor.issue.v1.5.0.schema.json"),
    ),
    (
        issue_transfers::RESULT.0,
        include_str!(
            "../../../skills/taskalisk/schemas/taskalisk.doctor.issue_transfers.schema.json"
        ),
    ),
    (
        repository_moves::RESULT.0,
        include_str!("../../../skills/taskalisk/schemas/taskalisk.doctor.repositories.schema.json"),
    ),
    (
        "parley.error",
        include_str!("../schemas/parley.error.schema.json"),
    ),
    (
        "parley.startup.failed",
        include_str!("../schemas/parley.startup.failed.schema.json"),
    ),
];

/// The schema of the summary line.
const SUMMARY: (&str, &str) = ("taskalisk.doctor", "1.0.0");
/// The schema of a subject's line.
const ISSUE: (&str, &str) = ("taskalisk.doctor.issue", "1.0.0");
const AUDITED_ISSUE: (&str, &str) = ("taskalisk.doctor.issue", "1.1.0");
const DEFERRAL_ISSUE: (&str, &str) = ("taskalisk.doctor.issue", "1.2.0");
const RESOURCE_KEY_ISSUE: (&str, &str) = ("taskalisk.doctor.issue", "1.3.0");
/// The first version that lists `taskalisk.outcome-empty` (#227).
const OUTCOME_EMPTY_ISSUE: (&str, &str) = ("taskalisk.doctor.issue", "1.4.0");
const ESTIMATE_ISSUE: (&str, &str) = ("taskalisk.doctor.issue", "1.5.0");

/// The doctor's arguments, checked.
#[derive(Debug, Default)]
struct Arguments {
    bundle: Option<String>,
    repo: Option<Repo>,
    profile: Option<PlanningProfile>,
    require_size_below: Option<NonZeroU32>,
    roots: Vec<String>,
    repository_baseline: Option<String>,
    trusted_repositories: BTreeSet<Repo>,
    strict: bool,
    mode: DiagnosticMode,
    human: bool,
    help: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DiagnosticMode {
    #[default]
    Standard,
    IssueTransfers,
    Relationships,
    RepositoryMoves,
}

fn usage(problem: impl Into<String>) -> StartupFailure {
    StartupFailure {
        code: "startup.arguments_invalid",
        problem: problem.into(),
        remedy: "fix the arguments; see taskalisk doctor --help".to_owned(),
    }
}

fn diagnostic_mode(flag: &str) -> Option<DiagnosticMode> {
    match flag {
        "--relationships" => Some(DiagnosticMode::Relationships),
        "--repository-moves" => Some(DiagnosticMode::RepositoryMoves),
        "--issue-transfers" => Some(DiagnosticMode::IssueTransfers),
        _ => None,
    }
}

fn takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "--bundle"
            | "--repo"
            | "--root"
            | "--profile"
            | estimates::FLAG
            | "--trust-repo"
            | repository_moves::BASELINE_FLAG
    )
}

fn parse(args: &[String]) -> Result<Arguments, StartupFailure> {
    let mut parsed = Arguments::default();
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        let (flag, inline) = match args[i].split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            _ => (args[i].as_str(), None),
        };
        i += 1;
        if takes_value(flag) {
            let value = if let Some(value) = inline {
                value.to_owned()
            } else {
                let value = args
                    .get(i)
                    .filter(|v| flag == estimates::FLAG || !v.starts_with('-') || v.len() == 1)
                    .ok_or_else(|| usage(format!("{flag} expects a value")))?;
                i += 1;
                value.clone()
            };
            match flag {
                estimates::FLAG if parsed.require_size_below.is_none() => {
                    parsed.require_size_below = Some(value.parse().map_err(|_| {
                        usage(format!(
                            "{flag} expects a positive whole number of hours up to {}",
                            u32::MAX
                        ))
                    })?);
                }
                "--bundle" if parsed.bundle.is_none() => parsed.bundle = Some(value),
                "--repo" if parsed.repo.is_none() => {
                    parsed.repo = Some(
                        Repo::parse(&value).ok_or_else(|| usage("--repo expects owner/name"))?,
                    );
                }
                "--profile" if parsed.profile.is_none() => {
                    parsed.profile = Some(
                        PlanningProfile::named(&value)
                            .filter(|profile| {
                                matches!(
                                    profile,
                                    PlanningProfile::V2 | PlanningProfile::V3 | PlanningProfile::V4
                                )
                            })
                            .ok_or_else(|| usage(format!("unsupported doctor profile {value}")))?,
                    );
                }
                repository_moves::BASELINE_FLAG if parsed.repository_baseline.is_none() => {
                    parsed.repository_baseline = Some(value);
                }
                "--trust-repo" => {
                    let repo = Repo::parse(&value)
                        .ok_or_else(|| usage("--trust-repo expects owner/name"))?;
                    parsed.trusted_repositories.insert(repo);
                }
                "--root" => {
                    let root = IssueRef::parse(&value)
                        .ok_or_else(|| usage("--root expects owner/repo#N"))?;
                    parsed.roots.push(root.to_string());
                }
                _ => return Err(usage(format!("give one {flag}"))),
            }
            continue;
        }
        if let Some(mode) = diagnostic_mode(flag) {
            if inline.is_some() {
                return Err(usage(format!("{flag} takes no value")));
            }
            if parsed.mode != DiagnosticMode::Standard && parsed.mode != mode {
                return Err(usage(
                    "--relationships, --issue-transfers and --repository-moves are separate diagnostics",
                ));
            }
            parsed.mode = mode;
            continue;
        }
        let switch = match flag {
            "--strict" => &mut parsed.strict,
            "--json" => &mut json,
            "--human" | "--humanize" => &mut parsed.human,
            "--help" | "-h" => &mut parsed.help,
            other if other.starts_with('-') => {
                return Err(usage(format!(
                    "unrecognized argument {other}. Doctor takes --bundle FILE, --repo OWNER/NAME, --root OWNER/REPO#N, --profile PROFILE, --require-size-below HOURS, --relationships, --issue-transfers, --repository-moves, --repository-baseline FILE, --trust-repo OWNER/NAME, --strict, --json, --human and --help, each spelled in full"
                )));
            }
            other => return Err(usage(format!("unrecognized argument {other}"))),
        };
        if inline.is_some() {
            return Err(usage(format!("{flag} takes no value")));
        }
        *switch = true;
    }
    validate_options(&parsed, json)?;
    Ok(parsed)
}

fn validate_options(parsed: &Arguments, json: bool) -> Result<(), StartupFailure> {
    if json && parsed.human {
        return Err(usage(
            "--json and --human contradict each other: JSON lines are the default, --human prints prose",
        ));
    }
    if parsed.bundle.is_some()
        && parsed.mode != DiagnosticMode::RepositoryMoves
        && (parsed.repo.is_some()
            || !parsed.roots.is_empty()
            || parsed.mode == DiagnosticMode::Relationships)
    {
        return Err(usage(
            "--repo, --root and --relationships select live GitHub observations and cannot be combined with --bundle",
        ));
    }
    if parsed.mode == DiagnosticMode::RepositoryMoves {
        if (!parsed.help && parsed.repo.is_none())
            || parsed.strict
            || parsed.require_size_below.is_some()
            || !parsed.roots.is_empty()
            || parsed.profile.is_some()
        {
            return Err(usage(
                "--repository-moves requires --repo OWNER/NAME. It reads issue locations from an optional --bundle and cannot use --root, --profile, --require-size-below or --strict",
            ));
        }
    } else if parsed.repository_baseline.is_some() || !parsed.trusted_repositories.is_empty() {
        return Err(usage(
            "--repository-baseline and --trust-repo belong to --repository-moves",
        ));
    }
    if parsed.bundle.is_some() && parsed.profile.is_some() {
        return Err(usage("--bundle uses the recorded planning profile"));
    }
    Ok(())
}

/// Runs `doctor` with the arguments after the command and returns the exit
/// status.
pub fn main(
    args: &[String],
    cwd: &Path,
    secrets: &[String],
    secret_names: Vec<String>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let human_asked = args.iter().any(|a| a == "--human" || a == "--humanize");
    let arguments = match parse(args) {
        Ok(arguments) => arguments,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, human_asked, secrets, stderr);
        }
    };
    let file = arguments.bundle.as_ref().map(|f| cwd.join(f));
    let shown = file.as_ref().map(|f| cli::relative(f, cwd));
    let (resolved, inputs, effects) = command_inputs(&arguments, cwd, shown.as_deref());
    let start = Start {
        tool: TOOL,
        v: VERSION,
        command: "doctor",
        cwd,
        argv: [TOOL, "doctor"]
            .into_iter()
            .map(str::to_owned)
            .chain(args.iter().cloned())
            .collect(),
        resolved,
        inputs,
        effects,
        secrets: secrets.to_vec(),
        secret_names,
        human: arguments.human.then_some(prose as parley::Human),
        retention: RETENTION,
    };
    let mut run = match Run::start_with_input(
        start,
        stdout,
        stderr,
        file.as_deref()
            .filter(|_| !arguments.help && arguments.mode != DiagnosticMode::RepositoryMoves),
    ) {
        Ok(run) => run,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, human_asked, secrets, stderr);
        }
    };
    if arguments.help {
        help(&mut run);
        return run.end();
    }
    let status = match (arguments.mode, arguments.repo.as_ref(), file.as_deref()) {
        (DiagnosticMode::RepositoryMoves, Some(home), bundle) => {
            let baseline = arguments
                .repository_baseline
                .as_ref()
                .map(|path| cwd.join(path));
            repository_moves::diagnose(
                &mut run,
                home,
                &arguments.trusted_repositories,
                cwd,
                bundle,
                baseline.as_deref(),
            )
        }
        (_, _, Some(file)) => diagnose(&mut run, file, &arguments),
        (_, _, None) => diagnose_live(&mut run, cwd, &arguments),
    };
    run.end_with(status)
}

fn command_inputs(
    arguments: &Arguments,
    cwd: &Path,
    shown: Option<&str>,
) -> (Value, Vec<Value>, Value) {
    if arguments.mode == DiagnosticMode::RepositoryMoves && !arguments.help {
        return repository_move_inputs(arguments, cwd, shown);
    }
    let (mut resolved, mut inputs) = match (shown, arguments.help) {
        (Some(shown), false) => (
            json!({
                "command": "doctor",
                "question": {"bundle": shown},
                "options": {"strict": arguments.strict},
            }),
            vec![json!({"path": shown, "role": "observations"})],
        ),
        (None, false) => (
            json!({"command": "doctor", "question": {
                "source": GITHUB_INPUT,
                "repository": arguments.repo.as_ref().map(ToString::to_string),
                "roots": arguments.roots,
            }, "options": {"strict": arguments.strict}}),
            vec![json!({"path": GITHUB_INPUT, "role": "observations"})],
        ),
        (_, true) => (
            json!({"discovery": "help", "command": "doctor"}),
            Vec::new(),
        ),
    };
    if arguments.mode == DiagnosticMode::IssueTransfers && !arguments.help {
        resolved["options"]["issue_transfers"] = json!(true);
    }
    if arguments.mode == DiagnosticMode::Relationships && !arguments.help {
        resolved["options"]["relationships"] = json!(true);
        inputs.push(json!({"path": RELATIONSHIPS_INPUT, "role": "observations"}));
    }
    let effects = effects(
        shown,
        !arguments.help && shown.is_none(),
        arguments.repo.is_none(),
        arguments.mode == DiagnosticMode::Relationships && !arguments.help,
        &[],
    );
    if let Some(profile) = arguments.profile.filter(|_| !arguments.help) {
        resolved["options"]["planning_profile"] = json!(profile.id());
    }
    if let Some(limit) = arguments.require_size_below.filter(|_| !arguments.help) {
        resolved["options"]["require_size_below"] = json!(limit);
    }
    (resolved, inputs, effects)
}

fn repository_move_inputs(
    arguments: &Arguments,
    cwd: &Path,
    bundle: Option<&str>,
) -> (Value, Vec<Value>, Value) {
    let baseline = arguments
        .repository_baseline
        .as_ref()
        .map(|path| cli::relative(&cwd.join(path), cwd));
    let mut inputs = vec![json!({"path": repository_moves::INPUT, "role": "observations"})];
    let mut reads = vec![repository_moves::INPUT];
    for (path, role) in [
        (bundle, "captured issue observations"),
        (baseline.as_deref(), "repository identity baseline"),
    ] {
        if let Some(path) = path {
            inputs.push(json!({"path": path, "role": role}));
            reads.push(path);
        }
    }
    let resolved = json!({"command": "doctor", "question": {
        "source": repository_moves::INPUT,
        "repository": arguments.repo.as_ref().map(ToString::to_string),
        "bundle": bundle,
    }, "options": {
        "repository_moves": true,
        "trusted_repositories": arguments.trusted_repositories.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "repository_baseline": baseline,
    }});
    (
        resolved,
        inputs,
        json!({"reads": reads, "writes": [], "network": true, "idempotent": true}),
    )
}

/// Doctor reports observations and writes only its local receipt.
fn effects(
    bundle: Option<&str>,
    live: bool,
    implicit_repository: bool,
    relationships: bool,
    additional_reads: &[&str],
) -> Value {
    let mut reads = Vec::new();
    if live {
        if implicit_repository {
            reads.push("github:repository (when --repo is omitted)");
        }
        reads.extend(cli::GITHUB_FINDING_READS);
        reads.push("github:issue owner and repository lookups (when a reference cannot be found)");
    }
    if relationships {
        reads.push("github:blocked-by relationships and sub-issues (with --relationships)");
    }
    reads.extend(bundle);
    reads.extend_from_slice(additional_reads);
    json!({"reads": reads, "writes": [], "network": live, "idempotent": true})
}

/// `doctor --help`: the command and the schemas of its results and errors.
fn help(run: &mut Run<'_>) {
    describe(run, &DESCRIBED);
}

/// The doctor's part of `taskalisk --help`, which names no command: the
/// command and the schemas of its results. The errors' schemas are
/// `plan`'s too, and that help has described them.
pub fn list(run: &mut Run<'_>) {
    describe(run, &DESCRIBED[..8]);
}

/// The command, then each of `described`.
fn describe(run: &mut Run<'_>, described: &[(&str, &str)]) {
    let emits: Vec<Value> = described
        .iter()
        .map(|(id, text)| json!({"id": id, "version": cli::schema_version(text)}))
        .collect();
    let mut effects = effects(
        Some("<bundle> (with --bundle)"),
        true,
        true,
        true,
        &[
            "github:repository identities (with --repository-moves)",
            "<file> (with --repository-baseline)",
        ],
    );
    effects["bookkeeping"] = run.bookkeeping();
    run.describe(
        json!({"event": "command", "name": "doctor", "intent": INTENT, "effects": effects,
               "secrets": SECRETS, "emits": emits}),
        schemas::COMMAND,
    );
    for (id, text) in described {
        let schema: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        run.describe(
            json!({"event": "schema", "id": id, "version": cli::schema_version(text), "schema": schema}),
            schemas::SCHEMA,
        );
    }
}

/// Reads and plans the bundle at `file`, writes its findings, and returns
/// the status the run asks to end with: 1 when it is not ok, else 0. A
/// reported error ends the run with 2 whatever this returns.
fn diagnose(run: &mut Run<'_>, file: &Path, arguments: &Arguments) -> u8 {
    let Some(text) = replay::read(run, "--bundle", "bundle", file) else {
        return 0;
    };
    let Some((bundle, outcome, profile)) = replay::planned(run, "--bundle", &text) else {
        return 0;
    };
    diagnose_outcome(run, &bundle, &outcome, profile, arguments, None)
}

fn live_home(run: &mut Run<'_>, cwd: &Path, arguments: &Arguments) -> Option<Repo> {
    if let Some(home) = &arguments.repo {
        return Some(home.clone());
    }
    match repository_of("gh", &[], cwd) {
        Ok(home) => Some(home),
        Err(error) => {
            cli::Failure::gh(&error).report(run);
            None
        }
    }
}

fn diagnose_live(run: &mut Run<'_>, cwd: &Path, arguments: &Arguments) -> u8 {
    let Some(home) = live_home(run, cwd, arguments) else {
        return 2;
    };
    let Some(mut parameters) =
        cli::live_parameters(run, &cli::Arguments::default(), home.clone(), cwd)
    else {
        return 2;
    };
    parameters.roots.clone_from(&arguments.roots);
    let forge = GhForge::new(home).current_dir(cwd);
    let profile = arguments.profile.unwrap_or_default();
    let outcome = plan_with_profile(&parameters, &forge, profile);
    let failures = forge.failures();
    if !failures.is_empty() {
        if let Ok(Outcome::Incomplete {
            unavailable,
            cause: Some(cause),
        }) = &outcome
        {
            cli::not_found(run, unavailable, cause, "gh");
        }
        for failure in &failures {
            cli::Failure::gh(failure).report(run);
        }
        return 2;
    }
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(missing) => {
            run.error(
                "plan.observation_missing",
                &format!("the planner read a slot the forge did not record: {missing}"),
                Some("report this defect with the receipt"),
                Some(false),
                None,
            );
            return 2;
        }
    };
    if let Outcome::Rejected(rejection) = &outcome {
        cli::reject_with_scope_remedy(
            run,
            rejection,
            "choose roots owned by the selected repository owner, or run doctor separately with --repo OWNER/NAME for the other repository",
        );
        return 2;
    }
    if let Outcome::Incomplete { unavailable, cause } = &outcome {
        if let Some(cause) = cause {
            cli::not_found(run, unavailable, cause, "gh");
        } else {
            run.error(
                "gh.response_invalid",
                &cli::one_sentence(unavailable),
                Some("check the GitHub response; nothing was diagnosed from a partial read"),
                Some(false),
                None,
            );
        }
        return 2;
    }
    let bundle = Bundle {
        parameters,
        observations: forge.observations(),
    };
    if !record_observation_digest(run, &bundle, profile) {
        return 2;
    }
    let audit = if arguments.mode == DiagnosticMode::Relationships {
        let discovered = match &outcome {
            Outcome::Planned { graph, .. } => graph.discovered(),
            Outcome::Invalid { discovered, .. } => discovered.clone(),
            _ => unreachable!("live incomplete and rejected outcomes already returned"),
        };
        match relationships::inspect(&forge, &bundle, &discovered, profile.latest_format()) {
            Ok(audit) => {
                run.input_at(1, &json!(audit.observations).to_string());
                Some(audit.entries)
            }
            Err(error) => {
                cli::Failure::gh(&error).report(run);
                return 2;
            }
        }
    } else {
        None
    };
    diagnose_outcome(run, &bundle, &outcome, profile, arguments, audit)
}

fn record_observation_digest(run: &mut Run<'_>, bundle: &Bundle, profile: PlanningProfile) -> bool {
    let Ok(mut input) = issue_dag_bundle::envelope_for_profile(bundle, profile) else {
        run.error(
            "bundle.invalid",
            "the live planning profile has no observation envelope",
            Some("report this defect with the receipt"),
            Some(false),
            None,
        );
        return false;
    };
    crate::replay::attach_published_scope(&mut input);
    run.input_at(0, &input.to_string());
    true
}

fn diagnose_outcome(
    run: &mut Run<'_>,
    bundle: &Bundle,
    outcome: &Outcome,
    profile: PlanningProfile,
    arguments: &Arguments,
    relationship_findings: Option<Vec<(Option<String>, Entry)>>,
) -> u8 {
    let latest = profile.latest_format();
    let strict = arguments.strict;
    let (name, mut found, graph) = match outcome {
        Outcome::Rejected(rejection) => {
            cli::reject(run, rejection);
            return 0;
        }
        Outcome::Incomplete {
            unavailable,
            cause: None,
        } => {
            replay::unavailable(run, unavailable);
            return 0;
        }
        Outcome::Incomplete {
            unavailable,
            cause: Some(cause),
        } => ("incomplete", vec![cause_entry(unavailable, cause)], None),
        Outcome::Planned { findings, graph } => (
            "planned",
            entries(bundle, findings, Some(graph), &graph.discovered(), latest),
            Some(graph),
        ),
        Outcome::Invalid {
            findings,
            graph,
            discovered,
            ..
        } => (
            "invalid",
            entries(bundle, findings, graph.as_ref(), discovered, latest),
            graph.as_ref(),
        ),
    };
    let issue_schema = relationship_findings.map_or(ISSUE, |extra| {
        found.extend(extra);
        AUDITED_ISSUE
    });
    let groups = grouped(found, graph.zip(arguments.require_size_below));
    let count = |severity: Severity| -> usize {
        groups
            .values()
            .flatten()
            .filter(|e| e.severity == severity)
            .count()
    };
    let (errors, warnings) = (count(Severity::Error), count(Severity::Warning));
    let ok = errors == 0 && !(strict && warnings > 0);
    run.result(json!({
        "event": "doctor",
        "home": bundle.parameters.home.to_string(),
        "outcome": name,
        "errors": errors,
        "warnings": warnings,
        "strict": strict,
        "ok": ok,
        "_schema": parley::schema_ref(SUMMARY),
    }));
    for (key, group) in &groups {
        let schema = if group
            .iter()
            .any(|entry| entry.code == issue_dag_core::ESTIMATE_TOO_LARGE)
        {
            ESTIMATE_ISSUE
        } else if group
            .iter()
            .any(|entry| entry.code == BodyWarning::OutcomeEmpty.code())
        {
            OUTCOME_EMPTY_ISSUE
        } else if group.iter().any(|entry| entry.code == "format.L5") {
            RESOURCE_KEY_ISSUE
        } else if group.iter().any(|entry| entry.code == "format.V13") {
            DEFERRAL_ISSUE
        } else {
            issue_schema
        };
        let count = |severity: Severity| group.iter().filter(|e| e.severity == severity).count();
        run.result(json!({
            "event": "doctor.issue",
            "subject": key.subject,
            "errors": count(Severity::Error),
            "warnings": count(Severity::Warning),
            "findings": group.iter().map(Entry::to_json).collect::<Vec<_>>(),
            "_schema": parley::schema_ref(schema),
        }));
    }
    if arguments.mode == DiagnosticMode::IssueTransfers
        && let Some(report) = issue_transfers::preview(bundle, outcome, profile)
    {
        run.result(report);
    }
    run.step(
        &format!("diagnosed the observations: {errors} error(s), {warnings} warning(s)"),
        "doctor prints findings from the observations and any requested relationship comparison. An error finding, or a warning under --strict, ends the run with status 1",
        Some(json!({"outcome": name, "strict": strict, "ok": ok})),
    );
    u8::from(!ok)
}

/// One finding as a doctor line carries it.
#[derive(Debug)]
struct Entry {
    code: &'static str,
    severity: Severity,
    family: &'static str,
    concerns: Option<String>,
    message: String,
    detail: Option<Value>,
}

impl Entry {
    fn to_json(&self) -> Value {
        let mut line = json!({
            "code": self.code,
            "severity": self.severity.as_str(),
            "family": self.family,
            "message": self.message,
        });
        if let Some(concerns) = &self.concerns {
            line["concerns"] = json!(concerns);
        }
        if let Some(detail) = &self.detail {
            line["detail"] = detail.clone();
        }
        line
    }

    /// The order within a subject: the code, then the reference concerned,
    /// then the detail.
    fn order(&self) -> (&'static str, Option<&String>, String) {
        (
            self.code,
            self.concerns.as_ref(),
            self.detail
                .as_ref()
                .map_or_else(String::new, Value::to_string),
        )
    }
}

/// A subject's place in the output: issues and pull requests by their
/// repository, then their number; the plan as a whole last.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    plan: bool,
    repository: String,
    number: u64,
    subject: Option<String>,
}

impl Key {
    fn of(subject: Option<String>) -> Self {
        let (repository, number) = subject
            .as_deref()
            .and_then(|s| s.rsplit_once('#'))
            .map_or((String::new(), 0), |(repository, number)| {
                (repository.to_owned(), number.parse().unwrap_or(0))
            });
        Self {
            plan: subject.is_none(),
            repository,
            number,
            subject,
        }
    }
}

/// The findings by subject, each group in [`Entry::order`].
fn grouped(
    found: Vec<(Option<String>, Entry)>,
    sizing: Option<(&Graph, NonZeroU32)>,
) -> BTreeMap<Key, Vec<Entry>> {
    let mut groups: BTreeMap<Key, Vec<Entry>> = BTreeMap::new();
    for (subject, entry) in found {
        groups.entry(Key::of(subject)).or_default().push(entry);
    }
    if let Some((graph, limit)) = sizing {
        estimates::apply(graph, limit, &mut groups);
    }
    for group in groups.values_mut() {
        group.sort_by(|a, b| a.order().cmp(&b.order()));
    }
    groups
}

/// A finding with a subject, of `family`.
fn finding(
    finding: &Finding,
    family: &'static str,
    detail: Option<Value>,
) -> (Option<String>, Entry) {
    (
        Some(finding.subject.to_string()),
        Entry {
            code: finding.code().as_str(),
            severity: finding.severity(),
            family,
            concerns: finding.concerns.as_ref().map(ToString::to_string),
            message: if finding.code().as_str() == "profile.D3" {
                crate::published_scope::out_of_scope_finding(
                    finding.message,
                    finding.concerns.as_ref(),
                    false,
                )
            } else {
                finding.message.to_owned()
            },
            detail,
        },
    )
}

/// Whether a code is a document's: a label's code, X1 included.
fn is_document_code(text: &str) -> bool {
    LABELS.iter().any(|label| code(*label) == text)
}

/// Every finding of a run that planned, or that is invalid: its own
/// findings, the body warnings of each open issue it admitted, the shape
/// and plan warnings of its graph, and its trust warnings.
fn entries(
    bundle: &Bundle,
    findings: &std::collections::BTreeSet<Finding>,
    graph: Option<&Graph>,
    discovered: &Discovered,
    latest: FormatVersion,
) -> Vec<(Option<String>, Entry)> {
    let mut out: Vec<(Option<String>, Entry)> = findings
        .iter()
        .map(|f| {
            let family = if is_document_code(f.code().as_str()) {
                "document"
            } else {
                "profile"
            };
            finding(f, family, None)
        })
        .collect();
    out.extend(bodies(bundle, discovered, latest));
    if let Some(graph) = graph {
        for shape in shape_warnings(graph) {
            let detail = match &shape.detail {
                Some(Detail::ImpliedVia(via)) => Some(json!({"implied_via": via.to_string()})),
                _ => None,
            };
            out.push(finding(&shape.finding, "shape", detail));
        }
        for warning in plan_warnings(graph) {
            let detail = match warning.detail {
                PlanDetail::Density {
                    reduced_edges,
                    open_nodes,
                    density,
                    band,
                } => Some(json!({
                    "reduced_edges": reduced_edges,
                    "open_nodes": open_nodes,
                    "density": density,
                    "band": [band.0, band.1],
                })),
                _ => None,
            };
            out.push((
                None,
                Entry {
                    code: warning.code().as_str(),
                    severity: warning.severity(),
                    family: "plan",
                    concerns: None,
                    message: warning.message.to_owned(),
                    detail,
                },
            ));
        }
    }
    for trust in trust_findings(discovered) {
        out.push((
            Some(trust.subject.to_string()),
            Entry {
                code: trust.code().as_str(),
                severity: trust.severity(),
                family: "trust",
                concerns: None,
                message: trust.message.to_owned(),
                detail: Some(json!({"login": trust.login, "rule": trust.rule})),
            },
        ));
    }
    out
}

/// The body warnings of each open issue the run visited and admitted, at
/// its address. An untrusted issue's body is never judged, even when it
/// was read; nor is a closed issue's, a pull request's, or the body
/// recorded under a transferred reference (D5), where the planner stops
/// before it admits anyone: that slot's address is not its reference.
fn bodies(
    bundle: &Bundle,
    discovered: &Discovered,
    latest: FormatVersion,
) -> Vec<(Option<String>, Entry)> {
    crate::task_body::findings(
        &bundle.observations,
        &discovered.visit_order,
        &discovered.untrusted_issue_reasons,
        None,
        latest,
    )
    .iter()
    .map(|warning| finding(warning, "body", None))
    .collect()
}

/// The cause of an incomplete run as a finding: its catalogued code, about
/// the reference whose slot records it.
///
/// The outcome carries that reference (flyingrobots/taskalisk#51): a slot
/// the run read, and the least such reference when several slots it read
/// record the same reason and cause. Bundle rule OB16 orders reasons, then
/// causes; the least reference is this tool's own tie-break. It is never
/// read out of the bundle's other slots, which the run may not have
/// visited.
fn cause_entry(unavailable: &str, cause: &Cause) -> (Option<String>, Entry) {
    let subject = Some(cause.reference.to_string());
    let cause = cause.not_found;
    let message = not_found::finding_message(cause);
    let code = cause.code();
    (
        subject,
        Entry {
            code: code.as_str(),
            severity: code.severity(),
            family: "cause",
            concerns: None,
            message: message.to_owned(),
            detail: Some(json!({
                "rule": cause.label(),
                "not_found": cause.as_str(),
                "unavailable": unavailable,
            })),
        },
    )
}

/// A doctor line as prose for `--human`; every other line as `plan`
/// prints it. GitHub text is escaped ([`human::hs`]).
fn prose(line: &Value) -> Option<String> {
    match line["event"].as_str()? {
        "doctor" => {
            let mut out = format!(
                "{}: {}, {} error(s), {} warning(s)",
                human::hs(&line["home"]),
                human::hs(&line["outcome"]),
                line["errors"],
                line["warnings"]
            );
            if line["strict"] == Value::Bool(true) {
                out.push_str(" (--strict: a warning counts as an error)");
            }
            if line["ok"] != Value::Bool(true) {
                out.push_str("\nNOT OK");
            }
            Some(out)
        }
        "doctor.repositories" => Some(repository_moves::prose(line)),
        "doctor.issue_transfers" => Some(issue_transfers::prose(line)),
        "doctor.issue" => {
            let mut out = vec![
                String::new(),
                line["subject"]
                    .as_str()
                    .map_or_else(|| "the plan".to_owned(), |s| human::hs(&json!(s))),
            ];
            for f in line["findings"].as_array().into_iter().flatten() {
                let concerns = f
                    .get("concerns")
                    .map_or_else(String::new, |c| format!(" (concerns {})", human::hs(c)));
                let detail = f["detail"]
                    .as_object()
                    .map(|d| {
                        d.iter()
                            .map(|(k, v)| format!("{}={}", human::hs(&json!(k)), human::hs(v)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .filter(|d| !d.is_empty())
                    .map_or_else(String::new, |d| format!(" [{d}]"));
                out.push(format!(
                    "  {} {}{concerns}: {}{detail}",
                    human::hs(&f["severity"]),
                    human::hs(&f["code"]),
                    human::hs(&f["message"])
                ));
            }
            Some(out.join("\n"))
        }
        _ => human::render(line),
    }
}

#[cfg(test)]
mod tests {
    use super::{DESCRIBED, PlanningProfile, RESOURCE_KEY_ISSUE, parse, prose};
    use issue_dag_core::{CODES, Severity};
    use serde_json::{Value, json};

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// The finding codes a doctor line may carry are the catalogue's, in
    /// its order: a new family's codes cannot be printed until the schema
    /// lists them.
    #[test]
    fn the_schema_lists_the_catalogue_codes_in_order() {
        let (_, text) = DESCRIBED
            .iter()
            .rfind(|(id, _)| *id == RESOURCE_KEY_ISSUE.0)
            .expect("the current issue schema");
        let schema: Value = serde_json::from_str(text).expect("JSON");
        let listed: Vec<&str> =
            schema["properties"]["findings"]["items"]["properties"]["code"]["enum"]
                .as_array()
                .expect("an enum")
                .iter()
                .filter_map(Value::as_str)
                .collect();
        let catalogue: Vec<&str> = CODES.iter().map(|(code, _)| *code).collect();
        assert_eq!(listed, catalogue);
        let severities: Vec<&str> =
            schema["properties"]["findings"]["items"]["properties"]["severity"]["enum"]
                .as_array()
                .expect("an enum")
                .iter()
                .filter_map(Value::as_str)
                .collect();
        assert_eq!(
            severities,
            [Severity::Error.as_str(), Severity::Warning.as_str()]
        );
    }

    #[test]
    fn the_arguments_are_checked() {
        let parsed = parse(&strings(&["--bundle", "b.json", "--strict"])).expect("valid");
        assert_eq!(parsed.bundle.as_deref(), Some("b.json"));
        assert!(parsed.strict && !parsed.human);
        assert!(parse(&strings(&["--bundle=b.json", "--json"])).is_ok());
        assert!(parse(&strings(&["--help"])).is_ok_and(|p| p.help));
        let mixed = parse(&strings(&["--profile=issue-dag-planning/4"])).expect("valid");
        assert_eq!(
            mixed.profile.map(PlanningProfile::id),
            Some("issue-dag-planning/4")
        );
        assert!(
            parse(&strings(&[
                "--bundle",
                "b.json",
                "--profile=issue-dag-planning/4"
            ]))
            .is_err()
        );
        assert!(
            parse(&strings(&[
                "--profile=issue-dag-planning/4",
                "--profile=issue-dag-planning/2"
            ]))
            .is_err()
        );
        let live = parse(&[]).expect("the default is live");
        assert!(live.bundle.is_none() && live.repo.is_none() && live.roots.is_empty());
        let scoped = parse(&strings(&["--repo=O/R", "--root", "O/R#1", "--root=o/r#2"]))
            .expect("live options");
        assert_eq!(
            scoped.repo.map(|repo| repo.to_string()).as_deref(),
            Some("o/r")
        );
        assert_eq!(scoped.roots, ["o/r#1", "o/r#2"]);
        for bad in [
            &["--bundle"][..],
            &["--bundle", "--strict"],
            &["--bundle", "a", "--bundle", "b"],
            &["--bundle", "a", "--json", "--human"],
            &["--bundle", "a", "--strict=1"],
            &["--bundle", "a", "--from-bundle", "a"],
            &["--bundle", "a", "x"],
        ] {
            assert!(parse(&strings(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn prose_escapes_github_text_in_every_field() {
        let line = json!({"event": "doctor.issue", "subject": "o/r#2", "findings": [{
            "code": "taskalisk.untrusted-editor", "severity": "warning", "family": "trust",
            "message": "m", "detail": {"login": "a\u{202e}b\nc", "rule": "AD5.7"},
        }]});
        let text = prose(&line).expect("prose");
        assert_eq!(
            text,
            "\no/r#2\n  warning taskalisk.untrusted-editor: m [login=a\\u202eb\\u000ac, rule=AD5.7]"
        );
        let plan = json!({"event": "doctor.issue", "subject": null, "findings": []});
        assert_eq!(prose(&plan).as_deref(), Some("\nthe plan"));
    }
}
