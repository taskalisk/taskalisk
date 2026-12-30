//! Preview and create one issue, then bind its Taskalisk self ID, with
//! optional read-only repository issue inventory preflight and replay
//! (`taskalisk/taskalisk#663`).

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as _, Write};
use std::path::{Path, PathBuf};

use issue_dag_core::{
    CreateFailure, DEFAULT_INVENTORY_MAX_PAGES, DEFAULT_INVENTORY_PAGE_SIZE, DraftSuggestionInput,
    ForgeWrite, InventoryLimits, IssueRef, MAX_INVENTORY_PAGES, Observed, Parameters, ReadScope,
    Repo, TRUST_POLICY, TaskDraft, TrustParameters, compile_inventory, suggest_for_draft,
    writer_admitted_in,
};
use issue_dag_gh::GhForge;
use serde_json::{Value, json};

use crate::cli::{TOOL, VERSION, usage};
use crate::parley::{self, Run, Start, StartupFailure, schemas};
use crate::{human, render, sha256};

pub mod inventory;
mod suggestions;

const COMMAND: &str = "create";
const GITHUB_HOST: &str = "github.com";
const DESCRIBED: [((&str, &str), &str); 5] = [
    (
        ("taskalisk.create", "1.0.0"),
        include_str!("../../../skills/taskalisk/schemas/taskalisk.create.schema.json"),
    ),
    (
        ("taskalisk.create_inventory", "1.0.0"),
        include_str!("../../../skills/taskalisk/schemas/taskalisk.create_inventory.schema.json"),
    ),
    (
        ("taskalisk.create_suggestions", "1.0.0"),
        include_str!("../../../skills/taskalisk/schemas/taskalisk.create_suggestions.schema.json"),
    ),
    (
        schemas::ERROR,
        include_str!("../schemas/parley.error.schema.json"),
    ),
    (
        schemas::STARTUP_FAILED,
        include_str!("../schemas/parley.startup.failed.schema.json"),
    ),
];
const INTENT: &str = "Preview with --repo OWNER/REPO --title TITLE --body-file FILE (optionally collecting read-only repository issue evidence with --collect-inventory [--max-pages N] [--capture-inventory FILE] or replaying --from-inventory FILE), then give the exact preview's --approve DIGEST to create and complete one task.";
const MAX_DRAFT: u64 = 1024 * 1024;

#[derive(Clone, Debug)]
enum InventoryMode {
    None,
    Live {
        limits: InventoryLimits,
        capture: Option<PathBuf>,
    },
    Replay {
        path: PathBuf,
    },
}

struct Request {
    repo: Repo,
    title: String,
    file: PathBuf,
    approval: Option<String>,
    inventory: InventoryMode,
}

enum Mode {
    Help,
    Create(Request),
}

/// These options consume the next token even when it starts with a dash.
pub fn takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "--repo"
            | "--title"
            | "--body-file"
            | "--approve"
            | "--capture-inventory"
            | "--from-inventory"
            | "--max-pages"
    )
}

fn parse(args: &[String], cwd: &Path) -> Result<(Mode, bool), StartupFailure> {
    let (mut help, mut render_human, mut collect_inventory) = (false, false, false);
    let mut values = BTreeMap::new();
    let mut args = args.iter();
    while let Some(flag) = args.next().map(String::as_str) {
        match flag {
            "--help" | "-h" => help = true,
            "--human" => render_human = true,
            "--collect-inventory" => {
                if collect_inventory {
                    return Err(usage("give --collect-inventory once"));
                }
                collect_inventory = true;
            }
            _ if takes_value(flag) => {
                let value = args
                    .next()
                    .ok_or_else(|| usage(format!("{flag} expects a value")))?;
                if values.insert(flag, value).is_some() {
                    return Err(usage(format!("give {flag} once")));
                }
            }
            _ => return Err(usage(format!("unrecognized argument {flag} for create"))),
        }
    }
    if help {
        return Ok((Mode::Help, render_human));
    }
    let value = |arg| {
        values
            .get(arg)
            .copied()
            .ok_or_else(|| usage(format!("create requires {arg}")))
    };
    let repo = Repo::parse(value("--repo")?).ok_or_else(|| usage("--repo expects OWNER/REPO"))?;
    let inventory = parse_inventory_mode(collect_inventory, &values, cwd)?;
    let request = Request {
        repo,
        title: value("--title")?.clone(),
        file: cwd.join(value("--body-file")?),
        approval: values.get("--approve").map(|val| (*val).clone()),
        inventory,
    };
    Ok((Mode::Create(request), render_human))
}

