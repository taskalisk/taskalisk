//! Verify the bytes read once from the caller's graph before handing them off.
//! Never open paths from captured stdout or run a viewer.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Guard, Invocation, RETENTION, TOOL, VERSION};
use crate::parley::{self, Run, Start, schema_ref, schemas};
use crate::{artifacts, cli, render, replay, sha256};

pub(super) struct Request {
    sources: [PathBuf; 3],
    destination: PathBuf,
}

impl Request {
    pub(super) fn parse(words: &[String]) -> Option<Self> {
        let [
            _,
            verb,
            bundle_flag,
            bundle,
            plan_flag,
            plan,
            graph_flag,
            graph,
            target_flag,
            destination,
        ] = words
        else {
            return None;
        };
        if verb != "export"
            || bundle_flag != "--from-bundle"
            || plan_flag != "--plan"
            || graph_flag != "--graph"
            || target_flag != "--to"
            || [bundle, plan, graph, destination]
                .iter()
                .any(|s| s.is_empty() || s.starts_with('-'))
        {
            return None;
        }
        Some(Self {
            sources: [bundle.into(), plan.into(), graph.into()],
            destination: destination.into(),
        })
    }

    pub(super) fn execute(
        self,
        invocation: Invocation<'_>,
        guard: Guard,
        stdout: &mut dyn Write,
        stderr: &mut dyn Write,
    ) -> u8 {
        let cwd = invocation.cwd;
        let sources = self.sources.map(|path| cwd.join(path));
        let destination = cwd.join(self.destination);
        let reads = sources.each_ref().map(|path| cli::relative(path, cwd));
        let inputs = reads
            .iter()
            .zip(["observations", "plan", "graph"])
            .map(|(path, role)| json!({"path":path,"role":role}))
            .collect();
        let to = cli::relative(&destination, cwd);
        let mut start = Start {
            tool: TOOL,
            v: VERSION,
            command: "graph",
            cwd,
            argv: vec![],
            resolved: json!({"command":"graph","operation":"export","to":to}),
            inputs,
            effects: json!({"reads":reads,"writes":[to],"network":false,"idempotent":false}),
            secrets: invocation.secrets.clone(),
            secret_names: invocation.secret_names,
            human: None,
            retention: RETENTION,
        };
        let contract = guard.bind(&mut start);
        let mut protected: Vec<&Path> = sources.iter().map(PathBuf::as_path).collect();
        // A new leaf cannot be traced. Protect its parent, and protect an
        // existing destination too so pruning cannot turn a conflict into a write.
        protected.extend([contract, destination.parent().unwrap_or(cwd)]);
        if !matches!(destination.try_exists(), Ok(false)) {
            protected.push(&destination);
        }
        let mut run = match Run::start_with_inputs(start, stdout, stderr, &protected) {
            Ok(run) => run,
            Err(error) => {
                return parley::startup_failed(
                    TOOL,
                    VERSION,
                    &error,
                    false,
                    &invocation.secrets,
                    stderr,
                );
            }
        };
        guard.record(&mut run);
        if run.sinks_ready() {
            export(&mut run, &sources, &destination);
        }
        run.end()
    }
}

fn export(run: &mut Run<'_>, sources: &[PathBuf; 3], destination: &Path) {
    let Some(bundle) = replay::read_input(run, "--from-bundle", "bundle", &sources[0], Some(0))
    else {
        return;
    };
    let Some(plan) = replay::read_input(run, "--plan", "plan", &sources[1], Some(1)) else {
        return;
    };
    let Some(graph) = replay::read_input(run, "--graph", "graph", &sources[2], Some(2)) else {
        return;
    };
    let Some((bundle, outcome, profile)) = replay::planned(run, "--from-bundle", &bundle) else {
        return;
    };
    let display = replay::recorded_display(
        &bundle.parameters,
        &bundle.observations,
        &outcome,
        profile,
        None,
    );
    // Reconstruct the exact graph with the plan writer's schema projection.
    // A replacement artifact and a matching replacement digest cannot suffice.
    let verified = render::built(&bundle.parameters, &outcome, Some(&display))
        .ok()
        .filter(|(_, doc)| doc["ok"] == true && graph == artifacts::json(&artifacts::project(doc)))
        .and_then(|(expected, _)| verify(run, &plan, &graph, &expected));
    let Some(detail) = verified else {
        run.error(
            "graph.unverified",
            "the captured plan and graph did not match the offline replay",
            Some("Use the complete unredacted plan stdout and original dag.json for this bundle."),
            Some(false),
            None,
        );
        return;
    };
    if !run.sinks_ready() {
        return;
    }
    match write_new(destination, graph.as_bytes()) {
        Ok(()) => run.step(
            "exported the verified graph",
            "the bytes match the completed plan and offline replay",
            Some(detail),
        ),
        Err(error) => run.error(
            "graph.export_failed",
            "could not create the verified graph",
            Some("Inspect existing or partial output and retry with a new writable path."),
            Some(false),
            Some(json!({"reason":error.kind().to_string()})),
        ),
    }
}

