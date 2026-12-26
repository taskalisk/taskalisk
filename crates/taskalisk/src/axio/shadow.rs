//! Shadow observation service. It builds typed bundles, asks the injected
//! evaluator, and asks the injected store to publish. It performs no I/O and
//! does not encode JSON.

use std::collections::BTreeSet;

use issue_dag_core::{Identity, IssueRef, Repo};
use issue_dag_gh::{CheckKind, CheckState, PullRequestGate};

use crate::axio_domain::{
    CollectionState, Evaluation, MergeBundle, MergeReceipt, ObligationSpec, Observation,
    ShadowAudit, ShadowPolicy, Subject,
};

const SHADOW_POLICY_ID: &str = "taskalisk.admit.shadow/1";
const AXIO_INPUT_SCHEMA: &str = "axio.merge.input/1";
const AXIO_EVAL_SEMANTICS: &str = "axio.merge.eval/1";
const SHADOW_AUDIT_SCHEMA: &str = "taskalisk.axio_shadow_audit/1";
use super::ports::{ArtifactName, AxioArtifactStore, AxioEvaluator};
use crate::gate::{self, Chosen};

/// Immutable review evidence captured by legacy admission.
pub struct ReviewEvidence {
    /// Legacy review status word.
    pub status: &'static str,
    /// Chosen trusted receipt, when one was selected.
    pub receipt: Option<Chosen>,
}

/// Immutable inputs consumed by legacy `taskalisk admit`.
pub struct ShadowInput<'a> {
    /// Pull request reference.
    pub reference: &'a IssueRef,
    /// Head the caller required.
    pub expected_head: &'a str,
    /// Head re-read after the other observations.
    pub head_now: &'a str,
    /// Gate observation.
    pub observed: &'a PullRequestGate,
    /// Checks excluded from gating, such as the admission check itself.
    pub ignored_checks: &'a BTreeSet<String>,
    /// Whole-review evidence.
    pub review: &'a ReviewEvidence,
    /// Required-reviewer evidence.
    pub roster: &'a [(String, ReviewEvidence)],
    /// Extra trusted logins.
    pub trust: &'a [String],
    /// Legacy admission result.
    pub legacy_eligible: bool,
    /// Legacy refusal reasons.
    pub legacy_refusals: &'a [String],
}

/// Export observations and run a non-blocking shadow evaluation.
///
/// Failures stay inside the shadow path and never change admission.
pub fn run(store: &dyn AxioArtifactStore, evaluator: &dyn AxioEvaluator, input: &ShadowInput<'_>) {
    let bundle = build_bundle(input);
    let repo = Repo::of(input.reference);
    let name = ArtifactName {
        owner: repo.owner().to_owned(),
        name: repo.name().to_owned(),
        pull_request: u64::from(input.reference.number()),
        head: input.expected_head.to_owned(),
    };
    let Ok(published) = store.publish_bundle(&name, &bundle) else {
        return;
    };
    let evaluation = evaluator.evaluate(&bundle);
    let audit = build_audit(input, &bundle, &published.filename, evaluation);
    let _ = store.publish_audit(&published, &audit);
}

fn build_bundle(input: &ShadowInput<'_>) -> MergeBundle {
    let observed = input.observed;
    let repo = Repo::of(input.reference).to_string();
    let pr_number = i32::try_from(input.reference.number()).unwrap_or(i32::MAX);
    let base = observed
        .base_sha
        .clone()
        .unwrap_or_else(|| "unknown".to_owned());
    let integration = observed
        .integration_sha
        .clone()
        .unwrap_or_else(|| "unknown".to_owned());
    // Axio echoes only the subject ID in its receipt. A retarget or base
    // update must invalidate a receipt even when the candidate is unchanged.
    let subject_id = format!(
        "taskalisk:{repo}#{pr_number}@{}:{integration}:{base}:{}",
        observed.head, observed.base
    );
    let coords_complete = observed.base_sha.is_some() && observed.integration_sha.is_some();
    let base_complete =
        coords_complete && observed.head == input.expected_head && observed.head == input.head_now;
    let subject = Subject {
        id: subject_id,
        repository: repo,
        pull_request: pr_number,
        target: observed.base.clone(),
        base,
        head: observed.head.clone(),
        integration,
    };

    let mut trusted_ci = BTreeSet::new();
    let mut trusted_review = BTreeSet::new();
    let mut roster = Vec::new();
    let mut observations = Vec::new();
    let ci_complete = push_check_observations(
        observed,
        input.ignored_checks,
        &subject,
        base_complete,
        &mut trusted_ci,
        &mut observations,
    );
    let review_complete = push_review_observations(
        input,
        &subject,
        base_complete,
        &mut trusted_review,
        &mut roster,
        &mut observations,
    );
    observations.push(thread_observation(observed, &subject, base_complete));

    let mut required = vec![
        "ci".to_owned(),
        "review".to_owned(),
        "conversations_resolved".to_owned(),
    ];
    required.extend(roster.iter().map(|spec| spec.id.clone()));
    MergeBundle {
        schema: AXIO_INPUT_SCHEMA.to_owned(),
        subject,
        policy: ShadowPolicy {
            id: SHADOW_POLICY_ID.to_owned(),
            semantics: AXIO_EVAL_SEMANTICS.to_owned(),
            required,
            trusted_ci: trusted_ci.into_iter().collect(),
            trusted_review: trusted_review.into_iter().collect(),
            roster,
        },
        observations,
        collection_complete: base_complete && ci_complete && review_complete,
    }
}