fn parse_inventory_mode(
    collect_inventory: bool,
    values: &BTreeMap<&str, &String>,
    cwd: &Path,
) -> Result<InventoryMode, StartupFailure> {
    let capture_raw = values.get("--capture-inventory").copied();
    let from_raw = values.get("--from-inventory").copied();
    let max_pages_raw = values.get("--max-pages").copied();

    if collect_inventory && from_raw.is_some() {
        return Err(usage(
            "--collect-inventory and --from-inventory are mutually exclusive",
        ));
    }
    if capture_raw.is_some() && !collect_inventory {
        return Err(usage("--capture-inventory requires --collect-inventory"));
    }
    if max_pages_raw.is_some() && !collect_inventory {
        return Err(usage("--max-pages requires --collect-inventory"));
    }
    if let Some(from_file) = from_raw {
        if from_file.trim().is_empty() {
            return Err(usage("--from-inventory expects a non-empty file path"));
        }
        return Ok(InventoryMode::Replay {
            path: cwd.join(from_file),
        });
    }
    if collect_inventory {
        let max_pages = match max_pages_raw {
            None => DEFAULT_INVENTORY_MAX_PAGES,
            Some(raw) => raw
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=MAX_INVENTORY_PAGES).contains(n))
                .ok_or_else(|| {
                    usage(format!(
                        "--max-pages expects a whole number from 1 to {MAX_INVENTORY_PAGES}"
                    ))
                })?,
        };
        let limits = InventoryLimits::new(DEFAULT_INVENTORY_PAGE_SIZE, max_pages)
            .map_err(|err| usage(err.to_string()))?;
        let capture = match capture_raw {
            None => None,
            Some(file) if file.trim().is_empty() => {
                return Err(usage("--capture-inventory expects a non-empty file path"));
            }
            Some(file) => Some(cwd.join(file)),
        };
        return Ok(InventoryMode::Live { limits, capture });
    }
    Ok(InventoryMode::None)
}

fn plain_effects(input: Option<&str>, apply: bool) -> Value {
    let mut reads: Vec<&str> = input.into_iter().collect();
    let mut writes = Vec::new();
    if apply {
        reads.extend([
            "github:authenticated account and repository permissions",
            "github:new issue body",
        ]);
        writes.extend(["github:new issue", "github:new issue body"]);
    }
    json!({"reads": reads, "writes": writes, "network": apply, "idempotent": !apply})
}

fn request_effects(draft_rel: &str, request: &Request, cwd: &Path) -> Value {
    match &request.inventory {
        InventoryMode::None => plain_effects(Some(draft_rel), request.approval.is_some()),
        InventoryMode::Live { capture, .. } => {
            let reads = vec![
                draft_rel.to_owned(),
                "github:repository metadata".to_owned(),
                "github:repository issues".to_owned(),
            ];
            let writes: Vec<String> = capture
                .as_ref()
                .map(|path| crate::cli::relative(path, cwd))
                .into_iter()
                .collect();
            json!({
                "reads": reads,
                "writes": writes,
                "network": true,
                "idempotent": writes.is_empty(),
            })
        }
        InventoryMode::Replay { path } => {
            let inv_rel = crate::cli::relative(path, cwd);
            json!({
                "reads": [draft_rel, inv_rel],
                "writes": [],
                "network": false,
                "idempotent": true,
            })
        }
    }
}

