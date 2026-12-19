//! Running `gh`: an argument vector, never a shell string.

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{GhError, scrub, secrets};

const FALLBACK_GH_PATHS: [&str; 2] = ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"];

/// Variables removed from `gh`'s environment, inherited or given: each makes
/// `gh` write for a terminal, in colour, or with debug output, none of which
/// a reader of its output expects.
const UNSET: [&str; 4] = ["GH_FORCE_TTY", "CLICOLOR_FORCE", "GH_DEBUG", "DEBUG"];

/// Variables `gh` always runs with: no prompt, no colour, no update notice,
/// no pager.
const FORCED: [(&str, &str); 4] = [
    ("GH_PROMPT_DISABLED", "1"),
    ("NO_COLOR", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
    ("GH_PAGER", "cat"),
];

/// How `gh` is run: the program and the environment it is given on top of
/// this process's. The variables of [`UNSET`] and [`FORCED`] are applied
/// after `env`, so the caller cannot turn them off.
#[derive(Clone, Debug)]
pub struct Runner {
    pub program: OsString,
    pub env: Vec<(OsString, OsString)>,
    /// The working directory `gh` runs in; this process's when `None`.
    pub dir: Option<PathBuf>,
}

/// A `gh` run that did not succeed.
pub enum Refusal {
    /// `gh` reported HTTP 404, the one failure a lookup may read as "none"
    /// (the Python compiler's `"HTTP 404" in err`).
    NotFound,
    /// Any other failure.
    Failed(GhError),
}

impl Runner {
    /// Runs `gh` with `argv` and returns its standard output.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::NotFound`] when `gh` reports HTTP 404, and
    /// [`Refusal::Failed`] for any other failure.
    pub fn run(&self, source: &str, argv: &[String]) -> Result<Vec<u8>, Refusal> {
        self.run_with(source, argv, None)
    }

    /// Runs `gh` with `argv` and `input` on its standard input, and returns
    /// its standard output.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::NotFound`] when `gh` reports HTTP 404, and
    /// [`Refusal::Failed`] for any other failure.
    pub fn run_with(
        &self,
        source: &str,
        argv: &[String],
        input: Option<&[u8]>,
    ) -> Result<Vec<u8>, Refusal> {
        self.request(source, argv, input, false)
    }

    /// gh exits 1 for GraphQL field errors even when it returns data.
    /// The reader must validate every error path before using any returned aliases.
    ///
    /// # Errors
    ///
    /// Returns a [`GhError`] when `gh` fails, including HTTP 404.
    pub fn run_graphql_batch(&self, source: &str, argv: &[String]) -> Result<Vec<u8>, GhError> {
        self.request(source, argv, None, true)
            .map_err(|refusal| strict_error(source, refusal))
    }

    fn request(
        &self,
        source: &str,
        argv: &[String],
        input: Option<&[u8]>,
        accept_partial_graphql: bool,
    ) -> Result<Vec<u8>, Refusal> {
        let secrets = secrets(&self.env);
        let failed = |detail: String| {
            Refusal::Failed(GhError::CommandFailed {
                source: source.to_owned(),
                detail: scrub(&detail, &secrets),
            })
        };
        let program = self.resolved_program();
        let mut command = Command::new(&program);
        command
            .args(argv)
            .envs(self.env.iter().map(|(k, v)| (k, v)));
        // After the caller's variables, so that none of them turns this off.
        for name in UNSET {
            command.env_remove(name);
        }
        command.envs(FORCED).stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        if let Some(dir) = &self.dir {
            command.current_dir(dir);
        }
        let not_run = |error: std::io::Error| {
            failed(format!(
                "{} could not be run: {error}",
                self.program.to_string_lossy()
            ))
        };
        let output = match input {
            None => command.output().map_err(not_run)?,
            Some(bytes) => {
                command.stdout(Stdio::piped()).stderr(Stdio::piped());
                let mut child = command.spawn().map_err(not_run)?;
                if let Some(mut stdin) = child.stdin.take() {
                    // A gh that exits before reading all of it fails below.
                    let _ = stdin.write_all(bytes);
                }
                child.wait_with_output().map_err(not_run)?
            }
        };
        if output.status.success()
            || (accept_partial_graphql
                && output.status.code() == Some(1)
                && has_graphql_partial_data(&output.stdout))
        {
            return Ok(output.stdout);
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("HTTP 404") {
            return Err(Refusal::NotFound);
        }
        Err(failed(if stderr.trim().is_empty() {
            format!("command failed ({})", output.status)
        } else {
            stderr.into_owned()
        }))
    }

    /// Runs `gh`; HTTP 404 is a failure like any other.
    ///
    /// # Errors
    ///
    /// Returns a [`GhError`] when `gh` fails, including HTTP 404.
    pub fn run_strict(&self, source: &str, argv: &[String]) -> Result<Vec<u8>, GhError> {
        self.run(source, argv)
            .map_err(|refusal| strict_error(source, refusal))
    }

    fn effective_path(&self) -> Option<OsString> {
        self.env
            .iter()
            .rev()
            .find_map(|(key, value)| (key == OsStr::new("PATH")).then(|| value.clone()))
            .or_else(|| std::env::var_os("PATH"))
    }

    fn resolved_program(&self) -> OsString {
        let path_env = self.effective_path();
        let fallbacks = [
            Path::new(FALLBACK_GH_PATHS[0]),
            Path::new(FALLBACK_GH_PATHS[1]),
        ];
        resolve_program(&self.program, path_env.as_deref(), &fallbacks)
    }
}

fn strict_error(source: &str, refusal: Refusal) -> GhError {
    match refusal {
        Refusal::Failed(error) => error,
        Refusal::NotFound => GhError::CommandFailed {
            source: source.to_owned(),
            detail: "Not Found (HTTP 404)".to_owned(),
        },
    }
}

fn has_graphql_partial_data(bytes: &[u8]) -> bool {
    use serde_json::Value;
    serde_json::from_slice::<Value>(bytes).is_ok_and(|value| {
        value.get("data").is_some_and(Value::is_object)
            && value
                .get("errors")
                .and_then(Value::as_array)
                .is_some_and(|errors| !errors.is_empty())
    })
}

/// Resolves `program` against `path_env`, falling back to `fallbacks` only
/// when `program` is the bare `"gh"` command and is not found on `path_env`.
fn resolve_program(program: &OsStr, path_env: Option<&OsStr>, fallbacks: &[&Path]) -> OsString {
    if program != OsStr::new("gh") {
        return program.to_owned();
    }
    if let Some(path) = path_env {
        for dir in std::env::split_paths(path) {
            if dir.as_os_str().is_empty() {
                continue;
            }
            let candidate = dir.join("gh");
            if is_executable_file(&candidate) {
                return candidate.into_os_string();
            }
        }
    }
    for &fallback in fallbacks {
        if is_executable_file(fallback) {
            return fallback.as_os_str().to_owned();
        }
    }
    program.to_owned()
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "issue-dag-gh-run-{}-{}",
                std::process::id(),
                NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn write_executable(&self, rel: &str) -> PathBuf {
            let file = self.path.join(rel);
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            fs::write(&file, "#!/bin/sh\nexit 0\n").expect("write executable");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&file, fs::Permissions::from_mode(0o755))
                    .expect("chmod executable");
            }
            file
        }

        fn write_plain_file(&self, rel: &str) -> PathBuf {
            let file = self.path.join(rel);
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            fs::write(&file, "not executable").expect("write file");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&file, fs::Permissions::from_mode(0o644))
                    .expect("chmod plain file");
            }
            file
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn resolve_program_prefers_path_over_fallback() {
        let tmp = TempDir::new();
        let path_gh = tmp.write_executable("path-bin/gh");
        let fallback_gh = tmp.write_executable("homebrew/bin/gh");
        let path_dir = path_gh.parent().expect("parent");

        let resolved = resolve_program(
            OsStr::new("gh"),
            Some(path_dir.as_os_str()),
            &[fallback_gh.as_path()],
        );
        assert_eq!(resolved, path_gh.as_os_str());
    }

    #[test]
    fn resolve_program_falls_back_when_gh_missing_from_path() {
        let tmp = TempDir::new();
        let empty_dir = tmp.path.join("empty-bin");
        fs::create_dir_all(&empty_dir).expect("create empty dir");
        let missing_fallback = tmp.path.join("missing/gh");
        let fallback_gh = tmp.write_executable("homebrew/bin/gh");

        let resolved = resolve_program(
            OsStr::new("gh"),
            Some(empty_dir.as_os_str()),
            &[missing_fallback.as_path(), fallback_gh.as_path()],
        );
        assert_eq!(resolved, fallback_gh.as_os_str());
    }

    #[test]
    fn resolve_program_falls_back_when_path_is_empty_or_unset() {
        let tmp = TempDir::new();
        let fallback_gh = tmp.write_executable("homebrew/bin/gh");

        assert_eq!(
            resolve_program(OsStr::new("gh"), None, &[fallback_gh.as_path()]),
            fallback_gh.as_os_str()
        );
        assert_eq!(
            resolve_program(
                OsStr::new("gh"),
                Some(OsStr::new("")),
                &[fallback_gh.as_path()],
            ),
            fallback_gh.as_os_str()
        );
    }

    #[test]
    fn resolve_program_does_not_fall_back_for_explicit_program_override() {
        let tmp = TempDir::new();
        let fallback_gh = tmp.write_executable("homebrew/bin/gh");

        assert_eq!(
            resolve_program(OsStr::new("/custom/gh"), None, &[fallback_gh.as_path()]),
            OsStr::new("/custom/gh")
        );
        assert_eq!(
            resolve_program(OsStr::new("custom-gh"), None, &[fallback_gh.as_path()]),
            OsStr::new("custom-gh")
        );
    }

    #[cfg(unix)]
    #[test]
    fn resolve_program_skips_non_executable_fallback() {
        let tmp = TempDir::new();
        let non_exec = tmp.write_plain_file("bad/gh");
        let exec = tmp.write_executable("good/gh");

        let resolved = resolve_program(
            OsStr::new("gh"),
            Some(OsStr::new("")),
            &[non_exec.as_path(), exec.as_path()],
        );
        assert_eq!(resolved, exec.as_os_str());
    }

    #[test]
    fn runner_effective_path_prefers_last_runner_env_over_process_env() {
        let runner = Runner {
            program: OsString::from("gh"),
            env: vec![
                (OsString::from("PATH"), OsString::from("/first")),
                (OsString::from("PATH"), OsString::from("/second")),
            ],
            dir: None,
        };
        assert_eq!(runner.effective_path(), Some(OsString::from("/second")));
    }
}
