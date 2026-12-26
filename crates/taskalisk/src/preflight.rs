//! Read-only executor preflight for live and captured plans.

pub mod portable;
mod preview;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use issue_dag_core::{
    Checkout, Graph, IssueRef, Node, NodeStatus, Observations, Observed, Outcome, PlanningProfile,
    Repo, Worktree, plan_with_profile,
};
use issue_dag_gh::{GhForge, repository_of};
use issue_dag_git::GitRepository;
use serde_json::{Value, json};

use crate::cli::{self, SECRETS, TOOL, VERSION};
use crate::parley::{self, Run, Start, StartupFailure, schema_ref, schemas};
use crate::runner::{DEFAULT_BUILD_OUTPUT, DiskSettings, OperatorSettings, load_operator_settings};
use crate::task_lease::{self, InventoryError};
use crate::{render, task_body};

const COMMAND: &str = "execute";
const RESULT: (&str, &str) = ("taskalisk.preflight", "1.0.0");
const SCHEMA: &str =
    include_str!("../../../skills/taskalisk/schemas/taskalisk.preflight.schema.json");
const ERROR_SCHEMA: &str = include_str!("../schemas/parley.error.schema.json");
const STARTUP_SCHEMA: &str = include_str!("../schemas/parley.startup.failed.schema.json");
const INTENT: &str = "Run taskalisk execute --dry-run --repo . --config-dir DIR from the local checkout. \
    DIR must be outside the checkout and contain settings.toml. \
    The dry run checks the live plan and reports candidates without starting workers. \
    Use execute --preview-body OWNER/REPO#N to review one task and its digest without approving it. Use --approve ISSUE with --approved-body ISSUE=SHA256 to check the reviewed body.";
const PROFILE: PlanningProfile = PlanningProfile::CrossRepositoryPullRequests;

#[derive(Default)]
struct Options {
    repo: Option<PathBuf>,
    config: Option<PathBuf>,
    preview: Option<IssueRef>,
    approvals: BTreeMap<IssueRef, String>,
    approval_requests: BTreeSet<IssueRef>,
    acknowledged: BTreeSet<IssueRef>,
    trust: Vec<String>,
}

fn approval(value: &str) -> Option<(&str, &str)> {
    value.split_once('=').filter(|(_, digest)| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

fn parse(args: &[String]) -> Result<Option<Options>, StartupFailure> {
    if args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--help" | "-h" | "--schema"))
    {
        return Ok(None);
    }
    let mut options = Options::default();
    let mut dry_run = false;
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--dry-run" => {
                dry_run = true;
                continue;
            }
            "--human" | "--humanize" | "--json" => continue,
            "--repo" | "--config-dir" | "--approve" | "--approved-body" | "--ack-unmodeled"
            | "--trust" | "--preview-body" => {}
            _ => return Err(cli::usage(format!("unknown execute option {flag}"))),
        }
        let value = args
            .next()
            .filter(|value| !value.starts_with("--"))
            .ok_or_else(|| cli::usage(format!("give a value for {flag}")))?;
        let issue = |text: &str| {
            IssueRef::parse(text)
                .ok_or_else(|| cli::usage(format!("{flag} needs an owner/repo#N issue")))
        };
        match flag.as_str() {
            "--repo" => options.repo = Some(value.into()),
            "--config-dir" => options.config = Some(value.into()),
            "--preview-body" => {
                if options.preview.replace(issue(value)?).is_some() {
                    return Err(cli::usage("give exactly one --preview-body owner/repo#N"));
                }
            }
            "--ack-unmodeled" => {
                options.acknowledged.insert(issue(value)?);
            }
            "--trust" => options.trust.push(value.clone()),
            "--approve" => {
                if !options.approval_requests.insert(issue(value)?) {
                    return Err(cli::usage("give at most one --approve per issue"));
                }
            }
            "--approved-body" => {
                let (reference, digest) = approval(value)
                    .ok_or_else(|| cli::usage("--approved-body needs owner/repo#N=SHA256"))?;
                if options
                    .approvals
                    .insert(issue(reference)?, digest.to_owned())
                    .is_some()
                {
                    return Err(cli::usage("give at most one --approved-body per issue"));
                }
            }
            _ => {}
        }
    }
    if options.preview.is_some() {
        if dry_run
            || !options.approvals.is_empty()
            || !options.approval_requests.is_empty()
            || !options.acknowledged.is_empty()
        {
            return Err(cli::usage(
                "use --preview-body separately from dry-run, approval and acknowledgement options",
            ));
        }
    } else if !dry_run || options.config.is_none() {
        return Err(cli::usage("give --dry-run and --config-dir DIR"));
    }
    Ok(Some(options))
}

