//! Deterministic, bounded indexing and query context for backlog capability
//! audit rules (`taskalisk/taskalisk#667` and Wave 3 `#698`–`#702`).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use crate::create_suggestions::{CorpusFrequency, InventoryPrecedenceGraph};
use crate::observation::{IssueState, Repo};
use crate::record::Kind;
use crate::reference::IssueRef;

use super::evidence::{AuditedIssueProfile, extract_audited_issue_profile};
use super::{
    BaselineCapability, CapabilityAuditInput, ExternalObservationGap, ObservedGraphEdge,
    ObservedReachability,
};

/// Shared deterministic index and comparison budget passed to every
/// [`super::CapabilityAuditRule`].
#[derive(Debug)]
pub struct CapabilityAuditContext<'a> {
    repository: Repo,
    inventory_complete: bool,
    graph: InventoryPrecedenceGraph,
    frequencies: CorpusFrequency,
    issues: Vec<AuditedIssueProfile>,
    issue_index_by_id: BTreeMap<IssueRef, usize>,
    observed_edges: Vec<ObservedGraphEdge>,
    baseline_capabilities: &'a [BaselineCapability],
    observation_gaps: &'a [ExternalObservationGap],
    issue_limit_reached: bool,
    comparisons_run: Cell<usize>,
    max_comparisons: usize,
    comparison_limit_reached: Cell<bool>,
}

impl<'a> CapabilityAuditContext<'a> {
    /// Build the canonical audit index from `input`.
    #[must_use]
    pub fn new(input: &'a CapabilityAuditInput) -> Self {
        let repository = match &input.inventory.repository.canonical {
            Some(canonical) if *canonical == input.inventory.repository.requested => {
                canonical.clone()
            }
            _ => input.inventory.repository.requested.clone(),
        };
        let graph = InventoryPrecedenceGraph::from_inventory(&input.inventory);

        let mut prs_by_issue: BTreeMap<IssueRef, BTreeSet<IssueRef>> = BTreeMap::new();
        for link in &input.active_pull_requests {
            for target in &link.closes {
                let canonical = graph.canonicalize_ref(target);
                prs_by_issue
                    .entry(canonical)
                    .or_default()
                    .insert(link.pull_request.clone());
            }
        }

        let open_ids: BTreeSet<IssueRef> = input
            .inventory
            .issues
            .iter()
            .filter(|issue| issue.state == IssueState::Open)
            .map(|issue| issue.id.clone())
            .collect();

        let mut observed_set = BTreeSet::new();
        for issue in &input.inventory.issues {
            for parent in &issue.graph.blocked_by {
                let canonical_parent = graph.canonicalize_ref(parent);
                observed_set.insert(ObservedGraphEdge {
                    blocker: canonical_parent,
                    dependent: issue.id.clone(),
                });
            }
        }

        let issue_limit_reached = input.inventory.issues.len() > input.limits.max_issues();
        let mut issues = Vec::new();
        let mut issue_index_by_id = BTreeMap::new();
        for inv_issue in input
            .inventory
            .issues
            .iter()
            .take(input.limits.max_issues())
        {
            let in_apparent_frontier = inv_issue.state == IssueState::Open
                && inv_issue.graph.kind != Some(Kind::Container)
                && !inv_issue
                    .graph
                    .blocked_by
                    .iter()
                    .map(|p| graph.canonicalize_ref(p))
                    .any(|p| open_ids.contains(&p));
            let active_prs: Vec<IssueRef> = prs_by_issue
                .remove(&inv_issue.id)
                .map_or_default(|s| s.into_iter().collect());
            let idx = issues.len();
            let profile =
                extract_audited_issue_profile(inv_issue, in_apparent_frontier, active_prs);
            if let Some(authored) = &profile.known_ids.authored {
                issue_index_by_id.insert(authored.clone(), idx);
            }
            issue_index_by_id.insert(inv_issue.id.clone(), idx);
            issues.push(profile);
        }

        let doc_sets: Vec<BTreeSet<String>> = issues
            .iter()
            .map(|p| p.evidence.all_content_tokens.clone())
            .collect();
        let frequencies = CorpusFrequency::from_document_sets(&doc_sets);

        Self {
            repository,
            inventory_complete: input.inventory.coverage.complete && !issue_limit_reached,
            graph,
            frequencies,
            issues,
            issue_index_by_id,
            observed_edges: observed_set.into_iter().collect(),
            baseline_capabilities: &input.baseline_capabilities,
            observation_gaps: &input.observation_gaps,
            issue_limit_reached,
            comparisons_run: Cell::new(0),
            max_comparisons: input.limits.max_comparisons(),
            comparison_limit_reached: Cell::new(false),
        }
    }

