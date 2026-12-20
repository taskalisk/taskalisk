---
id: ADR-0023
title: "Distribution evidence export and Axio adoption"
summary: "Use Axio as a first-party development dependency."
type: decision
visibility: public
status: draft
stage: draft
created: 2026-12-20T15:08:00-08:00
disposition: null
rfc: RFC-0023
supersedes: []
plan: null
related: [../rfc/0023-distribution-shadow.md, ../rfc/rc3-plan.md]
---

# ADR-0023 · Distribution evidence export and Axio adoption

**Proposed for review.** RC-3 TA · [Proposal](../rfc/0023-distribution-shadow.md) · [Delivery plan](../rfc/rc3-plan.md#ta)

## Context

First-party CI should use the tools the maintainers trust. Installing Taskalisk should never require adopting the maintainer’s tooling stack. The accepted integration also reserves existing admission authority during shadow comparison.

## Proposed decision

Use Axio as a first-party development dependency. Export portable evidence outside the runtime and initially compare Axio decisions in shadow. Keep release execution and authority in the existing controller.

## Alternatives considered

Embedding an evaluator in each skill duplicates policy. Requiring users to install the CI evaluator couples unrelated release schedules. Treating a shadow failure as a veto changes authority without review.

## Consequences

Maintainers may pin Axio and require its development tests. They must label comparisons correctly and retain the existing decision path until promotion. Standalone users can ignore the integration.

## Adoption boundary

Enable comparison for an explicitly selected candidate. Disable the isolated job to roll back shadow collection. Preserve all prior records. Stop at a promotion request, with no automatic transfer of authority.

## Settlement criteria

Review the complete RFC including the baseline amendments. Retain evidence for each control on the same candidate. A counterexample, changed input or missing observation keeps the corresponding claim open. Revisit the proposal if it changes an existing public contract.

## Ratification

Ratification adopts the design in [TA](../rfc/0023-distribution-shadow.md) at the reviewed revision. Implementation acceptance requires the [numbered control records](../rfc/rc3-plan.md#ta) separately. Record the owner, date, reviewed revision, disposition and any superseded decision when decided. This draft grants no operational authority.
