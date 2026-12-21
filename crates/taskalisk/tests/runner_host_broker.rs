//! Connects the operator-side signer, issuer, reader, and scoped socket.

#![cfg(target_os = "macos")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpStream;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use issue_dag_core::{IssueRef, IssueState, Repo};
use taskalisk::claim_authority::AcquisitionId;
use taskalisk::claim_watch::{
    Acquisition, ClaimWatch, DraftReading, EligibilitySource, Expected, ExpectedDraft, Grant,
    IssueReading, Ownership, Policy, StopReason, approval_digest,
};
use taskalisk::publisher::{
    Disposition, EffectRecord, Forge, Lookup, ProtectedRequest, Publication, PublicationKind,
    Publisher, Sent, inspect,
};
use taskalisk::runner::{
    AgentOutcome, AgentRun, AgentRunner, AgentSettings, AgentTarget, ConfiguredGitHubBroker,
    GitHubProgressApproval, GitHubScopeAuthority, HostGitHubIssueBroker, LegacyGitHubAccess,
    OperatorSettings, ProgressSubmissionError, PublishedProgress, ScopedGitHubIssueReader,
    SeatbeltBroker, SeatbeltSandbox, load_operator_settings, post_broker_progress,
    read_broker_issue,
};

#[test]
fn configured_broker_serves_only_the_approved_run_and_removes_its_socket() {
    exercise_broker(false, CredentialFixture::Fixed);
}

#[test]
#[ignore = "requires native Seatbelt outside the outer test sandbox"]
fn configured_broker_serves_a_confined_agent() {
    exercise_broker(true, CredentialFixture::Fixed);
}

#[test]
fn a_ninety_minute_broker_session_rotates_and_rechecks_scope() {
    exercise_broker(false, CredentialFixture::Rotating);
}

#[test]
#[ignore = "requires native Seatbelt outside the outer test sandbox"]
fn a_ninety_minute_confined_agent_uses_the_rotated_credential() {
    exercise_broker(true, CredentialFixture::Rotating);
}

#[test]
fn ending_the_broker_session_cancels_an_active_credential_renewal() {
    exercise_broker(false, CredentialFixture::CancelRenewal);
}

#[test]
fn ending_the_broker_session_cancels_an_active_issue_read() {
    exercise_broker(false, CredentialFixture::CancelRead);
}

const TASK_HEAD: &str = "abcdef0123456789abcdef0123456789abcdef01";

#[test]
fn configured_progress_broker_keeps_write_authority_bound_to_its_grant() {
    exercise_broker(false, CredentialFixture::Progress);
}

#[test]
#[ignore = "requires native Seatbelt outside the outer test sandbox"]
fn confined_agent_reports_progress_without_receiving_app_credentials() {
    exercise_broker(true, CredentialFixture::Progress);
}

#[test]
#[ignore = "requires native Seatbelt outside the outer test sandbox"]
fn confined_legacy_agent_receives_only_the_scoped_github_route() {
    exercise_broker(true, CredentialFixture::Legacy);
}

#[test]
fn a_progress_post_with_an_uncertain_response_is_not_reported_as_refused() {
    exercise_broker(false, CredentialFixture::ProgressUnconfirmed);
}

#[test]
fn ending_the_broker_session_cancels_the_final_progress_rule_check() {
    exercise_broker(false, CredentialFixture::ProgressInterrupted);
}

// flyingrobots/taskalisk#291: a mediated scope keeps its protected write
// credential with the trusted publisher, so the host broker must not open a
// direct progress writer for it.
#[test]
fn a_mediated_progress_session_without_publisher_admission_records_zero_provider_writes() {
    exercise_broker(false, CredentialFixture::MediatedProgress);
}

#[test]
fn a_mediated_progress_post_is_written_only_after_publisher_admission() {
    exercise_broker(false, CredentialFixture::PublishedProgress);
}

#[test]
fn published_progress_keeps_an_unknown_write_pending_and_refuses_a_retry() {
    exercise_broker(false, CredentialFixture::Publication(ProgressCase::Unknown));
}

#[test]
fn published_progress_replies_with_one_unconfirmed_frame_for_an_unknown_write() {
    exercise_broker(
        false,
        CredentialFixture::Publication(ProgressCase::UnknownFrame),
    );
}

#[test]
fn published_progress_records_a_confirmed_non_application_as_a_refusal() {
    exercise_broker(
        false,
        CredentialFixture::Publication(ProgressCase::NotApplied),
    );
}

