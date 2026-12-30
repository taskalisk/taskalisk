//! `--human` renders a plan as prose. Node, wave and edge lines print
//! nothing; the receipt is unchanged.

use std::fmt::Write as _;

use serde_json::Value;

/// C0 and C1 controls, line and paragraph separators, and bidirectional
/// marks and overrides - U+200E, U+200F and U+061C shift text direction the
/// way the overrides do, just without rewriting it: none reaches prose
/// (#265).
const fn unsafe_char(c: char) -> bool {
    matches!(c, '\u{00}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod bidi_marks {
    use super::hs;
    use serde_json::json;

    /// One test per bidirectional mark: each prints escaped under `--human`
    /// (#265). GitHub text can carry any of them in a title or a reason.
    #[test]
    fn hs_escapes_the_left_to_right_mark() {
        assert_eq!(hs(&json!("a\u{200e}b")), "a\\u200eb");
    }

    #[test]
    fn hs_escapes_the_right_to_left_mark() {
        assert_eq!(hs(&json!("a\u{200f}b")), "a\\u200fb");
    }

    #[test]
    fn hs_escapes_the_arabic_letter_mark() {
        assert_eq!(hs(&json!("a\u{061c}b")), "a\\u061cb");
    }

    /// The overrides and isolates the marks join: still escaped.
    #[test]
    fn hs_keeps_escaping_the_overrides_and_isolates() {
        assert_eq!(hs(&json!("a\u{202e}b")), "a\\u202eb");
        assert_eq!(hs(&json!("a\u{2066}b")), "a\\u2066b");
        assert_eq!(hs(&json!("a\u{2069}b")), "a\\u2069b");
    }

    /// Ordinary text is untouched.
    #[test]
    fn hs_leaves_ordinary_text_alone() {
        assert_eq!(hs(&json!("plain title")), "plain title");
    }
}

/// GitHub text made safe to print: each unsafe character as `\uXXXX`.
pub fn hs(value: &Value) -> String {
    let text = value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned);
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if unsafe_char(c) {
            let _ = write!(out, "\\u{:04x}", u32::from(c));
        } else {
            out.push(c);
        }
    }
    out
}

pub fn texts(values: &Value) -> Vec<String> {
    values.as_array().into_iter().flatten().map(hs).collect()
}

fn repository_move_comparison(line: &Value) -> String {
    format!(
        "Graph {}. Destination preflight {}.",
        hs(&line["graph"]["verdict"]),
        hs(&line["destination_preflight"]["verdict"]),
    )
}

/// One build artifact of a plan (flyingrobots/taskalisk#234): its kind and
/// where it was written.
fn artifact(line: &Value) -> String {
    format!("artifact {}: {}", hs(&line["kind"]), hs(&line["path"]))
}

