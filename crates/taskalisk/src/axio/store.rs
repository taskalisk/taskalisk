//! Filesystem adapter for shadow artifacts. This module encodes JSON and
//! publishes each final name only after the write succeeds.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::ports::{ArtifactName, AxioArtifactStore, PublishedBundle};
use super::wire;
use crate::axio_domain::{MergeBundle, ShadowAudit};

const MAX_ARTIFACT_CREATE_ATTEMPTS: u32 = 64;

static NEXT_ARTIFACT_SEQ: AtomicU64 = AtomicU64::new(0);

/// Directory-backed artifact store. The composition root supplies the directory.
pub struct FsArtifactStore {
    dir: PathBuf,
}

impl FsArtifactStore {
    /// Stores artifacts under `dir`.
    #[must_use]
    pub const fn new(dir: PathBuf) -> Self {
        Self { dir }
    }
}

impl AxioArtifactStore for FsArtifactStore {
    fn publish_bundle(
        &self,
        name: &ArtifactName,
        bundle: &MergeBundle,
    ) -> Result<PublishedBundle, String> {
        fs::create_dir_all(&self.dir).map_err(|err| format!("create shadow dir: {err}"))?;
        let bytes = wire::encode_bundle(bundle)?;
        let stem = reserve_stem(&self.dir, &artifact_slug(name))?;
        let filename = format!("{stem}.axio-input.json");
        publish_bytes(&self.dir, &filename, &bytes)?;
        Ok(PublishedBundle { filename })
    }

    fn publish_audit(
        &self,
        published: &PublishedBundle,
        audit: &ShadowAudit,
    ) -> Result<(), String> {
        let bytes = wire::encode_audit(audit)?;
        let filename = published
            .filename
            .strip_suffix(".axio-input.json")
            .map(|stem| format!("{stem}.shadow-audit.json"))
            .ok_or_else(|| "published bundle name is not an Axio input".to_owned())?;
        publish_bytes(&self.dir, &filename, &bytes)
    }
}

fn artifact_slug(name: &ArtifactName) -> String {
    let sanitize = |text: &str| -> String {
        text.chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                    ch
                } else {
                    '_'
                }
            })
            .collect()
    };
    let short_head = name.head.get(..12).unwrap_or(&name.head);
    format!(
        "{}-{}-pr{}-{}",
        sanitize(&name.owner),
        sanitize(&name.name),
        name.pull_request,
        sanitize(short_head),
    )
}

fn reserve_stem(dir: &Path, slug: &str) -> Result<String, String> {
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    for attempt in 0..MAX_ARTIFACT_CREATE_ATTEMPTS {
        let seq = NEXT_ARTIFACT_SEQ.fetch_add(1, Ordering::Relaxed);
        let stem = if attempt == 0 {
            format!("{slug}-{nanos}-p{pid}-seq{seq}")
        } else {
            format!("{slug}-{nanos}-p{pid}-seq{seq}-r{attempt}")
        };
        let bundle = dir.join(format!("{stem}.axio-input.json"));
        let audit = dir.join(format!("{stem}.shadow-audit.json"));
        if !bundle.exists() && !audit.exists() {
            return Ok(stem);
        }
    }
    Err("unable to reserve unique shadow artifact stem".to_owned())
}

fn publish_bytes(dir: &Path, filename: &str, bytes: &[u8]) -> Result<(), String> {
    let final_path = dir.join(filename);
    let temp_path = dir.join(format!(".{filename}.tmp"));
    let write = write_private(&temp_path, bytes);
    if let Err(err) = write {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }
    fs::rename(&temp_path, &final_path).map_err(|err| {
        let _ = fs::remove_file(&temp_path);
        format!("publish {filename}: {err}")
    })
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|err| format!("create {}: {err}", path.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .map_err(|err| format!("write {}: {err}", path.display()))
}
