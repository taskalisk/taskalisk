---
id: RFC-0020
title: "Published default-branch read scope"
summary: "Let a repository publish a reviewed default-branch allowlist so a fresh clone can plan across the repositories that its backlog actually names, without reading checkout files or operator host settings."
type: explanation
visibility: public
status: accepted
stage: accepted
created: 2026-12-18T23:38:43-08:00
accepted: 2026-12-19
related:
  - taskalisk/taskalisk#523
  - taskalisk/taskalisk#545
  - flyingrobots/baker-street#46
  - ../threat-model.md
  - README.md
  - ADR-0020
---

# RFC-0020: Published default-branch read scope

**Editor’s Edition.** This page records the accepted design. The loader in `taskalisk/taskalisk#576` implements it.

## Executive summary

A fresh clone of `taskalisk/taskalisk` cannot compile its own backlog. Issue `#523` names `flyingrobots/baker-street#46`, and the default read scope is the home owner only. The flags that widen scope are secure but undiscoverable from the documented first-run command.

This RFC accepts that the home repository may publish `.taskalisk/scope.toml` on its default branch. A live planner fetches that file from GitHub at the default-branch commit SHA and unions it with the home owner and any `--trust-owner` / `--trust-repo` flags. An additive operator-local grant remains accepted future behaviour (R-013) and is not shipped. The working-tree copy, any checkout `settings.toml`, and any default-branch `settings.toml` are never parsed as authority.

Live planning, doctor, and execute preflight now share that published loader. A missing published file keeps the home owner plus `--trust-owner` and `--trust-repo` on commands that accept those flags. Doctor still rejects the plan-style flags. Operator settings do not grant read scope. `docs/threat-model.md` C2 and C6 are the binding shipped policy.

The published file is a C2 declaration only. C1 still runs after a repository is admitted. Admitting a repository makes that repository’s `OWNER` association count under current C1. C6 is amended so C2 may also come from the published allowlist; agent argv, gate commands, sandbox paths, broker paths, and the App key path stay in operator settings outside the checkout. One-run exceptions stay on the CLI flags.

## Motivation

Read scope (C2) and author trust (C1) are separate gates. C2 decides which repositories may be fetched. C1 decides whose issues inside that scope may become nodes. Today C2 defaults to the home owner and extends only with CLI flags. Ordinary `taskalisk plan` loads no configuration file for the decision.

That design is secure for an operator who already knows the flags. It fails for the documented first run. `README.md` and `AGENTS.md` show a build step, then `target/release/taskalisk plan --repo .`. This head has no FAQ page. On 2026-12-19 the installed 0.1.0 binary, run as `taskalisk plan --repo . --human` from a checkout of this repository against live GitHub, exited 2. The finding named `taskalisk/taskalisk#523` and the unread reference `flyingrobots/baker-street#46`. The error remedies said to fix the named references and the frontmatter violation. They did not name `--trust-repo`. At that time doctor still built a home-owner-only scope and rejected the plan-style flag. Issue `#545` recorded the doctor and execute preflight gap. The shared loader closes the scope half of that gap. Doctor still rejects the plan-style flags.

The list a project needs is a property of the project, not of one laptop. A home-directory file cannot teach a fresh clone. A checkout file can be dirty, on a feature branch, or supplied by an opened pull request. Execute already treats that class of file as hostile. The remaining candidate is a file on the default branch, fetched from GitHub at a named commit, and restricted to a pure read-scope allowlist.

## Goals

These goals are the implemented behaviour. The FAQ page is not on this branch, so its remedies are unchanged here.

- A fresh clone of a repository whose default branch publishes a valid `.taskalisk/scope.toml` can run the documented `taskalisk plan --repo .` and follow the references that list admits.
- A missing published file preserves today’s default: home owner plus CLI flags.
- An unreadable, oversized, or invalid published file fails the run closed.
- Plan, doctor, edit, parked, views, audit, and execute preflight use the same admitted scope.
- C1 author and editor trust remains independent of C2 repository scope: C1 still runs, and admitting a repository does not skip it.
- Agent argv, gate commands, sandbox paths, broker paths, and the GitHub App key path remain in operator settings outside the checkout.
- Every live receipt names the default-branch commit, the published file’s presence and digest of the bytes parsed (or absence), and the admitted owners and repositories by source.

