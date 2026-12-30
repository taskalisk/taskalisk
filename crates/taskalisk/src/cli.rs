//! The `taskalisk` command line and its commands, `plan`, `edit` and `parked`.
//!
//! `plan` reads a live backlog through the `gh` and `git` adapters, plans
//! it with `issue-dag-core`, and writes the rendered lines under the Parley
//! envelope with a receipt (flyingrobots/taskalisk#31). `edit` adds or removes
//! one edge, checked before its one write, and then plans (its `edit` module,
//! flyingrobots/taskalisk#1). `parked` plans as `plan` does and lists the
//! deliberately held tasks of the compile (its `parked` module,
//! flyingrobots/taskalisk#228).
//!
//! It accepts the legacy plan-mode flags where the core supports
//! them: `--repo` (a local checkout directory, or `OWNER/NAME` like
//! `doctor`), `--root`, `--sem-capacity`, `--trust`, `--trust-owner`,
//! `--trust-repo`, `--trust-codeowners`, `--from-github` (which selects
//! `plan`, as in 1.x), `--emit-roadmap` and `--emit-mermaid` (a view of the
//! plan, [`crate::views`]; `--emit-mermaid` is the status-coloured diagram
//! with its legend, flyingrobots/taskalisk#68), `edit`'s `--add-edge`,
//! `--remove-edge`, and the writer's `--human` and `--help`.
//! Other legacy flags and unsupported commands are refused before the run
//! starts (exit 3). The binary's own `doctor` command, named
//! first, is handed to its own module (flyingrobots/taskalisk#49).
//!
//! Its own flags capture and replay a plan's observations
//! (flyingrobots/taskalisk#59, its `replay` module): `--capture-bundle`
//! saves the bundle a live plan was made from; `--from-bundle FILE` and
//! `--from-record FILE` plan from a bundle or an evaluation record, as
//! `--from-github` plans from GitHub, with no `gh` or `git` read; and
//! `--offline` disables those reads, so that a run with no recorded source
//! is an error (exit 2) rather than a live read.
//!
//! Exit statuses: 0 success, 2 a reported error, 3 a usage error, 4 an
//! output or receipt sink failure.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

mod guarded;

use issue_dag_bundle::{Evaluator, unretained_for_profile};
use issue_dag_core::{
    Cause, Forge, Identity, IssueRef, IssueState, Observations, Observed, Outcome, Parameters,
    PlanningProfile, ReadScope, Rejection, Repo, Severity, TRUST_POLICY, TrustParameters,
    codeowners_persons, is_name, plan_with_profile,
};
use issue_dag_gh::{GhError, GhForge, Shown, repository_of};
use issue_dag_git::{GitError, GitRepository};
use serde_json::{Value, json};

use crate::artifacts;
use crate::parley::{self, Run, Start, StartupFailure, schemas};
use crate::render::{self, Display};
use crate::replay::{self, Source};
use crate::views::{self, View};
use crate::{aliases, edit};
use crate::{human, not_found, sha256, task_body};

/// The tool's name in every line and receipt: the Python's, because this
/// binary is the same tool under the same output contract (decision 0002).
pub const TOOL: &str = "taskalisk";
/// The binary's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Receipts of this tool kept in a receipt directory.
const RETENTION: usize = 50;
/// The declared input of a plan: the issues discovery observed.
const OBSERVATIONS_INPUT: &str = "github:issues";
/// Every token variable `gh help environment` names.
pub(crate) const SECRETS: [&str; 4] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
];
const INTENT: &str = "Compile issue-dag frontmatter into a reduced DAG, rank the open frontier and propose a conflict-free batch (read-only). --repo accepts a local checkout directory or OWNER/NAME (as doctor). Select --profile issue-dag-planning/4 to admit versions two through four, or use --explain OWNER/REPO#N to explain one issue. Use --alias-settings FILE for an operator-approved live repository move plan and --check-alias-destination ISSUE to check destination policy.";
pub(crate) const GITHUB_FINDING_READS: [&str; 3] = [
    "github:issues and their body edit history",
    "github:pull-requests",
    "github:collaborator-permissions",
];
pub(crate) const READS: [&str; 5] = [
    GITHUB_FINDING_READS[0],
    GITHUB_FINDING_READS[1],
    GITHUB_FINDING_READS[2],
    "github:CODEOWNERS (--trust-codeowners)",
    "<repo> git branches",
];
const COMMANDS: [&str; 7] = [
    "plan",
    "audit",
    "edit",
    "parked",
    "views",
    "verify",
    "inventory",
];
/// The flags only `views render` takes, each with a value.
const VIEW_VALUE_FLAGS: [&str; 1] = ["--roadmap"];
/// The flags only `audit --capabilities` takes, each with a value.
const AUDIT_VALUE_FLAGS: [&str; 3] = ["--from-inventory", "--max-pages", "--max-comparisons"];
/// The Python's flags that take a value.
const VALUE_FLAGS: [&str; 15] = [
    "--profile",
    "--alias-settings",
    "--check-alias-destination",
    "--explain",
    "--repo",
    "--milestone",
    "--root",
    "--sem-capacity",
    "--verify-dag",
    "--min-confidence",
    "--add-edge",
    "--remove-edge",
    "--trust",
    "--trust-owner",
    "--trust-repo",
];
/// This binary's own flags that take a value: the recorded sources of a
/// replay (flyingrobots/taskalisk#59). The Python has none.
const OWN_VALUE_FLAGS: [&str; 2] = ["--from-bundle", "--from-record"];
/// The flags whose values a bundle already records, refused in a replay.
const ANSWERED_BY_THE_BUNDLE: [&str; 10] = [
    "--profile",
    "--repo",
    "--root",
    "--sem-capacity",
    "--trust",
    "--trust-owner",
    "--trust-repo",
    "--trust-codeowners",
    "--from-github",
    "--capture-bundle",
];
/// The Python's flags this binary refuses: the core or the binary cannot
/// honour them yet.
const REFUSED: [&str; 7] = [
    "--milestone",
    "--verify-dag",
    "--min-confidence",
    "--compare-relationships",
    "--since-last",
    "--dry-run",
    "--schema",
];

/// The message schemas `plan --help` describes: the result lines it writes
/// and the errors it can report.
const DESCRIBED: [(&str, &str); 14] = [
    (
        "taskalisk.explanation",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.explanation.schema.json"),
    ),
    (
        "taskalisk.plan",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.plan.schema.json"),
    ),
    (
        "taskalisk.plan",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.plan.v1.2.0.schema.json"),
    ),
    (
        "taskalisk.plan",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.plan.v1.3.0.schema.json"),
    ),
    (
        "taskalisk.frontier_node",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.frontier_node.schema.json"),
    ),
    (
        "taskalisk.batch",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.batch.schema.json"),
    ),
    (
        "taskalisk.batch",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.batch.v1.1.0.schema.json"),
    ),
    (
        "taskalisk.node",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.node.schema.json"),
    ),
    (
        "taskalisk.wave",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.wave.schema.json"),
    ),
    (
        "taskalisk.edge",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.edge.schema.json"),
    ),
    (
        "taskalisk.finding",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.finding.schema.json"),
    ),
    (
        "taskalisk.rendering",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.rendering.v1.1.0.schema.json"),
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

/// The schemas of a plan's build artifacts (flyingrobots/taskalisk#234):
/// the `taskalisk.artifact` line, and the two JSON files it names, which
/// carry `_schema` as a line does.
const ARTIFACT_SCHEMAS: [(&str, &str); 3] = [
    (
        "taskalisk.artifact",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.artifact.schema.json"),
    ),
    (
        "taskalisk.dag",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.dag.schema.json"),
    ),
    (
        "taskalisk.artifact_manifest",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.artifact_manifest.schema.json"),
    ),
];

/// The writer's own flags a run was given.
#[derive(Debug, Default)]
struct WriterFlags {
    /// `--human`: prose on the streams, the receipt unchanged.
    human: bool,
    /// `--help`: describe the command and its schemas.
    help: bool,
}

/// The arguments of `plan` or `edit`, checked.
#[derive(Debug, Default)]
pub(crate) struct Arguments {
    /// `plan` or `edit`.
    command: &'static str,
    /// No command was named or inferred, which only `--help` allows: the
    /// help lists every command.
    unnamed: bool,
    /// The argument vector with the command first, as the receipt shows it.
    argv: Vec<String>,
    inferred: bool,
    writer: WriterFlags,
    /// `--repo`: a checkout directory or `OWNER/NAME`.
    pub(crate) repo: Option<String>,
    pub(crate) roots: Vec<String>,
    /// `views render` or `views publish`: each `--roadmap` given.
    pub(crate) roadmaps: Vec<String>,
    /// `views`: `render` or `publish`.
    pub(crate) views_subcommand: &'static str,
    capacities: Vec<String>,
    pub(crate) trust: Vec<String>,
    trust_owners: Vec<String>,
    trust_repos: Vec<String>,
    trust_codeowners: bool,
    /// `edit`: the edge to add or remove (`--add-edge`, `--remove-edge`).
    pub(crate) edge: Option<edit::Request>,
    /// `--from-bundle` or `--from-record`, and its file.
    replay: Option<(Source, String)>,
    alias_settings: Option<String>,
    alias_destination: Option<IssueRef>,
    pub(crate) profile: PlanningProfile,
    explain: Option<IssueRef>,
    /// `--emit-roadmap` or `--emit-mermaid`: the view written after the
    /// plan's other result lines (flyingrobots/taskalisk#68).
    emit: Option<View>,
    /// `audit --capabilities --from-inventory FILE`: replay a captured issue inventory offline.
    pub(crate) from_inventory: Option<String>,
    /// `audit --capabilities --max-pages N`: bounded live issue pagination limit.
    pub(crate) max_pages: Option<usize>,
    /// `audit --capabilities --max-comparisons N`: bounded pairwise comparison limit.
    pub(crate) max_comparisons: Option<usize>,
    /// The flags given, by name: `--capture-bundle` and `--offline` are read
    /// from here, and a replay refuses those its bundle answers.
    given: BTreeSet<String>,
}

impl Arguments {
    /// `--capture-bundle`: save the bundle a live plan was made from.
    fn capture_bundle(&self) -> bool {
        self.given.contains("--capture-bundle")
    }

    /// `--offline`: no `gh` or `git` read.
    fn offline(&self) -> bool {
        self.given.contains("--offline")
    }

    /// `views publish --reviewed`: an explicit reviewed renderer or profile change.
    pub(crate) fn reviewed(&self) -> bool {
        self.given.contains("--reviewed")
    }

    /// `audit --capabilities`: run the read-only prerequisite capability audit.
    pub(crate) fn capabilities(&self) -> bool {
        self.given.contains("--capabilities")
    }

    /// Effective pairwise comparison bound for `audit --capabilities`.
    pub(crate) fn max_comparisons_or_default(&self) -> usize {
        self.max_comparisons
            .unwrap_or(issue_dag_core::capability_audit::DEFAULT_MAX_PAIR_COMPARISONS)
    }
}

pub(crate) fn usage(problem: impl Into<String>) -> StartupFailure {
    StartupFailure {
        code: "startup.arguments_invalid",
        problem: problem.into(),
        remedy: "fix the arguments; see taskalisk plan --help".to_owned(),
    }
}

fn unsupported(what: &str) -> StartupFailure {
    StartupFailure {
        code: "startup.arguments_invalid",
        problem: format!("{what} is not supported by the Rust binary yet"),
        remedy: "run taskalisk --help to see the supported commands".to_owned(),
    }
}

/// Splits `--flag=value`.
pub(crate) fn split(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
        _ => (arg, None),
    }
}

/// The command and the rest, as 1.x selects it: a command named first, or
/// as the first positional argument, or inferred from the mode flags.
fn command(args: &[String]) -> (Option<String>, Vec<String>, bool) {
    if let Some(first) = args.first().filter(|a| COMMANDS.contains(&a.as_str())) {
        return (Some(first.clone()), args[1..].to_vec(), false);
    }
    let mut i = 0;
    while i < args.len() {
        let (flag, value) = split(&args[i]);
        if flag.starts_with('-') {
            let takes_value = VALUE_FLAGS.contains(&flag)
                || OWN_VALUE_FLAGS.contains(&flag)
                || VIEW_VALUE_FLAGS.contains(&flag)
                || AUDIT_VALUE_FLAGS.contains(&flag);
            i += if takes_value && value.is_none() { 2 } else { 1 };
            continue;
        }
        if COMMANDS.contains(&flag) {
            let mut rest = args[..i].to_vec();
            rest.extend_from_slice(&args[i + 1..]);
            return (Some(args[i].clone()), rest, false);
        }
        break;
    }
    let has = |name: &str| args.iter().any(|a| split(a).0 == name);
    let inferred = if has("--add-edge") || has("--remove-edge") {
        "edit"
    } else if has("--from-github") || OWN_VALUE_FLAGS.iter().any(|f| has(f)) {
        "plan"
    } else if has("--verify-dag") {
        "verify"
    } else if has("--help") || has("-h") {
        return (None, args.to_vec(), false);
    } else {
        "inventory"
    };
    (Some(inferred.to_owned()), args.to_vec(), true)
}

/// `views` names its subcommand, `render` or `publish`, as the first
/// positional argument of the rest, which may follow options as the
/// command itself may (`taskalisk --repo OWNER/NAME views render ...`);
/// only `--help` may stand in for it.
fn views_subcommand(rest: &mut Vec<String>) -> Result<&'static str, StartupFailure> {
    if let Some(i) = first_positional(rest) {
        let name = rest[i].as_str();
        if name == crate::views_command::SUBCOMMAND || name == crate::views_publish::SUBCOMMAND {
            let sub = if name == crate::views_publish::SUBCOMMAND {
                crate::views_publish::SUBCOMMAND
            } else {
                crate::views_command::SUBCOMMAND
            };
            rest.remove(i);
            return Ok(sub);
        }
    } else if rest.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        return Ok(crate::views_command::SUBCOMMAND);
    }
    if rest.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        return Ok(crate::views_command::SUBCOMMAND);
    }
    Err(usage(
        "views takes the subcommand render or publish: taskalisk views render --roadmap OWNER/REPO#N",
    ))
}