fn effects() -> Value {
    json!({"reads": ["GitHub", "local branches", "local worktrees", "operator settings", "git locks inventory"],
        "writes": [], "network": true, "idempotent": true})
}

pub fn describe(run: &mut Run<'_>, include_errors: bool) {
    let mut effect = effects();
    effect["bookkeeping"] = run.bookkeeping();
    let emits = [
        RESULT,
        preview::RESULT,
        schemas::ERROR,
        schemas::STARTUP_FAILED,
    ];
    run.describe(
        json!({
            "event": "command", "name": COMMAND, "intent": INTENT, "effects": effect,
            "secrets": SECRETS,
            "emits": emits.map(|(id, version)| json!({"id": id, "version": version})),
        }),
        schemas::COMMAND,
    );
    let output = [
        (RESULT, SCHEMA),
        (preview::RESULT, preview::SCHEMA),
        (schemas::ERROR, ERROR_SCHEMA),
        (schemas::STARTUP_FAILED, STARTUP_SCHEMA),
    ];
    for ((id, version), text) in output.into_iter().take(if include_errors { 4 } else { 2 }) {
        let schema = serde_json::from_str::<Value>(text).unwrap_or_default();
        run.describe(
            json!({"event": "schema", "id": id, "version": version, "schema": schema}),
            schemas::SCHEMA,
        );
    }
}

pub fn main(
    args: &[String],
    cwd: &Path,
    secrets: &[String],
    secret_names: Vec<String>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let human = args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--human" | "--humanize"));
    let options = match parse(args) {
        Ok(options) => options,
        Err(error) => return parley::startup_failed(TOOL, VERSION, &error, human, secrets, stderr),
    };
    let target = options
        .as_ref()
        .and_then(|options| options.preview.as_ref());
    let start = Start {
        tool: TOOL,
        v: VERSION,
        command: COMMAND,
        cwd,
        argv: [TOOL, COMMAND]
            .into_iter()
            .map(str::to_owned)
            .chain(args.iter().cloned())
            .collect(),
        resolved: target.map_or_else(
            || json!({"command": COMMAND, "dry_run": options.is_some()}),
            |issue| json!({"command": COMMAND, "preview_body": issue.to_string()}),
        ),
        inputs: Vec::new(),
        effects: target.map_or_else(effects, |_| preview::effects()),
        secrets: secrets.to_vec(),
        secret_names,
        human: human.then_some(preview::prose as parley::Human),
        retention: 50,
    };
    let mut run = match Run::start(start, stdout, stderr) {
        Ok(run) => run,
        Err(error) => return parley::startup_failed(TOOL, VERSION, &error, human, secrets, stderr),
    };
    if let Some(options) = &options {
        let outcome = match target {
            Some(issue) => {
                preview::read(&mut run, cwd, options, issue, secrets).map(|line| run.preview(line))
            }
            None => preflight(&mut run, cwd, options).map(|line| run.result(line)),
        };
        if let Err(failure) = outcome {
            run.error(
                failure.code,
                failure.message.as_ref(),
                failure.remedy,
                Some(false),
                failure.context,
            );
        }
    } else {
        describe(&mut run, true);
    }
    run.end()
}

struct Failure {
    code: &'static str,
    message: Cow<'static, str>,
    remedy: Option<&'static str>,
    context: Option<Value>,
}

impl Failure {
    const fn new(code: &'static str, message: &'static str) -> Self {
        Self {
            code,
            message: Cow::Borrowed(message),
            remedy: None,
            context: None,
        }
    }

    fn published(error: crate::published_scope::ScopeError) -> Self {
        Self {
            code: error.code,
            message: Cow::Owned(error.problem),
            remedy: Some("fix or remove .taskalisk/scope.toml on the default branch, then rerun"),
            context: None,
        }
    }

    fn with(mut self, context: Value) -> Self {
        self.context = Some(context);
        self
    }
}

