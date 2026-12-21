//! This module owns the explorer command and its Parley envelope.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::cli::{self, SECRETS, TOOL, VERSION};
use crate::parley::{self, Run, Start, StartupFailure, schema_ref, schemas};
use crate::{human, replay, sha256};

mod backlog;
mod graph;
mod impact;
mod inventory;
mod page;
mod plan;
mod time;

pub const COMMAND: &str = "explore";
const RESULT: (&str, &str) = ("taskalisk.explore", "1.0.0");
const USAGE: &str = "taskalisk explore (--repo DIR|OWNER/REPO [--root OWNER/REPO#N] [--weighted] | --bundle FILE | --dag FILE [--plan FILE] | --issues FILE --plan FILE --bundle FILE) --out NEW.html [--guide FILE] [--what-if]";

struct Request {
    repo: Option<String>,
    bundle: Option<String>,
    dag: Option<String>,
    issues: Option<String>,
    plan: Option<String>,
    guide: Option<String>,
    out: String,
    roots: Vec<String>,
    weighted: bool,
    what_if: bool,
}

fn usage(problem: impl Into<String>) -> StartupFailure {
    StartupFailure {
        code: "startup.arguments_invalid",
        problem: problem.into(),
        remedy: format!("use {USAGE}"),
    }
}

fn parse(args: &[String]) -> Result<Option<Request>, StartupFailure> {
    let mut repo = None;
    let mut bundle = None;
    let mut dag = None;
    let mut issues = None;
    let mut plan = None;
    let mut guide = None;
    let mut out = None;
    let mut roots = Vec::new();
    let (mut weighted, mut what_if) = (false, false);
    let (mut help, mut json, mut human) = (false, false, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (flag, inline) = cli::split(arg);
        match flag {
            "--weighted" | "--what-if" | "--help" | "-h" | "--json" | "--human" | "--humanize"
                if inline.is_none() =>
            {
                weighted |= flag == "--weighted";
                what_if |= flag == "--what-if";
                help |= matches!(flag, "--help" | "-h");
                json |= flag == "--json";
                human |= matches!(flag, "--human" | "--humanize");
            }
            "--root" => {
                let value = take(flag, inline, &mut args)?;
                if !plan::reference(value) {
                    return Err(usage("give --root OWNER/REPO#N"));
                }
                roots.push(value.to_owned());
            }
            "--repo" => set(&mut repo, flag, inline, &mut args)?,
            "--bundle" => set(&mut bundle, flag, inline, &mut args)?,
            "--dag" => set(&mut dag, flag, inline, &mut args)?,
            "--issues" => set(&mut issues, flag, inline, &mut args)?,
            "--plan" => set(&mut plan, flag, inline, &mut args)?,
            "--guide" => set(&mut guide, flag, inline, &mut args)?,
            "--out" => set(&mut out, flag, inline, &mut args)?,
            _ => return Err(usage(format!("unrecognized explore argument {arg}"))),
        }
    }
    if json && human {
        return Err(usage("--json and --human contradict each other"));
    }
    if help {
        return Ok(None);
    }
    let sources = usize::from(repo.is_some())
        + usize::from(dag.is_some())
        + usize::from(issues.is_some())
        + usize::from(bundle.is_some() && issues.is_none());
    if sources != 1 {
        return Err(usage(
            "give exactly one of --repo, --bundle, --dag, or --issues",
        ));
    }
    if weighted && repo.is_none() {
        return Err(usage("--weighted belongs with --repo"));
    }
    if !roots.is_empty() && repo.is_none() {
        return Err(usage("--root belongs with --repo"));
    }
    if plan.is_some() && dag.is_none() && issues.is_none() {
        return Err(usage("--plan belongs with --dag or --issues"));
    }
    if issues.is_some() && (plan.is_none() || bundle.is_none() || guide.is_some() || what_if) {
        return Err(usage(
            "--issues needs --plan and --bundle, and refuses --guide and --what-if",
        ));
    }
    let out = out.ok_or_else(|| usage("give --out NEW.html"))?;
    if !out.to_ascii_lowercase().ends_with(".html") {
        return Err(usage("--out must name a .html file"));
    }
    Ok(Some(Request {
        repo,
        bundle,
        dag,
        issues,
        plan,
        guide,
        out,
        roots,
        weighted,
        what_if,
    }))
}

