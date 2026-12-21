---
id: ADR-0021
title: "Binary-complete distribution and skill contracts"
summary: "Put domain operations in the installed executable."
type: decision
visibility: public
status: draft
stage: draft
created: 2026-12-20T15:08:00-08:00
disposition: null
rfc: RFC-0021
supersedes: []
plan: null
related: [../rfc/0021-skill-contracts.md, ../rfc/rc3-plan.md]
---

# ADR-0021 · Binary-complete distribution and skill contracts

**Proposed for review.** RC-3 TD · [Proposal](../rfc/0021-skill-contracts.md) · [Delivery plan](../rfc/rc3-plan.md#td)

## Context

A checkout can conceal an absent operation. A planning skill can appear to succeed by calling a sibling script or reconstructing a transition from local state. The released executable then cannot reproduce the result.

## Proposed decision

Put domain operations in the installed executable. Ship first-party core skills as guidance plus data. Evaluate the declared contract inside each skill invocation before releasing any domain effect.

Require the planning, execution and Explorer migrations for RC-3. Give the binary a separately versioned graph export capability. Explorer can request a declared external viewer for presentation. Export and verification work without it.

## Alternatives considered

Mandatory Node preflight adds an interpreter and permits the operation to run in a different process with different inputs. Global SDL equality causes unrelated additions to break installed skills. Keep exact identity for forensic comparisons.

## Consequences

Each capability now needs a maintainer and behavioral fixtures. The core profile loses script-based workarounds. A missing operation becomes visible product work.

## Adoption boundary

Start with one planning skill, then instantiate the migration for every inventory row. Release only after the full matrix passes. On regression restore the previous tested executable and matching archives together, checking store compatibility before downgrade. Never silently rewrite user data.

## Settlement criteria

Review the complete RFC including the baseline amendments. Retain evidence for each control on the same candidate. A counterexample, changed input or missing observation keeps the corresponding claim open. Revisit the proposal if it changes an existing public contract.

## Ratification

Ratification adopts the design in [TD](../rfc/0021-skill-contracts.md) at the reviewed revision. Implementation acceptance requires the [numbered control records](../rfc/rc3-plan.md#td) separately. Record the owner, date, reviewed revision, disposition and any superseded decision when decided. This draft grants no operational authority.
