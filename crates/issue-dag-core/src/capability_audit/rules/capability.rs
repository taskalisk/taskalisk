//! Core prerequisite capability matching rule (`taskalisk/taskalisk#667`).
//!
//! Evaluates explicit prerequisite capability requirements on open backlog
//! consumers against baseline capability observations and existing backlog
//! issues, classifying each requirement into `satisfied`, `missing_edge`,
//! `no_known_provider`, `conflicting_evidence`, or `insufficient_information`
//! without fabricating placeholder issue IDs or overconnecting independent
//! siblings.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::capability_audit::evidence::{
    AuditedIssueProfile, RequiredCapabilitySpec, RequirementOrigin, SuppliedCapabilitySpec,
    capability_core, extract_runtime_profiles, format_target_label,
};
use crate::capability_audit::{
    AuditDetailValue, AvailabilityState, BaselineCapability, CAPABILITY_AUDIT_RULESET,
    CapabilityAuditContext, CapabilityCondition, CapabilityDisposition, CapabilityFinding,
    EvidenceLocation, ExternalObservationGap, ObservedReachability, ProposedCapabilityEdge,
    RejectedCandidate, RejectionKind, RuntimeProfile,
};
use crate::create_inventory::InventoryWorkState;
use crate::create_suggestions::{
    CorpusFrequency, DeliveryTarget, VerbStage, analyze_clause_tokens,
};
use crate::observation::{IssueState, Repo};
use crate::record::Kind;
use crate::reference::IssueRef;

use super::CapabilityAuditRule;

/// Rule ID when a required capability is satisfied by baseline or a reachable/completed provider.
pub const RULE_CAP_SATISFIED: &str = "CA-CAP-SATISFIED/1";

/// Rule ID when an existing open provider supplies a required capability without a `.blocked_by` path.
pub const RULE_CAP_MISSING_EDGE: &str = "CA-CAP-MISSING-EDGE/1";

/// Rule ID when explicit requirement evidence has no admissible provider across complete observations.
pub const RULE_CAP_NO_PROVIDER: &str = "CA-CAP-NO-PROVIDER/1";

/// Rule ID when requirement evidence conflicts with recorded reachability, cycles, or guarantees.
pub const RULE_CAP_CONFLICT: &str = "CA-CAP-CONFLICT/1";

/// Rule ID when incomplete coverage, unarchived external sources, or ambiguity prevent proof or refutation.
pub const RULE_CAP_INSUFFICIENT: &str = "CA-CAP-INSUFFICIENT/1";

/// Singleton instance of [`CoreCapabilityRule`].
pub const CORE_CAPABILITY_RULE: CoreCapabilityRule = CoreCapabilityRule;

/// Core `#667` prerequisite capability evaluator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoreCapabilityRule;

impl CapabilityAuditRule for CoreCapabilityRule {
    fn rule_family(&self) -> &'static str {
        "capability"
    }

    fn evaluate(&self, ctx: &CapabilityAuditContext<'_>, out: &mut Vec<CapabilityFinding>) {
        for consumer in ctx.issues() {
            if consumer.issue.state != IssueState::Open
                || consumer.issue.graph.kind == Some(Kind::Container)
            {
                continue;
            }
            evaluate_consumer(ctx, consumer, out);
        }
    }
}

fn evaluate_consumer(
    ctx: &CapabilityAuditContext<'_>,
    consumer: &AuditedIssueProfile,
    out: &mut Vec<CapabilityFinding>,
) {
    let has_explicit_prose_reqs = consumer.requirements.iter().any(|r| {
        matches!(
            r.origin,
            RequirementOrigin::PrerequisitesSection | RequirementOrigin::ExplicitDependencyClause
        )
    });

    let mut covered_providers: BTreeSet<IssueRef> = BTreeSet::new();

    // First evaluate prose and stage-consumption requirements.
    for req in &consumer.requirements {
        if req.origin == RequirementOrigin::DeclaredBlockedBy {
            continue;
        }
        // When an author wrote explicit `Prerequisites` or `requires ...` clauses,
        // do not synthesize extra stage-consumption requirements from the consumer's own title.
        if req.origin == RequirementOrigin::StageConsumption && has_explicit_prose_reqs {
            continue;
        }
        if let Some(finding) = evaluate_requirement(ctx, consumer, req) {
            if let Some(provider) = &finding.candidate_provider {
                covered_providers.insert(provider.clone());
            }
            for rej in &finding.rejected_candidates {
                covered_providers.insert(rej.issue.clone());
            }
            out.push(finding);
        }
    }

    // Then audit any declared `.blocked_by` edges not already covered by prose requirements.
    for req in &consumer.requirements {
        if req.origin != RequirementOrigin::DeclaredBlockedBy {
            continue;
        }
        if let Some(declared_ref) = &req.referenced_issue {
            let canonical_ref = ctx.graph().canonicalize_ref(declared_ref);
            if covered_providers.contains(&canonical_ref) {
                continue;
            }
            out.push(evaluate_declared_blocker(
                ctx,
                consumer,
                req,
                &canonical_ref,
            ));
        }
    }
}