## Non-goals

- Changing C1, C3, C17, or C18.
- Putting commands, host paths, tokens, or the App key in any repository file.
- Making a home-directory operator settings file, or `--config-dir`, the project's default read list.
- Inferring scope from token permissions, frontmatter, or CODEOWNERS.
- Automatically inheriting an upstream list into a fork.
- Replacing the CLI flags for one-run exceptions.
- Deciding delivery across repository boundaries (RFC 0019).

## Proposed design

The planner builds one read scope before discovery. The home owner is always present. The published default-branch list may add owners or repositories. CLI flags may add more for this run. An operator settings file outside the checkout may add a local grant for that operator. The working tree never contributes. A repository `settings.toml` never contributes.

### Published file

Path: `.taskalisk/scope.toml` on the home repository’s default branch.

Version 1 schema (strict):

```toml
version = 1
repositories = ["flyingrobots/baker-street"]
owners = []
```

- Prefer `repositories`. Use `owners` only when the project truly plans every repository under that owner.
- `owners` and `repositories` are arrays. An owner is an L1 name: one or more ASCII letters, digits, `_`, `.`, or `-`. A repository is `owner/repo` with two L1 parts. This is the same grammar `--trust-owner` and `--trust-repo` already use.
- The parser rejects unknown keys, missing or unsupported `version`, a non-array `owners` or `repositories`, an empty name, a name outside that grammar, a URL-shaped string, `*`, a three-segment name, a bare repository name, an owner containing `/`, and files larger than 16 KiB.
- Names compare case-insensitively, matching GitHub.
- The file contains no login allowlist, no command, and no host path.

The first published list for this repository is exactly `repositories = ["flyingrobots/baker-street"]` with `owners = []`.

### Fetch rule

A live run resolves the home repository, asks GitHub for its default branch and current commit SHA, and reads `.taskalisk/scope.toml` at that SHA. The published input is the regular-file blob at that path on that commit. The receipt digest is the digest of the bytes actually parsed.

The contents API may be used only when the response is that regular-file blob. GitHub’s contents API follows an in-repository symlink and can return another path’s bytes while reporting the symlink blob identity. A symlink, directory, submodule, or other non-regular object at `.taskalisk/scope.toml` fails the run closed. Followed content is never parsed. The GitHub `sha` of a followed response is not the published digest.

The planner never parses the working-tree copy, never runs `git show` against a local branch as authority, and never reads `.taskalisk/settings.toml` from the checkout or the default branch. If a working-tree copy exists, the run ignores it as authority and reports that it was ignored. The regular-file blob is the only published input.

Absence means a confirmed missing path after the repository and the default-branch commit were read successfully. On this public repository, HTTP 404 for that missing path is the ordinary absence signal. Any other contents error fails closed, including an unreadable response and a 404 that is not a confirmed missing path after those successful reads.

| Observation | Result |
|-------------|--------|
| Confirmed missing path at the pinned commit | No published list. Scope = home owner + CLI flags, plus any additive operator grant. |
| Regular-file blob present and valid | Union published owners and repositories into the scope. |
| Regular-file blob present and invalid, oversized, or not UTF-8 | Fail closed. Do not plan. |
| Symlink, directory, submodule, or other non-regular object | Fail closed. Do not parse followed content. |
| GitHub unavailable, default-branch commit unresolvable, or any contents error other than a confirmed missing path | Fail closed. |
| Working-tree copy present | Ignore as authority and report that it was ignored. |

### Effective scope

The union of:

1. the home repository’s owner,
2. `owners` and `repositories` from a present and valid published regular-file blob,
3. `--trust-owner` and `--trust-repo` on this run,
4. an additive read-scope grant from operator settings outside the checkout, when that operator file supplies one.

CLI flags widen only. They do not narrow the published list and do not rewrite the file. The local operator grant is also additive only. It cannot replace or narrow the published project default. Current shipped operator settings do not grant read scope. R-013 is accepted future behaviour, not current behaviour.

Admission is not authorization: if the token cannot read an admitted repository, the run fails closed.

C1 still runs after a repository is in scope. Publishing or admitting a repository does not skip C1. Admitting a repository makes that repository’s `OWNER` association count. C1 still drops authors and editors who fail C1.

### Shared loader

