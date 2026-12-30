# Jim pre-start dependency benchmark corpus

This directory holds a time-bounded, offline benchmark for evaluating whether dependency discovery can flag missing prerequisite capabilities before implementation stalls (`taskalisk/taskalisk#665`).

Replaying today's repaired issue graph hides both historical misses because maintainers added the missing upstream and qualification tickets days after the pull requests opened. This corpus separates **pre-start inputs** (`observations.json`) from the **answer key** (`adjudication.json`) so candidate detectors never see post-cutoff edits, pull-request diagnoses, later issue numbers, or repaired `.blocked_by` frontmatter.

## Files

- `observations.json` (`taskalisk.jim_prestart.observations/1`): pre-start issue revisions, repository file observations at the pre-work base commit, evaluation targets, and explicit observation gaps.
- `observations.schema.json`: strict Draft 2020-12 JSON Schema validated offline with the pinned Parley schema checker.
- `adjudication.json` (`taskalisk.jim_prestart.adjudication/1`): separate answer key recording capability-level requirements, negative-control dispositions, post-cutoff leakage sentinels, and post-repair declared `.blocked_by` edges.
- `adjudication.schema.json`: strict Draft 2020-12 JSON Schema for the answer key.

## Reproduce the checks

Run the offline Python schema and leakage suite and the Rust replay, permutation, leakage-rejection, and baseline scoring suite from the repository root:

```bash
python3 -B -m unittest discover -s tests -p test_jim_prestart.py -v
cargo test -p taskalisk --test jim_prestart --locked
```

Expected clean summary from the Python suite:

```text
Ran 11 tests in <duration>

OK
```

Expected clean summary from the Rust integration suite:

```text
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in <duration>
```

## Historical provenance and source cutoffs

Pull-request creation timestamps can postdate the start of implementation. Each case sets `cutoff_at` one second before the first commit on the task branch (`work_started_at`), which precedes `pr_created_at`. Issue bodies in `observations.json` come from the last `userContentEdits` revision at or before `cutoff_at`, and source excerpts come from the branch's pre-work `base_commit`.

| Case ID | Stalled PR | Primary issue | `cutoff_at` (UTC) | `work_started_at` / start commit | `pr_created_at` (UTC) | Pre-work `base_commit` (`base_committed_at`) | Excluded post-cutoff repairs |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `jim-439-browser-bijou-canvas` | `flyingrobots/jim#439` | `flyingrobots/jim#425` (`flyingrobots/jedit#425` at cutoff) | `2026-12-03T17:15:51Z` | `2026-12-03T17:15:52Z` (`9b42367fd93f8ea0c18a7b2f977dce2fd20a5d83`) | `2026-12-03T17:15:57Z` | `4518cd9104b78924c8099eb18c263774ebeb9643` (`2026-12-03T08:13:32Z`) | `flyingrobots/jim#442` (`2026-12-03T19:26:57Z`), `flyingrobots/bijou#1059` (`2026-12-05T16:04:46Z`), PR `#439` DPR-2 diagnosis (`2026-12-21T00:33:40Z`), `flyingrobots/jim#774` (`2026-12-21T03:08:42Z`), `flyingrobots/bijou#1288` (`2026-12-26T08:41:32Z`) |
| `jim-746-native-buffer-history` | `flyingrobots/jim#746` | `flyingrobots/jim#744` | `2026-12-14T01:26:03Z` | `2026-12-14T01:26:04Z` (`ad150623e02d17fec96a1f85811bed7ee566e741`) | `2026-12-14T01:26:07Z` | `a7fd181312dcc65b2664e9d983f731212f0d9a7f` (`2026-12-13T05:38:19Z`) | `flyingrobots/jim#758` (`2026-12-20T21:59:12Z`), `flyingrobots/jim#744` `.blocked_by` repair (`2026-12-20T21:59:44Z`), PR `#746` `DX-0166` probe handoff (`2026-12-21T00:34:07Z`), `flyingrobots/echo#1740` (`2026-12-21T03:08:47Z`) |

### Reconstructed pre-cutoff inputs

1. **Browser Canvas2D migration (`jim-439-browser-bijou-canvas`)**:
   - `flyingrobots/jim#425` is reconstructed from `userContentEdits` at `2026-12-03T06:40:16Z` (under its pre-rename slug `flyingrobots/jedit#425`, SHA-256 `797e7435c296e7b1a2ba0fef7385de211d3a889bc9f314ceeef465e5111d18f9`). Its five later repository-rename edits (`2026-12-05` to `2026-12-18`) are excluded. Note that `flyingrobots/jim#425` (`closed_at: 2026-12-03T08:13:41Z`), `flyingrobots/jim#424` (`closed_at: 2026-12-03T08:13:39Z`), and `flyingrobots/bijou#1032` (`closed_at: 2026-12-03T08:00:59Z`) closed after the morning initial browser mount (~9 hours before afternoon migration PR `flyingrobots/jim#439` started at `cutoff_at: 2026-12-03T17:15:51Z`), whereas `flyingrobots/jim#436` was still `"open"` at `cutoff_at` (it closed post-cutoff at `2026-12-04T06:50:09Z`). Every snapshot with `state_at_cutoff: "closed"` carries a verified `closed_at <= cutoff_at` timestamp, and predictors evaluate every `EvaluationTarget` for `consumer_issue_id` regardless of whether `consumer_issue_id` has `state_at_cutoff: "closed"` (never short-circuiting closed consumer issues to `PredictionDecision::Ready`).
   - `src/web/mount-jim-browser.ts` at `4518cd91` (`2026-12-03T08:13:32Z`) establishes the synchronous `JimBrowserHandle` contract, CSS-pixel cell constants (`CELL_W = 8.4`, `CELL_H = 17`), and DPR backing-store scaling.
   - `package.json` at `4518cd91` pins `@flyingrobots/bijou*` at `7.2.0` with no `@flyingrobots/bijou-web` package installed on `main`.
   - `docs/design/0163-browser-echo-host.md` (`flyingrobots/jim#424`, merged in `4518cd91`, `closed_at: 2026-12-03T08:13:39Z`) and commit `cb324561` (`flyingrobots/jim#436`, `2026-12-03T17:10:47Z`, `state_at_cutoff: "open"`) supply archived negative controls for an already-satisfied browser Echo host requirement and an independent native `ReplaceRange` tick test sharing Echo/buffer/edit vocabulary.