#[derive(Clone, Debug)]
struct MatchedProvider<'a> {
    profile: &'a AuditedIssueProfile,
    location: EvidenceLocation,
    reachability: ObservedReachability,
    score: u32,
}

#[derive(Clone, Debug)]
struct ConflictWitness<'a> {
    profile: &'a AuditedIssueProfile,
    location: EvidenceLocation,
    reachability: ObservedReachability,
    mutual_prose: bool,
}

#[expect(
    clippy::too_many_lines,
    reason = "evaluates baseline matches, backlog candidates, condition rejections, reachability conflicts, observation gaps, and incomplete-coverage abstention in deterministic priority order"
)]
fn evaluate_requirement(
    ctx: &CapabilityAuditContext<'_>,
    consumer: &AuditedIssueProfile,
    req: &RequiredCapabilitySpec,
) -> Option<CapabilityFinding> {
    let scope = req
        .scope_hint
        .clone()
        .unwrap_or_else(|| ctx.repository().to_string());
    let target = format_target_label(&req.delivery_targets, &req.runtime_profiles);
    let mut budget_exhausted = false;
    let mut unavailable_baseline_loc: Option<EvidenceLocation> = None;

    // 1. Check baseline capability observations.
    for baseline in ctx.baseline_capabilities() {
        if !ctx.try_consume_comparison() {
            budget_exhausted = true;
            break;
        }
        if let Some(outcome) = match_baseline(req, baseline, ctx.frequencies()) {
            match outcome {
                BaselineMatch::Satisfied => {
                    return Some(build_finding(
                        RULE_CAP_SATISFIED,
                        consumer,
                        req,
                        CapabilityCondition {
                            scope: baseline.scope.clone(),
                            target,
                            version: req.version_pin.clone().or_else(|| baseline.version.clone()),
                            availability: AvailabilityState::Available,
                        },
                        None,
                        Some(baseline.location.clone()),
                        Vec::new(),
                        CapabilityDisposition::Satisfied,
                        ObservedReachability::None,
                        None,
                        format!(
                            "Verified baseline capability '{}' satisfies required prerequisite.",
                            baseline.id
                        ),
                        None,
                        detail_origin(req),
                    ));
                }
                BaselineMatch::ExplicitlyUnavailable => {
                    if unavailable_baseline_loc.is_none() {
                        unavailable_baseline_loc = Some(baseline.location.clone());
                    }
                }
            }
        }
    }

    // 2. Scan backlog issues as candidate providers.
    let mut satisfied_matches: Vec<MatchedProvider<'_>> = Vec::new();
    let mut missing_edge_matches: Vec<MatchedProvider<'_>> = Vec::new();
    let mut conflicts: Vec<ConflictWitness<'_>> = Vec::new();
    let mut rejected: Vec<RejectedCandidate> = Vec::new();
    let mut unverified_closed: Option<(&AuditedIssueProfile, EvidenceLocation)> = None;

    if !budget_exhausted {
        for candidate in ctx.issues() {
            if candidate.issue.id == consumer.issue.id
                || candidate.issue.graph.kind == Some(Kind::Container)
            {
                continue;
            }
            if has_exclusion_for(consumer, &candidate.issue.id) {
                continue;
            }
            if !ctx.try_consume_comparison() {
                budget_exhausted = true;
                break;
            }

            let Some((match_bps, supply)) =
                match_candidate_supply(req, candidate, ctx.frequencies())
            else {
                continue;
            };

            // Condition 1: Closed declined or closed unavailable.
            if candidate.issue.work_state == InventoryWorkState::Declined {
                rejected.push(RejectedCandidate {
                    issue: candidate.issue.id.clone(),
                    work_state: candidate.issue.work_state,
                    rejection_kind: RejectionKind::ProviderDeclined,
                    reason: format!(
                        "{} was closed as {} and does not deliver the capability.",
                        candidate.issue.id,
                        candidate
                            .issue
                            .state_reason
                            .as_deref()
                            .unwrap_or("not_planned")
                    ),
                    location: supply.location.clone(),
                });
                continue;
            }
            if candidate.issue.state == IssueState::Closed && candidate.provider_unavailable {
                let loc = candidate
                    .unavailable_location
                    .clone()
                    .unwrap_or_else(|| supply.location.clone());
                rejected.push(RejectedCandidate {
                    issue: candidate.issue.id.clone(),
                    work_state: candidate.issue.work_state,
                    rejection_kind: RejectionKind::ProviderUnavailable,
                    reason: format!(
                        "{} is closed while explicit evidence marks the capability unavailable.",
                        candidate.issue.id
                    ),
                    location: loc,
                });
                continue;
            }

            // Condition 2: Delivery target (`demo` vs `client`).
            if requires_client_only(&req.delivery_targets)
                && supplies_demo_only(&supply.delivery_targets, &candidate.delivery_targets)
            {
                rejected.push(RejectedCandidate {
                    issue: candidate.issue.id.clone(),
                    work_state: candidate.issue.work_state,
                    rejection_kind: RejectionKind::DemoOnly,
                    reason: format!(
                        "{} covers only a demo/prototype target, while {} requires client/production delivery.",
                        candidate.issue.id, consumer.issue.id
                    ),
                    location: supply.location.clone(),
                });
                continue;
            }

            // Condition 3: Runtime profile (`macos` vs `linux`, `browser` vs `native`, ...).
            let cand_runtimes = if supply.runtime_profiles.is_empty() {
                &candidate.runtime_profiles
            } else {
                &supply.runtime_profiles
            };
            if !req.runtime_profiles.is_empty()
                && !cand_runtimes.is_empty()
                && req.runtime_profiles.is_disjoint(cand_runtimes)
            {
                let req_rt = format_target_label(&BTreeSet::new(), &req.runtime_profiles);
                let cand_rt = format_target_label(&BTreeSet::new(), cand_runtimes);
                rejected.push(RejectedCandidate {
                    issue: candidate.issue.id.clone(),
                    work_state: candidate.issue.work_state,
                    rejection_kind: RejectionKind::RuntimeProfileMismatch,
                    reason: format!(
                        "{} requires runtime profile '{req_rt}', while {} only supplies '{cand_rt}'.",
                        consumer.issue.id, candidate.issue.id
                    ),
                    location: supply.location.clone(),
                });
                continue;
            }

            // Condition 4: Explicit version pin mismatch.
            let cand_ver = supply
                .version_pin
                .as_ref()
                .or(candidate.version_pin.as_ref());
            if let (Some(req_v), Some(cv)) = (&req.version_pin, cand_ver)
                && !versions_compatible(req_v, cv)
            {
                rejected.push(RejectedCandidate {
                    issue: candidate.issue.id.clone(),
                    work_state: candidate.issue.work_state,
                    rejection_kind: RejectionKind::VersionMismatch,
                    reason: format!(
                        "{} requires version '{req_v}', while {} supplies '{cv}'.",
                        consumer.issue.id, candidate.issue.id
                    ),
                    location: supply.location.clone(),
                });
                continue;
            }

            // Condition 5: Closed with unspecified state_reason (neither completed nor declined).
            if candidate.issue.work_state == InventoryWorkState::Closed {
                if unverified_closed.is_none() {
                    unverified_closed = Some((candidate, supply.location.clone()));
                }
                continue;
            }

            // Condition 6: Graph reachability and cycle/direction conflicts.
            let reach = ctx.observed_reachability(&candidate.issue.id, &consumer.issue.id);
            let mutual =
                candidate_mutually_requires_consumer(candidate, consumer, ctx.frequencies());
            if reach == ObservedReachability::Reverse || mutual {
                conflicts.push(ConflictWitness {
                    profile: candidate,
                    location: supply.location.clone(),
                    reachability: reach,
                    mutual_prose: mutual,
                });
                continue;
            }

            if candidate.issue.work_state == InventoryWorkState::Completed {
                satisfied_matches.push(MatchedProvider {
                    profile: candidate,
                    location: supply.location.clone(),
                    reachability: reach,
                    score: match_bps,
                });
            } else if candidate.issue.state == IssueState::Open {
                if matches!(
                    reach,
                    ObservedReachability::Direct | ObservedReachability::Transitive
                ) {
                    satisfied_matches.push(MatchedProvider {
                        profile: candidate,
                        location: supply.location.clone(),
                        reachability: reach,
                        score: match_bps,
                    });
                } else {
                    missing_edge_matches.push(MatchedProvider {
                        profile: candidate,
                        location: supply.location.clone(),
                        reachability: ObservedReachability::None,
                        score: match_bps,
                    });
                }
            }
        }
    }

    rejected.sort_by(|a, b| a.issue.cmp(&b.issue));

    // Priority 1: Satisfied by completed or already-reachable compatible provider.
    if !satisfied_matches.is_empty() {
        satisfied_matches.sort_by(|a, b| {
            (Reverse(a.score), &a.profile.issue.id).cmp(&(Reverse(b.score), &b.profile.issue.id))
        });
        let best = &satisfied_matches[0];
        let availability = if best.profile.issue.work_state == InventoryWorkState::Completed {
            AvailabilityState::Available
        } else {
            AvailabilityState::PlannedOpen
        };
        let reason = if best.profile.issue.work_state == InventoryWorkState::Completed {
            format!(
                "Completed provider {} supplies the required capability with matching target and version.",
                best.profile.issue.id
            )
        } else {
            format!(
                "Open provider {} is already {} reachable from {} via recorded .blocked_by edges.",
                best.profile.issue.id,
                best.reachability.as_str(),
                consumer.issue.id
            )
        };
        return Some(build_finding(
            RULE_CAP_SATISFIED,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target,
                version: req
                    .version_pin
                    .clone()
                    .or_else(|| best.profile.version_pin.clone()),
                availability,
            },
            Some(best.profile.issue.id.clone()),
            Some(best.location.clone()),
            rejected,
            CapabilityDisposition::Satisfied,
            best.reachability,
            None,
            reason,
            None,
            detail_origin(req),
        ));
    }

    // Priority 2: Conflicting evidence (reverse reachability / cycle).
    if let Some(conflict) = conflicts.first() {
        let reason = if conflict.reachability == ObservedReachability::Reverse {
            format!(
                "{} requires capability supplied by {}, which conflicts with recorded reverse .blocked_by reachability ({} ->* {}) and would close a cycle.",
                consumer.issue.id,
                conflict.profile.issue.id,
                consumer.issue.id,
                conflict.profile.issue.id
            )
        } else {
            format!(
                "{} and {} mutually require each other's outcomes; split the shared prerequisite into an upstream task.",
                consumer.issue.id, conflict.profile.issue.id
            )
        };
        let mut details = detail_origin(req);
        details.insert(
            "mutual_prose_cycle".to_owned(),
            AuditDetailValue::Bool(conflict.mutual_prose),
        );
        return Some(build_finding(
            RULE_CAP_CONFLICT,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target,
                version: req.version_pin.clone(),
                availability: AvailabilityState::PlannedOpen,
            },
            Some(conflict.profile.issue.id.clone()),
            Some(conflict.location.clone()),
            rejected,
            CapabilityDisposition::ConflictingEvidence,
            conflict.reachability,
            None,
            reason,
            None,
            details,
        ));
    }

    // Priority 3: Missing edge to an existing open compatible provider.
    if !missing_edge_matches.is_empty() {
        missing_edge_matches.sort_by(|a, b| {
            (Reverse(a.score), &a.profile.issue.id).cmp(&(Reverse(b.score), &b.profile.issue.id))
        });
        let best = &missing_edge_matches[0];
        let can_propose = consumer.issue.modeled
            && best.profile.issue.modeled
            && !ctx.graph().is_in_invalid_region(&consumer.issue.id)
            && !ctx.graph().is_in_invalid_region(&best.profile.issue.id);
        let proposed_edge = can_propose.then(|| ProposedCapabilityEdge {
            blocker: best.profile.issue.id.clone(),
            dependent: consumer.issue.id.clone(),
            edit: format!(
                "{}.blocked_by += {}",
                consumer.issue.id, best.profile.issue.id
            ),
        });
        return Some(build_finding(
            RULE_CAP_MISSING_EDGE,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target,
                version: req
                    .version_pin
                    .clone()
                    .or_else(|| best.profile.version_pin.clone()),
                availability: AvailabilityState::PlannedOpen,
            },
            Some(best.profile.issue.id.clone()),
            Some(best.location.clone()),
            rejected,
            CapabilityDisposition::MissingEdge,
            ObservedReachability::None,
            proposed_edge,
            format!(
                "Existing open issue {} supplies the required capability with compatible target and version, and is not reachable from {} in recorded .blocked_by edges.",
                best.profile.issue.id, consumer.issue.id
            ),
            None,
            detail_origin(req),
        ));
    }

    // Stage-consumption-only heuristics with no explicit prerequisite prose never infer
    // a missing provider from silence alone (#667 Acceptance 2 & 4).
    if req.origin == RequirementOrigin::StageConsumption {
        return None;
    }

    // Priority 4: Closed issue with unverified close reason (`state_reason == None`).
    if let Some((closed_cand, loc)) = unverified_closed {
        return Some(build_finding(
            RULE_CAP_INSUFFICIENT,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target: target.clone(),
                version: req.version_pin.clone(),
                availability: AvailabilityState::Unverified,
            },
            Some(closed_cand.issue.id.clone()),
            Some(loc),
            rejected,
            CapabilityDisposition::InsufficientInformation,
            ctx.observed_reachability(&closed_cand.issue.id, &consumer.issue.id),
            None,
            format!(
                "{} is closed without a verified 'completed' state_reason or baseline witness.",
                closed_cand.issue.id
            ),
            Some(format!(
                "Verify on the default branch whether closed issue {} actually delivered '{}' for target '{target}'.",
                closed_cand.issue.id, req.summary
            )),
            detail_origin(req),
        ));
    }

    // Priority 5: Explicit external observation gap matching the required scope/tokens.
    if let Some(gap) = find_matching_gap(req, ctx.observation_gaps()) {
        return Some(build_finding(
            RULE_CAP_INSUFFICIENT,
            consumer,
            req,
            CapabilityCondition {
                scope: gap.scope.clone(),
                target: target.clone(),
                version: req.version_pin.clone(),
                availability: AvailabilityState::Unverified,
            },
            None,
            None,
            rejected,
            CapabilityDisposition::InsufficientInformation,
            ObservedReachability::None,
            None,
            format!(
                "External contract observation gap '{}' prevents verifying '{}': {}",
                gap.id, gap.scope, gap.reason
            ),
            Some(format!(
                "Inspect upstream '{}' source or contract observations to verify whether '{}' holds for target '{target}'.",
                gap.scope, req.summary
            )),
            detail_origin(req),
        ));
    }

    // Priority 6: Incomplete inventory coverage or exhausted comparison bound -> abstain!
    if !ctx.inventory_complete() || budget_exhausted || ctx.comparison_limit_reached() {
        let why = if budget_exhausted || ctx.comparison_limit_reached() {
            "the pairwise comparison budget was reached before checking every backlog issue"
        } else {
            "the issue inventory scan is incomplete"
        };
        return Some(build_finding(
            RULE_CAP_INSUFFICIENT,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target: target.clone(),
                version: req.version_pin.clone(),
                availability: AvailabilityState::Unverified,
            },
            None,
            rejected.first().map(|r| r.location.clone()),
            rejected,
            CapabilityDisposition::InsufficientInformation,
            ObservedReachability::None,
            None,
            format!(
                "Cannot prove or refute availability of '{}' because {why}.",
                req.summary
            ),
            Some(format!(
                "Complete the repository issue scan or raise --max-pages / --max-comparisons to verify whether an unobserved issue supplies '{}' (target '{target}').",
                req.summary
            )),
            detail_origin(req),
        ));
    }

    // Priority 7: Complete coverage, explicit requirement evidence, zero admissible providers -> NoKnownProvider!
    let availability = if !rejected.is_empty()
        && rejected
            .iter()
            .all(|r| r.rejection_kind == RejectionKind::ProviderDeclined)
    {
        AvailabilityState::Declined
    } else {
        AvailabilityState::Unavailable
    };
    let witness_loc = rejected
        .first()
        .map(|r| r.location.clone())
        .or(unavailable_baseline_loc);
    let reason = rejected.first().map_or_else(
        || {
            format!(
                "No baseline capability or existing backlog issue supplies '{}' (scope '{scope}', target '{target}') across the complete inventory.",
                req.summary
            )
        },
        |first_rej| {
            format!(
                "No admissible provider satisfies '{}': {}",
                req.summary, first_rej.reason
            )
        },
    );

    Some(build_finding(
        RULE_CAP_NO_PROVIDER,
        consumer,
        req,
        CapabilityCondition {
            scope,
            target,
            version: req.version_pin.clone(),
            availability,
        },
        None,
        witness_loc,
        rejected,
        CapabilityDisposition::NoKnownProvider,
        ObservedReachability::None,
        None,
        reason,
        None,
        detail_origin(req),
    ))
}

