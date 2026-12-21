//! Resolve opt-in operations before invoking any ordinary command or Parley writer.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::{Arguments, Invocation, RETENTION, TOOL, VERSION};
use crate::capabilities::Operation;
use crate::compatibility::{self, Admission};
use crate::parley::{self, Run, Start};
use crate::replay::Source;
use crate::templates;

const FLAG: &str = "--skill-contract";

pub(super) fn requested(words: &[String]) -> bool {
    words.iter().any(|arg| super::split(arg).0 == FLAG)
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
    Replay(Box<Arguments>),
    Install(String),
    Unavailable,
}

impl Target {
    const fn operation(&self) -> Option<Operation> {
        match self {
            Self::Replay(_) => Some(Operation::Replay),
            Self::Install(_) => Some(Operation::Install),
            Self::Unavailable => None,
        }
    }

    fn resolve(words: &[String]) -> Option<Self> {
        let first = words.first()?;
        if first == "templates" {
            return match words {
                [_, verb, flag, dir]
                    if verb == "install"
                        && flag == "--to"
                        && !dir.is_empty()
                        && !dir.starts_with('-') =>
                {
                    Some(Self::Install(dir.clone()))
                }
                _ => None,
            };
        }
        if first == compatibility::COMMAND || super::direct_subcommand(first).is_some() {
            return Some(Self::Unavailable);
        }
        // The ordinary parser resolves legacy command inference, option order,
        // source flags and contradictions without starting a run.
        let parsed = super::parse(words).ok()?;
        if parsed.command == "plan"
            && !parsed.writer.help
            && parsed.offline()
            && matches!(&parsed.replay, Some((Source::Bundle, path)) if !path.is_empty())
        {
            return Some(Self::Replay(Box::new(parsed)));
        }
        Some(Self::Unavailable)
    }
}

fn parse(words: &[OsString]) -> Option<(String, Target, Vec<String>)> {
    let mut argv = vec![TOOL.to_owned()];
    let mut operation = Vec::new();
    let mut path = None;
    let mut rest = words.iter().skip(1);
    while let Some(word) = rest.next() {
        let token = word.to_str()?;
        argv.push(token.to_owned());
        let (name, inline) = super::split(token);
        if name != FLAG {
            operation.push(token.to_owned());
            continue;
        }
        if path.is_some() {
            return None;
        }
        let file = if let Some(value) = inline {
            value
        } else {
            let value = rest.next()?.to_str()?;
            argv.push(value.to_owned());
            value
        };
        if file.is_empty() || file.starts_with('-') {
            return None;
        }
        path = Some(file.to_owned());
    }
    Some((path?, Target::resolve(&operation)?, argv))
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
        secrets,
        secret_names,
    };
    match target {
        Target::Replay(arguments) => {
            super::run_parsed(&arguments, &invocation, Some(guard), stdout, stderr)
        }
        Target::Install(directory) => install(&directory, invocation, guard, stdout, stderr),
        Target::Unavailable => 6,
    }
}

fn install(
    directory: &str,
    invocation: Invocation<'_>,
    guard: Guard,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let Invocation {
        cwd,
        secrets,
        secret_names,
    } = invocation;
    let destination = cwd.join(directory).join("task.md");
    let mut start = Start {
        tool: TOOL,
        v: VERSION,
        command: "templates",
        cwd,
        argv: vec![],
        resolved: json!({"command":"templates","operation":"install","directory":directory}),
        inputs: vec![],
        effects: json!({
            "reads": [], "writes": [super::relative(&destination, cwd)],
            "network": false, "idempotent": false
        }),
        secrets: secrets.clone(),
        secret_names,
        human: None,
        retention: RETENTION,
    };
    let contract = guard.bind(&mut start);
    let mut run = match Run::start_with_inputs(start, stdout, stderr, &[contract, &destination]) {
        Ok(run) => run,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, false, &secrets, stderr);
        }
    };
    guard.record(&mut run);
    if run.sinks_ready() {
        templates::install(&mut run, &destination);
    }
    run.end()
}
