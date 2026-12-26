//! This module owns the declaration, retention and single read of Explorer's inputs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::Request;
use crate::{cli, parley::Run, replay};

#[derive(Default)]
pub(super) struct Inputs {
    files: Vec<(&'static str, PathBuf)>,
    contents: BTreeMap<&'static str, String>,
}

impl Inputs {
    pub(super) fn new(request: &Request, cwd: &Path) -> Self {
        let files = [
            ("graph", &request.dag),
            ("observations", &request.bundle),
            ("plan", &request.plan),
            ("issues", &request.issues),
            ("guide", &request.guide),
        ]
        .into_iter()
        .filter_map(|(role, name)| name.as_ref().map(|name| (role, cwd.join(name))))
        .collect();
        Self {
            files,
            ..Self::default()
        }
    }

    pub(super) fn paths(&self) -> Vec<&Path> {
        self.files.iter().map(|(_, path)| path.as_path()).collect()
    }

    pub(super) fn declarations(&self, cwd: &Path) -> Vec<Value> {
        self.files
            .iter()
            .map(|(role, path)| json!({"role": role, "path": cli::relative(path, cwd)}))
            .collect()
    }

    pub(super) fn read(&mut self, run: &mut Run<'_>) -> bool {
        for (index, (role, path)) in self.files.iter().enumerate() {
            if let Some(text) = replay::read_input(run, role, "explore", path, Some(index)) {
                self.contents.insert(role, text);
            }
        }
        self.contents.len() == self.files.len()
    }

    pub(super) fn get(&self, role: &str) -> Option<&str> {
        self.contents.get(role).map(String::as_str)
    }
}