/// One line as prose: `None` for the writer's default, `Some("")` for
/// nothing.
#[must_use]
pub fn render(line: &Value) -> Option<String> {
    match line["event"].as_str()? {
        "plan" => Some(plan(line)),
        "preflight" => Some(preflight(line)),
        "merge_gate" => Some(crate::gate::prose(line)),
        "merge_admission" => Some(crate::admit::prose(line)),
        "review_finding" | "review_audit_pull_request" | "review_audit" => {
            Some(crate::review_audit::prose(line))
        }
        "lifecycle_finding" => Some(format!(
            "{} {}: {}",
            hs(&line["rule"]),
            hs(&line["subject"]),
            hs(&line["classification"])
        )),
        "capability_finding" | "capability_audit" => Some(crate::capability_audit::prose(line)),
        "mission_pin" | "mission" => Some(crate::mission::prose(line)),
        "parked" => Some(crate::parked::prose(line)),
        "view" => Some(crate::views_command::prose(line)),
        "publication" => Some(crate::views_publish::prose(line)),
        "plan_comparison" => Some(comparison(line)),
        "repository_alias_destination" => Some(format!(
            "Destination policy for {} is {}.",
            hs(&line["target"]),
            hs(&line["verdict"]),
        )),
        "repository_move_comparison" => Some(repository_move_comparison(line)),
        "repository_rewrite_preflight" => Some(crate::repository_moves::preflight_prose(line)),
        "budget_plan" => Some(budget_plan(line)),
        "explanation" => Some(explanation(line)),
        "frontier_node" => Some(format!(
            "{:>4} {:>6}  {:<32} {:<12} {}",
            line["rank"].to_string(),
            line["priority_score"].to_string(),
            hs(&line["id"]),
            hs(&line["status"]),
            hs(&line["title"])
        )),
        "neighborhood" => Some(neighborhood(line)),
        "capabilities" => Some(crate::capabilities::prose(line)),
        "create_inventory" => Some(create_inventory(line)),
        "create_suggestions" => Some(create_suggestions(line)),
        "explore" => Some(explore(line)),
        "batch" => Some(batch(line)),
        "node" | "wave" | "edge" => Some(String::new()),
        "artifact" => Some(artifact(line)),
        // The view as written, each of its lines made safe, then the
        // legend to paste with a status-coloured diagram.
        "rendering" => {
            let text = line["text"].as_str().unwrap_or_default();
            let mut out: Vec<String> = text
                .split('\n')
                .map(|part| hs(&Value::String(part.to_owned())))
                .collect();
            if let Some(legend) = line.get("legend") {
                out.push(String::new());
                out.push(hs(legend));
            }
            Some(out.join("\n"))
        }
        "finding" => {
            let message = line["message"].as_str().unwrap_or_default();
            let about = match line["subject"].as_str() {
                Some(subject) if !message.contains(subject) => format!(" {}", hs(&line["subject"])),
                _ => String::new(),
            };
            // A finding without a message prints its code and subject
            // alone; the renderer words every finding it writes.
            let said = if message.is_empty() {
                String::new()
            } else {
                format!(": {}", hs(&Value::String(message.to_owned())))
            };
            Some(format!("{}{about}{said}", hs(&line["code"])))
        }
        event @ ("error" | "warning") => {
            let remedy = line
                .get("remedy")
                .filter(|r| r.as_str().is_some_and(|r| !r.is_empty()))
                .map_or_else(String::new, |r| format!(" ({})", hs(r)));
            Some(format!(
                "{event} {}: {}{remedy}",
                hs(&line["code"]),
                hs(&line["problem"])
            ))
        }
        "command" => Some(format!("{}: {}", hs(&line["name"]), hs(&line["intent"]))),
        "schema" => Some(format!(
            "schema {} {}",
            hs(&line["id"]),
            hs(&line["version"])
        )),
        _ => None,
    }
}

/// The batch: its members, then each skipped node and the semaphores of
/// unknown capacity.
fn batch(line: &Value) -> String {
    let members: Vec<String> = line["members"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| hs(&b["id"]))
        .collect();
    let mut out = vec![
        String::new(),
        format!(
            "batch: {}",
            if members.is_empty() {
                "(empty)".to_owned()
            } else {
                members.join(", ")
            }
        ),
    ];
    for skip in line["skipped"].as_array().into_iter().flatten() {
        out.push(format!(
            "  skipped {}: {}",
            hs(&skip["id"]),
            hs(&skip["reason"])
        ));
    }
    let unknown = texts(&line["semaphores_with_unknown_capacity_treated_as_1"]);
    if !unknown.is_empty() {
        out.push(format!(
            "  unknown capacity, treated as 1: {}",
            unknown.join(", ")
        ));
    }
    out.join("\n")
}

