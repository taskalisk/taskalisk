//! Validates the contract inputs of a staged Taskalisk source package.
#![forbid(unsafe_code)]

#[path = "crates/taskalisk/src/sha256.rs"]
mod sha256;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io::{Error as IoError, ErrorKind};
use std::path::Path;

const INDEX: &str = "contract-index.json";
const ROOTS: &[&str] = &[
    "crates/taskalisk/schemas",
    "crates/taskalisk/generated",
    "crates/taskalisk/fixtures/capabilities",
    "skills/taskalisk/schemas",
    "skills/taskalisk/templates",
];
const REQUIRED: &[&str] = &[
    "crates/taskalisk/schemas/taskalisk.graphql",
    "crates/taskalisk/schemas/capabilities.graphql",
    "crates/taskalisk/generated/capabilities/messages.rs",
    "crates/taskalisk/generated/capabilities/taskalisk.capabilities.schema.json",
    "crates/taskalisk/fixtures/capabilities/plan-replay-v1.json",
];

fn invalid(message: String) -> IoError {
    IoError::new(ErrorKind::InvalidData, message)
}

fn enumerate(path: &Path, files: &mut BTreeSet<String>) -> Result<(), IoError> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_dir() {
        for entry in fs::read_dir(path)? {
            enumerate(&entry?.path(), files)?;
        }
    } else if kind.is_file() {
        let name = path
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/-_.".contains(&byte))
        {
            return Err(invalid(format!(
                "invalid packaged contract input path: {name:?}"
            )));
        }
        files.insert(name);
    } else {
        return Err(invalid(format!(
            "non-regular packaged contract input: {path:?}"
        )));
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed={INDEX}");
    let bytes =
        fs::read(INDEX).map_err(|error| invalid(format!("contract index {INDEX}: {error}")))?;
    // Arrays of exact two-string pairs reject malformed objects and unknown
    // fields. Collecting explicitly rejects duplicate paths before any reads.
    let pairs: Vec<[String; 2]> = serde_json::from_slice(&bytes)
        .map_err(|error| invalid(format!("malformed contract index: {error}")))?;
    let mut entries = BTreeMap::new();
    for [path, expected] in pairs {
        if entries.insert(path, expected).is_some() {
            return Err(invalid("duplicate contract index input".to_owned()).into());
        }
    }
    let mut files = BTreeSet::new();
    for root in ROOTS {
        println!("cargo:rerun-if-changed={root}");
        enumerate(Path::new(root), &mut files)?;
    }
    for path in REQUIRED {
        if !files.contains(*path) {
            return Err(invalid(format!("contract index missing required input {path}")).into());
        }
    }
    if !entries.keys().eq(files.iter()) {
        return Err(
            invalid("contract index input set does not match packaged files".to_owned()).into(),
        );
    }
    for (path, expected) in entries {
        let content = fs::read(&path)
            .map_err(|error| invalid(format!("contract index input {path}: {error}")))?;
        if sha256::hex(&content) != expected {
            return Err(invalid(format!("contract index digest mismatch for {path}")).into());
        }
    }
    Ok(())
}
