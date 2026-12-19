//! Axio and shadow-audit wire codec. Only adapters call this module.

use serde_json::{Map, Value, json};

use crate::axio_domain::{
    CollectionState, Evaluation, EvaluationError, EvaluationFailure, MergeBundle, MergeReceipt,
    ShadowAudit,
};

const AXIO_INPUT_SCHEMA: &str = "axio.merge.input/1";
const AXIO_RECEIPT_SCHEMA: &str = "axio.merge.receipt/1";
const AXIO_ERROR_SCHEMA: &str = "axio.merge.error/1";
const AXIO_MERGE_PROFILE: &str = "merge/1";
const AXIO_EVAL_SEMANTICS: &str = "axio.merge.eval/1";
const SHADOW_AUDIT_SCHEMA: &str = "taskalisk.axio_shadow_audit/1";

/// Encodes a generated bundle as `axio.merge.input/1` JSON.
pub fn encode_bundle(bundle: &MergeBundle) -> Result<Vec<u8>, String> {
    let observations: Vec<Value> = bundle
        .observations
        .iter()
        .map(|observation| {
            json!({
                "identity": observation.identity,
                "obligation": observation.obligation,
                "producer": observation.producer,
                "repository": observation.repository,
                "pull_request": observation.pull_request,
                "target": observation.target,
                "base": observation.base,
                "head": observation.head,
                "integration": observation.integration,
                "attempt": observation.attempt,
                "tick": observation.tick,
                "collection": match observation.collection {
                    CollectionState::Complete => "complete",
                    CollectionState::Incomplete => "incomplete",
                },
                "outcome": observation.outcome,
            })
        })
        .collect();
    let mut trusted = Map::new();
    trusted.insert("ci".to_owned(), json!(bundle.policy.trusted_ci));
    trusted.insert("review".to_owned(), json!(bundle.policy.trusted_review));
    trusted.insert("conversations_resolved".to_owned(), json!(["github"]));
    let mut specs = Map::new();
    for spec in &bundle.policy.roster {
        trusted.insert(spec.id.clone(), json!([spec.producer]));
        specs.insert(
            spec.id.clone(),
            json!({
                "positive_outcomes": spec.positive_outcomes,
                "adverse_outcomes": spec.adverse_outcomes,
            }),
        );
    }
    let mut policy = Map::new();
    policy.insert("id".to_owned(), json!(bundle.policy.id));
    policy.insert("semantics".to_owned(), json!(bundle.policy.semantics));
    policy.insert("required".to_owned(), json!(bundle.policy.required));
    policy.insert("dependencies".to_owned(), json!({}));
    policy.insert("exception_allowed".to_owned(), json!(false));
    policy.insert("nonwaivable".to_owned(), json!([]));
    if !specs.is_empty() {
        policy.insert("obligation_specs".to_owned(), Value::Object(specs));
    }
    let document = json!({
        "schema": AXIO_INPUT_SCHEMA,
        "subject": {
            "id": bundle.subject.id,
            "repository": bundle.subject.repository,
            "pull_request": bundle.subject.pull_request,
            "target": bundle.subject.target,
            "base": bundle.subject.base,
            "head": bundle.subject.head,
            "integration": bundle.subject.integration,
        },
        "context": {
            "evaluation_tick": 1,
            "window_start_tick": 1,
            "window_end_tick": 1,
            "trusted_producers": Value::Object(trusted),
            "trusted_grant_issuers": [],
        },
        "policy": Value::Object(policy),
        "observations": observations,
        "grant": Value::Null,
    });
    serde_json::to_vec_pretty(&document).map_err(|err| format!("serialize bundle: {err}"))
}

/// Encodes a generated audit as `taskalisk.axio_shadow_audit/1` JSON.
pub fn encode_audit(audit: &ShadowAudit) -> Result<Vec<u8>, String> {
    let document = json!({
        "schema": SHADOW_AUDIT_SCHEMA,
        "authorizes_merge": audit.authorizes_merge,
        "authoritative_eligible": audit.authoritative_eligible,
        "pull_request": audit.pull_request,
        "repository": audit.repository,
        "pull_request_number": audit.pull_request_number,
        "target": audit.target,
        "base_sha": audit.base_sha,
        "expected_head": audit.expected_head,
        "head_sha": audit.head_sha,
        "head_now_sha": audit.head_now_sha,
        "integration_sha": audit.integration_sha,
        "collection_complete": audit.collection_complete,
        "legacy": {
            "eligible": audit.legacy_eligible,
            "refusals": audit.legacy_refusals,
        },
        "axio_bundle_file": audit.axio_bundle_file,
        "axio_eligible": audit.axio_eligible,
        "axio_ordinary_eligible": audit.axio_ordinary_eligible,
        "axio_subject_id": audit.axio_subject_id,
        "axio_policy_id": audit.axio_policy_id,
        "classification": audit.classification,
        "detail": audit.detail,
        "axio_receipt": audit.axio_receipt,
    });
    serde_json::to_vec_pretty(&document).map_err(|err| format!("serialize audit: {err}"))
}