fn push_check_observations(
    observed: &PullRequestGate,
    ignored_checks: &BTreeSet<String>,
    subject: &Subject,
    base_complete: bool,
    trusted_ci: &mut BTreeSet<String>,
    observations: &mut Vec<Observation>,
) -> bool {
    let filtered_checks: Vec<_> = observed
        .checks
        .iter()
        .filter(|check| !ignored_checks.contains(&check.name))
        .cloned()
        .collect();
    let required: Vec<&(String, Option<u64>)> = observed
        .required
        .iter()
        .filter(|(name, _)| !ignored_checks.contains(name))
        .collect();
    let mut runs = gate::latest(&filtered_checks);
    runs.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.app.cmp(&right.app))
    });
    let missing_required = required.iter().any(|(name, app)| {
        !runs
            .iter()
            .any(|check| check.name == *name && (app.is_none() || *app == check.app))
    });
    let mut gating_states = Vec::new();
    for check in &runs {
        let is_gating = if required.is_empty() {
            check.kind == CheckKind::CheckRun
        } else {
            required
                .iter()
                .any(|(name, app)| *name == check.name && (app.is_none() || *app == check.app))
        };
        let raw_producer = match (check.kind, check.app) {
            (CheckKind::CheckRun, Some(app_id)) => format!("app:{app_id}"),
            (CheckKind::CheckRun, None) => "check_run".to_owned(),
            (CheckKind::Status, _) => "status".to_owned(),
        };
        let producer = if observed.cross_repository {
            format!("untrusted-cross-repo:{raw_producer}")
        } else {
            if is_gating {
                trusted_ci.insert(raw_producer.clone());
            }
            raw_producer
        };
        if is_gating {
            gating_states.push(check.state);
        }
        let app_segment = check
            .app
            .map_or_else(|| "none".to_owned(), |id| id.to_string());
        observations.push(observation(
            subject,
            format!(
                "taskalisk:check:{}:{}:{}:attempt:1",
                check_kind_word(check.kind),
                check.name,
                app_segment,
            ),
            "ci:informational".to_owned(),
            producer,
            check.head_or(&subject.head),
            base_complete,
            check_outcome(check.state).to_owned(),
        ));
    }
    if missing_required {
        gating_states.push(CheckState::Pending);
    }
    let outcome = match gating_states.into_iter().max() {
        Some(CheckState::Failed) => "failure",
        Some(CheckState::Pending) | None => "pending",
        Some(CheckState::Passed) => "success",
    };
    let ci_complete = base_complete && !missing_required;
    let producer = if observed.cross_repository {
        "untrusted-cross-repo:taskalisk".to_owned()
    } else {
        trusted_ci.insert("taskalisk".to_owned());
        "taskalisk".to_owned()
    };
    observations.push(observation(
        subject,
        format!(
            "taskalisk:ci:{}#{}@{}:attempt:1",
            subject.repository, subject.pull_request, subject.head
        ),
        "ci".to_owned(),
        producer,
        subject.head.clone(),
        ci_complete,
        outcome.to_owned(),
    ));
    ci_complete
}

trait CheckHead {
    fn head_or(&self, fallback: &str) -> String;
}

impl CheckHead for issue_dag_gh::HeadCheck {
    fn head_or(&self, fallback: &str) -> String {
        fallback.to_owned()
    }
}

