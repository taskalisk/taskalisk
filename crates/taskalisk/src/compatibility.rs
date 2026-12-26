//! RFC-0021 compatibility checking for standalone queries and guarded dispatch.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read as _, Write};
use std::path::Path;

use serde_json::{Value, json};

use crate::capabilities::{self, CapabilityRevision, Operation};
use crate::capability_wire::{
    CapabilityPair, CompatReceipt, CompatReceiptStatus as Status, SchemaRef, SkillContract,
};
use crate::cli::{SECRETS, VERSION};
use crate::parley::{self, Run, schema_ref, schemas};
use crate::sha256;

pub const COMMAND: &str = "compat";
const RESULT: (&str, &str) = (CompatReceipt::SCHEMA_ID, CompatReceipt::SCHEMA_VERSION);
const INPUT: (&str, &str) = (SkillContract::SCHEMA_ID, SkillContract::SCHEMA_VERSION);
const INPUT_SCHEMA: &str =
    include_str!("../generated/capabilities/taskalisk.skill_contract.schema.json");
const RESULT_SCHEMA: &str = include_str!("../generated/capabilities/parley.compat.schema.json");
const INTENT: &str = "Check a skill contract offline. The one JSON result on stdout is the receipt; save it with the exit status.";
const MAX_CONTRACT_BYTES: u64 = 1024 * 1024;
const USAGE: &str = "Use taskalisk compat --contract FILE or taskalisk compat --help.";
const INVALID: &str = "Supply a UTF-8 v1 skill contract with unique keys and capability IDs, stable version triples and explicit range comparisons.";
const UNREADABLE: &str = "Supply a readable regular contract file of at most 1 MiB, then retry.";

type Lookup = fn(&str, i64) -> Option<CapabilityRevision>;

/// Stable triples have no prerelease/build syntax and no leading zeroes.
fn version(text: &str) -> Option<[&str; 3]> {
    let mut sections = text.split('.');
    let parts = [sections.next()?, sections.next()?, sections.next()?];
    (sections.next().is_none()
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        }))
    .then_some(parts)
}

fn compare(left: [&str; 3], right: [&str; 3]) -> Ordering {
    left.into_iter()
        .zip(right)
        .map(|(a, b)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
        .find(|order| *order != Ordering::Equal)
        .unwrap_or(Ordering::Equal)
}

#[derive(Clone, Copy)]
enum Comparison {
    AtLeast,
    AtMost,
    Equal,
    Greater,
    Less,
}

impl Comparison {
    fn parse(clause: &str) -> Option<(Self, [&str; 3])> {
        let clause = clause.trim_matches(' ');
        for (operator, comparison) in [
            (">=", Self::AtLeast),
            ("<=", Self::AtMost),
            ("=", Self::Equal),
            (">", Self::Greater),
            ("<", Self::Less),
        ] {
            if let Some(rhs) = clause.strip_prefix(operator) {
                return Some((comparison, version(rhs.trim_matches(' '))?));
            }
        }
        None
    }

    const fn matches(self, order: Ordering) -> bool {
        match self {
            Self::AtLeast => order.is_ge(),
            Self::AtMost => order.is_le(),
            Self::Equal => order.is_eq(),
            Self::Greater => order.is_gt(),
            Self::Less => order.is_lt(),
        }
    }
}

fn range(range: &str) -> Option<Vec<(Comparison, [&str; 3])>> {
    range.split(',').map(Comparison::parse).collect()
}

fn valid_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
}

fn valid_pairs(pairs: &[CapabilityPair]) -> bool {
    let mut ids = BTreeSet::new();
    !pairs.is_empty()
        && pairs
            .iter()
            .all(|pair| valid_id(&pair.id) && pair.version > 0 && ids.insert(&pair.id))
}

fn receipt() -> CompatReceipt {
    CompatReceipt {
        event: COMMAND.into(),
        t: i64::try_from(parley::now_ms()).unwrap_or(i64::MAX),
        seq: 1,
        run: parley::ulid(parley::now_ms()),
        status: Status::InvalidRequest,
        compatible: false,
        skill: Value::Null,
        skill_version: Value::Null,
        required_range: Value::Null,
        binary_version: json!(VERSION),
        binary_schema_digest: json!(capabilities::binary_schema_digest()),
        version_ok: Value::Null,
        capabilities_ok: Value::Null,
        missing: Value::Null,
        deprecated_pairs: Value::Null,
        contract_digest: Value::Null,
        remediation: Value::Null,
        schema: SchemaRef {
            id: RESULT.0.into(),
            version: RESULT.1.into(),
        },
    }
}

fn refuse(receipt: &mut CompatReceipt, status: Status, remediation: &str) -> u8 {
    receipt.status = status;
    receipt.compatible = false;
    receipt.remediation = json!(remediation);
    match status {
        Status::InvalidRequest => 5,
        _ => 6,
    }
}