const PLAN: Failure = Failure::new("preflight.plan", "a successful live plan is required");
const MAIN: Failure = Failure::new(
    "preflight.main",
    "main does not have a verified green check inventory",
);
const SETTINGS: Failure = Failure::new(
    "preflight.settings",
    "operator settings could not be admitted",
);
const SANDBOX: Failure = Failure::new(
    "preflight.sandbox",
    "operator settings do not configure the production sandbox and its GitHub broker",
);
const LOCKS: Failure = Failure::new(
    "preflight.leases",
    "the lock inventory could not be verified",
);
const LOCAL: Failure = Failure::new(
    "preflight.local",
    "local branches and worktrees could not be read",
);
const DISK_BELOW_FLOOR: Failure = Failure::new(
    "preflight.disk",
    "free disk space is below the operator's floor",
);
const DISK_UNMEASURABLE: Failure =
    Failure::new("preflight.disk", "free disk space could not be measured");

fn preflight(run: &mut Run<'_>, cwd: &Path, options: &Options) -> Result<Value, Failure> {
    let repo_dir = cwd.join(options.repo.as_deref().unwrap_or_else(|| Path::new(".")));
    let repository = cli::open_worktree(&repo_dir).map_err(|_| PLAN)?;
    let repo_dir = repository.path();
    let config = cwd.join(options.config.as_deref().ok_or(SETTINGS)?);
    let settings = load_operator_settings(&config, repo_dir).map_err(|_| SETTINGS)?;
    let home = repository_of("gh", &[], repo_dir).map_err(|_| PLAN)?;
    let branches = cli::branch_names(repo_dir).map_err(|_| PLAN)?;
    let mut arguments = cli::Arguments::default();
    arguments.trust.clone_from(&settings.trust);
    arguments.trust.extend(options.trust.iter().cloned());
    let Some(parameters) = cli::live_parameters(run, &arguments, home.clone(), repo_dir) else {
        return Err(PLAN);
    };
    let forge = GhForge::new(home.clone()).current_dir(repo_dir);
    let profile = PROFILE;
    run.step(
        "compile the live backlog",
        "the normal planner admits issue bodies and linked pull requests",
        None,
    );
    let outcome = plan_with_profile(&parameters, &forge, profile).map_err(|_| PLAN)?;
    if !forge.failures().is_empty() {
        return Err(PLAN);
    }
    let observations = forge.observations();
    let mut display = cli::display(forge.shown(), &observations, &parameters, &branches);
    display.profile = profile;
    let lines = render::lines(&parameters, &outcome, Some(&display)).map_err(|_| PLAN)?;
    let plan = lines.first().ok_or(PLAN)?;
    let artifact = plan["artifact_hash"].as_str().ok_or(PLAN)?;
    if plan["ok"] != true || plan["violating_issues"] != 0 {
        return Err(
            PLAN.with(json!({"artifact_hash": artifact, "error_codes": plan["error_codes"]}))
        );
    }
    let Outcome::Planned { graph, .. } = outcome else {
        return Err(PLAN);
    };
    check_unmodeled(&graph, &home, &options.acknowledged, artifact)?;
    run.step(
        "check main and task leases",
        "observe check runs and combined status for the current main commit and read the lease inventory",
        None,
    );
    run.step(
        "record the successful live plan",
        "selections and refusals refer to this plan",
        Some(json!({"artifact_hash": artifact, "planning_profile": profile.id()})),
    );
    let main = forge.green_main().map_err(|_| MAIN)?.ok_or(MAIN)?;
    let leases = leases(repo_dir)?;
    run.step(
        "read local branches and worktrees",
        "report work that exists only here; nothing is deleted, pruned or pushed",
        None,
    );
    let local = local_recovery(&repository, &settings)?;
    let disk = host_disk(run, &settings, repo_dir)?;
    production_sandbox(&settings)
        .map_err(|reason| SANDBOX.with(json!({"reason": reason, "artifact_hash": artifact})))?;
    let batch: Vec<_> = plan["batch"]
        .as_array()
        .ok_or(PLAN)?
        .iter()
        .map(|value| value.as_str().and_then(IssueRef::parse).ok_or(PLAN))
        .collect::<Result<_, _>>()?;
    let selection = select_candidates(
        &graph,
        &observations,
        batch,
        &leases,
        options,
        preferred_agent(&settings)?,
    )?;
    Ok(json!({"event": "preflight", "_schema": schema_ref(RESULT),
        "artifact_hash": artifact, "main_sha": main, "planning_profile": profile.id(),
        "selected": selection.selected, "excluded": selection.excluded,
        "rejected_pull_requests": selection.rejected_pull_requests,
        "ignored_repository_settings": settings.ignored_repository_settings, "sandbox": "configured",
        "unpushed_branches": local.unpushed_branches, "stale_worktrees": local.stale_worktrees,
        "disk": disk, "build_outputs": local.build_outputs}))
}

