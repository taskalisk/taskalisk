//! Deterministic pairwise duplicate, directional dependency, and ambiguity
//! matcher (`taskalisk/taskalisk#664`).
//!
//! This module owns comparing two [`IssueEvidenceProfile`] values without I/O,
//! network access, or external models. It is exposed for reuse by downstream
//! backlog-wide prerequisite audits (`taskalisk/taskalisk#667`).

use std::collections::BTreeSet;

use crate::reference::IssueRef;

use super::evidence::{CapabilityClause, IssueEvidenceProfile, ReferenceRole};
use super::tokens::CorpusFrequency;
use super::{
    FieldEvidence, MatchRuleId, MatchedFields, SectionField, UncertaintyLevel, UncoveredItem,
    VerbStage,
};

/// Result of comparing two issue evidence profiles (`left` vs `right`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairRelation {
    /// No duplicate, prerequisite, dependent, or coupled-contract relation met evidence thresholds.
    Unrelated,
    /// `left` and `right` promise the same primary outcome.
    Duplicate(DuplicateMatch),
    /// `left` supplies a capability or prerequisite required by `right` (`left -> right`).
    LeftPrecedesRight(DirectionalMatch),
    /// `right` supplies a capability or prerequisite required by `left` (`right -> left`).
    RightPrecedesLeft(DirectionalMatch),
    /// `left` and `right` couple on shared contracts or conflicting directional signals; abstain.
    Ambiguous(AmbiguousMatch),
}

/// Evidence for a duplicate outcome match between `left` (draft) and `right` (existing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateMatch {
    /// Rule identifier (`MatchRuleId::DuplicateOutcome`).
    pub rule_id: MatchRuleId,
    /// Deterministic score in basis points (`0..=10_000`).
    pub score: u32,
    /// Confidence uncertainty (`Low`, `Medium`, or `High`).
    pub uncertainty: UncertaintyLevel,
    /// Matched fields and bounded clause snippets (`draft` = `left`, `existing` = `right`).
    pub matched_fields: MatchedFields,
    /// Checkable `Acceptance` / `Scope` items on `left` not covered by `right`.
    pub uncovered_left: Vec<UncoveredItem>,
}

/// Evidence for a directed producer -> consumer dependency match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectionalMatch {
    /// Rule that established the producer -> consumer direction.
    pub rule_id: MatchRuleId,
    /// Deterministic score in basis points (`0..=10_000`).
    pub score: u32,
    /// Confidence uncertainty (`Low`, `Medium`, or `High`).
    pub uncertainty: UncertaintyLevel,
    /// Matched fields and bounded snippets (`draft` = `left`, `existing` = `right`).
    pub matched_fields: MatchedFields,
}

/// Evidence for an explicit directional abstention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmbiguousMatch {
    /// Rule explaining why direction was withheld.
    pub rule_id: MatchRuleId,
    /// Deterministic coupling score in basis points (`0..=10_000`).
    pub score: u32,
    /// Matched fields and bounded snippets (`draft` = `left`, `existing` = `right`).
    pub matched_fields: MatchedFields,
}

/// Identities known for one side of a comparison (canonical ID plus optional
/// historical `stale_id` spelling).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownIssueIds {
    /// Canonical repository issue reference, when the issue already exists.
    pub canonical: Option<IssueRef>,
    /// Historical authored `.id` when `frontmatter == stale_id` with matching issue number.
    pub authored: Option<IssueRef>,
}

impl KnownIssueIds {
    fn matches(&self, target: &IssueRef) -> bool {
        self.canonical.as_ref() == Some(target) || self.authored.as_ref() == Some(target)
    }
}