fn open_contract(path: &Path) -> std::io::Result<File> {
    let mut options = File::options();
    options.read(true);
    // A path checked as a regular file can point to a FIFO by open time.
    // Avoid waiting for a writer before we can inspect the opened handle.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits().cast_signed());
    }
    options.open(path)
}

fn read_contract(path: &Path) -> std::io::Result<Vec<u8>> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let file = open_contract(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "contract is not a regular file",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_CONTRACT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CONTRACT_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "contract exceeds 1 MiB",
        ));
    }
    Ok(bytes)
}

#[derive(Clone, Copy)]
enum Profile {
    Standalone,
    Dispatch(Operation),
    Unavailable,
}

fn check(path: &Path, receipt: &mut CompatReceipt, lookup: Lookup, profile: Profile) -> u8 {
    let Ok(bytes) = read_contract(path) else {
        return refuse(receipt, Status::Indeterminate, UNREADABLE);
    };
    receipt.contract_digest = json!(sha256::hex(&bytes));
    let Ok(contract) = serde_json::from_slice::<SkillContract>(&bytes) else {
        return refuse(receipt, Status::InvalidRequest, INVALID);
    };
    // Derived structs also accept positional arrays. Keep the typed parse above
    // for duplicate keys, then require named fields through every object level.
    let Ok(document) = serde_json::from_slice::<Value>(&bytes) else {
        return refuse(receipt, Status::InvalidRequest, INVALID);
    };
    if !document["requires"]["capabilities"]
        .as_array()
        .is_some_and(|pairs| pairs.iter().all(Value::is_object))
    {
        return refuse(receipt, Status::InvalidRequest, INVALID);
    }
    if valid_id(&contract.skill) {
        receipt.skill = json!(contract.skill);
    }
    if version(&contract.skill_version).is_some() {
        receipt.skill_version = json!(contract.skill_version);
    }
    receipt.required_range = json!(contract.requires.taskalisk);
    if contract.contract_version != 1
        || receipt.skill.is_null()
        || receipt.skill_version.is_null()
        || !valid_pairs(&contract.requires.capabilities)
    {
        return refuse(receipt, Status::InvalidRequest, INVALID);
    }
    let Some(comparisons) = range(&contract.requires.taskalisk) else {
        return refuse(receipt, Status::InvalidRequest, INVALID);
    };
    let Some(binary) = version(VERSION) else {
        return refuse(
            receipt,
            Status::Indeterminate,
            "Use a Taskalisk binary with a stable version triple.",
        );
    };
    let version_ok = comparisons
        .iter()
        .all(|(operator, bound)| operator.matches(compare(binary, *bound)));
    evaluate(
        receipt,
        version_ok,
        contract.requires.capabilities,
        lookup,
        profile,
    )
}

fn evaluate(
    receipt: &mut CompatReceipt,
    version_ok: bool,
    mut pairs: Vec<CapabilityPair>,
    lookup: Lookup,
    profile: Profile,
) -> u8 {
    pairs.sort_by(|a, b| a.id.cmp(&b.id).then(a.version.cmp(&b.version)));
    let (mut missing, mut deprecated) = (Vec::new(), Vec::new());
    let remedy = match profile {
        Profile::Dispatch(operation) if !pairs.contains(&operation.pair()) => {
            let pair = operation.pair();
            let remedy = format!(
                "Use a skill contract declaring {}@{} and a binary satisfying all requirements.",
                pair.id, pair.version
            );
            missing.push(pair);
            Some(remedy)
        }
        Profile::Unavailable => Some(
            "Select an operation listed by taskalisk capabilities --json and a compatible contract.".into()
        ),
        _ => None,
    };
    let mut deprecation_remedies = Vec::new();
    for pair in pairs {
        match lookup(&pair.id, pair.version) {
            None => missing.push(pair),
            Some(revision) if revision.deprecated => {
                deprecation_remedies.push(format!(
                    "{}@{}: {}",
                    pair.id, pair.version, revision.remediation
                ));
                deprecated.push(pair);
            }
            Some(_) => (),
        }
    }
    missing.sort_by(|a, b| a.id.cmp(&b.id).then(a.version.cmp(&b.version)));
    let capabilities_ok = missing.is_empty() && remedy.is_none();
    let has_deprecated = !deprecated.is_empty();
    receipt.version_ok = json!(version_ok);
    receipt.capabilities_ok = json!(capabilities_ok);
    receipt.missing = json!(missing);
    receipt.deprecated_pairs = json!(deprecated);
    let exit = decision(
        receipt,
        version_ok,
        capabilities_ok,
        has_deprecated,
        &deprecation_remedies,
    );
    if let Some(remedy) = remedy {
        receipt.remediation = json!(remedy);
    }
    exit
}