#[test]
fn published_progress_refuses_a_stopped_watch_before_sending() {
    exercise_broker(false, CredentialFixture::Publication(ProgressCase::Stopped));
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ProgressCase {
    Unknown,
    UnknownFrame,
    NotApplied,
    Stopped,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum CredentialFixture {
    Fixed,
    Legacy,
    Progress,
    ProgressUnconfirmed,
    ProgressInterrupted,
    MediatedProgress,
    PublishedProgress,
    Publication(ProgressCase),
    Rotating,
    CancelRenewal,
    CancelRead,
}

#[test]
#[ignore = "child fixture invoked by the native Seatbelt test"]
fn confined_broker_client() {
    let endpoint =
        PathBuf::from(std::env::var_os("TASKALISK_BROKER_SOCKET").expect("issue broker"));
    let issue = IssueRef::parse("flyingrobots/taskalisk#13").expect("approved issue");
    let outside = IssueRef::parse("other/private#1").expect("unapproved issue");
    if Path::new("rotate-token").exists() {
        assert_eq!(
            read_broker_issue(&endpoint, &issue)
                .expect_err("reject replacement token with altered inventory")
                .kind(),
            ErrorKind::PermissionDenied
        );
    }
    assert_eq!(
        read_broker_issue(&endpoint, &issue).expect("confined issue result")["title"],
        "Broker integration"
    );
    assert!(read_broker_issue(&endpoint, &outside).is_err());
    if Path::new("progress-enabled").exists() {
        assert_progress_cli_error(
            &run_progress_cli(&endpoint, &"0".repeat(40), Path::new(".")),
            "progress.refused",
        );
        assert_progress_receipt(
            &run_progress_cli(&endpoint, TASK_HEAD, Path::new(".")),
            true,
        );
    } else {
        assert!(post_broker_progress(&endpoint, TASK_HEAD).is_err());
    }
    if Path::new("legacy-github").exists() {
        verify_confined_github_route();
    } else {
        assert!(std::env::var_os("GH_TOKEN").is_none());
        assert!(std::env::var_os("HTTPS_PROXY").is_none());
    }
    assert!(std::env::var_os("GITHUB_TOKEN").is_none());
    assert!(UnixStream::connect("host-other.sock").is_err());
    fs::write("confined-read", "done").expect("completion inside the worktree");
}

fn verify_confined_github_route() {
    assert_eq!(
        std::env::var("GH_TOKEN").as_deref(),
        Ok("ghs_fixture_writer")
    );
    assert_eq!(
        std::env::var("GIT_CONFIG_KEY_0").as_deref(),
        Ok("http.https://github.com/.extraHeader")
    );
    assert_eq!(
        std::env::var("GIT_CONFIG_VALUE_0").unwrap(),
        format!(
            "Authorization: Basic {}",
            STANDARD.encode("x-access-token:ghs_fixture_writer")
        )
    );
    let proxy = reqwest::Url::parse(&std::env::var("HTTPS_PROXY").expect("GitHub proxy"))
        .expect("loopback proxy URL");
    assert_eq!(proxy.host_str(), Some("127.0.0.1"));
    let mut stream = TcpStream::connect(("127.0.0.1", proxy.port().expect("proxy port")))
        .expect("confined proxy");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let authorization = STANDARD.encode(format!(
        "{}:{}",
        proxy.username(),
        proxy.password().expect("proxy password"),
    ));
    write!(
        stream,
        "CONNECT example.invalid:443 HTTP/1.1\r\nHost: example.invalid:443\r\nProxy-Authorization: Basic {authorization}\r\n\r\n",
    )
    .unwrap();
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.1 403"), "{reply}");

    let other: u16 = fs::read_to_string("direct-port").unwrap().parse().unwrap();
    assert!(TcpStream::connect(("127.0.0.1", other)).is_err());
}

fn run_progress_cli(endpoint: &Path, commit: &str, cwd: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .current_dir(cwd)
        .args(["progress", commit])
        .env("TASKALISK_BROKER_SOCKET", endpoint)
        .output()
        .expect("start Taskalisk progress")
}

fn assert_progress_receipt(output: &Output, published: bool) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let end: serde_json::Value = serde_json::from_str(stdout.lines().last().expect("run end"))
        .expect("structured Parley run end");
    assert_eq!(end["status"], if published { 0 } else { 2 });
    let receipt = fs::read_to_string(end["receipt"].as_str().expect("receipt path"))
        .expect("progress receipt");
    let recorded = receipt
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("receipt record"))
        .find(|value| value["event"] == "receipt.step" && value["decision"] == "progress recorded");
    if published {
        assert_eq!(
            recorded.expect("confirmed progress step")["detail"]["commit"],
            TASK_HEAD
        );
    } else {
        assert!(recorded.is_none(), "failed progress cannot record success");
    }
}

#[test]
fn progress_distinguishes_missing_grant_from_an_unreachable_socket() {
    let worktree = tempfile::tempdir().expect("task directory");
    let no_grant = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .args(["progress", TASK_HEAD])
        .current_dir(worktree.path())
        .env_remove("TASKALISK_BROKER_SOCKET")
        .output()
        .expect("invoke progress without a grant");
    assert_progress_cli_error(&no_grant, "progress.no_grant");
    assert_progress_cli_error(
        &run_progress_cli(
            &worktree.path().join("absent.sock"),
            TASK_HEAD,
            worktree.path(),
        ),
        "progress.not_sent",
    );
}

/// `progress --help` emits one schema document for every pair its command
/// line advertises, each document pins that exact pair, and every line
/// validates under the pinned Parley checker (#294).
#[test]
fn progress_help_emits_and_validates_every_advertised_schema() {
    let worktree = tempfile::tempdir().expect("task directory");
    let output = Command::new(env!("CARGO_BIN_EXE_taskalisk"))
        .args(["progress", "--help"])
        .current_dir(worktree.path())
        .env_remove("TASKALISK_BROKER_SOCKET")
        .output()
        .expect("invoke progress help");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let lines: Vec<serde_json::Value> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("structured Parley line"))
        .collect();
    let command = lines
        .iter()
        .find(|line| line["event"] == "command")
        .expect("a command line");
    assert_eq!(command["name"], "progress", "{command}");
    let advertised: BTreeSet<(String, String)> = command["emits"]
        .as_array()
        .expect("emits")
        .iter()
        .map(schema_pair)
        .collect();
    for (id, version) in [
        ("parley.receipt.step", "1.0.0"),
        ("parley.error", "2.0.0"),
        ("parley.startup.failed", "1.0.0"),
    ] {
        assert!(
            advertised.contains(&(id.to_owned(), version.to_owned())),
            "{id} {version} is not advertised: {advertised:?}"
        );
    }
    let documents: Vec<&serde_json::Value> = lines
        .iter()
        .filter(|line| line["event"] == "schema")
        .collect();
    let described: BTreeSet<(String, String)> =
        documents.iter().map(|line| schema_pair(line)).collect();
    assert_eq!(
        described, advertised,
        "every advertised pair has a document"
    );
    assert_eq!(documents.len(), advertised.len(), "one document per pair");
    for line in documents {
        let document = &line["schema"];
        let pin = &document["properties"]["_schema"]["properties"];
        assert_eq!(pin["id"]["const"], line["id"], "{line}");
        assert_eq!(pin["version"]["const"], line["version"], "{line}");
        let id = line["id"].as_str().expect("id");
        let version = line["version"].as_str().expect("version");
        assert!(
            document["$id"]
                .as_str()
                .is_some_and(|uri| uri.ends_with(&format!("/{id}/{version}"))),
            "{line}"
        );
    }
    assert_parley_valid(&output.stdout);
}

/// The `(id, version)` a pair or a schema line names.
fn schema_pair(value: &serde_json::Value) -> (String, String) {
    let text = |key: &str| value[key].as_str().expect("a string").to_owned();
    (text("id"), text("version"))
}