/// Selects `views` and records `render` or `publish`.
fn select_views(
    parsed: &mut Arguments,
    rest: &mut Vec<String>,
) -> Result<&'static str, StartupFailure> {
    parsed.views_subcommand = views_subcommand(rest)?;
    Ok(crate::views_command::COMMAND)
}

/// The index of the first argument that is neither a flag nor a flag's
/// value, read as [`command`] reads them.
fn first_positional(args: &[String]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        let (flag, value) = split(&args[i]);
        if !flag.starts_with('-') {
            return Some(i);
        }
        let takes_value = VALUE_FLAGS.contains(&flag)
            || OWN_VALUE_FLAGS.contains(&flag)
            || VIEW_VALUE_FLAGS.contains(&flag)
            || AUDIT_VALUE_FLAGS.contains(&flag);
        i += if takes_value && value.is_none() { 2 } else { 1 };
    }
    None
}

fn is_single_use_flag(flag: &str) -> bool {
    matches!(
        flag,
        "--profile"
            | "--explain"
            | "--alias-settings"
            | "--check-alias-destination"
            | "--capabilities"
            | "--from-inventory"
            | "--max-pages"
            | "--max-comparisons"
    )
}

fn parse(raw: &[String]) -> Result<Arguments, StartupFailure> {
    let (name, mut rest, inferred) = command(raw);
    let mut parsed = Arguments {
        inferred,
        unnamed: name.is_none(),
        profile: PlanningProfile::CrossRepositoryPullRequests,
        ..Arguments::default()
    };
    parsed.command = match name.as_deref() {
        Some("plan") | None => "plan",
        Some("edit") => "edit",
        Some("audit") => crate::audit::COMMAND,
        Some("parked") => crate::parked::COMMAND,
        Some("views") => select_views(&mut parsed, &mut rest)?,
        Some(other) => {
            return Err(unsupported(&format!("the {other} command")));
        }
    };
    if parsed.command == "edit" {
        parsed.profile = PlanningProfile::V2;
    }
    let subcommand = (parsed.command == crate::views_command::COMMAND)
        .then(|| parsed.views_subcommand.to_owned());
    parsed.argv = std::iter::once(parsed.command.to_owned())
        .chain(subcommand)
        .chain(rest.iter().cloned())
        .collect();
    let mut edges = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let (flag, inline) = split(&rest[i]);
        i += 1;
        match flag {
            "--human" | "--humanize" => parsed.writer.human = true,
            "--help" | "-h" => parsed.writer.help = true,
            _ => {}
        }
        if matches!(flag, "--human" | "--humanize" | "--help" | "-h") {
            if inline.is_some() {
                return Err(usage(format!("{flag} takes no value")));
            }
            continue;
        }
        if REFUSED.contains(&flag) {
            return Err(unsupported(flag));
        }
        if !parsed.given.insert(flag.to_owned()) && is_single_use_flag(flag) {
            return Err(usage(format!("give {flag} once")));
        }
        if switch(&mut parsed, flag, inline)? {
            continue;
        }
        if !VALUE_FLAGS.contains(&flag)
            && !OWN_VALUE_FLAGS.contains(&flag)
            && !VIEW_VALUE_FLAGS.contains(&flag)
            && !AUDIT_VALUE_FLAGS.contains(&flag)
        {
            return Err(usage(if flag.starts_with('-') {
                format!("unrecognized argument {flag}; every flag is spelled in full")
            } else {
                format!("unrecognized argument {flag}")
            }));
        }
        let value = if let Some(value) = inline {
            value.to_owned()
        } else {
            let value = rest
                .get(i)
                .filter(|v| !v.starts_with('-') || v.len() == 1)
                .ok_or_else(|| usage(format!("{flag} expects a value")))?;
            i += 1;
            value.clone()
        };
        value_flag(&mut parsed, &mut edges, flag, value)?;
    }
    edge_arguments(&mut parsed, &edges)?;
    if parsed.writer.help {
        return Ok(parsed);
    }
    contradictions(&parsed, &rest)?;
    if capacities(&parsed.capacities).is_none() {
        return Err(usage("--sem-capacity takes name=N with N >= 1"));
    }
    if parsed.trust_owners.iter().any(|o| !is_name(o))
        || parsed.trust_repos.iter().any(|r| Repo::parse(r).is_none())
    {
        return Err(usage(
            "--trust-owner takes an owner name; --trust-repo takes owner/repo",
        ));
    }
    if let Some(root) = parsed.roots.iter().find(|r| IssueRef::parse(r).is_none()) {
        return Err(usage(format!(
            "--root {root:?} is not a reference (use owner/repo#N; bare numbers are not allowed)"
        )));
    }
    Ok(parsed)
}

/// Record the validated value of a flag.
fn value_flag(
    parsed: &mut Arguments,
    edges: &mut Vec<(bool, String)>,
    flag: &str,
    value: String,
) -> Result<(), StartupFailure> {
    match flag {
        "--profile" => {
            parsed.profile = PlanningProfile::named(&value)
                .filter(|profile| {
                    matches!(
                        profile,
                        PlanningProfile::V2
                            | PlanningProfile::V3
                            | PlanningProfile::V4
                            | PlanningProfile::WeightedCriticalPath
                            | PlanningProfile::CrossRepositoryPullRequests
                            | PlanningProfile::LifecycleAudit
                    )
                })
                .ok_or_else(|| usage(format!("unsupported plan profile {value}")))?;
        }
        "--repo" => parsed.repo = Some(value),
        "--root" => parsed.roots.push(value),
        "--roadmap" => {
            if IssueRef::parse(&value).is_none() {
                return Err(usage(format!(
                    "--roadmap {value:?} is not a reference (use owner/repo#N)"
                )));
            }
            parsed.roadmaps.push(value);
        }
        "--explain" => {
            parsed.explain = Some(
                IssueRef::parse(&value).ok_or_else(|| usage("--explain expects OWNER/REPO#N"))?,
            );
        }
        "--sem-capacity" => parsed.capacities.push(value),
        "--trust" => parsed.trust.push(value),
        "--trust-owner" => parsed.trust_owners.push(value),
        "--add-edge" | "--remove-edge" => edges.push((flag == "--add-edge", value)),
        "--alias-settings" => parsed.alias_settings = Some(value),
        "--check-alias-destination" => {
            parsed.alias_destination = Some(IssueRef::parse(&value).ok_or_else(|| {
                usage("--check-alias-destination expects a qualified OWNER/REPO#N reference")
            })?);
        }
        "--from-bundle" => parsed.replay = Some((Source::Bundle, value)),
        "--from-record" => parsed.replay = Some((Source::Record, value)),
        "--from-inventory" => {
            if value.trim().is_empty() {
                return Err(usage("--from-inventory expects a non-empty file path"));
            }
            parsed.from_inventory = Some(value);
        }
        "--max-pages" => {
            let pages = value
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=issue_dag_core::MAX_INVENTORY_PAGES).contains(n))
                .ok_or_else(|| {
                    usage(format!(
                        "--max-pages expects a whole number from 1 to {}",
                        issue_dag_core::MAX_INVENTORY_PAGES
                    ))
                })?;
            parsed.max_pages = Some(pages);
        }
        "--max-comparisons" => {
            let max_comp = value
                .parse::<usize>()
                .ok()
                .filter(|n| {
                    (1..=issue_dag_core::capability_audit::MAX_PAIR_COMPARISONS).contains(n)
                })
                .ok_or_else(|| {
                    usage(format!(
                        "--max-comparisons expects a whole number from 1 to {}",
                        issue_dag_core::capability_audit::MAX_PAIR_COMPARISONS
                    ))
                })?;
            parsed.max_comparisons = Some(max_comp);
        }
        _ => parsed.trust_repos.push(value),
    }
    Ok(())
}