fn write_new(destination: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create_new(destination)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Compare with Parley's own compact serialization. Parsing a JSON object
/// alone silently accepts a duplicate key and keeps only its last value.
fn record(raw: &str) -> Option<Value> {
    let line: Value = serde_json::from_str(raw).ok()?;
    (serde_json::to_vec(&line).ok()? == raw.as_bytes()).then_some(line)
}

struct Capture<'a> {
    lines: std::str::Lines<'a>,
    id: String,
    receipt: String,
    seq: u64,
}

impl<'a> Capture<'a> {
    fn start(plan: &'a str) -> Option<Self> {
        let mut lines = plan.lines();
        let first = record(lines.next()?)?;
        let id = first["run"].as_str()?;
        let receipt = first["paths"]["receipt"].as_str()?;
        if first["_schema"] != schema_ref(schemas::BOOTSTRAP)
            || first["event"] != "run"
            || first["tool"] != TOOL
            || first["v"] != VERSION
            || first["seq"] != 0
            || !first["t"].is_u64()
            || id.len() != 26
            || !id
                .bytes()
                .all(|b| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b))
            || receipt.rsplit(['/', '\\']).next()? != format!("{id}.jsonl")
        {
            return None;
        }
        Some(Self {
            lines,
            id: id.into(),
            receipt: receipt.into(),
            seq: 0,
        })
    }

    fn next(&mut self, expected: Option<&Value>) -> Option<Value> {
        let raw = self.lines.next()?;
        let mut line: Value = serde_json::from_str(raw).ok()?;
        let fields = line.as_object_mut()?;
        let seq = fields.get("seq")?.as_u64()?;
        if seq <= self.seq || fields.get("run")? != &self.id || !fields.get("t")?.is_u64() {
            return None;
        }
        self.seq = seq;
        if let Some(expected) = expected {
            // Reuse the original numeric values from the replay. Re-parsing a
            // float from stdout can round differently on its way back to text.
            let mut replayed = expected.clone();
            for key in ["seq", "run", "t"] {
                replayed[key] = fields.remove(key)?;
            }
            return (serde_json::to_vec(&replayed).ok()? == raw.as_bytes()).then_some(replayed);
        }
        (serde_json::to_vec(&line).ok()? == raw.as_bytes()).then_some(line)
    }

    fn artifacts(&mut self, digest: &str, bytes: usize) -> Option<()> {
        let directory = self.receipt.strip_suffix(".jsonl")?.replace('\\', "/");
        for (kind, name) in [
            ("graph", "dag.json"),
            ("mermaid", "dag.md"),
            ("dot", "dag.dot"),
            ("html", "dag.html"),
            ("manifest", "manifest.json"),
        ] {
            let item = self.next(None)?;
            let hash = item["sha256"].as_str()?;
            if item["_schema"] != schema_ref(artifacts::ARTIFACT_SCHEMA)
                || item["event"] != "artifact"
                || item["kind"] != kind
                || item["path"].as_str()?.replace('\\', "/") != format!("{directory}/{name}")
                || hash.len() != 64
                || !hash.bytes().all(|b| b.is_ascii_hexdigit())
                || !item["bytes"].is_u64()
                || (kind == "graph" && (hash != digest || item["bytes"] != bytes))
            {
                return None;
            }
        }
        Some(())
    }

    fn finish(mut self) -> Option<String> {
        let end = self.next(None)?;
        if end["_schema"] != schema_ref(schemas::END)
            || end["event"] != "end"
            || end["status"] != 0
            || end["receipt"] != self.receipt
            || end["redacted"] != false
            || self.lines.next().is_some()
        {
            return None;
        }
        Some(self.id)
    }
}

fn verify(run: &Run<'_>, plan: &str, graph: &str, expected: &[Value]) -> Option<Value> {
    let mut capture = Capture::start(plan)?;
    if expected.first()?["ok"] != true || run.contains_declared_secret(graph) {
        return None;
    }
    for row in expected {
        capture.next(Some(row))?;
    }
    let digest = sha256::hex(graph.as_bytes());
    capture.artifacts(&digest, graph.len())?;
    let id = capture.finish()?;
    Some(
        json!({"source_run":id,"artifact_hash":expected.first()?["artifact_hash"],"sha256":digest,"bytes":graph.len()}),
    )
}