fn decision(
    receipt: &mut CompatReceipt,
    version_ok: bool,
    capabilities_ok: bool,
    has_deprecated: bool,
    deprecation_remedies: &[String],
) -> u8 {
    let (exit, status, remedy) = match (version_ok, capabilities_ok, has_deprecated) {
        (true, true, false) => (0, Status::Compatible, None),
        (true, true, true) => (0, Status::Deprecated, Some(deprecation_remedies.join("; "))),
        (false, true, _) => (2, Status::Incompatible, Some("Install a Taskalisk binary in the required version range.".into())),
        (true, false, _) => (3, Status::Incompatible, Some("Install a Taskalisk binary implementing every missing pair; inspect taskalisk capabilities --json.".into())),
        (false, false, _) => (4, Status::Incompatible, Some("Install a Taskalisk binary satisfying the range and implementing every missing pair; inspect taskalisk capabilities --json.".into())),
    };
    receipt.status = status;
    receipt.compatible = exit == 0;
    receipt.remediation = json!(remedy);
    exit
}

fn command_description() -> Value {
    json!({"event": "command", "name": COMMAND, "intent": INTENT, "effects": {"reads":["contract file"],"writes":[],"network":false,"idempotent":true,"bookkeeping":[]}, "secrets": SECRETS, "emits": [schema_ref(RESULT),schema_ref(schemas::ERROR)]})
}

pub fn describe(run: &mut Run<'_>) {
    run.describe(command_description(), schemas::COMMAND);
}

fn descriptions() -> impl Iterator<Item = (Value, (&'static str, &'static str))> {
    std::iter::once((command_description(), schemas::COMMAND)).chain([
        (RESULT, RESULT_SCHEMA),
        (INPUT, INPUT_SCHEMA),
        (schemas::ERROR, include_str!("../schemas/parley.error.schema.json")),
    ].into_iter().map(|((id, version), text)| (json!({"event":"schema", "id":id, "version":version, "schema":serde_json::from_str::<Value>(text).unwrap_or_default()}), schemas::SCHEMA)))
}

fn safe(line: &Value, secrets: &[String]) -> bool {
    let mut payload = line.clone();
    if let Some(fields) = payload.as_object_mut() {
        fields.remove("_schema");
        fields.remove("event");
    }
    let mut found = Vec::new();
    parley::scrub(&mut payload, secrets, "", &mut found);
    found.is_empty()
}

fn write_line(writer: &mut dyn Write, value: &Value) -> bool {
    writeln!(writer, "{value}")
        .and_then(|()| writer.flush())
        .is_ok()
}

fn help(stdout: &mut dyn Write, secrets: &[String]) -> u8 {
    let run = parley::ulid(parley::now_ms());
    for (index, (mut line, schema)) in descriptions().enumerate() {
        line["run"] = json!(run);
        line["seq"] = json!(index + 1);
        line["t"] = json!(parley::now_ms());
        line["_schema"] = schema_ref(schema);
        if !safe(&line, secrets) || !write_line(stdout, &line) {
            return 6;
        }
    }
    0
}

fn emit(
    receipt: &CompatReceipt,
    exit: u8,
    secrets: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let mut line = json!(receipt);
    let mut exit = exit;
    if !safe(&line, secrets) {
        let mut refused = self::receipt();
        exit = refuse(
            &mut refused,
            Status::Indeterminate,
            "Run in an environment without credential variables.",
        );
        refused.contract_digest = receipt.contract_digest.clone();
        for field in [
            &mut refused.binary_version,
            &mut refused.binary_schema_digest,
            &mut refused.contract_digest,
        ] {
            if !safe(field, secrets) {
                *field = Value::Null;
            }
        }
        line = json!(refused);
    }
    if !safe(&line, secrets) || !write_line(stdout, &line) {
        return 6;
    }
    if exit != 0 {
        let diagnostic = json!({"event":"error", "t": line["t"], "seq": 2, "run":line["run"], "code":"compat.refused", "problem":"The compatibility check did not admit the supplied contract.", "remedy":line["remediation"], "_schema":schema_ref(schemas::ERROR)});
        if !safe(&diagnostic, secrets) || !write_line(stderr, &diagnostic) {
            return 6;
        }
    }
    exit
}

/// Constructed only after reading and verifying the exact contract bytes.
pub struct Admission {
    result: CompatReceipt,
    operation: Operation,
}

impl Admission {
    pub(crate) fn bind(&self, resolved: &mut Value) {
        resolved["skill_contract"] = json!({
            "contract_digest": self.result.contract_digest,
            "operation": self.operation.pair(),
        });
    }

    pub(crate) fn record(mut self, run: &mut Run<'_>) {
        run.id().clone_into(&mut self.result.run);
        run.step(
            "admit skill operation",
            "binary version, capability revisions and operation declaration checked",
            Some(json!({"operation": self.operation.pair(), "compat": self.result})),
        );
    }
}