/// What the home checkout holds locally, read only.
struct LocalReport {
    unpushed_branches: Vec<Value>,
    stale_worktrees: Vec<Value>,
    build_outputs: Vec<Value>,
}

/// The home checkout's work that exists nowhere else
/// (flyingrobots/taskalisk#259): local branches with commits no remote
/// holds, and registered worktrees whose directory or branch is gone; and
/// each worktree's build-output size (flyingrobots/taskalisk#258). Read
/// only; the operator decides what to recover or clean.
fn local_recovery(
    repository: &GitRepository,
    settings: &OperatorSettings,
) -> Result<LocalReport, Failure> {
    let unpushed_branches = repository
        .read_unpushed_branches()
        .map_err(|_| LOCAL)?
        .into_iter()
        .map(|(branch, commits)| json!({"branch": branch, "commits": commits}))
        .collect();
    let branches: BTreeSet<String> = repository
        .read_branch_names()
        .map_err(|_| LOCAL)?
        .into_iter()
        .collect();
    let worktrees = repository.read_worktrees().map_err(|_| LOCAL)?;
    let build_output = settings.disk.as_ref().map_or_else(
        || Path::new(DEFAULT_BUILD_OUTPUT),
        |disk| disk.build_output.as_path(),
    );
    Ok(LocalReport {
        unpushed_branches,
        stale_worktrees: stale_worktrees(&worktrees, &branches),
        build_outputs: build_outputs(&worktrees, build_output)?,
    })
}

/// Each worktree whose directory is missing or whose checked-out branch is
/// not among `branches`, in path order, its path with the home directory as
/// `~`.
fn stale_worktrees(worktrees: &[Worktree], branches: &BTreeSet<String>) -> Vec<Value> {
    let mut stale: Vec<(String, Value)> = worktrees
        .iter()
        .filter_map(|worktree| {
            let branch = match &worktree.checkout {
                Checkout::Branch(name) => Some(name.as_str()),
                Checkout::Detached | Checkout::Bare => None,
            };
            let mut reasons = Vec::new();
            if !worktree.path_exists {
                reasons.push("directory-missing");
            }
            if branch.is_some_and(|name| !branches.contains(name)) {
                reasons.push("branch-missing");
            }
            let path = cli::home_as_tilde(&worktree.path);
            (!reasons.is_empty()).then(|| {
                let row = json!({"path": path, "branch": branch, "reasons": reasons});
                (path, row)
            })
        })
        .collect();
    stale.sort_by(|a, b| a.0.cmp(&b.0));
    stale.into_iter().map(|(_, row)| row).collect()
}

/// The disk floor check, when the operator set a floor.
fn host_disk(
    run: &mut Run<'_>,
    settings: &OperatorSettings,
    worktree: &Path,
) -> Result<Option<Value>, Failure> {
    let Some(disk) = &settings.disk else {
        return Ok(None);
    };
    run.step(
        "measure free disk space",
        "refuse below the operator's floor on the worktree's and build output's volumes",
        None,
    );
    disk_floor(disk, worktree, df_free_bytes).map(Some)
}

/// Free space on the volumes a dispatched build writes to
/// (flyingrobots/taskalisk#258): the home worktree's and its build
/// output's. `free` reads one volume, in bytes, from an existing path; a
/// directory not yet created is measured at its nearest existing ancestor.
/// Refuses when any volume is below the floor or cannot be read.
fn disk_floor(
    disk: &DiskSettings,
    worktree: &Path,
    free: impl Fn(&Path) -> Option<u64>,
) -> Result<Value, Failure> {
    let build_output = worktree.join(&disk.build_output);
    let mut volumes = Vec::new();
    let mut below = false;
    for (role, path) in [("worktree", worktree), ("build-output", &build_output)] {
        let shown = cli::home_as_tilde(&path.to_string_lossy());
        let free_bytes = path
            .ancestors()
            .find(|ancestor| ancestor.exists())
            .and_then(&free)
            .ok_or_else(|| {
                DISK_UNMEASURABLE
                    .with(json!({"reason": "unmeasurable", "role": role, "path": shown}))
            })?;
        let below_floor = free_bytes < disk.min_free_bytes;
        below |= below_floor;
        volumes.push(
            json!({"role": role, "path": shown, "free_bytes": free_bytes,
            "below_floor": below_floor}),
        );
    }
    if below {
        return Err(DISK_BELOW_FLOOR.with(json!({"reason": "below-floor",
            "required_bytes": disk.min_free_bytes, "volumes": volumes})));
    }
    Ok(json!({"required_bytes": disk.min_free_bytes, "volumes": volumes}))
}