/// A flag that takes no value, recorded in `parsed`: `true` when `flag` is
/// one.
fn switch(
    parsed: &mut Arguments,
    flag: &str,
    inline: Option<&str>,
) -> Result<bool, StartupFailure> {
    let view = match flag {
        "--emit-roadmap" => Some(View::Roadmap),
        // The status-coloured diagram: the Python's flowchart with each
        // node coloured by its state, posted with its legend.
        "--emit-mermaid" => Some(View::StatusMermaid),
        "--from-github" | "--trust-codeowners" | "--capture-bundle" | "--offline"
        | "--reviewed" | "--capabilities" => None,
        _ => return Ok(false),
    };
    if inline.is_some() {
        return Err(usage(format!("{flag} takes no value")));
    }
    parsed.trust_codeowners |= flag == "--trust-codeowners";
    parsed.emit = view.or(parsed.emit);
    Ok(true)
}

/// Only `edit` takes `--add-edge` or `--remove-edge`, and
/// it needs exactly one edge (checked unless `--help` is given).
fn edge_arguments(parsed: &mut Arguments, edges: &[(bool, String)]) -> Result<(), StartupFailure> {
    if parsed.command != "edit" && !edges.is_empty() {
        return Err(usage(
            "--add-edge and --remove-edge belong to the edit command",
        ));
    }
    if parsed.command == "edit" && !parsed.writer.help {
        parsed.edge = Some(
            edit::Request::parse(edges).map_err(|problem| StartupFailure {
                remedy: "see taskalisk edit --help".to_owned(),
                ..usage(problem)
            })?,
        );
    }
    Ok(())
}

/// The flags `views render` refuses, and `--roadmap` on another command.
fn view_contradictions(parsed: &Arguments) -> Result<(), StartupFailure> {
    if parsed.command == crate::views_command::COMMAND
        && let Some(flag) = crate::views_command::REFUSED
            .into_iter()
            .find(|flag| parsed.given.contains(*flag))
    {
        return Err(usage(format!(
            "{flag} belongs to plan: views reads the live plan and does not take this flag"
        )));
    }
    if parsed.command != crate::views_command::COMMAND && !parsed.roadmaps.is_empty() {
        return Err(usage("--roadmap belongs to views render or views publish"));
    }
    if parsed.reviewed()
        && (parsed.command != crate::views_command::COMMAND
            || parsed.views_subcommand != crate::views_publish::SUBCOMMAND)
    {
        return Err(usage("--reviewed belongs to views publish"));
    }
    Ok(())
}

fn observation_command_flags(parsed: &Arguments) -> Result<(), StartupFailure> {
    if parsed.capabilities() && parsed.command != crate::audit::COMMAND {
        return Err(usage("--capabilities belongs to audit"));
    }
    if (parsed.from_inventory.is_some()
        || parsed.max_pages.is_some()
        || parsed.max_comparisons.is_some())
        && (parsed.command != crate::audit::COMMAND || !parsed.capabilities())
    {
        return Err(usage(
            "--from-inventory, --max-pages and --max-comparisons require audit --capabilities",
        ));
    }
    if parsed.max_pages.is_some() && parsed.from_inventory.is_some() {
        return Err(usage(
            "--max-pages cannot be combined with --from-inventory",
        ));
    }
    let audit_offline_replay = parsed.command == crate::audit::COMMAND
        && parsed.capabilities()
        && parsed.from_inventory.is_some();
    if matches!(
        parsed.command,
        crate::parked::COMMAND | crate::audit::COMMAND
    ) && let Some(flag) = crate::parked::REFUSED
        .into_iter()
        .filter(|flag| !(audit_offline_replay && *flag == "--offline"))
        .find(|flag| parsed.given.contains(*flag))
    {
        return Err(usage(format!(
            "{flag} belongs to plan: {} reads live observations",
            parsed.command
        )));
    }
    if parsed.command == crate::audit::COMMAND
        && parsed
            .given
            .iter()
            .any(|s| matches!(s.as_str(), "--root" | "--profile" | "--sem-capacity"))
    {
        return Err(usage(
            "audit covers the repository issue and PR inventories; --root, --profile and --sem-capacity belong to plan",
        ));
    }
    if parsed.profile == PlanningProfile::LifecycleAudit && parsed.command != "plan" {
        return Err(usage(
            "the lifecycle-audit planning profile is selected on plan",
        ));
    }
    Ok(())
}

/// The capture and replay flags that contradict each other or the run
/// parameters a recorded bundle already holds (flyingrobots/taskalisk#59).
/// An edit reads GitHub live, so it takes none of them.
fn contradictions(parsed: &Arguments, rest: &[String]) -> Result<(), StartupFailure> {
    view_contradictions(parsed)?;
    observation_command_flags(parsed)?;
    if parsed.alias_destination.is_some()
        && (parsed.command != "plan" || parsed.alias_settings.is_none())
    {
        return Err(usage(
            "--check-alias-destination requires plan --alias-settings FILE",
        ));
    }
    if parsed.alias_settings.is_some()
        && let Some(flag) = [
            "--profile",
            "--root",
            "--sem-capacity",
            "--trust",
            "--trust-owner",
            "--trust-repo",
            "--trust-codeowners",
            "--from-bundle",
            "--from-record",
            "--offline",
            "--explain",
        ]
        .into_iter()
        .find(|flag| parsed.given.contains(*flag))
    {
        return Err(usage(format!(
            "{flag} cannot be combined with live --alias-settings"
        )));
    }
    if parsed.explain.is_some()
        && (parsed.command != "plan"
            || parsed.replay.is_some()
            || parsed.offline()
            || parsed.emit.is_some())
    {
        return Err(usage(
            "--explain requires a live plan and cannot be combined with a view",
        ));
    }
    if parsed.command == "edit"
        && (parsed.replay.is_some() || parsed.offline() || parsed.capture_bundle())
    {
        return Err(usage(
            "--from-bundle, --from-record, --offline and --capture-bundle belong to plan: an edit reads GitHub live and writes once",
        ));
    }
    let sources = rest
        .iter()
        .filter(|a| OWN_VALUE_FLAGS.contains(&split(a).0))
        .count();
    if sources > 1 {
        return Err(usage(
            "give one recorded source: one --from-bundle or one --from-record",
        ));
    }
    if let Some((source, _)) = &parsed.replay
        && let Some(flag) = ANSWERED_BY_THE_BUNDLE
            .iter()
            .find(|f| parsed.given.contains(**f))
    {
        return Err(usage(format!(
            "{flag} cannot be given with {}: the recorded bundle holds the run's repository, roots, trust and capacities, and a replay reads nothing live",
            source.flag()
        )));
    }
    if parsed.command == "edit"
        && !matches!(
            parsed.profile,
            PlanningProfile::V2 | PlanningProfile::V3 | PlanningProfile::V4
        )
    {
        return Err(usage(
            "edit supports issue-dag-planning/2, issue-dag-planning/3 and issue-dag-planning/4",
        ));
    }
    if parsed.command == "edit" && parsed.emit.is_some() {
        return Err(usage(
            "--emit-roadmap and --emit-mermaid belong to plan: an edit writes no view",
        ));
    }
    if parsed.given.contains("--emit-roadmap") && parsed.given.contains("--emit-mermaid") {
        return Err(usage(
            "--emit-roadmap and --emit-mermaid are mutually exclusive",
        ));
    }
    if parsed.offline() && parsed.capture_bundle() {
        return Err(usage(
            "--capture-bundle captures a live read, which --offline disables",
        ));
    }
    Ok(())
}

/// `name=N` with `N >= 1`, each; `None` when one is not.
fn capacities(items: &[String]) -> Option<BTreeMap<String, u64>> {
    let mut out = BTreeMap::new();
    for item in items {
        let (name, number) = item.split_once('=').unwrap_or((item, ""));
        let n: u64 = number
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| number.parse().ok())
            .flatten()?;
        if name.is_empty() || n < 1 {
            return None;
        }
        out.insert(name.to_owned(), n);
    }
    Some(out)
}

fn declared_secrets() -> (Vec<String>, Vec<String>) {
    let secret_names: Vec<String> = SECRETS
        .iter()
        .filter(|name| std::env::var_os(name).is_some())
        .map(|&name| name.to_owned())
        .collect();
    let secrets: Vec<String> = SECRETS
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .filter(|value| !value.is_empty())
        .collect();
    (secret_names, secrets)
}

/// Runs the command line and returns the exit status.
pub fn main(args: &[OsString], cwd: &Path, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    main_with_inputs(args, cwd, stdout, stderr, &[])
}

/// A plan nested in Explorer must retain the outer command's inputs too.
pub(crate) fn main_with_inputs(
    args: &[OsString],
    cwd: &Path,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    protected: &[&Path],
) -> u8 {
    let raw: Vec<String> = args
        .iter()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    // Inspect the entire command line before any direct subcommand can start.
    if guarded::requested(&raw) {
        return guarded::dispatch(args, cwd, stdout, stderr);
    }
    let human_asked = raw.iter().any(|a| a == "--human" || a == "--humanize");
    let (secret_names, secrets) = declared_secrets();
    if raw
        .first()
        .is_some_and(|name| name == crate::compatibility::COMMAND)
    {
        return crate::compatibility::main(&args[2..], cwd, &secrets, stdout, stderr);
    }
    if args.iter().skip(1).any(|a| a.to_str().is_none()) {
        let failure = usage("an argument is not UTF-8");
        return parley::startup_failed(TOOL, VERSION, &failure, human_asked, &secrets, stderr);
    }
    if let Some(command) = raw.first().and_then(|name| direct_subcommand(name)) {
        return command(&raw[1..], cwd, &secrets, secret_names, stdout, stderr);
    }
    let arguments = match parse(&raw) {
        Ok(arguments) => arguments,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, human_asked, &secrets, stderr);
        }
    };
    run_parsed(
        &arguments,
        &Invocation {
            cwd,
            protected,
            secrets,
            secret_names,
        },
        None,
        stdout,
        stderr,
    )
}

struct Invocation<'a> {
    cwd: &'a Path,
    protected: &'a [&'a Path],
    secrets: Vec<String>,
    secret_names: Vec<String>,
}

fn parsed_start<'a>(
    arguments: &Arguments,
    invocation: &Invocation<'a>,
    recorded: Option<&(Source, PathBuf)>,
    alias_settings: Option<&Path>,
) -> Start<'a> {
    let cwd = invocation.cwd;
    let repo_dir = repo_display_dir(cwd, arguments.repo.as_deref());
    Start {
        tool: TOOL,
        v: VERSION,
        command: arguments.command,
        cwd,
        argv: std::iter::once(TOOL.to_owned())
            .chain(arguments.argv.iter().cloned())
            .collect(),
        resolved: resolved_input(arguments, cwd, &repo_dir, recorded),
        inputs: input_specs(arguments, cwd, recorded, alias_settings),
        effects: effects(arguments, cwd),
        secrets: invocation.secrets.clone(),
        secret_names: invocation.secret_names.clone(),
        human: arguments
            .writer
            .human
            .then_some(human::render as parley::Human),
        retention: RETENTION,
    }
}