/// Compare `left` (for example, a proposed draft) against `right` (an existing
/// issue) using normalized prose, contract identifiers, and explicit prose
/// references.
#[must_use]
pub fn compare_pair_direction(
    left: &IssueEvidenceProfile,
    left_ids: &KnownIssueIds,
    right: &IssueEvidenceProfile,
    right_ids: &KnownIssueIds,
    frequencies: &CorpusFrequency,
) -> PairRelation {
    if has_only_exclusion_reference(left, right_ids)
        || has_only_exclusion_reference(right, left_ids)
    {
        return PairRelation::Unrelated;
    }

    let polarity_conflict = has_polarity_conflict(left, right);
    let target_conflict = has_conflicting_delivery_targets(left, right);
    let coupled_ambiguous = evaluate_coupled_contract_ambiguity(left, right);

    // Evaluate directional evidence in both directions first so pipeline stages
    // and bidirectional conflicts take precedence properly.
    let right_to_left = evaluate_directed(
        right,
        right_ids,
        left,
        left_ids,
        frequencies,
        target_conflict,
        true,
    );
    let left_to_right = evaluate_directed(
        left,
        left_ids,
        right,
        right_ids,
        frequencies,
        target_conflict,
        false,
    );

    match (right_to_left, left_to_right) {
        (Some(rl), Some(lr)) => {
            return PairRelation::Ambiguous(AmbiguousMatch {
                rule_id: MatchRuleId::ConflictingDirectionAmbiguous,
                score: rl.score.max(lr.score),
                matched_fields: merge_matched_fields(&rl.matched_fields, &lr.matched_fields),
            });
        }
        (Some(rl), None) => return PairRelation::RightPrecedesLeft(rl),
        (None, Some(lr)) => return PairRelation::LeftPrecedesRight(lr),
        (None, None) => {}
    }

    // Coupled peer interfaces (for example, broker vs worker on a shared wire
    // protocol) abstain rather than collapsing into false duplicates.
    if let Some(ambiguous) = coupled_ambiguous {
        return PairRelation::Ambiguous(ambiguous);
    }

    if !polarity_conflict
        && !target_conflict
        && let Some(duplicate) = evaluate_duplicate(left, right, frequencies)
    {
        return PairRelation::Duplicate(duplicate);
    }

    PairRelation::Unrelated
}

fn has_only_exclusion_reference(source: &IssueEvidenceProfile, target_ids: &KnownIssueIds) -> bool {
    let mut saw_exclusion = false;
    let mut saw_positive = false;
    for reference in &source.explicit_references {
        if target_ids.matches(&reference.target) {
            match reference.role {
                ReferenceRole::Exclusion => saw_exclusion = true,
                ReferenceRole::Prerequisite
                | ReferenceRole::Dependent
                | ReferenceRole::FrontmatterBlockedBy
                | ReferenceRole::Context => saw_positive = true,
            }
        }
    }
    saw_exclusion && !saw_positive
}

fn has_polarity_conflict(left: &IssueEvidenceProfile, right: &IssueEvidenceProfile) -> bool {
    let left_negated_by_right = left
        .primary_outcome_tokens
        .intersection(&right.negated_tokens)
        .count();
    let right_negated_by_left = right
        .primary_outcome_tokens
        .intersection(&left.negated_tokens)
        .count();
    left_negated_by_right >= 2 || right_negated_by_left >= 2
}

fn has_conflicting_delivery_targets(
    left: &IssueEvidenceProfile,
    right: &IssueEvidenceProfile,
) -> bool {
    !left.delivery_targets.is_empty()
        && !right.delivery_targets.is_empty()
        && left.delivery_targets.is_disjoint(&right.delivery_targets)
}

