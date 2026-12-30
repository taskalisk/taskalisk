//! CLI execution, Parley serialization, and `--human` rendering for
//! `taskalisk audit --capabilities` (`taskalisk/taskalisk#667`).

use std::path::Path;

use issue_dag_core::capability_audit::{
    ActivePullRequestLink, AuditDetailValue, BaselineCapability, CapabilityAuditInput,
    CapabilityAuditLimits, CapabilityAuditReport, CapabilityFinding, EvidenceLocation,
    ExternalObservationGap, MAX_BACKLOG_ISSUES, audit_backlog_capabilities,
};
use issue_dag_core::{
    DEFAULT_INVENTORY_MAX_PAGES, DEFAULT_INVENTORY_PAGE_SIZE, Forge, InventoryLimits, IssueRef,
    Observed, Repo, compile_inventory,
};
use issue_dag_gh::GhForge;
use serde_json::{Map, Value, json};

use crate::audit::{CAPABILITY_AUDIT, CAPABILITY_FINDING};
use crate::cli::{self, Arguments, Failure};
use crate::create::inventory::{ReplayLoadError, load_capture_value};
use crate::human::{hs, texts};
use crate::parley::{Run, schema_ref};
use crate::render;

/// Declared live effects of `taskalisk audit --capabilities`.
pub fn live_effects() -> Value {
    json!({
        "reads": [
            "github:repository metadata",
            "github:repository issues",
            "github:pull-requests"
        ],
        "writes": [],
        "network": true,
        "idempotent": true
    })
}

/// Execute `taskalisk audit --capabilities` either offline (`--from-inventory`)
/// or live (`--repo`).
pub fn execute(run: &mut Run<'_>, arguments: &Arguments, cwd: &Path) -> u8 {
    let limits = match CapabilityAuditLimits::new(
        MAX_BACKLOG_ISSUES,
        arguments.max_comparisons_or_default(),
    ) {
        Ok(limits) => limits,
        Err(err) => {
            run.error(
                "audit.limits_invalid",
                &err.to_string(),
                Some("choose --max-comparisons within 1..=500000"),
                Some(false),
                None,
            );
            return 2;
        }
    };

    if let Some(inv_arg) = &arguments.from_inventory {
        return execute_offline(run, arguments, inv_arg, limits, cwd);
    }
    execute_live(run, arguments, limits, cwd)
}

fn execute_offline(
    run: &mut Run<'_>,
    arguments: &Arguments,
    inv_arg: &str,
    limits: CapabilityAuditLimits,
    cwd: &Path,
) -> u8 {
    let expected_repo = match &arguments.repo {
        None => None,
        Some(raw) => {
            if let Some(repo) = Repo::parse(raw) {
                Some(repo)
            } else {
                run.error(
                    "audit.repo_invalid",
                    "--repo with --from-inventory expects OWNER/REPO",
                    Some("pass --repo OWNER/REPO matching the captured inventory, or omit --repo"),
                    Some(false),
                    None,
                );
                return 2;
            }
        }
    };
    let inv_path = cwd.join(inv_arg);
    let (raw_text, root_val, observation) =
        match load_capture_value(&inv_path, expected_repo.as_ref()) {
            Ok(loaded) => loaded,
            Err(ReplayLoadError::Unreadable(problem)) => {
                run.error(
                    "audit.inventory_unreadable",
                    &problem,
                    Some("provide a readable UTF-8 inventory file no larger than 64 MiB"),
                    Some(false),
                    None,
                );
                return 2;
            }
            Err(ReplayLoadError::Invalid(problem)) => {
                run.error(
                    "audit.inventory_invalid",
                    &problem,
                    Some("capture a valid taskalisk-create-inventory/1 file"),
                    Some(false),
                    None,
                );
                return 2;
            }
            Err(ReplayLoadError::RepositoryMismatch {
                captured,
                requested,
            }) => {
                run.error(
                    "audit.inventory_repo_mismatch",
                    &format!(
                        "captured inventory belongs to {captured}, not requested --repo {requested}"
                    ),
                    Some("pass an inventory captured for the exact target --repo"),
                    Some(false),
                    Some(json!({
                        "captured_repository": captured.to_string(),
                        "requested_repository": requested.to_string(),
                    })),
                );
                return 2;
            }
        };
    run.input_at(0, &raw_text);

    let extras = match decode_optional_audit_extras(&root_val) {
        Ok(extras) => extras,
        Err(problem) => {
            run.error(
                "audit.inventory_invalid",
                &problem,
                Some("fix the optional capability audit observation fields in the inventory JSON"),
                Some(false),
                None,
            );
            return 2;
        }
    };

    let compiled = compile_inventory(&observation);
    let input = CapabilityAuditInput {
        inventory: compiled,
        limits,
        active_pull_requests: extras.active_pull_requests,
        pull_requests_complete: extras.pull_requests_complete,
        baseline_capabilities: extras.baseline_capabilities,
        observation_gaps: extras.observation_gaps,
    };
    let report = audit_backlog_capabilities(&input);
    emit_report(run, &report, "inventory")
}