The published loader sits in front of the existing C2 builder used by plan and the other live commands. Live doctor and execute preflight use the same loader, closing the gap recorded in `#545`. Offline replay uses the scope recorded in the bundle or evaluation record and does not refetch.

### What execute continues to refuse

`load_operator_settings` still requires the operator directory and `settings.toml` to sit outside the worktree, notices checkout `.taskalisk/settings.toml` with `symlink_metadata`, and never parses it. Repository settings cannot supply the agent, sandbox, or broker, and they cannot supply read scope. The App key path remains an absolute host path in operator settings. The published allowlist is a C2 declaration, not a C6 settings file. An operator-local read-scope grant, if implemented, comes only from that outside operator file and is additive.

### Error text

An out-of-scope finding names the reference and the grants that would admit it: publish or update `.taskalisk/scope.toml` on the default branch, or pass `--trust-repo` / `--trust-owner` for this run. R-013 is not implemented, so operator settings are not a remedy.

The findings reference names the published file and the CLI flags. FAQ remedies wait on `docs/FAQ.md`, which is not on this branch.

### Policy amendments

The threat model now carries these amendments. Operator settings still do not grant read scope.

**C2** (amended): The scope is the home owner, extended with the published default-branch regular-file allowlist fetched from GitHub at the default-branch commit, and with `--trust-owner` and `--trust-repo`. An additive operator-local grant remains accepted future behaviour. The declaration is the reviewed file, the flags, or both. Out-of-scope issues are never fetched.

**C6** (amended): Agent argv, gate commands, sandbox paths, broker paths, and the App key path come only from the operator configuration directory. C1 login allowlists stay operator or CLI declarations. C2 repository scope may also come from the published allowlist. A repository `settings.toml` remains unable to supply commands, host paths, login allowlists, or read scope. Operator settings do not currently grant read scope.

**Core invariant**: Taskalisk fetches an issue only when its repository is inside a scope assembled from the home owner, a regular-file GitHub blob at the home default-branch commit, and this run’s CLI flags. It never takes that scope from the working tree or from a repository `settings.toml`.

### Requirements

| ID | Level | Requirement |
|----|-------|-------------|
| R-001 | MUST | A live compile loads `.taskalisk/scope.toml` only as the regular-file blob from GitHub at the home repository’s default-branch commit SHA. A symlink, directory, submodule, or other non-regular object fails closed. |
| R-002 | MUST | A confirmed missing published file leaves the default scope as the home owner plus CLI flags, plus any additive operator grant. |
| R-003 | MUST | An unreadable or invalid published file, and any contents error other than a confirmed missing path, fails the run closed and fetches no issue the home-owner default would have refused. |
| R-004 | MUST | The working-tree copy of `.taskalisk/scope.toml` is never parsed as authority. |
| R-005 | MUST | Neither checkout nor default-branch `.taskalisk/settings.toml` supplies read scope, login trust, agent argv, or host paths. |
| R-006 | MUST | Plan, doctor, edit, parked, views, audit, and execute preflight use the same admitted scope. |
| R-007 | MUST | C1 author and editor checks still run for every issue in an admitted repository. An `OWNER` of an admitted repository is trusted under current C1. |
| R-008 | MUST | The receipt and capture record the default-branch name and commit, the published file’s presence and the digest of the bytes parsed (or absence), and the admitted owners and repositories by source. |
| R-009 | MUST | Offline replay uses the recorded scope and does not refetch the published file. |
| R-010 | MUST | An out-of-scope finding names the reference and the published-file or CLI grant that would admit it. |
| R-011 | MUST | The first published list for this repository names only `flyingrobots/baker-street` in `repositories` and leaves `owners` empty. |
| R-012 | MUST | A run reports when a working-tree `.taskalisk/scope.toml` exists and was ignored. |
| R-013 | MAY | Operator settings outside the checkout may add a local read-scope grant for that operator. The local grant is additive only; it cannot replace or narrow the published project default. Current shipped operator settings do not grant read scope. |
| R-014 | MUST | Published owner and repository names use the same L1 and `owner/repo` grammar as `--trust-owner` and `--trust-repo`. Other shapes are rejected. |

## Alternatives considered