/// The free bytes on `path`'s volume, from POSIX `df -P -k`.
fn df_free_bytes(path: &Path) -> Option<u64> {
    let output = Command::new("df")
        .args(["-P", "-k"])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_df(std::str::from_utf8(&output.stdout).ok()?)
}

/// The available bytes from a POSIX `df -P -k` report of one volume: a
/// header and one row whose fields are the file system, total, used and
/// available 1024-byte blocks, the capacity percentage and the mount point.
/// The file system name and the mount point may contain spaces, so the row
/// is read at its capacity field.
fn parse_df(report: &str) -> Option<u64> {
    let mut lines = report.lines().filter(|line| !line.trim().is_empty());
    let header = lines.next()?;
    let row = lines.next()?;
    if lines.next().is_some() || !header.starts_with("Filesystem") {
        return None;
    }
    let fields: Vec<&str> = row.split_whitespace().collect();
    let numeric = |field: &&str| field.parse::<u64>().is_ok();
    let capacity = (4..fields.len()).find(|&index| {
        fields[index]
            .strip_suffix('%')
            .is_some_and(|percent| percent.parse::<u64>().is_ok())
            && fields[index - 3..index].iter().all(numeric)
    })?;
    fields[capacity - 1].parse::<u64>().ok()?.checked_mul(1024)
}