pub fn invalid_dispatch(secrets: &[String], stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let mut result = receipt();
    let exit = refuse(
        &mut result,
        Status::InvalidRequest,
        "Supply --skill-contract FILE once with a valid operation and its arguments.",
    );
    emit(&result, exit, secrets, stdout, stderr)
}

/// No disk receipt, retention or domain effects are permitted before this succeeds.
pub fn admit(
    path: &Path,
    operation: Option<Operation>,
    secrets: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<Admission, u8> {
    let mut result = receipt();
    let profile = operation.map_or(Profile::Unavailable, Profile::Dispatch);
    let exit = check(path, &mut result, capabilities::lookup, profile);
    if exit != 0 {
        return Err(emit(&result, exit, secrets, stdout, stderr));
    }
    // The entire nested envelope is a receipt payload subject to redaction.
    // Never mutate when the operation could only record an altered decision.
    if let Some(operation) = operation
        && safe(
            &json!({"compat": result, "operation": operation.pair()}),
            secrets,
        )
    {
        return Ok(Admission { result, operation });
    }
    let exit = refuse(
        &mut result,
        Status::Indeterminate,
        "Run in an environment without credential variables.",
    );
    Err(emit(&result, exit, secrets, stdout, stderr))
}

pub fn main(
    args: &[OsString],
    cwd: &Path,
    secrets: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    run(args, cwd, secrets, stdout, stderr, capabilities::lookup)
}

fn run(
    args: &[OsString],
    cwd: &Path,
    secrets: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    lookup: Lookup,
) -> u8 {
    if matches!(args, [flag] if flag == "--help" || flag == "-h" || flag == "--schema") {
        return help(stdout, secrets);
    }
    let mut receipt = receipt();
    let exit = match args {
        [flag, file]
            if flag == "--contract"
                && !file.is_empty()
                && file.to_str().is_some_and(|name| !name.starts_with("--")) =>
        {
            check(&cwd.join(file), &mut receipt, lookup, Profile::Standalone)
        }
        _ => refuse(&mut receipt, Status::InvalidRequest, USAGE),
    };
    emit(&receipt, exit, secrets, stdout, stderr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn contract_open_cannot_wait_for_a_fifo_writer() {
        let input = tempfile::NamedTempFile::new().unwrap();
        let file = open_contract(input.path()).unwrap();
        let flags = rustix::fs::fcntl_getfl(&file).unwrap();
        assert!(flags.contains(rustix::fs::OFlags::NONBLOCK));
    }

    fn deprecated_lookup(id: &str, version: i64) -> Option<CapabilityRevision> {
        capabilities::lookup(id, version).map(|mut revision| {
            revision.deprecated = true;
            revision.remediation = "Migrate to an active revision when available.".into();
            revision
        })
    }

    #[test]
    fn deprecated_pair_returns_zero_with_a_complete_cli_receipt() {
        let dir = tempfile::tempdir().unwrap();
        let input = json!({"contract_version":1,"skill":"taskalisk","skill_version":"1.2.0","requires":{"taskalisk":format!("={VERSION}"),"capabilities":[{"id":"plan.replay","version":1}]}}).to_string();
        std::fs::write(dir.path().join("contract.json"), &input).unwrap();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let exit = run(
            &["--contract".into(), "contract.json".into()],
            dir.path(),
            &[],
            &mut stdout,
            &mut stderr,
            deprecated_lookup,
        );
        assert_eq!(exit, 0);
        assert_eq!(stderr, [] as [u8; 0]);
        let observed: CompatReceipt = serde_json::from_slice(&stdout).unwrap();
        assert_eq!(observed.status, Status::Deprecated);
        assert!(observed.compatible);
        assert_eq!(observed.version_ok, true);
        assert_eq!(observed.capabilities_ok, true);
        assert_eq!(
            observed.deprecated_pairs,
            json!([{"id":"plan.replay","version":1}])
        );
        assert_eq!(observed.missing, json!([]));
        assert_eq!(observed.contract_digest, sha256::hex(input.as_bytes()));
        assert_eq!(
            observed.remediation,
            "plan.replay@1: Migrate to an active revision when available."
        );
        assert!(!dir.path().join(".parley").exists());
        eprintln!(
            "deprecated compatibility exit={exit}, stdout={}, stderr={}",
            String::from_utf8_lossy(&stdout).trim_end(),
            String::from_utf8_lossy(&stderr)
        );
    }

    #[test]
    fn output_failure_is_indeterminate() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let mut stderr = Vec::new();
        assert_eq!(
            run(
                &[],
                dir.path(),
                &[],
                &mut Broken,
                &mut stderr,
                capabilities::lookup
            ),
            6
        );
        assert!(!dir.path().join(".parley").exists());
    }
}