fn take<'a>(
    flag: &str,
    inline: Option<&'a str>,
    args: &mut impl Iterator<Item = &'a String>,
) -> Result<&'a str, StartupFailure> {
    inline
        .or_else(|| args.next().map(String::as_str))
        .filter(|value| !value.is_empty() && !value.starts_with("--"))
        .ok_or_else(|| usage(format!("{flag} expects a value")))
}

fn set<'a>(
    slot: &mut Option<String>,
    flag: &str,
    inline: Option<&'a str>,
    args: &mut impl Iterator<Item = &'a String>,
) -> Result<(), StartupFailure> {
    if slot.is_some() {
        return Err(usage(format!("give {flag} once")));
    }
    *slot = Some(take(flag, inline, args)?.to_owned());
    Ok(())
}

fn effects() -> Value {
    json!({"reads": ["graph or plan capture"], "writes": ["html"], "network": true, "idempotent": false})
}

pub fn describe(run: &mut Run<'_>, errors: bool) {
    let descriptions = [
        (
            RESULT,
            include_str!("../../../skills/taskalisk/schemas/taskalisk.explore.schema.json"),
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
    let mut effects = effects();
    effects["bookkeeping"] = run.bookkeeping();
    run.describe(
        json!({
            "event": "command", "name": COMMAND, "intent": USAGE, "effects": effects,
            "secrets": SECRETS, "emits": descriptions.map(|(schema, _)| schema_ref(schema)),
        }),
        schemas::COMMAND,
    );
    for ((id, version), text) in descriptions.into_iter().take(if errors { 3 } else { 1 }) {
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
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, human, secrets, stderr);
        }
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
            |request| json!({"command": COMMAND, "out": request.out}),
        ),
        inputs: Vec::new(),
        effects: effects(),
        secrets: secrets.to_vec(),
        secret_names,
        human: human.then_some(human::render as parley::Human),
        retention: 50,
    };
    let mut run = match Run::start_with_input(start, stdout, stderr, None) {
        Ok(run) => run,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, human, secrets, stderr);
        }
    };
    match request {
        Some(request) => render(&mut run, cwd, &request),
        None => describe(&mut run, true),
    }
    run.end()
}

fn render(run: &mut Run<'_>, cwd: &Path, request: &Request) {
    let output = cwd.join(&request.out);
    if output.exists() {
        run.error(
            "explore.output_exists",
            "Output already exists. Choose a new HTML path.",
            Some("choose a new --out path"),
            Some(false),
            None,
        );
        return;
    }
    match page_data(run, cwd, request) {
        Ok((data, line)) => write_page(run, cwd, &output, &data, line),
        Err(problem) => run.error(
            "explore.invalid",
            &problem,
            Some("refresh the plan and captures, then choose a new --out path"),
            Some(false),
            None,
        ),
    }
}