/// The size of each worktree's build output, in bytes, in path order
/// (flyingrobots/taskalisk#258). With a shared absolute build output there
/// is one row, whose `worktree` is null. Only reads: nothing is reclaimed.
fn build_outputs(worktrees: &[Worktree], build_output: &Path) -> Result<Vec<Value>, Failure> {
    let row = |worktree: Option<&str>, path: &Path| -> Result<(String, Value), Failure> {
        let shown = cli::home_as_tilde(&path.to_string_lossy());
        let bytes = directory_bytes(path).map_err(|_| LOCAL)?;
        let value = json!({"worktree": worktree.map(cli::home_as_tilde), "path": shown,
            "bytes": bytes});
        Ok((shown, value))
    };
    let mut rows = if build_output.is_absolute() {
        vec![row(None, build_output)?]
    } else {
        worktrees
            .iter()
            .filter(|worktree| worktree.path_exists && worktree.checkout != Checkout::Bare)
            .map(|worktree| {
                row(
                    Some(&worktree.path),
                    &Path::new(&worktree.path).join(build_output),
                )
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(rows.into_iter().map(|(_, row)| row).collect())
}

/// The bytes of the regular files under `root`, each file counted once
/// however many hard links reach it. Symbolic links are not followed. A
/// missing root, or an entry removed during the walk, counts as nothing.
fn directory_bytes(root: &Path) -> std::io::Result<u64> {
    let mut seen = BTreeSet::new();
    let mut total = 0_u64;
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if metadata.is_dir() {
            let entries = match std::fs::read_dir(&path) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            for entry in entries {
                pending.push(entry?.path());
            }
        } else if metadata.is_file() && seen.insert(file_identity(&metadata, &path)) {
            total = total.saturating_add(metadata.len());
        }
    }
    Ok(total)
}

#[cfg(unix)]
fn file_identity(metadata: &std::fs::Metadata, _: &Path) -> (u64, u64, PathBuf) {
    use std::os::unix::fs::MetadataExt;
    (metadata.dev(), metadata.ino(), PathBuf::new())
}

#[cfg(not(unix))]
fn file_identity(_: &std::fs::Metadata, path: &Path) -> (u64, u64, PathBuf) {
    (0, 0, path.to_path_buf())
}

fn check_unmodeled(
    graph: &Graph,
    home: &Repo,
    acknowledged: &BTreeSet<IssueRef>,
    artifact: &str,
) -> Result<(), Failure> {
    let unnamed = graph.nodes.iter().filter_map(|(issue, node)| {
        (!node.complete && node.opaque && !node.untrusted).then_some(issue)
    });
    let unmodeled: BTreeSet<_> = graph
        .unmodeled
        .iter()
        .chain(unnamed)
        .filter(|issue| Repo::of(issue) == *home && !acknowledged.contains(issue))
        .map(ToString::to_string)
        .collect();
    if !unmodeled.is_empty() {
        return Err(Failure::new(
            "preflight.unmodeled",
            "home issues need frontmatter or explicit acknowledgement",
        )
        .with(json!({"issues": unmodeled, "artifact_hash": artifact})));
    }
    Ok(())
}

struct Selection {
    selected: Vec<Value>,
    excluded: Vec<Value>,
    rejected_pull_requests: Vec<Value>,
}

fn select_candidates(
    graph: &Graph,
    observations: &Observations,
    batch: Vec<IssueRef>,
    leases: &BTreeSet<IssueRef>,
    options: &Options,
    agent: &str,
) -> Result<Selection, Failure> {
    let mut exclusions = BTreeMap::new();
    let mut selected = Vec::new();
    let mut selected_issues = BTreeSet::new();
    for issue in batch {
        let Some(Observed::Value(body)) = observations.bodies.get(&issue) else {
            return Err(PLAN);
        };
        let key = issue.to_string();
        let hash = task_body::approval_digest(&body.text);
        let node = graph.nodes.get(&issue).ok_or(PLAN)?;
        let reason = batch_exclusion(
            node,
            leases.contains(&issue),
            &hash,
            options.approvals.get(&issue).map(String::as_str),
            options.approval_requests.contains(&issue),
        );
        if let Some(reason) = reason {
            let mut excluded = json!({"issue": key, "reason": reason});
            if matches!(
                reason,
                "approval-required" | "approval-digest-required" | "needs-reapproval"
            ) {
                excluded["body_sha256"] = json!(hash);
            }
            exclusions.insert(issue, excluded);
        } else {
            selected_issues.insert(issue);
            selected.push(json!({"issue": key, "agent": agent, "body_sha256": hash}));
        }
    }
    for (issue, node) in graph.nodes.iter().filter(|(_, node)| !node.complete) {
        if selected_issues.contains(issue) {
            continue;
        }
        let reason = nonbatch_exclusion(node, leases.contains(issue), graph.ready.contains(issue));
        exclusions
            .entry(issue.clone())
            .or_insert_with(|| json!({"issue": issue.to_string(), "reason": reason}));
    }
    for (issue, reason) in &graph.untrusted_issue_reasons {
        if !reason.closed {
            exclusions.insert(
                issue.clone(),
                json!({"issue": issue.to_string(), "reason": "untrusted"}),
            );
        }
    }
    for issue in &graph.unmodeled {
        exclusions
            .entry(issue.clone())
            .or_insert_with(|| json!({"issue": issue.to_string(), "reason": "unmodeled"}));
    }
    let rejected_pull_requests: Vec<_> = graph
        .untrusted_pull_request_reasons
        .iter()
        .map(|pull| json!({"repository": pull.repository.to_string(), "number": pull.number}))
        .collect();
    let excluded = exclusions.into_values().collect();
    Ok(Selection {
        selected,
        excluded,
        rejected_pull_requests,
    })
}

fn nonbatch_exclusion(node: &Node, leased: bool, ready: bool) -> &'static str {
    unavailable_for_start(node, leased).unwrap_or(if ready {
        "outside-batch"
    } else {
        "waiting-on-prerequisite"
    })
}

fn batch_exclusion(
    node: &Node,
    leased: bool,
    hash: &str,
    approved: Option<&str>,
    requested: bool,
) -> Option<&'static str> {
    unavailable_for_start(node, leased).or_else(|| match approved {
        None if requested => Some("approval-digest-required"),
        None => Some("approval-required"),
        Some(prior) if prior != hash => Some("needs-reapproval"),
        Some(_) => None,
    })
}

const fn unavailable_for_start(node: &Node, leased: bool) -> Option<&'static str> {
    if node.untrusted {
        Some("untrusted")
    } else if node.opaque {
        Some("unmodeled")
    } else if leased {
        Some("in-flight")
    } else {
        match node.status {
            Some(NodeStatus::Wip) => Some("stalled"),
            Some(NodeStatus::InReview) => Some("in-review"),
            Some(NodeStatus::InProgress) => Some("in-progress"),
            Some(NodeStatus::Parked) => Some("parked"),
            Some(NodeStatus::Blocked) => Some("blocked"),
            Some(NodeStatus::Open) | None => None,
        }
    }
}