fn run_parsed(
    arguments: &Arguments,
    invocation: &Invocation<'_>,
    guarded: Option<guarded::Guard>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let cwd = invocation.cwd;
    let recorded = arguments
        .replay
        .as_ref()
        .map(|(source, file)| (*source, cwd.join(file)));
    let alias_settings = arguments.alias_settings.as_ref().map(|file| cwd.join(file));
    let audit_inventory = (arguments.command == crate::audit::COMMAND && arguments.capabilities())
        .then(|| arguments.from_inventory.as_ref().map(|file| cwd.join(file)))
        .flatten();
    let mut start = parsed_start(
        arguments,
        invocation,
        recorded.as_ref(),
        alias_settings.as_deref(),
    );
    let mut paths: Vec<&Path> = recorded
        .as_ref()
        .map(|(_, path)| path.as_path())
        .or(alias_settings.as_deref())
        .or(audit_inventory.as_deref())
        .filter(|_| !arguments.writer.help)
        .into_iter()
        .collect();
    paths.extend_from_slice(invocation.protected);
    if let Some(guard) = &guarded {
        paths.push(guard.bind(&mut start));
    }
    let mut run = match Run::start_with_inputs(start, stdout, stderr, &paths) {
        Ok(run) => run,
        Err(failure) => {
            return parley::startup_failed(
                TOOL,
                VERSION,
                &failure,
                arguments.writer.human,
                &invocation.secrets,
                stderr,
            );
        }
    };
    if let Some(guard) = guarded {
        guard.record(&mut run);
        if !run.sinks_ready() {
            return run.end();
        }
    }
    if arguments.writer.help {
        if arguments.unnamed {
            let Some(catalog) = crate::capabilities::descriptions(&mut run, false) else {
                return run.end();
            };
            help(&mut run, arguments.command);
            for (line, schema) in catalog {
                run.describe(line, schema);
            }
            list_subcommands(&mut run);
        } else {
            help(&mut run, arguments.command);
        }
        return run.end();
    }
    let status = execute(
        &mut run,
        arguments,
        recorded,
        alias_settings.as_deref(),
        cwd,
    );
    run.end_with(status)
}

fn resolved_input(
    arguments: &Arguments,
    cwd: &Path,
    repo_dir: &Path,
    recorded: Option<&(Source, PathBuf)>,
) -> Value {
    if !arguments.writer.help
        && arguments.command == crate::audit::COMMAND
        && arguments.capabilities()
        && let Some(file) = &arguments.from_inventory
    {
        return json!({
            "command": crate::audit::COMMAND,
            "question": {
                "from_inventory": relative(&cwd.join(file), cwd),
                "repo": arguments.repo,
            },
            "options": {
                "capabilities": true,
                "max_comparisons": arguments.max_comparisons_or_default(),
            }
        });
    }
    match recorded {
        _ if arguments.writer.help => {
            json!({"discovery": "help", "command": arguments.command})
        }
        Some((source, file)) => json!({
            "command": "plan",
            "question": {source.flag().trim_start_matches("--from-"): relative(file, cwd)},
        }),
        None => resolved(arguments, cwd, repo_dir),
    }
}

fn input_specs(
    arguments: &Arguments,
    cwd: &Path,
    recorded: Option<&(Source, PathBuf)>,
    alias_settings: Option<&Path>,
) -> Vec<Value> {
    if !arguments.writer.help
        && arguments.command == crate::audit::COMMAND
        && arguments.capabilities()
        && let Some(file) = &arguments.from_inventory
    {
        return vec![json!({"path": relative(&cwd.join(file), cwd), "role": "inventory"})];
    }
    match recorded {
        _ if arguments.writer.help => Vec::new(),
        Some((_, file)) => vec![json!({"path": relative(file, cwd), "role": "observations"})],
        None => {
            let mut inputs = vec![json!({"path": OBSERVATIONS_INPUT, "role": "observations"})];
            if let Some(path) = alias_settings {
                inputs.push(json!({"path": relative(path, cwd), "role": "operator_settings"}));
            }
            inputs
        }
    }
}

type DirectSubcommand =
    fn(&[String], &Path, &[String], Vec<String>, &mut dyn Write, &mut dyn Write) -> u8;

fn direct_subcommand(name: &str) -> Option<DirectSubcommand> {
    Some(match name {
        crate::capabilities::COMMAND => crate::capabilities::main,
        "create" => crate::create::main,
        "doctor" => crate::doctor::main,
        "compare-plans" => crate::compare::main,
        crate::neighborhood::COMMAND => crate::neighborhood::main,
        crate::explore::COMMAND => crate::explore::main,
        crate::repository_moves::COMMAND => crate::repository_moves::main,
        "budget-plan" => crate::budget_plan::main,
        crate::rfc::COMMAND => crate::rfc::main,
        crate::gate::COMMAND => crate::gate::main,
        crate::admit::COMMAND => crate::admit::main,
        crate::review_audit::COMMAND => crate::review_audit::main,
        crate::mission::COMMAND => crate::mission::main,
        "execute" => crate::preflight::main,
        #[cfg(target_os = "macos")]
        "progress" => crate::progress::main,
        _ => return None,
    })
}

fn list_subcommands(run: &mut Run<'_>) {
    crate::compatibility::describe(run);
    crate::doctor::list(run);
    crate::compare::describe(run, false);
    crate::neighborhood::describe(run, false);
    crate::explore::describe(run, false);
    crate::repository_moves::describe(run, false);
    crate::budget_plan::describe(run, false);
    crate::audit::describe(run, false);
    crate::parked::describe(run, &READS, false);
    crate::views_command::describe(run, &READS, false);
    crate::create::describe(run, false);
    crate::rfc::describe(run, false);
    crate::preflight::describe(run, false);
    crate::gate::describe(run, false);
    crate::admit::describe(run, false);
    crate::review_audit::describe(run, false);
    crate::mission::describe(run, false);
    #[cfg(target_os = "macos")]
    crate::progress::describe(run, false);
}

/// The command of a started run that is not `--help`: a replay of the
/// recorded source, or a live `edit` or `plan`.
fn execute(
    run: &mut Run<'_>,
    arguments: &Arguments,
    recorded: Option<(Source, PathBuf)>,
    alias_settings: Option<&Path>,
    cwd: &Path,
) -> u8 {
    if arguments.inferred {
        run.step(
            &format!("command {} inferred from the 1.x mode flags", arguments.command),
            "no command was named; --add-edge or --remove-edge means edit, --from-github plan, --verify-dag verify, none of them inventory",
            None,
        );
    }
    if let Some(path) = alias_settings {
        aliases::execute(
            run,
            path,
            cwd,
            arguments.edge.as_ref(),
            arguments.alias_destination.as_ref(),
            arguments.emit,
            arguments.capture_bundle(),
        );
        return 0;
    }
    if arguments.command == crate::audit::COMMAND && arguments.capabilities() {
        return crate::capability_audit::execute(run, arguments, cwd);
    }
    match recorded {
        Some((source, file)) => replay::replay(run, source, &file, arguments.emit),
        None if arguments.offline() => run.error(
            "plan.reads_disabled",
            "--offline disables the gh and git reads, and no recorded source was given",
            Some("add --from-bundle FILE or --from-record FILE, or drop --offline to read GitHub"),
            Some(false),
            Some(json!({"phase": "discovery"})),
        ),
        None => match &arguments.edge {
            Some(request) => edit::edit_live(run, arguments, request, cwd),
            None if arguments.command == crate::audit::COMMAND => {
                return crate::audit::live(run, arguments, cwd);
            }
            None if arguments.command == crate::parked::COMMAND => {
                crate::parked::live(run, arguments, cwd);
            }
            None if arguments.command == crate::views_command::COMMAND
                && arguments.views_subcommand == crate::views_publish::SUBCOMMAND =>
            {
                crate::views_publish::live(run, arguments, cwd);
            }
            None if arguments.command == crate::views_command::COMMAND => {
                crate::views_command::live(run, arguments, cwd);
            }
            None => return plan_live(run, arguments, cwd),
        },
    }
    0
}

/// How `--repo` names the home repository for a live plan, edit, parked or
/// views run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LiveHome {
    /// The GitHub home repository.
    pub home: Repo,
    /// Directory for local branch listing and as `gh`'s working directory.
    pub dir: PathBuf,
    /// True when `--repo` was `OWNER/NAME` and home was not resolved via
    /// `gh repo view`.
    pub named: bool,
}

/// Path shown in the resolved receipt for `--repo`: the checkout when the
/// argument is a directory, otherwise the working directory (named form).
fn repo_display_dir(cwd: &Path, repo_arg: Option<&str>) -> PathBuf {
    match classify_repo_arg(cwd, repo_arg) {
        RepoArg::Checkout(dir) => dir,
        RepoArg::Named(_) => cwd.to_path_buf(),
    }
}

/// Classifies `--repo` without contacting GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
enum RepoArg {
    Checkout(PathBuf),
    Named(Repo),
}

fn classify_repo_arg(cwd: &Path, repo_arg: Option<&str>) -> RepoArg {
    let arg = repo_arg.unwrap_or(".");
    let as_path = if Path::new(arg).is_absolute() {
        PathBuf::from(arg)
    } else {
        cwd.join(arg)
    };
    if as_path.is_dir() {
        return RepoArg::Checkout(as_path);
    }
    if let Some(home) = Repo::parse(arg) {
        return RepoArg::Named(home);
    }
    RepoArg::Checkout(as_path)
}

/// Resolves the live home repository from `--repo`.
///
/// An existing directory (including `.`) is resolved with `gh repo view` in
/// that checkout. An `OWNER/NAME` that is not an existing directory is taken
/// as the home name, matching `doctor --repo`, and local git/`gh` use `cwd`.
///
/// # Errors
///
/// A [`GhError`] when `gh repo view` fails for a checkout, or when `--repo`
/// is neither an existing directory nor an `owner/name`.
pub(crate) fn live_home(cwd: &Path, repo_arg: Option<&str>) -> Result<LiveHome, GhError> {
    match classify_repo_arg(cwd, repo_arg) {
        RepoArg::Checkout(dir) => {
            if !dir.is_dir() {
                let shown = repo_arg.unwrap_or(".");
                return Err(GhError::CommandFailed {
                    source: "--repo".to_owned(),
                    detail: format!(
                        "{shown} is neither an existing checkout directory nor an OWNER/NAME"
                    ),
                });
            }
            let home = repository_of("gh", &[], &dir)?;
            Ok(LiveHome {
                home,
                dir,
                named: false,
            })
        }
        RepoArg::Named(home) => Ok(LiveHome {
            home,
            dir: cwd.to_path_buf(),
            named: true,
        }),
    }
}

pub(crate) fn report_live_home(run: &mut Run<'_>, live: &LiveHome) {
    let reason = if live.named {
        "--repo OWNER/NAME sets the home repository; local git and gh use the working directory"
    } else {
        "gh resolves it from --repo; references compare in this lowercase spelling"
    };
    run.step(
        &format!("the home repository is {}", live.home),
        reason,
        None,
    );
}

