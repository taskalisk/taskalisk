//! The Parley writer envelope (spec 0.2.1). The reference implementation
//! in `tests/vendor/parley/` is used only to validate test output.
//!
//! A [`Run`] owns everything the protocol asks of a program beside its
//! results: the bootstrap line, one sequence across stdout, stderr and the
//! receipt, the receipt under `.parley/receipts/<run>.jsonl` with its head,
//! steps, a copy of every result and error, the declared inputs and `inv`,
//! and `end`; the redaction of declared secrets; sidecars for receipt lines
//! over 65,536 bytes; retention by count; and `--human` prose. A usage
//! error never gets this far: [`startup_failed`] writes the one line a run
//! that cannot start writes.
//!
//! Every line is one compact JSON object with its keys in sorted order.
//!
//! Not ported: the state-directory fallback when `.parley` is not usable
//! (a receipt that cannot be created is a startup failure here), the
//! relocation when `.parley/.gitignore` is a user's file (it is created
//! when absent and otherwise left alone), the capture of stray output, the
//! redaction of a secret inside an object key, and `--dry-run`.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::sha256;

mod archive;
mod input_path;

/// The text a declared secret's value is replaced with.
pub const REDACTED: &str = "[redacted]";
/// A receipt line longer than this many bytes is stored beside the receipt.
const SIDECAR_THRESHOLD: usize = 65_536;
/// An incomplete receipt older than this may be deleted by retention.
const INCOMPLETE_GRACE_MS: u128 = 24 * 60 * 60 * 1000;

/// The writer's own message types, by id and version.
pub mod schemas {
    /// `parley.run.bootstrap`
    pub const BOOTSTRAP: (&str, &str) = ("parley.run.bootstrap", "1.1.1");
    /// `parley.receipt.head`
    pub const HEAD: (&str, &str) = ("parley.receipt.head", "2.0.0");
    /// `parley.receipt.step`
    pub const STEP: (&str, &str) = ("parley.receipt.step", "1.0.0");
    /// `parley.receipt.inputs`
    pub const INPUTS: (&str, &str) = ("parley.receipt.inputs", "1.0.0");
    /// `parley.error`
    pub const ERROR: (&str, &str) = ("parley.error", "2.0.0");
    /// `parley.end`
    pub const END: (&str, &str) = ("parley.end", "1.0.0");
    /// `parley.startup.failed`
    pub const STARTUP_FAILED: (&str, &str) = ("parley.startup.failed", "1.0.0");
    /// `parley.sidecar`
    pub const SIDECAR: (&str, &str) = ("parley.sidecar", "1.0.0");
    /// `parley.redaction`
    pub const REDACTION: (&str, &str) = ("parley.redaction", "1.0.0");
    /// `parley.command`
    pub const COMMAND: (&str, &str) = ("parley.command", "1.0.0");
    /// `parley.schema`
    pub const SCHEMA: (&str, &str) = ("parley.schema", "1.0.0");
}

/// The `_schema` member of a line.
#[must_use]
pub fn schema_ref((id, version): (&str, &str)) -> Value {
    json!({"id": id, "version": version})
}

/// Milliseconds since the epoch.
#[must_use]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A ULID: ten characters of millisecond time and sixteen of randomness,
/// Crockford base32, so run ids sort by creation time (spec 2.1).
#[must_use]
pub fn ulid(ms: u64) -> String {
    let mut head = [0_u8; 10];
    let mut t = ms;
    for slot in head.iter_mut().rev() {
        *slot = CROCKFORD[usize::try_from(t % 32).unwrap_or(0)];
        t /= 32;
    }
    let mut out: String = head.iter().map(|&b| char::from(b)).collect();
    out.extend(
        random_bytes()
            .iter()
            .map(|&b| char::from(CROCKFORD[usize::from(b & 31)])),
    );
    out
}

/// Sixteen bytes from the system's random source; when it cannot be read,
/// bytes derived from the clock and the process, which still differ per run.
fn random_bytes() -> [u8; 16] {
    let mut bytes = [0_u8; 16];
    let read = File::open("/dev/urandom").and_then(|mut f| {
        std::io::Read::read_exact(&mut f, &mut bytes)?;
        Ok(())
    });
    if read.is_err() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seed = format!("{nanos}:{}", std::process::id());
        let digest = sha256::hex(seed.as_bytes());
        for (slot, b) in bytes.iter_mut().zip(digest.bytes()) {
            *slot = b;
        }
    }
    bytes
}

/// The canonical JSON of a value: keys sorted, no whitespace, UTF-8.
#[must_use]
pub fn canonical(value: &Value) -> String {
    // serde_json's map is ordered by key, and it writes compact JSON.
    value.to_string()
}

/// `inv` (spec 2.2), the writer's derivation: SHA-256 over the canonical
/// JSON of `{tool, v, command, resolved, inputs: [{path, role?, sha256}]}`.
/// `None` when an input has no digest.
#[must_use]
pub fn inv(
    tool: &str,
    v: &str,
    command: &str,
    resolved: &Value,
    inputs: &[Value],
) -> Option<String> {
    let mut pre = Vec::new();
    for input in inputs {
        let mut d = Map::new();
        d.insert("path".into(), input.get("path")?.clone());
        if let Some(role) = input
            .get("role")
            .filter(|r| r.as_str().is_some_and(|r| !r.is_empty()))
        {
            d.insert("role".into(), role.clone());
        }
        d.insert("sha256".into(), input.get("sha256")?.clone());
        pre.push(Value::Object(d));
    }
    let text = canonical(&json!({
        "tool": tool, "v": v, "command": command, "resolved": resolved, "inputs": pre,
    }));
    Some(sha256::hex(text.as_bytes()))
}

/// The string fields a writer-built record (the receipt head and
/// `receipt.inputs`) keeps unscrubbed, at any depth: digests, the public
/// identity the record carries, a bookkeeping entry's `op` and an input's
/// `error` code, whose values the released schemas constrain. The vendored
/// Python writer's `DIGEST_KEYS`.
const WRITER_KEEP: &[&str] = &[
    "sha256", "inv", "tool", "v", "name", "id", "version", "code", "op", "error",
];

/// Replaces each secret value in every string of `value`, and records the
/// JSON Pointer of each string it changed.
pub fn scrub(value: &mut Value, secrets: &[String], pointer: &str, found: &mut Vec<String>) {
    scrub_keeping(value, secrets, pointer, found, &[]);
}

/// [`scrub`], leaving alone a string held directly under a key in `keep`.
fn scrub_keeping(
    value: &mut Value,
    secrets: &[String],
    pointer: &str,
    found: &mut Vec<String>,
    keep: &[&str],
) {
    match value {
        Value::String(text) => {
            if !secrets.iter().any(|secret| text.contains(secret.as_str())) {
                return;
            }
            // Longest value first, as the vendored writer's
            // `replace_secrets` does, so a secret that contains another is
            // replaced whole and leaves no tail.
            let mut ordered: Vec<&String> = secrets.iter().collect();
            ordered.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
            for secret in ordered {
                if text.contains(secret.as_str()) {
                    *text = text.replace(secret.as_str(), REDACTED);
                }
            }
            found.push(pointer.to_owned());
        }
        Value::Array(items) => {
            for (i, item) in items.iter_mut().enumerate() {
                scrub_keeping(item, secrets, &format!("{pointer}/{i}"), found, keep);
            }
        }
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if item.is_string() && keep.contains(&key.as_str()) {
                    continue;
                }
                let escaped = key.replace('~', "~0").replace('/', "~1");
                scrub_keeping(item, secrets, &format!("{pointer}/{escaped}"), found, keep);
            }
        }
        _ => {}
    }
}

/// Where each copy of a record goes.
#[derive(Clone, Copy)]
struct To {
    stdout: bool,
    stderr: bool,
    receipt: bool,
}

/// Turns a line into prose for `--human`: `None` for the default rendering,
/// `Some("")` to print nothing.
pub type Human = fn(&Value) -> Option<String>;

/// What a run needs to start.
pub struct Start<'a> {
    /// The tool's name.
    pub tool: &'a str,
    /// The tool's version.
    pub v: &'a str,
    /// The command.
    pub command: &'a str,
    /// The working directory; the receipt goes under its `.parley`.
    pub cwd: &'a Path,
    /// The redacted argument vector.
    pub argv: Vec<String>,
    /// The resolved question and options.
    pub resolved: Value,
    /// The declared inputs (`path`, `role`), without digests.
    pub inputs: Vec<Value>,
    /// What the command reads, writes and touches (`effects`).
    pub effects: Value,
    /// The values of the declared secrets that are set.
    pub secrets: Vec<String>,
    /// The names of the declared secret variables that are set.
    pub secret_names: Vec<String>,
    /// The `--human` renderer, when asked for.
    pub human: Option<Human>,
    /// How many receipts of this tool to keep.
    pub retention: usize,
}

/// Why a run could not start: a `parley.startup.failed` line.
#[derive(Debug)]
pub struct StartupFailure {
    /// The `startup.` code.
    pub code: &'static str,
    /// What is wrong.
    pub problem: String,
    /// What to do.
    pub remedy: String,
}

