//! Install the embedded canonical task template without replacing local content.

use std::fs::File;
use std::io::Write as _;
use std::path::Path;

use serde_json::json;

use crate::parley::Run;
use crate::sha256;

pub const TASK: &[u8] = include_bytes!("../../../skills/taskalisk/templates/issue/task.md");

fn write_new(path: &Path) -> std::io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(TASK)?;
    file.sync_all()
}

pub fn install(run: &mut Run<'_>, destination: &Path) {
    match write_new(destination) {
        Ok(()) => run.step(
            "installed task.md",
            "created a new file from the canonical issue template",
            Some(json!({"bytes": TASK.len(), "sha256": sha256::hex(TASK)})),
        ),
        Err(error) => run.error(
            "templates.install_failed",
            "could not install task.md",
            Some("Inspect the destination for existing or partial content and retry in a fresh writable directory."),
            Some(false),
            Some(json!({"reason": error.kind().to_string()})),
        ),
    }
}
