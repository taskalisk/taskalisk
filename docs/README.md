---
title: Taskalisk documentation
summary: Index of Taskalisk format specifications, security policy, command and claim references, design proposals, and architecture decision records.
type: reference
audience: users, operators, and contributors navigating Taskalisk documentation
visibility: public
authors: [James Ross, Gemini 4 Carbon]
created: 2026-11-01T00:00:00Z
updated: 2026-12-20T11:38:00Z
related: [../README.md, ../CONTRIBUTING.md, ../GLOSSARY.md]
---

# Documentation

This directory holds Taskalisk's durable specifications, operator references, requests for comments (RFCs), and architecture decision records (ADRs). Table 1 routes each reader job to its authoritative page.

| Document | Path | Primary job |
| --- | --- | --- |
| [Taskalisk FAQ](FAQ.md) | `docs/FAQ.md` | Explanation: common questions from first-time visitors, contributors, and operators |
| [Issue-DAG frontmatter model](frontmatter-model.md) | `docs/frontmatter-model.md` | Reference: the tool-neutral `issue-dag/2` frontmatter format |
| [Design proposals and RFC index](rfc/README.md) | `docs/rfc/README.md` | Index of RFCs and the RFC authoring template |
| [Planning and completion glossary](../GLOSSARY.md) | `GLOSSARY.md` | Definitions for Taskalisk planning, milestone, workstream, and completion vocabulary |
| [Threat model and security policy](threat-model.md) | `docs/threat-model.md` | Binding trust, scope, and sandbox security controls |
| [Parley output contract reference](topics/output/README.md) | `docs/topics/output/README.md` | Reference: every JSON line the binary writes, its schemas, errors, and exit statuses |
| [Output contract test plan](topics/output/test-plan.md) | `docs/topics/output/test-plan.md` | Contract ledger mapping output requirements to their implementing tests |
| [Verify Cargo source packages](topics/source-packages/README.md) | `docs/topics/source-packages/README.md` | How-to: verify the exact Cargo archive closure outside its workspace |
| [Same-host task reservations](topics/claims/README.md) | `docs/topics/claims/README.md` | Reference: same-host task and resource leases in Git Locks, guarded renewal, and the trusted publisher |
| [Coordinated claim journal](topics/claims/journal.md) | `docs/topics/claims/journal.md` | Reference: signed claim records, verification, and outcomes on a dedicated Git remote |
| [Multi-host claim coordinator](topics/claims/coordinator.md) | `docs/topics/claims/coordinator.md` | Reference: multi-host execution authority, roles, authority time, barriers, and operator recovery |
| [Mission manifests](topics/missions.md) | `docs/topics/missions.md` | Reference: mission manifests, out-of-scope pin stores, amendments, and verification evidence |
| [Compiler finding codes](topics/findings/README.md) | `docs/topics/findings/README.md` | Reference: every document, run, and body finding code of `issue-dag-core` and its remediation |
| [Generated container views](views.md) | `docs/views.md` | Reference (proposed): generated milestone and ROADMAP comments, board rules, write protocol, and `doctor` checks |
| [ADR 0001: Rust issue-dag contract](decisions/0001-rust-issue-dag-contract.md) | `docs/decisions/0001-rust-issue-dag-contract.md` | Decision: rebuild Taskalisk in Rust around a versioned contract |
| [ADR 0002: Parley output contract](decisions/0002-parley-output-contract.md) | `docs/decisions/0002-parley-output-contract.md` | Decision: adopt Parley JSON Lines as the binary output contract |
| [ADR 0003: Milestone and roadmap upkeep](decisions/0003-milestone-and-roadmap-upkeep.md) | `docs/decisions/0003-milestone-and-roadmap-upkeep.md` | Decision (proposed, revision 3): keep milestones and ROADMAP current as generated views |
| [ADR 0004: Views in a generated comment](decisions/0004-views-live-in-a-generated-comment.md) | `docs/decisions/0004-views-live-in-a-generated-comment.md` | Decision: publish views to one generated comment per container |
| [ADR 0005: Publish with the workflow token](decisions/0005-publish-with-the-workflow-token.md) | `docs/decisions/0005-publish-with-the-workflow-token.md` | Decision: authenticate view publication with the workflow token without adding a trust entry |
| [ADR 0006: Exempt generated writes from proposals](decisions/0006-generated-writes-are-exempt-from-propose-then-apply.md) | `docs/decisions/0006-generated-writes-are-exempt-from-propose-then-apply.md` | Decision: updates to the generated view comment require no manual proposal |
| [ADR 0007: Bulk-write guard classification](decisions/0007-the-bulk-write-guard-classifies-changes.md) | `docs/decisions/0007-the-bulk-write-guard-classifies-changes.md` | Decision: classify why a generated view changed before bulk publication |
| [ADR 0008: Build approved source in CI](decisions/0008-build-the-approved-source-revision.md) | `docs/decisions/0008-build-the-approved-source-revision.md` | Decision: CI builds the approved Rust revision from source |
| [ADR 0009: Observational native milestones](decisions/0009-native-milestones-are-observational.md) | `docs/decisions/0009-native-milestones-are-observational.md` | Decision: treat native GitHub milestones as observational metadata in v1 |
| [ADR 0010: Table board with dependency graph](decisions/0010-a-table-board-with-a-dependency-graph.md) | `docs/decisions/0010-a-table-board-with-a-dependency-graph.md` | Decision: render container boards as tables while retaining the dependency diagram |
| [ADR 0011: Review revised candidates before merge](decisions/0011-review-the-revised-candidate-before-merging.md) | `docs/decisions/0011-review-the-revised-candidate-before-merging.md` | Decision: merge verification procedure recorded for pull requests `#147` and `#148` |
| [ADR 0012: Narrow gates, acceptance, and view scope](decisions/0012-keep-gates-acceptance-and-view-scope-narrow.md) | `docs/decisions/0012-keep-gates-acceptance-and-view-scope-narrow.md` | Decision: add no new gate type, no automatic issue closing, and no cross-repository views |
| [ADR 0013: Root, failure scope, and board partition](decisions/0013-define-the-root-failure-scope-and-board-partition.md) | `docs/decisions/0013-define-the-root-failure-scope-and-board-partition.md` | Decision: define the strict root, failure matrix, and board column partition |
| [ADR 0014: Parse golden Mermaid diagrams in CI](decisions/0014-parse-golden-mermaid-diagrams-in-ci.md) | `docs/decisions/0014-parse-golden-mermaid-diagrams-in-ci.md` | Decision: validate committed Mermaid `.mmd` views with a pinned CLI and browser in CI |
| [ADR 0015: Task claiming](decisions/0015-task-claiming.md) | `docs/decisions/0015-task-claiming.md` | Decision: task lease eligibility, same-host coordination, and multi-host pilot boundaries |
| [ADR 0016: Transparent repository moves](adr/0016-transparent-repository-moves.md) | `docs/adr/0016-transparent-repository-moves.md` | Decision: preserve Taskalisk graphs across verified GitHub repository moves |
| [ADR 0016 follow-on ideas](adr/0016-transparent-repository-moves-cool-ideas.md) | `docs/adr/0016-transparent-repository-moves-cool-ideas.md` | Deferred experiments for multi-move and cross-forge repository migrations |
| [ADR 0017: Witnessed view publication and drift repair](adr/0017-witnessed-view-publication-and-drift-repair.md) | `docs/adr/0017-witnessed-view-publication-and-drift-repair.md` | Decision: witness-gated container view publication and reconciliation |
| [ADR 0018: External milestone members](adr/0018-external-milestone-members.md) | `docs/adr/0018-external-milestone-members.md` | Accepted policy for future read-only external task membership (current renderer still refuses external children) |
| [ADR 0019: Cross-repository release availability](decisions/0019-release-availability.md) | `docs/decisions/0019-release-availability.md` | Decision: require verified release delivery before unblocking cross-repository consumers |
| [RFC 0020: Published default-branch read scope](rfc/0020-published-read-scope.md) | `docs/rfc/0020-published-read-scope.md` | Accepted and implemented: a live run reads the default-branch `.taskalisk/scope.toml` from GitHub and unions it with the home owner and CLI flags |
| [ADR 0020: Published read scope](decisions/0020-published-read-scope.md) | `docs/decisions/0020-published-read-scope.md` | Accepted decision: published default-branch read scope, implemented by the shared loader |
| [ADR 0019 follow-on ideas](decisions/0019-release-availability-cool-ideas.md) | `docs/decisions/0019-release-availability-cool-ideas.md` | Follow-on release leverage, counterfactual planning, and release-pressure reports |
| [Adopted view decision rulings](decisions/decision-rulings.md) | `docs/decisions/decision-rulings.md` | Adopted contract behind ADRs 0008–0013 (failure matrix, board predicates, clarifications to 0004–0007) |
| [Council packet for rounds 2 and 3](decisions/council/README.md) | `docs/decisions/council/README.md` | Historical counsel submissions, evidence snapshots, and provisional records |
| [Views decisions ledger](decisions/decisions-ledger.md) | `docs/decisions/decisions-ledger.md` | Conclusions, required actions, and round-by-round counsel ledger for container views |
| [Views counsel request](decisions/decisions-request.md) | `docs/decisions/decisions-request.md` | Closed counsel brief for container views (no decision remains open after round 3) |
| [Binary-complete distribution and skill contracts](rfc/0021-skill-contracts.md) | [ADR 0021](decisions/0021-skill-contracts.md) | Proposed RC-3 TD design and decision request |
| [Portable builds and dependency governance](rfc/0022-portable-builds.md) | [ADR 0022](decisions/0022-portable-builds.md) | Proposed RC-3 TP design and decision request |
| [Distribution evidence export and Axio adoption](rfc/0023-distribution-shadow.md) | [ADR 0023](decisions/0023-distribution-shadow.md) | Proposed RC-3 TA design and decision request |
| [RC-3 delivery plan](rfc/rc3-plan.md) | `docs/rfc/rc3-plan.md` | Proposed distribution work and verification controls |

_Table 1. Durable Taskalisk documentation pages grouped by reference topic and decision history. Living references describe behavior on `main`, while ADRs and RFCs record design decisions._

For shipped user-visible changes by version, see the [release changelog](../CHANGELOG.md); for contributor workflow and test commands, see the [contributor guide](../CONTRIBUTING.md).