/// Writes the one line of a run that cannot start, to stderr, and returns 3;
/// 4 when that line cannot be written or flushed (an output failure).
pub fn startup_failed(
    tool: &str,
    v: &str,
    failure: &StartupFailure,
    human: bool,
    secrets: &[String],
    stderr: &mut dyn Write,
) -> u8 {
    startup_failed_with(tool, v, failure, human, secrets, stderr, || ulid(now_ms()))
}

/// [`startup_failed`], drawing candidate run ids from `next`.
fn startup_failed_with(
    tool: &str,
    v: &str,
    failure: &StartupFailure,
    human: bool,
    secrets: &[String],
    stderr: &mut dyn Write,
    mut next: impl FnMut() -> String,
) -> u8 {
    let mut problem = Value::String(failure.problem.clone());
    scrub(&mut problem, secrets, "", &mut Vec::new());
    // The same 17 draws as a run's id (flyingrobots/taskalisk#320). The line
    // names no receipt path, so the id alone is judged: it holds no secret.
    let carries = |id: &str| secrets.iter().any(|s| id.contains(s.as_str()));
    let run = draw_id(carries, &mut next).unwrap_or_else(|_| fallback_id(secrets));
    let line = json!({
        "event": "startup.failed", "t": now_ms(), "seq": 0, "run": run,
        "tool": tool, "v": v, "code": failure.code, "problem": problem,
        "remedy": failure.remedy, "_schema": schema_ref(schemas::STARTUP_FAILED),
    });
    let text = if human {
        format!(
            "startup failed {}: {} ({})\n",
            failure.code,
            line["problem"].as_str().unwrap_or_default(),
            failure.remedy
        )
    } else {
        format!("{line}\n")
    };
    if write(stderr, &text) { 3 } else { 4 }
}

/// One execution: a single sequence across stdout, stderr and the receipt;
/// the bootstrap line first, the head next, `end` last.
pub struct Run<'w> {
    tool: String,
    v: String,
    command: String,
    id: String,
    seq: u64,
    resolved: Value,
    inputs: Vec<Value>,
    stdout: &'w mut dyn Write,
    stderr: &'w mut dyn Write,
    receipt: File,
    receipt_path: PathBuf,
    receipt_dir: PathBuf,
    secrets: Vec<String>,
    human: Option<Human>,
    redacted_any: bool,
    error_reported: bool,
    sink_failed: bool,
    supplied: Vec<Option<Value>>,
    bookkeeping: Value,
}

impl<'w> Run<'w> {
    /// Creates the receipt, writes the bootstrap line and the receipt head,
    /// and applies retention.
    ///
    /// # Errors
    ///
    /// A [`StartupFailure`] when no receipt can be created.
    pub fn start(
        start: Start<'_>,
        stdout: &'w mut dyn Write,
        stderr: &'w mut dyn Write,
    ) -> Result<Self, StartupFailure> {
        Self::start_with_input(start, stdout, stderr, None)
    }

    /// Starts a run without pruning the receipt that contains its input.
    pub(crate) fn start_with_input(
        start: Start<'_>,
        stdout: &'w mut dyn Write,
        stderr: &'w mut dyn Write,
        input: Option<&Path>,
    ) -> Result<Self, StartupFailure> {
        Self::start_with_inputs(start, stdout, stderr, input.as_slice())
    }

    /// Starts a run while protecting every input path from receipt retention.
    pub(crate) fn start_with_inputs(
        start: Start<'_>,
        stdout: &'w mut dyn Write,
        stderr: &'w mut dyn Write,
        input_paths: &[&Path],
    ) -> Result<Self, StartupFailure> {
        Self::open(
            start,
            stdout,
            stderr,
            input_paths,
            archive::setting().as_deref(),
        )
    }

    /// Starts a run whose retention archives to `archive`, when given,
    /// instead of deleting.
    fn open(
        start: Start<'_>,
        stdout: &'w mut dyn Write,
        stderr: &'w mut dyn Write,
        input_paths: &[&Path],
        archive: Option<&Path>,
    ) -> Result<Self, StartupFailure> {
        let parley = start.cwd.join(".parley");
        let receipt_dir = parley.join("receipts");
        let unwritable = |error: &std::io::Error| StartupFailure {
            code: "startup.receipt_unwritable",
            problem: format!(
                "no writable receipt location: {} is not usable ({error})",
                parley.display()
            ),
            remedy: "make .parley writable, or run from a writable directory".to_owned(),
        };
        // Every path a line names is under the receipt directory; one that
        // carries a declared secret cannot be printed (the Python writer
        // relocates first, and refuses only when every location carries it).
        let shown = receipt_dir.to_string_lossy();
        if start.secrets.iter().any(|s| shown.contains(s.as_str())) {
            return Err(StartupFailure {
                code: "startup.secret_in_path",
                problem: format!(
                    "the receipt path {shown} would carry a declared secret value, so no line can name it"
                ),
                remedy: "run from a directory whose path does not contain the secret".to_owned(),
            });
        }
        let id = choose_id(&receipt_dir, &start.secrets, || ulid(now_ms()))?;
        fs::create_dir_all(&parley).map_err(|e| unwritable(&e))?;
        if let Some(why) = hygiene(&parley, &id).map_err(|e| unwritable(&e))? {
            return Err(StartupFailure {
                code: "startup.receipt_stageable",
                problem: format!("{why}; git add would stage a receipt"),
                remedy:
                    "make .parley/.gitignore the one line *, or remove it so the writer creates it"
                        .to_owned(),
            });
        }
        fs::create_dir_all(&receipt_dir).map_err(|e| unwritable(&e))?;
        let mut resolved = start.resolved;
        let mut resolved_found = Vec::new();
        scrub(&mut resolved, &start.secrets, "", &mut resolved_found);
        // The descriptors are kept redacted, as `resolved` is: the head and
        // `receipt.inputs` show them, and `inv` covers them (spec 2.2, the
        // vendored writer's derivation). Nothing looks an input up by its
        // recorded path: replay and retention use the path they were given.
        let mut inputs = start.inputs;
        let mut input_indexes = Vec::new();
        for (index, input) in inputs.iter_mut().enumerate() {
            let mut found = Vec::new();
            scrub(input, &start.secrets, "", &mut found);
            if !found.is_empty() {
                input_indexes.push(index);
            }
        }
        let receipt_path = receipt_dir.join(format!("{id}.jsonl"));
        let receipt = OpenOptions::new()
            .append(true)
            .create_new(true)
            .open(&receipt_path)
            .map_err(|e| unwritable(&e))?;
        let supplied = vec![None; inputs.len()];
        let mut run = Self {
            tool: start.tool.to_owned(),
            v: start.v.to_owned(),
            command: start.command.to_owned(),
            id,
            seq: 0,
            resolved,
            inputs,
            stdout,
            stderr,
            receipt,
            receipt_path,
            receipt_dir,
            secrets: start.secrets,
            human: start.human,
            redacted_any: false,
            error_reported: false,
            sink_failed: false,
            supplied,
            bookkeeping: Value::Null,
        };
        run.bookkeeping = bookkeeping(&run.receipt_dir, &parley, archive);
        let inv = if run.inputs.is_empty() {
            inv(&run.tool, &run.v, &run.command, &run.resolved, &[])
        } else {
            None
        };
        run.bootstrap(inv.as_deref());
        run.head(
            inv.as_deref(),
            &start.argv,
            start.effects,
            &start.secret_names,
            &resolved_found,
            &input_indexes,
        );
        let retention = Retention {
            tool: start.tool,
            count: start.retention,
            cwd: start.cwd,
            archive,
        };
        run.retain(&retention, input_paths);
        Ok(run)
    }

    /// The run id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The receipt's absolute path.
    #[must_use]
    pub fn receipt_path(&self) -> &Path {
        &self.receipt_path
    }

    /// The receipt head: the argument vector, the resolved question, the
    /// declared inputs and the effects, with the bookkeeping, every one
    /// redacted. `redacted` names the argv indexes, the pointers into
    /// `resolved` and the input indexes that carried a secret; a replaced
    /// effect gets its `redaction` record (spec 5.3).
    fn head(
        &mut self,
        inv: Option<&str>,
        argv: &[String],
        effects: Value,
        secret_names: &[String],
        resolved_found: &[String],
        input_indexes: &[usize],
    ) {
        let mut effects = effects;
        effects["bookkeeping"] = self.bookkeeping.clone();
        let mut head = Map::new();
        head.insert("event".into(), json!("receipt.head"));
        head.insert("tool".into(), json!(self.tool));
        head.insert("v".into(), json!(self.v));
        if let Some(inv) = inv {
            head.insert("inv".into(), json!(inv));
        }
        let mut argv = json!(argv);
        let mut argv_found = Vec::new();
        scrub(&mut argv, &self.secrets, "", &mut argv_found);
        head.insert("argv".into(), argv);
        head.insert("resolved".into(), self.resolved.clone());
        let mut redacted = Map::new();
        if !argv_found.is_empty() {
            let indexes: Vec<u64> = argv_found
                .iter()
                .filter_map(|p| p.trim_start_matches('/').parse().ok())
                .collect();
            redacted.insert("argv".into(), json!(indexes));
        }
        if !resolved_found.is_empty() {
            // Pointers into the already-scrubbed `resolved`, as the Python
            // writer records them.
            redacted.insert("resolved".into(), json!(resolved_found));
        }
        if !input_indexes.is_empty() {
            redacted.insert("inputs".into(), json!(input_indexes));
        }
        if !secret_names.is_empty() {
            redacted.insert("env".into(), json!(secret_names));
        }
        if !redacted.is_empty() {
            self.redacted_any = true;
            head.insert("redacted".into(), Value::Object(redacted));
        }
        head.insert("inputs".into(), json!(self.inputs));
        head.insert("effects".into(), effects);
        self.emit(
            To {
                stdout: false,
                stderr: false,
                receipt: true,
            },
            Value::Object(head),
            schemas::HEAD,
            true,
        );
    }

