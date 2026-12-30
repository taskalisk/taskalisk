//! Render and exclusively install embedded issue forms after guarded dispatch.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::Path;

use issue_dag_core::Repo;
use serde_json::json;

use crate::parley::Run;
use crate::sha256;

macro_rules! template {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../../../skills/taskalisk/templates/issue/", $name)),
        )
    };
}

const TASK_FORM: (&str, &str) = template!("task.md");
pub const TASK: &[u8] = TASK_FORM.1.as_bytes();

const FORMS: &[(&str, &str)] = &[
    template!("bug.md"),
    template!("config.yml"),
    template!("decision.md"),
    template!("feature.md"),
    template!("investigation.md"),
    template!("milestone.md"),
    template!("release.md"),
    template!("research.md"),
    template!("roadmap.md"),
    template!("spike.md"),
    TASK_FORM,
    template!("workstream.md"),
];

pub struct Install {
    pub directory: String,
    pub repository: Option<String>,
}

impl Install {
    pub fn parse(words: &[String]) -> Option<Self> {
        let [_, verb, flag, directory, tail @ ..] = words else {
            return None;
        };
        if verb != "install" || flag != "--to" || directory.is_empty() || directory.starts_with('-')
        {
            return None;
        }
        let repository = match tail {
            [] => None,
            [option, name] if option == "--repo" => {
                let repo = Repo::parse(name)?;
                if matches!(repo.owner(), "." | "..") || matches!(repo.name(), "." | "..") {
                    return None;
                }
                // Validate with issue-dag, but preserve the spelling supplied to the skill.
                Some(name.clone())
            }
            _ => return None,
        };
        Some(Self {
            directory: directory.clone(),
            repository,
        })
    }

    pub fn render(&self) -> Vec<(&'static str, String)> {
        let Some(repository) = &self.repository else {
            return vec![(TASK_FORM.0, TASK_FORM.1.to_owned())];
        };
        let replacement = format!("{repository}#NEW");
        FORMS
            .iter()
            .map(|&(name, text)| (name, text.replace("OWNER/REPO#NEW", &replacement)))
            .collect()
    }
}

fn vacant(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn failure(run: &mut Run<'_>, name: &str, error: &io::Error) {
    run.error(
        "templates.install_failed",
        &format!("could not install {name}"),
        Some("Inspect the destination for existing or partial content and retry in a fresh writable directory."),
        Some(false),
        Some(json!({"reason": error.kind().to_string()})),
    );
}

pub fn install(run: &mut Run<'_>, parent: &Path, files: &[(&str, String)]) {
    // Inspect every leaf, including dangling links, before creating any file.
    // Exclusive creation still protects a name taken after this preflight.
    for (name, _) in files {
        if let Err(error) = vacant(&parent.join(name)) {
            return failure(run, name, &error);
        }
    }
    for (name, content) in files {
        let bytes = content.as_bytes();
        if let Err(error) = write_new(&parent.join(name), bytes) {
            return failure(run, name, &error);
        }
        run.step(
            &format!("installed {name}"),
            "created a new file from the canonical issue template",
            Some(json!({"bytes": bytes.len(), "sha256": sha256::hex(bytes)})),
        );
        if !run.sinks_ready() {
            return;
        }
    }
}
