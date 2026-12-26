//! Capturing the observation bundle a live plan was made from, and planning
//! again from a bundle or an evaluation record with reads disabled
//! (flyingrobots/taskalisk#59).
//!
//! `plan --capture-bundle` writes two files into the run's own directory
//! beside its receipt, `.parley/receipts/<run>/`, where its sidecars go:
//!
//! - `bundle.json`, the `issue-dag-observations/1` bundle of every slot the
//!   gh adapter read ([`issue_dag_gh::GhForge::observations`]) under the
//!   run's parameters, written by [`issue_dag_bundle::dump`];
//! - `evaluation.json`, the run's `taskalisk-evaluation/1` record, made by
//!   [`issue_dag_bundle::evaluate`] from that bundle, so it retains it.
//!
//! Both hold issue bodies, so they are kept where the receipt is: under a
//! `.parley/.gitignore` of `*`, created new, and deleted with the receipt
//! by retention. Every declared secret's value is redacted from them first,
//! as from every line; one the redaction cannot reach refuses the capture.
//! The `git` adapter's branches are not observations of the profile, so no
//! bundle holds them (bundle rule OB12).
//!
//! `plan --from-bundle FILE` and `plan --from-record FILE` plan through a
//! [`RecordedForge`] alone: neither reads `gh` nor `git`. A bundle records
//! no title, URL or branch (OB12), so a replayed node shows
//! [`TITLE_NOT_RECORDED`], a null URL and no recoverable branch; the
//! decisions of the plan are the captured run's.

use std::fs;
use std::io::Read as _;
use std::path::Path;

use issue_dag_bundle::{
    ALIAS_BUNDLE_VERSION, ALIAS_RECORD_VERSION, AliasCapture, BundleError, Evaluator, Evaluators,
    Replay, alias_refusal, envelope_for_profile, evaluate, load_for_ranking,
    replay as replay_record,
};
use issue_dag_core::{
    AliasRefusal, Bundle, Missing, Observations, Observed, Outcome, Parameters, PlanningProfile,
    RecordedForge, VERIFIED_REPOSITORY_ALIASES_PROFILE, plan_with_profile,
};
use issue_dag_gh::Shown;
use serde_json::{Value, json};

use crate::cli::{self, TOOL, VERSION};
use crate::parley::Run;
use crate::render::AliasPreview;
use crate::sha256;
use crate::views::View;

/// The title a replayed issue shows: a bundle records none (OB12).
pub const TITLE_NOT_RECORDED: &str = "(title not recorded in the bundle)";

/// What a replay plans from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// An `issue-dag-observations/1` bundle (`--from-bundle`).
    Bundle,
    /// A `taskalisk-evaluation/1` record that retains its bundle
    /// (`--from-record`).
    Record,
}

impl Source {
    /// The flag that names it.
    #[must_use]
    pub const fn flag(self) -> &'static str {
        match self {
            Self::Bundle => "--from-bundle",
            Self::Record => "--from-record",
        }
    }

    /// The prefix of its error codes.
    const fn kind(self) -> &'static str {
        match self {
            Self::Bundle => "bundle",
            Self::Record => "evaluation",
        }
    }
}

/// This binary, as an evaluation record names it.
fn evaluator() -> Evaluator {
    Evaluator {
        name: TOOL.to_owned(),
        version: VERSION.to_owned(),
    }
}

fn evaluators(e: &Evaluators) -> Value {
    let one = |e: &Evaluator| json!({"name": e.name, "version": e.version});
    json!({"recorded": one(&e.recorded), "replaying": one(&e.replaying), "changed": e.changed()})
}

/// Writes the run's bundle and its retained evaluation record beside the
/// receipt, and records where in a receipt step. A capture that cannot be
/// made is a reported error: the run asked for it.
pub fn capture(
    run: &mut Run<'_>,
    parameters: &Parameters,
    observations: &Observations,
    profile: PlanningProfile,
) {
    let bundle = Bundle {
        parameters: parameters.clone(),
        observations: observations.clone(),
    };
    let mut envelope = envelope_for_profile(&bundle, profile);
    if let Ok(value) = &mut envelope {
        attach_published_scope(value);
    }
    capture_envelope(run, envelope);
    PUBLISHED_SCOPE.with(|slot| *slot.borrow_mut() = None);
}