pub fn describe(run: &mut Run<'_>, schemas_requested: bool) {
    let mut effects = json!({
        "reads": [
            "body file",
            "github:authenticated account and repository permissions",
            "github:new issue body",
            "github:repository metadata (with --collect-inventory)",
            "github:repository issues (with --collect-inventory)",
            "inventory capture file (with --from-inventory)",
        ],
        "writes": [
            "github:new issue",
            "github:new issue body",
            "inventory capture file (with --capture-inventory)",
        ],
        "network": true,
        "idempotent": false,
    });
    effects["bookkeeping"] = run.bookkeeping();
    run.describe(
        json!({
            "event": "command", "name": COMMAND, "intent": INTENT, "effects": effects,
            "secrets": crate::cli::SECRETS,
            "emits": DESCRIBED.iter().map(|((id, version), _)| {
                json!({"id": id, "version": version})
            }).collect::<Vec<_>>()
        }),
        schemas::COMMAND,
    );
    if schemas_requested {
        for ((id, version), schema) in DESCRIBED {
            run.describe(
                json!({
                    "event": "schema", "id": id, "version": version,
                    "schema": serde_json::from_str::<Value>(schema).expect("embedded schema")
                }),
                schemas::SCHEMA,
            );
        }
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
    let human_asked = args.iter().any(|flag| flag == "--human");
    let (mode, render_human) = match parse(args, cwd) {
        Ok(request) => request,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, human_asked, secrets, stderr);
        }
    };
    if let Some(failure) = check_secret_paths(&mode, cwd, secrets) {
        return parley::startup_failed(TOOL, VERSION, &failure, human_asked, secrets, stderr);
    }
    let (resolved, effects, inputs, protected_paths) = plan_run_start(&mode, cwd);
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
        resolved,
        effects,
        inputs,
        secrets: secrets.to_vec(),
        secret_names,
        human: render_human.then_some(prose as parley::Human),
        retention: 50,
    };
    let path_refs: Vec<&Path> = protected_paths.iter().map(PathBuf::as_path).collect();
    let mut run = match Run::start_with_inputs(start, stdout, stderr, &path_refs) {
        Ok(run) => run,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, human_asked, secrets, stderr);
        }
    };
    match mode {
        Mode::Help => describe(&mut run, true),
        Mode::Create(request) => execute(&mut run, &request, cwd, secrets),
    }
    run.end()
}

fn check_secret_paths(mode: &Mode, cwd: &Path, secrets: &[String]) -> Option<StartupFailure> {
    let Mode::Create(request) = mode else {
        return None;
    };
    let contains_secret = |path: &Path| {
        let rel = crate::cli::relative(path, cwd);
        secrets.iter().any(|secret| rel.contains(secret))
            || path.canonicalize().is_ok_and(|canon| {
                let text = canon.to_string_lossy();
                secrets.iter().any(|secret| text.contains(secret.as_str()))
            })
    };
    if contains_secret(&request.file) {
        return Some(StartupFailure {
            code: "startup.secret_in_path",
            problem: "the draft file path contains a declared secret".to_owned(),
            remedy: "use input names without credentials".to_owned(),
        });
    }
    match &request.inventory {
        InventoryMode::Live {
            capture: Some(path),
            ..
        } if contains_secret(path) => Some(StartupFailure {
            code: "startup.secret_in_path",
            problem: "the inventory capture path contains a declared secret".to_owned(),
            remedy: "use output names without credentials".to_owned(),
        }),
        InventoryMode::Replay { path } if contains_secret(path) => Some(StartupFailure {
            code: "startup.secret_in_path",
            problem: "the inventory input path contains a declared secret".to_owned(),
            remedy: "use input names without credentials".to_owned(),
        }),
        InventoryMode::None | InventoryMode::Live { .. } | InventoryMode::Replay { .. } => None,
    }
}