    /// The bookkeeping the run may perform, declared ahead (spec 4.3).
    #[must_use]
    pub fn bookkeeping(&self) -> Value {
        self.bookkeeping.clone()
    }

    fn bootstrap(&mut self, inv: Option<&str>) {
        let mut line = Map::new();
        line.insert("event".into(), json!("run"));
        line.insert("tool".into(), json!(self.tool));
        line.insert("v".into(), json!(self.v));
        if let Some(inv) = inv {
            line.insert("inv".into(), json!(inv));
        }
        line.insert(
            "paths".into(),
            json!({"receipt": self.receipt_path.display().to_string()}),
        );
        self.emit(
            To {
                stdout: true,
                stderr: false,
                receipt: false,
            },
            Value::Object(line),
            schemas::BOOTSTRAP,
            false,
        );
    }

    /// A result: to stdout and the receipt. `line` carries `event` and
    /// `_schema`.
    pub fn result(&mut self, line: Value) {
        let schema = schema_of(&line);
        self.emit(
            To {
                stdout: true,
                stderr: false,
                receipt: true,
            },
            line,
            (&schema.0, &schema.1),
            false,
        );
    }

    /// Show a user-requested preview without copying its draft body into a receipt.
    pub(crate) fn preview(&mut self, line: Value) {
        let schema = schema_of(&line);
        self.emit(
            To {
                stdout: true,
                stderr: false,
                receipt: false,
            },
            line,
            (&schema.0, &schema.1),
            false,
        );
    }

    /// A description (`parley.command`, `parley.schema`): to stdout and the
    /// receipt.
    pub fn describe(&mut self, line: Value, schema: (&str, &str)) {
        self.emit(
            To {
                stdout: true,
                stderr: false,
                receipt: true,
            },
            line,
            schema,
            false,
        );
    }

    /// One decision and why: the receipt only.
    pub fn step(&mut self, decision: &str, because: &str, detail: Option<Value>) {
        let mut line = Map::new();
        line.insert("event".into(), json!("receipt.step"));
        line.insert("decision".into(), json!(decision));
        line.insert("because".into(), json!(because));
        if let Some(detail) = detail {
            line.insert("detail".into(), detail);
        }
        self.emit(
            To {
                stdout: false,
                stderr: false,
                receipt: true,
            },
            Value::Object(line),
            schemas::STEP,
            false,
        );
    }

    /// A structured error (spec 6): to stderr and the receipt. The run then
    /// ends with status 2.
    pub fn error(
        &mut self,
        code: &str,
        problem: &str,
        remedy: Option<&str>,
        retryable: Option<bool>,
        detail: Option<Value>,
    ) {
        let mut line = Map::new();
        line.insert("event".into(), json!("error"));
        line.insert("code".into(), json!(code));
        line.insert("problem".into(), json!(problem));
        if let Some(remedy) = remedy {
            line.insert("remedy".into(), json!(remedy));
        }
        if let Some(retryable) = retryable {
            line.insert("retryable".into(), json!(retryable));
        }
        if let Some(detail) = detail {
            line.insert("detail".into(), detail);
        }
        self.emit(
            To {
                stdout: false,
                stderr: true,
                receipt: true,
            },
            Value::Object(line),
            schemas::ERROR,
            false,
        );
        self.error_reported = true;
    }

    /// Records that an output sink failed: the run ends with status 4,
    /// even after a reported error (spec 3.4). The caller reports what
    /// failed first.
    pub(crate) const fn sink_failed(&mut self) {
        self.sink_failed = true;
    }

    /// A guarded operation must be able to record admission before starting.
    pub(crate) const fn sinks_ready(&self) -> bool {
        !self.sink_failed
    }

    /// Replaces every declared secret's value in every string of `value`,
    /// as each line is scrubbed, and returns the JSON Pointer of each
    /// string it changed.
    pub fn redact(&self, value: &mut Value) -> Vec<String> {
        let mut found = Vec::new();
        scrub(value, &self.secrets, "", &mut found);
        found
    }

    /// Whether text contains a value the writer is configured to redact.
    pub(crate) fn contains_declared_secret(&self, text: &str) -> bool {
        self.secrets
            .iter()
            .any(|secret| text.contains(secret.as_str()))
    }