fn page_data(run: &mut Run<'_>, cwd: &Path, request: &Request) -> Result<(Value, Value), String> {
    if request.issues.is_some() {
        return backlog_page(run, cwd, request);
    }
    let compiled = if request.repo.is_some() || (request.bundle.is_some() && request.dag.is_none())
    {
        Some(compile(cwd, request)?)
    } else {
        None
    };
    if let Some(Compiled::Failed { failure, bundle }) = compiled.as_ref() {
        return failed_backlog(failure, bundle, None);
    }
    let observed_owned = match compiled {
        Some(Compiled::Ok(success)) => Some(success),
        _ => request
            .plan
            .as_ref()
            .map(|path| {
                let text = read(run, cwd, path)?;
                plan::success(&text).map_err(str::to_owned)
            })
            .transpose()?,
    };
    let observed = observed_owned.as_ref();
    let graph_path = if let Some(dag) = &request.dag {
        cwd.join(dag)
    } else {
        PathBuf::from(
            observed
                .and_then(|plan| plan.file["path"].as_str())
                .ok_or_else(|| "successful plan named no graph artifact".to_owned())?,
        )
    };
    let bytes = fs::read(&graph_path).map_err(|_| "could not read the graph".to_owned())?;
    if let Some(plan) = observed {
        let recorded = plan.file["bytes"].as_u64();
        let digest = plan.file["sha256"].as_str();
        if recorded != Some(bytes.len() as u64) || digest != Some(sha256::hex(&bytes).as_str()) {
            return Err("Graph bytes differ from the plan artifact.".to_owned());
        }
    }
    let graph: Value = serde_json::from_slice(&bytes).map_err(|_| {
        "Invalid JSON input. Use dag.json and a complete plan stdout capture.".to_owned()
    })?;
    let guide = request
        .guide
        .as_ref()
        .map(|path| {
            let text = read(run, cwd, path)?;
            serde_json::from_str(&text).map_err(|_| "invalid guide JSON".to_owned())
        })
        .transpose()?;
    let mut data = graph::snapshot(&graph, observed, guide.as_ref())?;
    if request.what_if {
        let binary =
            std::env::current_exe().map_err(|_| "could not locate this binary".to_owned())?;
        data["impact"] = impact::answers(&data, &bytes, &binary)?;
    }
    let nodes = data["nodes"].as_array().map_or(0, Vec::len);
    Ok((
        data.clone(),
        json!({
            "event": COMMAND,
            "_schema": schema_ref(RESULT),
            "kind": "written",
            "path": cli::relative(&cwd.join(&request.out), cwd),
            "graph": cli::relative(&graph_path, cwd),
            "nodes": nodes,
            "artifact_hash": data["artifact_hash"],
        }),
    ))
}

fn backlog_page(
    run: &mut Run<'_>,
    cwd: &Path,
    request: &Request,
) -> Result<(Value, Value), String> {
    let plan_text = read(
        run,
        cwd,
        request
            .plan
            .as_deref()
            .ok_or_else(|| "give --plan".to_owned())?,
    )?;
    let failure = plan::failure(&plan_text, None).map_err(str::to_owned)?;
    let bundle = read(
        run,
        cwd,
        request
            .bundle
            .as_deref()
            .ok_or_else(|| "give --bundle".to_owned())?,
    )?;
    let issues = read(
        run,
        cwd,
        request
            .issues
            .as_deref()
            .ok_or_else(|| "give --issues".to_owned())?,
    )?;
    let capture: Value =
        serde_json::from_str(&issues).map_err(|_| "invalid issue capture JSON".to_owned())?;
    failed_backlog(&failure, &bundle, Some(capture))
}

fn failed_backlog(
    failure: &plan::Failure,
    bundle: &str,
    capture: Option<Value>,
) -> Result<(Value, Value), String> {
    let home = plan::home_issues(bundle, &failure.repository).map_err(str::to_owned)?;
    let capture = match capture {
        Some(capture) => capture,
        None => inventory::fetch(&failure.repository)?,
    };
    let data = backlog::build(failure, &capture, &home)?;
    let issues = data["issues"].as_array().map_or(0, Vec::len);
    Ok((
        data.clone(),
        json!({
            "event": COMMAND,
            "_schema": schema_ref(RESULT),
            "kind": "backlog",
            "repository": data["repository"],
            "issues": issues,
            "errors": data["errors"],
        }),
    ))
}

enum Compiled {
    Ok(plan::Success),
    Failed {
        failure: plan::Failure,
        bundle: String,
    },
}

