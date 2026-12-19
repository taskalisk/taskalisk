//! `taskalisk gate OWNER/REPO#N`: the merge-gate inputs of one pull request,
//! every one observed at its exact head (flyingrobots/taskalisk#256).
//!
//! The command reads and reports; it never merges and never authorizes a
//! merge. The review decision comes from a review receipt pinned to a head
//! SHA ([`receipt`]), never from prose, and counts only when its author has
//! write permission or is named with `--trust` (threat model C1, T03), and
//! never when it was edited or is hidden. CI is judged on the latest run of
//! each check, and is not trusted for a head in another repository (C13). The
//! head is read again after every other read; a head that moved is an
//! error, because the inputs then belong to no single head.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

use issue_dag_core::{Actor, Identity, IssueRef, Repo};
use issue_dag_gh::{CheckKind, CheckState, GhError, GhForge, HeadCheck, PullRequestGate};
use serde_json::{Value, json};

use crate::cli::{self, SECRETS, TOOL, VERSION};
use crate::human;
use crate::parley::{self, Run, Start, StartupFailure, schema_ref, schemas};

pub mod receipt;

pub use receipt::Receipt;

pub const COMMAND: &str = "gate";
const RESULT: (&str, &str) = ("taskalisk.merge_gate", "1.0.0");
const SCHEMA: &str =
    include_str!("../../../skills/taskalisk/schemas/taskalisk.merge_gate.schema.json");
pub const RECEIPT_SCHEMA: &str =
    include_str!("../../../skills/taskalisk/schemas/taskalisk.review_receipt.schema.json");
pub const RECEIPT_SCHEMA_1_1: &str =
    include_str!("../../../skills/taskalisk/schemas/taskalisk.review_receipt.v1.1.0.schema.json");
const ERROR_SCHEMA: &str = include_str!("../schemas/parley.error.schema.json");
const STARTUP_SCHEMA: &str = include_str!("../schemas/parley.startup.failed.schema.json");
const INTENT: &str = "Report the merge-gate inputs of one pull request at its exact head: the review receipt for that head, unresolved threads, open review requests, checks, mergeability and whether CI ran. Evidence, never authorization to merge";

/// The permissions that trust a receipt's author (threat model C1).
const TRUSTED_PERMISSIONS: [&str; 3] = ["write", "maintain", "admin"];

pub struct Request {
    pub pull_request: IssueRef,
    pub trust: Vec<String>,
}

fn parse(args: &[String]) -> Result<Option<Request>, StartupFailure> {
    let usage = |problem: String| StartupFailure {
        code: "startup.arguments_invalid",
        problem,
        remedy: "use taskalisk gate OWNER/REPO#N [--trust LOGIN]".into(),
    };
    let (mut reference, mut trust) = (None, Vec::new());
    let (mut help, mut json, mut human) = (false, false, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (flag, inline) = cli::split(arg);
        match flag {
            "--help" | "-h" | "--json" | "--human" | "--humanize" if inline.is_none() => {
                help |= matches!(flag, "--help" | "-h");
                json |= flag == "--json";
                human |= matches!(flag, "--human" | "--humanize");
            }
            "--trust" => {
                let login = inline
                    .or_else(|| args.next().map(String::as_str))
                    .filter(|value| !value.is_empty() && !value.starts_with("--"))
                    .ok_or_else(|| usage("--trust expects a login".into()))?;
                trust.push(login.to_ascii_lowercase());
            }
            _ if !arg.starts_with('-') => {
                if reference.replace(arg.as_str()).is_some() {
                    return Err(usage("give one pull request".into()));
                }
            }
            _ => return Err(usage(format!("unrecognized gate argument {arg}"))),
        }
    }
    if json && human {
        return Err(usage("--json and --human contradict each other".into()));
    }
    if help {
        return Ok(None);
    }
    let text = reference.ok_or_else(|| usage("give the pull request as OWNER/REPO#N".into()))?;
    let pull_request = IssueRef::parse(text)
        .ok_or_else(|| usage(format!("{text} is not an OWNER/REPO#N pull request")))?;
    Ok(Some(Request {
        pull_request,
        trust,
    }))
}