/// Adds the live published-scope record to a bundle envelope, when this run
/// read one. Doctor hashes the same envelope, so the digest stays comparable.
pub fn attach_published_scope(envelope: &mut Value) {
    if let Some(published) = published_scope() {
        envelope["parameters"]["published_scope"] = published;
    }
}

thread_local! {
    static PUBLISHED_SCOPE: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

/// Records the published-scope receipt facts for the capture that follows.
pub fn remember_published_scope(value: Value) {
    PUBLISHED_SCOPE.with(|slot| *slot.borrow_mut() = Some(value));
}

fn published_scope() -> Option<Value> {
    PUBLISHED_SCOPE.with(|slot| slot.borrow().clone())
}

pub fn capture_envelope(run: &mut Run<'_>, envelope: Result<Value, BundleError>) {
    let failed = |run: &mut Run<'_>, why: &str| {
        run.error(
            "bundle.capture_failed",
            &cli::one_sentence(&format!("the observation bundle was not captured: {why}")),
            Some("make .parley/receipts writable, or rerun without --capture-bundle"),
            Some(false),
            Some(json!({"phase": "capture", "error": why})),
        );
    };
    let mut value = match envelope {
        Ok(value) => value,
        Err(error) => return failed(run, &error.to_string()),
    };
    let redacted = run.redact(&mut value);
    let text = value.to_string();
    let record = match evaluate(&text, &evaluator()) {
        Ok(record) => record,
        Err(e) => return failed(run, &e.to_string()),
    };
    let record_text = record.to_json();
    let stored = run.store("bundle.json", &text).and_then(|bundle| {
        run.store("evaluation.json", &record_text)
            .map(|record| (bundle, record))
    });
    let (bundle_path, record_path) = match stored {
        Ok(paths) => paths,
        Err(e) => return failed(run, &e.to_string()),
    };
    let file = |path: String, text: &str| json!({"path": path, "sha256": sha256::hex(text.as_bytes()), "bytes": text.len()});
    run.step(
        "captured the observation bundle and its evaluation record",
        "--capture-bundle: the bundle holds every slot the run read, issue bodies included, so plan --from-bundle or --from-record plans it again with reads disabled; both files are kept beside the receipt (paths relative to .parley/receipts/), where .parley/.gitignore keeps them out of git and retention deletes them with it; a declared secret's value is redacted first, at the pointers listed",
        Some(json!({
            "bundle": file(bundle_path, &text),
            "evaluation": file(record_path, &record_text),
            "outcome": record.result()["outcome"],
            "redacted": redacted,
        })),
    );
}

/// The largest bundle or record a replay reads, in bytes: 64 MiB. The
/// bundle of a thousand-issue backlog is a few megabytes; a larger file is
/// refused rather than read whole into memory.
pub const READ_LIMIT: u64 = 64 * 1024 * 1024;