fn execute_live(
    run: &mut Run<'_>,
    arguments: &Arguments,
    limits: CapabilityAuditLimits,
    cwd: &Path,
) -> u8 {
    let resolved = match cli::live_home(cwd, arguments.repo.as_deref()) {
        Ok(resolved) => resolved,
        Err(error) => {
            Failure::gh(&error).report(run);
            return 2;
        }
    };
    cli::report_live_home(run, &resolved);
    let max_pages = arguments.max_pages.unwrap_or(DEFAULT_INVENTORY_MAX_PAGES);
    let inv_limits = match InventoryLimits::new(DEFAULT_INVENTORY_PAGE_SIZE, max_pages) {
        Ok(inv) => inv,
        Err(err) => {
            run.error(
                "audit.limits_invalid",
                &err.to_string(),
                Some("choose --max-pages within 1..=1000"),
                Some(false),
                None,
            );
            return 2;
        }
    };

    let forge = GhForge::new(resolved.home.clone()).current_dir(&resolved.dir);
    let observation = forge.collect_create_inventory(inv_limits);
    let (active_pull_requests, pull_requests_complete) = match forge.home_open_pull_requests() {
        Ok(Observed::Value(pulls)) => {
            let mut links = Vec::new();
            for pr in pulls {
                if let Some(pr_ref) = IssueRef::parse(&format!("{}#{}", pr.repository, pr.number)) {
                    links.push(ActivePullRequestLink {
                        pull_request: pr_ref,
                        closes: pr.closes,
                    });
                }
            }
            (links, true)
        }
        Ok(Observed::Unavailable(_)) | Err(_) => (Vec::new(), false),
    };

    let compiled = compile_inventory(&observation);
    let input = CapabilityAuditInput {
        inventory: compiled,
        limits,
        active_pull_requests,
        pull_requests_complete,
        baseline_capabilities: Vec::new(),
        observation_gaps: Vec::new(),
    };
    let report = audit_backlog_capabilities(&input);
    emit_report(run, &report, "github")
}

fn emit_report(run: &mut Run<'_>, report: &CapabilityAuditReport, source: &str) -> u8 {
    for finding in &report.findings {
        run.result(render_finding_line(&report.repository, finding));
    }
    run.result(render_summary_line(report, source));
    let needs_attention = !report.coverage.complete
        || report
            .findings
            .iter()
            .any(|f| f.disposition.needs_attention());
    u8::from(needs_attention)
}

fn render_finding_line(repository: &Repo, finding: &CapabilityFinding) -> Value {
    let active_prs: Vec<String> = finding
        .consumer_active_prs
        .iter()
        .map(ToString::to_string)
        .collect();
    let rejected: Vec<Value> = finding
        .rejected_candidates
        .iter()
        .map(|cand| {
            json!({
                "issue": cand.issue.to_string(),
                "work_state": cand.work_state.as_str(),
                "rejection_kind": cand.rejection_kind.as_str(),
                "reason": cand.reason,
                "location": render_location(&cand.location),
            })
        })
        .collect();
    let proposed_edge = finding.proposed_edge.as_ref().map(|edge| {
        json!({
            "blocker": edge.blocker.to_string(),
            "dependent": edge.dependent.to_string(),
            "edit": edge.edit,
        })
    });
    let mut details_obj = Map::new();
    for (k, v) in &finding.details {
        details_obj.insert(k.clone(), render_detail_value(v));
    }

    Value::Object(render::object(json!({
        "_schema": schema_ref(CAPABILITY_FINDING),
        "event": "capability_finding",
        "repository": repository.to_string(),
        "rule_set": finding.rule_set,
        "rule_id": finding.rule_id,
        "consumer": finding.consumer.to_string(),
        "consumer_work_state": finding.consumer_work_state.as_str(),
        "consumer_in_apparent_frontier": finding.consumer_in_apparent_frontier,
        "consumer_active_prs": active_prs,
        "required_capability": finding.required_capability,
        "condition": {
            "scope": finding.condition.scope,
            "target": finding.condition.target,
            "version": finding.condition.version,
            "availability": finding.condition.availability.as_str(),
        },
        "consumer_location": render_location(&finding.consumer_location),
        "candidate_provider": finding.candidate_provider.as_ref().map(ToString::to_string),
        "provider_location": finding.provider_location.as_ref().map(render_location),
        "rejected_candidates": rejected,
        "disposition": finding.disposition.as_str(),
        "observed_reachability": finding.observed_reachability.as_str(),
        "proposed_edge": proposed_edge,
        "reason": finding.reason,
        "verification_question": finding.verification_question,
        "details": Value::Object(details_obj),
    })))
}