#[expect(
    clippy::too_many_lines,
    reason = "evaluates missing, cyclic, declined, closed-unavailable, unverified-closed, and valid declared .blocked_by targets in one place"
)]
fn evaluate_declared_blocker(
    ctx: &CapabilityAuditContext<'_>,
    consumer: &AuditedIssueProfile,
    req: &RequiredCapabilitySpec,
    canonical_blocker: &IssueRef,
) -> CapabilityFinding {
    let scope = req
        .scope_hint
        .clone()
        .unwrap_or_else(|| ctx.repository().to_string());
    let target = format_target_label(&req.delivery_targets, &req.runtime_profiles);

    let Some(provider) = ctx.issue_by_ref(canonical_blocker) else {
        if Repo::of(canonical_blocker) != *ctx.repository() || !ctx.inventory_complete() {
            return build_finding(
                RULE_CAP_INSUFFICIENT,
                consumer,
                req,
                CapabilityCondition {
                    scope,
                    target,
                    version: req.version_pin.clone(),
                    availability: AvailabilityState::Unverified,
                },
                None,
                None,
                Vec::new(),
                CapabilityDisposition::InsufficientInformation,
                ObservedReachability::Direct,
                None,
                format!(
                    "Declared blocker {canonical_blocker} is outside the observed inventory; its capability delivery cannot be verified locally."
                ),
                Some(format!(
                    "Inspect {canonical_blocker} to verify its state, close reason, and whether it delivers the capability required by {}.",
                    consumer.issue.id
                )),
                detail_origin(req),
            );
        }
        return build_finding(
            RULE_CAP_NO_PROVIDER,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target,
                version: req.version_pin.clone(),
                availability: AvailabilityState::Unavailable,
            },
            None,
            None,
            Vec::new(),
            CapabilityDisposition::NoKnownProvider,
            ObservedReachability::Direct,
            None,
            format!(
                "Declared blocker {canonical_blocker} does not exist in the complete repository inventory."
            ),
            None,
            detail_origin(req),
        );
    };

    let prov_loc = provider_primary_location(provider);

    if ctx.graph().reaches(&consumer.issue.id, &provider.issue.id) {
        return build_finding(
            RULE_CAP_CONFLICT,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target,
                version: req.version_pin.clone(),
                availability: AvailabilityState::PlannedOpen,
            },
            Some(provider.issue.id.clone()),
            Some(prov_loc),
            Vec::new(),
            CapabilityDisposition::ConflictingEvidence,
            ObservedReachability::Reverse,
            None,
            format!(
                "Declared .blocked_by edge between {} and {} participates in a cycle.",
                consumer.issue.id, provider.issue.id
            ),
            None,
            detail_origin(req),
        );
    }

    if provider.issue.work_state == InventoryWorkState::Declined {
        let rej = RejectedCandidate {
            issue: provider.issue.id.clone(),
            work_state: provider.issue.work_state,
            rejection_kind: RejectionKind::ProviderDeclined,
            reason: format!(
                "Declared blocker {} was closed as {} without delivering the prerequisite.",
                provider.issue.id,
                provider
                    .issue
                    .state_reason
                    .as_deref()
                    .unwrap_or("not_planned")
            ),
            location: prov_loc.clone(),
        };
        return build_finding(
            RULE_CAP_NO_PROVIDER,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target,
                version: req.version_pin.clone(),
                availability: AvailabilityState::Declined,
            },
            None,
            Some(prov_loc),
            vec![rej],
            CapabilityDisposition::NoKnownProvider,
            ObservedReachability::Direct,
            None,
            format!(
                "Declared blocker {} was closed as not_planned/duplicate and leaves {} without an available provider.",
                provider.issue.id, consumer.issue.id
            ),
            None,
            detail_origin(req),
        );
    }

    if provider.issue.state == IssueState::Closed && provider.provider_unavailable {
        let unavail_loc = provider.unavailable_location.clone().unwrap_or(prov_loc);
        let rej = RejectedCandidate {
            issue: provider.issue.id.clone(),
            work_state: provider.issue.work_state,
            rejection_kind: RejectionKind::ProviderUnavailable,
            reason: format!(
                "Declared blocker {} is closed while explicit evidence marks its capability unavailable.",
                provider.issue.id
            ),
            location: unavail_loc.clone(),
        };
        return build_finding(
            RULE_CAP_NO_PROVIDER,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target,
                version: req.version_pin.clone(),
                availability: AvailabilityState::Unavailable,
            },
            None,
            Some(unavail_loc),
            vec![rej],
            CapabilityDisposition::NoKnownProvider,
            ObservedReachability::Direct,
            None,
            format!(
                "Declared blocker {} closed without delivering an available capability.",
                provider.issue.id
            ),
            None,
            detail_origin(req),
        );
    }

    if provider.issue.work_state == InventoryWorkState::Closed {
        return build_finding(
            RULE_CAP_INSUFFICIENT,
            consumer,
            req,
            CapabilityCondition {
                scope,
                target,
                version: req.version_pin.clone(),
                availability: AvailabilityState::Unverified,
            },
            Some(provider.issue.id.clone()),
            Some(prov_loc),
            Vec::new(),
            CapabilityDisposition::InsufficientInformation,
            ObservedReachability::Direct,
            None,
            format!(
                "Declared blocker {} is closed without a verified 'completed' state_reason.",
                provider.issue.id
            ),
            Some(format!(
                "Verify whether closed blocker {} delivered the prerequisite required by {}.",
                provider.issue.id, consumer.issue.id
            )),
            detail_origin(req),
        );
    }

    let availability = if provider.issue.work_state == InventoryWorkState::Completed {
        AvailabilityState::Available
    } else {
        AvailabilityState::PlannedOpen
    };
    build_finding(
        RULE_CAP_SATISFIED,
        consumer,
        req,
        CapabilityCondition {
            scope,
            target,
            version: req
                .version_pin
                .clone()
                .or_else(|| provider.version_pin.clone()),
            availability,
        },
        Some(provider.issue.id.clone()),
        Some(prov_loc),
        Vec::new(),
        CapabilityDisposition::Satisfied,
        ObservedReachability::Direct,
        None,
        format!(
            "Declared prerequisite {} is recorded and {}.",
            provider.issue.id,
            availability.as_str()
        ),
        None,
        detail_origin(req),
    )
}