fn evaluate_coupled_contract_ambiguity(
    left: &IssueEvidenceProfile,
    right: &IssueEvidenceProfile,
) -> Option<AmbiguousMatch> {
    let shared_contracts: BTreeSet<&String> = left
        .contract_identifiers
        .intersection(&right.contract_identifiers)
        .collect();
    if shared_contracts.is_empty() {
        return None;
    }

    let left_coupled: Vec<&CapabilityClause> = left
        .supplied_clauses
        .iter()
        .filter(|clause| {
            clause
                .identifiers
                .iter()
                .any(|id| shared_contracts.contains(id))
                && (clause.field == SectionField::ContractsTouched
                    || clause.tokens.has_coupling_cue)
        })
        .collect();
    let right_coupled: Vec<&CapabilityClause> = right
        .supplied_clauses
        .iter()
        .filter(|clause| {
            clause
                .identifiers
                .iter()
                .any(|id| shared_contracts.contains(id))
                && (clause.field == SectionField::ContractsTouched
                    || clause.tokens.has_coupling_cue)
        })
        .collect();

    if left_coupled.is_empty() || right_coupled.is_empty() {
        return None;
    }

    // Check that the two issues are not literally the same task on the same side.
    let diff_left = left
        .primary_outcome_tokens
        .difference(&right.primary_outcome_tokens)
        .count();
    let diff_right = right
        .primary_outcome_tokens
        .difference(&left.primary_outcome_tokens)
        .count();
    if diff_left == 0 && diff_right == 0 {
        return None;
    }

    let mut draft_fields = BTreeSet::new();
    let mut existing_fields = BTreeSet::new();
    let mut evidence = Vec::new();
    for lc in &left_coupled {
        draft_fields.insert(lc.field);
    }
    for rc in &right_coupled {
        existing_fields.insert(rc.field);
    }
    for lc in left_coupled.iter().take(2) {
        if let Some(rc) = right_coupled
            .iter()
            .find(|rc| rc.field == lc.field)
            .or_else(|| right_coupled.first())
        {
            evidence.push(FieldEvidence {
                draft_field: lc.field,
                draft_snippet: lc.snippet.clone(),
                existing_field: rc.field,
                existing_snippet: rc.snippet.clone(),
            });
        }
    }

    Some(AmbiguousMatch {
        rule_id: MatchRuleId::CoupledContractAmbiguous,
        score: 7_800,
        matched_fields: MatchedFields {
            draft: draft_fields.into_iter().collect(),
            existing: existing_fields.into_iter().collect(),
            evidence,
        },
    })
}

fn evaluate_duplicate(
    left: &IssueEvidenceProfile,
    right: &IssueEvidenceProfile,
    frequencies: &CorpusFrequency,
) -> Option<DuplicateMatch> {
    if left.primary_stage != VerbStage::Neutral
        && right.primary_stage != VerbStage::Neutral
        && left.primary_stage != right.primary_stage
    {
        return None;
    }
    if out_of_scope_excludes_outcome(left, right, frequencies)
        || out_of_scope_excludes_outcome(right, left, frequencies)
    {
        return None;
    }

    let shared: BTreeSet<String> = left
        .primary_outcome_tokens
        .intersection(&right.primary_outcome_tokens)
        .filter(|tok| !left.negated_tokens.contains(*tok) && !right.negated_tokens.contains(*tok))
        .cloned()
        .collect();
    let min_shared =
        if left.primary_outcome_tokens.len() <= 3 && right.primary_outcome_tokens.len() <= 3 {
            2
        } else {
            3
        };
    if shared.len() < min_shared {
        return None;
    }

    let cov_left = coverage_bps(&shared, &left.primary_outcome_tokens, frequencies);
    let cov_right = coverage_bps(&shared, &right.primary_outcome_tokens, frequencies);
    if cov_left < 5_400 || cov_right < 5_400 {
        return None;
    }
    let score = u32::midpoint(cov_left, cov_right);
    if score < 5_800 {
        return None;
    }

    let matched_fields = collect_content_matched_fields(left, right, &shared);
    if matched_fields.draft.is_empty() || matched_fields.existing.is_empty() {
        return None;
    }

    let uncovered_left = compute_uncovered_clauses(left, right, frequencies);
    let uncertainty = if score >= 7_800 {
        UncertaintyLevel::Low
    } else if score >= 6_500 {
        UncertaintyLevel::Medium
    } else {
        UncertaintyLevel::High
    };

    Some(DuplicateMatch {
        rule_id: MatchRuleId::DuplicateOutcome,
        score,
        uncertainty,
        matched_fields,
        uncovered_left,
    })
}