fn render_summary_line(report: &CapabilityAuditReport, source: &str) -> Value {
    let reasons: Vec<&str> = report.coverage.reasons.iter().map(|r| r.as_str()).collect();
    let observed_edges: Vec<Value> = report
        .observed_edges
        .iter()
        .map(|edge| {
            json!({
                "blocker": edge.blocker.to_string(),
                "dependent": edge.dependent.to_string(),
            })
        })
        .collect();
    let proposed_edges: Vec<Value> = report
        .proposed_edges
        .iter()
        .map(|edge| {
            json!({
                "blocker": edge.blocker.to_string(),
                "dependent": edge.dependent.to_string(),
                "edit": edge.edit,
                "rule_id": edge.rule_id,
            })
        })
        .collect();

    Value::Object(render::object(json!({
        "_schema": schema_ref(CAPABILITY_AUDIT),
        "event": "capability_audit",
        "source": source,
        "repository": report.repository.to_string(),
        "rule_set": report.rule_set,
        "inventory_fingerprint": report.inventory_fingerprint,
        "coverage": {
            "complete": report.coverage.complete,
            "reasons": reasons,
            "issues_audited": report.coverage.issues_audited,
            "max_issues": report.coverage.max_issues,
            "comparisons_run": report.coverage.comparisons_run,
            "max_comparisons": report.coverage.max_comparisons,
        },
        "observed_edges": observed_edges,
        "proposed_edges": proposed_edges,
        "observed_edge_count": report.observed_edges.len(),
        "proposed_edge_count": report.proposed_edges.len(),
        "counts": {
            "total": report.counts.total,
            "satisfied": report.counts.satisfied,
            "missing_edge": report.counts.missing_edge,
            "no_known_provider": report.counts.no_known_provider,
            "conflicting_evidence": report.counts.conflicting_evidence,
            "insufficient_information": report.counts.insufficient_information,
        },
        "forge_writes": 0,
    })))
}

fn render_location(loc: &EvidenceLocation) -> Value {
    json!({
        "source": loc.source,
        "section": loc.section,
        "line": loc.line,
        "excerpt": loc.excerpt,
    })
}

fn render_detail_value(val: &AuditDetailValue) -> Value {
    match val {
        AuditDetailValue::Null => Value::Null,
        AuditDetailValue::Bool(flag) => Value::Bool(*flag),
        AuditDetailValue::Int(num) => json!(*num),
        AuditDetailValue::Text(text) => Value::String(text.clone()),
        AuditDetailValue::List(items) => {
            Value::Array(items.iter().map(render_detail_value).collect())
        }
        AuditDetailValue::Map(entries) => {
            let mut map = Map::new();
            for (k, v) in entries {
                map.insert(k.clone(), render_detail_value(v));
            }
            Value::Object(map)
        }
    }
}