fn push_review_observations(
    input: &ShadowInput<'_>,
    subject: &Subject,
    base_complete: bool,
    trusted_review: &mut BTreeSet<String>,
    roster: &mut Vec<ObligationSpec>,
    observations: &mut Vec<Observation>,
) -> bool {
    for entry in input.trust {
        if !entry.is_empty() {
            trusted_review.insert(canonical_identity_key(&Identity::of_entry(entry)));
        }
    }
    let mut complete = input.review.status != "unsettled";
    if let Some((receipt, reviewer, is_bot)) = &input.review.receipt {
        let producer = canonical_identity_key(&gate::identity(reviewer, *is_bot));
        trusted_review.insert(producer.clone());
        let row_complete = base_complete && input.review.status != "unsettled";
        complete &= row_complete;
        observations.push(observation(
            subject,
            format!("taskalisk:review:{producer}:{}:attempt:1", receipt.head),
            "review".to_owned(),
            producer,
            receipt.head.clone(),
            row_complete,
            review_outcome(
                &receipt.decision,
                receipt.scope.as_deref(),
                receipt.open_findings,
            ),
        ));
    }
    let mut seen = BTreeSet::new();
    for (login, evidence) in input.roster {
        if login.is_empty() {
            continue;
        }
        if evidence.status == "unsettled" {
            complete = false;
        }
        let member_key = canonical_identity_key(&Identity::of_entry(login));
        trusted_review.insert(member_key.clone());
        let obligation_id = format!("review:{member_key}");
        roster.push(ObligationSpec {
            id: obligation_id.clone(),
            producer: member_key,
            positive_outcomes: vec!["approved".to_owned()],
            adverse_outcomes: vec!["changes_requested".to_owned()],
        });
        if let Some((receipt, reviewer, is_bot)) = &evidence.receipt {
            let producer = canonical_identity_key(&gate::identity(reviewer, *is_bot));
            let identity = format!(
                "taskalisk:review:{producer}:{}:attempt:1:ob:{obligation_id}",
                receipt.head
            );
            if seen.insert(identity.clone()) {
                let row_complete = base_complete && evidence.status != "unsettled";
                complete &= row_complete;
                observations.push(observation(
                    subject,
                    identity,
                    obligation_id,
                    producer,
                    receipt.head.clone(),
                    row_complete,
                    review_outcome(
                        &receipt.decision,
                        receipt.scope.as_deref(),
                        receipt.open_findings,
                    ),
                ));
            }
        }
    }
    complete && base_complete
}

fn thread_observation(
    observed: &PullRequestGate,
    subject: &Subject,
    base_complete: bool,
) -> Observation {
    let outcome = if observed.unresolved_threads > 0 {
        "unresolved"
    } else if observed.open_review_requests > 0 {
        "open_review_requests"
    } else if !base_complete {
        "incomplete"
    } else {
        "resolved"
    };
    observation(
        subject,
        format!(
            "taskalisk:threads:{}#{}@{}:1",
            subject.repository, subject.pull_request, subject.head
        ),
        "conversations_resolved".to_owned(),
        "github".to_owned(),
        subject.head.clone(),
        base_complete,
        outcome.to_owned(),
    )
}

fn observation(
    subject: &Subject,
    identity: String,
    obligation: String,
    producer: String,
    head: String,
    collection_complete: bool,
    outcome: String,
) -> Observation {
    Observation {
        identity,
        obligation,
        producer,
        repository: subject.repository.clone(),
        pull_request: subject.pull_request,
        target: subject.target.clone(),
        base: subject.base.clone(),
        head,
        integration: subject.integration.clone(),
        collection: if collection_complete {
            CollectionState::Complete
        } else {
            CollectionState::Incomplete
        },
        attempt: 1,
        tick: 1,
        outcome,
    }
}