enum BaselineMatch {
    Satisfied,
    ExplicitlyUnavailable,
}

fn match_baseline(
    req: &RequiredCapabilitySpec,
    baseline: &BaselineCapability,
    frequencies: &CorpusFrequency,
) -> Option<BaselineMatch> {
    let base_tokens = analyze_clause_tokens(&baseline.summary);
    let base_core = capability_core(&base_tokens.constructive);
    let shared: BTreeSet<String> = req.core_tokens.intersection(&base_core).cloned().collect();
    let cov_req = weighted_coverage_bps(&shared, &req.core_tokens, frequencies);
    let cov_base = weighted_coverage_bps(&shared, &base_core, frequencies);

    let id_match = !req.identifiers.is_empty()
        && req
            .identifiers
            .iter()
            .any(|id| baseline.summary.to_ascii_lowercase().contains(id));

    if !(id_match || (shared.len() >= 2 && (cov_req >= 5_000 || cov_base >= 5_500))) {
        return None;
    }

    if !baseline.available {
        return Some(BaselineMatch::ExplicitlyUnavailable);
    }

    let mut base_delivery = base_tokens.targets;
    let mut base_runtimes = extract_runtime_profiles(&baseline.summary);
    if let Some(target_raw) = &baseline.target {
        base_delivery.extend(analyze_clause_tokens(target_raw).targets);
        base_runtimes.extend(extract_runtime_profiles(target_raw));
    }

    if requires_client_only(&req.delivery_targets)
        && base_delivery == BTreeSet::from([DeliveryTarget::DemoOrPrototype])
    {
        return None;
    }
    if !req.runtime_profiles.is_empty()
        && !base_runtimes.is_empty()
        && req.runtime_profiles.is_disjoint(&base_runtimes)
    {
        return None;
    }
    if let (Some(req_v), Some(base_v)) = (&req.version_pin, &baseline.version)
        && !versions_compatible(req_v, base_v)
    {
        return None;
    }

    Some(BaselineMatch::Satisfied)
}