| Alternative | Assessment |
|-------------|------------|
| Status quo (CLI flags only) | Insufficient for clone-time use. |
| Home-directory operator settings / `--config-dir` as project default | Fresh clone has no such file. Optional local grant remains available (R-013). |
| Working-tree `.taskalisk/scope.toml` | Rejected. A branch, dirty tree, or opened PR becomes authority. |
| Default-branch `.taskalisk/settings.toml` | Rejected. Mixes read scope with agent argv, host paths, and the App key. |
| Frontmatter or CODEOWNERS | Rejected. Frontmatter is attacker-writable (C17); CODEOWNERS is people, not scope (C18). |
| Implicit trust of every repository the token can read | Rejected. Token visibility is not a project declaration. |
| Published `.taskalisk/scope.toml` fetched at the default-branch commit | Accepted. |

## Impact and risks

Compatibility is preserved for repositories that publish no file. CLI flags remain additive. Receipts and captures gain fields.

The residual risk is that a default-branch merger can add a repository or owner to the list. That is the same class of authority that can change the planner or the skill. This repository currently publishes no CODEOWNERS file, so CODEOWNERS does not protect the unpublished path. Mitigations: review on the file, a receipt that names the commit and list, and CLI flags for one-run exceptions. A malicious published list can cause the planner to read issues in a repository the maintainers named. C2 still refuses every repository the list does not name. C1 still drops authors and editors who fail C1. An `OWNER` of an admitted repository is trusted under current C1. That is threat T06. Admitting a repository does not contain T06.

The loader makes up to five GitHub reads per live run for the repository metadata, the default-branch commit, the root tree, the `.taskalisk` tree and the `scope.toml` blob, stopping at the first missing entry. Failure modes remain fail-closed.

## Validation strategy

The proposal is false if a checkout file can widen scope, if a missing file changes today’s default, if an invalid published file still plans, or if doctor and plan disagree. Those four falsifiers stay. The implementation is also false unless all of the following hold:

- A confirmed missing published file keeps the home owner plus CLI flags.
- An invalid, oversized, non-UTF-8, symlink, directory, or submodule published path fails closed.
- A working-tree copy is not authority, and a present copy is reported as ignored.
- Default-branch `settings.toml` is not authority.
- An untrusted author inside an admitted repository still fails C1, and an `OWNER` of that repository is trusted under current C1.
- Plan and doctor admit the same scope.
- Replay uses the recorded scope and does not refetch.
- The receipt digest names the bytes parsed from the regular-file blob.
- Published names outside the L1 and `owner/repo` grammar are rejected.

The shared loader, fail-closed parser, working-tree ignore, settings refusal, and receipt fields must be tested before the file is published on this repository.

## Rollout

1. Accept this RFC and ADR-0020. That decision merge did not change live planning.
2. Implement the loader, shared command wiring, receipt fields, error remedies, and tests. A missing file keeps the home-owner default.
3. Teach doctor and execute the same scope.
4. Update the threat model, skill doctrine, README, and findings remedies. The FAQ update waits until `docs/FAQ.md` is on the default branch.
5. Publish `.taskalisk/scope.toml` listing only `flyingrobots/baker-street`.
6. After that file is on the default branch, confirm that a documented `taskalisk plan --repo .` compiles. The loader reads the default branch, so this check cannot pass from a feature branch alone.

Rollback of the compiler is a revert. Rollback of a published list is a reviewed merge that removes the entry.

## Closed questions

| ID | Decision |
|----|----------|
| Q-001 | Version 1 allows `owners`. This repository leaves it empty. |
| Q-002 | Operator settings outside the checkout may add a local additive grant (R-013). It cannot replace the published default. A repository `settings.toml` cannot grant read scope. Current shipped operator settings do not grant read scope. |
| Q-003 | CLI flags widen only. |
| Q-004 | Protect the file with CODEOWNERS if this repository already protects other authority files. This repository does not currently publish CODEOWNERS. |
| Q-005 | Pin the fetch to the default-branch commit SHA, and accept only the regular-file blob at `.taskalisk/scope.toml`. |
| Q-006 | The first list is exactly `flyingrobots/baker-street`. |

## Prior art

Default-branch contents fetch already used for CODEOWNERS. Checkout ignore already used for execute settings. Reviewed `.taskalisk/` configuration already documented for views enrollments. This RFC diverges from `#545` by refusing to make operator settings the project’s clone-time default. It does not close `#545`.
