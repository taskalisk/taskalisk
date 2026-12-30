//! Graph-safety analysis for proposed `create` dependency edits
//! (`taskalisk/taskalisk#664`).
//!
//! This module builds a canonical precedence graph over a compiled
//! [`CreateInventory`], resolves historical same-number `stale_id` references,
//! detects cycles, containers, invalid frontmatter regions, unmodeled targets,
//! completed prerequisites, and existing direct or transitive paths, and
//! ensures actionable proposals use `.blocked_by +=` exclusively.

use std::collections::{BTreeMap, BTreeSet};

use crate::create_inventory::{
    CreateInventory, FrontmatterState, InventoryIssue, InventoryWorkState,
};
use crate::observation::IssueState;
use crate::record::Kind;
use crate::reference::IssueRef;

use super::{GraphStatus, SuggestionDirection};

/// Precomputed reachability, canonicalization, and validity index over a
/// [`CreateInventory`].
///
/// Exposed publicly so downstream backlog-wide capability audits
/// (`taskalisk/taskalisk#667`) can query observed reachability and graph
/// safety without rebuilding indices per pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryPrecedenceGraph {
    coverage_complete: bool,
    issues_by_id: BTreeMap<IssueRef, InventoryIssue>,
    historical_to_canonical: BTreeMap<IssueRef, IssueRef>,
    /// Direct blockers `parent` for each canonical `child` (`parent -> child`).
    direct_blockers: BTreeMap<IssueRef, BTreeSet<IssueRef>>,
    /// All transitive ancestors `a` (`a ->+ node`) for each canonical `node`.
    ancestors: BTreeMap<IssueRef, BTreeSet<IssueRef>>,
    /// Canonical issues that have invalid frontmatter, forged `stale_id` numbers,
    /// depend on a container, or sit on/behind a cycle.
    invalid_region: BTreeSet<IssueRef>,
}

impl InventoryPrecedenceGraph {
    /// Compile the canonical precedence and validity index from `inventory`.
    #[must_use]
    pub fn from_inventory(inventory: &CreateInventory) -> Self {
        let mut issues_by_id = BTreeMap::new();
        let mut historical_to_canonical = BTreeMap::new();
        let mut invalid_region = BTreeSet::new();

        for issue in &inventory.issues {
            issues_by_id.insert(issue.id.clone(), issue.clone());
            match issue.graph.frontmatter {
                FrontmatterState::Invalid => {
                    invalid_region.insert(issue.id.clone());
                }
                FrontmatterState::StaleId => {
                    if let Some(authored) = &issue.graph.authored_id {
                        if u64::from(authored.number()) == issue.number {
                            historical_to_canonical.insert(authored.clone(), issue.id.clone());
                        } else {
                            invalid_region.insert(issue.id.clone());
                        }
                    } else {
                        invalid_region.insert(issue.id.clone());
                    }
                }
                FrontmatterState::Valid | FrontmatterState::Unmodeled => {}
            }
        }

        let mut direct_blockers: BTreeMap<IssueRef, BTreeSet<IssueRef>> = BTreeMap::new();
        for issue in &inventory.issues {
            if !issue.modeled || invalid_region.contains(&issue.id) {
                continue;
            }
            if issue.graph.kind != Some(Kind::Task) {
                continue;
            }
            let mut parents = BTreeSet::new();
            for raw_parent in &issue.graph.blocked_by {
                let canonical_parent = historical_to_canonical
                    .get(raw_parent)
                    .cloned()
                    .unwrap_or_else(|| raw_parent.clone());
                if let Some(parent_issue) = issues_by_id.get(&canonical_parent)
                    && (parent_issue.graph.kind == Some(Kind::Container)
                        || parent_issue.graph.frontmatter == FrontmatterState::Invalid)
                {
                    invalid_region.insert(issue.id.clone());
                }
                parents.insert(canonical_parent);
            }
            direct_blockers.insert(issue.id.clone(), parents);
        }

        let ancestors = compute_all_ancestors(&issues_by_id, &direct_blockers);
        // Any node reaching itself is on a cycle; any node whose ancestor is on a
        // cycle or in `invalid_region` also enters `invalid_region`.
        for (node, anc) in &ancestors {
            if anc.contains(node) {
                invalid_region.insert(node.clone());
            }
        }
        let seed_invalid = invalid_region.clone();
        for (node, anc) in &ancestors {
            if anc.iter().any(|item| seed_invalid.contains(item)) {
                invalid_region.insert(node.clone());
            }
        }

        Self {
            coverage_complete: inventory.coverage.complete,
            issues_by_id,
            historical_to_canonical,
            direct_blockers,
            ancestors,
            invalid_region,
        }
    }