fn match_candidate_supply<'a>(
    req: &RequiredCapabilitySpec,
    candidate: &'a AuditedIssueProfile,
    frequencies: &CorpusFrequency,
) -> Option<(u32, &'a SuppliedCapabilitySpec)> {
    if let Some(ref_id) = &req.referenced_issue
        && (candidate.known_ids.canonical.as_ref() == Some(ref_id)
            || candidate.known_ids.authored.as_ref() == Some(ref_id))
    {
        return candidate.supplies.first().map(|s| (9_800, s));
    }

    if req.core_tokens.len() < 2 && req.identifiers.is_empty() {
        return None;
    }

    // A pure verification/test task does not supply an implementation capability
    // unless the requirement explicitly asks for tests/benchmarks.
    if candidate.evidence.primary_stage == VerbStage::Verify
        && !requires_verification(&req.core_tokens)
    {
        return None;
    }

    let mut best: Option<(u32, &'a SuppliedCapabilitySpec)> = None;
    for supply in &candidate.supplies {
        let id_hit =
            !req.identifiers.is_empty() && !req.identifiers.is_disjoint(&supply.identifiers);
        let shared: BTreeSet<String> = req
            .core_tokens
            .intersection(&supply.core_tokens)
            .filter(|tok| !candidate.evidence.negated_tokens.contains(*tok))
            .cloned()
            .collect();
        if !id_hit && shared.len() < 2 {
            continue;
        }
        let cov_supply = weighted_coverage_bps(&shared, &supply.core_tokens, frequencies);
        let cov_req = weighted_coverage_bps(&shared, &req.core_tokens, frequencies);
        let score = if id_hit {
            u32::midpoint(cov_supply, cov_req).max(7_500)
        } else {
            u32::midpoint(cov_supply, cov_req)
        };
        let matches_threshold = id_hit
            || (cov_supply >= 5_200 && cov_req >= 4_500 && score >= 5_200)
            || (shared.len() >= 3 && cov_req >= 7_500);
        if matches_threshold && best.as_ref().is_none_or(|(prev, _)| score > *prev) {
            best = Some((score, supply));
        }
    }
    best
}

fn candidate_mutually_requires_consumer(
    candidate: &AuditedIssueProfile,
    consumer: &AuditedIssueProfile,
    frequencies: &CorpusFrequency,
) -> bool {
    for cand_req in &candidate.requirements {
        if cand_req.origin == RequirementOrigin::StageConsumption {
            continue;
        }
        if match_candidate_supply(cand_req, consumer, frequencies).is_some() {
            return true;
        }
    }
    false
}

fn has_exclusion_for(consumer: &AuditedIssueProfile, target: &IssueRef) -> bool {
    consumer.evidence.explicit_references.iter().any(|r| {
        r.role == crate::create_suggestions::ReferenceRole::Exclusion && &r.target == target
    })
}

fn find_matching_gap<'a>(
    req: &RequiredCapabilitySpec,
    gaps: &'a [ExternalObservationGap],
) -> Option<&'a ExternalObservationGap> {
    for gap in gaps {
        let gap_lower = gap.scope.to_ascii_lowercase();
        if let Some(hint) = &req.scope_hint
            && (gap_lower.contains(&hint.to_ascii_lowercase())
                || hint.to_ascii_lowercase().contains(&gap_lower))
        {
            return Some(gap);
        }
        let gap_core = capability_core(&analyze_clause_tokens(&gap.scope).constructive);
        if !gap_core.is_empty() && req.core_tokens.intersection(&gap_core).count() >= 1 {
            return Some(gap);
        }
    }
    None
}