    /// Stores `text` as `name` in the run's own directory beside its
    /// receipt, `.parley/receipts/<run>/`, where its sidecars go, so that
    /// retention deletes it with the receipt and `.parley/.gitignore` keeps
    /// it out of git. The file is created new, never overwritten. Returns
    /// its path relative to the receipt directory, as a sidecar's is
    /// written.
    ///
    /// Redact `text` first ([`Run::redact`]).
    ///
    /// # Errors
    ///
    /// The I/O error when it cannot be written, or an `InvalidData` error,
    /// with nothing written, when `text` still holds a declared secret's
    /// value (inside an object key, which [`Run::redact`] does not reach).
    pub fn store(&self, name: &str, text: &str) -> std::io::Result<String> {
        if self.contains_declared_secret(text) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a declared secret's value is in an object key, which is not redacted",
            ));
        }
        let rel = format!("{}/{name}", self.id);
        fs::create_dir_all(self.receipt_dir.join(&self.id))?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.receipt_dir.join(&rel))?;
        file.write_all(text.as_bytes())?;
        file.flush()?;
        Ok(rel)
    }

    /// Supplies the bytes of the declared input, whose digest the receipt
    /// carries and `inv` covers.
    pub fn input(&mut self, data: &str) {
        self.supplied
            .fill(Some(json!(sha256::hex(data.as_bytes()))));
    }

    /// Supplies one input in the order of the descriptors declared at start.
    pub(crate) fn input_at(&mut self, index: usize, data: &str) {
        self.supplied[index] = Some(json!(sha256::hex(data.as_bytes())));
    }

    fn finalise_inputs(&mut self) {
        if self.inputs.is_empty() {
            return;
        }
        let inputs: Vec<Value> = self
            .inputs
            .iter()
            .zip(&self.supplied)
            .map(|(decl, supplied)| {
                let mut d = decl.clone();
                match supplied {
                    Some(digest) => d["sha256"] = digest.clone(),
                    None => d["error"] = json!("input.unreadable"),
                }
                d
            })
            .collect();
        let mut line = Map::new();
        line.insert("event".into(), json!("receipt.inputs"));
        if let Some(inv) = inv(&self.tool, &self.v, &self.command, &self.resolved, &inputs) {
            line.insert("inv".into(), json!(inv));
        }
        line.insert("inputs".into(), json!(inputs));
        self.emit(
            To {
                stdout: false,
                stderr: false,
                receipt: true,
            },
            Value::Object(line),
            schemas::INPUTS,
            true,
        );
    }

    /// Closes the run and returns the exit status: 2 when an error was
    /// reported, 4 when a sink failed, else 0.
    #[must_use]
    pub fn end(self) -> u8 {
        self.end_with(0)
    }

    /// Closes the run with `status` when nothing overrides it, as the
    /// writer's `end(status)` does: 4 when a sink failed, 2 when an error
    /// was reported (a run that reported one never ends 0), and 2 for 3,
    /// which only a run that never started exits with (spec 3.4).
    #[must_use]
    pub fn end_with(mut self, status: u8) -> u8 {
        self.finalise_inputs();
        let status: u8 = if self.sink_failed {
            4
        } else if self.error_reported || status == 3 {
            2
        } else {
            status
        };
        self.seq += 1;
        let line = json!({
            "event": "end", "t": now_ms(), "seq": self.seq, "run": self.id, "status": status,
            "receipt": self.receipt_path.display().to_string(), "redacted": self.redacted_any,
            "_schema": schema_ref(schemas::END),
        });
        let prose = match self.human {
            Some(_) if status == 0 => format!(
                "run {}; receipt at {}\n",
                self.id,
                self.receipt_path.display()
            ),
            Some(_) => format!(
                "end: status {status}{}; receipt at {}\n",
                if self.redacted_any {
                    ", receipt redacted"
                } else {
                    ""
                },
                self.receipt_path.display()
            ),
            None => format!("{line}\n"),
        };
        let out_ok = prose.is_empty() || write(self.stdout, &prose);
        let receipt_ok = write(&mut self.receipt, &format!("{line}\n"));
        if out_ok && receipt_ok { status } else { 4 }
    }

    /// Writes one record: the envelope added, every string scrubbed of the
    /// declared secrets, each copy to its sink. A `writer`-built record (the
    /// head and `receipt.inputs`) keeps the strings under [`WRITER_KEEP`]
    /// and the head's `redacted`, whose indexes and pointers name places
    /// already scrubbed, as the vendored writer's `_scrub_payload` does.
    fn emit(&mut self, to: To, line: Value, schema: (&str, &str), writer: bool) {
        let Value::Object(mut fields) = line else {
            return;
        };
        fields.remove("_schema");
        let event = fields.remove("event").unwrap_or(Value::Null);
        let verbatim = if writer {
            fields.remove("redacted")
        } else {
            None
        };
        let mut payload = Value::Object(fields);
        let mut found = Vec::new();
        let keep = if writer { WRITER_KEEP } else { &[] };
        scrub_keeping(&mut payload, &self.secrets, "", &mut found, keep);
        let Value::Object(mut record) = payload else {
            return;
        };
        if let Some(redacted) = verbatim {
            record.insert("redacted".into(), redacted);
        }
        let seq = if event == json!("run") {
            0
        } else {
            self.seq + 1
        };
        self.seq = seq;
        record.insert("event".into(), event);
        record.insert("t".into(), json!(now_ms()));
        record.insert("seq".into(), json!(seq));
        record.insert("run".into(), json!(self.id));
        record.insert("_schema".into(), schema_ref(schema));
        let record = Value::Object(record);
        let text = format!("{record}\n");
        if to.stdout {
            let out = self.prose(&record).unwrap_or_else(|| text.clone());
            if !out.is_empty() && !write(self.stdout, &out) {
                self.sink_failed = true;
            }
        }
        if to.stderr {
            let out = self.prose(&record).unwrap_or_else(|| text.clone());
            if !out.is_empty() && !write(self.stderr, &out) {
                self.sink_failed = true;
            }
        }
        if to.receipt {
            if text.len() - 1 > SIDECAR_THRESHOLD && schema != schemas::HEAD {
                self.sidecar(seq, &text[..text.len() - 1]);
            } else if !write(&mut self.receipt, &text) {
                self.sink_failed = true;
            }
        }
        for pointer in found {
            self.redacted_any = true;
            self.seq += 1;
            let redaction = json!({
                "event": "redaction", "t": now_ms(), "seq": self.seq, "run": self.id,
                "in": seq, "at": pointer, "_schema": schema_ref(schemas::REDACTION),
            });
            if !write(&mut self.receipt, &format!("{redaction}\n")) {
                self.sink_failed = true;
            }
        }
    }

    /// `None` for JSON, else the prose of a line under `--human`.
    fn prose(&self, record: &Value) -> Option<String> {
        let human = self.human?;
        let text = human(record).unwrap_or_else(|| match record["event"].as_str() {
            Some("run") => String::new(),
            Some(event @ ("error" | "warning")) => {
                let remedy = record["remedy"]
                    .as_str()
                    .map_or_else(String::new, |r| format!(" ({r})"));
                format!(
                    "{event} {}: {}{remedy}",
                    record["code"].as_str().unwrap_or_default(),
                    record["problem"].as_str().unwrap_or_default()
                )
            }
            Some(event) => format!("{event}: {record}"),
            None => record.to_string(),
        });
        Some(if text.is_empty() || text.ends_with('\n') {
            text
        } else {
            text + "\n"
        })
    }

    /// Stores a long receipt line beside the receipt, and a `sidecar`
    /// record in its place.
    fn sidecar(&mut self, source: u64, text: &str) {
        let rel = format!("{}/{source}.json", self.id);
        let dir = self.receipt_dir.join(&self.id);
        let stored = fs::create_dir_all(&dir).and_then(|()| {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.receipt_dir.join(&rel))?;
            file.write_all(text.as_bytes())
        });
        if stored.is_err() {
            // The receipt keeps the record inline; the run ends with 4.
            self.sink_failed = true;
            let _ = write(&mut self.receipt, &format!("{text}\n"));
            return;
        }
        self.seq += 1;
        let line = json!({
            "event": "sidecar", "t": now_ms(), "seq": self.seq, "run": self.id,
            "source": source, "path": rel, "bytes": text.len(),
            "sha256": sha256::hex(text.as_bytes()), "_schema": schema_ref(schemas::SIDECAR),
        });
        if !write(&mut self.receipt, &format!("{line}\n")) {
            self.sink_failed = true;
        }
    }

    /// Past `count` receipts of this tool, deletes the oldest completed ones
    /// with their sidecars, or moves them to the archive when one is
    /// configured; other tools' receipts are never touched.
    fn retain(&mut self, retention: &Retention<'_>, input_paths: &[&Path]) {
        let (tool, count) = (retention.tool, retention.count);
        let Ok(entries) = fs::read_dir(&self.receipt_dir) else {
            return;
        };
        let own = format!("{}.jsonl", self.id);
        let mut mine: Vec<(SystemTime, String)> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let path = entry.path();
                let head: Value = serde_json::from_str(first_line(&path)?.as_str()).ok()?;
                (path.extension().is_some_and(|x| x == "jsonl")
                    && head["event"] == "receipt.head"
                    && head["tool"] == tool)
                    .then_some(())?;
                Some((entry.metadata().ok()?.modified().ok()?, name))
            })
            .collect();
        let total = mine.len();
        if total <= count {
            return;
        }
        let protected: Option<Vec<_>> = input_paths
            .iter()
            .map(|path| input_path::receipts(path, &self.receipt_dir))
            .collect();
        let Some(protected) = protected else {
            self.step(
                "retention deferred",
                "this run could not determine which receipts its selected input paths need",
                None,
            );
            return;
        };
        mine.retain(|(_, name)| {
            *name != own
                && !protected.iter().any(|receipts| {
                    receipts.contains(&self.receipt_dir.join(name))
                        || receipts
                            .contains(&self.receipt_dir.join(name.trim_end_matches(".jsonl")))
                })
        });
        mine.sort();
        let now = SystemTime::now();
        let eligible = mine.into_iter().filter_map(|(modified, name)| {
            let old = now
                .duration_since(modified)
                .is_ok_and(|age| age.as_millis() > INCOMPLETE_GRACE_MS);
            (has_ended(&self.receipt_dir.join(&name)) || old).then_some(name)
        });
        let excess = total - count;
        if let Some(archive) = retention.archive {
            let eligible: Vec<String> = eligible.collect();
            self.archive(archive, retention, total, excess, eligible);
            return;
        }
        let mut deleted = Vec::new();
        for name in eligible {
            if deleted.len() >= excess {
                break;
            }
            if fs::remove_file(self.receipt_dir.join(&name)).is_err() {
                continue;
            }
            let _ = fs::remove_dir_all(self.receipt_dir.join(name.trim_end_matches(".jsonl")));
            deleted.push(name);
        }
        let decision = format!("retention: deleted {} receipt bundle(s)", deleted.len());
        let because = format!(
            "{total} receipts of {tool} exceeded its retention count of {count}; the oldest eligible bundles of this tool are deleted with their sidecars; the current input and other tools' receipts are kept (spec section 5.1)"
        );
        self.step(&decision, &because, Some(json!({"receipts": deleted})));
    }

    /// Moves the oldest `excess` of the `eligible` bundles, oldest first,
    /// to `archive`, and records the moves in one retention step. Nothing is
    /// deleted: a bundle that cannot be moved stays where it is, and an
    /// archive that cannot be used keeps every receipt.
    fn archive(
        &mut self,
        archive: &Path,
        retention: &Retention<'_>,
        total: usize,
        excess: usize,
        eligible: Vec<String>,
    ) {
        let (tool, count) = (retention.tool, retention.count);
        let shown = archive.display().to_string();
        if let Err(refusal) = archive::prepare(archive, retention.cwd) {
            let (why, error) = match refusal {
                archive::Refusal::NotAbsolute => ("the archive path is not absolute", None),
                archive::Refusal::InsideWorkingDirectory => {
                    ("the archive is inside the working directory", None)
                }
                archive::Refusal::NotWritable(error) => {
                    ("the archive is not writable", Some(error.to_string()))
                }
            };
            let because = format!(
                "{total} receipts of {tool} exceeded its retention count of {count}, and {} names an archive, but {why}; nothing is moved or deleted (an archive must be an absolute path, without .., outside the working directory, that can be created)",
                archive::SETTING
            );
            let mut detail = json!({"archive": shown});
            if let Some(error) = error {
                detail["error"] = json!(error);
            }
            self.step(
                &format!("retention: kept every receipt; {why}"),
                &because,
                Some(detail),
            );
            return;
        }
        let mut archived = Vec::new();
        let mut kept = Vec::new();
        for name in eligible {
            if archived.len() >= excess {
                break;
            }
            match archive::move_bundle(&self.receipt_dir, &name, archive) {
                Ok(()) => archived.push(name),
                Err(error) => kept.push(json!({"receipt": name, "error": error.to_string()})),
            }
        }
        let decision = format!("retention: archived {} receipt bundle(s)", archived.len());
        let because = format!(
            "{total} receipts of {tool} exceeded its retention count of {count}; {} is set, so the oldest eligible bundles of this tool are archived, not deleted, with their sidecars and captures; a bundle that could not be moved is kept in place; the current input and other tools' receipts are kept (spec section 5.1)",
            archive::SETTING
        );
        self.step(
            &decision,
            &because,
            Some(json!({"archive": shown, "archived": archived, "kept": kept})),
        );
    }
}