    /// Resolve a reference to its canonical inventory `IssueRef` when it matches
    /// a verified same-number `stale_id` document.
    #[must_use]
    pub fn canonicalize_ref(&self, reference: &IssueRef) -> IssueRef {
        self.historical_to_canonical
            .get(reference)
            .cloned()
            .unwrap_or_else(|| reference.clone())
    }

    /// Look up an [`InventoryIssue`] by canonical or historical `IssueRef`.
    #[must_use]
    pub fn issue(&self, reference: &IssueRef) -> Option<&InventoryIssue> {
        let canonical = self.canonicalize_ref(reference);
        self.issues_by_id.get(&canonical)
    }

    /// Return true when `ancestor ->+ descendant` holds in the observed inventory graph.
    #[must_use]
    pub fn reaches(&self, ancestor: &IssueRef, descendant: &IssueRef) -> bool {
        let anc = self.canonicalize_ref(ancestor);
        let desc = self.canonicalize_ref(descendant);
        self.ancestors
            .get(&desc)
            .is_some_and(|set| set.contains(&anc))
    }

    /// Return true when `parent -> child` is directly declared in `child`'s `.blocked_by`.
    #[must_use]
    pub fn is_directly_declared(&self, parent: &IssueRef, child: &IssueRef) -> bool {
        let p = self.canonicalize_ref(parent);
        let c = self.canonicalize_ref(child);
        self.direct_blockers
            .get(&c)
            .is_some_and(|set| set.contains(&p))
    }

    /// Return true when `issue` lies in an invalid frontmatter or cyclic graph region.
    #[must_use]
    pub fn is_in_invalid_region(&self, issue: &IssueRef) -> bool {
        let canonical = self.canonicalize_ref(issue);
        self.invalid_region.contains(&canonical)
    }

    /// Classify graph safety for a proposed edge between two existing inventory
    /// issues (`parent -> child`, expressed as `child.blocked_by += parent`).
    #[must_use]
    pub fn classify_existing_pair_edge(
        &self,
        parent: &IssueRef,
        child: &IssueRef,
    ) -> (GraphStatus, Option<String>) {
        let Some(parent_issue) = self.issue(parent) else {
            return (GraphStatus::InvalidGraphRegion, None);
        };
        let Some(child_issue) = self.issue(child) else {
            return (GraphStatus::InvalidGraphRegion, None);
        };
        if parent_issue.graph.kind == Some(Kind::Container)
            || child_issue.graph.kind == Some(Kind::Container)
        {
            return (GraphStatus::Container, None);
        }
        if self.is_in_invalid_region(&parent_issue.id) || self.is_in_invalid_region(&child_issue.id)
        {
            return (GraphStatus::InvalidGraphRegion, None);
        }
        if parent_issue.id == child_issue.id || self.reaches(&child_issue.id, &parent_issue.id) {
            return (GraphStatus::WouldCycle, None);
        }
        if self.is_directly_declared(&parent_issue.id, &child_issue.id) {
            return (GraphStatus::AlreadyDeclared, None);
        }
        if self.reaches(&parent_issue.id, &child_issue.id) {
            return (GraphStatus::RedundantPath, None);
        }
        if parent_issue.work_state == InventoryWorkState::Completed {
            return (GraphStatus::CompletedPrerequisite, None);
        }
        if parent_issue.state == IssueState::Closed {
            return (GraphStatus::ClosedNotPlanned, None);
        }
        if !parent_issue.modeled || !child_issue.modeled || child_issue.state == IssueState::Closed
        {
            return (GraphStatus::UnmodeledTarget, None);
        }
        if !self.coverage_complete {
            return (GraphStatus::IncompleteInventory, None);
        }
        let edit = format!("{}.blocked_by += {}", child_issue.id, parent_issue.id);
        (GraphStatus::Actionable, Some(edit))
    }

