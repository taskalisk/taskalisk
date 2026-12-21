---
id: RFC-0021
title: "Binary-complete distribution and skill contracts"
summary: "Put domain operations in the installed executable."
type: explanation
visibility: public
status: draft
stage: draft
created: 2026-12-20T15:08:00-08:00
related: [../decisions/0021-skill-contracts.md, rc3-plan.md]
---

# RFC-0021 · Binary-complete distribution and skill contracts

**Proposed for review.** RC-3 TD · [Decision request](../decisions/0021-skill-contracts.md) · [Delivery plan](rc3-plan.md#td)

## Summary

A checkout can conceal an absent operation. A planning skill can appear to succeed by calling a sibling script or reconstructing a transition from local state. The released executable then cannot reproduce the result.

## Design proposal

Put domain operations in the installed executable. Ship first-party core skills as guidance plus data. Evaluate the declared contract inside each skill invocation before releasing any domain effect.

## Amendments against the baseline

The example below is illustrative. Use the actual planning skill name `taskalisk`, version the operation `plan.replay` independently, and resolve `create` as a top-level operation. The current crate declares 0.1.0. No supported range follows from this example. The existing [capability witness proposal](0010-capability-contracts-and-dependency-witnesses.md) concerns planning dependencies, a separate namespace.

At revision `dccc833b`, [dispatch](../../crates/taskalisk/src/cli.rs) can call direct subcommands before the common parser. Resolve aliases and direct commands under one guard before starting a run or touching state. [Parley](../../crates/taskalisk/src/parley.rs) reserves 4 for sink failure and maps a started 3 to 2. Preserve [ordinary exits](../decisions/0002-parley-output-contract.md). Review the opt-in compatibility interface separately. A missing or truncated result never establishes incompatibility, even on exit 4. A successful operation retains its own result and identifies the admitted contract through a versioned receipt.

The first slice replays a captured plan offline. Installing canonical templates through the binary supplies a separate mutation control. Live GitHub access and execution with the macOS sandbox and broker remain explicit integrations. A replay cannot establish permission to launch an agent.

At `dccc833b`, the [release builder](../../scripts/build_skill_release.py) packs `taskalisk` and `taskalisk-execute` into one ZIP. Preserve the combined archive format. RC-3 also requires `taskalisk-explorer` from taskalisk/taskalisk#608. Include all three roots in the release inventory and test each skill's own archive.

The [crate](../../crates/taskalisk/Cargo.toml) is unpublished. At the baseline, Cargo refused packaging because `issue-dag-bundle` lacked a version. Resolve the entire dependency closure and include the files read outside the crate before claiming an installation. No publication is proposed here.

## Technical design

Development requires Wesley for all GraphQL compilation and uses Cargo for Rust builds. Source installation may use Cargo, Rust and declared published build inputs. Build from a packaged crate outside its workspace with no Wesley installation. Include generated resources and the public contract index in that package. If build.rs reads a digest, read the included index and reject missing or malformed data. No sibling repository or runtime generation is permitted.

Core runtime prerequisites are the executable, supported OS facilities, documented user data and the skill's own documents and data. A host resolves TASKALISK_BIN as one explicit executable path or uses PATH if unset. An invalid override stops resolution. Pass arguments as an array. Resolve bundled resources relative to the installed skill root. Optional integrations declare extra prerequisites and never serve as automatic core fallbacks.

Skills may teach strategy and interpret diagnostics. Validation, dependency resolution, persistence, transitions, migrations, compatibility and authoritative receipts belong to the binary. On a missing capability, stop the affected operation and report the gap. Never edit state directly or substitute source commands.

### Explorer

Version the proposed `graph.export@1` capability independently of `plan.replay` and the [graph schema](../../skills/taskalisk/schemas/taskalisk.dag.schema.json). Reuse the [plan's build artifacts](../topics/output/README.md#build-artifacts). The binary verifies that `dag.json` conforms to `taskalisk.dag` 1.0.0, carries the successful plan's `artifact_hash` and matches the graph byte count and SHA-256 reported by that same completed run. Pass only the verified bytes to the viewer.

The extracted skill can export a graph offline without Node, a viewer or a checkout. Open the graph in a separately declared external viewer only on request. Taskalisk retains responsibility for validation, planning and receipts.

## Contract v1

This illustrative contract uses a proposed pair. The version in the example identifies the baseline. It does not claim support.

```json
{
  "contract_version": 1,
  "skill": "taskalisk",
  "skill_version": "1.2.0",
  "requires": {
    "taskalisk": "=0.1.0",
    "capabilities": [{"id":"plan.replay","version":1}]
  }
}
```

_Listing 1. The proposal binds replay to one explicit revision._

A skill requests every pair its workflow needs.

Use a UTF-8 JSON object with exactly these keys, unique throughout. Skill and capability IDs match `^[a-z][a-z0-9.-]*$`. Versions of capabilities are positive integers. Require a nonempty list with unique IDs. Use stable SemVer triples for skill and binary in v1. Accept a comma-separated conjunction of explicit =, >=, >, <= or < comparisons against stable triples, ignoring surrounding ASCII spaces. Reject unsupported syntax. Treat an unsupported contract version as an invalid request.

The embedded inventory maps each operation to a stable capability ID and the explicitly implemented revisions, including deprecation flag and remediation per revision. Compatibility requires every requested pair. New revisions never imply old support. Breaking changes to semantics or required wire shape get a new revision. Preserve earlier revisions only while their behavioral corpus passes. A deprecated pair still works. Retiring it removes support. The full SDL digest is provenance only. Model arguments and Parley payloads once in SDL and publish standalone wire descriptions, schemas and examples. An alternative consumer can implement the published contract without Wesley.

## Invocation and observation

This illustrative invocation requires a contract and a matching captured observation bundle.

```sh
taskalisk capabilities --json
taskalisk compat --contract ./generated/contract.json
taskalisk --skill-contract ./generated/contract.json plan --offline --from-bundle example.json
```

_Listing 2. Only the final invocation exercises the operation._

These commands are illustrative. A capability check cannot establish operation success. Load the contract once, compute SHA-256 over its exact bytes, resolve the command to its required pairs and evaluate against the same immutable inventory used for dispatch. An undeclared operation fails the capability check. Then apply ordinary authority and domain rules. No state initialization, migration or write before admission. Standalone compat reports the declared set only. Supervising hosts can require contract-bearing dispatch. An unrestricted human CLI remains possible and always enforces domain rules. Contract compatibility confers no authority.

| Exit | Status | Condition |
|---|---|---|
| 0 | compatible | Both checks pass without warnings |
| 0 | deprecated | Both pass and any required pair is deprecated |
| 2 | incompatible | Only binary range fails |
| 3 | incompatible | Only capability check fails |
| 4 | incompatible | Both fail |
| 5 | invalid_request | Invalid syntax, shape or profile |
| 6 | indeterminate | Read or evaluation failure |

_Table 1. Interpret a refusal using its structured result and exit together._

Parse before comparison. Map parser errors on this interface to 5. Emit one structured result on stdout, diagnostics on stderr. The v1 parley.compat payload carries status, compatible, skill, skill_version, binary_version, required_range, version_ok, capabilities_ok, missing, deprecated_pairs, contract_digest, binary_schema_digest and remediation. Unknown checks and unavailable identities are null. Set `compatible` to true exactly when the compatibility check returns 0. The table describes the standalone check and any refusal before dispatch. Sort pairs by ID then revision. Supply actionable remediation on every status except compatible. A successful preflight embedded in an operation receipt uses the same fields. The command retains its own result and exit semantics after admission.

A later operation failure leaves the successful compatibility result unchanged. For example, replay can exit 2 for an incomplete bundle while its embedded preflight still reports `compatible: true`.

Before dispatch, the compatibility check can itself fail. A refusal emits only the compatibility result. A process that cannot start produces a host diagnostic, never a fabricated binary receipt.

## Packaging experiment

Freeze the expected skill and platform set before building. Produce one archive per skill with one root, stable byte ordering, fixed modes, timestamps and ownership, no links or escaping paths. List each archive and executable by SHA-256 and relative name in SHA256SUMS. Publish candidate identity through a separately trusted release channel. Matching a co-shipped checksum alone establishes consistency. Compare two builds of the skill archives under the same pinned inputs. Test extracted archives after transfer. Run each skill's documented scenario against a temporary store, inspect state independently and repeat with invalid inputs. Publish evidence for exactly the tested bytes.

## Verification obligations

Each numbered obligation is normative. Its controls are minimum cases. Record the subject, input identities, expected and observed results, implementation identity and durable evidence reference for each run. Missing observations leave the obligation open.

### TD01 · Inventory skills

The release owner MUST enumerate every skill, operation, subprocess, path assumption and runtime prerequisite before migration.

- **Positive control** — Reconcile inventory with all shipped roots
- **Negative control** — Hide a skill from inventory and detect omission
- **Evidence** — Baseline and reproducer log

### TD02 · Publish capability catalog

The binary MUST expose the versioned catalog and fixtures for supported pairs.

- **Positive control** — Run a supported pair after unrelated SDL change
- **Negative control** — Refuse an unimplemented revision
- **Evidence** — Catalog and behavioral vectors

### TD03 · Implement compatibility

The binary MUST implement the complete decision table and receipt semantics.

- **Positive control** — Exercise both zero exits
- **Negative control** — Distinguish 2 through 6 including parser errors
- **Evidence** — Exit and receipt snapshots

### TD04 · Guard operational dispatch

Every contract-bearing operation MUST check its own requirements before effects.

- **Positive control** — Perform a declared mutation and inspect state
- **Negative control** — Refuse undeclared operation and compare unchanged store
- **Evidence** — Before and after observations

### TD05 · Migrate each skill

The release MUST cover the planning, execution and Explorer migrations. Each core skill MUST use only the declared runtime and report missing capabilities.

- **Positive control** — Execute each real workflow from Unicode paths with spaces
- **Negative control** — Reject a candidate missing any required skill. Remove one capability and observe no fallback
- **Evidence** — Per-skill scenario records

### TD05R · Verify graph export

The binary MUST verify graph export under its own capability revision before handing the graph to a viewer.

- **Positive control** — Replay a captured bundle and independently compare the exported graph, declared edges and critical path with the source plan for that bundle
- **Negative control** — Substitute a graph from a different plan, change a byte or truncate the run. Verify refusal before rendering
- **Evidence** — Explorer graph differential and refusal records identifying the runs and artifacts

### TD05C · Migrate Explorer

The release MUST include `taskalisk-explorer.zip` and keep the external viewer optional for graph export.

- **Positive control** — Export from the extracted skill without the viewer, then open the verified graph with the declared viewer and check a known edge
- **Negative control** — Request rendering with the viewer absent. Report the missing prerequisite, preserve the export and observe no source fallback
- **Evidence** — Per-platform integration scenarios bound to the archive, executable, contract and graph digests

### TD06 · Verify published inputs

The packaged crate MUST install outside the workspace with no generator.

- **Positive control** — Install exact package in isolated build stage
- **Negative control** — Omit embedded index and observe failed build
- **Evidence** — Package listing and installation log

### TD07 · Package release artifacts

Release tooling MUST bind all shipped artifacts to the inventory.

- **Positive control** — Rebuild identical skill archives and verify after transfer
- **Negative control** — Alter one member and reject before use
- **Evidence** — Inventory and SHA256SUMS

### TD08 · Exercise isolated consumers

Every supported OS MUST run extracted skills outside the checkout with development tools and interpreters unavailable to the subject.

- **Positive control** — Exercise Linux, macOS and Windows plus source-installed binary
- **Negative control** — Keep compat working while breaking an operation and detect failure
- **Evidence** — Per-platform execution and effect records

## Rollout and recovery

Start with one planning skill, then instantiate the migration for every inventory row. Release only after the full matrix passes. On regression restore the previous tested executable and matching archives together, checking store compatibility before downgrade. Never silently rewrite user data.