fn out_of_scope_excludes_outcome(
    declaring: &IssueEvidenceProfile,
    other: &IssueEvidenceProfile,
    frequencies: &CorpusFrequency,
) -> bool {
    if other.primary_outcome_tokens.is_empty() {
        return false;
    }
    for clause in &declaring.excluded_clauses {
        let shared: BTreeSet<String> = clause
            .tokens
            .constructive
            .intersection(&other.primary_outcome_tokens)
            .cloned()
            .collect();
        if shared.len() >= 2
            && coverage_bps(&shared, &other.primary_outcome_tokens, frequencies) >= 6_000
        {
            return true;
        }
    }
    false
}

fn compute_uncovered_clauses(
    draft: &IssueEvidenceProfile,
    existing: &IssueEvidenceProfile,
    frequencies: &CorpusFrequency,
) -> Vec<UncoveredItem> {
    let mut uncovered = Vec::new();
    for clause in &draft.checkable_clauses {
        if clause.tokens.constructive.is_empty() {
            continue;
        }
        let shared: BTreeSet<String> = clause
            .tokens
            .constructive
            .intersection(&existing.all_content_tokens)
            .filter(|tok| !existing.negated_tokens.contains(*tok))
            .cloned()
            .collect();
        let cov = coverage_bps(&shared, &clause.tokens.constructive, frequencies);
        if cov < 5_500 {
            uncovered.push(UncoveredItem {
                field: clause.field,
                text: clause.snippet.clone(),
            });
        }
    }
    uncovered
}

