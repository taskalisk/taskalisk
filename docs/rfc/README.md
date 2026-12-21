---
title: Taskalisk RFCs
summary: Design proposals for changes to Taskalisk and the template for new proposals.
type: reference
visibility: public
created: 2026-12-02T00:01:09-08:00
---

# Taskalisk RFCs

RFCs describe proposed behavior and how it would be built and verified. The [documentation index](../README.md) links to the current references and prior decisions.

| RFC | Status | Scope |
| --- | --- | --- |
| [0001. Native milestones](0001-native-milestones.md) | Draft | Membership, completion gates, generated views and authorized commands |
| [0002. Completion evidence](0002-completion-evidence.md) | Draft for discussion | Machine checks, human review and evidence-driven issue state |
| [0003. Issue sources](0003-issue-sources.md) | Draft for discussion | Provider-neutral planning and a second read-only adapter |
| [0004. From feature proposal to a Taskalisk milestone](0004-feature-design-workflow.md) | Draft for discussion | Feature-design skill, reviewed delivery planning, and verification prerequisites |
| [0005. Cumulative merge budgets](0005-cumulative-merge-budgets.md) | Draft | Measured capacity, task estimates, and merge-order advice |
| [0006. Lifecycle audit](0006-lifecycle-audit.md) | Draft | Lifecycle observations, dispatch consequences, and cleanup classification |
| [0007. Task claiming](0007-task-claiming.md) | Decision in [ADR 0015](../decisions/0015-task-claiming.md) | Open-task admission, lease ownership, concurrent workers, and recovery |
| [0008. Transparent repository moves](0008-transparent-repository-moves.md) | Historical proposal. Decision in [ADR 0016](../adr/0016-transparent-repository-moves.md) | Verified repository aliases, diagnostics, canonical planning, and replay |
| [0009. Planning and execution boundary](0009-planning-and-execution-boundary.md) | Draft | Versioned plans, replanning with recorded causes, and which runtime events need a new plan |
| [0010. Capability contracts and dependency witnesses](0010-capability-contracts-and-dependency-witnesses.md) | Draft | Dependencies derived from declared capabilities, with a witness on every compiled edge |
| [0011. Design documents as task sources](0011-design-documents-as-task-sources.md) | Draft | Importing ADRs and RFCs as proposed tasks, with drift and requirement coverage |
| [0012. Falsification and adversarial settlement](0012-falsification-and-adversarial-settlement.md) | Draft | Independent counterexample search and truth maintenance; depends on flyingrobots/taskalisk#263 |
| [0013. Queries: why, why-not and derivations](0013-queries-why-and-why-not.md) | Draft | Questions about the backlog answered with their derivation |
| [0014. Forecasts that are recorded and scored](0014-forecasts-that-are-scored.md) | Draft | Deductive and model-based forecasts, kept out of execution authority and scored later |
| [0015. Scheduling policies from operating systems](0015-scheduling-from-operating-systems.md) | Draft | Scheduler classes, wait channels, backpressure, ageing, task control blocks and wait-for graphs |
| [0016. CI performance trends and improvement proposals](0016-ci-performance-intelligence.md) | Draft | Regressions and flakiness from recorded runs, and bounded investigation proposals; depends on flyingrobots/taskalisk#233 |
| [0017. Observatory reports and views](0017-observatory-reports.md) | Draft | Burn-up, workstream pulses and analytics projected from the compiled plan and history |
| [0019. Verified delivery across repository boundaries](0019-release-availability.md) | Accepted with amendments; disposition recorded in [ADR 0019](../decisions/0019-release-availability.md), awaiting human-merge ratification | Per-edge delivery evidence, replay and dispatch, held consumers and mixed-version migration |
| [0020. Published default-branch read scope](0020-published-read-scope.md) | Accepted and implemented. Decision in [ADR 0020](../decisions/0020-published-read-scope.md). A live run reads the default-branch allowlist from GitHub. | Default-branch allowlist fetched from GitHub, clone-time planning, and the C2 and C6 amendments |
| [0021. Binary-complete distribution and skill contracts](0021-skill-contracts.md) | Proposed | Installable crate, platform executables, skill archives for planning, execution and Explorer, and a release inventory. [Decision request](../decisions/0021-skill-contracts.md) |
| [0022. Portable builds and dependency governance](0022-portable-builds.md) | Proposed | Repository portability checks, contributor guide and reviewed dependency inventory. [Decision request](../decisions/0022-portable-builds.md) |
| [0023. Distribution evidence export and Axio adoption](0023-distribution-shadow.md) | Proposed | Optional shadow adapter and comparison records. [Decision request](../decisions/0023-distribution-shadow.md) |
| [RC-3 delivery plan](rc3-plan.md) | Proposed | TD, TP and TA dependencies and verification |

_Table 1. Proposed changes. Completion evidence and issue sources are independent of the milestone rollout._

Use the RFC status to determine whether a proposal has been accepted.

## Template

Use the same sections for each proposal. Keep design decisions and implementation details distinct so reviewers can agree on the behavior before reviewing the mechanism.

1. **Summary.** State who needs the change and what they should be able to do.
2. **Design proposal.** Specify observable behavior and authority. Identify the affected contracts and meaningful alternatives if the proposal changes an existing decision.
3. **Technical design.** Describe data, interfaces, failure behavior, and compatibility.
4. **Verification and rollout.** Give cases that can be reproduced and a path to adoption.
5. **Open decisions.** Name what still needs agreement, or omit the section when everything is settled.

Add the house YAML frontmatter with a title, summary, type, status, creation date and related references. Keep the first implementation narrow enough that each remaining question can be answered on its own.
