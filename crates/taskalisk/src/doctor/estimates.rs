//! Apply an exclusive project estimate limit to one doctor report.

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use issue_dag_core::{ESTIMATE_TOO_LARGE, Graph, Label, Severity, code};
use serde_json::json;

use super::{Entry, Key};

pub(super) const FLAG: &str = "--require-size-below";

pub(super) fn apply(graph: &Graph, limit: NonZeroU32, groups: &mut BTreeMap<Key, Vec<Entry>>) {
    // Shape warnings already cover missing estimates. Containers live outside graph.nodes.
    for (id, node) in &graph.nodes {
        if node.complete || node.opaque {
            continue;
        }
        let Some(hours) = node.size_hours.filter(|hours| *hours >= limit.get()) else {
            continue;
        };
        // Replace the format advisory only where it would count the same estimate twice.
        let group = groups.entry(Key::of(Some(id.to_string()))).or_default();
        group.retain(|entry| entry.code != code(Label::V10));
        group.push(Entry {
            code: ESTIMATE_TOO_LARGE,
            severity: Severity::Warning,
            family: "shape",
            concerns: None,
            message: "the open task's .size_hours must be below the project limit".to_owned(),
            detail: Some(json!({"size_hours": hours, "exclusive_limit_hours": limit})),
        });
    }
}