/// Evaluate whether `producer` supplies a capability required by `consumer`.
///
/// `producer_is_right` indicates whether `producer` corresponds to `existing`
/// (`true`, i.e. `blocked_by`) or to `draft` (`false`, i.e. `blocks`), so that
/// `MatchedFields` always populates `draft` from `left` and `existing` from
/// `right`.
#[expect(
    clippy::too_many_lines,
    reason = "evaluates explicit references, Prerequisites sections, ordering clauses, and stage hierarchy in strict precedence order"
)]
fn evaluate_directed(
    producer: &IssueEvidenceProfile,
    producer_ids: &KnownIssueIds,
    consumer: &IssueEvidenceProfile,
    consumer_ids: &KnownIssueIds,
    frequencies: &CorpusFrequency,
    target_conflict: bool,
    producer_is_right: bool,
) -> Option<DirectionalMatch> {
    // 1. Explicit prose prerequisite reference on consumer naming producer.
    for reference in &consumer.explicit_references {
        if reference.role == ReferenceRole::Prerequisite && producer_ids.matches(&reference.target)
        {
            let prod_clause = first_supply_clause(producer);
            let matched = orient_matched_fields(
                producer_is_right,
                &[prod_clause
                    .as_ref()
                    .map_or(SectionField::Title, |c| c.field)],
                &[reference.field],
                vec![orient_evidence(
                    producer_is_right,
                    prod_clause
                        .as_ref()
                        .map_or(SectionField::Title, |c| c.field),
                    prod_clause
                        .as_ref()
                        .map_or_else(|| producer.title.clone(), |c| c.snippet.clone()),
                    reference.field,
                    reference.snippet.clone(),
                )],
            );
            return Some(DirectionalMatch {
                rule_id: MatchRuleId::ExplicitPrerequisiteRef,
                score: 9_500,
                uncertainty: UncertaintyLevel::Low,
                matched_fields: matched,
            });
        }
    }

    // 2. Explicit prose dependent reference on producer naming consumer.
    for reference in &producer.explicit_references {
        if reference.role == ReferenceRole::Dependent && consumer_ids.matches(&reference.target) {
            let cons_clause = first_supply_clause(consumer);
            let matched = orient_matched_fields(
                producer_is_right,
                &[reference.field],
                &[cons_clause
                    .as_ref()
                    .map_or(SectionField::Title, |c| c.field)],
                vec![orient_evidence(
                    producer_is_right,
                    reference.field,
                    reference.snippet.clone(),
                    cons_clause
                        .as_ref()
                        .map_or(SectionField::Title, |c| c.field),
                    cons_clause
                        .as_ref()
                        .map_or_else(|| consumer.title.clone(), |c| c.snippet.clone()),
                )],
            );
            return Some(DirectionalMatch {
                rule_id: MatchRuleId::ExplicitDependentRef,
                score: 9_300,
                uncertainty: UncertaintyLevel::Low,
                matched_fields: matched,
            });
        }
    }

    let p_core = capability_noun_core(&producer.primary_outcome_tokens, &consumer.negated_tokens);
    if p_core.len() < 2 {
        return None;
    }
    let p_title_tokens: BTreeSet<String> = producer
        .clauses_by_field
        .get(&SectionField::Title)
        .into_iter()
        .flatten()
        .flat_map(|c| c.tokens.constructive.iter().cloned())
        .collect();
    let p_title_core = capability_noun_core(&p_title_tokens, &consumer.negated_tokens);
    let p_supplied_tokens: BTreeSet<String> = producer
        .supplied_clauses
        .iter()
        .filter(|c| {
            matches!(
                c.field,
                SectionField::Title
                    | SectionField::Outcome
                    | SectionField::Scope
                    | SectionField::Body
            )
        })
        .flat_map(|c| c.tokens.constructive.iter().cloned())
        .collect();
    let p_supplied_core = capability_noun_core(&p_supplied_tokens, &consumer.negated_tokens);

    // 3. Consumer's `## Prerequisites` section matches Producer's supplied outcome.
    for req in &consumer.required_clauses {
        if req.field != SectionField::Prerequisites {
            continue;
        }
        let r_core = capability_noun_core(&req.tokens.constructive, &producer.negated_tokens);
        if !producer_stage_satisfies_requirement(producer.primary_stage, &p_core, &r_core) {
            continue;
        }
        let shared_primary: BTreeSet<String> = p_core.intersection(&r_core).cloned().collect();
        if shared_primary.len() < 2 {
            continue;
        }
        let shared_title: BTreeSet<String> = p_title_core.intersection(&r_core).cloned().collect();
        let title_cov = if p_title_core.len() >= 2 && shared_title.len() >= 2 {
            coverage_bps(&shared_title, &p_title_core, frequencies)
        } else {
            0
        };
        let shared_supplied: BTreeSet<String> =
            p_supplied_core.intersection(&r_core).cloned().collect();
        let cov_prod = coverage_bps(&shared_primary, &p_core, frequencies).max(title_cov);
        let cov_req = coverage_bps(&shared_supplied, &r_core, frequencies);
        if cov_prod >= 5_500 && cov_req >= 5_000 {
            let score = u32::midpoint(cov_prod, cov_req);
            let matched = collect_directional_matched_fields(
                producer,
                consumer,
                &shared_supplied,
                req,
                producer_is_right,
            );
            let uncertainty = if score >= 7_600 {
                UncertaintyLevel::Low
            } else {
                UncertaintyLevel::Medium
            };
            return Some(DirectionalMatch {
                rule_id: MatchRuleId::PrerequisiteMatchesOutcome,
                score,
                uncertainty,
                matched_fields: matched,
            });
        }
    }

    // 4. Explicit ordering clauses (both `"Y requires X"` and reversed `"X is required before Y"`).
    let c_core = capability_noun_core(&consumer.primary_outcome_tokens, &producer.negated_tokens);
    for (owner_is_consumer, pair) in consumer
        .ordered_pairs
        .iter()
        .map(|p| (true, p))
        .chain(producer.ordered_pairs.iter().map(|p| (false, p)))
    {
        let pred_core = capability_noun_core(&pair.predecessor_tokens, &producer.negated_tokens);
        if !producer_stage_satisfies_requirement(producer.primary_stage, &p_core, &pred_core) {
            continue;
        }
        let shared_pred: BTreeSet<String> = p_core.intersection(&pred_core).cloned().collect();
        if shared_pred.len() < 2 || coverage_bps(&shared_pred, &p_core, frequencies) < 5_500 {
            continue;
        }
        if !owner_is_consumer || pair.is_reversed_wording {
            let succ_core = capability_noun_core(&pair.successor_tokens, &consumer.negated_tokens);
            let shared_succ: BTreeSet<String> = c_core.intersection(&succ_core).cloned().collect();
            if shared_succ.is_empty() {
                continue;
            }
            if !owner_is_consumer
                && (shared_succ.len() < 2
                    || coverage_bps(&shared_succ, &c_core, frequencies) < 5_000)
            {
                continue;
            }
        }
        let rule_id = if pair.is_reversed_wording {
            MatchRuleId::ReversedOrderClause
        } else {
            MatchRuleId::ConsumerClauseMatchesSupply
        };
        let pseudo_clause = CapabilityClause {
            field: pair.field,
            is_list_item: false,
            snippet: pair.snippet.clone(),
            tokens: super::tokens::analyze_clause_tokens(&pair.snippet),
            identifiers: BTreeSet::new(),
        };
        let matched = if owner_is_consumer {
            collect_directional_matched_fields(
                producer,
                consumer,
                &shared_pred,
                &pseudo_clause,
                producer_is_right,
            )
        } else {
            let cons_supply = first_supply_clause(consumer);
            orient_matched_fields(
                producer_is_right,
                &[pair.field, SectionField::Outcome],
                &[cons_supply
                    .as_ref()
                    .map_or(SectionField::Title, |c| c.field)],
                vec![orient_evidence(
                    producer_is_right,
                    pair.field,
                    pair.snippet.clone(),
                    cons_supply
                        .as_ref()
                        .map_or(SectionField::Title, |c| c.field),
                    cons_supply
                        .as_ref()
                        .map_or_else(|| consumer.title.clone(), |c| c.snippet.clone()),
                )],
            )
        };
        return Some(DirectionalMatch {
            rule_id,
            score: 8_200,
            uncertainty: UncertaintyLevel::Low,
            matched_fields: matched,
        });
    }

    // 5. Stage hierarchy (`Supply -> Integrate -> Verify`) without conflicting targets.
    if !target_conflict && stage_strictly_precedes(producer.primary_stage, consumer.primary_stage) {
        for req in &consumer.required_clauses {
            if req.field == SectionField::Prerequisites {
                continue;
            }
            let r_core = capability_noun_core(&req.tokens.constructive, &producer.negated_tokens);
            if requires_integration_token(&r_core) && !requires_integration_token(&p_core) {
                continue;
            }
            let shared: BTreeSet<String> = p_core.intersection(&r_core).cloned().collect();
            if shared.len() < 2 {
                continue;
            }
            let cov_prod = coverage_bps(&shared, &p_core, frequencies);
            let cov_req = coverage_bps(&shared, &r_core, frequencies);
            if cov_prod >= 6_000 && cov_req >= 6_000 {
                let matched = collect_directional_matched_fields(
                    producer,
                    consumer,
                    &shared,
                    req,
                    producer_is_right,
                );
                return Some(DirectionalMatch {
                    rule_id: MatchRuleId::StageHierarchy,
                    score: 7_400,
                    uncertainty: UncertaintyLevel::Medium,
                    matched_fields: matched,
                });
            }
        }
    }

    None
}