fn plan_run_start(mode: &Mode, cwd: &Path) -> (Value, Value, Vec<Value>, Vec<PathBuf>) {
    match mode {
        Mode::Help => (
            json!({"discovery": "help", "command": COMMAND}),
            plain_effects(None, false),
            Vec::new(),
            Vec::new(),
        ),
        Mode::Create(request) => {
            let draft_rel = crate::cli::relative(&request.file, cwd);
            let effects = request_effects(&draft_rel, request, cwd);
            let mut inputs = vec![json!({"path": draft_rel, "role": "draft"})];
            let mut protected = vec![request.file.clone()];
            let resolved = match &request.inventory {
                InventoryMode::None => json!({
                    "command": COMMAND,
                    "question": {
                        "hostname": GITHUB_HOST,
                        "repo": request.repo.to_string(),
                        "title": request.title,
                    },
                    "options": {"approval": request.approval}
                }),
                InventoryMode::Live { limits, capture } => json!({
                    "command": COMMAND,
                    "question": {
                        "hostname": GITHUB_HOST,
                        "repo": request.repo.to_string(),
                        "title": request.title,
                    },
                    "options": {
                        "approval": request.approval,
                        "inventory": "github",
                        "max_pages": limits.max_pages(),
                        "capture_inventory": capture.as_ref().map(|p| crate::cli::relative(p, cwd)),
                    }
                }),
                InventoryMode::Replay { path } => {
                    let inv_rel = crate::cli::relative(path, cwd);
                    inputs.push(json!({"path": inv_rel, "role": "inventory"}));
                    protected.push(path.clone());
                    json!({
                        "command": COMMAND,
                        "question": {
                            "hostname": GITHUB_HOST,
                            "repo": request.repo.to_string(),
                            "title": request.title,
                        },
                        "options": {
                            "approval": request.approval,
                            "from_inventory": inv_rel,
                        }
                    })
                }
            };
            (resolved, effects, inputs, protected)
        }
    }
}

fn read_draft(path: &Path) -> std::io::Result<String> {
    let mut text = String::new();
    std::fs::File::open(path)?
        .take(MAX_DRAFT + 1)
        .read_to_string(&mut text)?;
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_DRAFT {
        return Err(std::io::Error::other("the draft exceeds one MiB"));
    }
    Ok(text)
}

fn execute(run: &mut Run<'_>, request: &Request, cwd: &Path, secrets: &[String]) {
    let Ok(body) = read_draft(&request.file) else {
        return refuse(
            run,
            "create.draft_unreadable",
            "the draft must be a readable UTF-8 file no larger than one MiB",
        );
    };
    if secrets
        .iter()
        .any(|secret| body.contains(secret) || request.title.contains(secret))
    {
        return refuse(
            run,
            "create.draft_secret",
            "the draft contains a declared secret",
        );
    }
    run.input_at(0, &body);
    let draft = match TaskDraft::new(&request.repo, &request.title, &body) {
        Ok(draft) => draft,
        Err(problem) => return refuse(run, "create.draft_invalid", problem),
    };

    match &request.inventory {
        InventoryMode::None => execute_plain(run, request, &draft, &body, cwd),
        InventoryMode::Live { limits, capture } => {
            execute_live_inventory(
                run,
                request,
                &body,
                *limits,
                capture.as_deref(),
                cwd,
                secrets,
            );
        }
        InventoryMode::Replay { path } => {
            execute_replay_inventory(run, request, &body, path);
        }
    }
}

fn execute_plain(
    run: &mut Run<'_>,
    request: &Request,
    draft: &TaskDraft<'_>,
    body: &str,
    cwd: &Path,
) {
    let repo = request.repo.to_string();
    let digest = approval_digest(&repo, &request.title, body);
    match request.approval.as_deref() {
        None => emit_preview(run, &repo, &request.title, body, &digest),
        Some(approval) if approval == digest => apply(run, draft, &request.repo, cwd),
        Some(_) => refuse(
            run,
            "create.approval_mismatch",
            "approval does not match the repository, title and body",
        ),
    }
}