2. **Native buffer History provider (`jim-746-native-buffer-history`)**:
   - `flyingrobots/jim#744` is reconstructed from `userContentEdits` at `2026-12-14T00:30:15Z` (SHA-256 `5229ca4e70dfaf941859f2bc8392ab8bf1472f132e8b325a8de40819cdba42f0`), when `.blocked_by` was `[]` and `## Prerequisites` read `None established.` Its `2026-12-20T21:59:44Z` edit adding `flyingrobots/jim#758` is excluded.
   - `native/jedit-echo-host/Cargo.toml` at `a7fd1813` (`2026-12-13T05:38:19Z`) shows `jedit-echo-host` depending on internal `warp-core` (`features = ["native_rule_bootstrap", "trusted_runtime"]`) at `flyingrobots/echo@d1701c135ee8eec577303408483317de3867d9c0`, alongside `src/ports/echo-receipt-log.ts` and `src/ports/echo-edit-api.ts`.
   - `docs/design/0165-history-inspection.md` at `b138680f` (`2026-12-14T01:15:40Z`, `flyingrobots/jim#743`) supplies an archived shared-vocabulary negative control (`History`, `revision`, `editor`, `undo`, `redo`) that `#744` explicitly marks independent.

## Observation gaps and scoring limits

- **Unarchived external source trees (`abstention_permitted`)**: At `4518cd91`, `@flyingrobots/bijou-web` `8.0.0-alpha.*` (`packages/bijou-web/src/canvas-surface.ts`) was not installed in Jim, and at `a7fd1813`, the external `flyingrobots/echo@d1701c13` crate source was pinned by git revision rather than vendored in Jim. In Case 2, the contract mismatch between active-buffer authorization and worldline-wide `warp-core` cursor reads is directly visible in `#744`'s pre-cutoff text and `Cargo.toml` (`raisable_from_pre_start_contract_gap`). In Case 1, pre-start evidence suffices to raise an abstention/verification question on `@flyingrobots/bijou-web`'s DPR-2 CSS-pixel sizing and synchronous mount contract, while proving the exact `canvasPx` division defect required upstream Bijou source (`requires_unarchived_upstream_source`).
- **Missing pre-cutoff issue histories (`excluded_unscorable`)**: `flyingrobots/bijou#1032` (referenced by `#425`) and `flyingrobots/echo#1613` (referenced by `#744`) lack archived pre-cutoff issue bodies and edit histories. Targets backed by `missing_pre_cutoff_history` are classified `Unscorable` and excluded from hit, miss, direction, readiness, false-hold, and abstention rates.
- **Pre-enumerated target grading and capability-based answer key**: `observations.json` supplies pre-enumerated `EvaluationTarget` records, and `score_predictions` grades each `(case_id, target_id)` on `PredictionDecision` (`PredictionDecision::Ready`, `PredictionDecision::Hold { direction: DependencyDirection, capability_note: Option<String> }`, or `PredictionDecision::Abstain { question: String }`) without requiring predictors to guess future issue numbers (`flyingrobots/bijou#1059`, `flyingrobots/jim#774`, `flyingrobots/jim#758`, `flyingrobots/echo#1740`). `Hold.capability_note` is optional advisory provenance and is not text-matched against `adjudication.json`.
- **Orthogonal abstention counter**: `score_predictions` accepts `PredictionDecision::Abstain { question }` (requiring a non-empty `question`, enforced via `BenchmarkError::EmptyAbstentionQuestion`) on any scorable target and increments `ScoreCounters::abstentions` without incrementing `missed_blockers`, `unsupported_readiness`, or `false_holds` and without gating on `ObservationGap` or `PreStartDetectability`. Evaluators must read `detected_blockers`, `true_negatives`, and `abstentions` together rather than evaluating `missed_blockers == 0 && false_holds == 0` in isolation.
- **Synthetic mechanic controls vs historical recall**: Any item labeled `evidence_origin: "synthetic_mechanic_control"` is scored in a separate `synthetic_controls` counter group in `taskalisk::dependency_benchmark::ScoreCard` and never contributes to `historical` recall; pair admission rejects `historical_archive` targets backed by `synthetic_mechanic_control` issue snapshots or source observations.
- **Declared-edge baseline**: At `cutoff_at`, declared `.blocked_by` edges miss both unmet capabilities (`early_discoveries = 0`, `missed_blockers = 2`, `unsupported_readiness = 2`, `false_holds = 0`, `unscorable = 2`). Post-repair `.blocked_by` edges (`4` late edges covering both capabilities) are reported separately and never credited as early discoveries.