/// Every line validates against the exact schema it names, by the pinned
/// Parley checker (`tests/validate_lines.py`).
fn assert_parley_valid(stdout: &[u8]) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut child = Command::new("python3")
        .current_dir(root.join("tests"))
        .arg("validate_lines.py")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 runs");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdout)
        .expect("the lines are written");
    let out = child.wait_with_output().expect("the validator ends");
    assert!(
        out.status.success(),
        "lines do not validate:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

fn assert_progress_cli_error(output: &Output, code: &str) {
    assert_eq!(output.status.code(), Some(2));
    assert_progress_receipt(output, false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.lines().any(|line| {
            let value: serde_json::Value = serde_json::from_str(line).expect("error record");
            value["event"] == "error" && value["code"] == code
        }),
        "{stderr}"
    );
}

fn exercise_broker(native: bool, credentials: CredentialFixture) {
    let host = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .expect("private host configuration");
    let worktree = tempfile::tempdir_in("/tmp").expect("task worktree");
    let key = host.path().join("fixture.pem");
    let output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&key)
        .expect("fixture key file");
    fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).expect("private RSA key");
    assert!(
        Command::new("/usr/bin/openssl")
            .args(["genrsa", "2048"])
            .stdout(output)
            .stderr(Stdio::null())
            .status()
            .expect("generate ephemeral RSA key")
            .success()
    );

    if matches!(
        credentials,
        CredentialFixture::Rotating | CredentialFixture::CancelRenewal
    ) {
        fs::write(host.path().join("rotate"), "").expect("use short-lived credential fixture");
    }
    if credentials == CredentialFixture::CancelRead {
        fs::write(host.path().join("slow-read"), "").expect("delay the issue lookup");
    }
    let http_client = executable(
        host.path(),
        "fixture-curl",
        r#"#!/bin/sh
root=${0%/*}
request=$(/bin/cat)
rules='[{"ruleset_id":7,"type":"required_signatures"},{"ruleset_id":7,"type":"pull_request","parameters":{"require_code_owner_review":true}}]'
case "$request" in
*'url = "https://api.github.com/installation/token"'*)
    case "$request" in *'Bearer ghs_fixture_writer"'*'request = "DELETE"'*) ;; *) exit 74 ;; esac
    : > "$root/revoked"
    if test -f "$root/fail-revocation"; then
        printf '%s\n503' '{}'
        exit
    fi
    printf '\n204'
    exit ;;
*'url = "https://api.github.com/app"'*)
    if test -f "$root/fail-app-identity"; then
        printf '%s\n503' '{}'
        exit
    fi
    printf '%s\n200' '{"id":123}'
    exit ;;
*'/rules/branches/main?'*)
    if test -f "$root/delay-progress-rules"; then
        if test -f "$root/first-progress-rules"; then
            /bin/sleep 5 &
            child=$!
            printf '%s\n' "$child" > "$root/progress-rules-child"
            wait "$child"
            : > "$root/progress-rules-finished"
        else
            : > "$root/first-progress-rules"
        fi
    fi
    printf '%s\n200' "$rules"
    exit ;;
*'/rulesets/7?'*)
    case "$request" in *'Bearer fixture_policy"'*) ;; *) exit 76 ;; esac
    printf '{"id":7,"target":"branch","enforcement":"active","bypass_actors":[],"rules":%s}\n200' "$rules"
    exit ;;
*'/pulls/161"'*)
    printf '%s\n200' '{"number":161,"state":"open","draft":true,"head":{"ref":"task/13-runner","sha":"abcdef0123456789abcdef0123456789abcdef01","repo":{"id":89,"full_name":"flyingrobots/taskalisk"}},"base":{"ref":"main","repo":{"id":89,"full_name":"flyingrobots/taskalisk"}}}'
    exit ;;
*'/issues/161/comments"'*)
    case "$request" in *'Bearer ghs_fixture_writer"'*) ;; *) exit 76 ;; esac
    printf '%s\n' "$request" >> "$root/progress"
    if test -f "$root/unconfirmed-progress"; then
        printf '%s\n502' '{"message":"temporary provider failure"}'
    else
        printf '%s\n201' '{"id":99,"body":"abcdef0123456789abcdef0123456789abcdef01"}'
    fi
    exit ;;
esac
printf '%s' "$request" > "$root/mint-request"
case "$request" in
*'\"contents\":\"write\"'*)
    : > "$root/writer-minted"
    expires=$(/bin/date -u -v+30M '+%Y-%m-%dT%H:%M:%SZ') || exit 71
    printf '{"token":"ghs_fixture_writer","expires_at":"%s","permissions":{"contents":"write","issues":"write","pull_requests":"write"}}\n201' "$expires"
    exit ;;
esac
token=ghs_fixture_credential
lifetime=+30M
if test -f "$root/rotate"; then
    if ! test -f "$root/issued-first"; then
        : > "$root/issued-first"
        token=ghs_first
        lifetime=+20S
    elif ! test -f "$root/issued-wider"; then
        /bin/sleep 4 &
        child=$!
        printf '%s\n' "$child" > "$root/active-child"
        wait "$child"
        : > "$root/issued-wider"
        token=ghs_wider
    else
        : > "$root/issued-renewed"
        token=ghs_renewed
    fi
fi
expires=$(/bin/date -u -v"$lifetime" '+%Y-%m-%dT%H:%M:%SZ') || exit 71
printf '{"token":"%s","expires_at":"%s","permissions":{"issues":"read"}}\n201' "$token" "$expires"
"#,
    );
    let reader = executable(
        host.path(),
        "fixture-gh",
        r#"#!/bin/sh
case "$6" in
installation/repositories'?per_page=100&page=1')
    if test "$GH_TOKEN" = ghs_wider || {
        test "$GH_TOKEN" = ghs_fixture_credential && test -f "${0%/*}/fail-reader-inventory"
    }; then
        printf '%s\n' '{"total_count":1,"repositories":[{"id":99,"full_name":"flyingrobots/taskalisk"}]}'
    else
        printf '%s\n' '{"total_count":1,"repositories":[{"id":89,"full_name":"flyingrobots/taskalisk"}]}'
    fi ;;
repos/flyingrobots/taskalisk/issues/13)
    root=${0%/*}
    if test -f "$root/slow-read"; then
        /bin/sleep 4 &
        child=$!
        printf '%s\n' "$child" > "$root/active-child"
        wait "$child"
    fi
    printf '%s\n' "$GH_TOKEN" >> "${0%/*}/issue-token"
    printf '%s\n' '{"number":13,"repository_url":"https://api.github.com/repos/flyingrobots/taskalisk","title":"Broker integration","state":"open"}' ;;
*) exit 73 ;;
esac
"#,
    );
    let issue = IssueRef::parse("flyingrobots/taskalisk#13").expect("approved issue");
    let outside = IssueRef::parse("other/private#1").expect("unapproved issue");
    let repositories = BTreeSet::from([Repo::of(&issue)]);
    let mappings = BTreeMap::from([(
        Repo::of(&issue),
        NonZeroU64::new(89).expect("repository id"),
    )]);
    let target = AgentTarget {
        issue: &issue,
        worktree: worktree.path(),
        repositories: &repositories,
    };
    let configured = configured_broker(host.path(), &key, &http_client, &reader, worktree.path());
    // The direct progress writer serves only an existing-authority scope; a
    // mediated scope publishes through the trusted publisher (#291).
    let direct_progress = matches!(
        credentials,
        CredentialFixture::Progress
            | CredentialFixture::ProgressInterrupted
            | CredentialFixture::ProgressUnconfirmed
    );
    let authority = configured.for_scope(
        &mappings,
        if direct_progress {
            GitHubScopeAuthority::Existing
        } else {
            GitHubScopeAuthority::Mediated
        },
    );
    let timeout = match credentials {
        CredentialFixture::Fixed
        | CredentialFixture::Legacy
        | CredentialFixture::Progress
        | CredentialFixture::ProgressInterrupted
        | CredentialFixture::ProgressUnconfirmed
        | CredentialFixture::MediatedProgress
        | CredentialFixture::PublishedProgress
        | CredentialFixture::Publication(_)
        | CredentialFixture::CancelRead => Duration::from_secs(30),
        CredentialFixture::Rotating | CredentialFixture::CancelRenewal => Duration::from_mins(90),
    };

    let other_scope = BTreeSet::from([Repo::of(&issue), Repo::of(&outside)]);
    let wider = AgentTarget {
        repositories: &other_scope,
        ..target
    };
    assert_eq!(
        authority
            .with_session(&wider, timeout, |_| panic!(
                "unapproved scope reached callback"
            ))
            .expect_err("reject unapproved repository")
            .kind(),
        ErrorKind::PermissionDenied
    );
    assert!(!host.path().join("mint-request").exists());

    if credentials == CredentialFixture::Legacy {
        let refused = authority.with_legacy_session(&target, timeout, "fixture_policy", |_| {
            panic!("mediated scope requested an agent credential");
        });
        assert_eq!(refused.unwrap_err().kind(), ErrorKind::PermissionDenied);
        assert!(!host.path().join("mint-request").exists());
        let authority = configured.for_scope(&mappings, GitHubScopeAuthority::Existing);

        assert!(
            authority
                .with_legacy_session(&wider, timeout, "fixture_policy", |_| {
                    panic!("wider scope reached callback")
                })
                .is_err()
        );
        assert!(!host.path().join("mint-request").exists());
        assert!(
            authority
                .with_legacy_session(&target, Duration::from_mins(90), "fixture_policy", |_| {
                    panic!("outlasting the installation credential reached callback")
                })
                .is_err()
        );
        assert!(!host.path().join("mint-request").exists());
        fs::write(host.path().join("fail-app-identity"), "").unwrap();
        assert!(
            authority
                .with_legacy_session(&target, timeout, "fixture_policy", |_| {
                    panic!("unverified app identity reached the callback");
                })
                .is_err()
        );
        assert!(host.path().join("revoked").is_file());
        fs::remove_file(host.path().join("revoked")).unwrap();
        fs::write(host.path().join("fail-revocation"), "").unwrap();
        let error = authority
            .with_legacy_session(&target, timeout, "fixture_policy", |_| {
                panic!("unverified app identity reached the callback");
            })
            .unwrap_err();
        let error = error.to_string();
        for expected in [
            "expected HTTP status",
            "Credential cleanup is unconfirmed",
            "GitHub did not confirm revocation of the agent credential",
        ] {
            assert!(error.contains(expected), "{error}");
        }
        assert!(host.path().join("revoked").is_file());
        fs::remove_file(host.path().join("fail-revocation")).unwrap();
        fs::remove_file(host.path().join("fail-app-identity")).unwrap();
        fs::remove_file(host.path().join("revoked")).unwrap();
        let refused = authority.with_legacy_session(&target, timeout, "ghs_fixture_writer", |_| {
            panic!("unverified branch policy reached the callback");
        });
        assert_eq!(refused.unwrap_err().kind(), ErrorKind::PermissionDenied);
        assert!(host.path().join("revoked").is_file());
        fs::remove_file(host.path().join("revoked")).unwrap();
        authority
            .with_legacy_session(&target, timeout, "fixture_policy", |access| {
                run_confined(access, &target, timeout, credentials, Some(access));
            })
            .expect("admitted dedicated legacy authority");
        assert!(host.path().join("revoked").is_file());

        fs::remove_file(host.path().join("revoked")).unwrap();
        fs::write(host.path().join("fail-revocation"), "").unwrap();
        let mut admitted = false;
        let error = authority
            .with_legacy_session(&target, timeout, "fixture_policy", |_| admitted = true)
            .unwrap_err();
        assert!(admitted);
        assert!(host.path().join("revoked").is_file());
        assert!(
            error
                .to_string()
                .contains("GitHub did not confirm revocation"),
            "{error}"
        );
        fs::write(host.path().join("fail-reader-inventory"), "").unwrap();
        let error = authority
            .with_legacy_session(&target, timeout, "fixture_policy", |_| {
                panic!("scope denial must prevent the callback");
            })
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("inventory differs")
                && error.contains("Credential cleanup is unconfirmed"),
            "{error}"
        );
        fs::remove_file(host.path().join("fail-reader-inventory")).unwrap();
        let error = authority
            .with_legacy_session::<()>(&target, timeout, "fixture_policy", |_| {
                panic!("synthetic callback panic");
            })
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("legacy agent session panicked")
                && error.contains("Credential cleanup is unconfirmed"),
            "{error}"
        );
        return;
    }

    if credentials == CredentialFixture::MediatedProgress {
        prove_mediated_progress_needs_publisher(&authority, &target, timeout, host.path());
        return;
    }

    if credentials == CredentialFixture::PublishedProgress {
        prove_published_progress(&authority, &target, timeout, host.path());
        return;
    }

    if let CredentialFixture::Publication(case) = credentials {
        check_publication_outcome(&authority, &target, timeout, case);
        return;
    }

    if direct_progress {
        prove_progress(
            &authority,
            &target,
            timeout,
            host.path(),
            native,
            credentials,
        );
        return;
    }

    let (endpoint, pending_read) = authority
        .with_session(&target, timeout, |broker| {
            broker.verify(&target).expect("ready scoped broker");
            let wrong = AgentTarget {
                issue: &IssueRef::parse("flyingrobots/taskalisk#14").expect("different issue"),
                ..target
            };
            assert!(broker.verify(&wrong).is_err());
            assert!(
                broker
                    .grant(&target, timeout + Duration::from_secs(1))
                    .is_err()
            );
            if native {
                run_confined(broker, &target, timeout, credentials, None);
                return (
                    broker
                        .grant(&target, Duration::from_secs(1))
                        .expect("read the existing lease after the test agent exits")
                        .socket,
                    None,
                );
            }
            let grant = broker.grant(&target, timeout).expect("admitted grant");
            if matches!(
                credentials,
                CredentialFixture::CancelRenewal | CredentialFixture::CancelRead
            ) {
                let socket = grant.socket.clone();
                let issue = issue.clone();
                let (send, read) = mpsc::channel();
                thread::spawn(move || {
                    let _ = send.send(read_broker_issue(&socket, &issue));
                });
                let deadline = Instant::now() + Duration::from_secs(3);
                let child = loop {
                    if let Ok(contents) = fs::read_to_string(host.path().join("active-child"))
                        && let Ok(pid) = contents.trim().parse::<u32>()
                    {
                        break pid;
                    }
                    assert!(Instant::now() < deadline, "broker subprocess never started");
                    thread::sleep(Duration::from_millis(10));
                };
                return (grant.socket, Some((read, child, Instant::now())));
            }
            if credentials == CredentialFixture::Rotating {
                assert_eq!(
                    read_broker_issue(&grant.socket, &issue)
                        .expect_err("reject replacement token with altered inventory")
                        .kind(),
                    ErrorKind::PermissionDenied
                );
                assert!(!host.path().join("issue-token").exists());
            }
            for _ in 0..2 {
                assert_eq!(
                    read_broker_issue(&grant.socket, &issue).expect("broker issue result")["title"],
                    "Broker integration"
                );
                assert_eq!(
                    read_broker_issue(&grant.socket, &outside)
                        .expect_err("outside grant")
                        .kind(),
                    ErrorKind::PermissionDenied
                );
            }
            assert_eq!(
                broker
                    .grant(&target, Duration::from_secs(1))
                    .expect("read the existing lease")
                    .credential_valid_until,
                grant.credential_valid_until,
                "credential renewal must not extend the session"
            );
            (grant.socket, None)
        })
        .expect("broker session");
    assert!(!endpoint.exists(), "closed session owns no socket");
    if let Some((read, child, shutdown)) = pending_read {
        let deadline = shutdown + Duration::from_millis(1500);
        let child = child.to_string();
        loop {
            let stopped = provider_descendant_stopped(&child, deadline);
            assert!(
                Instant::now() < deadline,
                "provider descendant did not stop before the shutdown deadline"
            );
            if stopped {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            read.recv_timeout(remaining)
                .expect("broker client stopped before the shutdown deadline")
                .is_err()
        );
        assert!(
            Instant::now() < deadline,
            "broker shutdown exceeded its deadline"
        );
        assert!(!host.path().join("issue-token").exists());
        assert!(
            !host.path().join("issued-wider").exists(),
            "credential provider completed after the session ended"
        );
    }
    if credentials == CredentialFixture::Rotating {
        let tokens = fs::read_to_string(host.path().join("issue-token")).expect("lookup tokens");
        assert!(host.path().join("issued-first").exists());
        assert!(host.path().join("issued-wider").exists());
        assert!(host.path().join("issued-renewed").exists());
        assert_eq!(tokens.lines().count(), if native { 1 } else { 2 });
        assert!(tokens.lines().all(|token| token == "ghs_renewed"));
    }
    let mint = fs::read_to_string(host.path().join("mint-request")).expect("signed request");
    let header = mint
        .lines()
        .find_map(|line| line.strip_prefix("header = \"Authorization: Bearer "))
        .expect("private assertion");
    assert_eq!(header.trim_end_matches('"').split('.').count(), 3);
}

/// The old behavior opened a session, minted an installation writer and let
/// the agent's progress post reach the provider. The refusal must come before
/// any of that: no callback, no credential and no provider write.
fn prove_mediated_progress_needs_publisher(
    authority: &HostGitHubIssueBroker<'_>,
    target: &AgentTarget<'_>,
    timeout: Duration,
    host: &Path,
) {
    let approval = GitHubProgressApproval {
        number: NonZeroU32::new(161).expect("approved PR number"),
        branch: "task/13-runner",
        policy_token: "fixture_policy",
    };
    let mut reached = false;
    let session = authority.with_progress_session(target, timeout, &approval, |broker| {
        reached = true;
        let grant = broker.grant(target, timeout).expect("progress grant");
        post_broker_progress(&grant.socket, TASK_HEAD)
    });
    assert!(
        !host.join("progress").exists(),
        "a mediated session without publisher admission wrote progress to the provider"
    );
    assert!(
        !reached,
        "a mediated session without publisher admission reached the agent"
    );
    assert_eq!(
        session
            .expect_err("mediated progress requires publisher admission")
            .kind(),
        ErrorKind::PermissionDenied
    );
    assert!(
        !host.join("mint-request").exists(),
        "a refused mediated session minted a credential"
    );
    assert!(!host.join("writer-minted").exists());
}

const APPROVED_BODY: &str = "## Outcome\n\nMediated progress goes through the publisher.\n";

/// The approved issue, open, with the approved body.
struct ApprovedIssue(IssueRef);

impl EligibilitySource for ApprovedIssue {
    fn issue(&self, _issue: &IssueRef, _deadline: Instant) -> Option<IssueReading> {
        Some(IssueReading {
            address: self.0.clone(),
            state: IssueState::Open,
            body: APPROVED_BODY.to_owned(),
        })
    }

    fn draft(&self, _draft: &ExpectedDraft, _deadline: Instant) -> Option<DraftReading> {
        None
    }
}

/// The claim authority confirms the acquisition at every check.
struct CurrentAcquisition;

impl Acquisition for CurrentAcquisition {
    fn confirm(&mut self, _deadline: Instant) -> Ownership {
        Ownership::Current
    }
}

/// Record every write. Apply it unless the test supplies a different outcome.
#[derive(Default)]
struct RecordingForge {
    sent: Mutex<Vec<Publication>>,
    responses: Mutex<std::collections::VecDeque<Sent>>,
}

impl RecordingForge {
    fn scripted(response: Sent) -> Self {
        Self {
            responses: Mutex::new([response].into()),
            ..Self::default()
        }
    }

    fn sent(&self) -> Vec<Publication> {
        self.sent.lock().expect("sent writes").clone()
    }
}

impl Forge for RecordingForge {
    fn send(&self, publication: &Publication) -> Sent {
        self.sent
            .lock()
            .expect("sent writes")
            .push(publication.clone());
        self.responses
            .lock()
            .expect("provider responses")
            .pop_front()
            .unwrap_or_else(|| Sent::Applied {
                provider_operation: Some("99".to_owned()),
            })
    }

    fn reconcile(&self, _effect: &EffectRecord) -> Lookup {
        Lookup::Unknown
    }
}

fn assert_unconfirmed_frame(socket: &Path) {
    let mut stream = UnixStream::connect(socket).expect("local progress socket");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("bounded progress read");
    writeln!(stream, "{}", serde_json::json!({"commit": TASK_HEAD})).expect("progress request");
    let mut wire = String::new();
    stream
        .take(1024)
        .read_to_string(&mut wire)
        .expect("progress reply");
    assert!(wire.len() < 1024, "oversized progress reply");
    let frame = wire.strip_suffix('\n').expect("terminated progress frame");
    assert!(!frame.contains('\n'), "expected exactly one frame");
    // #506 requires the broker status even when the client maps other replies to Unconfirmed.
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(frame).expect("JSON progress reply"),
        serde_json::json!({"status": "unconfirmed"})
    );
}

fn check_publication_outcome(
    authority: &HostGitHubIssueBroker<'_>,
    target: &AgentTarget<'_>,
    timeout: Duration,
    case: ProgressCase,
) {
    let ledger = tempfile::tempdir().expect("publisher ledger");
    let forge = match case {
        ProgressCase::Unknown | ProgressCase::UnknownFrame => {
            RecordingForge::scripted(Sent::Unconfirmed {
                provider_operation: None,
            })
        }
        ProgressCase::NotApplied => RecordingForge::scripted(Sent::NotApplied),
        ProgressCase::Stopped => RecordingForge::default(),
    };
    let publisher = Publisher::open(ledger.path(), forge).expect("publisher");
    let request = ProtectedRequest {
        task: target.issue.clone(),
        acquisition: AcquisitionId::from_backend_handle(b"publication").expect("acquisition"),
    };
    publisher
        .transfer(target.issue, None, request.acquisition.clone())
        .expect("holder");
    let source = ApprovedIssue(target.issue.clone());
    let mut owned = CurrentAcquisition;
    let watch = ClaimWatch::new(
        Expected::start(target.issue.clone(), approval_digest(APPROVED_BODY)),
        &source,
        &mut owned,
        Grant::new(
            Instant::now(),
            if case == ProgressCase::Stopped {
                Duration::ZERO
            } else {
                Duration::from_mins(1)
            },
        ),
        Policy::default(),
    );
    let progress = PublishedProgress {
        publisher: &publisher,
        request: &request,
        watch: &watch,
        pull_request: NonZeroU32::new(161).expect("approved PR number"),
    };
    let post = || {
        authority
            .with_published_progress_session(target, timeout, &progress, |broker| {
                let grant = broker.grant(target, timeout).expect("progress grant");
                post_broker_progress(&grant.socket, TASK_HEAD)
            })
            .expect("mediated session")
    };
    let state = || inspect(ledger.path(), target.issue).expect("ledger");
    let refused = Err(ProgressSubmissionError::Refused);
    match case {
        ProgressCase::UnknownFrame => {
            authority
                .with_published_progress_session(target, timeout, &progress, |broker| {
                    let grant = broker.grant(target, timeout).expect("progress grant");
                    assert_unconfirmed_frame(&grant.socket);
                })
                .expect("mediated session");
            assert_eq!(publisher.forge().sent().len(), 1);
        }
        ProgressCase::Unknown => {
            assert_eq!(post(), Err(ProgressSubmissionError::Unconfirmed));
            let pending = state().pending;
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].disposition, None);
            assert_eq!(post(), refused);
            assert_eq!(state().pending, pending);
            assert_eq!(state().settled, Vec::<EffectRecord>::new());
            assert_eq!(publisher.forge().sent().len(), 1);
        }
        ProgressCase::NotApplied => {
            assert_eq!(post(), refused);
            assert_eq!(state().pending, Vec::<EffectRecord>::new());
            let settled = state().settled;
            assert_eq!(settled.len(), 1);
            assert_eq!(settled[0].disposition, Some(Disposition::NotApplied));
            assert_eq!(publisher.forge().sent().len(), 1);
        }
        ProgressCase::Stopped => {
            assert_eq!(watch.check(), Err(StopReason::DeadlinePassed));
            assert_eq!(post(), refused);
            assert_eq!(publisher.forge().sent(), Vec::<Publication>::new());
            assert_eq!(state().pending, Vec::<EffectRecord>::new());
            assert_eq!(state().settled, Vec::<EffectRecord>::new());
        }
    }
}

/// A mediated progress post reaches the provider only through
/// `Publisher::publish`, so the publisher's admission decides it. The host
/// broker mints no write credential and posts nothing itself.
fn prove_published_progress(
    authority: &HostGitHubIssueBroker<'_>,
    target: &AgentTarget<'_>,
    timeout: Duration,
    host: &Path,
) {
    let ledger = tempfile::tempdir().expect("publisher ledger");
    let publisher =
        Publisher::open(ledger.path(), RecordingForge::default()).expect("open publisher");
    let acquisition = AcquisitionId::from_backend_handle(b"run-13").expect("acquisition");
    let request = ProtectedRequest {
        task: target.issue.clone(),
        acquisition: acquisition.clone(),
    };
    let source = ApprovedIssue(target.issue.clone());
    let mut owned = CurrentAcquisition;
    let watch = ClaimWatch::new(
        Expected::start(target.issue.clone(), approval_digest(APPROVED_BODY)),
        &source,
        &mut owned,
        Grant::new(Instant::now(), Duration::from_mins(1)),
        Policy::default(),
    );
    let pull_request = NonZeroU32::new(161).expect("approved PR number");
    let post = |progress: &PublishedProgress<'_, RecordingForge>| {
        authority.with_published_progress_session(target, timeout, progress, |broker| {
            let grant = broker.grant(target, timeout).expect("progress grant");
            post_broker_progress(&grant.socket, TASK_HEAD)
        })
    };

    let other_task = ProtectedRequest {
        task: IssueRef::parse("flyingrobots/taskalisk#14").expect("other task"),
        acquisition: acquisition.clone(),
    };
    let error = authority
        .with_published_progress_session(
            target,
            timeout,
            &PublishedProgress {
                publisher: &publisher,
                request: &other_task,
                watch: &watch,
                pull_request,
            },
            |_| panic!("another task's admission reached the agent"),
        )
        .expect_err("admission names another task");
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);

    let progress = PublishedProgress {
        publisher: &publisher,
        request: &request,
        watch: &watch,
        pull_request,
    };
    // The acquisition is not the publisher's holder yet: admission refuses.
    assert_eq!(
        post(&progress).expect("mediated session"),
        Err(ProgressSubmissionError::Refused)
    );
    assert!(publisher.forge().sent().is_empty(), "unadmitted write sent");

    publisher
        .transfer(target.issue, None, acquisition)
        .expect("the acquisition becomes the holder");
    assert_eq!(post(&progress).expect("mediated session"), Ok(()));
    let sent = publisher.forge().sent();
    assert_eq!(sent.len(), 1, "one admitted write");
    assert_eq!(sent[0].kind, PublicationKind::Comment);
    assert_eq!(sent[0].target, "flyingrobots/taskalisk#161");
    assert_eq!(sent[0].content, TASK_HEAD);
    let settled = inspect(ledger.path(), target.issue)
        .expect("ledger")
        .settled;
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].disposition, Some(Disposition::Applied));

    assert!(
        !host.join("progress").exists(),
        "the host broker posted progress itself"
    );
    assert!(
        !host.join("writer-minted").exists(),
        "the host broker minted a write credential"
    );
}

fn prove_progress(
    authority: &HostGitHubIssueBroker<'_>,
    target: &AgentTarget<'_>,
    timeout: Duration,
    host: &Path,
    native: bool,
    credentials: CredentialFixture,
) {
    let approval = GitHubProgressApproval {
        number: NonZeroU32::new(161).expect("approved PR number"),
        branch: "task/13-runner",
        policy_token: "fixture_policy",
    };
    if !native && credentials == CredentialFixture::Progress {
        let wrong_branch = GitHubProgressApproval {
            number: approval.number,
            branch: "task/13-moved",
            policy_token: approval.policy_token,
        };
        let error = authority
            .with_progress_session(target, timeout, &wrong_branch, |_| {
                panic!("unverified draft must never open an agent session")
            })
            .expect_err("approved branch no longer matches the draft");
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        assert!(!host.join("progress").exists());
    }

    let (endpoint, pending) = authority
        .with_progress_session(target, timeout, &approval, |broker| {
            let grant = broker
                .grant(target, timeout)
                .expect("approved progress session");
            let pending = if credentials == CredentialFixture::ProgressInterrupted {
                fs::write(host.join("delay-progress-rules"), "").expect("delay final policy check");
                let socket = grant.socket.clone();
                let (send, read) = mpsc::channel();
                thread::spawn(move || {
                    let _ = send.send(post_broker_progress(&socket, TASK_HEAD));
                });
                let deadline = Instant::now() + Duration::from_secs(3);
                while !host.join("progress-rules-child").exists() {
                    assert!(
                        Instant::now() < deadline,
                        "final policy check never started"
                    );
                    thread::sleep(Duration::from_millis(10));
                }
                Some((read, Instant::now()))
            } else {
                if native {
                    fs::write(target.worktree.join("progress-enabled"), "")
                        .expect("exercise native progress");
                    run_confined(broker, target, timeout, credentials, None);
                } else if credentials == CredentialFixture::ProgressUnconfirmed {
                    fs::write(host.join("unconfirmed-progress"), "")
                        .expect("interrupt the provider response");
                    assert_progress_cli_error(
                        &run_progress_cli(&grant.socket, TASK_HEAD, target.worktree),
                        "progress.unconfirmed",
                    );
                } else {
                    assert_progress_cli_error(
                        &run_progress_cli(&grant.socket, &"0".repeat(40), target.worktree),
                        "progress.refused",
                    );
                    assert_progress_receipt(
                        &run_progress_cli(&grant.socket, TASK_HEAD, target.worktree),
                        true,
                    );
                }
                None
            };
            (grant.socket, pending)
        })
        .expect("verified read and write credentials");
    assert!(
        !endpoint.exists(),
        "the progress socket died with its session"
    );
    if let Some((read, ended)) = pending {
        assert!(
            read.recv_timeout(Duration::from_secs(1))
                .expect("cancelled client replied")
                .is_err()
        );
        assert!(
            ended.elapsed() < Duration::from_secs(2),
            "slow policy check delayed shutdown"
        );
        assert!(!host.join("progress-rules-finished").exists());
        assert!(
            !host.join("progress").exists(),
            "cancelled session reached a POST"
        );
    } else {
        let progress =
            fs::read_to_string(host.join("progress")).expect("recorded provider progress");
        assert_eq!(progress.matches("data-binary").count(), 1);
        assert!(progress.contains(TASK_HEAD));
    }
}

#[test]
fn provider_inventory_timeout_reaps_the_lookup_process_group() {
    let host = tempfile::tempdir().expect("provider fixture directory");
    let gh = executable(
        host.path(),
        "fixture-gh",
        r#"#!/bin/sh
root=${0%/*}
/bin/sleep 8 &
child=$!
printf '%s\n' "$child" > "$root/child"
wait "$child"
: > "$root/completed"
"#,
    );
    let issue = IssueRef::parse("flyingrobots/taskalisk#13").expect("fixture issue");
    let error = ScopedGitHubIssueReader::new(
        &gh,
        "ghs_fixture",
        &BTreeSet::from([Repo::of(&issue)]),
        Instant::now() + Duration::from_secs(30),
    )
    .err()
    .expect("slow inventory must fail");
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    let pid = fs::read_to_string(host.path().join("child")).expect("provider child started");
    let deadline = Instant::now() + Duration::from_millis(1500);
    while !provider_descendant_stopped(pid.trim(), deadline) {
        assert!(Instant::now() < deadline, "provider child survived timeout");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!host.path().join("completed").exists());
}

fn provider_descendant_stopped(pid: &str, deadline: Instant) -> bool {
    let mut probe = Command::new("/bin/ps")
        .args(["-o", "stat=", "-p", pid])
        .stdout(Stdio::piped())
        .spawn()
        .expect("start the descendant observation");
    loop {
        if probe
            .try_wait()
            .expect("poll the descendant observation")
            .is_some()
        {
            let output = probe
                .wait_with_output()
                .expect("collect the descendant observation");
            return !output.status.success() || output.stdout.trim_ascii_start().starts_with(b"Z");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let _ = probe.kill();
            probe.wait().expect("reap the descendant observation");
            panic!("descendant observation exceeded the shutdown deadline");
        }
        thread::sleep(remaining.min(Duration::from_millis(10)));
    }
}

fn run_confined(
    broker: &dyn SeatbeltBroker,
    target: &AgentTarget<'_>,
    timeout: Duration,
    credentials: CredentialFixture,
    legacy: Option<&LegacyGitHubAccess<'_>>,
) {
    if credentials == CredentialFixture::Rotating {
        fs::write(target.worktree.join("rotate-token"), "").expect("mark rotating fixture");
    }
    // The fixture needs a local checkout layout but performs no Git mutation.
    fs::create_dir_all(target.worktree.join(".git/objects")).expect("local object directory");
    let other = std::os::unix::net::UnixListener::bind(target.worktree.join("host-other.sock"))
        .expect("independent host endpoint");
    assert!(UnixStream::connect(target.worktree.join("host-other.sock")).is_ok());
    drop(
        other
            .accept()
            .expect("host can reach the independent endpoint"),
    );
    let client = std::env::current_exe().expect("fixture executable");
    let mut tools = vec![client.clone()];
    if credentials == CredentialFixture::Progress {
        tools.push(PathBuf::from(env!("CARGO_BIN_EXE_taskalisk")));
    }
    let sandbox = SeatbeltSandbox::new(broker, tools).expect("native sandbox");
    let direct = if legacy.is_some() {
        fs::write(target.worktree.join("legacy-github"), "").expect("legacy fixture marker");
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        fs::write(target.worktree.join("direct-port"), port.to_string()).unwrap();
        Some(listener)
    } else {
        None
    };
    let sandbox = match legacy {
        Some(access) => sandbox.with_legacy_github_access(access),
        None => sandbox,
    };
    let runner = AgentRunner::new(OperatorSettings {
        agents: vec![AgentSettings {
            name: "fixture".into(),
            argv: vec![
                client.to_str().expect("UTF-8 fixture path").into(),
                "--ignored".into(),
                "--exact".into(),
                "confined_broker_client".into(),
            ],
            timeout,
        }],
        trust: Vec::new(),
        max_concurrent_agents: NonZeroUsize::MIN,
        seatbelt: None,
        github_broker: None,
        disk: None,
        ignored_repository_settings: false,
    });
    let result = runner
        .run(
            Some(&sandbox),
            &AgentRun {
                target: AgentTarget { ..*target },
                prompt: "Run the confined issue broker fixture.",
            },
        )
        .expect("native execution");
    drop(direct);
    assert!(
        matches!(result, AgentOutcome::Exited(status) if status.success()),
        "{result:?}"
    );
    assert_eq!(
        fs::read_to_string(target.worktree.join("confined-read"))
            .expect("confined child completion marker"),
        "done"
    );
}

fn configured_broker(
    directory: &Path,
    key: &Path,
    curl: &Path,
    gh: &Path,
    worktree: &Path,
) -> ConfiguredGitHubBroker {
    fs::write(
        directory.join("settings.toml"),
        format!(
            r#"
[github_broker]
client_id = "Iv1.fixture"
key = {}
installation = 42
curl = {}
gh = {}

[[agent]]
name = "fixture"
argv = ["fixture"]
"#,
            serde_json::json!(key),
            serde_json::json!(curl),
            serde_json::json!(gh),
        ),
    )
    .expect("write operator GitHub App settings");
    let settings = load_operator_settings(directory, worktree).expect("operator settings");
    let settings = settings.github_broker.expect("host broker settings");
    ConfiguredGitHubBroker::new(&settings, worktree).expect("configure host GitHub App broker")
}

fn executable(directory: &Path, name: &str, contents: &str) -> PathBuf {
    let path = directory.join(name);
    fs::write(&path, contents).expect("write executable fixture");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("fixture executable");
    path
}