fn effects() -> Value {
    json!({"reads": ["GitHub"], "writes": [], "network": true, "idempotent": true})
}

pub fn describe(run: &mut Run<'_>, include_errors: bool) {
    let mut effect = effects();
    effect["bookkeeping"] = run.bookkeeping();
    let emits = [RESULT, schemas::ERROR, schemas::STARTUP_FAILED];
    run.describe(
        json!({
            "event": "command", "name": COMMAND, "intent": INTENT, "effects": effect,
            "secrets": SECRETS,
            "emits": emits.map(|(id, version)| json!({"id": id, "version": version})),
        }),
        schemas::COMMAND,
    );
    let receipt = ("taskalisk.review_receipt", "1.0.0");
    let output = [
        (RESULT, SCHEMA),
        (receipt, RECEIPT_SCHEMA),
        ((receipt.0, "1.1.0"), RECEIPT_SCHEMA_1_1),
        (schemas::ERROR, ERROR_SCHEMA),
        (schemas::STARTUP_FAILED, STARTUP_SCHEMA),
    ];
    for ((id, version), text) in output.into_iter().take(if include_errors { 5 } else { 3 }) {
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
    let request = match parse(args) {
        Ok(request) => request,
        Err(error) => return parley::startup_failed(TOOL, VERSION, &error, human, secrets, stderr),
    };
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
        resolved: request.as_ref().map_or_else(
            || json!({"discovery": "help", "command": COMMAND}),
            |r| {
                json!({"command": COMMAND, "question": {
                    "pull_request": r.pull_request.to_string(), "trust": r.trust,
                }})
            },
        ),
        inputs: Vec::new(),
        effects: effects(),
        secrets: secrets.to_vec(),
        secret_names,
        human: human.then_some(human::render as parley::Human),
        retention: 50,
    };
    let mut run = match Run::start(start, stdout, stderr) {
        Ok(run) => run,
        Err(error) => return parley::startup_failed(TOOL, VERSION, &error, human, secrets, stderr),
    };
    match request {
        Some(request) => gate(&mut run, &request),
        None => describe(&mut run, true),
    }
    run.end()
}

fn gate(run: &mut Run<'_>, request: &Request) {
    let reference = &request.pull_request;
    let forge = GhForge::new(Repo::of(reference));
    let number = u64::from(reference.number());
    run.step(
        "read the pull request's merge-gate inputs",
        "one query reads the head, author, threads and review requests; further queries read the comments page by page and the head commit's checks by SHA; the base branch's rulesets and classic protection name the required checks",
        Some(json!({"pull_request": reference.to_string()})),
    );
    let observed = match forge.pull_request_gate(number) {
        Ok(observed) => observed,
        Err(error) => return failed(run, &error),
    };
    let review = match review(&forge, request, &observed, None) {
        Ok(review) => review,
        Err(error) => return failed(run, &error),
    };
    run.step(
        "read the head again",
        "every input must belong to one head; a head that moved during the read is reported, not a gate",
        Some(json!({"head": observed.head})),
    );
    match forge.pull_request_head(number) {
        Ok(head) if head == observed.head => {}
        Ok(head) => {
            return run.error(
                "gate.head_moved",
                &format!(
                    "the head of {reference} moved from {} to {head} during the read",
                    observed.head
                ),
                Some("run taskalisk gate again; nothing was reported for either head"),
                Some(true),
                Some(json!({"pull_request": reference.to_string(), "read": observed.head, "now": head})),
            );
        }
        Err(error) => return failed(run, &error),
    }
    run.result(line(reference, &observed, review));
}

pub fn failed(run: &mut Run<'_>, error: &GhError) {
    if let GhError::ListLimitReached { source, limit } = error {
        return run.error(
            error.code(),
            &cli::one_sentence(&format!(
                "{source}: the list is longer than the {limit} the gate reads; nothing was reported from a partial read"
            )),
            Some("read this pull request's gate by hand; the command reports only complete lists"),
            Some(false),
            Some(json!({"source": source, "limit": limit, "phase": "discovery"})),
        );
    }
    cli::Failure::gh(error).report(run);
}