/// What the run reads and writes: a live plan reads GitHub and git, and
/// with `--capture-bundle` writes its bundle and record beside the receipt;
/// a replay reads its file alone, and `--offline` reads nothing.
fn effects(arguments: &Arguments, cwd: &Path) -> Value {
    if let Some(path) = &arguments.alias_settings {
        let path = relative(&cwd.join(path), cwd);
        let mut reads = READS.to_vec();
        reads.extend([
            path.as_str(),
            "github:repository and issue identity",
            "github:authenticated actor",
        ]);
        if arguments.alias_destination.is_some() {
            reads.push("github:destination main branch policy");
        }
        let writes = if arguments.command == "edit" {
            vec!["github:verified issue body"]
        } else if arguments.capture_bundle() {
            [
                ".parley/receipts/<run>/bundle.json",
                ".parley/receipts/<run>/evaluation.json",
            ]
            .into_iter()
            .chain(artifacts::WRITES)
            .collect()
        } else {
            artifacts::WRITES.to_vec()
        };
        return json!({"reads": reads, "writes": writes, "network": true, "idempotent": true});
    }
    if arguments.command == "edit" {
        return edit::effects(&READS);
    }
    if arguments.command == crate::audit::COMMAND {
        if arguments.capabilities() {
            if let Some(file) = &arguments.from_inventory {
                return json!({
                    "reads": [relative(&cwd.join(file), cwd)],
                    "writes": [],
                    "network": false,
                    "idempotent": true,
                });
            }
            return crate::capability_audit::live_effects();
        }
        return crate::audit::effects();
    }
    if arguments.command == crate::parked::COMMAND {
        return crate::parked::effects(&READS);
    }
    if arguments.command == crate::views_command::COMMAND
        && arguments.views_subcommand == crate::views_publish::SUBCOMMAND
    {
        return crate::views_publish::effects(&READS);
    }
    if arguments.command == crate::views_command::COMMAND {
        return crate::views_command::effects(&READS);
    }
    match &arguments.replay {
        Some((_, file)) => json!({
            "reads": [relative(&cwd.join(file), cwd)], "writes": artifacts::WRITES, "network": false, "idempotent": true,
        }),
        None if arguments.offline() => {
            json!({"reads": [], "writes": [], "network": false, "idempotent": true})
        }
        None => {
            let mut writes: Vec<&str> = if arguments.capture_bundle() {
                vec![
                    ".parley/receipts/<run>/bundle.json",
                    ".parley/receipts/<run>/evaluation.json",
                ]
            } else {
                Vec::new()
            };
            // `--explain` answers with an explanation and writes no build
            // artifact, so it declares none.
            if arguments.explain.is_none() {
                writes.extend(artifacts::WRITES);
            }
            json!({"reads": READS, "writes": writes, "network": true, "idempotent": true})
        }
    }
}

/// The resolved question: what the run was asked, with no clock, path
/// outside `--repo`, or secret.
fn resolved(arguments: &Arguments, cwd: &Path, repo_dir: &Path) -> Value {
    let lower = |items: &[String]| -> BTreeSet<String> {
        items.iter().map(|i| i.to_ascii_lowercase()).collect()
    };
    let logins: BTreeSet<String> = arguments
        .trust
        .iter()
        .map(|entry| {
            let identity = Identity::of_entry(entry);
            if identity.bot {
                format!("bot:{}", identity.name)
            } else {
                identity.name
            }
        })
        .collect();
    let mut roots = arguments.roots.clone();
    roots.sort();
    let mut capacities = arguments.capacities.clone();
    capacities.sort();
    let mut options = json!({"emit": arguments.emit.map(View::format), "compare_relationships": false, "since_last": false, "sem_capacity": capacities});
    if arguments.command == crate::audit::COMMAND && arguments.capabilities() {
        options["capabilities"] = json!(true);
        options["max_pages"] = json!(
            arguments
                .max_pages
                .unwrap_or(issue_dag_core::DEFAULT_INVENTORY_MAX_PAGES)
        );
        options["max_comparisons"] = json!(arguments.max_comparisons_or_default());
    }
    if arguments.command == crate::views_command::COMMAND {
        options["roadmap"] = json!(arguments.roadmaps);
    }
    let live_repository_pulls = arguments.profile.reads_repository_pulls()
        && matches!(
            arguments.command,
            "plan" | crate::parked::COMMAND | crate::views_command::COMMAND
        )
        && arguments.replay.is_none()
        && !arguments.offline();
    if live_repository_pulls
        || matches!(
            arguments.profile,
            PlanningProfile::V3 | PlanningProfile::V4 | PlanningProfile::WeightedCriticalPath
        )
    {
        options["planning_profile"] = json!(arguments.profile.id());
    }
    if let Some(path) = &arguments.alias_settings {
        options["alias_settings"] = json!(relative(&cwd.join(path), cwd));
        options["planning_profile"] = json!(issue_dag_core::VERIFIED_REPOSITORY_ALIASES_PROFILE);
    }
    if let Some(reference) = &arguments.alias_destination {
        options["check_alias_destination"] = json!(reference.to_string());
    }
    if let Some(reference) = &arguments.explain {
        options["explain"] = json!(reference.to_string());
    }
    if let Some(request) = &arguments.edge {
        options["edge"] = request.resolved();
    }
    json!({
        "command": arguments.command,
        "question": {
            "repo": relative(repo_dir, cwd),
            "roots": roots,
            "trust": {
                "owners": lower(&arguments.trust_owners),
                "repos": lower(&arguments.trust_repos),
                "logins": logins,
                "codeowners": arguments.trust_codeowners,
            },
        },
        "options": options,
    })
}

/// `path` relative to `base`, both resolved, as `os.path.relpath` writes it.
pub(crate) fn relative(path: &Path, base: &Path) -> String {
    let resolve = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
    let (path, base) = (resolve(path), resolve(base));
    let to: Vec<Component<'_>> = path.components().collect();
    let from: Vec<Component<'_>> = base.components().collect();
    let common = to.iter().zip(&from).take_while(|(a, b)| a == b).count();
    let mut out = PathBuf::new();
    for _ in common..from.len() {
        out.push("..");
    }
    for part in &to[common..] {
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        ".".to_owned()
    } else {
        out.display().to_string()
    }
}

/// The `taskalisk.finding` versions after 1.0.0, which `plan` declares and
/// `parked` shares because both write the findings of `render::lines`.
pub(crate) const FINDINGS_SINCE_1_1: [(&str, &str); 4] = [
    (
        "taskalisk.finding",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.finding.v1.1.0.schema.json"),
    ),
    (
        "taskalisk.finding",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.finding.v1.2.0.schema.json"),
    ),
    (
        "taskalisk.finding",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.finding.v1.3.0.schema.json"),
    ),
    (
        "taskalisk.finding",
        include_str!("../../../skills/taskalisk/schemas/taskalisk.finding.v1.4.0.schema.json"),
    ),
];

/// Every `taskalisk.finding` schema `plan --help` declares.
pub(crate) fn finding_schemas() -> Vec<(&'static str, &'static str)> {
    DESCRIBED
        .iter()
        .filter(|(id, _)| *id == "taskalisk.finding")
        .chain(FINDINGS_SINCE_1_1.iter())
        .copied()
        .collect()
}

/// `plan --help` or `edit --help`: the command and the schemas of its
/// results and errors.
fn help(run: &mut Run<'_>, command: &str) {
    if command == crate::audit::COMMAND {
        return crate::audit::describe(run, true);
    }
    if command == crate::parked::COMMAND {
        crate::parked::describe(run, &READS, true);
        return;
    }
    if command == crate::views_command::COMMAND {
        crate::views_command::describe(run, &READS, true);
        crate::views_publish::describe(run, &READS, true);
        return;
    }
    let mut described: Vec<(&str, &str)> = if command == "edit" {
        // `edit` refuses both view flags, so it writes no rendering.
        edit::DESCRIBED
            .iter()
            .chain(DESCRIBED.iter())
            .filter(|(id, _)| !matches!(*id, "taskalisk.rendering" | "taskalisk.explanation"))
            .copied()
            .collect()
    } else {
        DESCRIBED.to_vec()
    };
    if command == "plan" {
        described.insert(
            2,
            (
                "taskalisk.plan",
                include_str!("../../../skills/taskalisk/schemas/taskalisk.plan.v1.1.0.schema.json"),
            ),
        );
    }
    if command == "plan" {
        described.insert(
            5,
            (
                "taskalisk.plan",
                include_str!("../../../skills/taskalisk/schemas/taskalisk.plan.v1.4.0.schema.json"),
            ),
        );
        described.extend([
            (
                "taskalisk.plan",
                include_str!("../../../skills/taskalisk/schemas/taskalisk.plan.v1.5.0.schema.json"),
            ),
            (
                "taskalisk.lifecycle_finding",
                include_str!(
                    "../../../skills/taskalisk/schemas/taskalisk.lifecycle_finding.schema.json"
                ),
            ),
        ]);
        described.push(aliases::DESTINATION_SCHEMA);
        described.extend(ARTIFACT_SCHEMAS);
        described.extend([
            (
                "taskalisk.frontier_node",
                include_str!(
                    "../../../skills/taskalisk/schemas/taskalisk.frontier_node.v1.1.0.schema.json"
                ),
            ),
            (
                "taskalisk.node",
                include_str!("../../../skills/taskalisk/schemas/taskalisk.node.v1.1.0.schema.json"),
            ),
        ]);
        described.extend(FINDINGS_SINCE_1_1);
    }
    let emits: Vec<Value> = described
        .iter()
        .map(|(id, text)| {
            let version = schema_version(text);
            json!({"id": id, "version": version})
        })
        .collect();
    let mut effects = if command == "edit" {
        edit::effects(&READS)
    } else {
        effects(&Arguments::default(), Path::new("."))
    };
    effects["bookkeeping"] = run.bookkeeping();
    run.describe(
        json!({"event": "command", "name": command,
               "intent": if command == "edit" { edit::INTENT } else { INTENT }, "effects": effects,
               "secrets": SECRETS, "emits": emits}),
        schemas::COMMAND,
    );
    for (id, text) in described {
        let schema: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        run.describe(
            json!({"event": "schema", "id": id, "version": schema_version(text), "schema": schema}),
            schemas::SCHEMA,
        );
    }
}

