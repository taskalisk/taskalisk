---
id: ADR-0020
title: "Accept published default-branch read scope"
status: accepted
date: 2026-12-19
deciders: James Ross
related:
  - RFC-0020
  - taskalisk/taskalisk#523
  - taskalisk/taskalisk#545
  - flyingrobots/baker-street#46
---

# ADR-0020: Accept published default-branch read scope

## Context

A fresh clone of `taskalisk/taskalisk` could not compile its own backlog because `#523` names `flyingrobots/baker-street#46` and the default C2 scope was the home owner only. The flags that widen scope are secure but undiscoverable from the documented first-run command. Before the shared loader, doctor and execute preflight also built a home-owner-only scope.

The list of repositories a project depends on is a property of the project. It must be discoverable by a fresh clone, reviewed like other authority files, and fetched from GitHub rather than from the working tree or operator host settings.

This record accepts the published allowlist. Live planning, doctor, and execute preflight share that loader. A missing published file keeps the home owner plus CLI flags on commands that accept them. Doctor still rejects the plan-style flags. Operator settings do not grant read scope.

## Decision

Accept RFC-0020 (Editor’s Edition).

A repository may publish `.taskalisk/scope.toml` on its default branch. Live runs fetch the regular-file blob at that path from GitHub at the default-branch commit SHA and union it with the home owner and any `--trust-owner` / `--trust-repo` flags. An additive operator-local grant remains accepted future behaviour and is not shipped. The working-tree copy and any repository `settings.toml` (checkout or default-branch) are never parsed as authority. A symlink, directory, or submodule at the published path fails closed.

C2 and C6 are amended as stated in the RFC. C6 is amended only so C2 repository scope may also come from the published allowlist. Agent argv, gate commands, sandbox paths, broker paths, and the App key path stay in operator settings outside the checkout.

The shipped C2 sources are the home owner, the published regular-file allowlist, and this run’s CLI flags. The first published list for this repository is exactly `flyingrobots/baker-street`. Operator settings do not grant read scope. A repository `settings.toml` cannot grant read scope.

C1 still runs after admission. Admitting a repository makes that repository’s `OWNER` association count. This decision does not change C1.

## Consequences

- Merging the decision alone did not change live planning. A documented `taskalisk plan --repo .` succeeds on a fresh clone only after the published file is on the default branch.
- Doctor, execute preflight, and the other live commands share the same scope.
- Receipts and captures record the default-branch commit and the digest of the published bytes parsed.
- Default-branch mergers gain the ability to change the project’s default read scope; that authority is equivalent to the ability to change the planner.
- C1 still runs. An `OWNER` of an admitted repository is trusted under current C1.
- C6 executable settings and the existing working-tree refusals remain. C6 is amended so the published allowlist can supply C2 scope.
- One-run exceptions continue to use the existing CLI flags.
- The threat-model C2 and C6 text is the binding shipped policy.

## Status

Accepted and implemented by `taskalisk/taskalisk#576`. A missing published file keeps the home owner plus CLI flags.
