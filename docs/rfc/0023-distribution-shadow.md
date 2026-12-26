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

#### Read a TA01 rehearsal offline

Each successful [consumer job](../../.github/workflows/test.yml) retains one `candidate.json` in the artifact named `candidate-<OS>-<commit>-<run attempt>`. Keep the run URL and the **file** digest printed after `TA01 record sha256`. The artifact service also hashes the enclosing ZIP. Give the [standalone reader](../../tests/candidate_record.py) the file digest from the selected run.

```sh
python3 -I -S tests/candidate_record.py candidate.json --sha256 "$FILE_SHA256"
```

Exit 0 prints the subject, target and consumer mode. A mismatch, unsupported version or missing trial fails the check. To reproduce the Linux job in a fresh destination, set `CARGO_TARGET_DIR` outside the checkout and run `python3 tests/isolated_consumer.py --install-source --export candidate.json`. Omit `--install-source` for the native-only jobs. Building the candidate may fetch locked Cargo inputs. Reading the file needs only Python.

The `taskalisk.candidate/1` record uses compact UTF-8 JSON with sorted ASCII keys and no trailing newline. The reader accepts up to 1 MiB and rejects duplicate or unknown fields. The subject follows the [AX candidate mapping](https://github.com/flyingrobots/axio/blob/main/docs/rfc/portable-distribution/mapping.md). Its build identity is the SHA-256 of the candidate manifest reconstructed from the sorted artifact names and raw digests. The subject also binds sizes, package, source commit, version and the rehearsal registry. Each platform builds a separate subject. Never combine them into one release decision.

The record binds the scenario commit and input bundle to two fresh trials per skill. Each trial records the digest of the sole executable on the supplied PATH, process exits in the order below and hashes of observed outputs. The source installation records its own derived executable digest. Matching file hashes support replay comparisons. They cannot authenticate the producer.

| Skill | Ordered operations and expected exits | Observed outputs |
| --- | --- | --- |
| Planning | Compatibility, replay, install, conflict, missing replay, missing install twice (0, 0, 0, 2, 3, 3, 3) | DAG and conflict receipt |
| Execution | Dry run, stale approval, missing capability (0, 2, 3) | Dry run and refusal receipts |
| Explorer | Plan, export, render, corrupt input, missing capability (0, 0, 0, 2, 3) | Verified graph and page |

The installed scenarios run outside the checkout without Axio on their supplied PATH. This audit covers the exercised workflows and does not trace every system call. A failed run leaves its logs and no successful record. Missing evidence remains unknown. Policy, trust, comparison and release authority remain separate.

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