fn execute_live_inventory(
    run: &mut Run<'_>,
    request: &Request,
    body: &str,
    limits: InventoryLimits,
    capture: Option<&Path>,
    cwd: &Path,
    secrets: &[String],
) {
    let forge = GhForge::new(request.repo.clone())
        .current_dir(cwd)
        .env("GH_HOST", GITHUB_HOST);
    let raw_observation = forge.collect_create_inventory(limits);
    let observation = inventory::scrub_observation(&raw_observation, secrets);
    if let Some(capture_path) = capture
        && let Err(problem) = inventory::write_capture_file(capture_path, &observation, secrets)
    {
        run.error(
            "create.inventory_capture_failed",
            &problem,
            Some("choose a new writable capture file path and rerun --collect-inventory"),
            Some(false),
            None,
        );
        return;
    }
    let compiled = compile_inventory(&observation);
    finish_inventory_preflight(run, request, body, &compiled, "github");
}

fn execute_replay_inventory(run: &mut Run<'_>, request: &Request, body: &str, path: &Path) {
    let (raw_text, observation) = match inventory::load_capture_file(path, &request.repo) {
        Ok(loaded) => loaded,
        Err(inventory::ReplayLoadError::Unreadable(problem)) => {
            run.error(
                "create.inventory_unreadable",
                &problem,
                Some("provide a readable UTF-8 inventory file no larger than 64 MiB"),
                Some(false),
                None,
            );
            return;
        }
        Err(inventory::ReplayLoadError::Invalid(problem)) => {
            run.error(
                "create.inventory_invalid",
                &problem,
                Some("capture a fresh inventory with taskalisk create --collect-inventory --capture-inventory FILE"),
                Some(false),
                None,
            );
            return;
        }
        Err(inventory::ReplayLoadError::RepositoryMismatch {
            captured,
            requested,
        }) => {
            run.error(
                "create.inventory_repo_mismatch",
                &format!(
                    "captured inventory belongs to {captured}, not requested --repo {requested}"
                ),
                Some("pass an inventory captured for the exact target --repo"),
                Some(false),
                Some(json!({
                    "captured_repository": captured.to_string(),
                    "requested_repository": requested.to_string(),
                })),
            );
            return;
        }
    };
    run.input_at(1, &raw_text);
    let compiled = compile_inventory(&observation);
    finish_inventory_preflight(run, request, body, &compiled, "inventory");
}

fn finish_inventory_preflight(
    run: &mut Run<'_>,
    request: &Request,
    body: &str,
    compiled: &issue_dag_core::CreateInventory,
    source: &str,
) {
    run.result(inventory::render_inventory_message(compiled, source));
    let suggestion_report = suggest_for_draft(
        &DraftSuggestionInput {
            repo: &request.repo,
            title: &request.title,
            body,
        },
        compiled,
    );
    run.result(suggestions::render_suggestions_message(&suggestion_report));
    if !compiled.coverage.complete {
        let reasons: Vec<&str> = compiled
            .coverage
            .reasons
            .iter()
            .map(|reason| reason.as_str())
            .collect();
        let retryable = source == "github"
            && compiled
                .coverage
                .reasons
                .iter()
                .all(|reason| reason.is_retryable());
        run.error(
            "create.inventory_incomplete",
            "the repository issue inventory is incomplete and cannot certify that no matching issue exists",
            Some("resolve the incomplete coverage reasons and rerun --collect-inventory before filing"),
            Some(retryable),
            Some(json!({
                "repository": request.repo.to_string(),
                "reasons": reasons,
                "pages_read": compiled.coverage.pages_read,
                "max_pages": compiled.coverage.max_pages,
            })),
        );
        return;
    }
    if request.approval.is_some() {
        run.error(
            "create.inventory_read_only",
            "inventory collection and replay are read-only preflight modes and never write a GitHub issue",
            Some("review the emitted inventory and draft, then rerun create with the same --repo, --title, and --body-file plus --approve, without inventory flags"),
            Some(false),
            None,
        );
        return;
    }
    let repo = request.repo.to_string();
    let digest = approval_digest(&repo, &request.title, body);
    emit_preview(run, &repo, &request.title, body, &digest);
}