/// The writer's own effects, in the receipt head: the receipt directory and
/// `.gitignore` it creates, the receipts retention deletes, and the archive
/// retention creates when one is configured.
fn bookkeeping(receipt_dir: &Path, parley: &Path, archive: Option<&Path>) -> Value {
    let mut ops = vec![
        json!({"op": "create", "scope": format!("{}/", receipt_dir.display())}),
        json!({"op": "create", "scope": parley.join(".gitignore").display().to_string()}),
        json!({"op": "delete", "scope": format!("{}/", receipt_dir.display())}),
    ];
    if let Some(archive) = archive {
        ops.push(json!({"op": "create", "scope": format!("{}/", archive.display())}));
    }
    Value::Array(ops)
}

/// What retention needs to know about a run.
struct Retention<'a> {
    /// The tool whose receipts are counted.
    tool: &'a str,
    /// How many of them to keep.
    count: usize,
    /// The working directory, which an archive must be outside.
    cwd: &'a Path,
    /// Where bundles past the count go instead of being deleted.
    archive: Option<&'a Path>,
}

/// The `(id, version)` a line names in `_schema`.
fn schema_of(line: &Value) -> (String, String) {
    let text = |key: &str| line["_schema"][key].as_str().unwrap_or_default().to_owned();
    (text("id"), text("version"))
}

fn write(sink: &mut dyn Write, text: &str) -> bool {
    sink.write_all(text.as_bytes())
        .and_then(|()| sink.flush())
        .is_ok()
}

/// `.parley/.gitignore` holding `*`, created when absent and never
/// overwritten (spec 5.2), as the Python writer's `_hygiene` does it.
///
/// It is written whole to `.gitignore.<nonce>.tmp` and hard-linked into
/// place, so a concurrent run never reads it empty. `Some(why)` when the
/// file is a user's that would let git stage a receipt: it has no line `*`,
/// or a line [`negation_reaches_receipts`] cannot rule out. The file is
/// then left alone and the run refused, where the Python writer relocates
/// the receipt to the state directory.
fn hygiene(parley: &Path, nonce: &str) -> std::io::Result<Option<String>> {
    let path = parley.join(".gitignore");
    if !path.exists() {
        let tmp = parley.join(format!(".gitignore.{nonce}.tmp"));
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .and_then(|mut file| file.write_all(b"*\n"));
        let linked = written.and_then(|()| match fs::hard_link(&tmp, &path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            other => other,
        });
        let _ = fs::remove_file(&tmp);
        linked?;
    }
    let bytes = fs::read(&path)?;
    let text = String::from_utf8_lossy(&bytes);
    // Lines as Python's `re.split(r"\r?\n", ...)` gives them.
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if !lines.contains(&"*") {
        return Ok(Some(format!(
            "{} exists without a line consisting of *",
            path.display()
        )));
    }
    Ok(lines
        .iter()
        .find(|l| negation_reaches_receipts(l))
        .map(|line| {
            if line.starts_with('!') {
                format!(
                    "{} has a line consisting of *, but its negation {line} can re-include receipts/, or cannot be evaluated by this writer and so counts as one that can",
                    path.display()
                )
            } else {
                format!(
                    "{} has a line consisting of *, but also a line holding a NUL byte, which this writer cannot rule out as a negation that re-includes receipts/",
                    path.display()
                )
            }
        }))
}

/// Whether a `.gitignore` line is a negation that can match the directory
/// `receipts` beside it, or a line this writer cannot evaluate exactly,
/// which counts as one that does (spec 5.2). A port of the Python writer's
/// `_negation_reaches_receipts`, rule for rule.
fn negation_reaches_receipts(line: &str) -> bool {
    if line.contains('\0') {
        return true;
    }
    let Some(pattern) = line.strip_prefix('!') else {
        return false;
    };
    let mut pattern = pattern.trim_end_matches(' ');
    pattern = pattern.strip_suffix('/').unwrap_or(pattern);
    pattern = pattern.strip_prefix('/').unwrap_or(pattern);
    while let Some(rest) = pattern.strip_prefix("**/") {
        pattern = rest;
    }
    if pattern.contains(['/', '\\']) || !pattern.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return true;
    }
    parse_glob(pattern.as_bytes()).is_none_or(|glob| glob_matches(&glob, b"receipts"))
}

/// One token of a glob: any run, any one character, or a set of inclusive
/// byte ranges, negated or not.
#[derive(PartialEq, Eq)]
enum Token {
    Any,
    One,
    Set(bool, Vec<(u8, u8)>),
}

/// The Python writer's `_parse_glob`: `None` for a bracket expression it
/// does not evaluate (unterminated, or holding `[:`, `[=` or `[.`).
fn parse_glob(pat: &[u8]) -> Option<Vec<Token>> {
    let special =
        |j: usize| pat.get(j) == Some(&b'[') && matches!(pat.get(j + 1), Some(b':' | b'=' | b'.'));
    let mut out = Vec::new();
    let mut i = 0;
    while i < pat.len() {
        match pat[i] {
            b'*' => {
                if out.last() != Some(&Token::Any) {
                    out.push(Token::Any);
                }
            }
            b'?' => out.push(Token::One),
            b'[' => {
                let mut j = i + 1;
                let negated = matches!(pat.get(j), Some(b'!' | b'^'));
                if negated {
                    j += 1;
                }
                let mut ranges = Vec::new();
                let mut prev: Option<u8> = None;
                let mut first = true;
                loop {
                    let &m = pat.get(j)?;
                    if m == b']' && !first {
                        break;
                    }
                    if special(j) {
                        return None;
                    }
                    if m == b'-' && prev.is_some() && j + 1 < pat.len() && pat[j + 1] != b']' {
                        if special(j + 1) {
                            return None;
                        }
                        ranges.push((prev.unwrap_or(m), pat[j + 1]));
                        prev = None;
                        j += 2;
                    } else {
                        ranges.push((m, m));
                        prev = Some(m);
                        j += 1;
                    }
                    first = false;
                }
                out.push(Token::Set(negated, ranges));
                i = j;
            }
            c => out.push(Token::Set(false, vec![(c, c)])),
        }
        i += 1;
    }
    Some(out)
}

/// The Python writer's `_glob_matches`: whether `glob` matches all of
/// `text` (lower case), ignoring case.
fn glob_matches(glob: &[Token], text: &[u8]) -> bool {
    let Some((token, rest)) = glob.split_first() else {
        return text.is_empty();
    };
    match token {
        Token::Any => (0..=text.len()).any(|k| glob_matches(rest, &text[k..])),
        _ if text.is_empty() => false,
        Token::One => glob_matches(rest, &text[1..]),
        Token::Set(negated, ranges) => {
            let (c, up) = (text[0], text[0].to_ascii_uppercase());
            let inside = ranges
                .iter()
                .any(|&(lo, hi)| (lo..=hi).contains(&c) || (lo..=hi).contains(&up));
            inside != *negated && glob_matches(rest, &text[1..])
        }
    }
}

/// A run id whose whole receipt path, `<receipt_dir>/<id>.jsonl`, is free of
/// every declared secret: the first `next()` and up to 16 more, as the Python
/// writer tries (spec 5.3). The joined path is judged, not its parts, so a
/// secret that spans the directory, the id and the suffix is caught.
///
/// # Errors
///
/// `startup.secret_in_path` when every id tried carries a secret.
fn choose_id(
    receipt_dir: &Path,
    secrets: &[String],
    next: impl FnMut() -> String,
) -> Result<String, StartupFailure> {
    let carries = |id: &str| {
        let path = receipt_dir.join(format!("{id}.jsonl"));
        let path = path.to_string_lossy();
        secrets.iter().any(|s| path.contains(s.as_str()))
    };
    draw_id(carries, next)
}

/// The first `next()` for which `carries` is false, trying it and up to 16
/// more, as the Python writer tries (spec 5.3).
///
/// # Errors
///
/// `startup.secret_in_path` when every id tried carries a secret.
fn draw_id(
    carries: impl Fn(&str) -> bool,
    mut next: impl FnMut() -> String,
) -> Result<String, StartupFailure> {
    let mut id = next();
    for _ in 0..16 {
        if !carries(&id) {
            break;
        }
        id = next();
    }
    if carries(&id) {
        return Err(StartupFailure {
            code: "startup.secret_in_path",
            problem: "no run id free of a declared secret value could be chosen".to_owned(),
            remedy: "do not pass a value this short as a declared secret".to_owned(),
        });
    }
    Ok(id)
}

