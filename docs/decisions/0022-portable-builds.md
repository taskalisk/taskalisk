---
id: ADR-0022
title: "Portable builds and dependency governance"
summary: "Classify resolved inputs by distribution boundary."
type: decision
visibility: public
status: draft
stage: draft
created: 2026-12-20T15:08:00-08:00
disposition: null
rfc: RFC-0022
supersedes: []
plan: null
related: [../rfc/0022-portable-builds.md, ../rfc/rc3-plan.md]
---

# ADR-0022 · Portable builds and dependency governance

**Proposed for review.** RC-3 TP · [Proposal](../rfc/0022-portable-builds.md) · [Delivery plan](../rfc/rc3-plan.md#tp)

## Context

A path string can be a negative fixture, a legitimate workspace edge or an unrecorded machine dependency. Text searches cannot distinguish them. A vendor manifest can also claim its own approval.

## Proposed decision

Classify resolved inputs by distribution boundary. Use registry dependencies by default, allow contained workspace development and admit vendored exceptions only with independently established approval over exact content.

## Alternatives considered

Reject a blanket path ban because it breaks legitimate fixtures. Reject approver names as evidence because the proposed change controls those strings. A hook remains useful for rapid feedback.

## Consequences

Maintainers own the exceptions and policy history. A changed tree needs fresh review. Repositories with no vendor directory can enforce absence immediately.

## Adoption boundary

Enable relocation and registry checks first. Keep new vendor entries closed until the manifest and review controls pass. If a verifier regresses, restore the last reviewed policy and verifier or hold affected changes.

## Settlement criteria

Review the complete RFC including the baseline amendments. Retain evidence for each control on the same candidate. A counterexample, changed input or missing observation keeps the corresponding claim open. Revisit the proposal if it changes an existing public contract.

## Ratification

Ratification adopts the design in [TP](../rfc/0022-portable-builds.md) at the reviewed revision. Implementation acceptance requires the [numbered control records](../rfc/rc3-plan.md#tp) separately. Record the owner, date, reviewed revision, disposition and any superseded decision when decided. This draft grants no operational authority.
