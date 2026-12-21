---
id: RFC-0022
title: "Portable builds and dependency governance"
summary: "Classify resolved inputs by distribution boundary."
type: explanation
visibility: public
status: draft
stage: draft
created: 2026-12-20T15:08:00-08:00
related: [../decisions/0022-portable-builds.md, rc3-plan.md]
---

# RFC-0022 · Portable builds and dependency governance

**Proposed for review.** RC-3 TP · [Decision request](../decisions/0022-portable-builds.md) · [Delivery plan](rc3-plan.md#tp)

## Summary

A path string can be a negative fixture, a legitimate workspace edge or an unrecorded machine dependency. Text searches cannot distinguish them. A vendor manifest can also claim its own approval.

## Design proposal

Classify resolved inputs by distribution boundary. Use registry dependencies by default, allow contained workspace development and admit vendored exceptions only with independently established approval over exact content.

## Amendments against the baseline

The existing distribution contains [Pele](../../crates/taskalisk/vendor/pele/RELEASE) and [test-only Parley](../../tests/vendor/parley/parley_emit.pin.json). Their upstream byte comparisons remain required. Neither tree becomes approved by moving it. The proposed root and reason list may require a reviewed migration or removal of those copies. Inventory nested and test-only roots even if the top-level directory is absent. Hold new exceptions until an independent review establishes policy, upstream identity and content.

At `dccc833b`, Cargo accepts the workspace paths and also resolves an external patch or a symlink to an external crate in a disposable fixture. Compare the resolved real path with the declaring workspace before classifying a dependency. A clean metadata run alone supplies no policy verdict. Repeat against the normalized published manifest and each target. The proposed license set still needs a differential with the locked dependency graph. No implicit new license exception follows from this proposal.

## Technical design

Inspect workspace members, inherited dependencies, target-specific tables, dev and build dependencies, patches, package overrides, lock resolutions, npm workspaces and file references. Resolve from the declaring manifest against the real workspace root. Reject external local targets including link escapes, unapproved Git sources and private registry overrides. Permit internal members during development. Test the packaged form against public registry inputs. Permit governed source replacement only for listed vendor entries within its declared scope. A vendored input needed for source installation must survive packaging.

Use native config, cache and home resolution. Accept explicit runtime destinations, platform examples, temporary fixtures and negative tests. Reject reliance on a particular developer's home or checkout. Scan docs, workflows and hooks for leads, then exercise supported instructions in isolation. Apply LF attributes to owned SDL, generated text, source and JSON/TOML. Preserve vendor bytes. Document local checks in CONTRIBUTING.

## Manifest v1

Use schema_version = 1 and one [[dependencies]] table per entry. Required keys are name, path, source_url, pinned_rev, license, license_file, reason, justification, tree_digest and approval_ref. Names are unique ASCII lowercase package slugs. Path equals vendor/<name>. License file is relative to that root. Require an immutable upstream revision, nonblank justification, preserved license and notices. Reasons are UNPUBLISHED_UPSTREAM, INTERNAL_FORK_PATCH, AIRGAPPED_SKILL_HELPER or BUILD_TOOL_UNAVAILABLE. A reason grants no runtime exemption. The manifest resides outside all hashed trees. Validate exact keys against an explicitly selected schema. Use any conforming validator on the published schema. Wesley alone compiles the source SDL. A future TOML emitter can replace the initial schema after fixture parity.

Maintain one reviewed license policy containing MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib and CC0-1.0. Generate or compare cargo-deny and vendor representations against it. Use SPDX expressions with documented selected alternatives for OR, all branches for AND and explicit review for unsupported exceptions. Unresolved expressions remain unestablished. Check registry sources, bans and licenses under pinned tools. Validate npm inputs separately where present.

## Tree identity v1

Enumerate every regular file including ignored files and notices. Exclude empty directories. Reject links, special files, traversal, nonportable names and case collisions. For v1 accept path components made of ASCII letters, digits, period, underscore and hyphen only, excluding dot segments, trailing periods and Windows device basenames. Use slash-separated root-relative paths sorted by unsigned byte order. Vendor files are data with no execution permission in this profile. Reject tracked executable modes. Read bytes without newline conversion.

Hash the ASCII prefix `vendor-tree-v1` followed by one zero byte and then each record in order. Each record is u64 big-endian path byte count, path bytes, u64 big-endian content byte count, content bytes. Encode SHA-256 as 64 lowercase hex digits. An unreadable file or unstable snapshot fails verification. Test independent encoders against frozen empty, nested, renamed and binary-content fixtures.

## Review and CI

Check exact directory coverage including unexpected root entries. Bind the external review to the tree, upstream identity, applicable policy, license choice and justification. Resolve approval_ref outside candidate-controlled files. Verify reviewer authority and currency against protected review state. Require code-owner review on vendor and policy changes with stale approvals invalidated. A checklist records upstream, local patch, license, removal plan and reviewer. Approval of new content cannot be inferred from a modified checklist. Diff from a verified merge base with sufficient history. Missing base means incomplete review.

Provision pinned tools before invocation, validate schema association with a failing fixture and separate source jobs from artifact-only jobs. In shell, explicitly exit on unexpected tool availability. Use a native equivalent on Windows. Confirm the control by deliberately making a forbidden executable visible.

## Verification obligations

Each numbered obligation is normative. Its controls are minimum cases. Record the subject, input identities, expected and observed results, implementation identity and durable evidence reference for each run. Missing observations leave the obligation open.

### TP01 · Resolve dependency sources

CI MUST classify all effective dependency inputs.

- **Positive control** — Allow an internal workspace path
- **Negative control** — Reject external patch and link escape
- **Evidence** — Resolution report

### TP02 · Test portability

Supported workflows MUST work after relocation.

- **Positive control** — Run with a fresh home and LF outputs
- **Negative control** — Detect hard-coded checkout dependency while permitting a negative fixture
- **Evidence** — Relocation transcript

### TP03 · Unify license policy

Registry and vendor checks MUST consume equivalent policy.

- **Positive control** — Compare accepted expressions and policy sets
- **Negative control** — Introduce one divergent identifier and fail
- **Evidence** — Policy differential

The development-only [policy comparison](../../scripts/check_license_policy.py) reads the proposed [seven-ID policy](../../scripts/policy/tp03-licenses.json) and compares its complete generated representation with the scoped [cargo-deny configuration](../../scripts/policy/tp03-cargo-deny.toml). The exact representation comparison also detects changes such as per-crate exceptions. It does not install a repository-wide deny configuration. Run the following commands from the repository root.

```bash
python3 scripts/check_license_policy.py
python3 scripts/check_license_policy.py --expression 'MIT OR GPL-3.0-only' --select MIT
python3 -m unittest discover -s tests -p test_license_policy.py
```

_Listing 1. Runnable policy and selected-alternative controls. The test suite also changes one registry identifier and requires a drift finding._

The report uses exit 0 for equivalent policy with an accepted expression if supplied, 1 for configuration drift or a rejected chosen license, and 2 for an unestablished expression or invalid input. The registry field projects whether any complete supported alternative meets the proposed set. The vendor field requires an explicit complete selection for OR and accounts for every AND operand. Selection uses repeated `--select` arguments, each naming one license ID. Parentheses and AND precedence follow SPDX expression structure. The supported identifiers are the seven proposed IDs plus explicitly recognized, unapproved IDs from the locked-graph and GPL controls. Unknown identifiers, exceptions (`WITH`), `LicenseRef`, legacy slash syntax, `+` and malformed expressions remain unestablished. A complete generated config comparison is evidence of equal policy inputs. A separate pinned registry-tool differential establishes how the registry tool actually evaluates them.

The candidate config pins cargo-deny 0.22.3 through the JSON policy. Verify `cargo-deny --version` before applying the config to a locally resolved fixture or a locked metadata snapshot. Use `cargo-deny --frozen --config scripts/policy/tp03-cargo-deny.toml --format json check licenses` against a locally available locked graph. Compare the license-summary error count and exit status with the projection. Retain the exact metadata, policy and tool identities. Fresh offline fixtures with MIT, a mandatory Unicode-3.0 identifier, permitted OR alternatives, AND and a single divergent registry identifier exercise both outcomes. Unsupported vendor expressions may be accepted by the registry tool, so retain those as unresolved differential cases.

On the RC-3 baseline, a captured registry metadata graph matched all 169 registry package identities and license expressions observed from the locked manifests. cargo-deny 0.22.3 rejected 20 packages: 18 with standalone Unicode-3.0, `unicode-ident` requiring Unicode-3.0 in a conjunction, and `webpki-roots` requiring CDLA-Permissive-2.0. The projection identified the same 20 package/version pairs. Three expressions using `WITH` and one legacy slash expression remain unestablished under the vendor subset, including where the registry accepts an alternative. This snapshot does not establish fresh target-specific resolution, npm licensing, source archive identity or approval. The proposed policy requires a separate decision on these dependencies before enforcement.

### TP04 · Verify vendor inventory

Every vendor file MUST be accounted for by a validated entry and tree identity.

- **Positive control** — Match independent encoders
- **Negative control** — Reject unlisted directory, missing license or changed byte
- **Evidence** — Golden vectors and coverage report

Run the development verifier's offline tests from the repository root. The frozen vectors include literal record bytes and SHA-256 digests; the tests independently encode the records and compare the resulting identity on fresh trees.

```sh
python3 -B -m unittest discover -s tests -p test_vendor_inventory.py -v
```

_Listing 1. Run the TP04 offline inventory controls._

Inspect the checkout using the decoded manifest interface. Passing `None` records missing manifest evidence and reports every discovered package tree, including nested and test-only vendor roots.

```sh
python3 -B -c 'from dataclasses import asdict; import json; from pathlib import Path; from scripts.check_vendor_inventory import inspect_inventory; report = inspect_inventory(Path.cwd(), None); print(json.dumps(asdict(report), indent=2)); raise SystemExit(0 if report.ok else 1)'
```

_Listing 2. Produce the checkout's vendor coverage report. Exit status 1 indicates incomplete or mismatched coverage._

This development evidence checks the proposed v1 decoded entry shape, exact coverage, license-file presence, and tree identity. It treats full lowercase SHA-1 or SHA-256 values as candidate pinned revisions and checks executable modes both on disk and in a Git checkout's index. The separate TP03 evidence assesses license-policy equivalence. Provenance, immutable upstream identity, manifest schema association, and external approval remain separate obligations, and portable filesystem cases require a runner capable of representing their inputs. No build or release gate consumes the report.

### TP05 · Establish independent approval

A vendor change MUST have current authorized external approval.

- **Positive control** — Resolve a reviewed unchanged tree
- **Negative control** — Edit tree and digest without fresh review and block
- **Evidence** — Review observation

Run the [review controls](../../tests/test_vendor_approval.py) from the repository root. Each test creates a fresh vendor tree. The fixture keeps the reviewed digest fixed while the negative control edits one byte and updates the manifest digest. TP04 still confirms coverage, but the [review observer](../../scripts/check_vendor_approval.py) reports `subject-changed` instead of `approved`.

```bash
python3 -B -m unittest discover -s tests -p test_vendor_approval.py -v
```

_Listing 3. Reproduce the TP05 observations. Exit status 0 means the controls observed the expected outcomes._

Supply a stable checkout, a decoded v1 manifest, the exact TP03 policy bytes and license selections keyed by package name. Supply `ProtectedState` independently from a trusted source for this change. It must identify the verified merge base, current head, author, current code owners for the affected paths and latest decision for each review reference. The observer treats `approval_ref` as an opaque key. An independent owner’s active approval must match the head, all entry fields, the policy digest and the selected license alternative. Check every returned observation. A repository-level failure at `.` leaves the whole inventory unverified.

The fixture models protected state with synthetic account IDs. It does not authenticate a forge, verify Git history, establish upstream provenance or grant approval for any repository dependency. Those observations remain open. No enforcement or release decision consumes this result.

### TP06 · Exercise required checks

CI MUST detect missing tooling, incomplete review inputs and forbidden runtime tools.

- **Positive control** — Run from a clean checkout with explicit schema selection
- **Negative control** — Inject a forbidden tool or remove merge base and fail
- **Evidence** — CI controls and contributor guide

The [contributor guide](../../CONTRIBUTING.md#reproduce-the-portable-ci-checks) reproduces these controls. The offline suite verifies the merge base and candidate diff in a disposable repository. The separate [artifact job](../../.github/workflows/test.yml) uses Python 3.13.11 on Linux and Windows. It checks that `wesley`, `wesley-parley-vous`, `axio`, `cargo` and `rustc` are absent from the isolated search path and detects each deliberate injection without executing it.

The [fixture schema](../../tests/fixtures/portable/vendor-v1.schema.json) covers the decoded manifest’s structure. TP04 and TP05 cover tree identity and review decisions separately. These checks do not authenticate a live review, audit an installed binary or change release enforcement.

## Rollout and recovery

Enable relocation and registry checks first. Keep new vendor entries closed until the manifest and review controls pass. If a verifier regresses, restore the last reviewed policy and verifier or hold affected changes.