const fn stage_strictly_precedes(producer: VerbStage, consumer: VerbStage) -> bool {
    matches!(
        (producer, consumer),
        (VerbStage::Supply, VerbStage::Integrate | VerbStage::Verify)
            | (VerbStage::Integrate, VerbStage::Verify)
    )
}

fn producer_stage_satisfies_requirement(
    producer_stage: VerbStage,
    p_core: &BTreeSet<String>,
    required_core: &BTreeSet<String>,
) -> bool {
    // A verification/test task never supplies an implementation prerequisite
    // unless the requirement explicitly asks for a test/suite/benchmark.
    if producer_stage == VerbStage::Verify && !requires_verification_token(required_core) {
        return false;
    }
    // A requirement asking for an embedding/integration needs a producer that
    // supplies that integration; conversely, a requirement asking only for the
    // base capability is not supplied by a downstream embedding or test task.
    if requires_integration_token(required_core) != requires_integration_token(p_core) {
        return false;
    }
    true
}

fn requires_integration_token(tokens: &BTreeSet<String>) -> bool {
    tokens.contains("embed") || tokens.contains("integrat")
}

fn requires_verification_token(tokens: &BTreeSet<String>) -> bool {
    tokens.contains("test")
        || tokens.contains("suit")
        || tokens.contains("conform")
        || tokens.contains("benchmark")
        || tokens.contains("fuzz")
}