/// Whether the author of a receipt is trusted: named with `--trust`, or,
/// for a person, holding write permission or more. A bot is trusted only
/// when named (`NAME[bot]` or `app/NAME`, rule AD4), and a deleted account
/// never.
pub struct Trust<'a> {
    source: &'a dyn Permissions,
    allowlist: Vec<Identity>,
    permissions: BTreeMap<String, bool>,
}

/// Where a login's permission on the repository is read: GitHub, or a
/// recording of it (flyingrobots/taskalisk#316).
pub trait Permissions {
    /// The permission of `login`, `None` when it is not a collaborator.
    ///
    /// # Errors
    /// The failed read.
    fn permission(&self, login: &str) -> Result<Option<String>, GhError>;
}

impl Permissions for GhForge {
    fn permission(&self, login: &str) -> Result<Option<String>, GhError> {
        self.collaborator_permission(login)
    }
}

pub fn identity(login: &str, bot: bool) -> Identity {
    Identity::of(&Actor {
        login: login.to_owned(),
        actor_type: if bot { "Bot" } else { "User" }.to_owned(),
    })
}

impl<'a> Trust<'a> {
    /// Trust that reads permissions from `source` and names `trust`
    /// (`--trust` entries).
    pub fn new(source: &'a dyn Permissions, trust: &[String]) -> Self {
        Self {
            source,
            allowlist: trust
                .iter()
                .map(|entry| Identity::of_entry(entry))
                .collect(),
            permissions: BTreeMap::new(),
        }
    }

    /// Whether `author` is trusted.
    ///
    /// # Errors
    /// A failed permission read.
    pub fn trusted(&mut self, author: Option<&str>, bot: bool) -> Result<bool, GhError> {
        let Some(login) = author else {
            return Ok(false);
        };
        let who = identity(login, bot);
        if self.allowlist.contains(&who) {
            return Ok(true);
        }
        if who.bot {
            return Ok(false);
        }
        if let Some(known) = self.permissions.get(&who.name) {
            return Ok(*known);
        }
        let permission = self.source.permission(login)?;
        let known = permission.is_some_and(|p| TRUSTED_PERMISSIONS.contains(&p.as_str()));
        self.permissions.insert(who.name, known);
        Ok(known)
    }
}

/// The receipt reported: its content, its author's login, and whether that
/// author is a bot.
pub type Chosen = (Receipt, String, bool);

pub struct Review {
    pub status: &'static str,
    pub receipt: Option<Chosen>,
    untrusted: u64,
    malformed: u64,
    hidden: u64,
    edited: u64,
}

/// The review: of the receipts that are shown, unedited, well formed and by
/// a trusted author, the latest for the head, else the latest. When a
/// trusted author posted a marker comment after that receipt which cannot
/// be read as a decision (hidden, malformed or edited), the review is
/// `unsettled`: that comment may hold a newer decision, so the older one is
/// not reported. Such a comment from an untrusted author changes nothing.
/// With `only`, every other author's comments are skipped: the review of
/// one required reviewer (flyingrobots/taskalisk#313).
pub fn review(
    forge: &GhForge,
    request: &Request,
    observed: &PullRequestGate,
    only: Option<&Identity>,
) -> Result<Review, GhError> {
    let mut trust = Trust::new(forge, &request.trust);
    let (mut untrusted, mut malformed, mut hidden, mut edited) = (0, 0, 0, 0);
    let mut trusted: Vec<(usize, Chosen)> = Vec::new();
    let mut unreadable = Vec::new();
    for (index, comment) in observed.comments.iter().enumerate() {
        if let Some(who) = only {
            let author = comment.author.as_deref().map(|l| identity(l, comment.bot));
            if author.as_ref() != Some(who) {
                continue;
            }
        }
        let parsed = receipt::parse(&comment.body, &request.pull_request);
        if parsed == receipt::Parsed::NotReceipt {
            continue;
        }
        if comment.hidden {
            hidden += 1;
            unreadable.push((index, comment));
            continue;
        }
        let receipt::Parsed::Receipt(found) = parsed else {
            malformed += 1;
            unreadable.push((index, comment));
            continue;
        };
        if comment.edited {
            edited += 1;
            unreadable.push((index, comment));
        } else if trust.trusted(comment.author.as_deref(), comment.bot)? {
            let author = comment.author.clone().unwrap_or_default();
            trusted.push((index, (found, author, comment.bot)));
        } else {
            untrusted += 1;
        }
    }
    let current = trusted
        .iter()
        .rposition(|(_, (found, _, _))| found.head == observed.head);
    let (mut status, mut chosen) = match current {
        Some(index) => ("current", Some(trusted.swap_remove(index))),
        None => trusted
            .pop()
            .map_or(("missing", None), |latest| ("stale", Some(latest))),
    };
    if let Some((at, _)) = chosen {
        for (index, comment) in unreadable {
            if index > at && trust.trusted(comment.author.as_deref(), comment.bot)? {
                (status, chosen) = ("unsettled", None);
                break;
            }
        }
    }
    let chosen = chosen.map(|(_, receipt)| receipt);
    Ok(Review {
        status,
        receipt: chosen,
        untrusted,
        malformed,
        hidden,
        edited,
    })
}

