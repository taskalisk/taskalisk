---
title: Live CLI fixtures
summary: Provenance and immutability rules for saved live-CLI compatibility, move-rehearsal, alias-retirement, and production-cutover fixtures.
type: reference
audience: contributors running or extending offline Rust CLI integration tests
visibility: public
authors: [James Ross, Gemini 4 Carbon]
created: 2026-12-10T00:00:00Z
updated: 2026-12-19T12:11:00Z
related: [../../../docs/topics/output/repository-move-rehearsal.md, ../../../docs/topics/output/repository-move-cutover.md]
---

# Live CLI fixtures

This directory stores immutable JSON inputs and retained receipts exercised offline by the Rust CLI integration suite. Table 1 lists each fixture set, its provenance, and the integration test that verifies it.

| Fixture path | Provenance | Verifying test and documentation |
| --- | --- | --- |
| Root compatibility JSON files (`rich-backlog*`, `alias-replay.json`, `alias-retirement/`) | Saved fake-GitHub states from pre-Rust CLI tests (reference output captured from Python commit `5125590` with `--sem-capacity gpu=1 --emit-roadmap`, run envelope omitted) and alias-retirement fixtures | Verified across `crates/taskalisk/tests/` and described in the [alias retirement guide](../../../docs/topics/output/retiring-repository-aliases.md) |
| `move-rehearsal/` | Retained captures, settings, refusals, and comparison receipts from the 2026-12-10 scratch repository move rehearsal (`flyingrobots/taskalisk#213`) | Checked offline by `crates/taskalisk/tests/repository_move_rehearsal.rs` and `repository_rewrite_preflight.rs`; documented in the [move rehearsal record](../../../docs/topics/output/repository-move-rehearsal.md) |
| `move-cutover/` | Retained compact settings, destination policy receipts, rewrite-preflight receipt, and stage comparison receipts from the 2026-12-15 production move to `taskalisk/taskalisk` (`taskalisk/taskalisk#214`). `settings-missing-peer.json` is `settings-candidate.json` with `alias_evidence.enrolled_repositories` emptied and `parameters.home` changed from `flyingrobots/taskalisk` to `taskalisk/taskalisk`, kept so Table 3's peer-omission refusal can be repeated | Checked offline by `crates/taskalisk/tests/repository_move_cutover.rs` and `tests/test_cutover_record.py`; documented in the [production cutover record](../../../docs/topics/output/repository-move-cutover.md) |

_Table 1. Saved live-CLI fixture sets and their offline verification suites. Every retained receipt digest forms part of the audit trail._

Never edit a retained capture or receipt by hand because its SHA-256 digest is asserted directly by the test suite and recorded in operator documentation.