/// The version a schema document pins in `_schema`.
pub(crate) fn schema_version(text: &str) -> String {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|doc| {
            doc["properties"]["_schema"]["properties"]["version"]["const"]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

/// What `gh` or `git` reported, as an error line's fields.
pub(crate) struct Failure {
    code: &'static str,
    source: String,
    error: String,
    retryable: bool,
}

impl Failure {
    pub(crate) fn gh(error: &GhError) -> Self {
        let (source, text) = match error {
            GhError::CommandFailed { source, detail }
            | GhError::ResponseInvalid { source, detail }
            | GhError::RelationshipPagesChanged { source, detail } => {
                (source.clone(), detail.clone())
            }
            GhError::ListLimitReached { source, limit } => (
                source.clone(),
                format!("the result filled --limit {limit}; possible truncation"),
            ),
        };
        Self {
            code: error.code(),
            source,
            error: text,
            retryable: matches!(
                error,
                GhError::CommandFailed { .. } | GhError::RelationshipPagesChanged { .. }
            ),
        }
    }

    pub(crate) fn git(error: &GitError) -> Self {
        let source = match error {
            GitError::Spawn { command, .. }
            | GitError::Failed { command, .. }
            | GitError::Unreadable { command, .. } => command.clone(),
            GitError::NotARepository { .. } | GitError::NotTopLevel { .. } => {
                "git rev-parse".to_owned()
            }
            _ => "git".to_owned(),
        };
        Self {
            code: "git.command_failed",
            source: home_as_tilde(&source),
            error: home_as_tilde(&error.to_string()),
            retryable: true,
        }
    }

    pub(crate) fn report(&self, run: &mut Run<'_>) {
        self.report_in(run, "discovery");
    }

    /// The error line, for a failure in `phase` (`discovery`, or `edge_edit`
    /// before or at the write).
    pub(crate) fn report_in(&self, run: &mut Run<'_>, phase: &str) {
        let remedy = match self.code {
            "gh.command_failed" => {
                "check `gh auth status` and the network, then rerun; nothing was compiled from a partial read"
            }
            "gh.list_limit_reached" => {
                "narrow repository discovery with --root, or report the receipt if a single issue relationship list filled its limit"
            }
            "gh.response_invalid" if self.retryable => {
                "rerun when relationship updates settle; the pages may have shifted during the read"
            }
            "gh.response_invalid" => {
                "report the gh version with the receipt; a malformed answer is not fixed by running again"
            }
            _ => "run the command shown in detail.source inside --repo to see why",
        };
        run.error(
            self.code,
            &one_sentence(&format!("{}: {}", self.source, self.error)),
            Some(remedy),
            Some(self.retryable),
            Some(json!({"source": self.source, "error": self.error, "phase": phase})),
        );
    }
}

/// One line of at most 600 characters.
pub(crate) fn one_sentence(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= 600 {
        flat
    } else {
        flat.chars().take(597).collect::<String>() + "..."
    }
}

/// The home directory written as `~`, as 1.x shows it.
pub(crate) fn home_as_tilde(text: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && home != "/" => text.replace(&home, "~"),
        _ => text.to_owned(),
    }
}

/// The local and remote-tracking branch names of the repository `--repo`
/// is in, sorted and distinct.
pub(crate) fn branch_names(dir: &Path) -> Result<Vec<String>, GitError> {
    let repository = open_worktree(dir)?;
    let names: BTreeSet<String> = repository
        .read_branches()?
        .into_iter()
        .map(|branch| branch.name)
        .filter(|name| !name.ends_with("/HEAD"))
        .collect();
    Ok(names.into_iter().collect())
}

/// Resolve the same Git worktree from its root or any of its subdirectories.
pub(crate) fn open_worktree(dir: &Path) -> Result<GitRepository, GitError> {
    match GitRepository::open(dir) {
        Err(GitError::NotTopLevel { top_level, .. }) => GitRepository::open(top_level),
        other => other,
    }
}

/// Whether `name` holds `number` with no digit on either side, as 1.x
/// matches `(?<!\d)N(?!\d)`.
fn names_issue(name: &str, number: u32) -> bool {
    let number = number.to_string();
    name.match_indices(&number).any(|(at, _)| {
        let before = name[..at].chars().next_back();
        let after = name[at + number.len()..].chars().next();
        !before.is_some_and(|c| c.is_ascii_digit()) && !after.is_some_and(|c| c.is_ascii_digit())
    })
}

/// The teams a CODEOWNERS text names, in order of first appearance, as
/// 1.x lists them (`codeowners_teams_not_expanded`).
fn codeowners_teams(text: &str) -> Vec<String> {
    let mut teams: Vec<String> = Vec::new();
    for line in text.lines() {
        let before = line.split('#').next().unwrap_or_default();
        for token in before.split_whitespace().skip(1) {
            if let Some(name) = token.strip_prefix('@')
                && name.contains('/')
                && !teams.iter().any(|t| t == name)
            {
                teams.push(name.to_owned());
            }
        }
    }
    teams
}

/// The display input (decision D13): what the adapters read beside the
/// observations, only to show it.
pub(crate) fn display(
    shown: Shown,
    observations: &Observations,
    parameters: &Parameters,
    branches: &[String],
) -> Display {
    let mut display = Display {
        titles: shown.titles,
        urls: shown.urls,
        pull_request_urls: shown.pull_request_urls,
        remote_pull_request_urls: shown.remote_pull_request_urls,
        home: Some(parameters.home.clone()),
        ..Display::default()
    };
    let home = &parameters.home;
    for reference in observations.issues.keys() {
        if Repo::of(reference) == *home {
            let named: Vec<String> = branches
                .iter()
                .filter(|b| names_issue(b, reference.number()))
                .cloned()
                .collect();
            display
                .recoverable_branches
                .insert(reference.clone(), named);
        }
    }
    if parameters.trust.codeowners {
        for (repo, slot) in observations.codeowners.iter().flatten() {
            if let Observed::Value(Some(file)) = slot {
                display.codeowners.insert(
                    repo.to_string(),
                    codeowners_persons(&file.text).into_iter().collect(),
                );
                let teams = codeowners_teams(&file.text);
                if !teams.is_empty() {
                    display
                        .codeowners_teams_not_expanded
                        .insert(repo.to_string(), teams);
                }
            }
        }
    }
    display
}

/// What discovery read, by id and digest only (threat model C3), and the
/// declared input's bytes.
pub(crate) fn observed(run: &mut Run<'_>, observations: &Observations, display: &Display) {
    let digest = |text: Option<&str>| sha256::hex(text.unwrap_or_default().as_bytes());
    let items: Vec<Value> = observations
        .issues
        .iter()
        .filter_map(|(reference, slot)| match slot {
            Observed::Value(issue) => Some((reference, issue)),
            Observed::Unavailable(_) => None,
        })
        .map(|(reference, issue)| {
            if issue.address != *reference {
                return json!({"id": reference.to_string(), "lookup": "transferred"});
            }
            let body = match observations.bodies.get(reference) {
                Some(Observed::Value(body)) => json!(digest(Some(&body.text))),
                _ => Value::Null,
            };
            json!({
                "id": reference.to_string(),
                "state": if issue.state == IssueState::Open { "open" } else { "closed" },
                "state_reason": issue.state_reason,
                "title_sha256": digest(display.titles.get(reference).map(String::as_str)),
                "body_sha256": body,
            })
        })
        .collect();
    run.step(
        &format!("observed {} issue(s)", items.len()),
        "issue bodies are declared inputs by digest and id; the input's digest is over this list (docs/topics/output); a body that was not read has a null digest",
        Some(json!({"issues": items})),
    );
    run.input_at(0, &parley::canonical(&Value::Array(items)));
}

/// The error lines a rendered plan's `error_codes` call for, after its
/// results.
pub(crate) fn plan_errors(run: &mut Run<'_>, lines: &[Value]) {
    let findings = |code: &str| -> Vec<&Value> {
        lines
            .iter()
            .filter(|l| l["event"] == "finding" && l["code"] == code)
            .map(|l| &l["subject"])
            .collect()
    };
    let Some(plan) = lines.first() else {
        return;
    };
    for code in plan["error_codes"].as_array().into_iter().flatten() {
        match code.as_str() {
            Some("graph.cycle") => run.error(
                "graph.cycle",
                "Cycle detected in hard structural edges",
                Some("split the shared foundation into a predecessor issue, or remove the edge that closes the cycle"),
                Some(false),
                Some(json!({"cyclic_nodes": findings("graph.cyclic_node")})),
            ),
            Some("graph.unresolved_prerequisites") => run.error(
                "graph.unresolved_prerequisites",
                "Unresolved prerequisites: unknown references and/or stale (merged) hints",
                Some("fix the references the prerequisite findings name"),
                Some(false),
                Some(json!({
                    "unknown": findings("prerequisite.unknown").len(),
                    "stale_merged_hints": findings("prerequisite.stale_merged_hint").len(),
                })),
            ),
            Some("frontmatter.invalid") => {
                let mut violating: Vec<IssueRef> = findings("frontmatter.violation")
                    .iter()
                    .filter_map(|s| s.as_str().and_then(IssueRef::parse))
                    .collect();
                violating.sort();
                violating.dedup();
                let ids: Vec<String> = violating.iter().map(ToString::to_string).collect();
                run.error(
                    "frontmatter.invalid",
                    &format!("{} issue(s) have invalid frontmatter", ids.len()),
                    Some("fix each frontmatter.violation finding, or publish the repository in .taskalisk/scope.toml or pass --trust-owner or --trust-repo; do not dispatch from this plan"),
                    Some(false),
                    Some(json!({"violating_issues": ids})),
                );
            }
            _ => {}
        }
    }
}

/// Live parameters: the CLI scope, plus the published default-branch allowlist.
pub(crate) fn live_parameters(
    run: &mut crate::parley::Run<'_>,
    arguments: &Arguments,
    home: Repo,
    dir: &Path,
) -> Option<Parameters> {
    let published = match crate::published_scope::load(&home, dir) {
        Ok(published) => published,
        Err(error) => {
            run.error(
                error.code,
                &error.problem,
                Some("fix or remove .taskalisk/scope.toml on the default branch, then rerun"),
                Some(false),
                None,
            );
            return None;
        }
    };
    let mut parameters = parameters(arguments, home);
    parameters
        .read_scope
        .owners
        .extend(published.owners.iter().cloned());
    parameters
        .read_scope
        .repositories
        .extend(published.repositories.iter().cloned());
    record_published_scope(run, arguments, &parameters, &published);
    Some(parameters)
}

/// Records the published-scope receipt fields and the capture record.
///
/// The draft body of a preview is not part of this record.
pub(crate) fn record_published_scope(
    run: &mut crate::parley::Run<'_>,
    arguments: &Arguments,
    parameters: &Parameters,
    published: &crate::published_scope::PublishedScope,
) {
    if published.ignored_working_tree {
        run.step(
            "ignored the working-tree .taskalisk/scope.toml",
            "a checkout copy is never read-scope authority; the published default-branch file is",
            None,
        );
    }
    run.step(
        &if published.present {
            format!(
                "read published scope at {} {}",
                published.default_branch, published.commit
            )
        } else {
            format!(
                "no published scope at {} {}",
                published.default_branch, published.commit
            )
        },
        "live read scope comes from the home owner, the published default-branch allowlist, and this run's flags",
        Some(serde_json::json!({
            "default_branch": published.default_branch,
            "commit": published.commit,
            "present": published.present,
            "digest": published.digest,
            "owners": published.owners,
            "repositories": published.repositories.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "sources": {
                "home_owner": parameters.home.owner(),
                "published_owners": published.owners,
                "published_repositories": published.repositories.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "flag_owners": arguments.trust_owners,
                "flag_repositories": arguments.trust_repos,
            }
        })),
    );
    crate::replay::remember_published_scope(published_record(parameters, published, arguments));
}

fn published_record(
    parameters: &Parameters,
    published: &crate::published_scope::PublishedScope,
    arguments: &Arguments,
) -> Value {
    json!({
        "default_branch": published.default_branch,
        "commit": published.commit,
        "present": published.present,
        "digest": published.digest,
        "owners": parameters.read_scope.owners,
        "repositories": parameters.read_scope.repositories.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "sources": {
            "home_owner": parameters.home.owner(),
            "published_owners": published.owners,
            "published_repositories": published.repositories.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "flag_owners": arguments.trust_owners,
            "flag_repositories": arguments.trust_repos,
        }
    })
}

/// The run parameters of `plan`: the home repository, the roots, the read
/// scope, the trust and the capacities.
pub(crate) fn parameters(arguments: &Arguments, home: Repo) -> Parameters {
    let mut owners: BTreeSet<String> = arguments
        .trust_owners
        .iter()
        .map(|o| o.to_ascii_lowercase())
        .collect();
    owners.insert(home.owner().to_owned());
    Parameters {
        roots: arguments.roots.clone(),
        read_scope: ReadScope {
            owners,
            repositories: arguments
                .trust_repos
                .iter()
                .filter_map(|r| Repo::parse(r))
                .collect(),
        },
        trust: TrustParameters {
            policy: TRUST_POLICY.to_owned(),
            logins: arguments.trust.clone(),
            codeowners: arguments.trust_codeowners,
        },
        capacities: capacities(&arguments.capacities).unwrap_or_default(),
        home,
    }
}

/// The local branches of `repo_dir`, with their receipt step, or `None`
/// after reporting why git could not list them.
pub(crate) fn listed_branches(run: &mut Run<'_>, repo_dir: &Path) -> Option<Vec<String>> {
    let branches = match branch_names(repo_dir) {
        Ok(branches) => branches,
        Err(error) => {
            Failure::git(&error).report(run);
            return None;
        }
    };
    run.step(
        &format!("listed {} branch(es)", branches.len()),
        "recoverable branches are reported only for issues in the home repository",
        None,
    );
    Some(branches)
}

/// Reads the backlog, plans it, and writes the result lines and errors.
fn plan_live(run: &mut Run<'_>, arguments: &Arguments, cwd: &Path) -> u8 {
    let resolved = match live_home(cwd, arguments.repo.as_deref()) {
        Ok(resolved) => resolved,
        Err(error) => {
            Failure::gh(&error).report(run);
            return 0;
        }
    };
    report_live_home(run, &resolved);
    let Some(branches) = listed_branches(run, &resolved.dir) else {
        return 0;
    };
    let Some(parameters) = live_parameters(run, arguments, resolved.home.clone(), &resolved.dir)
    else {
        return 0;
    };
    let forge = GhForge::new(resolved.home).current_dir(&resolved.dir);
    let profile = arguments.profile;
    if profile == PlanningProfile::LifecycleAudit {
        forge.record_local_work(crate::audit::planning_work(&forge, &resolved.dir));
    }
    let outcome = plan_with_profile(&parameters, &forge, profile);
    let target = match (&outcome, &arguments.explain) {
        (Ok(Outcome::Planned { graph, findings }), Some(target))
            if !findings.iter().any(|finding| {
                finding.severity() == Severity::Error && finding.label() != "X3"
            }) =>
        {
            if forge.failures().is_empty()
                && !crate::explain::known(graph, target)
                && parameters.read_scope.contains(&Repo::of(target))
            {
                let _ = forge.issue(target);
            }
            Some((graph, target))
        }
        _ => None,
    };
    let failures = forge.failures();
    let observations = forge.observations();
    if let Some(Observed::Value(pulls)) = &observations.home_open_pull_requests {
        run.step(
            &format!("listed {} open pull request(s) in the home repository", pulls.len()),
            "a pull request marks a task in flight only from a same-repository branch by a trusted author (C4)",
            None,
        );
    }
    let mut display = display(forge.shown(), &observations, &parameters, &branches);
    display.profile = profile;
    if failures.is_empty() {
        observed(run, &observations, &display);
    }
    let outcome = match &outcome {
        Ok(outcome) => outcome,
        Err(missing) => {
            // The gh forge records every slot it reads; a missing one is a defect.
            run.error(
                "plan.observation_missing",
                &format!("the planner read a slot the forge did not record: {missing}"),
                Some("report this defect with the receipt"),
                Some(false),
                None,
            );
            return 0;
        }
    };
    if arguments.capture_bundle() {
        replay::capture(run, &parameters, &observations, profile);
    } else {
        record_with_profile(run, &parameters, outcome, profile);
    }
    if let Some((graph, target)) = target
        && failures.is_empty()
    {
        let observed = match observations.issues.get(target) {
            Some(Observed::Value(issue)) => Some(issue),
            _ => None,
        };
        let line = crate::explain::line(graph, &parameters, target, observed, profile);
        let status = u8::from(line["status"] == "unknown");
        run.result(line);
        return status;
    }
    let titles = Some(&display.titles);
    let latest = profile.latest_format();
    display.body_findings = task_body::for_plan(&observations, outcome, titles, latest);
    conclude(
        run,
        &parameters,
        outcome,
        &failures,
        &display,
        arguments.emit,
        Artifacts::of(arguments),
    );
    0
}

/// A reference that resolves to nothing, for the recorded cause (profile
/// rules D11 to D13), read from `source`. The reference is the cause's,
/// never one read out of the reason (flyingrobots/taskalisk#51). The
/// catalogued code `profile.D11` has an upper-case letter, which a
/// parley.error code may not, so the code is `issue.not_found` and the rule
/// is in the detail.
pub(crate) fn not_found(run: &mut Run<'_>, unavailable: &str, cause: &Cause, source: &str) {
    let reference = &cause.reference;
    run.error(
        "issue.not_found",
        &one_sentence(&not_found::problem(cause)),
        Some("fix the reference: its owner, repository or number names nothing gh can see"),
        Some(false),
        Some(json!({
            "rule": cause.not_found.label(),
            "not_found": cause.not_found.as_str(),
            "reference": reference.to_string(),
            "source": source,
            "error": unavailable,
            "phase": "discovery",
        })),
    );
}

/// Whether a run writes its plan's build artifacts
/// (flyingrobots/taskalisk#234): a `plan` does, an `edit` and a
/// `plan --explain` do not. It matches what the run's receipt declares in
/// `effects.writes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Artifacts {
    /// Write them, for an `ok` plan.
    Write,
    /// Write none.
    Skip,
}

