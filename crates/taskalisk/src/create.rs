//! Preview and create one issue, then bind its Taskalisk self ID.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as _, Write};
use std::path::{Path, PathBuf};

use issue_dag_core::{
    CreateFailure, ForgeWrite, IssueRef, Observed, Parameters, ReadScope, Repo, TRUST_POLICY,
    TaskDraft, TrustParameters, writer_admitted_in,
};
use issue_dag_gh::GhForge;
use serde_json::{Value, json};

use crate::cli::{TOOL, VERSION, usage};
use crate::parley::{self, Run, Start, StartupFailure, schemas};
use crate::{human, render, sha256};

const COMMAND: &str = "create";
const GITHUB_HOST: &str = "github.com";
const DESCRIBED: [((&str, &str), &str); 3] = [
    (
        ("taskalisk.create", "1.0.0"),
        include_str!("../../../skills/taskalisk/schemas/taskalisk.create.schema.json"),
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
const INTENT: &str = "Preview with --repo OWNER/REPO --title TITLE --body-file FILE, then give the exact preview's --approve DIGEST to create and complete one task.";
const MAX_DRAFT: u64 = 1024 * 1024;

struct Request {
    repo: Repo,
    title: String,
    file: PathBuf,
    approval: Option<String>,
}

enum Mode {
    Help,
    Create(Request),
}

/// These options consume the next token even when it starts with a dash.
pub fn takes_value(flag: &str) -> bool {
    matches!(flag, "--repo" | "--title" | "--body-file" | "--approve")
}

fn parse(args: &[String], cwd: &Path) -> Result<(Mode, bool), StartupFailure> {
    let (mut help, mut human) = (false, false);
    let mut values = BTreeMap::new();
    let mut args = args.iter();
    while let Some(flag) = args.next().map(String::as_str) {
        match flag {
            "--help" | "-h" => help = true,
            "--human" => human = true,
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
        return Ok((Mode::Help, human));
    }
    let value = |arg| {
        values
            .get(arg)
            .copied()
            .ok_or_else(|| usage(format!("create requires {arg}")))
    };
    let repo = Repo::parse(value("--repo")?).ok_or_else(|| usage("--repo expects OWNER/REPO"))?;
    let request = Request {
        repo,
        title: value("--title")?.clone(),
        file: cwd.join(value("--body-file")?),
        approval: values.get("--approve").map(|value| (*value).clone()),
    };
    Ok((Mode::Create(request), human))
}

fn effects(input: Option<&str>, apply: bool) -> Value {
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

pub fn describe(run: &mut Run<'_>, schemas_requested: bool) {
    let mut effects = effects(Some("body file"), true);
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
    let (input, resolved, writes) = match &mode {
        Mode::Help => (
            None,
            json!({"discovery": "help", "command": COMMAND}),
            false,
        ),
        Mode::Create(request) => (
            Some(crate::cli::relative(&request.file, cwd)),
            json!({
                "command": COMMAND,
                "question": {"hostname": GITHUB_HOST, "repo": request.repo.to_string(), "title": request.title},
                "options": {"approval": request.approval}
            }),
            request.approval.is_some(),
        ),
    };
    if input
        .as_deref()
        .is_some_and(|path| secrets.iter().any(|secret| path.contains(secret)))
    {
        return parley::startup_failed(
            TOOL,
            VERSION,
            &StartupFailure {
                code: "startup.secret_in_path",
                problem: "the draft file path contains a declared secret".to_owned(),
                remedy: "use input names without credentials".to_owned(),
            },
            human_asked,
            secrets,
            stderr,
        );
    }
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
        effects: effects(input.as_deref(), writes),
        inputs: input
            .map(|file| json!({"path": file, "role": "draft"}))
            .into_iter()
            .collect(),
        secrets: secrets.to_vec(),
        secret_names,
        human: render_human.then_some(prose as parley::Human),
        retention: 50,
    };
    let file = match &mode {
        Mode::Help => None,
        Mode::Create(request) => Some(request.file.as_path()),
    };
    let mut run = match Run::start_with_input(start, stdout, stderr, file) {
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

fn read_draft(path: &Path) -> std::io::Result<String> {
    let mut text = String::new();
    std::fs::File::open(path)?
        .take(MAX_DRAFT + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_DRAFT {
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
    run.input(&body);
    let draft = match TaskDraft::new(&request.repo, &request.title, &body) {
        Ok(draft) => draft,
        Err(problem) => return refuse(run, "create.draft_invalid", problem),
    };
    let repo = request.repo.to_string();
    let proposal = json!([COMMAND, "1.0.0", GITHUB_HOST, repo, request.title, body]);
    let digest = sha256::hex(proposal.to_string().as_bytes());
    match request.approval.as_deref() {
        None => run.preview(render::message(
            "create",
            render::object(json!({
                "status": "approval_required", "repository": repo, "title": request.title,
                "body": body, "approval": digest
            })),
        )),
        Some(approval) if approval == digest => apply(run, &draft, &request.repo, cwd),
        Some(_) => refuse(
            run,
            "create.approval_mismatch",
            "approval does not match the repository, title and body",
        ),
    }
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