fn requires_client_only(targets: &BTreeSet<DeliveryTarget>) -> bool {
    targets.contains(&DeliveryTarget::ClientOrDistribution)
        && !targets.contains(&DeliveryTarget::DemoOrPrototype)
}

fn supplies_demo_only(
    clause_targets: &BTreeSet<DeliveryTarget>,
    issue_targets: &BTreeSet<DeliveryTarget>,
) -> bool {
    let effective = if clause_targets.is_empty() {
        issue_targets
    } else {
        clause_targets
    };
    effective.contains(&DeliveryTarget::DemoOrPrototype)
        && !effective.contains(&DeliveryTarget::ClientOrDistribution)
}

fn requires_verification(tokens: &BTreeSet<String>) -> bool {
    tokens.contains("test")
        || tokens.contains("suit")
        || tokens.contains("conform")
        || tokens.contains("benchmark")
        || tokens.contains("fuzz")
}

fn versions_compatible(required: &str, supplied: &str) -> bool {
    let r = required.trim_start_matches('v').to_ascii_lowercase();
    let s = supplied.trim_start_matches('v').to_ascii_lowercase();
    r == s || s.starts_with(&r) || r.starts_with(&s)
}

fn weighted_coverage_bps(
    shared: &BTreeSet<String>,
    reference: &BTreeSet<String>,
    frequencies: &CorpusFrequency,
) -> u32 {
    if reference.is_empty() {
        return 0;
    }
    let mut num = 0u64;
    let mut den = 0u64;
    for tok in reference {
        let weight = u64::from(frequencies.token_weight(tok));
        den = den.saturating_add(weight);
        if shared.contains(tok) {
            num = num.saturating_add(weight);
        }
    }
    if den == 0 {
        return 0;
    }
    u32::try_from(num.saturating_mul(10_000) / den).unwrap_or(10_000)
}