fn capability_noun_core(
    tokens: &BTreeSet<String>,
    opposing_negated: &BTreeSet<String>,
) -> BTreeSet<String> {
    tokens
        .iter()
        .filter(|tok| {
            !opposing_negated.contains(*tok)
                && !matches!(
                    tok.as_str(),
                    "suppli"
                        | "implement"
                        | "creat"
                        | "build"
                        | "built"
                        | "defin"
                        | "establish"
                        | "add"
                        | "test"
                        | "exercis"
                        | "run"
                        | "benchmark"
                        | "fuzz"
                )
        })
        .cloned()
        .collect()
}

fn coverage_bps(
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

fn first_supply_clause(profile: &IssueEvidenceProfile) -> Option<&CapabilityClause> {
    profile
        .supplied_clauses
        .iter()
        .find(|c| c.field == SectionField::Outcome)
        .or_else(|| profile.supplied_clauses.first())
}

fn collect_content_matched_fields(
    left: &IssueEvidenceProfile,
    right: &IssueEvidenceProfile,
    shared_primary: &BTreeSet<String>,
) -> MatchedFields {
    let min_hits = if shared_primary.len() >= 2 { 2 } else { 1 };
    let mut draft_fields = BTreeSet::new();
    let mut existing_fields = BTreeSet::new();
    for clause in &left.supplied_clauses {
        if clause
            .tokens
            .constructive
            .intersection(shared_primary)
            .count()
            >= min_hits
        {
            draft_fields.insert(clause.field);
        }
    }
    for clause in &right.supplied_clauses {
        if clause
            .tokens
            .constructive
            .intersection(shared_primary)
            .count()
            >= min_hits
        {
            existing_fields.insert(clause.field);
        }
    }
    let mut evidence = Vec::new();
    if let (Some(lc), Some(rc)) = (first_supply_clause(left), first_supply_clause(right)) {
        draft_fields.insert(lc.field);
        existing_fields.insert(rc.field);
        evidence.push(FieldEvidence {
            draft_field: lc.field,
            draft_snippet: lc.snippet.clone(),
            existing_field: rc.field,
            existing_snippet: rc.snippet.clone(),
        });
    }
    MatchedFields {
        draft: draft_fields.into_iter().collect(),
        existing: existing_fields.into_iter().collect(),
        evidence,
    }
}

fn collect_directional_matched_fields(
    producer: &IssueEvidenceProfile,
    consumer: &IssueEvidenceProfile,
    shared_capability: &BTreeSet<String>,
    anchor_consumer_clause: &CapabilityClause,
    producer_is_right: bool,
) -> MatchedFields {
    let min_hits = if shared_capability.len() >= 2 { 2 } else { 1 };
    let mut prod_fields = BTreeSet::new();
    for clause in &producer.supplied_clauses {
        if clause
            .tokens
            .constructive
            .intersection(shared_capability)
            .count()
            >= min_hits
        {
            prod_fields.insert(clause.field);
        }
    }
    let prod_anchor = first_supply_clause(producer);
    if let Some(pa) = prod_anchor {
        prod_fields.insert(pa.field);
    } else {
        prod_fields.insert(SectionField::Title);
    }

    let mut cons_fields = BTreeSet::from([anchor_consumer_clause.field]);
    let consumer_outcome_consumes = matches!(
        consumer.primary_stage,
        VerbStage::Integrate | VerbStage::Verify
    );
    for (&field, clauses) in &consumer.clauses_by_field {
        if field == SectionField::OutOfScope {
            continue;
        }
        if !consumer_outcome_consumes
            && matches!(field, SectionField::Title | SectionField::Outcome)
        {
            continue;
        }
        for clause in clauses {
            if clause
                .tokens
                .constructive
                .intersection(shared_capability)
                .count()
                >= min_hits
            {
                cons_fields.insert(field);
            }
        }
    }

    let prod_vec: Vec<SectionField> = prod_fields.into_iter().collect();
    let cons_vec: Vec<SectionField> = cons_fields.into_iter().collect();
    let evidence = vec![orient_evidence(
        producer_is_right,
        prod_anchor.map_or(SectionField::Title, |c| c.field),
        prod_anchor.map_or_else(|| producer.title.clone(), |c| c.snippet.clone()),
        anchor_consumer_clause.field,
        anchor_consumer_clause.snippet.clone(),
    )];
    orient_matched_fields(producer_is_right, &prod_vec, &cons_vec, evidence)
}

fn orient_matched_fields(
    producer_is_right: bool,
    prod_fields: &[SectionField],
    cons_fields: &[SectionField],
    evidence: Vec<FieldEvidence>,
) -> MatchedFields {
    let (draft_slice, existing_slice) = if producer_is_right {
        (cons_fields, prod_fields)
    } else {
        (prod_fields, cons_fields)
    };
    let draft: BTreeSet<SectionField> = draft_slice.iter().copied().collect();
    let existing: BTreeSet<SectionField> = existing_slice.iter().copied().collect();
    MatchedFields {
        draft: draft.into_iter().collect(),
        existing: existing.into_iter().collect(),
        evidence,
    }
}

const fn orient_evidence(
    producer_is_right: bool,
    prod_field: SectionField,
    prod_snippet: String,
    cons_field: SectionField,
    cons_snippet: String,
) -> FieldEvidence {
    if producer_is_right {
        FieldEvidence {
            draft_field: cons_field,
            draft_snippet: cons_snippet,
            existing_field: prod_field,
            existing_snippet: prod_snippet,
        }
    } else {
        FieldEvidence {
            draft_field: prod_field,
            draft_snippet: prod_snippet,
            existing_field: cons_field,
            existing_snippet: cons_snippet,
        }
    }
}

fn merge_matched_fields(first: &MatchedFields, second: &MatchedFields) -> MatchedFields {
    let mut draft: BTreeSet<SectionField> = first.draft.iter().copied().collect();
    draft.extend(second.draft.iter().copied());
    let mut existing: BTreeSet<SectionField> = first.existing.iter().copied().collect();
    existing.extend(second.existing.iter().copied());
    let mut evidence = first.evidence.clone();
    for item in &second.evidence {
        if evidence.len() >= 4 {
            break;
        }
        evidence.push(item.clone());
    }
    MatchedFields {
        draft: draft.into_iter().collect(),
        existing: existing.into_iter().collect(),
        evidence,
    }
}
