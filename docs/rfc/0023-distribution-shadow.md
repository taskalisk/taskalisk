---
id: RFC-0023
title: "Distribution evidence export and Axio adoption"
summary: "Use Axio as a first-party development dependency."
type: explanation
visibility: public
status: draft
stage: draft
created: 2026-12-20T15:08:00-08:00
related: [../decisions/0023-distribution-shadow.md, rc3-plan.md]
---

# RFC-0023 · Distribution evidence export and Axio adoption

**Proposed for review.** RC-3 TA · [Decision request](../decisions/0023-distribution-shadow.md) · [Delivery plan](rc3-plan.md#ta)

## Summary

First-party CI should use the tools the maintainers trust. Installing Taskalisk should never require adopting the maintainer’s tooling stack. The accepted integration also reserves existing admission authority during shadow comparison.

## Design proposal

Use Axio as a first-party development dependency. Export portable evidence outside the runtime and initially compare Axio decisions in shadow. Keep release execution and authority in the existing controller.

## Amendments against the baseline

[Existing admission](../topics/output/README.md) addresses a merge subject. A distribution subject identifies actual package, archive and executable bytes. Preserve that distinction when comparing decisions. A merge receipt cannot stand in for a release verdict. If no matching authoritative distribution decision exists, record the comparison as incomparable. Keep [verified delivery](../decisions/0019-release-availability.md) separate from both decisions.

For the WG05 and AX06 prerequisites, [published scope](../decisions/0020-published-read-scope.md) at `dccc833b` includes only `flyingrobots/baker-street` beyond the home owner. A live dependency on the new repositories needs reviewed scope first. A one-run planning grant cannot change doctor or executor authority. No activation or release credential belongs in the comparison job.

## Technical design

Follow [Axio × Taskalisk RFC II](https://github.com/flyingrobots/axio/blob/main/docs/rfc/axio-x-taskalisk/Axio-x-Taskalisk-RFC-II.md). Build the exporter as a development tool or isolated CI step. The installed CLI, crate installation path and core skills must have no Axio linkage or subprocess requirement. Wesley owns all SDL compilation during authoring. Consume checked-in outputs in source installation. Generated contracts accompany fixtures.

## Candidate lifecycle

1. Freeze source, policy reference, scenario matrix and artifact identities after packaging.
2. Attach independent observations to exact candidate bytes using AX profile mappings. Keep unsupported or missing records visible.
3. Capture the existing controller's outcome before comparing. Pass immutable copies to the optional evaluator. Isolate credentials, status channels and time limits from the authoritative job.
4. Record both outcomes, evaluator diagnostics, decision references, policy identity and candidate identity. Distinguish agreement, differing outcomes, incomparable subjects and unavailable evaluation. Compare only like subjects and cuts.
5. Publish a non-authoritative comparison with no release credential. Preserve legacy status even on timeout, malformed output or negative shadow eligibility.

## Promotion boundary

Required CI tests can exercise Axio integration, fixtures and replay. The shadow candidate verdict remains observational. To promote, obtain an explicit owner decision covering profile revision, authoritative status name, refusal behavior, timeouts, exception policy, recovery owner and rollback procedure. Require a complete platform matrix, independently reproduced negative and positive cases, documented discrepancy dispositions and an exercised rollback. Never silently fall back to approval during an enforced outage. Confirm the current candidate still matches the evaluated one immediately before any authorized publication.

## Per-skill migration card

For each TD inventory row, create one container with a named archive. Record capability pairs, observed external reads and subprocesses, a concrete success scenario, a refusal scenario and independent state observations. File a separate product task for each missing capability. Re-run against the extracted artifact on every supported OS. Link the resulting evidence to the candidate before closing the container.

## Verification obligations

Each numbered obligation is normative. Its controls are minimum cases. Record the subject, input identities, expected and observed results, implementation identity and durable evidence reference for each run. Missing observations leave the obligation open.

### TA01 · Export candidate records

CI MUST emit candidate-bound records without adding user prerequisites.

- **Positive control** — Consume an exported file offline
- **Negative control** — Run the installed product with Axio absent
- **Evidence** — Export sample and runtime audit

### TA02 · Compare in shadow

Shadow execution MUST leave existing admission unchanged.

- **Positive control** — Compare equal and differing decisions
- **Negative control** — Inject timeout and malformed result and preserve legacy status
- **Evidence** — Comparison matrix

### TA03 · Exercise rollback

Promotion MUST remain a separate authorized decision.

- **Positive control** — Disable the comparison and reproduce legacy behavior
- **Negative control** — Reject attempted publication from shadow output
- **Evidence** — Rollback transcript and decision request

## Rollout and recovery

Enable comparison for an explicitly selected candidate. Disable the isolated job to roll back shadow collection. Preserve all prior records. Stop at a promotion request, with no automatic transfer of authority.