const fn state_word(state: CheckState) -> &'static str {
    match state {
        CheckState::Passed => "passed",
        CheckState::Pending => "pending",
        CheckState::Failed => "failed",
    }
}

fn is_required(required: &BTreeSet<(String, Option<u64>)>, check: &HeadCheck) -> bool {
    required
        .iter()
        .any(|(name, app)| *name == check.name && (app.is_none() || *app == check.app))
}

/// The latest run of each check (by kind, name and app), in the order
/// GitHub first listed each check, carrying the check's state. A run is
/// later when it started later. A run that has not started (pending, with
/// no start time) is later than any that has. Runs equally late are all
/// latest, and the worst of their states is the check's. A completed run
/// with no start time cannot be ordered: it is never chosen over another
/// run, but its state still counts, so it can only make the check worse
/// (fail closed, flyingrobots/taskalisk#454).
pub fn latest(checks: &[HeadCheck]) -> Vec<HeadCheck> {
    let mut groups: Vec<Vec<&HeadCheck>> = Vec::new();
    for run in checks {
        let same = groups.iter_mut().find(|group| {
            let c = group[0];
            c.kind == run.kind && c.name == run.name && c.app == run.app
        });
        match same {
            None => groups.push(vec![run]),
            Some(group) => group.push(run),
        }
    }
    groups.into_iter().map(|runs| chosen(&runs)).collect()
}

/// One check's latest run, from all its `runs` (at least one).
fn chosen(runs: &[&HeadCheck]) -> HeadCheck {
    let not_started: Vec<&HeadCheck> = runs
        .iter()
        .copied()
        .filter(|run| run.at.is_none() && run.state == CheckState::Pending)
        .collect();
    let unordered = runs
        .iter()
        .copied()
        .filter(|run| run.at.is_none() && run.state != CheckState::Pending);
    let latest = if not_started.is_empty() {
        let last = runs.iter().filter_map(|run| run.at.as_ref()).max();
        runs.iter()
            .copied()
            .filter(|run| last.is_some() && run.at.as_ref() == last)
            .collect()
    } else {
        not_started
    };
    let representative = latest.last().copied().unwrap_or(runs[runs.len() - 1]);
    let state = latest
        .iter()
        .copied()
        .chain(unordered)
        .map(|run| run.state)
        .max()
        .unwrap_or(representative.state);
    HeadCheck {
        state,
        ..representative.clone()
    }
}

/// CI at the head, from the latest run of each check. The gating checks are
/// the required ones, or, when the base branch requires none, every check
/// run: a commit status alone never makes CI pass (fail closed). `not_started`
/// when no gating check reported; otherwise the worst gating state, a
/// required check with no report counting as pending.
fn ci(observed: &PullRequestGate, checks: &[HeadCheck], missing: &[String]) -> &'static str {
    let gating: Vec<CheckState> = checks
        .iter()
        .filter(|check| {
            if observed.required.is_empty() {
                check.kind == CheckKind::CheckRun
            } else {
                is_required(&observed.required, check)
            }
        })
        .map(|check| check.state)
        .collect();
    if gating.is_empty() {
        return "not_started";
    }
    let missing = missing.iter().map(|_| CheckState::Pending);
    match gating.into_iter().chain(missing).max() {
        Some(CheckState::Failed) => "failed",
        Some(CheckState::Pending) => "pending",
        Some(CheckState::Passed) | None => "passed",
    }
}

