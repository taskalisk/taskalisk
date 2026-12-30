//! Parley JSON serialization for `taskalisk.create_suggestions` `1.0.0`
//! (`taskalisk/taskalisk#664`).

use issue_dag_core::{
    AbstainedCandidate, CandidateRevision, CreateSuggestionsReport, DependencyCandidate,
    DuplicateCandidate, MatchedFields, SectionField,
};
use serde_json::{Value, json};

use crate::render;

/// Render a [`CreateSuggestionsReport`] as a `taskalisk.create_suggestions` `1.0.0` line.
#[must_use]
pub fn render_suggestions_message(report: &CreateSuggestionsReport) -> Value {
    let duplicates: Vec<Value> = report.duplicates.iter().map(render_duplicate).collect();
    let blocked_by: Vec<Value> = report.blocked_by.iter().map(render_dependency).collect();
    let blocks: Vec<Value> = report.blocks.iter().map(render_dependency).collect();
    let abstained: Vec<Value> = report.abstained.iter().map(render_abstained).collect();

    render::message(
        "create_suggestions",
        render::object(json!({
            "repository": report.repository.to_string(),
            "draft_reference": report.draft_reference,
            "inventory_fingerprint": report.inventory_fingerprint,
            "coverage_complete": report.coverage_complete,
            "counts": {
                "duplicates": report.counts.duplicates,
                "blocked_by": report.counts.blocked_by,
                "blocks": report.counts.blocks,
                "abstained": report.counts.abstained,
            },
            "duplicates": duplicates,
            "blocked_by": blocked_by,
            "blocks": blocks,
            "abstained": abstained,
            "forge_writes": 0,
        })),
    )
}

fn render_duplicate(candidate: &DuplicateCandidate) -> Value {
    let uncovered: Vec<Value> = candidate
        .uncovered
        .iter()
        .map(|item| {
            json!({
                "field": item.field.as_str(),
                "text": item.text,
            })
        })
        .collect();
    json!({
        "issue": candidate.issue.to_string(),
        "authored_id": candidate.authored_id.as_ref().map(ToString::to_string),
        "frontmatter": candidate.frontmatter.as_str(),
        "title": candidate.title,
        "work_state": candidate.work_state.as_str(),
        "rule_id": candidate.rule_id.as_str(),
        "score": candidate.score,
        "uncertainty": candidate.uncertainty.as_str(),
        "reason": candidate.reason,
        "matched_fields": render_matched_fields(&candidate.matched_fields),
        "uncovered": uncovered,
        "revision": render_revision(&candidate.revision),
    })
}

fn render_dependency(candidate: &DependencyCandidate) -> Value {
    json!({
        "issue": candidate.issue.to_string(),
        "authored_id": candidate.authored_id.as_ref().map(ToString::to_string),
        "frontmatter": candidate.frontmatter.as_str(),
        "title": candidate.title,
        "work_state": candidate.work_state.as_str(),
        "direction": candidate.direction.as_str(),
        "rule_id": candidate.rule_id.as_str(),
        "score": candidate.score,
        "uncertainty": candidate.uncertainty.as_str(),
        "reason": candidate.reason,
        "graph_status": candidate.graph_status.as_str(),
        "actionable": candidate.actionable,
        "proposed_edit": candidate.proposed_edit,
        "matched_fields": render_matched_fields(&candidate.matched_fields),
        "revision": render_revision(&candidate.revision),
    })
}

fn render_abstained(candidate: &AbstainedCandidate) -> Value {
    json!({
        "issue": candidate.issue.to_string(),
        "authored_id": candidate.authored_id.as_ref().map(ToString::to_string),
        "frontmatter": candidate.frontmatter.as_str(),
        "title": candidate.title,
        "work_state": candidate.work_state.as_str(),
        "direction": "ambiguous",
        "rule_id": candidate.rule_id.as_str(),
        "score": candidate.score,
        "uncertainty": candidate.uncertainty.as_str(),
        "reason": candidate.reason,
        "actionable": false,
        "proposed_edit": Value::Null,
        "matched_fields": render_matched_fields(&candidate.matched_fields),
        "revision": render_revision(&candidate.revision),
    })
}

fn render_matched_fields(matched: &MatchedFields) -> Value {
    let draft: Vec<&str> = matched
        .draft
        .iter()
        .copied()
        .map(SectionField::as_str)
        .collect();
    let existing: Vec<&str> = matched
        .existing
        .iter()
        .copied()
        .map(SectionField::as_str)
        .collect();
    let evidence: Vec<Value> = matched
        .evidence
        .iter()
        .map(|ev| {
            json!({
                "draft_field": ev.draft_field.as_str(),
                "draft_snippet": ev.draft_snippet,
                "existing_field": ev.existing_field.as_str(),
                "existing_snippet": ev.existing_snippet,
            })
        })
        .collect();
    json!({
        "draft": draft,
        "existing": existing,
        "evidence": evidence,
    })
}

fn render_revision(revision: &CandidateRevision) -> Value {
    json!({
        "database_id": revision.database_id,
        "body_sha256": revision.body_sha256,
        "updated_at": revision.updated_at,
    })
}
