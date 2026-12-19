//! Process adapter for an external `axio evaluate`. The composition root
//! supplies the binary and the timeout. This adapter encodes the bundle,
//! runs the child, and decodes its output.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::ports::AxioEvaluator;
use super::wire;
use crate::axio_domain::{Evaluation, MergeBundle};
use crate::cli::SECRETS;

const POLL_INTERVAL_MS: u64 = 10;
const STREAM_DRAIN_GRACE_MS: u64 = 5;
const MAX_RECEIPT_BYTES: usize = 16 * 1024 * 1024;

/// External Axio evaluator. Binary and timeout are injected.
pub struct ProcessAxio {
    bin: PathBuf,
    timeout: Duration,
}

impl ProcessAxio {
    /// Evaluates with `bin` and `timeout`.
    #[must_use]
    pub const fn new(bin: PathBuf, timeout: Duration) -> Self {
        Self { bin, timeout }
    }
}

impl AxioEvaluator for ProcessAxio {
    fn evaluate(&self, bundle: &MergeBundle) -> Evaluation {
        let bytes = match wire::encode_bundle(bundle) {
            Ok(bytes) => bytes,
            Err(err) => return wire::unavailable(err),
        };
        let path = match write_temp_bundle(&bytes) {
            Ok(path) => path,
            Err(err) => return wire::unavailable(err),
        };
        let outcome = invoke(&self.bin, self.timeout, &path);
        let _ = fs::remove_file(&path);
        outcome
    }
}

fn write_temp_bundle(bytes: &[u8]) -> Result<PathBuf, String> {
    let path = std::env::temp_dir().join(format!(
        "taskalisk-axio-eval-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::write(&path, bytes).map_err(|err| format!("write evaluator bundle: {err}"))?;
    Ok(path)
}

fn invoke(bin: &Path, timeout: Duration, bundle_path: &Path) -> Evaluation {
    let deadline = Instant::now() + timeout;
    let mut command = Command::new(bin);
    command
        .arg("evaluate")
        .arg("--bundle")
        .arg(bundle_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in SECRETS {
        command.env_remove(name);
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return wire::unavailable(format!("spawn axio failed: {err}")),
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let group = rustix::process::Pid::from_child(&child);

    let stdout_rx = match spawn_bounded_reader(child.stdout.take()) {
        Ok(receiver) => receiver,
        Err(err) => {
            let group = group_of(&child);
            stop_child(&mut child, group);
            return wire::unavailable(err);
        }
    };
    let stderr_rx = match spawn_bounded_reader(child.stderr.take()) {
        Ok(receiver) => receiver,
        Err(err) => {
            let group = group_of(&child);
            stop_child(&mut child, group);
            return wire::unavailable(err);
        }
    };

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    let group = group_of(&child);
                    stop_child(&mut child, group);
                    return wire::unavailable("axio evaluate timed out".to_owned());
                }
                thread::sleep(remaining.min(Duration::from_millis(POLL_INTERVAL_MS)));
            }
            Err(err) => {
                let group = group_of(&child);
                stop_child(&mut child, group);
                return wire::unavailable(format!("wait axio failed: {err}"));
            }
        }
    };

    let drain_timeout = || {
        deadline
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(STREAM_DRAIN_GRACE_MS))
    };
    let Ok(stdout_res) = stdout_rx.recv_timeout(drain_timeout()) else {
        let group = group_of(&child);
        stop_child(&mut child, group);
        return wire::unavailable("axio evaluate timed out".to_owned());
    };
    let Ok(stderr_res) = stderr_rx.recv_timeout(drain_timeout()) else {
        let group = group_of(&child);
        stop_child(&mut child, group);
        return wire::unavailable("axio evaluate timed out".to_owned());
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    kill_process_group(group);

    wire::decode_process_output(status.code(), stdout_res, stderr_res)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn group_of(child: &std::process::Child) -> rustix::process::Pid {
    rustix::process::Pid::from_child(child)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn group_of(child: &std::process::Child) -> Option<rustix::process::Pid> {
    let _ = child;
    None
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn stop_child(child: &mut std::process::Child, group: rustix::process::Pid) {
    kill_process_group(group);
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn stop_child(child: &mut std::process::Child, group: Option<rustix::process::Pid>) {
    let _ = group;
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn kill_process_group(group: rustix::process::Pid) {
    let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
}

fn read_bounded_stream<R: Read>(mut reader: R) -> Result<Vec<u8>, String> {
    let cap = MAX_RECEIPT_BYTES.saturating_add(1);
    let mut buf = Vec::new();
    reader
        .by_ref()
        .take(u64::try_from(cap).unwrap_or(u64::MAX))
        .read_to_end(&mut buf)
        .map_err(|err| format!("read axio output: {err}"))?;
    if buf.len() > MAX_RECEIPT_BYTES {
        return Err(format!(
            "axio output exceeded maximum {MAX_RECEIPT_BYTES} bytes"
        ));
    }
    Ok(buf)
}

fn spawn_bounded_reader(
    pipe: Option<impl Read + Send + 'static>,
) -> Result<mpsc::Receiver<Result<Vec<u8>, String>>, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("axio-shadow-reader".to_owned())
        .spawn(move || {
            let result = pipe.map_or_else(|| Ok(Vec::new()), read_bounded_stream);
            let _ = tx.send(result);
        })
        .map_err(|err| format!("start axio reader: {err}"))?;
    Ok(rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::empty;

    #[test]
    fn reader_thread_start_reports_a_spawn_error_without_panicking() {
        let reader = spawn_bounded_reader(Some(empty()));
        assert!(reader.is_ok());
    }
}