/// Check that the operator configured the production sandbox from #13 and the
/// GitHub App broker that issues its scoped credentials (C8, C14). A dry run
/// creates no task checkout, so the runner verifies the sandbox against each
/// checkout at launch (#10).
const fn production_sandbox(settings: &OperatorSettings) -> Result<(), &'static str> {
    if settings.seatbelt.is_none() {
        Err("sandbox-not-configured")
    } else if settings.github_broker.is_none() {
        Err("broker-not-configured")
    } else if cfg!(target_os = "macos") {
        Ok(())
    } else {
        Err("platform-unsupported")
    }
}

fn preferred_agent(settings: &OperatorSettings) -> Result<&str, Failure> {
    settings
        .agents
        .first()
        .map(|agent| agent.name.as_str())
        .ok_or(SETTINGS)
}

/// The live task leases. The key is read with [`task_lease`], the same
/// function the reservation writes it with: a live lease under any other
/// spelling of a task, or a store missing after a lease was taken from it,
/// refuses dispatch (flyingrobots/taskalisk#10).
fn leases(repo: &Path) -> Result<BTreeSet<IssueRef>, Failure> {
    let output = Command::new("git")
        .args(["locks", "list", "--no-init"])
        .current_dir(repo)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| LOCKS)?;
    task_lease::inventory(output.status.code(), &output.stdout, &output.stderr).map_err(|error| {
        let reason = match error {
            InventoryError::Unreadable => "unreadable",
            InventoryError::NonCanonical(_) => "non-canonical-lease",
            InventoryError::StoreMissingAfterLease(_) => "store-missing-after-lease",
        };
        LOCKS.with(json!({"reason": reason}))
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use issue_dag_core::{Checkout, Worktree};
    use serde_json::json;

    use super::{parse_df, stale_worktrees};

    fn worktree(path: &str, exists: bool, checkout: Checkout) -> Worktree {
        Worktree {
            path: path.to_owned(),
            path_exists: exists,
            head: None,
            checkout,
            locked: false,
            prunable: !exists,
            dirty: None,
        }
    }

    // flyingrobots/taskalisk#259: a healthy worktree is not reported; a
    // detached one reports no branch; one can be missing on both counts.
    #[test]
    fn reports_missing_directories_and_branches_in_path_order() {
        let branches: BTreeSet<String> = ["main".to_owned()].into();
        let worktrees = [
            worktree("/w/main", true, Checkout::Branch("main".to_owned())),
            worktree("/w/z-both", false, Checkout::Branch("gone".to_owned())),
            worktree("/w/detached", false, Checkout::Detached),
            worktree("/w/bare", true, Checkout::Bare),
        ];
        assert_eq!(
            json!(stale_worktrees(&worktrees, &branches)),
            json!([
                {"path": "/w/detached", "branch": null, "reasons": ["directory-missing"]},
                {"path": "/w/z-both", "branch": "gone",
                    "reasons": ["directory-missing", "branch-missing"]},
            ])
        );
    }

    // flyingrobots/taskalisk#258: the available column is read at the
    // capacity field, so a file system or mount point with spaces still
    // parses; anything else is no reading at all.
    #[test]
    fn reads_available_kibibytes_from_a_posix_df_report() {
        let header = "Filesystem 1024-blocks Used Available Capacity Mounted on\n";
        for (row, expected) in [
            ("/dev/disk3s1 976490576 51 2048 3% /\n", Some(2048 * 1024)),
            (
                "map auto_home 0 0 0 100% /System/Volumes/Data/home\n",
                Some(0),
            ),
            (
                "/dev/a 10 1 7 13% /Volumes/build output 2\n",
                Some(7 * 1024),
            ),
            ("/dev/a 10 1 seven 13% /\n", None),
            ("/dev/a 10 1 7 /\n", None),
            ("/dev/a 10 1 18446744073709551615 1% /\n", None),
            ("/dev/a 10 1 7 1% /\n/dev/b 10 1 9 1% /b\n", None),
            ("", None),
        ] {
            assert_eq!(parse_df(&format!("{header}{row}")), expected, "{row:?}");
        }
        assert_eq!(parse_df("/dev/a 10 1 7 1% /\n"), None);
    }
}