impl Artifacts {
    /// A live `plan` writes them; with `--explain` it writes none, even
    /// when it has no explanation to give and prints the plan instead, as
    /// its receipt declares.
    const fn of(arguments: &Arguments) -> Self {
        if arguments.explain.is_some() {
            Self::Skip
        } else {
            Self::Write
        }
    }
}

/// The result lines of a plan, the build artifacts `artifacts` asks for
/// with their lines ([`artifacts::write`], only for an `ok` plan), the view `emit` asks for after them (only when the plan is `ok`,
/// as in 1.x, and always the last result), and the errors its
/// `error_codes` call for.
pub(crate) fn results(
    run: &mut Run<'_>,
    parameters: &Parameters,
    outcome: &Outcome,
    display: &Display,
    emit: Option<View>,
    artifacts: Artifacts,
) {
    match render::lines(parameters, outcome, Some(display)) {
        Ok(lines) => {
            for line in &lines {
                run.result(line.clone());
            }
            if artifacts == Artifacts::Write {
                artifacts::write(run, parameters, outcome, display);
            }
            if let Some(which) = emit
                && let Ok(Some(line)) = views::rendering(parameters, outcome, Some(display), which)
            {
                run.result(line);
            }
            plan_errors(run, &lines);
        }
        Err(why) => run.error(
            "plan.not_rendered",
            &format!("the plan could not be rendered: {why:?}"),
            Some("report this defect with the receipt"),
            Some(false),
            None,
        ),
    }
}

/// The lines of an outcome: a plan's results and errors, or the errors of
/// a run that has no plan. A plan the core made while the gh adapter
/// recorded a failed read is not trusted: the failures are reported and no
/// plan is written (fail closed).
pub(crate) fn conclude(
    run: &mut Run<'_>,
    parameters: &Parameters,
    outcome: &Outcome,
    failures: &[GhError],
    display: &Display,
    emit: Option<View>,
    artifacts: Artifacts,
) {
    match outcome {
        Outcome::Invalid { .. } | Outcome::Planned { .. } if !failures.is_empty() => {
            for failure in failures {
                Failure::gh(failure).report(run);
            }
        }
        Outcome::Rejected(rejection) => reject(run, rejection),
        Outcome::Incomplete {
            unavailable,
            cause: Some(cause),
        } => {
            not_found(run, unavailable, cause, "gh");
            for failure in failures {
                Failure::gh(failure).report(run);
            }
        }
        Outcome::Incomplete {
            unavailable,
            cause: None,
        } => {
            if failures.is_empty() {
                run.error(
                    "gh.response_invalid",
                    &one_sentence(unavailable),
                    Some("report the gh version with the receipt; a malformed answer is not fixed by running again"),
                    Some(false),
                    Some(json!({"source": "gh", "error": unavailable, "phase": "discovery"})),
                );
            }
            for failure in failures {
                Failure::gh(failure).report(run);
            }
        }
        Outcome::Invalid { .. } | Outcome::Planned { .. } => {
            results(run, parameters, outcome, display, emit, artifacts);
        }
    }
}

/// The evaluation record of the run (flyingrobots/taskalisk#30), as a
/// receipt step: the formats, the profile, the evaluator, the discovery
/// scope and the result. Without `--capture-bundle` the bundle is not
/// retained, so its replay is unavailable; with it, the retained record is
/// written beside the receipt instead ([`replay::capture`]), because it
/// holds issue bodies, which a receipt never does.
pub(crate) fn record_with_profile(
    run: &mut Run<'_>,
    parameters: &Parameters,
    outcome: &Outcome,
    profile: PlanningProfile,
) {
    let record = unretained_for_profile(
        parameters,
        outcome,
        &Evaluator {
            name: TOOL.to_owned(),
            version: VERSION.to_owned(),
        },
        profile,
        "the observation bundle was not captured; plan --capture-bundle captures it (flyingrobots/taskalisk#59)",
    );
    let value: Value = serde_json::from_str(&record.to_json()).unwrap_or(Value::Null);
    run.step(
        "recorded the evaluation (taskalisk-evaluation/1)",
        "every plan emits an evaluation record naming the formats, the profile, the evaluator and what it planned from (decision 0001, section 5; flyingrobots/taskalisk#30)",
        Some(json!({"record": value})),
    );
}

pub(crate) fn reject(run: &mut Run<'_>, rejection: &Rejection) {
    reject_with_scope_remedy(
        run,
        rejection,
        "publish or update .taskalisk/scope.toml on the default branch, pass --trust-owner or --trust-repo for this run, or choose a root inside the scope",
    );
}

pub(crate) fn reject_with_scope_remedy(run: &mut Run<'_>, rejection: &Rejection, remedy: &str) {
    let (code, problem, remedy) = match rejection {
        Rejection::RootOutsideScope(root) => (
            "root.out_of_scope",
            format!("--root {root} is outside the trusted repositories"),
            remedy,
        ),
        Rejection::RootNotAReference(text) => (
            "root.invalid_reference",
            format!("--root {text:?} is not a reference"),
            "name the root as owner/repo#N",
        ),
        Rejection::UnknownPolicy(policy) => (
            "plan.unknown_policy",
            format!("the trust policy {policy:?} is not one this planner implements"),
            "report this defect with the receipt",
        ),
    };
    run.error(
        code,
        &problem,
        Some(remedy),
        Some(false),
        Some(json!({"source": "--root", "error": problem, "phase": "discovery"})),
    );
}