fn provider_primary_location(provider: &AuditedIssueProfile) -> EvidenceLocation {
    provider.supplies.first().map_or_else(
        || EvidenceLocation {
            source: format!("issue:{}", provider.issue.id),
            section: "Title".to_owned(),
            line: Some(1),
            excerpt: provider.issue.title.clone(),
        },
        |s| s.location.clone(),
    )
}

fn detail_origin(req: &RequiredCapabilitySpec) -> BTreeMap<String, AuditDetailValue> {
    let mut map = BTreeMap::new();
    map.insert(
        "requirement_origin".to_owned(),
        AuditDetailValue::Text(req.origin.as_str().to_owned()),
    );
    let runtimes: Vec<AuditDetailValue> = req
        .runtime_profiles
        .iter()
        .copied()
        .map(RuntimeProfile::as_str)
        .map(|s| AuditDetailValue::Text(s.to_owned()))
        .collect();
    map.insert(
        "required_runtime_profiles".to_owned(),
        AuditDetailValue::List(runtimes),
    );
    map
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal constructor populates every required CapabilityFinding field explicitly"
)]
fn build_finding(
    rule_id: &str,
    consumer: &AuditedIssueProfile,
    req: &RequiredCapabilitySpec,
    condition: CapabilityCondition,
    candidate_provider: Option<IssueRef>,
    provider_location: Option<EvidenceLocation>,
    rejected_candidates: Vec<RejectedCandidate>,
    disposition: CapabilityDisposition,
    observed_reachability: ObservedReachability,
    proposed_edge: Option<ProposedCapabilityEdge>,
    reason: String,
    verification_question: Option<String>,
    details: BTreeMap<String, AuditDetailValue>,
) -> CapabilityFinding {
    CapabilityFinding {
        rule_set: CAPABILITY_AUDIT_RULESET,
        rule_id: rule_id.to_owned(),
        consumer: consumer.issue.id.clone(),
        consumer_work_state: consumer.issue.work_state,
        consumer_in_apparent_frontier: consumer.in_apparent_frontier,
        consumer_active_prs: consumer.active_prs.clone(),
        required_capability: req.summary.clone(),
        condition,
        consumer_location: req.location.clone(),
        candidate_provider,
        provider_location,
        rejected_candidates,
        disposition,
        observed_reachability,
        proposed_edge,
        reason,
        verification_question,
        details,
    }
}