fn build_audit(
    input: &ShadowInput<'_>,
    bundle: &MergeBundle,
    bundle_file: &str,
    evaluation: Evaluation,
) -> ShadowAudit {
    let classified = classify(
        &bundle.subject.id,
        bundle.collection_complete,
        input.legacy_eligible,
        evaluation,
    );
    ShadowAudit {
        schema: SHADOW_AUDIT_SCHEMA.to_owned(),
        authorizes_merge: false,
        authoritative_eligible: input.legacy_eligible,
        pull_request: input.reference.to_string(),
        repository: Repo::of(input.reference).to_string(),
        pull_request_number: i32::try_from(input.reference.number()).unwrap_or(i32::MAX),
        target: input.observed.base.clone(),
        base_sha: input.observed.base_sha.clone(),
        expected_head: input.expected_head.to_owned(),
        head_sha: input.observed.head.clone(),
        head_now_sha: input.head_now.to_owned(),
        integration_sha: input.observed.integration_sha.clone(),
        collection_complete: bundle.collection_complete,
        legacy_eligible: input.legacy_eligible,
        legacy_refusals: input.legacy_refusals.to_vec(),
        axio_bundle_file: bundle_file.to_owned(),
        axio_eligible: classified.axio_eligible,
        axio_ordinary_eligible: classified.axio_ordinary_eligible,
        axio_subject_id: classified.axio_subject_id,
        axio_policy_id: classified.axio_policy_id,
        classification: classified.classification.to_owned(),
        detail: classified.detail,
        axio_receipt: classified.receipt,
    }
}

struct Classified {
    classification: &'static str,
    axio_eligible: Option<bool>,
    axio_ordinary_eligible: Option<bool>,
    axio_subject_id: Option<String>,
    axio_policy_id: Option<String>,
    detail: Option<String>,
    receipt: Option<MergeReceipt>,
}

fn classify(
    expected_subject_id: &str,
    collection_complete: bool,
    legacy_eligible: bool,
    evaluation: Evaluation,
) -> Classified {
    match evaluation {
        Evaluation::EvaluationFailure(failure) if failure.kind == "malformed" => {
            failed("axio_malformed_receipt", failure.detail)
        }
        Evaluation::EvaluationFailure(failure) => failed("axio_unavailable", failure.detail),
        Evaluation::EvaluationError(error) => failed(
            "axio_evaluation_error",
            format!("{}: {}", error.error_category, error.reason),
        ),
        Evaluation::MergeReceipt(receipt) => {
            let classification = if receipt.subject_id != expected_subject_id {
                "subject_mismatch"
            } else if receipt.policy_id != SHADOW_POLICY_ID {
                "policy_difference"
            } else if !collection_complete {
                "incomplete_or_incomparable"
            } else if receipt.effective_eligibility == legacy_eligible {
                "agreement"
            } else {
                "disagreement"
            };
            let detail = match classification {
                "subject_mismatch" => Some(format!(
                    "receipt subject_id '{}' does not match exported subject_id '{expected_subject_id}'",
                    receipt.subject_id
                )),
                "policy_difference" => Some(format!(
                    "receipt policy_id '{}' does not match expected policy_id '{SHADOW_POLICY_ID}'",
                    receipt.policy_id
                )),
                "incomplete_or_incomparable" => {
                    Some("observation collection was incomplete or candidate head moved".to_owned())
                }
                _ => None,
            };
            Classified {
                classification,
                axio_eligible: Some(receipt.effective_eligibility),
                axio_ordinary_eligible: Some(receipt.ordinary_eligibility),
                axio_subject_id: Some(receipt.subject_id.clone()),
                axio_policy_id: Some(receipt.policy_id.clone()),
                detail,
                receipt: Some(receipt),
            }
        }
    }
}

const fn failed(classification: &'static str, reason: String) -> Classified {
    Classified {
        classification,
        axio_eligible: None,
        axio_ordinary_eligible: None,
        axio_subject_id: None,
        axio_policy_id: None,
        detail: Some(reason),
        receipt: None,
    }
}

const fn check_kind_word(kind: CheckKind) -> &'static str {
    match kind {
        CheckKind::CheckRun => "check_run",
        CheckKind::Status => "status",
    }
}

const fn check_outcome(state: CheckState) -> &'static str {
    match state {
        CheckState::Passed => "success",
        CheckState::Failed => "failure",
        CheckState::Pending => "pending",
    }
}

fn review_outcome(decision: &str, scope: Option<&str>, open_findings: Option<u64>) -> String {
    match decision {
        "READY" => match (scope, open_findings) {
            (Some("full"), Some(0)) => "approved".to_owned(),
            (Some("delta"), _) => "delta_only".to_owned(),
            (None, _) => "scope_undeclared".to_owned(),
            (Some("full"), _) => "findings_open".to_owned(),
            (Some(other), _) => format!("unrecognized_scope:{other}"),
        },
        "CHANGES_REQUIRED" | "BLOCKED" => "changes_requested".to_owned(),
        "INVESTIGATION_REQUIRED" => "investigation_required".to_owned(),
        "REFERRAL" => "referral".to_owned(),
        other => format!("unrecognized:{other}"),
    }
}