fn approval_digest(repo: &str, title: &str, body: &str) -> String {
    let proposal = json!([COMMAND, "1.0.0", GITHUB_HOST, repo, title, body]);
    sha256::hex(proposal.to_string().as_bytes())
}

fn emit_preview(run: &mut Run<'_>, repo: &str, title: &str, body: &str, digest: &str) {
    run.preview(render::message(
        "create",
        render::object(json!({
            "status": "approval_required",
            "repository": repo,
            "title": title,
            "body": body,
            "approval": digest,
        })),
    ));
}

fn apply(run: &mut Run<'_>, draft: &TaskDraft<'_>, repo: &Repo, cwd: &Path) {
    let forge = GhForge::new(repo.clone())
        .current_dir(cwd)
        .env("GH_HOST", GITHUB_HOST);
    let Observed::Value(writer) = forge.writer() else {
        return refuse(
            run,
            "create.writer_unverified",
            "the authenticated GitHub writer could not be verified",
        );
    };
    let parameters = Parameters {
        home: repo.clone(),
        roots: Vec::new(),
        read_scope: ReadScope {
            owners: BTreeSet::new(),
            repositories: [repo.clone()].into(),
        },
        trust: TrustParameters {
            policy: TRUST_POLICY.to_owned(),
            logins: Vec::new(),
            codeowners: false,
        },
        capacities: BTreeMap::new(),
    };
    if !matches!(
        writer_admitted_in(&parameters, &forge, repo, &writer),
        Ok(true)
    ) {
        return refuse(
            run,
            "create.writer_unverified",
            "the GitHub writer does not have verified write access to the target repository",
        );
    }
    match draft.create(&forge) {
        Ok(issue) => run.result(render::message(
            "create",
            render::object(json!({
                "status": "created", "repository": repo.to_string(), "issue": issue.to_string()
            })),
        )),
        Err(CreateFailure::Unconfirmed(error)) => run.error(
            "create.unconfirmed",
            "issue creation was not confirmed, and the issue may already exist",
            Some("check the target repository before attempting another create"),
            Some(false),
            Some(json!({"source": error.source})),
        ),
        Err(CreateFailure::InvalidAssigned(issue)) => incomplete(run, &issue, None),
        Err(CreateFailure::Incomplete { issue, error }) => {
            incomplete(run, &issue, Some(&error.source));
        }
    }
}

fn refuse(run: &mut Run<'_>, code: &str, problem: &str) {
    run.error(
        code,
        problem,
        Some("review the draft and preview it again"),
        Some(false),
        None,
    );
}

fn incomplete(run: &mut Run<'_>, issue: &IssueRef, source: Option<&str>) {
    // A forge diagnostic can echo issue body text. Retain only our own details.
    let detail = source.map_or_else(
        || json!({"issue": issue.to_string(), "reason": "invalid_assigned_identity"}),
        |source| json!({"issue": issue.to_string(), "source": source}),
    );
    run.error(
        "create.incomplete",
        &format!("{issue} was created, but completion of its .id could not be confirmed"),
        Some("inspect that issue and complete its frontmatter if needed before attempting another create"),
        Some(false),
        Some(detail),
    );
}

fn prose(line: &Value) -> Option<String> {
    match line["status"].as_str() {
        Some("approval_required") if line["event"] == "create" => {
            let quoted = |value: &Value| human::hs(&Value::String(value.to_string()));
            let body = line["body"]
                .as_str()
                .unwrap_or_default()
                .split_inclusive('\n')
                .map(|part| quoted(&Value::from(part)))
                .collect::<Vec<_>>()
                .join("\n");
            Some(format!(
                "Create {} in {}\n\nDraft body (one JSON string per line)\n{}\n\nReview the draft, then rerun with --approve {}. Creation sets .id from the issue reference GitHub assigns.",
                quoted(&line["title"]),
                human::hs(&line["repository"]),
                body,
                human::hs(&line["approval"]),
            ))
        }
        Some("created") if line["event"] == "create" => {
            Some(format!("Created {}", human::hs(&line["issue"])))
        }
        _ => human::render(line),
    }
}