/// Injection-safe `--human` prose rendering for `capability_finding` and `capability_audit`.
pub fn prose(line: &Value) -> String {
    if line["event"] == "capability_finding" {
        let frontier_tag = if line["consumer_in_apparent_frontier"] == true {
            " [apparent-frontier]"
        } else {
            ""
        };
        let provider = if line["candidate_provider"].is_string() {
            format!(" provider={}", hs(&line["candidate_provider"]))
        } else {
            " provider=none".to_owned()
        };
        let mut lines = vec![format!(
            "{}  {}{}  [{}]  {}{}",
            hs(&line["rule_id"]),
            hs(&line["consumer"]),
            frontier_tag,
            hs(&line["disposition"]),
            hs(&line["required_capability"]),
            provider,
        )];
        let cond = &line["condition"];
        let ver = if cond["version"].is_string() {
            hs(&cond["version"])
        } else {
            "any".to_owned()
        };
        lines.push(format!(
            "  condition: scope={} target={} version={} availability={}",
            hs(&cond["scope"]),
            hs(&cond["target"]),
            ver,
            hs(&cond["availability"]),
        ));
        lines.push(format_prose_location(
            "consumer",
            &line["consumer_location"],
        ));
        if line["provider_location"].is_object() {
            lines.push(format_prose_location(
                "provider",
                &line["provider_location"],
            ));
        }
        if line["proposed_edge"].is_object() {
            lines.push(format!(
                "  proposed_edge: {}",
                hs(&line["proposed_edge"]["edit"])
            ));
        }
        lines.push(format!("  reason: {}", hs(&line["reason"])));
        if line["verification_question"].is_string() {
            lines.push(format!("  verify: {}", hs(&line["verification_question"])));
        }
        return lines.join("\n");
    }

    let cov = &line["coverage"];
    let cov_text = if cov["complete"] == true {
        format!(
            "complete ({}/{} issue(s), {}/{} comparison(s))",
            cov["issues_audited"],
            cov["max_issues"],
            cov["comparisons_run"],
            cov["max_comparisons"],
        )
    } else {
        format!(
            "incomplete ({}: {}/{} issue(s), {}/{} comparison(s))",
            texts(&cov["reasons"]).join(", "),
            cov["issues_audited"],
            cov["max_issues"],
            cov["comparisons_run"],
            cov["max_comparisons"],
        )
    };
    let counts = &line["counts"];
    format!(
        "Capability audit for {} ({}): {cov_text}\nEdges: {} observed (unchanged), {} proposed\nFindings: {} total ({} satisfied, {} missing_edge, {} no_known_provider, {} conflicting_evidence, {} insufficient_information)",
        hs(&line["repository"]),
        hs(&line["rule_set"]),
        line["observed_edge_count"],
        line["proposed_edge_count"],
        counts["total"],
        counts["satisfied"],
        counts["missing_edge"],
        counts["no_known_provider"],
        counts["conflicting_evidence"],
        counts["insufficient_information"],
    )
}

fn format_prose_location(label: &str, loc: &Value) -> String {
    let line_part = if loc["line"].is_number() {
        format!(":{}", loc["line"])
    } else {
        String::new()
    };
    format!(
        "  {label}_location: {} [{}]{line_part} {}",
        hs(&loc["source"]),
        hs(&loc["section"]),
        hs(&loc["excerpt"]),
    )
}

#[derive(Default)]
struct OptionalAuditExtras {
    active_pull_requests: Vec<ActivePullRequestLink>,
    pull_requests_complete: bool,
    baseline_capabilities: Vec<BaselineCapability>,
    observation_gaps: Vec<ExternalObservationGap>,
}

fn decode_optional_audit_extras(root: &Value) -> Result<OptionalAuditExtras, String> {
    let Some(obj) = root.as_object() else {
        return Err("inventory root must be a JSON object".to_owned());
    };
    let pull_requests_complete = match obj.get("pull_requests_complete") {
        None => true,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err("pull_requests_complete must be a boolean".to_owned()),
    };
    let active_pull_requests = decode_active_prs(obj.get("active_pull_requests"))?;
    let baseline_capabilities = decode_baseline_capabilities(obj.get("baseline_capabilities"))?;
    let observation_gaps = decode_observation_gaps(obj.get("observation_gaps"))?;

    Ok(OptionalAuditExtras {
        active_pull_requests,
        pull_requests_complete,
        baseline_capabilities,
        observation_gaps,
    })
}

