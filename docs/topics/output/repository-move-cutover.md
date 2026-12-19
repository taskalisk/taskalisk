---
title: Production repository cutover to taskalisk/taskalisk
summary: Verified identity, graph-equivalence, frontmatter-rewrite, and alias-retirement evidence for the production transfer of flyingrobots/taskalisk to taskalisk/taskalisk.
type: reference
audience: Taskalisk maintainers and auditors verifying repository-move continuity
visibility: public
authors: [James Ross, Gemini 4 Carbon]
created: 2026-12-15T06:26:39Z
updated: 2026-12-19T12:12:00Z
related: [taskalisk/taskalisk#214, taskalisk/taskalisk#544, taskalisk/taskalisk#545, ../../adr/0016-transparent-repository-moves.md]
---

# Production repository cutover to taskalisk/taskalisk

This page records the owner-authorized production transfer of `flyingrobots/taskalisk` to `taskalisk/taskalisk` under stage 4 of [ADR 0016 on transparent repository moves](../../adr/0016-transparent-repository-moves.md) (`taskalisk/taskalisk#214`). On 2026-12-15 (UTC), the repository moved with numeric GitHub repository ID `1450491487` preserved, its alias-intact graph matched the pre-move baseline, its `345` modeled issues were rewritten to `taskalisk/taskalisk#N` after an offline preflight gate, and its alias-retired and ordinary live evaluations preserved the canonical graph digest (`23ad1e139b0f5321d08b22340e9617945860f29f054ae849b9f64af351e61fc8`). Every command ran with the `taskalisk` release binary built from `main` at commit `44b6547da5d202f6bc4d45467efb4b0c0ee93fd3` following the [repository move rehearsal procedure](repository-move-rehearsal.md) and the [repository alias retirement procedure](retiring-repository-aliases.md).

## Enrolled repositories

Two repositories participated in the compiled backlog during the cutover: the moved home repository and one unmoved cross-owner peer reached through prerequisite discovery. Table 1 records the numeric GitHub repository IDs captured before the transfer and verified at every subsequent checkpoint.

| Historical name | Canonical name | GitHub repository ID | Role in graph | Total issues audited |
| --- | --- | --- | --- | --- |
| `flyingrobots/taskalisk` | `taskalisk/taskalisk` | `1450491487` | Home repository (transferred) | `348` (`345` modeled, `3` closed without historical `.` references) |
| `flyingrobots/baker-street` | `flyingrobots/baker-street` | `1442170411` | Reached peer repository (unmoved) | `21` (`0` historical `.` references to `flyingrobots/taskalisk`) |

_Table 1. Repositories reached from the `taskalisk/taskalisk` backlog and their immutable numeric GitHub repository IDs. Both repositories stayed bound to their baseline numeric IDs throughout transfer, frontmatter rewrite, and alias retirement._

Every enrolled repository retained its pre-move numeric identity across all cutover steps.

## Verification timeline

The cutover followed the step order of the [repository move rehearsal procedure](repository-move-rehearsal.md) (`taskalisk/taskalisk#214`), folding step 9 offline replays inline at steps `2`, `6–7`, `11`, and `12` and extending steps `11`–`13` through frontmatter rewrite, alias retirement, and ordinary non-alias planning. Table 2 records each Parley run ID, its observed verdict, and the SHA-256 digest and retrieval location of every retained artifact.

| Step | Parley run IDs | Command purpose | Observed outcome | Retained artifact SHA-256 and location |
| --- | --- | --- | --- | --- |
| `1` | `01M9VNTP637MEHQ25PJA2YPGFV`, `01M9VNV9QW082RC1MFBH63ZB1Y` | Pre-move `plan --repo . --capture-bundle` (`01M9VNTP637MEHQ25PJA2YPGFV`) and `doctor --repository-moves` (`01M9VNV9QW082RC1MFBH63ZB1Y`) | `176` open nodes, `76` merged prerequisites, `150` frontier/batch items; both repositories `unchanged`, `discovery_complete: true` | Operator archive `bundle.json`: `e9aef4e4cee20f4918c91a845e57e67330c556c6da2ebeb8c68d35a338c75468`; operator archive `repository-baseline.jsonl`: `c278f346b7b9359258be1e79fb840a1118da8e9456653a301106fcc0f5b8c08f` |
| `2` | `01M9VNWN9R9A9VNWTSTRFHM800` | Pre-move `plan --alias-settings` capture and step 9 offline bundle/record replays | Alias-profile baseline compiled with `0` alias approvals; both `--offline` replays exited `0` | [Baseline alias settings](../../../tests/fixtures/live/move-cutover/settings-baseline.json): `aa42a1695e196e8245d1df43cd2a416f3beacd320df8b5bd4a31d43a09909dba`; operator archive `baseline.json`: `f76f338aa90005ac9b6e74930a35e7d2a7bcf8717af5c9df83a98b9a5dc12d04`; operator archive `baseline-evaluation.json`: `5d042368acbcf3d21d7e081811f0869319f96f166336b97e6ebb98f8f6574fed` |
| `3–5` | `01M9VP28RDRBVVNVT0BFA0TXAX` | Settle active claims (`0` held leases or automated executors), transfer to `taskalisk/taskalisk`, check edit counts, and verify identity | `flyingrobots/taskalisk` → `taskalisk/taskalisk` reported `verified_move` (`1450491487`); `flyingrobots/baker-street` reported `unchanged` (`1442170411`); per-issue edit-count digests unchanged (`77a128d1ee48ba914bd159ac7b0cbd740fb81a5d6943799d8ad3b55c6a613a25` across `348` home issues, `98d6ed5ce1eefd67378e9d41ad0f68028291137af7b028a4ba513447dc48f1fe` across `21` peer issues) | Operator archive `repositories-after-move.jsonl`: `9fb4a14d36635eb8ca9f5bc05303b6a38b2ee755ca78cb4aea297a76c5d7bb8d` |
| `6–7` | `01M9VP37AWRCH7T42938EKPRWA` | Post-move alias-intact `plan --alias-settings` with `--check-alias-destination taskalisk/taskalisk#10`, capture, and step 9 offline replays | Destination `verdict: verified` (`repository_id: 1450491487`, `launch_authorized: false`); both `--offline` replays exited `0` | [Candidate alias settings](../../../tests/fixtures/live/move-cutover/settings-candidate.json): `ef5a66f09294385dbb2716c77e5dfc4bbeef422caa911466e48d8626958db9dc`; [post-move destination receipt](../../../tests/fixtures/live/move-cutover/destination.json): `da0cec8e0d0a388e903848ba8660628d94009cf58e3468384437e9b54aff2a26`; operator archive `candidate.json`: `b108d92d10e52cb5567f9fc709b6f5e7b228e3d0deeddaf0513fed09156124bd`; operator archive `candidate-evaluation.json`: `106f826b893118a29424ea5951376c8f2eeb84e289437fd7a8a776f70b360444` |
| `8` | `01M9VP63W6QTYXEFPQF21P9M3S` | Pre-move vs. post-move `compare-repo-moves` | `baseline_projection: complete`, `candidate_projection: complete`, `changed_fields: []`, `graph.verdict: equivalent`, graph SHA-256 `23ad1e139b0f5321d08b22340e9617945860f29f054ae849b9f64af351e61fc8` | [Execution scope fixture](../../../tests/fixtures/live/move-cutover/execution-scope.json): `60ea073a76af2b62565a9038197f94f0c9f00e674dd3e0e9c8b7bfdb22bdf991`; [post-move comparison receipt](../../../tests/fixtures/live/move-cutover/comparison.json): `f805d1585b514ed82b7a70d04d92831b6a11eb08cb105120ff899a7c44ccfc8b` |
| `10` | `01M9VP6Q39AGZXGJWS1WDRVCEK` | Offline `compare-repo-moves --rewrite-preflight` against `candidate.json` and post-rewrite settings | `verdict: ready`, `rewrite_may_proceed: true`, `comparison_would_accept: true`, `historical_references: 523`, `canonical_references: 0` | [Post-rewrite alias settings](../../../tests/fixtures/live/move-cutover/settings-after-rewrite.json): `1c8a5f7dc7f3fc0571ecfa4a080703db68ba864e00b0d5a1124eadd6028d3bcb`; [rewrite-preflight receipt](../../../tests/fixtures/live/move-cutover/rewrite-preflight.json): `af65ad542a6e638bc70b6387c6c9a98c918abfe0bba09cdce071fc7446d20d83` |
| `11` | `01M9W5TNJQKPJA3WRTX92DPZVZ`, `01M9W5XXMZH6XEJ8W4FN2APD3Z` | Rewrite `345` modeled issues (`628` `.` references), capture (`01M9W5TNJQKPJA3WRTX92DPZVZ`), compare against `candidate.json` (`01M9W5XXMZH6XEJ8W4FN2APD3Z`), and replay offline | Destination `verdict: verified` (`1450491487`); `graph.verdict: equivalent`, `changed_fields: []`, graph SHA-256 `23ad1e139b0f5321d08b22340e9617945860f29f054ae849b9f64af351e61fc8` | [Post-rewrite destination receipt](../../../tests/fixtures/live/move-cutover/destination-after-rewrite.json): `6232ac45914cbfd0c195b98f8d107f5d4570fa5d1fd0b630311b739a5af96007`; [post-rewrite comparison receipt](../../../tests/fixtures/live/move-cutover/comparison-after-rewrite.json): `733d5f83e55d8b7ae506bb313012095e72b613c47ae279ca641b9f5334547b9c`; operator archive `after-rewrite.json`: `0adcb057aee45ffea88edf97095cb1a425d9fbf7381885db353fc6bc09c016d8`; operator archive `after-rewrite-evaluation.json`: `70771a3c3ea372f9b05620110fd8075cc5ae1f23ceb05cd89c71ec75437aec29` |
| `12` | `01M9W5YG7W7FX884W0472GJYDP`, `01M9W613BB7S2ZJHBVV1PRJP7A` | Alias-retired capture (`approvals: []`, canonical enrolment `1450491487`, retained ordering anchor `"1450491487": "flyingrobots/taskalisk"`), compare against `candidate.json`, and replay offline | Destination `verdict: verified` (`1450491487`); `graph.verdict: equivalent`, `changed_fields: []`, graph SHA-256 `23ad1e139b0f5321d08b22340e9617945860f29f054ae849b9f64af351e61fc8` | [Alias-retired settings](../../../tests/fixtures/live/move-cutover/settings-alias-retired.json): `1f3ae7a7484de514b9895a794770a770c76d9229703f7861902c656230af5e5b`; [alias-retired destination receipt](../../../tests/fixtures/live/move-cutover/destination-retired.json): `7fbce7b417402496aa91fca78e2ee989d497e93512d1f360d0eedd7fb7ecfb21`; [alias-retired comparison receipt](../../../tests/fixtures/live/move-cutover/comparison-retired.json): `d2250002de9373e4ee75f7fb5dc82687b70cdf170e1c8f3a48e2134769ff302d`; operator archive `retired.json`: `7bc169cf8b55a7c2552c1158e68cc3230ee20b0ee2d0a6ee6ea27cf32ce498cc`; operator archive `retired-evaluation.json`: `24a9b8733303b0af2e021a60808d2cf7ce283406afce34ca6c043d54746f9ccb` |
| `13` | `01M9W62Q5Q1YTT79V7XEZ94H8C`, `01M9W63DT8558637HFK1VW8B0T` | Ordinary non-alias `plan --repo . --trust-owner flyingrobots --capture-bundle` (`01M9W62Q5Q1YTT79V7XEZ94H8C`) and `doctor --bundle` (`01M9W63DT8558637HFK1VW8B0T`) | Exit `0` on both commands, `0` `issue.untrusted` findings, `176` open nodes, `150` frontier/batch items | Operator archive `normal-bundle.json`: `a58a76ad68cd1c42d628d29c2dc9ef484987974c5783014b2a1a09d7385a058f` |

_Table 2. Production cutover steps, Parley run IDs, verdicts, SHA-256 digests, and durable storage locations. Every stage comparison produced identical complete projections and canonical graph digest `23ad1e139b0f5321d08b22340e9617945860f29f054ae849b9f64af351e61fc8`._

The `12` compact JSON settings, destination, rewrite-preflight, and comparison files live in `tests/fixtures/live/move-cutover/` and are verified offline by the [production cutover integration test](../../../crates/taskalisk/tests/repository_move_cutover.rs), while the `10` full body-bearing observation bundles/evaluation records and `2` raw path-bearing `.jsonl` streams are archived out-of-tree under `~/.local/share/taskalisk/archives/cutover-2026-12-15-214/` (`SHA256SUMS.txt`).

## Offline rewrite-preflight refusals

Before any frontmatter write, `compare-repo-moves --rewrite-preflight` refuses missing alias-intact baselines and missing repository enrolments offline without reading GitHub, as covered by the [rewrite-preflight integration suite](../../../crates/taskalisk/tests/repository_rewrite_preflight.rs). Table 3 records the three refusal checks. The body-bearing captures `baseline.json`, `after-rewrite.json`, and `candidate.json` are in the operator archive `~/.local/share/taskalisk/archives/cutover-2026-12-15-214/`. The planned settings are the committed files [settings-after-rewrite.json](../../../tests/fixtures/live/move-cutover/settings-after-rewrite.json) and [settings-missing-peer.json](../../../tests/fixtures/live/move-cutover/settings-missing-peer.json). The missing-peer file is `settings-candidate.json` with `alias_evidence.enrolled_repositories` emptied and `parameters.home` changed from `flyingrobots/taskalisk` to `taskalisk/taskalisk`, so it omits `flyingrobots/baker-street`. Its SHA-256 is `60cf784313e1981e6a1e327cf9476c9e11a9d1bbd72128eb020c9f12eac2266b`. The 2026-12-15 refusal receipts were not retained in the operator archive, so this table does not cite their run IDs. Parameter-drift refusal stays in `taskalisk/taskalisk#544`.

| Case | Inputs passed to `compare-repo-moves --rewrite-preflight` | Refusal code and detail | Operator recovery |
| --- | --- | --- | --- |
| Pre-move baseline without alias approval | `--baseline baseline.json --alias-settings settings-after-rewrite.json` | `repository_move.baseline_not_alias_intact` (`detail.reason: "no_approved_alias"`, `detail.repositories: ["flyingrobots/taskalisk"]`) and `repository_move.enrolment_missing` (`detail.repositories`: `repository: "flyingrobots/taskalisk"`, `side: "settings"`, `missing: ["enrolled_repositories"]`) | Use the alias-intact `candidate.json`. The post-rewrite settings do not enrol `flyingrobots/taskalisk`. |
| Baseline captured after frontmatter rewrite | `--baseline after-rewrite.json --alias-settings settings-after-rewrite.json` | `repository_move.baseline_not_alias_intact` (`detail.reason: "references_already_canonical"`, `detail.repositories: ["flyingrobots/taskalisk"]`) | Compare against the retained pre-rewrite `candidate.json`, or restore historical references before recapturing |
| Reached peer omitted from planned settings | `--baseline candidate.json --alias-settings settings-missing-peer.json` (omitting `flyingrobots/baker-street`) | `repository_move.enrolment_missing` (`detail.repositories`: `repository: "flyingrobots/baker-street"`, `side: "settings"`, `missing: ["enrolled_repositories"]`) | Add `flyingrobots/baker-street` with ID `1442170411` to `enrolled_repositories` and rerun preflight |

_Table 3. Offline `--rewrite-preflight` refusal paths against the retained production captures. Each refusal exits `2` without printing a `ready` receipt or making network calls. `settings-missing-peer.json` SHA-256 is `60cf784313e1981e6a1e327cf9476c9e11a9d1bbd72128eb020c9f12eac2266b`._

Offline parameter-drift refusal across `parameters.trust`, `parameters.capacities`, and `parameters.read_scope` is tracked in `taskalisk/taskalisk#544` (did not affect this cutover because all planning parameters matched across `settings-candidate.json`, `settings-after-rewrite.json`, and `settings-alias-retired.json`).

## Frontmatter rewrite scope

The frontmatter rewrite modified only `.id`, `.blocked_by`, and `.children` entries inside the top fenced `yaml` block of `flyingrobots`-authored and `flyingrobots`-edited issues in `taskalisk/taskalisk`. Table 4 breaks down all `369` audited issues across both reached repositories.

| Repository | Issue population | Count | Frontmatter action |
| --- | --- | --- | --- |
| `taskalisk/taskalisk` | Modeled open and closed issues naming `flyingrobots/taskalisk#N` | `345` | Rewrote `628` `.id`, `.blocked_by`, and `.children` references (`523` in the open-and-reached graph); prose outside the top `yaml` fence unchanged |
| `taskalisk/taskalisk` | Closed unreached issues carrying zero historical `.` references (`#140`, `#382`, `#384`) | `3` | Untouched (`0` writes) |
| `flyingrobots/baker-street` | Peer issues (`#45` mentions `flyingrobots/taskalisk#281` only in a non-`.` `source:` note) | `21` | Untouched (`0` writes) |

_Table 4. Audit and rewrite disposition across all `369` issues in `taskalisk/taskalisk` and `flyingrobots/baker-street`. Only `.` keys inside trusted modeled frontmatter changed._

Every rewritten body matched its expected SHA-256 digest immediately on `PATCH` and preserved identical compiled graph topology (`changed_fields: []`).

## Cross-owner planning scope

Moving the home repository from `flyingrobots/taskalisk` to `taskalisk/taskalisk` placed reached issues in `flyingrobots/baker-street` (such as `taskalisk/taskalisk#523` referencing `flyingrobots/baker-street#46`) across a GitHub owner boundary. Under [threat-model control C2](../../threat-model.md), `issue-dag` rules `D2`, `D3`, `D8`, and `D9` check repository read scope before open/closed target state and traverse closed reached documents. On 2026-12-15 that boundary required `--trust-owner flyingrobots` or `--trust-repo flyingrobots/baker-street`. The default branch now publishes `.taskalisk/scope.toml` with `repositories = ["flyingrobots/baker-street"]`, so a live `plan --repo .` admits that peer without the flag. `--trust-owner` and `--trust-repo` still widen one run.

`plan`, `edit`, `parked`, `views render`, and `audit` accept `--trust-owner` and `--trust-repo`. Live `doctor` and `execute` preflight still reject those plan-style flags (`taskalisk/taskalisk#545`). They do read the published default-branch allowlist, so a live doctor on this repository admits `flyingrobots/baker-street` without a bundle. Listing 1 records the 2026-12-15 command that widened the plan and checked the capture offline.

```sh
taskalisk plan --repo . --trust-owner flyingrobots --capture-bundle
RUN_ID=01M9W62Q5Q1YTT79V7XEZ94H8C
taskalisk doctor --bundle ".parley/receipts/${RUN_ID:?set RUN_ID to the Parley run ID}/bundle.json"
```

_Listing 1. The 2026-12-15 live plan that widened read scope with `--trust-owner flyingrobots`, and the offline doctor check of that capture. Replace `RUN_ID` with the `run` value from line 1 of `plan` output._

Passing `--trust-owner flyingrobots` widens C2 repository read scope explicitly without relaxing C1 or C3 author and editor trust checks.

## Dispatch state

Coordinator-driven planning and pull request delivery on `taskalisk/taskalisk` are active at the canonical repository address using `plan --repo .`. The published default-branch list admits `flyingrobots/baker-street`. Automated `taskalisk execute` worker launch remains paused (`launch_authorized: false` across all three destination receipts). Live execute preflight already reads the published default-branch allowlist. Plan-style `--trust-owner` and `--trust-repo` on execute remain `taskalisk/taskalisk#545`. Unattended execution still needs explicit operator preflight.