    /// Classify graph safety for a proposed edge involving an unfiled draft
    /// (`direction == BlockedBy`: `existing -> draft`; `direction == Blocks`:
    /// `draft -> existing`).
    #[must_use]
    pub fn classify_draft_edge(
        &self,
        draft_reference: &str,
        draft_declared_blockers: &BTreeSet<IssueRef>,
        existing: &InventoryIssue,
        direction: SuggestionDirection,
    ) -> (GraphStatus, Option<String>) {
        if existing.graph.kind == Some(Kind::Container) {
            return (GraphStatus::Container, None);
        }
        if self.is_in_invalid_region(&existing.id)
            || existing.graph.frontmatter == FrontmatterState::Invalid
        {
            return (GraphStatus::InvalidGraphRegion, None);
        }

        let canonical_draft_blockers: BTreeSet<IssueRef> = draft_declared_blockers
            .iter()
            .map(|item| self.canonicalize_ref(item))
            .collect();

        match direction {
            SuggestionDirection::BlockedBy => {
                if canonical_draft_blockers.contains(&existing.id) {
                    return (GraphStatus::AlreadyDeclared, None);
                }
                let transitive = canonical_draft_blockers
                    .iter()
                    .any(|mid| *mid != existing.id && self.reaches(&existing.id, mid));
                if transitive {
                    return (GraphStatus::RedundantPath, None);
                }
                if existing.work_state == InventoryWorkState::Completed {
                    return (GraphStatus::CompletedPrerequisite, None);
                }
                if existing.state == IssueState::Closed {
                    return (GraphStatus::ClosedNotPlanned, None);
                }
                if !existing.modeled {
                    return (GraphStatus::UnmodeledTarget, None);
                }
                if !self.coverage_complete {
                    return (GraphStatus::IncompleteInventory, None);
                }
                let edit = format!("{draft_reference}.blocked_by += {}", existing.id);
                (GraphStatus::Actionable, Some(edit))
            }
            SuggestionDirection::Blocks => {
                // If `existing ->* draft` already holds through `draft.blocked_by`,
                // adding `draft -> existing` (`existing.blocked_by += draft`) closes a cycle.
                let existing_reaches_draft = canonical_draft_blockers.contains(&existing.id)
                    || canonical_draft_blockers
                        .iter()
                        .any(|mid| self.reaches(&existing.id, mid));
                if existing_reaches_draft {
                    return (GraphStatus::WouldCycle, None);
                }
                if existing.state == IssueState::Closed {
                    return (GraphStatus::ClosedNotPlanned, None);
                }
                if !existing.modeled {
                    return (GraphStatus::UnmodeledTarget, None);
                }
                if !self.coverage_complete {
                    return (GraphStatus::IncompleteInventory, None);
                }
                let edit = format!("{}.blocked_by += {draft_reference}", existing.id);
                (GraphStatus::Actionable, Some(edit))
            }
        }
    }
}

fn compute_all_ancestors(
    issues_by_id: &BTreeMap<IssueRef, InventoryIssue>,
    direct_blockers: &BTreeMap<IssueRef, BTreeSet<IssueRef>>,
) -> BTreeMap<IssueRef, BTreeSet<IssueRef>> {
    let mut out = BTreeMap::new();
    for start in issues_by_id.keys() {
        let mut visited = BTreeSet::new();
        let mut stack: Vec<IssueRef> = direct_blockers
            .get(start)
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        while let Some(curr) = stack.pop() {
            if visited.insert(curr.clone())
                && let Some(parents) = direct_blockers.get(&curr)
            {
                for parent in parents {
                    if !visited.contains(parent) {
                        stack.push(parent.clone());
                    }
                }
            }
        }
        out.insert(start.clone(), visited);
    }
    out
}