/// A 26-character id for a startup diagnostic when [`draw_id`] refused:
/// built a character at a time, Crockford base32 first and then the rest of
/// printable ASCII, never ending in a declared secret, so it holds none and
/// does not depend on the ULID's time prefix. Only a secret set covering
/// every printable character leaves it short; then it is [`REDACTED`].
fn fallback_id(secrets: &[String]) -> String {
    let alphabet: Vec<u8> = CROCKFORD
        .iter()
        .copied()
        .chain((b'!'..=b'~').filter(|b| !CROCKFORD.contains(b)))
        .collect();
    let mut id = String::with_capacity(26);
    for _ in 0..26 {
        let clean = alphabet.iter().find_map(|&b| {
            let mut next = id.clone();
            next.push(char::from(b));
            let carries = secrets
                .iter()
                .any(|s| !s.is_empty() && next.ends_with(s.as_str()));
            (!carries).then_some(next)
        });
        match clean {
            Some(next) => id = next,
            None => return REDACTED.to_owned(),
        }
    }
    id
}

fn first_line(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    text.lines().next().map(str::to_owned)
}

fn has_ended(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|text| {
        text.lines()
            .last()
            .and_then(|l| serde_json::from_str::<Value>(l).ok())
            .is_some_and(|l| l["event"] == "end")
    })
}

#[cfg(test)]
mod tests {
    use super::{
        StartupFailure, canonical, choose_id, hygiene, inv, negation_reaches_receipts, scrub,
        startup_failed, startup_failed_with, ulid,
    };
    use serde_json::json;
    use std::io::{self, Write};
    use std::path::Path;

    /// A sink whose `write` fails, or whose `flush` fails after the bytes
    /// were accepted.
    struct BrokenSink {
        write_fails: bool,
        accepted: Vec<u8>,
    }

