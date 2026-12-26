//! Resolve opt-in operations before invoking any ordinary command or Parley writer.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::{Arguments, Invocation, RETENTION, TOOL, VERSION};
use crate::capabilities::Operation;
use crate::compatibility::{self, Admission};
use crate::parley::{self, Run, Start};
use crate::preflight::portable;
use crate::replay::Source;
use crate::templates;

mod export;

const FLAG: &str = "--skill-contract";

fn guard_index(words: &[String]) -> Option<usize> {
    let create = words.first().is_some_and(|word| word == "create");
    let mut tokens = words.iter().enumerate();
    while let Some((index, token)) = tokens.next() {
        if create && crate::create::takes_value(token) {
            tokens.next();
        } else if super::split(token).0 == FLAG {
            return Some(index);
        }
    }
    None
}

pub(super) fn requested(words: &[String]) -> bool {
    guard_index(words).is_some()
}

pub(super) struct Guard {
    path: PathBuf,
    argv: Vec<String>,
    admission: Admission,
}

impl Guard {
    pub(super) fn bind(&self, start: &mut Start<'_>) -> &Path {
        self.admission.bind(&mut start.resolved);
        start.argv.clone_from(&self.argv);
        if let Some(reads) = start.effects["reads"].as_array_mut() {
            reads.push(json!(super::relative(&self.path, start.cwd)));
        }
        &self.path
    }

    pub(super) fn record(self, run: &mut Run<'_>) {
        self.admission.record(run);
    }
}

enum Target {
    Preflight(portable::Request),
    Export(export::Request),
    Replay(Box<Arguments>),
    Install(templates::Install),
    Unavailable,
}

impl Target {
    const fn operation(&self) -> Option<Operation> {
        match self {
            Self::Preflight(_) => Some(Operation::Preflight),
            Self::Export(_) => Some(Operation::Export),
            Self::Replay(_) => Some(Operation::Replay),
            Self::Install(_) => Some(Operation::Install),
            Self::Unavailable => None,
        }
    }

    fn resolve(words: &[String]) -> Option<Self> {
        let first = words.first()?;
        if first == "execute" && words.iter().any(|word| word == "--offline") {
            return portable::Request::parse(words).map(Self::Preflight);
        }
        if first == "graph" {
            return export::Request::parse(words).map(Self::Export);
        }
        if first == "templates" {
            return templates::Install::parse(words).map(Self::Install);
        }
        if first == compatibility::COMMAND || super::direct_subcommand(first).is_some() {
            return Some(Self::Unavailable);
        }
        // The ordinary parser resolves legacy command inference, option order,
        // source flags and contradictions without starting a run.
        let parsed = super::parse(words).ok()?;
        if matches!(&parsed.replay, Some((_, path)) if path.is_empty()) {
            return None;
        }
        if parsed.command == "plan"
            && !parsed.writer.help
            && parsed.offline()
            && matches!(&parsed.replay, Some((Source::Bundle, _)))
        {
            return Some(Self::Replay(Box::new(parsed)));
        }
        Some(Self::Unavailable)
    }
}

fn parse(words: &[OsString]) -> Option<(String, Target, Vec<String>)> {
    let mut operation = words
        .iter()
        .skip(1)
        .map(|word| word.to_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let index = guard_index(&operation)?;
    let argv = std::iter::once(TOOL.to_owned())
        .chain(operation.iter().cloned())
        .collect();
    let option = operation.remove(index);
    let file = match super::split(&option).1 {
        Some(value) => value.to_owned(),
        None if index < operation.len() => operation.remove(index),
        None => return None,
    };
    if file.is_empty() || file.starts_with('-') || requested(&operation) {
        return None;
    }
    Some((file, Target::resolve(&operation)?, argv))
}

pub(super) fn dispatch(
    words: &[OsString],
    cwd: &Path,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let (secret_names, secrets) = super::declared_secrets();
    let Some((file, target, argv)) = parse(words) else {
        return compatibility::invalid_dispatch(&secrets, stdout, stderr);
    };
    let path = cwd.join(file);
    let admission = match compatibility::admit(&path, target.operation(), &secrets, stdout, stderr)
    {
        Ok(admission) => admission,
        Err(exit) => return exit,
    };
    let guard = Guard {
        path,
        argv,
        admission,
    };
    let invocation = Invocation {
        cwd,
        protected: &[],
        secrets,
        secret_names,
    };
    match target {
        Target::Preflight(request) => preflight(&request, invocation, guard, stdout, stderr),
        Target::Export(request) => request.execute(invocation, guard, stdout, stderr),
        Target::Replay(arguments) => {
            super::run_parsed(&arguments, &invocation, Some(guard), stdout, stderr)
        }
        Target::Install(request) => install(&request, invocation, guard, stdout, stderr),
        Target::Unavailable => 6,
    }
}

fn install(
    request: &templates::Install,
    invocation: Invocation<'_>,
    guard: Guard,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let Invocation {
        cwd,
        secrets,
        secret_names,
        ..
    } = invocation;
    let parent = cwd.join(&request.directory);
    let files = request.render();
    let writes: Vec<_> = files
        .iter()
        .map(|(name, _)| super::relative(&parent.join(name), cwd))
        .collect();
    let mut resolved =
        json!({"command":"templates","operation":"install","directory":request.directory});
    if let Some(repository) = &request.repository {
        resolved["repo"] = json!(repository);
    }
    let mut start = Start {
        tool: TOOL,
        v: VERSION,
        command: "templates",
        cwd,
        argv: vec![],
        resolved,
        inputs: vec![],
        effects: json!({
            "reads": [], "writes": writes,
            "network": false, "idempotent": false
        }),
        secrets: secrets.clone(),
        secret_names,
        human: None,
        retention: RETENTION,
    };
    let contract = guard.bind(&mut start);
    // Protect the existing directory (including any sidecar it traverses).
    // New output leaves cannot be traced before exclusive creation.
    let mut run = match Run::start_with_inputs(start, stdout, stderr, &[contract, &parent]) {
        Ok(run) => run,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, false, &secrets, stderr);
        }
    };
    guard.record(&mut run);
    if run.sinks_ready() {
        templates::install(&mut run, &parent, &files);
    }
    run.end()
}

fn preflight(
    request: &portable::Request,
    invocation: Invocation<'_>,
    guard: Guard,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let cwd = invocation.cwd;
    let path = cwd.join(&request.bundle);
    let file = super::relative(&path, cwd);
    let mut start = Start {
        tool: TOOL,
        v: VERSION,
        command: "execute",
        cwd,
        argv: vec![],
        resolved: json!({
            "command": "execute",
            "dry_run": true,
            "offline": true,
            "issue": request.issue.to_string(),
            "approved_sha256": request.digest,
        }),
        inputs: vec![json!({"path":file,"role":"observations"})],
        effects: json!({"reads":[file], "writes":[], "network":false,"idempotent":true}),
        secrets: invocation.secrets.clone(),
        secret_names: invocation.secret_names,
        human: None,
        retention: RETENTION,
    };
    let contract = guard.bind(&mut start);
    let mut run = match Run::start_with_inputs(start, stdout, stderr, &[contract, &path]) {
        Ok(run) => run,
        Err(failure) => {
            return parley::startup_failed(
                TOOL,
                VERSION,
                &failure,
                false,
                &invocation.secrets,
                stderr,
            );
        }
    };
    guard.record(&mut run);
    if run.sinks_ready() {
        request.evaluate(&mut run, &path);
    }
    run.end()
}
