//! The implemented skill operation revisions and their behavioral vectors.
//!
//! Discovery, standalone comparison and guarded dispatch share this inventory.

use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};

use crate::cli::{SECRETS, TOOL, VERSION};
use crate::parley::{self, Run, Start, StartupFailure, schema_ref, schemas};
use crate::{human, sha256};

pub use crate::capability_wire::CapabilityRevision;
use crate::capability_wire::{Capabilities, CapabilityPair, ExpectedEdge, ReplayFixture};

pub(crate) const COMMAND: &str = "capabilities";
const INTENT: &str =
    "List explicit skill capability revisions and their behavioral fixtures, offline.";
const RESULT: (&str, &str) = (Capabilities::SCHEMA_ID, Capabilities::SCHEMA_VERSION);
const RESULT_SCHEMA: &str =
    include_str!("../generated/capabilities/taskalisk.capabilities.schema.json");
const BUNDLE: &str = include_str!("../fixtures/capabilities/plan-replay-v1.json");

#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Preflight,
    Export,
    Replay,
    Install,
}

const INVENTORY: [Operation; 4] = [
    Operation::Preflight,
    Operation::Export,
    Operation::Replay,
    Operation::Install,
];

impl Operation {
    pub(crate) fn pair(self) -> CapabilityPair {
        let (id, version) = match self {
            Self::Preflight => ("execute.preflight", 1),
            Self::Export => ("graph.export", 1),
            Self::Replay => ("plan.replay", 1),
            Self::Install => ("templates.install", 1),
        };
        CapabilityPair {
            id: id.into(),
            version,
        }
    }

    fn revision(self) -> CapabilityRevision {
        let pair = self.pair();
        match self {
            Self::Preflight => {
                let mut check = replay(pair);
                check.operation =
                    "execute --dry-run --offline --from-bundle FILE --approved-body ISSUE=SHA256"
                        .into();
                check.remediation =
                    "Use a captured batch member and its reviewed body digest.".into();
                check
            }
            Self::Export => CapabilityRevision {
                operation: "graph export --from-bundle FILE --plan FILE --graph FILE --to FILE"
                    .into(),
                remediation:
                    "Capture the complete offline plan and its original dag.json for this bundle."
                        .into(),
                ..replay(pair)
            },
            Self::Replay => replay(pair),
            Self::Install => install(pair),
        }
    }
}

fn replay(pair: CapabilityPair) -> CapabilityRevision {
    CapabilityRevision {
        id: pair.id,
        version: pair.version,
        operation: "plan --offline --from-bundle FILE".into(),
        deprecated: false,
        remediation: "Use a supported revision with an intact observation bundle.".into(),
        fixtures: vec![ReplayFixture {
            id: "two-tasks-one-edge".into(),
            bundle_json: BUNDLE.into(),
            expected_exit: 0,
            expected_frontier: vec!["example/tasks#1".into()],
            expected_edges: vec![ExpectedEdge {
                from: "example/tasks#1".into(),
                to: "example/tasks#2".into(),
            }],
        }],
    }
}

fn install(pair: CapabilityPair) -> CapabilityRevision {
    CapabilityRevision {
        id: pair.id,
        version: pair.version,
        operation: "templates install --to DIR [--repo OWNER/REPO]".into(),
        deprecated: false,
        remediation: "Use a writable directory without any of the selected filenames.".into(),
        fixtures: vec![ReplayFixture {
            id: "canonical-task-template".into(),
            bundle_json: json!({
                "directory": ".",
                "expected_file": "task.md",
                "sha256": sha256::hex(crate::templates::TASK),
            })
            .to_string(),
            expected_exit: 0,
            expected_frontier: vec![],
            expected_edges: vec![],
        }],
    }
}

/// Return the explicitly implemented revision, or `None` for an absent pair.
/// The product does not infer support from another revision or the SDL digest.
#[must_use]
pub fn lookup(id: &str, version: i64) -> Option<CapabilityRevision> {
    INVENTORY
        .into_iter()
        .find(|op| {
            let pair = op.pair();
            pair.id == id && pair.version == version
        })
        .map(Operation::revision)
}

