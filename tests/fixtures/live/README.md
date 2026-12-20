---
title: Live CLI fixtures
summary: Provenance and immutability rules for saved live-CLI compatibility, move-rehearsal, alias-retirement, and production-cutover fixtures.
type: reference
audience: contributors running or extending offline Rust CLI integration tests
visibility: public
authors: [James Ross, Gemini 4 Carbon]
created: 2026-12-10T00:00:00Z
updated: 2026-12-20T12:55:00Z
related: [../../../docs/topics/output/repository-move-rehearsal.md]
---

# Live CLI fixtures

This directory stores immutable JSON inputs and retained receipts. Compatibility, alias, and move-rehearsal fixtures are exercised offline by the Rust CLI integration suite. The `move-cutover/` receipts remain as an audit trail after their dedicated tests were retired. Table 1 lists each fixture set, its provenance, and how it is checked or retained.

| Fixture path | Provenance | Check or retention |
| --- | --- | --- |
| Root compatibility JSON files (`rich-backlog*`, `alias-replay.json`, `alias-retirement/`) | Saved fake-GitHub states from pre-Rust CLI tests (reference output captured from Python commit `5125590` with `--sem-capacity gpu=1 --emit-roadmap`, run envelope omitted) and alias-retirement fixtures | Verified across `crates/taskalisk/tests/` and described in the [alias retirement guide](../../../docs/topics/output/retiring-repository-aliases.md) |
| `move-rehearsal/` | Retained captures, settings, refusals, and comparison receipts from the 2026-12-10 scratch repository move rehearsal (`flyingrobots/taskalisk#213`) | Checked offline by `crates/taskalisk/tests/repository_move_rehearsal.rs` and `repository_rewrite_preflight.rs`; documented in the [move rehearsal record](../../../docs/topics/output/repository-move-rehearsal.md) |
| `move-cutover/` | Retained compact settings, destination policy receipts, rewrite-preflight receipt, and stage comparison receipts from the 2026-12-15 production move to `taskalisk/taskalisk` (`taskalisk/taskalisk#214`). `settings-missing-peer.json` is `settings-candidate.json` with `alias_evidence.enrolled_repositories` emptied and `parameters.home` changed from `flyingrobots/taskalisk` to `taskalisk/taskalisk` | Retained compact receipts from the completed move; the living cutover topic and its dedicated tests were retired after the repository move |

_Table 1. Saved live-CLI fixture sets, their provenance, and how each set is checked or retained. Every retained receipt digest forms part of the audit trail._

Never edit a retained capture or receipt by hand. Compatibility, alias-replay, alias-retirement, and move-rehearsal fixtures are read by the offline suite. The `move-cutover/` receipts are retained as an audit trail after their dedicated digest tests were retired; no remaining test asserts those SHA-256 digests.
