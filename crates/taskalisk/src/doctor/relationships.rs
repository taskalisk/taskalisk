//! Compare validated declarations with the visible native lists without editing either source.

use std::collections::BTreeSet;

use issue_dag_core::{
    Bundle, Discovered, FormatVersion, IssueRef, IssueState, Judgement, Observed,
    RELATIONSHIP_DRIFT, Severity, admit_through,
};
use issue_dag_gh::{GhError, GhForge};
use serde_json::{Value, json};

use super::Entry;

pub(super) struct Audit {
    pub(super) entries: Vec<(Option<String>, Entry)>,
    pub(super) observations: Vec<Value>,
}

pub(super) fn inspect(
    forge: &GhForge,
    bundle: &Bundle,
    discovered: &Discovered,
    latest: FormatVersion,
) -> Result<Audit, GhError> {
    let observations = &bundle.observations;
    let subjects: BTreeSet<_> = discovered.visit_order.iter().collect();
    let mut audit = Audit {
        entries: Vec::new(),
        observations: Vec::new(),
    };
    for subject in subjects {
        if discovered.untrusted_issue_reasons.contains_key(subject) {
            continue;
        }
        let (Some(Observed::Value(issue)), Some(Observed::Value(body))) = (
            observations.issues.get(subject),
            observations.bodies.get(subject),
        ) else {
            continue;
        };
        if issue.address != *subject || issue.pull_request || issue.state != IssueState::Open {
            continue;
        }
        let Judgement::Valid {
            record: declared, ..
        } = admit_through(&body.text, Some(subject), latest)
        else {
            continue;
        };
        let native = forge.relationships(subject)?;
        audit.observations.push(json!({
            "subject": subject.to_string(),
            "blocked_by": native.blocked_by.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "sub_issues": native.sub_issues.iter().map(ToString::to_string).collect::<Vec<_>>(),
        }));
        for (kind, written, linked) in [
            ("blocked_by", declared.blocked_by, native.blocked_by),
            ("sub_issues", declared.children, native.sub_issues),
        ] {
            let written: BTreeSet<_> = written.unwrap_or_default().into_iter().collect();
            for (side, differences) in [
                ("frontmatter", written.difference(&linked)),
                ("github", linked.difference(&written)),
            ] {
                for related in differences {
                    audit
                        .entries
                        .push((Some(subject.to_string()), difference(kind, side, related)));
                }
            }
        }
    }
    Ok(audit)
}

fn difference(kind: &str, side: &str, related: &IssueRef) -> Entry {
    Entry {
        code: RELATIONSHIP_DRIFT,
        severity: Severity::Warning,
        family: "relationship",
        concerns: Some(related.to_string()),
        message: if side == "frontmatter" {
            "The relationship appears only in frontmatter.".to_owned()
        } else {
            "The relationship appears only in GitHub.".to_owned()
        },
        detail: Some(json!({"kind": kind, "side": side})),
    }
}