/// Decodes one Axio process result into the generated evaluation union.
pub fn decode_process_output(
    exit_code: Option<i32>,
    stdout_res: Result<Vec<u8>, String>,
    stderr_res: Result<Vec<u8>, String>,
) -> Evaluation {
    match exit_code {
        Some(code @ (0 | 1)) => {
            let stdout_bytes = match stdout_res {
                Ok(bytes) => bytes,
                Err(err) => return malformed(err),
            };
            if let Err(err) = stderr_res {
                return malformed(err);
            }
            decode_receipt_output(&stdout_bytes, code == 0)
        }
        Some(2) => {
            let stderr_bytes = match stderr_res {
                Ok(bytes) => bytes,
                Err(err) => return malformed(err),
            };
            if !is_blank(&stderr_bytes) {
                return decode_error_output(&stderr_bytes);
            }
            let stdout_bytes = match stdout_res {
                Ok(bytes) => bytes,
                Err(err) => return malformed(err),
            };
            if !is_blank(&stdout_bytes) {
                return decode_error_output(&stdout_bytes);
            }
            malformed("axio exited with status 2 without evaluation_error payload".to_owned())
        }
        Some(code) => {
            let detail = summarize_stderr(stderr_res).map_or_else(
                || format!("axio evaluate exited with status {code}"),
                |summary| format!("axio evaluate exited with status {code}: {summary}"),
            );
            unavailable(detail)
        }
        None => unavailable("axio evaluate terminated by signal".to_owned()),
    }
}

pub fn unavailable(detail: String) -> Evaluation {
    Evaluation::EvaluationFailure(EvaluationFailure {
        kind: "unavailable".to_owned(),
        detail,
    })
}

fn malformed(detail: String) -> Evaluation {
    Evaluation::EvaluationFailure(EvaluationFailure {
        kind: "malformed".to_owned(),
        detail,
    })
}

fn decode_error_output(bytes: &[u8]) -> Evaluation {
    let parsed: EvaluationError = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(err) => {
            return malformed(format!("axio evaluation error JSON decode failed: {err}"));
        }
    };
    if parsed.schema != AXIO_ERROR_SCHEMA
        || parsed.evaluator_semantics != AXIO_EVAL_SEMANTICS
        || parsed.result_kind != "evaluation_error"
        || parsed.error_category.is_empty()
        || parsed.reason.is_empty()
    {
        return malformed(
            "exit status 2 payload does not match normative axio.merge.error/1 contract".to_owned(),
        );
    }
    Evaluation::EvaluationError(parsed)
}

fn decode_receipt_output(bytes: &[u8], expected_effective_eligibility: bool) -> Evaluation {
    if is_blank(bytes) {
        return malformed("empty axio receipt output".to_owned());
    }
    let parsed: Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(err) => return malformed(format!("axio JSON decode failed: {err}")),
    };
    let receipt: MergeReceipt = match serde_json::from_value(parsed.clone()) {
        Ok(receipt) => receipt,
        Err(err) => return malformed(format!("axio JSON decode failed: {err}")),
    };
    if receipt.schema != AXIO_RECEIPT_SCHEMA
        || receipt.profile != AXIO_MERGE_PROFILE
        || receipt.evaluator_semantics != AXIO_EVAL_SEMANTICS
        || receipt.result_kind != "receipt"
    {
        return malformed("receipt envelope does not match normative v1 contract".to_owned());
    }
    if !is_sha256_hex(&receipt.policy_digest)
        || !is_sha256_hex(&receipt.evidence_manifest_digest)
        || !is_sha256_hex(&receipt.evaluation_input_digest)
    {
        return malformed(
            "receipt missing valid 64-character lowercase hex v1 digest fields".to_owned(),
        );
    }
    if !parsed.get("obligations").is_some_and(Value::is_array) {
        return malformed("receipt missing required obligations array".to_owned());
    }
    if !parsed
        .get("exception")
        .is_some_and(|exception| exception.is_null() || exception.is_object())
    {
        return malformed("receipt missing required nullable field 'exception'".to_owned());
    }
    if receipt.subject_id.is_empty() || receipt.policy_id.is_empty() {
        return malformed("receipt missing required eligibility or identity fields".to_owned());
    }
    if receipt.effective_eligibility != expected_effective_eligibility {
        return malformed(format!(
            "axio exit code contradicts receipt effective_eligibility={}",
            receipt.effective_eligibility
        ));
    }
    Evaluation::MergeReceipt(receipt)
}

fn is_blank(bytes: &[u8]) -> bool {
    bytes.iter().all(u8::is_ascii_whitespace)
}

fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn summarize_stderr(stderr_res: Result<Vec<u8>, String>) -> Option<String> {
    let text = match stderr_res {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(err) => err,
    };
    let folded = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if folded.is_empty() {
        return None;
    }
    Some(folded.chars().take(256).collect())
}