    impl Write for BrokenSink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.write_fails {
                return Err(io::Error::other("write refused"));
            }
            self.accepted.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("flush refused"))
        }
    }

    fn usage_failure() -> StartupFailure {
        StartupFailure {
            code: "startup.arguments_invalid",
            problem: "unknown flag --nope".to_owned(),
            remedy: "run with --help".to_owned(),
        }
    }

    /// flyingrobots/taskalisk#321: a startup diagnostic that cannot be
    /// delivered is an output failure (4), not a usage failure (3).
    #[test]
    fn a_startup_diagnostic_whose_write_fails_exits_4() {
        for human in [false, true] {
            let mut sink = BrokenSink {
                write_fails: true,
                accepted: Vec::new(),
            };
            let status = startup_failed(
                "taskalisk",
                "2.0.0",
                &usage_failure(),
                human,
                &[],
                &mut sink,
            );
            assert_eq!(status, 4, "human={human}");
            assert_eq!(sink.accepted, Vec::<u8>::new());
        }
    }

    #[test]
    fn a_startup_diagnostic_whose_flush_fails_exits_4() {
        for human in [false, true] {
            let mut sink = BrokenSink {
                write_fails: false,
                accepted: Vec::new(),
            };
            let status = startup_failed(
                "taskalisk",
                "2.0.0",
                &usage_failure(),
                human,
                &[],
                &mut sink,
            );
            assert_eq!(status, 4, "human={human}");
            assert!(
                !sink.accepted.is_empty(),
                "the bytes reached the sink before flush"
            );
        }
    }

    #[test]
    fn a_delivered_startup_diagnostic_exits_3() {
        let mut sink = Vec::new();
        let status = startup_failed(
            "taskalisk",
            "2.0.0",
            &usage_failure(),
            false,
            &[],
            &mut sink,
        );
        assert_eq!(status, 3);
        let text = String::from_utf8(sink).expect("utf-8");
        let line: serde_json::Value = serde_json::from_str(text.trim_end()).expect("one JSON line");
        assert_eq!(line["event"], "startup.failed");
        assert_eq!(line["code"], "startup.arguments_invalid");
        assert!(text.ends_with('\n') && text.matches('\n').count() == 1);
    }

    /// The `run` of the one `startup.failed` line `startup_failed_with`
    /// writes, drawing candidate ids from `ids`.
    fn diagnostic_run(secrets: &[String], ids: impl FnMut() -> String) -> String {
        let mut sink = Vec::new();
        let status = startup_failed_with(
            "taskalisk",
            "2.0.0",
            &usage_failure(),
            false,
            secrets,
            &mut sink,
            ids,
        );
        assert_eq!(status, 3);
        let line: serde_json::Value =
            serde_json::from_slice(sink.trim_ascii_end()).expect("one JSON line");
        line["run"].as_str().expect("a run id").to_owned()
    }

    /// flyingrobots/taskalisk#320: a startup diagnostic's run id passes the
    /// same secret check as a run's id; when every candidate carries the
    /// secret (a short value the ULID's time prefix always holds), the
    /// fallback does not depend on that prefix and carries no secret.
    #[test]
    fn a_startup_diagnostic_run_id_never_carries_a_declared_secret() {
        let secrets = ["01".to_owned()];
        let mut tries = 0;
        let run = diagnostic_run(&secrets, || {
            tries += 1;
            "01M839M6BA0000000000000000".to_owned()
        });
        assert!(!run.contains("01"), "the run id {run} carries the secret");
        assert_ne!(run, "");
        assert!(run.bytes().all(|b| super::CROCKFORD.contains(&b)), "{run}");
        assert_eq!(tries, 17, "the same 17 candidates a run tries");
    }

    #[test]
    fn a_startup_diagnostic_keeps_the_first_clean_candidate() {
        let secrets = ["SECRET".to_owned()];
        let mut ids = ["01SECRETX".to_owned(), "01CLEAN".to_owned()].into_iter();
        let run = diagnostic_run(&secrets, || ids.next().expect("an id"));
        assert_eq!(run, "01CLEAN");
        let mut once = std::iter::once("01PLAIN".to_owned());
        assert_eq!(
            diagnostic_run(&[], || once.next().expect("an id")),
            "01PLAIN"
        );
    }

    /// Secrets that cover every character a run id can hold leave no clean
    /// id; the line still names no secret.
    #[test]
    fn a_startup_diagnostic_with_no_clean_id_names_no_secret() {
        let secrets: Vec<String> = super::CROCKFORD
            .iter()
            .map(|&b| char::from(b).to_string())
            .collect();
        let run = diagnostic_run(&secrets, || "0123456789".to_owned());
        assert_ne!(run, "");
        for secret in &secrets {
            assert!(!run.contains(secret.as_str()), "{run} carries {secret}");
        }
    }

    /// Secrets that cover every printable character leave the fallback no
    /// character to add; the line's `run` is then `[redacted]`.
    #[test]
    fn a_startup_diagnostic_whose_secrets_cover_every_printable_character_is_redacted() {
        let secrets: Vec<String> = (b'!'..=b'~').map(|b| char::from(b).to_string()).collect();
        let run = diagnostic_run(&secrets, || "0123456789".to_owned());
        assert_eq!(run, super::REDACTED);
    }

    /// A startup diagnostic names no receipt path, so its id is judged
    /// alone: a secret that only the receipt suffix completes does not cost
    /// the line its first candidate.
    #[test]
    fn a_startup_diagnostic_judges_its_run_id_alone() {
        let secrets = ["BA.jsonl".to_owned()];
        let mut ids = std::iter::once("01M839M6BA".to_owned());
        assert_eq!(
            diagnostic_run(&secrets, || ids.next().expect("an id")),
            "01M839M6BA"
        );
    }

    /// The Python writer's `_negation_reaches_receipts`, case by case.
    #[test]
    fn a_negation_reaches_receipts_as_the_python_writer_decides() {
        for (line, reaches) in [
            ("*", false),
            ("plain", false),
            ("!.gitignore", false),
            ("!*.tmp", false),
            ("![!r]eceipts", false),
            ("!receipt", false),
            ("!receipts", true),
            ("!RECEIPTS", true),
            ("!rec*", true),
            ("!/receipts/", true),
            ("!**/receipts", true),
            ("!receipts   ", true),
            ("!r?ceipts", true),
            ("![q-s]eceipts", true),
            ("![]r]eceipts", true),
            ("!x/y", true),
            ("!a\\b", true),
            ("!r\teceipts", true),
            ("!réceipts", true),
            ("![receipts", true),
            ("![[:alpha:]]eceipts", true),
            ("foo\0bar", true),
        ] {
            assert_eq!(negation_reaches_receipts(line), reaches, "{line:?}");
        }
    }

    fn parley_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("taskalisk-hygiene-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        dir
    }

    #[test]
    fn a_user_gitignore_is_judged_as_the_python_writer_judges_it() {
        for (text, refused) in [
            ("*\n!.gitignore\n", false),
            ("*\r\n", false),
            ("*\nfoo\0bar\n", true),
            ("*\n!receipts/\n", true),
            ("receipts/x\n", true),
        ] {
            let dir = parley_dir("judged");
            std::fs::write(dir.join(".gitignore"), text).expect("a .gitignore");
            let verdict = hygiene(&dir, "n").expect("read");
            assert_eq!(verdict.is_some(), refused, "{text:?}: {verdict:?}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn concurrent_first_runs_never_read_the_gitignore_empty() {
        for round in 0..20 {
            let dir = parley_dir(&format!("race-{round}"));
            let verdicts: Vec<_> = (0..8)
                .map(|n| {
                    let dir = dir.clone();
                    std::thread::spawn(move || hygiene(&dir, &format!("{round}-{n}")))
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|t| t.join().expect("a thread"))
                .collect();
            for verdict in verdicts {
                assert_eq!(verdict.expect("read"), None, "round {round}");
            }
            assert_eq!(
                std::fs::read_to_string(dir.join(".gitignore")).expect("written"),
                "*\n"
            );
            let left: Vec<_> = std::fs::read_dir(&dir)
                .expect("the directory")
                .map(|e| e.expect("an entry").file_name())
                .collect();
            assert_eq!(
                left,
                vec![std::ffi::OsString::from(".gitignore")],
                "no temporary file left"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_run_id_that_always_carries_a_secret_refuses_the_run() {
        let dir = Path::new("/work/.parley/receipts");
        let secrets = ["SECRET".to_owned()];
        let mut tries = 0;
        let refused = choose_id(dir, &secrets, || {
            tries += 1;
            "01SECRET0000000000000000000".to_owned()
        })
        .expect_err("no clean id");
        assert_eq!(refused.code, "startup.secret_in_path");
        assert_eq!(tries, 17, "the first id and 16 more tries");
        let mut ids = ["01SECRETX".to_owned(), "01CLEAN".to_owned()].into_iter();
        assert_eq!(
            choose_id(dir, &secrets, || ids.next().expect("an id")).expect("a clean id"),
            "01CLEAN"
        );
    }

    #[test]
    fn a_run_id_is_judged_by_the_whole_receipt_path_it_composes() {
        // Each secret is absent from the directory, the id and the suffix
        // alone, and present only where the three are joined.
        let dir = Path::new("/work/.parley/receipts");
        for (secret, carrying, clean) in [
            ("ts/01", "01M839M6BA", "7ZM839M6BA"),
            ("BA.js", "01M839M6BA", "01M839M6BZ"),
            ("s/01AB.jsonl", "01AB", "01ABC"),
        ] {
            let secrets = [secret.to_owned()];
            for part in [dir.to_string_lossy().as_ref(), carrying, ".jsonl"] {
                assert!(!part.contains(secret), "{secret} is in {part}");
            }
            let refused = choose_id(dir, &secrets, || carrying.to_owned())
                .expect_err("every id composes a path that carries the secret");
            assert_eq!(refused.code, "startup.secret_in_path", "{secret}");
            let mut ids = [carrying.to_owned(), clean.to_owned()].into_iter();
            assert_eq!(
                choose_id(dir, &secrets, || ids.next().expect("an id")).expect("a clean id"),
                clean,
                "{secret}"
            );
        }
    }

    #[test]
    fn a_secret_spanning_the_receipt_path_refuses_before_anything_is_written() {
        // A run id is a ULID, led by `0` until the year 10889, so the
        // secret `receipts/0` occurs in every receipt path and in no part.
        let cwd = parley_dir("composed-path");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let start = super::Start {
            tool: "taskalisk",
            v: "0",
            command: "plan",
            cwd: &cwd,
            argv: Vec::new(),
            resolved: json!({}),
            inputs: Vec::new(),
            effects: json!({"reads": [], "writes": [], "network": false, "idempotent": true}),
            secrets: vec!["receipts/0".to_owned()],
            secret_names: vec!["TOKEN".to_owned()],
            human: None,
            retention: 50,
        };
        let refused = super::Run::open(start, &mut out, &mut err, &[], None)
            .err()
            .expect("the run refuses");
        let parley_exists = cwd.join(".parley").exists();
        let _ = std::fs::remove_dir_all(&cwd);
        assert_eq!(refused.code, "startup.secret_in_path");
        assert!(!parley_exists, "nothing is created");
        assert!(out.is_empty() && err.is_empty(), "nothing is emitted");
    }

    #[test]
    fn a_ulid_is_26_crockford_characters_led_by_the_time() {
        let id = ulid(1_795_407_092_074);
        assert_eq!(id.len(), 26);
        // parley_emit.ulid(1795407092074)[:10]
        assert!(id.starts_with("01M839M6BA"), "{id}");
        assert!(id.bytes().all(|b| super::CROCKFORD.contains(&b)));
        assert_ne!(ulid(0), ulid(0), "the random part differs");
    }

    #[test]
    fn inv_is_the_python_writers_derivation() {
        // compute_inv("taskalisk", "2.0.0", "plan", {"a": 1}, [{"path": "p", "role": "r", "sha256": "d"}])
        // in tests/vendor/parley/parley_emit.py.
        let resolved = json!({"a": 1});
        let inputs = [json!({"path": "p", "role": "r", "sha256": "d"})];
        assert_eq!(
            inv("taskalisk", "2.0.0", "plan", &resolved, &inputs).as_deref(),
            Some("e4b7405ef315fa28b71c1500643f25b9b0628c6a25ef437115a4fce8b5115856")
        );
        assert_eq!(inv("t", "1", "c", &resolved, &[json!({"path": "p"})]), None);
        assert_eq!(
            canonical(&json!({"b": [1, "é"], "a": null})),
            r#"{"a":null,"b":[1,"é"]}"#
        );
    }

    #[test]
    fn a_secret_is_replaced_and_its_pointer_kept() {
        let mut value = json!({"a/b": ["x tok y"], "c": "none"});
        let mut found = Vec::new();
        scrub(&mut value, &["tok".to_owned()], "", &mut found);
        assert_eq!(value, json!({"a/b": ["x [redacted] y"], "c": "none"}));
        assert_eq!(found, vec!["/a~1b/0".to_owned()]);
    }

    /// The status a run that started with nothing reported ends with, from
    /// `end_with(status)`, and the end line it writes.
    fn ended_with(status: u8, report: bool) -> (u8, serde_json::Value) {
        let dir = parley_dir(&format!("end-with-{status}-{report}"));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let start = super::Start {
            tool: "taskalisk",
            v: "0",
            command: "doctor",
            cwd: &dir,
            argv: Vec::new(),
            resolved: json!({}),
            inputs: Vec::new(),
            effects: json!({"reads": [], "writes": [], "network": false, "idempotent": true}),
            secrets: Vec::new(),
            secret_names: Vec::new(),
            human: None,
            retention: 50,
        };
        let mut run = super::Run::start(start, &mut out, &mut err).expect("a run");
        if report {
            run.error("x.y", "a problem", None, None, None);
        }
        let ended = run.end_with(status);
        let _ = std::fs::remove_dir_all(&dir);
        let text = String::from_utf8(out).expect("UTF-8");
        let end = text.lines().last().expect("an end line");
        (ended, serde_json::from_str(end).expect("JSON"))
    }

    /// The fake token the receipt tests declare. Never a real credential.
    const FAKE_TOKEN: &str = "fake-value-123";

    /// The receipt of a run that declares one input, under `in/<dir>/`,
    /// which it also reads, and supplies it; `secrets` are the declared
    /// values that are set. Each line loses `t` and `run`, and the head its
    /// bookkeeping, which hold the clock, the run id and the temporary
    /// directory.
    fn receipt_of(name: &str, dir: &str, secrets: &[&str]) -> Vec<serde_json::Value> {
        raw_receipt(name, dir, secrets)
            .into_iter()
            .map(|mut value| {
                let map = value.as_object_mut().expect("an object");
                map.remove("t");
                map.remove("run");
                if let Some(effects) = map.get_mut("effects") {
                    effects
                        .as_object_mut()
                        .expect("effects")
                        .remove("bookkeeping");
                }
                if map.contains_key("receipt") {
                    map.insert("receipt".into(), json!("<receipt>"));
                }
                value
            })
            .collect()
    }

    /// The receipt [`receipt_of`] reads, every line as written.
    fn raw_receipt(name: &str, dir: &str, secrets: &[&str]) -> Vec<serde_json::Value> {
        let cwd = parley_dir(&format!("receipt-{name}"));
        let path = format!("in/{dir}/bundle.json");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let start = super::Start {
            tool: "taskalisk",
            v: "0",
            command: "plan",
            cwd: &cwd,
            argv: vec![
                "taskalisk".into(),
                "plan".into(),
                "--from-bundle".into(),
                path.clone(),
            ],
            resolved: json!({"command": "plan", "question": {"bundle": "bundle.json"}}),
            inputs: vec![json!({"path": path, "role": "observations"})],
            effects: json!({"reads": [path], "writes": [], "network": false, "idempotent": true}),
            secrets: secrets.iter().map(|s| (*s).to_owned()).collect(),
            secret_names: if secrets.is_empty() {
                Vec::new()
            } else {
                vec!["GH_TOKEN".to_owned()]
            },
            human: None,
            retention: 50,
        };
        let mut run = super::Run::start(start, &mut out, &mut err).expect("a run");
        run.input("{}");
        let receipt_path = run.receipt_path().to_owned();
        assert_eq!(run.end(), 0);
        let text = std::fs::read_to_string(&receipt_path).expect("the receipt");
        let _ = std::fs::remove_dir_all(&cwd);
        text.lines()
            .map(|line| serde_json::from_str(line).expect("JSON"))
            .collect()
    }

    #[test]
    fn a_run_with_no_declared_secret_writes_the_receipt_it_wrote_before() {
        // Oracle: change detection. These lines are what `receipt_of`
        // wrote on main at 326b889, before the head and inputs were
        // scrubbed; a run with no declared secret must not move.
        let digest = "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a";
        let path = "in/plain/bundle.json";
        let inv = super::inv(
            "taskalisk",
            "0",
            "plan",
            &json!({"command": "plan", "question": {"bundle": "bundle.json"}}),
            &[json!({"path": path, "role": "observations", "sha256": digest})],
        )
        .expect("an inv");
        assert_eq!(
            receipt_of("plain", "plain", &[]),
            vec![
                json!({"event": "receipt.head", "seq": 1, "tool": "taskalisk", "v": "0",
                    "argv": ["taskalisk", "plan", "--from-bundle", path],
                    "resolved": {"command": "plan", "question": {"bundle": "bundle.json"}},
                    "inputs": [{"path": path, "role": "observations"}],
                    "effects": {"reads": [path], "writes": [], "network": false, "idempotent": true},
                    "_schema": {"id": "parley.receipt.head", "version": "2.0.0"}}),
                json!({"event": "receipt.inputs", "seq": 2, "inv": inv,
                    "inputs": [{"path": path, "role": "observations", "sha256": digest}],
                    "_schema": {"id": "parley.receipt.inputs", "version": "1.0.0"}}),
                json!({"event": "end", "seq": 3, "status": 0, "receipt": "<receipt>",
                    "redacted": false, "_schema": {"id": "parley.end", "version": "1.0.0"}}),
            ]
        );
    }

    #[test]
    fn a_declared_secret_in_an_input_path_reaches_no_receipt_line() {
        let lines = receipt_of("leak", FAKE_TOKEN, &[FAKE_TOKEN]);
        // Every line, and every string in it, is searched; the head, the
        // inputs line and the end are the witnesses that must be there.
        for event in ["receipt.head", "receipt.inputs", "end"] {
            assert!(
                lines.iter().any(|l| l["event"] == event),
                "no {event} line: {lines:?}"
            );
        }
        for line in &lines {
            assert!(
                !line.to_string().contains(FAKE_TOKEN),
                "a receipt line holds the declared secret: {line}"
            );
        }
    }

    #[test]
    fn the_head_names_each_input_it_scrubbed() {
        let lines = receipt_of("named", FAKE_TOKEN, &[FAKE_TOKEN]);
        let head = &lines[0];
        // parley.receipt.head 2.0.0: `redacted.inputs` lists the indexes of
        // the inputs whose path carried a replaced value, as the vendored
        // writer's `_start` builds it.
        assert_eq!(
            head["redacted"],
            json!({"argv": [3], "env": ["GH_TOKEN"], "inputs": [0]}),
            "{head}"
        );
        assert_eq!(head["inputs"][0]["path"], "in/[redacted]/bundle.json");
    }

    #[test]
    fn a_scrubbed_effect_of_the_head_gets_its_redaction_record() {
        let lines = receipt_of("effects", FAKE_TOKEN, &[FAKE_TOKEN]);
        let head = &lines[0];
        assert_eq!(
            head["effects"]["reads"],
            json!(["in/[redacted]/bundle.json"])
        );
        // Spec 5.3, as the vendored writer's `_emit` does it: one
        // `redaction` record per pointer the head's own scrub changed.
        let redactions: Vec<_> = lines
            .iter()
            .filter(|l| l["event"] == "redaction")
            .map(|l| (l["in"].clone(), l["at"].clone()))
            .collect();
        assert_eq!(
            redactions,
            vec![(head["seq"].clone(), json!("/effects/reads/0"))]
        );
    }

    #[test]
    fn the_inputs_line_keeps_the_digest_and_derives_inv_from_what_it_shows() {
        let lines = receipt_of("inv", FAKE_TOKEN, &[FAKE_TOKEN]);
        let inputs = lines
            .iter()
            .find(|l| l["event"] == "receipt.inputs")
            .expect("an inputs line");
        assert_eq!(
            inputs["inputs"],
            json!([{"path": "in/[redacted]/bundle.json", "role": "observations",
                "sha256": "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"}])
        );
        // Spec 2.2 as the vendored writer derives it: `inv` covers the
        // redacted descriptors, so a reader can recompute it from the line.
        let shown = inputs["inputs"].as_array().expect("inputs").clone();
        assert_eq!(
            inputs["inv"].as_str(),
            inv(
                "taskalisk",
                "0",
                "plan",
                &json!({"command": "plan", "question": {"bundle": "bundle.json"}}),
                &shown
            )
            .as_deref()
        );
    }

    #[test]
    fn a_writer_built_record_keeps_its_digests_and_protocol_tokens() {
        // A declared secret that equals a bookkeeping `op` or an input's
        // digest: the writer keeps both strings (the vendored writer's
        // DIGEST_KEYS), since `[redacted]` in their place breaks the
        // released schemas' enum and pattern.
        let digest = "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a";
        let lines = raw_receipt("keep", "keep", &["create", digest]);
        let ops: Vec<_> = lines[0]["effects"]["bookkeeping"]
            .as_array()
            .expect("bookkeeping")
            .iter()
            .map(|entry| entry["op"].clone())
            .collect();
        assert_eq!(ops, vec![json!("create"), json!("create"), json!("delete")]);
        let inputs = lines
            .iter()
            .find(|l| l["event"] == "receipt.inputs")
            .expect("an inputs line");
        assert_eq!(inputs["inputs"][0]["sha256"], digest);
        assert!(
            lines.iter().all(|l| l["event"] != "redaction"),
            "a kept string was reported as redacted: {lines:?}"
        );
    }

    #[test]
    fn a_secret_that_contains_another_is_replaced_whole() {
        // GH_TOKEN=abc and GITHUB_TOKEN=abcdef, in the order the binary
        // reads the variables. The vendored writer's `replace_secrets`
        // replaces the longest value first, so no tail of the longer one
        // is left behind.
        let secrets = ["abc".to_owned(), "abcdef".to_owned()];
        let mut value = json!({"path": "in/abcdef/abc.json"});
        let mut found = Vec::new();
        scrub(&mut value, &secrets, "", &mut found);
        assert_eq!(value, json!({"path": "in/[redacted]/[redacted].json"}));
    }

    #[test]
    fn a_run_may_end_with_its_own_status_but_never_3_or_0_after_an_error() {
        for status in [0, 1, 5] {
            let (ended, line) = ended_with(status, false);
            assert_eq!(ended, status);
            assert_eq!(line["status"], status);
        }
        // 3 is a run that never started (spec 3.4): a started run gives 2.
        assert_eq!(ended_with(3, false).0, 2);
        // A reported error ends the run with 2 whatever was asked.
        for status in [0, 1] {
            let (ended, line) = ended_with(status, true);
            assert_eq!((ended, line["status"].as_u64()), (2, Some(2)));
        }
    }

    /// Edge: a protected input receipt. Retention that archives skips the
    /// receipt whose run directory holds the run's input, as deleting
    /// retention does, and archives the next oldest instead.
    #[cfg(unix)]
    #[test]
    fn archiving_retention_keeps_a_protected_input_receipt() {
        use std::time::{Duration, SystemTime};

        let root = parley_dir("archive-protected");
        let cwd = root.join("work");
        let receipts = cwd.join(".parley/receipts");
        let archive = root.join("archive");
        std::fs::create_dir_all(receipts.join("r00")).expect("receipts");
        let ended = "{\"event\":\"receipt.head\",\"tool\":\"taskalisk\"}\n{\"event\":\"end\"}\n";
        for n in 0..51u64 {
            let path = receipts.join(format!("r{n:02}.jsonl"));
            std::fs::write(&path, ended).expect("a receipt");
            std::fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|f| f.set_modified(SystemTime::now() - Duration::from_secs(3600 - n)))
                .expect("its age");
        }
        let input = receipts.join("r00/bundle.json");
        std::fs::write(&input, "{}").expect("the input");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let start = super::Start {
            tool: "taskalisk",
            v: "0",
            command: "plan",
            cwd: &cwd,
            argv: Vec::new(),
            resolved: json!({}),
            inputs: Vec::new(),
            effects: json!({"reads": [], "writes": [], "network": false, "idempotent": true}),
            secrets: Vec::new(),
            secret_names: Vec::new(),
            human: None,
            retention: 50,
        };
        let run = super::Run::open(
            start,
            &mut out,
            &mut err,
            &[input.as_path()],
            Some(archive.as_path()),
        )
        .expect("a run");
        let receipt = run.receipt_path().to_owned();
        drop(run);
        assert!(
            receipts.join("r00.jsonl").is_file(),
            "the input's receipt stays"
        );
        assert!(input.is_file(), "the input stays");
        assert!(archive.join("r01.jsonl").is_file());
        assert!(archive.join("r02.jsonl").is_file());
        assert!(!archive.join("r00.jsonl").exists());
        let text = std::fs::read_to_string(receipt).expect("the receipt");
        let _ = std::fs::remove_dir_all(&root);
        let step = text
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("JSON"))
            .find(|line| line["event"] == "receipt.step")
            .expect("a retention step");
        assert_eq!(
            step["detail"]["archived"],
            json!(["r01.jsonl", "r02.jsonl"])
        );
    }
}