/// The text of `path`, refused when it holds more than [`READ_LIMIT`]
/// bytes: by its size first, so a large file is not read, and by the bytes
/// read, so one that grows, or a pipe, is not read past the limit.
pub fn read_limited(path: &Path) -> std::io::Result<String> {
    let too_large = || {
        std::io::Error::new(
            std::io::ErrorKind::FileTooLarge,
            format!("the file is larger than the limit of {READ_LIMIT} bytes"),
        )
    };
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > READ_LIMIT {
        return Err(too_large());
    }
    let mut text = String::new();
    file.take(READ_LIMIT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > READ_LIMIT {
        return Err(too_large());
    }
    Ok(text)
}

/// Plans from the bundle or record at `path`, with reads disabled, and
/// writes the view `emit` asks for after the result lines.
pub fn replay(run: &mut Run<'_>, source: Source, path: &Path, emit: Option<View>) {
    let Some(text) = read(run, source.flag(), source.kind(), path) else {
        return;
    };
    let bundle_text = match source {
        Source::Bundle => text,
        Source::Record => match retained(run, &text) {
            Some(bundle) => bundle,
            None => return,
        },
    };
    if serde_json::from_str::<Value>(&bundle_text)
        .is_ok_and(|value| value["bundle"] == ALIAS_BUNDLE_VERSION)
    {
        replay_aliases(run, source, &bundle_text, emit);
        return;
    }
    let Some((bundle, profile)) = load_profiled_bundle(run, &bundle_text) else {
        return;
    };
    let Some(outcome) = plan_bundle(run, source.flag(), &bundle, profile) else {
        return;
    };
    conclude(
        run,
        &bundle.parameters,
        &bundle.observations,
        &outcome,
        emit,
        profile,
        None,
    );
}

fn replay_aliases(run: &mut Run<'_>, source: Source, text: &str, emit: Option<View>) {
    let capture = match AliasCapture::read(text) {
        Ok(capture) => capture,
        Err(error) => return invalid_bundle(run, &error),
    };
    let plan = match capture.plan() {
        Ok(plan) => plan,
        Err(AliasRefusal::Missing(missing)) => return missing_observation(run, &missing),
        Err(refusal) => {
            run.error(
                "repository_alias.refused",
                "the retained evidence did not verify the recorded repository interpretation",
                Some("capture fresh scoped repository identity observations and review the alias approvals"),
                Some(false),
                Some(alias_refusal(&refusal)),
            );
            return;
        }
    };
    let mut parameters = capture.bundle.parameters;
    parameters.home = plan.canonical_home;
    let preview = AliasPreview {
        ranked: plan.ranking.zip(plan.batch).map(Box::new),
        input_flag: source.flag(),
    };
    run.step(
        "planned from the retained repository alias observations",
        "the plan uses the recorded identity and ordering evidence with live reads disabled",
        Some(json!({"source": source.flag(), "profile": plan.profile, "home": parameters.home.to_string()})),
    );
    conclude(
        run,
        &parameters,
        &capture.bundle.observations,
        &plan.outcome,
        emit,
        PlanningProfile::V4,
        Some(preview),
    );
}

/// The text of the file `flag` names, supplied as the run's declared input;
/// `None` after reporting `<kind>.unreadable`.
pub fn read(run: &mut Run<'_>, flag: &str, kind: &str, path: &Path) -> Option<String> {
    read_input(run, flag, kind, path, None)
}

pub fn read_input(
    run: &mut Run<'_>,
    flag: &str,
    kind: &str,
    path: &Path,
    input_index: Option<usize>,
) -> Option<String> {
    match read_limited(path) {
        Ok(text) => {
            if let Some(index) = input_index {
                run.input_at(index, &text);
            } else {
                run.input(&text);
            }
            Some(text)
        }
        Err(e) => {
            let problem = format!("{flag} {}: {e}", path.display());
            run.error(
                &format!("{kind}.unreadable"),
                &cli::one_sentence(&cli::home_as_tilde(&problem)),
                Some("name a readable file of at most 64 MiB"),
                Some(false),
                Some(json!({
                    "source": flag,
                    "error": cli::home_as_tilde(&e.to_string()),
                    "limit": READ_LIMIT,
                    "phase": "replay",
                })),
            );
            None
        }
    }
}

/// The bundle in `text` and the outcome of planning it through a recorded
/// forge alone, with a receipt step naming `flag`; `None` after reporting
/// why the text is not a usable bundle (`bundle.invalid`,
/// `bundle.incomplete`).
pub fn planned(
    run: &mut Run<'_>,
    flag: &str,
    text: &str,
) -> Option<(Bundle, Outcome, PlanningProfile)> {
    let (bundle, profile) = load_profiled_bundle(run, text)?;
    let outcome = plan_bundle(run, flag, &bundle, profile)?;
    Some((bundle, outcome, profile))
}

fn plan_bundle(
    run: &mut Run<'_>,
    flag: &str,
    bundle: &Bundle,
    profile: PlanningProfile,
) -> Option<Outcome> {
    let outcome = match plan_with_profile(
        &bundle.parameters,
        &RecordedForge::new(&bundle.observations),
        profile,
    ) {
        Ok(outcome) => outcome,
        Err(missing) => {
            missing_observation(run, &missing);
            return None;
        }
    };
    run.step(
        "planned from the recorded observations with reads disabled",
        "the run reads only the bundle, through a recorded forge: no gh or git call is made, and a slot the bundle does not hold is missing, never empty",
        Some(json!({"source": flag, "home": bundle.parameters.home.to_string()})),
    );
    Some(outcome)
}

/// A required observation was never retained (bundle rule OB5).
pub fn missing_observation(run: &mut Run<'_>, missing: &Missing) {
    run.error(
        "bundle.incomplete",
        &cli::one_sentence(&format!(
            "the bundle is incomplete evidence: {missing}; a slot that was not recorded is never read as empty or unavailable (OB5)"
        )),
        Some("capture the bundle again; a recorder that leaves out a slot the run reads is a defect"),
        Some(false),
        Some(json!({"missing": missing.path, "what": missing.what, "phase": "replay"})),
    );
}

/// Loads the retained input, reporting an invalid bundle consistently for each reader.
pub fn load_bundle(run: &mut Run<'_>, text: &str) -> Option<Bundle> {
    load_profiled_bundle(run, text).map(|(bundle, _)| bundle)
}

fn load_profiled_bundle(run: &mut Run<'_>, text: &str) -> Option<(Bundle, PlanningProfile)> {
    match load_for_ranking(text) {
        Ok(bundle) => Some(bundle),
        Err(e) => {
            invalid_bundle(run, &e);
            None
        }
    }
}

fn invalid_bundle(run: &mut Run<'_>, error: &BundleError) {
    run.error(
        "bundle.invalid",
        &cli::one_sentence(&format!("not a supported observation bundle: {error}")),
        Some("give a valid observation bundle for a supported planning profile"),
        Some(false),
        Some(json!({"at": error.at, "problem": error.problem, "phase": "replay"})),
    );
}

/// The error of an incomplete run whose bundle records no cause (OB4).
pub fn unavailable(run: &mut Run<'_>, unavailable: &str) {
    run.error(
        "observation.unavailable",
        &cli::one_sentence(&format!(
            "the bundle records an observation the run needs as unavailable: {unavailable}"
        )),
        Some(
            "capture a new bundle once the read succeeds; nothing was planned from a partial read",
        ),
        Some(false),
        Some(json!({"unavailable": unavailable, "source": "bundle", "phase": "replay"})),
    );
}

// Diagnose an unsupported version by its family. Admission still uses the
// exact versions supported by the bundle and record readers.
fn same_version_family(value: &Value, supported: &str) -> bool {
    value
        .as_str()
        .and_then(|name| name.rsplit_once('/'))
        .zip(supported.rsplit_once('/'))
        .is_some_and(|((given, _), (expected, _))| given == expected)
}

/// The bundle a record retains, once [`replay_record`] has planned it
/// again and found the recorded result; `None` after reporting why not.
fn retained(run: &mut Run<'_>, text: &str) -> Option<String> {
    let record = serde_json::from_str::<Value>(text).ok();
    let alias_record = record.as_ref().is_some_and(|record| {
        same_version_family(&record["record"], ALIAS_RECORD_VERSION)
            || same_version_family(
                &record["observations"]["value"]["bundle"],
                ALIAS_BUNDLE_VERSION,
            )
            || same_version_family(&record["profile"], VERIFIED_REPOSITORY_ALIASES_PROFILE)
    });
    let remedy = if alias_record {
        "use a Taskalisk evaluator that supports the recorded alias format and supply the complete retained alias evidence"
    } else {
        "capture the plan again with --capture-bundle"
    };
    match replay_record(text, &evaluator()) {
        Err(e) => {
            run.error(
                "evaluation.invalid",
                &cli::one_sentence(&format!("not a supported Taskalisk evaluation record: {e}")),
                Some(if alias_record {
                    remedy
                } else {
                    "give the evaluation.json that plan --capture-bundle wrote"
                }),
                Some(false),
                Some(json!({"at": e.at, "problem": e.problem, "phase": "replay"})),
            );
            None
        }
        Ok(Replay::Unavailable(why)) => {
            run.error(
                "evaluation.unavailable",
                &cli::one_sentence(&format!("the record cannot be replayed: {why}")),
                Some(remedy),
                Some(false),
                Some(json!({"unavailable": why, "phase": "replay"})),
            );
            None
        }
        Ok(Replay::Differs {
            recorded,
            recomputed,
            evaluators: e,
        }) => {
            run.error(
                "evaluation.differs",
                "the plan made again from the record's bundle differs from the result it records",
                Some(if e.changed() {
                    "the evaluator changed since the record was made; compare the two results"
                } else if alias_record {
                    "the recorded result no longer matches; regenerate the evaluation from verified alias evidence"
                } else {
                    "the record or its bundle was changed after it was written; capture the plan again"
                }),
                Some(false),
                Some(json!({
                    "recorded_sha256": sha256::hex(recorded.as_bytes()),
                    "recomputed_sha256": sha256::hex(recomputed.as_bytes()),
                    "evaluators": evaluators(&e),
                    "phase": "replay",
                })),
            );
            None
        }
        Ok(Replay::Reproduced {
            result,
            evaluators: e,
        }) => {
            run.step(
                "replayed the evaluation record: the plan made again equals the recorded result",
                "issue-dag-bundle's replay plans the retained bundle offline and compares the result byte for byte (decision D14)",
                Some(json!({
                    "replay": "reproduced",
                    "result_sha256": sha256::hex(result.as_bytes()),
                    "evaluators": evaluators(&e),
                })),
            );
            Some(record?["observations"]["value"].to_string())
        }
    }
}

/// The lines of a replayed outcome. An unavailable slot makes the run
/// incomplete (OB4), with the reason the bundle records.
fn conclude(
    run: &mut Run<'_>,
    parameters: &Parameters,
    observations: &Observations,
    outcome: &Outcome,
    emit: Option<View>,
    profile: PlanningProfile,
    alias_preview: Option<AliasPreview>,
) {
    match outcome {
        Outcome::Rejected(rejection) => cli::reject(run, rejection),
        Outcome::Incomplete {
            unavailable,
            cause: Some(cause),
        } => cli::not_found(run, unavailable, cause, "bundle"),
        Outcome::Incomplete {
            unavailable: why,
            cause: None,
        } => unavailable(run, why),
        Outcome::Invalid { .. } | Outcome::Planned { .. } => {
            let display =
                recorded_display(parameters, observations, outcome, profile, alias_preview);
            cli::results(
                run,
                parameters,
                outcome,
                &display,
                emit,
                cli::Artifacts::Write,
            );
        }
    }
}

/// Assemble the same titles and findings for all consumers of a recorded plan.
pub fn recorded_display(
    parameters: &Parameters,
    observations: &Observations,
    outcome: &Outcome,
    profile: PlanningProfile,
    alias_preview: Option<AliasPreview>,
) -> crate::render::Display {
    let titles = observations
        .issues
        .iter()
        .filter(|(_, slot)| matches!(slot, Observed::Value(_)))
        .map(|(r, _)| (r.clone(), TITLE_NOT_RECORDED.to_owned()))
        .collect();
    let shown = Shown {
        titles,
        ..Shown::default()
    };
    let mut display = cli::display(shown, observations, parameters, &[]);
    display.profile = profile;
    display.alias_preview = alias_preview;
    display.body_findings =
        crate::task_body::for_plan(observations, outcome, None, profile.latest_format());
    display
}