fn decode_active_prs(prs_opt: Option<&Value>) -> Result<Vec<ActivePullRequestLink>, String> {
    let Some(prs_val) = prs_opt else {
        return Ok(Vec::new());
    };
    let arr = prs_val
        .as_array()
        .ok_or_else(|| "active_pull_requests must be an array".to_owned())?;
    let mut active_pull_requests = Vec::new();
    for entry in arr {
        let item = entry
            .as_object()
            .ok_or_else(|| "each active_pull_requests entry must be an object".to_owned())?;
        let pr_str = item
            .get("pull_request")
            .and_then(Value::as_str)
            .ok_or_else(|| "active_pull_requests.pull_request must be OWNER/REPO#N".to_owned())?;
        let pull_request = IssueRef::parse(pr_str)
            .ok_or_else(|| format!("invalid active_pull_requests.pull_request {pr_str:?}"))?;
        let closes_arr = item
            .get("closes")
            .and_then(Value::as_array)
            .ok_or_else(|| "active_pull_requests.closes must be an array".to_owned())?;
        let mut closes = Vec::new();
        for close_val in closes_arr {
            let s = close_val
                .as_str()
                .ok_or_else(|| "active_pull_requests.closes item must be a string".to_owned())?;
            let parsed =
                IssueRef::parse(s).ok_or_else(|| format!("invalid closes reference {s:?}"))?;
            closes.push(parsed);
        }
        active_pull_requests.push(ActivePullRequestLink {
            pull_request,
            closes,
        });
    }
    Ok(active_pull_requests)
}

fn decode_baseline_capabilities(
    base_opt: Option<&Value>,
) -> Result<Vec<BaselineCapability>, String> {
    let Some(base_val) = base_opt else {
        return Ok(Vec::new());
    };
    let arr = base_val
        .as_array()
        .ok_or_else(|| "baseline_capabilities must be an array".to_owned())?;
    let mut baseline_capabilities = Vec::new();
    for entry in arr {
        let item = entry
            .as_object()
            .ok_or_else(|| "each baseline_capabilities entry must be an object".to_owned())?;
        let id = req_str(item, "id")?;
        let scope = req_str(item, "scope")?;
        let summary = req_str(item, "summary")?;
        let target = opt_str(item, "target")?;
        let version = opt_str(item, "version")?;
        let available = item
            .get("available")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let limitations = match item.get("limitations") {
            None => Vec::new(),
            Some(val) => val
                .as_array()
                .ok_or_else(|| "baseline_capabilities.limitations must be an array".to_owned())?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| "limitations item must be a string".to_owned())
                })
                .collect::<Result<Vec<_>, _>>()?,
        };
        let location = decode_baseline_location(item.get("location"), &id, &summary)?;
        baseline_capabilities.push(BaselineCapability {
            id,
            scope,
            summary,
            target,
            version,
            available,
            limitations,
            location,
        });
    }
    Ok(baseline_capabilities)
}

fn decode_baseline_location(
    loc_opt: Option<&Value>,
    id: &str,
    summary: &str,
) -> Result<EvidenceLocation, String> {
    let Some(loc_val) = loc_opt else {
        return Ok(EvidenceLocation {
            source: format!("baseline:{id}"),
            section: "baseline".to_owned(),
            line: None,
            excerpt: summary.to_owned(),
        });
    };
    let loc = loc_val
        .as_object()
        .ok_or_else(|| "baseline_capabilities.location must be an object".to_owned())?;
    let line = match loc.get("line") {
        None | Some(Value::Null) => None,
        Some(n) => Some(
            n.as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .filter(|v| *v >= 1)
                .ok_or_else(|| "location.line must be a positive integer".to_owned())?,
        ),
    };
    Ok(EvidenceLocation {
        source: req_str(loc, "source")?,
        section: req_str(loc, "section")?,
        line,
        excerpt: req_str(loc, "excerpt")?,
    })
}

fn decode_observation_gaps(
    gaps_opt: Option<&Value>,
) -> Result<Vec<ExternalObservationGap>, String> {
    let Some(gaps_val) = gaps_opt else {
        return Ok(Vec::new());
    };
    let arr = gaps_val
        .as_array()
        .ok_or_else(|| "observation_gaps must be an array".to_owned())?;
    let mut observation_gaps = Vec::new();
    for entry in arr {
        let item = entry
            .as_object()
            .ok_or_else(|| "each observation_gaps entry must be an object".to_owned())?;
        observation_gaps.push(ExternalObservationGap {
            id: req_str(item, "id")?,
            scope: req_str(item, "scope")?,
            reason: req_str(item, "reason")?,
        });
    }
    Ok(observation_gaps)
}

fn req_str(obj: &Map<String, Value>, key: &str) -> Result<String, String> {
    obj.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("missing non-empty string field {key}"))
}

fn opt_str(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("{key} must be a string or null")),
    }
}
