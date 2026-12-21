---
title: Portable distribution delivery plan
summary: Candidate Taskalisk work for skill contracts, build portability and shadow comparison.
type: reference
visibility: public
status: draft
created: 2026-12-20T15:08:00-08:00
---

# Portable distribution delivery plan

Start by reproducing the first source-package failure, freezing the skill inventory and resolving the dependency graph. This proposal retains the seventeen original RC-3 keys and expands TD05 into product and migration tasks. Taskalisk owns these operations. The skills teach the workflows.

## Proposed order

The table includes two unresolved prerequisites in other repositories. TA01 requires WG05 in Wesley and TA02 requires AX06 in Axio. Keep those keys unresolved during import so filing the local rows alone cannot mark either draft ready. Both rows stay blocked until the [published scope](../decisions/0020-published-read-scope.md) permits those dependencies and the qualified edges are recorded. These are scheduling constraints only. The local draft alone cannot establish dispatch readiness.

| ID | Task | Depends on | Done when |
| --- | --- | --- | --- |
| TD01 | Inventory skills | — | Reconcile inventory with all shipped roots. Hide a skill from inventory and detect omission. Retain baseline and reproducer log. |
| TD02 | Publish capability catalog | TD01 | Run a supported pair after unrelated SDL change. Refuse an unimplemented revision. Retain catalog and behavioral vectors. |
| TD03 | Implement compatibility | TD02 | Exercise both zero exits. Distinguish 2 through 6 including parser errors. Retain exit and receipt snapshots. |
| TD04 | Guard operational dispatch | TD03 | Perform a declared mutation and inspect state. Refuse undeclared operation and compare unchanged store. Retain before and after observations. |
| TD05 | Verify coverage of all shipped skill migrations | TD05A, TD05B, TD05C | Execute each real workflow from Unicode paths with spaces. Reject a candidate missing any required skill. Remove one capability and observe no fallback. Retain per-skill scenario records. |
| TD06 | Verify published inputs | TD02 | Install exact package in isolated build stage. Omit embedded index and observe failed build. Retain package listing and installation log. |
| TD07 | Package release artifacts | TD05, TD06 | Rebuild identical skill archives and verify after transfer. Alter one member and reject before use. Retain inventory and SHA256SUMS. |
| TD08 | Exercise isolated consumers | TD07 | Exercise Linux, macOS and Windows plus source-installed binary. Keep compat working while breaking an operation and detect failure. Retain per-platform execution and effect records. |
| TP01 | Resolve dependency sources | — | Allow an internal workspace path. Reject external patch and link escape. Retain resolution report. |
| TP02 | Test portability | — | Run with a fresh home and LF outputs. Detect hard-coded checkout dependency while permitting a negative fixture. Retain relocation transcript. |
| TP03 | Unify license policy | TP01 | Compare accepted expressions and policy sets. Introduce one divergent identifier and fail. Retain policy differential. |
| TP04 | Verify vendor inventory | TP01 | Match independent encoders. Reject unlisted directory, missing license or changed byte. Retain golden vectors and coverage report. |
| TP05 | Establish independent approval | TP03, TP04 | Resolve a reviewed unchanged tree. Edit tree and digest without fresh review and block. Retain review observation. |
| TP06 | Exercise required checks | TP02, TP05 | Run from a clean checkout with explicit schema selection. Inject a forbidden tool or remove merge base and fail. Retain CI controls and contributor guide. |
| TA01 | Export candidate records | TD08, TP06, WG05 | Consume an exported file offline. Run the installed product with Axio absent. Retain export sample and runtime audit. |
| TA02 | Compare in shadow | TA01, AX06 | Compare equal and differing decisions. Inject timeout and malformed result and preserve legacy status. Retain comparison matrix. |
| TA03 | Exercise rollback | TA02 | Disable the comparison and reproduce legacy behavior. Reject attempted publication from shadow output. Retain rollback transcript and decision request. |
| TD05A | Migrate the planning skill | TD05P | Replay a retained DAG and install templates under a fresh Unicode path. Compare graph and files independently. Remove templates.install@1 or select an invalid executable. The destination remains absent. Retain taskalisk.zip scenario log. |
| TD05B | Migrate the execution skill | TD05Q | Run a preflight on an isolated authorized task and inspect the resulting state and receipt. Change the body digest or omit the pair. No launch or claim may occur. Retain taskalisk-execute.zip scenario log. |
| TD05P | Install issue templates through the binary | TD04 | Compare the installed templates with the approved canonical content and repository substitutions. Use an invalid repository or a conflicting destination and compare unchanged files. Retain template installation differential. |
| TD05Q | Expose a portable execution preflight | TD04 | Compare preflight eligibility with a known eligible captured task. Supply a stale body and verify refusal without broker or worker execution. Retain preflight receipt and state comparison. |
| TD05C | Migrate the Explorer integration | TD05R, taskalisk/taskalisk#608 | Export offline from the extracted skill without a viewer. Open the verified graph with the declared external viewer. Remove the viewer and verify that rendering reports the gap without a source fallback. Retain taskalisk-explorer.zip integration scenarios. |
| TD05R | Expose verified Explorer input through the binary | TD04 | Compare graph.export@1 output with the source plan for the same bundle. Substitute a mismatched artifact and observe refusal before rendering. Retain Explorer graph differential. |

_Table 1. Every row includes a contrast and a named evidence artifact. External prerequisites require separate readback._

Run `taskalisk rfc --repo taskalisk/taskalisk --rfc docs/rfc/rc3-plan.md` from the repository to inspect the drafts. Compare every draft with the corresponding RFC and actual issue before filing. Record qualified issue IDs, blockers, release membership and verification evidence in the tracker. Milestones contain tasks only. Keep the release and skill containers outside the milestone hierarchy.

## TD

[Binary-complete distribution and skill contracts](0021-skill-contracts.md) proposes an installable crate, platform executables, skill archives for planning, execution and Explorer, and a release inventory.

TD05 requires all three migrations. TD05A and TD05B cover the two roots tracked at `dccc833b`. TD05C needs both the Explorer skill from taskalisk/taskalisk#608 and the separately versioned [graph export](0021-skill-contracts.md#explorer) from TD05R. Fail the inventory comparison if a required root is missing or a release root changes without a corresponding card.

Start with one planning skill, then instantiate the migration for every inventory row. Release only after the full matrix passes. On regression restore the previous tested executable and matching archives together, checking store compatibility before downgrade. Never silently rewrite user data.

## TP

[Portable builds and dependency governance](0022-portable-builds.md) proposes delivery of repository portability checks, contributor guide and reviewed dependency inventory.

Enable relocation and registry checks first. Keep new vendor entries closed until the manifest and review controls pass. If a verifier regresses, restore the last reviewed policy and verifier or hold affected changes.

## TA

[Distribution evidence export and Axio adoption](0023-distribution-shadow.md) proposes delivery of an optional shadow adapter and comparison records.

Enable comparison for an explicitly selected candidate. Disable the isolated job to roll back shadow collection. Preserve all prior records. Stop at a promotion request, with no automatic transfer of authority.

## Evidence and recovery

For every obligation, including prose beyond the table, retain the tested revision, exact artifact identities, enforcement location, procedure, environment, expected and observed effects, exit status, counterexample and reviewer. Attach the evidence to the task under its stable key. Missing evidence keeps the claim open. A release decision requires independent acceptance of a frozen candidate. Do not reuse prior results after an input changes without a documented basis.