#[cfg(test)]
mod tests {
    use super::{
        Artifacts, RepoArg, artifacts, capacities, classify_repo_arg, codeowners_teams, command,
        conclude, effects, live_home, names_issue, parse, relative,
    };
    use crate::parley::{Run, Start};
    use crate::render::Display;
    use issue_dag_core::{
        Cause, Graph, IssueRef, NotFound, Outcome, Parameters, ReadScope, Repo, TRUST_POLICY,
        TrustParameters,
    };
    use issue_dag_gh::GhError;
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    /// The exit status, stdout and stderr of a run that concludes `outcome`
    /// after the gh adapter recorded `failures`.
    fn concluded(outcome: &Outcome, failures: &[GhError]) -> (u8, String, String) {
        let dir = std::env::temp_dir().join(format!(
            "taskalisk-conclude-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        let home = Repo::parse("o/r").expect("a repository");
        let parameters = Parameters {
            home,
            roots: Vec::new(),
            read_scope: ReadScope {
                owners: BTreeSet::from(["o".to_owned()]),
                repositories: BTreeSet::new(),
            },
            trust: TrustParameters {
                policy: TRUST_POLICY.to_owned(),
                logins: Vec::new(),
                codeowners: false,
            },
            capacities: BTreeMap::new(),
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let start = Start {
            tool: "taskalisk",
            v: "0",
            command: "plan",
            cwd: &dir,
            argv: Vec::new(),
            resolved: json!({}),
            inputs: Vec::new(),
            effects: json!({"reads": [], "writes": [], "network": true, "idempotent": true}),
            secrets: Vec::new(),
            secret_names: Vec::new(),
            human: None,
            retention: 50,
        };
        let mut run = Run::start(start, &mut out, &mut err).expect("a run");
        conclude(
            &mut run,
            &parameters,
            outcome,
            failures,
            &Display::default(),
            None,
            super::Artifacts::Skip,
        );
        let status = run.end();
        let _ = std::fs::remove_dir_all(&dir);
        (
            status,
            String::from_utf8(out).expect("UTF-8"),
            String::from_utf8(err).expect("UTF-8"),
        )
    }

    /// Every line of a stream validates against the exact schema it names,
    /// by the vendored writer's checker (`tests/validate_lines.py`).
    fn assert_valid(stream: &str) {
        use std::io::Write as _;
        let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
        let mut child = std::process::Command::new("python3")
            .current_dir(tests)
            .arg("validate_lines.py")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("python3 runs");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(stream.as_bytes())
            .expect("the lines are written");
        let out = child.wait_with_output().expect("the validator ends");
        assert!(
            out.status.success(),
            "lines do not validate:\n{}",
            String::from_utf8_lossy(&out.stdout)
        );
    }

    /// The `parley.error` lines of a stream.
    fn errors(stream: &str) -> Vec<serde_json::Value> {
        stream
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).expect("JSON"))
            .filter(|l| l["_schema"]["id"] == "parley.error")
            .collect()
    }

    #[test]
    fn an_incomplete_run_with_a_cause_reports_issue_not_found_with_its_rule() {
        for (cause, rule) in [
            (NotFound::Owner, "D11"),
            (NotFound::Repository, "D12"),
            (NotFound::Number, "D13"),
        ] {
            // The reason names another reference: the one reported is the
            // cause's, never one parsed out of the reason (#51).
            let incomplete = Outcome::Incomplete {
                unavailable: "o/r#1 resolves to no issue gh can see (HTTP 404)".to_owned(),
                cause: Some(Cause {
                    not_found: cause,
                    reference: IssueRef::parse("o/r#9").expect("a reference"),
                }),
            };
            let (status, _, err) = concluded(&incomplete, &[]);
            assert_eq!(status, 2, "{err}");
            assert_valid(&err);
            let errors = errors(&err);
            assert_eq!(errors.len(), 1, "{err}");
            assert_eq!(errors[0]["code"], "issue.not_found", "{err}");
            assert_eq!(errors[0]["detail"]["rule"], rule, "{err}");
            assert_eq!(errors[0]["detail"]["not_found"], cause.as_str(), "{err}");
            assert_eq!(errors[0]["detail"]["reference"], "o/r#9", "{err}");
            let message = errors[0]["problem"].as_str().expect("a problem");
            assert!(message.contains("o/r#9"), "{message}");
            // D12: a private repository the token cannot see answers as one
            // that does not exist, and the message says so.
            assert_eq!(
                message.contains("private repository"),
                cause == NotFound::Repository,
                "{message}"
            );
        }
        // Without a cause, an unavailable read the adapter did not record is
        // a malformed answer.
        let incomplete = Outcome::Incomplete {
            unavailable: "truncated".to_owned(),
            cause: None,
        };
        let (status, _, err) = concluded(&incomplete, &[]);
        assert_eq!(status, 2);
        assert_eq!(errors(&err)[0]["code"], "gh.response_invalid", "{err}");
    }

    #[test]
    fn a_plan_made_while_a_read_failed_is_an_error_not_a_plan() {
        let planned = Outcome::Planned {
            findings: BTreeSet::new(),
            graph: Graph::default(),
        };
        let (status, out, _) = concluded(&planned, &[]);
        assert_eq!(status, 0, "{out}");
        assert!(out.contains("\"taskalisk.plan\""), "{out}");
        let failed = GhError::CommandFailed {
            source: "gh api x".to_owned(),
            detail: "boom".to_owned(),
        };
        let (status, out, _) = concluded(&planned, &[failed]);
        assert_eq!(status, 2, "{out}");
        assert!(
            !out.contains("\"taskalisk.plan\""),
            "no plan from a failed read: {out}"
        );
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_branch_names_an_issue_by_its_whole_number() {
        assert!(names_issue("task/2-home-two", 2));
        assert!(names_issue("2", 2));
        assert!(!names_issue("task/22-other", 2));
        assert!(!names_issue("v12", 2));
    }

    #[test]
    fn the_command_is_named_found_or_inferred_as_in_1x() {
        assert_eq!(
            command(&strings(&["plan", "--repo", "x"])).0.as_deref(),
            Some("plan")
        );
        let (name, rest, inferred) = command(&strings(&["--repo", "plan", "edit"]));
        assert_eq!((name.as_deref(), inferred), (Some("edit"), false));
        assert_eq!(rest, strings(&["--repo", "plan"]));
        assert_eq!(
            command(&strings(&["--from-github"])).0.as_deref(),
            Some("plan")
        );
        assert!(command(&strings(&["--from-github"])).2);
        assert_eq!(command(&strings(&[])).0.as_deref(), Some("inventory"));
        assert_eq!(command(&strings(&["--help"])).0, None);
    }

    /// A live `plan` writes its build artifacts exactly when its receipt
    /// declares them, and `plan --explain` neither declares nor writes them,
    /// whether it explains or falls back to the plan
    /// (flyingrobots/taskalisk#269). The fallback is reached only by a plan
    /// that is not `ok`, which writes nothing, so the decision is pinned
    /// here rather than by a run.
    #[test]
    fn a_run_writes_build_artifacts_only_when_its_receipt_declares_them() {
        let cwd = Path::new("/");
        for (raw, expected) in [
            (vec!["plan", "--repo", "o/r"], Artifacts::Write),
            (
                vec!["plan", "--repo", "o/r", "--explain", "o/r#1"],
                Artifacts::Skip,
            ),
        ] {
            let arguments = parse(&strings(&raw)).expect("the arguments parse");
            assert_eq!(Artifacts::of(&arguments), expected, "{raw:?}");
            let writes = effects(&arguments, cwd)["writes"].clone();
            let declared = artifacts::WRITES
                .iter()
                .all(|name| writes.as_array().is_some_and(|w| w.contains(&json!(name))));
            assert_eq!(
                declared,
                expected == Artifacts::Write,
                "{raw:?} declares {writes}"
            );
        }
    }

    #[test]
    fn a_capacity_is_a_name_and_a_positive_integer() {
        assert!(capacities(&strings(&["gpu=2"])).is_some_and(|c| c["gpu"] == 2));
        for bad in ["gpu", "gpu=0", "=1", "gpu=-1", "gpu=x", "gpu="] {
            assert_eq!(capacities(&strings(&[bad])), None, "{bad}");
        }
    }

    #[test]
    fn teams_are_listed_once_in_order() {
        let text = "* @o @org/b # @org/c\ndocs/ @org/a @org/b\n";
        assert_eq!(codeowners_teams(text), strings(&["org/b", "org/a"]));
    }

    #[test]
    fn a_path_is_shown_relative_to_the_working_directory() {
        assert_eq!(relative(Path::new("/a/b/c"), Path::new("/a/b")), "c");
        assert_eq!(relative(Path::new("/a/x"), Path::new("/a/b")), "../x");
        assert_eq!(relative(Path::new("/a"), Path::new("/a")), ".");
    }

    #[test]
    fn classify_repo_arg_prefers_an_existing_checkout_directory() {
        let dir = std::env::temp_dir().join(format!(
            "taskalisk-repo-arg-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        let nested = dir.join("flyingrobots").join("wesley-ui");
        std::fs::create_dir_all(&nested).expect("a nested checkout path");

        assert_eq!(
            classify_repo_arg(&dir, None),
            RepoArg::Checkout(dir.clone())
        );
        assert_eq!(
            classify_repo_arg(&dir, Some(".")),
            RepoArg::Checkout(dir.clone())
        );
        assert_eq!(
            classify_repo_arg(&dir, Some("flyingrobots/wesley-ui")),
            RepoArg::Checkout(nested)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classify_repo_arg_takes_owner_name_when_no_checkout_directory_exists() {
        let dir = std::env::temp_dir().join(format!(
            "taskalisk-repo-named-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");

        assert_eq!(
            classify_repo_arg(&dir, Some("flyingrobots/wesley-ui")),
            RepoArg::Named(Repo::parse("flyingrobots/wesley-ui").expect("repo"))
        );
        assert_eq!(
            classify_repo_arg(&dir, Some("FlyingRobots/Wesley-UI")),
            RepoArg::Named(Repo::parse("flyingrobots/wesley-ui").expect("repo"))
        );
        match classify_repo_arg(&dir, Some("not-a-repo")) {
            RepoArg::Checkout(path) => assert_eq!(path, dir.join("not-a-repo")),
            RepoArg::Named(_) => panic!("a bare name is not OWNER/NAME"),
        }
        let resolved = live_home(&dir, Some("flyingrobots/wesley-ui")).expect("named home");
        assert!(resolved.named);
        assert_eq!(resolved.home.to_string(), "flyingrobots/wesley-ui");
        assert_eq!(resolved.dir, dir);
        let err = live_home(&dir, Some("not-a-repo")).expect_err("neither form");
        assert_eq!(err.code(), "gh.command_failed");
        assert!(
            err.to_string()
                .contains("neither an existing checkout directory nor an OWNER/NAME"),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