pub fn line(reference: &IssueRef, observed: &PullRequestGate, review: Review) -> Value {
    let runs = latest(&observed.checks);
    let missing: Vec<String> = observed
        .required
        .iter()
        .filter(|(name, app)| {
            !runs
                .iter()
                .any(|check| check.name == *name && (app.is_none() || *app == check.app))
        })
        .map(|(name, _)| name.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let checks: Vec<Value> = runs
        .iter()
        .map(|check| {
            json!({
                "name": check.name,
                "kind": match check.kind {
                    CheckKind::CheckRun => "check_run",
                    CheckKind::Status => "status",
                },
                "required": is_required(&observed.required, check),
                "state": state_word(check.state),
            })
        })
        .collect();
    let author = observed
        .author
        .as_deref()
        .map(|login| identity(login, login.ends_with("[bot]")));
    let self_receipt = review
        .receipt
        .as_ref()
        .is_some_and(|(_, login, bot)| author.as_ref() == Some(&identity(login, *bot)));
    let (decision, receipt_head, reviewer) = review.receipt.map_or(
        (Value::Null, Value::Null, Value::Null),
        |(found, login, _)| (json!(found.decision), json!(found.head), json!(login)),
    );
    json!({
        "event": "merge_gate",
        "pull_request": reference.to_string(),
        "pull_request_author": observed.author,
        "head": observed.head,
        "base": observed.base,
        "state": observed.state.to_ascii_lowercase(),
        "draft": observed.draft,
        "cross_repository": observed.cross_repository,
        "ci_trusted": !observed.cross_repository,
        "authorizes_merge": false,
        "review": {
            "status": review.status,
            "decision": decision,
            "receipt_head": receipt_head,
            "reviewer": reviewer,
            "self_receipt": self_receipt,
            "untrusted_receipts": review.untrusted,
            "malformed_receipts": review.malformed,
            "hidden_receipts": review.hidden,
            "edited_receipts": review.edited,
        },
        "unresolved_threads": observed.unresolved_threads,
        "open_review_requests": observed.open_review_requests,
        "mergeable": observed.mergeable.to_ascii_lowercase(),
        "ci": ci(observed, &runs, &missing),
        "checks": checks,
        "required_missing": missing,
        "_schema": schema_ref(RESULT),
    })
}

/// The result line as prose.
pub fn prose(line: &Value) -> String {
    let hs = human::hs;
    let review = &line["review"];
    let decision = match review["status"].as_str() {
        Some("missing") => "no trusted review receipt".to_owned(),
        Some("unsettled") => {
            "unsettled: a trusted reviewer's later receipt cannot be read".to_owned()
        }
        _ => format!(
            "{} {} by {} for {}",
            hs(&review["status"]),
            hs(&review["decision"]),
            hs(&review["reviewer"]),
            hs(&review["receipt_head"]),
        ),
    };
    let missing: Vec<String> = line["required_missing"]
        .as_array()
        .into_iter()
        .flatten()
        .map(hs)
        .collect();
    format!(
        "Merge gate of {} at {} (evidence, not authorization): review {decision}; {} unresolved threads; {} open review requests; {}; ci {}{}; required checks missing: {}.",
        hs(&line["pull_request"]),
        hs(&line["head"]),
        hs(&line["unresolved_threads"]),
        hs(&line["open_review_requests"]),
        hs(&line["mergeable"]),
        hs(&line["ci"]),
        if line["ci_trusted"] == false {
            " (not counted: the head is in another repository)"
        } else {
            ""
        },
        if missing.is_empty() {
            "none".to_owned()
        } else {
            missing.join(", ")
        },
    )
}