fn compile(cwd: &Path, request: &Request) -> Result<Compiled, String> {
    let binary = std::env::current_exe().map_err(|_| "could not locate this binary".to_owned())?;
    let mut args = vec!["plan".to_owned()];
    let bundle_path = if let Some(bundle) = &request.bundle {
        let path = cwd.join(bundle);
        args.push("--from-bundle".to_owned());
        args.push(path.to_string_lossy().into_owned());
        Some(path)
    } else {
        let repo = request.repo.as_deref().unwrap_or(".");
        args.push("--repo".to_owned());
        args.push(repo.to_owned());
        for root in &request.roots {
            args.push("--root".to_owned());
            args.push(root.clone());
        }
        if request.weighted {
            args.push("--profile".to_owned());
            args.push("taskalisk/weighted-critical-path/1".to_owned());
        }
        args.push("--capture-bundle".to_owned());
        None
    };
    let output = Command::new(&binary)
        .current_dir(cwd)
        .args(&args)
        .output()
        .map_err(|_| "could not run taskalisk plan".to_owned())?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let status = output.status.code();
    if status == Some(0) {
        return plan::success(&stdout)
            .map(Compiled::Ok)
            .map_err(str::to_owned);
    }
    if request.repo.is_some()
        && request.roots.is_empty()
        && let Ok(failure) = plan::failure(&stdout, status)
    {
        if let Some(repo) = &request.repo
            && !cwd.join(repo).is_dir()
            && !repo.eq_ignore_ascii_case(&failure.repository)
        {
            return Err("Plan repository mismatch.".to_owned());
        }
        let bundle = match bundle_path {
            Some(path) => fs::read_to_string(path)
                .map_err(|_| "could not read the capture bundle".to_owned())?,
            None => captured_bundle(&stdout)?,
        };
        return Ok(Compiled::Failed { failure, bundle });
    }
    if request.bundle.is_some()
        && let Ok(failure) = plan::failure(&stdout, status)
    {
        let bundle = fs::read_to_string(cwd.join(request.bundle.as_deref().unwrap_or("")))
            .map_err(|_| "could not read the capture bundle".to_owned())?;
        return Ok(Compiled::Failed { failure, bundle });
    }
    Err(plan_failed(
        status,
        &stdout,
        &String::from_utf8_lossy(&output.stderr),
    ))
}

fn captured_bundle(stdout: &str) -> Result<String, String> {
    let receipt = stdout
        .lines()
        .find_map(|line| {
            let value: Value = serde_json::from_str(line).ok()?;
            (value["_schema"]["id"] == "parley.run.bootstrap")
                .then(|| value["paths"]["receipt"].as_str().map(str::to_owned))
                .flatten()
        })
        .ok_or_else(|| "failed plan named no receipt".to_owned())?;
    let path = PathBuf::from(receipt);
    let bundle = path.with_extension("").join("bundle.json");
    fs::read_to_string(&bundle).map_err(|_| "failed plan captured no observation bundle".to_owned())
}

fn plan_failed(status: Option<i32>, stdout: &str, stderr: &str) -> String {
    let mut codes = Vec::new();
    for line in stdout.lines().chain(stderr.lines()) {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if let Some(code) = event["code"].as_str() {
            codes.push(code.to_owned());
        }
        if let Some(list) = event["error_codes"].as_array() {
            codes.extend(list.iter().filter_map(Value::as_str).map(str::to_owned));
        }
    }
    format!(
        "Taskalisk plan failed ({}). {} Check taskalisk plan directly for details.",
        status.map_or_else(|| "signal".to_owned(), |code| code.to_string()),
        codes.join(", ")
    )
}

fn write_page(run: &mut Run<'_>, cwd: &Path, output: &Path, data: &Value, mut line: Value) {
    let page = match page::render(data) {
        Ok(page) => page,
        Err(problem) => {
            run.error("explore.invalid", problem, None, Some(false), None);
            return;
        }
    };
    let Ok(mut file) = OpenOptions::new().write(true).create_new(true).open(output) else {
        run.error(
            "explore.output_exists",
            "Output already exists. Choose a new HTML path.",
            Some("choose a new --out path"),
            Some(false),
            None,
        );
        return;
    };
    if file.write_all(page.as_bytes()).is_err() {
        run.error(
            "explore.unwritable",
            "could not write the explorer page",
            None,
            Some(true),
            None,
        );
        return;
    }
    line["sha256"] = json!(sha256::hex(page.as_bytes()));
    line["path"] = json!(cli::relative(output, cwd));
    run.result(line);
}

fn read(run: &mut Run<'_>, cwd: &Path, path: &str) -> Result<String, String> {
    replay::read(run, path, "explore", &cwd.join(path))
        .ok_or_else(|| format!("could not read {path}"))
}