    /// Target repository identity.
    #[must_use]
    pub const fn repository(&self) -> &Repo {
        &self.repository
    }

    /// Whether the underlying issue inventory was complete within `max_issues`.
    #[must_use]
    pub const fn inventory_complete(&self) -> bool {
        self.inventory_complete
    }

    /// Canonical precedence and reachability graph over the inventory.
    #[must_use]
    pub const fn graph(&self) -> &InventoryPrecedenceGraph {
        &self.graph
    }

    /// Integer IDF token frequency index across audited issues.
    #[must_use]
    pub const fn frequencies(&self) -> &CorpusFrequency {
        &self.frequencies
    }

    /// Audited backlog issues in canonical ascending issue-number order.
    #[must_use]
    pub fn issues(&self) -> &[AuditedIssueProfile] {
        &self.issues
    }

    /// Look up an audited issue profile by canonical or verified `stale_id` reference.
    #[must_use]
    pub fn issue_by_ref(&self, reference: &IssueRef) -> Option<&AuditedIssueProfile> {
        let idx = *self.issue_index_by_id.get(reference)?;
        self.issues.get(idx)
    }

    /// Recorded `.blocked_by` edges observed in input frontmatter.
    #[must_use]
    pub fn observed_edges(&self) -> &[ObservedGraphEdge] {
        &self.observed_edges
    }

    /// Pinned baseline contract and source observations.
    #[must_use]
    pub const fn baseline_capabilities(&self) -> &'a [BaselineCapability] {
        self.baseline_capabilities
    }

    /// Declared external or upstream observation gaps.
    #[must_use]
    pub const fn observation_gaps(&self) -> &'a [ExternalObservationGap] {
        self.observation_gaps
    }

    /// Whether `inventory.issues.len()` exceeded `limits.max_issues()`.
    #[must_use]
    pub const fn issue_limit_reached(&self) -> bool {
        self.issue_limit_reached
    }

    /// Number of pairwise comparisons consumed so far.
    #[must_use]
    pub const fn comparisons_run(&self) -> usize {
        self.comparisons_run.get()
    }

    /// Whether any rule exhausted `limits.max_comparisons()`.
    #[must_use]
    pub const fn comparison_limit_reached(&self) -> bool {
        self.comparison_limit_reached.get()
    }

    /// Attempt to consume one pairwise comparison from the run's bounded budget.
    ///
    /// Uses interior mutability (`Cell`) so rules can iterate `ctx.issues()` and
    /// `ctx.baseline_capabilities()` by shared reference while metering pairwise work.
    /// Returns `false` and marks coverage incomplete once `max_comparisons` is reached.
    pub fn try_consume_comparison(&self) -> bool {
        let current = self.comparisons_run.get();
        if current >= self.max_comparisons {
            self.comparison_limit_reached.set(true);
            return false;
        }
        self.comparisons_run.set(current.saturating_add(1));
        true
    }

    /// Classify reachability of `provider` from `consumer` in recorded `.blocked_by` edges.
    #[must_use]
    pub fn observed_reachability(
        &self,
        provider: &IssueRef,
        consumer: &IssueRef,
    ) -> ObservedReachability {
        if provider == consumer || self.graph.reaches(consumer, provider) {
            ObservedReachability::Reverse
        } else if self.graph.is_directly_declared(provider, consumer) {
            ObservedReachability::Direct
        } else if self.graph.reaches(provider, consumer) {
            ObservedReachability::Transitive
        } else {
            ObservedReachability::None
        }
    }
}