pub(crate) fn prose(line: &Value) -> String {
    line["capabilities"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            format!(
                "{}@{} — {}",
                entry["id"].as_str().unwrap_or_default(),
                entry["version"],
                entry["operation"].as_str().unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Digest the separately owned SDL inputs by name and exact source bytes.
/// This identity is retained for provenance and never participates in lookup.
fn schema_digest(primary: &[u8], catalog: &[u8]) -> String {
    let manifest = format!(
        "taskalisk.graphql:{}\ncapabilities.graphql:{}\n",
        sha256::hex(primary),
        sha256::hex(catalog),
    );
    sha256::hex(manifest.as_bytes())
}

/// Identity of the exact SDL sources for the embedded catalog and skill contracts.
pub(crate) fn binary_schema_digest() -> String {
    schema_digest(
        include_bytes!("../schemas/taskalisk.graphql"),
        include_bytes!("../schemas/capabilities.graphql"),
    )
}

fn result() -> Value {
    json!({
        "event": COMMAND,
        "_schema": schema_ref(RESULT),
        "catalog_version": 1,
        "binary_version": VERSION,
        "binary_schema_digest": binary_schema_digest(),
        "capabilities": INVENTORY.map(Operation::revision),
    })
}

fn effects() -> Value {
    json!({"reads": [], "writes": [], "network": false, "idempotent": true})
}

// The writer scrubs every payload string. A modified catalog or schema
// cannot describe the executable, even if the JSON still validates.
fn intact(run: &mut Run<'_>, record: &Value) -> bool {
    let mut payload = record.clone();
    if let Some(fields) = payload.as_object_mut() {
        fields.remove("_schema");
        fields.remove("event");
    }
    if run.redact(&mut payload).is_empty() {
        return true;
    }
    // Preserve the error schema even when scrubbing would rewrite the code.
    // One of the four declared values overlaps the preferred alphabetic
    // code. Each other value can cover at most one numeric alias because a
    // lone dot would have prevented opening the .parley receipt directory.
    let Some(code) = [
        "catalog.redaction_required",
        "output.masked",
        "1.1",
        "2.2",
        "3.3",
        "4.4",
    ]
    .into_iter()
    .find(|candidate| !run.contains_declared_secret(candidate)) else {
        run.sink_failed();
        return false;
    };
    run.error(
        code,
        "output redaction would alter the capability catalog or its description",
        Some("run offline in an environment without GitHub credentials"),
        Some(false),
        None,
    );
    false
}

type Description = (Value, (&'static str, &'static str));

/// Check every catalog line before global help writes any descriptions.
pub(crate) fn descriptions(run: &mut Run<'_>, errors: bool) -> Option<Vec<Description>> {
    let descriptions = [
        (RESULT, RESULT_SCHEMA),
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
    let command = json!({"event": "command", "name": COMMAND, "intent": INTENT,
        "effects": effects, "secrets": SECRETS,
        "emits": descriptions.map(|(schema, _)| schema_ref(schema))});
    let mut lines = vec![(command, schemas::COMMAND)];
    for ((id, version), text) in descriptions.into_iter().take(if errors { 3 } else { 1 }) {
        let schema = serde_json::from_str::<Value>(text).unwrap_or_default();
        lines.push((
            json!({"event": "schema", "id": id, "version": version, "schema": schema}),
            schemas::SCHEMA,
        ));
    }
    lines
        .iter()
        .all(|(line, _)| intact(run, line))
        .then_some(lines)
}

fn usage(problem: String) -> StartupFailure {
    StartupFailure {
        code: "startup.arguments_invalid",
        problem,
        remedy: "use taskalisk capabilities [--json | --human] [--help]".into(),
    }
}

fn parse(args: &[String]) -> Result<(bool, bool), StartupFailure> {
    let (mut json, mut human, mut help) = (false, false, false);
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "--human" | "--humanize" => human = true,
            "--help" | "-h" => help = true,
            _ => return Err(usage(format!("unrecognized capabilities argument {arg}"))),
        }
    }
    if json && human {
        return Err(usage("--json and --human contradict each other".into()));
    }
    Ok((human, help))
}

pub(crate) fn main(
    args: &[String],
    cwd: &Path,
    secrets: &[String],
    secret_names: Vec<String>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let human_asked = args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--human" | "--humanize"));
    let (human, help) = match parse(args) {
        Ok(flags) => flags,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, human_asked, secrets, stderr);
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
        resolved: if help {
            json!({"discovery": "help", "command": COMMAND})
        } else {
            json!({"command": COMMAND})
        },
        inputs: vec![],
        effects: effects(),
        secrets: secrets.to_vec(),
        secret_names,
        human: human.then_some(human::render as parley::Human),
        retention: 50,
    };
    let mut run = match Run::start(start, stdout, stderr) {
        Ok(run) => run,
        Err(failure) => {
            return parley::startup_failed(TOOL, VERSION, &failure, human, secrets, stderr);
        }
    };
    if help {
        if let Some(lines) = descriptions(&mut run, true) {
            for (line, schema) in lines {
                run.describe(line, schema);
            }
        }
    } else {
        let line = result();
        if intact(&mut run, &line) {
            run.result(line);
        }
    }
    run.end()
}

#[cfg(test)]
mod tests {
    use super::{lookup, schema_digest};

    #[test]
    fn lookup_accepts_only_implemented_pairs() {
        assert!(lookup("plan.replay", 1).is_some());
        assert!(lookup("plan.replay", 2).is_none());
        assert!(lookup("plan.replay", 0).is_none());
        assert!(lookup("graph.export", 1).is_some());
        assert!(lookup("graph.export", 2).is_none());
        assert!(lookup("graph.export", 0).is_none());
        assert!(lookup("Plan.Replay", 1).is_none());
    }

    #[test]
    fn unrelated_sdl_content_changes_provenance_and_keeps_the_pair() {
        let original = include_bytes!("../schemas/taskalisk.graphql");
        let catalog = include_bytes!("../schemas/capabilities.graphql");
        let mut changed = original.to_vec();
        changed.extend_from_slice(b"\ntype UnrelatedTd02Probe { value: String! }\n");
        assert_ne!(
            schema_digest(original, catalog),
            schema_digest(&changed, catalog)
        );
        assert!(lookup("plan.replay", 1).is_some());
    }
}