fn canonical_identity_key(identity: &Identity) -> String {
    if identity.bot {
        format!("{}[bot]", identity.name)
    } else {
        identity.name.clone()
    }
}

/// In-memory evaluator for tests. It records the bundle and returns a fixed outcome.
#[cfg(test)]
pub struct FakeAxio {
    outcome: Evaluation,
    seen: std::sync::Mutex<Vec<MergeBundle>>,
}

#[cfg(test)]
impl FakeAxio {
    /// Returns `outcome` for every evaluation.
    #[must_use]
    pub fn new(outcome: Evaluation) -> Self {
        Self {
            outcome,
            seen: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// Bundles passed to [`AxioEvaluator::evaluate`].
    #[must_use]
    pub fn seen(&self) -> Vec<MergeBundle> {
        self.seen.lock().expect("fake lock").clone()
    }
}

#[cfg(test)]
impl AxioEvaluator for FakeAxio {
    fn evaluate(&self, bundle: &MergeBundle) -> Evaluation {
        self.seen.lock().expect("fake lock").push(bundle.clone());
        self.outcome.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use issue_dag_core::IssueRef;
    use issue_dag_gh::PullRequestGate;

    use super::*;
    use crate::axio::ports::{ArtifactName, AxioArtifactStore, PublishedBundle};
    use crate::axio_domain::MergeReceipt;

    struct MemoryStore {
        bundles: Mutex<Vec<MergeBundle>>,
        audits: Mutex<Vec<ShadowAudit>>,
    }

    impl AxioArtifactStore for MemoryStore {
        fn publish_bundle(
            &self,
            _name: &ArtifactName,
            bundle: &MergeBundle,
        ) -> Result<PublishedBundle, String> {
            self.bundles.lock().expect("store").push(bundle.clone());
            Ok(PublishedBundle {
                filename: "bundle.axio-input.json".to_owned(),
            })
        }

        fn publish_audit(
            &self,
            _published: &PublishedBundle,
            audit: &ShadowAudit,
        ) -> Result<(), String> {
            self.audits.lock().expect("store").push(audit.clone());
            Ok(())
        }
    }

    #[test]
    fn fake_evaluator_records_the_typed_bundle_and_audit() {
        let reference = IssueRef::parse("o/r#5").expect("reference");
        let observed = PullRequestGate {
            head: "1111111111111111111111111111111111111111".to_owned(),
            author: None,
            base: "main".to_owned(),
            base_sha: Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned()),
            integration_sha: Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned()),
            state: "OPEN".to_owned(),
            draft: false,
            cross_repository: false,
            mergeable: "MERGEABLE".to_owned(),
            open_review_requests: 0,
            unresolved_threads: 0,
            comments: Vec::new(),
            checks: Vec::new(),
            required: BTreeSet::new(),
        };
        let review = ReviewEvidence {
            status: "ready",
            receipt: None,
        };
        let ignored = BTreeSet::new();
        let store = MemoryStore {
            bundles: Mutex::new(Vec::new()),
            audits: Mutex::new(Vec::new()),
        };
        let evaluator = FakeAxio::new(Evaluation::MergeReceipt(MergeReceipt {
            schema: "axio.merge.receipt/1".to_owned(),
            profile: "merge/1".to_owned(),
            evaluator_semantics: "axio.merge.eval/1".to_owned(),
            result_kind: "receipt".to_owned(),
            subject_id: concat!(
                "taskalisk:o/r#5@1111111111111111111111111111111111111111:",
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb:",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:main",
            )
            .to_owned(),
            policy_id: SHADOW_POLICY_ID.to_owned(),
            policy_digest: "1".repeat(64),
            evidence_manifest_digest: "2".repeat(64),
            evaluation_input_digest: "3".repeat(64),
            ordinary_eligibility: true,
            effective_eligibility: true,
        }));
        run(
            &store,
            &evaluator,
            &ShadowInput {
                reference: &reference,
                expected_head: &observed.head,
                head_now: &observed.head,
                observed: &observed,
                ignored_checks: &ignored,
                review: &review,
                roster: &[],
                trust: &[],
                legacy_eligible: true,
                legacy_refusals: &[],
            },
        );
        assert_eq!(evaluator.seen().len(), 1);
        assert_eq!(store.bundles.lock().expect("store").len(), 1);
        let audits = store.audits.lock().expect("store");
        assert_eq!(audits.len(), 1);
        assert_eq!(audits[0].classification, "agreement");
        assert!(!audits[0].authorizes_merge);
        drop(audits);
    }
}