fn preflight(line: &Value) -> String {
    let mut lines = vec![format!(
        "Plan {} on main {}",
        hs(&line["artifact_hash"]),
        hs(&line["main_sha"])
    )];
    lines.push("Dry run. Sandbox readiness is unverified.".to_owned());
    let selected = line["selected"].as_array().into_iter().flatten();
    for item in selected {
        lines.push(format!(
            "Candidate {} with configured agent {}",
            hs(&item["issue"]),
            hs(&item["agent"])
        ));
    }
    for item in line["excluded"].as_array().into_iter().flatten() {
        lines.push(format!(
            "Excluded {} ({})",
            hs(&item["issue"]),
            hs(&item["reason"])
        ));
    }
    for item in line["rejected_pull_requests"]
        .as_array()
        .into_iter()
        .flatten()
    {
        lines.push(format!(
            "Rejected pull request {}#{}",
            hs(&item["repository"]),
            hs(&item["number"])
        ));
    }
    if line["ignored_repository_settings"] == true {
        lines.push("Ignored repository settings in .taskalisk/settings.toml".to_owned());
    }
    for item in line["unpushed_branches"].as_array().into_iter().flatten() {
        let commits = item["commits"].as_u64().unwrap_or_default();
        lines.push(format!(
            "Unpushed branch {}: {commits} commit{} on no remote",
            hs(&item["branch"]),
            if commits == 1 { "" } else { "s" }
        ));
    }
    for item in line["stale_worktrees"].as_array().into_iter().flatten() {
        let branch = if item["branch"].is_string() {
            format!("branch {}", hs(&item["branch"]))
        } else {
            "detached".to_owned()
        };
        let reasons: Vec<_> = item["reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .map(hs)
            .collect();
        lines.push(format!(
            "Stale worktree {} ({branch}): {}",
            hs(&item["path"]),
            reasons.join(", ")
        ));
    }
    for item in line["disk"]["volumes"].as_array().into_iter().flatten() {
        lines.push(format!(
            "Free disk for {} {}: {} bytes (floor {})",
            hs(&item["role"]),
            hs(&item["path"]),
            hs(&item["free_bytes"]),
            hs(&line["disk"]["required_bytes"])
        ));
    }
    for item in line["build_outputs"].as_array().into_iter().flatten() {
        lines.push(format!(
            "Build output {}: {} bytes",
            hs(&item["path"]),
            hs(&item["bytes"])
        ));
    }
    lines.join("\n")
}

fn budget_plan(line: &Value) -> String {
    let order: Vec<_> = line["recommended"]["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|step| hs(&step["issue"]))
        .collect();
    let mut lines = vec![format!(
        "Recommended merge order: {}",
        if order.is_empty() {
            "(empty)".to_owned()
        } else {
            order.join(" → ")
        },
    )];
    for step in line["recommended"]["steps"]
        .as_array()
        .into_iter()
        .flatten()
    {
        lines.push(format!(
            "  {} headroom {}",
            hs(&step["issue"]),
            hs(&step["headroom"])
        ));
    }
    if line["recommended"]["complete"] == false {
        lines.push("Recommendation is a feasible prefix. Some tasks remain.".to_owned());
    }
    for (key, limit) in line["catalog"].as_object().into_iter().flatten() {
        lines.push(format!(
            "Budget {key} starts at {} of {}, measured {} from {}",
            hs(&limit["used"]),
            hs(&limit["capacity"]),
            hs(&limit["measured_at"]),
            hs(&limit["basis"]),
        ));
    }
    let batch = &line["batch"];
    let members = texts(&batch["members"]);
    if members.is_empty() {
        lines.push("Proposed dispatch batch: (empty)".to_owned());
    } else {
        lines.push(format!("Proposed dispatch batch: {}", members.join(", ")));
    }
    if batch["fits"] == false {
        lines.push(format!(
            "Batch can exceed budget bounds: {}",
            hs(&batch["violations"])
        ));
    } else {
        lines.push("Every order of the proposed batch fits the budget.".to_owned());
    }
    let excluded = texts(&line["ignored_untrusted"]);
    if !excluded.is_empty() {
        lines.push(format!(
            "Excluded untrusted issues: {}",
            excluded.join(", ")
        ));
    }
    let requested = &line["requested_order"];
    if requested["fits"] == true {
        lines.push("Requested order fits.".to_owned());
    } else if requested["fits"] == false {
        let failure = &requested["first_failure"];
        let budget = failure["budget"]
            .as_str()
            .map_or_else(String::new, |key| format!(" in {key}"));
        lines.push(format!(
            "Requested order first fails at {}: {}{budget}",
            hs(&failure["issue"]),
            hs(&failure["reason"]),
        ));
    }
    lines.join("\n")
}

fn comparison(line: &Value) -> String {
    let mut summary = format!(
        "Compare {} ({}) to {} ({})\nBundle SHA-256 {}\nNewly ready: {}\nNewly blocked: {}\nRank changes: {}\nResource conflict changes: {}\nFinding consequence changes: {}",
        hs(&line["before"]),
        hs(&line["before_outcome"]),
        hs(&line["after"]),
        hs(&line["after_outcome"]),
        hs(&line["bundle_sha256"]),
        line["newly_ready"],
        line["newly_blocked"],
        line["rank_changes"],
        line["resource_conflict_changes"],
        line["finding_consequence_changes"],
    );
    for (field, label) in [
        ("closed_prerequisite_changes", "Closed prerequisite changes"),
        ("hold_conflict_changes", "Hold conflict changes"),
    ] {
        if let Some(changes) = line.get(field) {
            let _ = write!(summary, "\n{label}: {}", hs(changes));
        }
    }
    summary
}

fn explanation(line: &Value) -> String {
    let reason = match line["status"].as_str().unwrap_or_default() {
        "blocked" => "waiting on open prerequisites",
        "selected" => "on the frontier and selected for the batch",
        "holds_conflict" => "on the frontier but skipped for a resource hold",
        "semaphore_full" => "on the frontier but skipped for semaphore capacity",
        "not_dispatchable" if line["dispatch_hold"] == "status_blocked" => {
            "on the frontier but `.status: blocked` holds it from dispatch"
        }
        "not_dispatchable" => "on the frontier but held from dispatch",
        "container" => "a container groups work and has no frontier position",
        "opaque" => "an opaque issue cannot establish a dispatchable task",
        "closed" => "closed",
        "unmodeled" => "an issue without task frontmatter",
        "untrusted" => "outside the plan’s admitted work",
        "outside_plan" => "outside this plan’s discovery roots",
        _ => "no issue was found within this plan’s read scope",
    };
    let mut out = format!("{}: {reason}", hs(&line["issue"]));
    for edge in line["blocker_edges"].as_array().into_iter().flatten() {
        let _ = write!(out, "\n  {}", hs(&edge["evidence"]));
    }
    for conflict in line["hold_conflicts"].as_array().into_iter().flatten() {
        let _ = write!(
            out,
            "\n  {} conflicts with {} held by {}",
            hs(&conflict["key"]),
            hs(&conflict["held_key"]),
            hs(&conflict["holder"])
        );
    }
    for conflict in line["semaphore_conflicts"].as_array().into_iter().flatten() {
        let _ = write!(
            out,
            "\n  {} needs {} slots of {}",
            hs(&conflict["name"]),
            conflict["requested"],
            conflict["capacity"]
        );
        for holder in conflict["holders"].as_array().into_iter().flatten() {
            let _ = write!(
                out,
                "\n    {} holds {}",
                hs(&holder["issue"]),
                holder["slots"]
            );
        }
    }
    out
}

fn plan(line: &Value) -> String {
    let repository = line["source"]["repository"].as_str().map_or_else(
        || "DAG spec".to_owned(),
        |r| hs(&Value::String(r.to_owned())),
    );
    let mut first = format!("{repository}: {}", hs(&line["outcome"]));
    if line["outcome"] == "compiled" {
        let m = &line["metrics"];
        let batch = line["batch"].as_array().map_or(0, Vec::len);
        let _ = write!(
            first,
            ", {} open node(s), {} on the frontier, a batch of {batch}, critical path {}",
            m["open_node_count"], line["open_frontier_count"], m["critical_path_length"]
        );
        if m["weighted_critical_path_hours"].is_number() {
            let _ = write!(
                first,
                ", estimated critical path {} hour(s) ({} hour for a missing estimate)",
                m["weighted_critical_path_hours"], m["default_size_hours"]
            );
        }
    }
    let mut out = vec![first];
    if line["ok"] != Value::Bool(true) {
        out.push(format!(
            "NOT OK ({}): do not dispatch from this plan",
            texts(&line["error_codes"]).join(", ")
        ));
    }
    if line["frontier"].as_array().is_some_and(|f| !f.is_empty()) {
        out.push(String::new());
        out.push(format!(
            "{:>4} {:>6}  {:<32} {:<12} title",
            "rank", "score", "issue", "status"
        ));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::render;
    use serde_json::json;

    #[test]
    fn github_text_cannot_move_the_cursor_or_reorder_the_line() {
        let line = json!({"event": "frontier_node", "rank": 1, "priority_score": 10,
                          "id": "o/r#1", "status": "open", "title": "a\nb\u{202e}c"});
        assert_eq!(
            render(&line).as_deref(),
            Some("   1     10  o/r#1                            open         a\\u000ab\\u202ec")
        );
    }

    #[test]
    fn hold_comparison_escapes_directional_controls_in_keys() {
        let line = json!({
            "event": "plan_comparison",
            "hold_conflict_changes": {
                "removed": [{"first_key": "docs/\u{2068}rtl\u{2069}/"}],
            },
        });
        let prose = render(&line).unwrap_or_default();
        assert!(
            prose.contains(
                r#"Hold conflict changes: {"removed":[{"first_key":"docs/\u2068rtl\u2069/"}]}"#
            ),
            "prose printed unescaped hold keys: {prose:?}",
        );
    }

    #[test]
    fn a_finding_names_its_subject_once() {
        let named = json!({"event": "finding", "code": "x.y", "subject": "o/r#1", "message": "o/r#1 is odd"});
        assert_eq!(render(&named).as_deref(), Some("x.y: o/r#1 is odd"));
        let unnamed =
            json!({"event": "finding", "code": "x.y", "subject": "o/r#1", "message": "odd"});
        assert_eq!(render(&unnamed).as_deref(), Some("x.y o/r#1: odd"));
        assert_eq!(render(&json!({"event": "edge"})).as_deref(), Some(""));
    }
}

fn explore(line: &Value) -> String {
    if line["kind"] == "backlog" {
        format!(
            "Plan failed. Saved {} open issues to {}.",
            line["issues"],
            hs(&line["path"])
        )
    } else {
        format!("Saved {} nodes to {}.", line["nodes"], hs(&line["path"]))
    }
}

fn create_inventory(line: &Value) -> String {
    let requested = hs(&line["repository"]["requested"]);
    let canonical = if line["repository"]["canonical"].is_string() {
        hs(&line["repository"]["canonical"])
    } else {
        "unverified".to_owned()
    };
    let cov = &line["coverage"];
    let pages_read = &cov["pages_read"];
    let max_pages = &cov["max_pages"];
    let collected = &cov["issues_collected"];
    let excluded = &cov["excluded_pull_requests"];
    let header = if cov["complete"] == true {
        format!(
            "Issue inventory for {requested} (canonical {canonical}): complete ({pages_read}/{max_pages} page(s), {collected} issue(s), {excluded} pull request(s) excluded)"
        )
    } else {
        let reasons = texts(&cov["reasons"]).join(", ");
        format!(
            "Issue inventory for {requested} (canonical {canonical}): incomplete ({reasons}) — partial scan cannot certify that no matching issue exists ({pages_read}/{max_pages} page(s), {collected} issue(s), {excluded} pull request(s) excluded)"
        )
    };
    let counts = &line["counts"];
    let mut lines = vec![
        header,
        format!("Fingerprint: {}", hs(&line["inventory_fingerprint"])),
        format!(
            "Counts: {} total, {} open, {} closed, {} modeled, {} unmodeled, {} parked, {} completed, {} declined, {} reopened",
            counts["total"],
            counts["open"],
            counts["closed"],
            counts["modeled"],
            counts["unmodeled"],
            counts["parked"],
            counts["completed"],
            counts["declined"],
            counts["reopened"],
        ),
    ];
    let issues: Vec<_> = line["issues"].as_array().into_iter().flatten().collect();
    if issues.is_empty() {
        lines.push("  (no issues observed)".to_owned());
    } else {
        for item in issues {
            lines.push(format!(
                "  {}  [{}]  {}  {}",
                hs(&item["id"]),
                hs(&item["work_state"]),
                hs(&item["graph"]["frontmatter"]),
                hs(&item["title"]),
            ));
        }
    }
    lines.join("\n")
}

fn create_suggestions(line: &Value) -> String {
    let coverage = if line["coverage_complete"] == true {
        "complete"
    } else {
        "incomplete"
    };
    let counts = &line["counts"];
    let mut lines = vec![format!(
        "Candidate suggestions for {} (coverage {coverage}): {} duplicate(s), {} blocked_by, {} blocks, {} abstained",
        hs(&line["draft_reference"]),
        counts["duplicates"],
        counts["blocked_by"],
        counts["blocks"],
        counts["abstained"],
    )];

    let duplicates: Vec<_> = line["duplicates"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    if duplicates.is_empty() {
        lines.push("Possible duplicates: none".to_owned());
    } else {
        lines.push(format!("Possible duplicates ({}):", duplicates.len()));
        for item in duplicates {
            lines.push(format!(
                "  {}  [{}]  uncertainty={}  rev={}  {}",
                hs(&item["issue"]),
                suggestion_state_badge(item),
                hs(&item["uncertainty"]),
                short_revision_sha(&item["revision"]["body_sha256"]),
                hs(&item["title"]),
            ));
            lines.push(format_matched_line(&item["matched_fields"]));
            lines.push(format!("    reason: {}", hs(&item["reason"])));
            let uncovered: Vec<_> = item["uncovered"].as_array().into_iter().flatten().collect();
            if uncovered.is_empty() {
                lines.push("    uncovered: none".to_owned());
            } else {
                for rem in uncovered {
                    lines.push(format!(
                        "    uncovered: [{}] {}",
                        hs(&rem["field"]),
                        hs(&rem["text"])
                    ));
                }
            }
        }
    }

    append_dependency_group(
        &mut lines,
        "Suggested blocked_by (prerequisites)",
        &line["blocked_by"],
    );
    append_dependency_group(&mut lines, "Suggested blocks (dependents)", &line["blocks"]);

    let abstained: Vec<_> = line["abstained"].as_array().into_iter().flatten().collect();
    if !abstained.is_empty() {
        lines.push(format!(
            "Abstained (ambiguous direction) ({}):",
            abstained.len()
        ));
        for item in abstained {
            lines.push(format!(
                "  {}  [{}]  uncertainty={}  rev={}  {}",
                hs(&item["issue"]),
                suggestion_state_badge(item),
                hs(&item["uncertainty"]),
                short_revision_sha(&item["revision"]["body_sha256"]),
                hs(&item["title"]),
            ));
            lines.push("    edit: none (abstained: direction ambiguous)".to_owned());
            lines.push(format_matched_line(&item["matched_fields"]));
            lines.push(format!("    reason: {}", hs(&item["reason"])));
        }
    }

    lines.join("\n")
}

fn append_dependency_group(lines: &mut Vec<String>, heading: &str, group_val: &Value) {
    let items: Vec<_> = group_val.as_array().into_iter().flatten().collect();
    if items.is_empty() {
        lines.push(format!("{heading}: none"));
        return;
    }
    lines.push(format!("{heading} ({}):", items.len()));
    for item in items {
        lines.push(format!(
            "  {}  [{}]  graph={}  uncertainty={}  rev={}  {}",
            hs(&item["issue"]),
            suggestion_state_badge(item),
            hs(&item["graph_status"]),
            hs(&item["uncertainty"]),
            short_revision_sha(&item["revision"]["body_sha256"]),
            hs(&item["title"]),
        ));
        if item["proposed_edit"].is_string() {
            lines.push(format!("    edit: {}", hs(&item["proposed_edit"])));
        } else {
            lines.push(format!("    edit: none ({})", hs(&item["graph_status"])));
        }
        lines.push(format_matched_line(&item["matched_fields"]));
        lines.push(format!("    reason: {}", hs(&item["reason"])));
    }
}

fn suggestion_state_badge(item: &Value) -> String {
    let state = hs(&item["work_state"]);
    if item["frontmatter"] == "stale_id" && item["authored_id"].is_string() {
        format!("{state}, stale_id={}", hs(&item["authored_id"]))
    } else {
        state
    }
}

fn short_revision_sha(sha_val: &Value) -> String {
    let escaped = hs(sha_val);
    escaped.chars().take(12).collect()
}

fn format_matched_line(matched: &Value) -> String {
    let draft = texts(&matched["draft"]).join(", ");
    let existing = texts(&matched["existing"]).join(", ");
    format!("    matched: draft [{draft}] <-> existing [{existing}]")
}

fn neighborhood(line: &Value) -> String {
    let mut out = hs(&line["focus"]["id"]);
    for name in ["predecessors", "successors"] {
        let group = &line[name];
        let _ = write!(
            out,
            "\n{name} ({})  {} observed",
            hs(&group["coverage"]),
            group["observed"]
        );
        if group["truncated"] == true {
            out.push_str("  truncated");
        }
        for item in group["items"].as_array().into_iter().flatten() {
            let state = if name == "successors" {
                hs(&item["after_completion"])
            } else if item["completed"] == true {
                String::from("completed")
            } else {
                String::from("open")
            };
            let _ = write!(out, "\n  {}  {state}", hs(&item["id"]));
        }
    }
    out
}
