# Mission manifests

A mission manifest names one mission's outcome, its executing identity, the baseline plan, the tasks it authorizes, its acceptance witnesses and its authority flags (flyingrobots/taskalisk#391). Authority must come from a document the executing agent cannot edit. `taskalisk mission pin` records the manifest so that the executing identity can never change it. `taskalisk mission show` reads it back. Nothing reads a manifest for dispatch yet. Dispatch is the authorized-frontier task, and plan comparison is the plan-diff task.

## The manifest

The manifest is a JSON file under the schema `taskalisk.mission_manifest` 1.0.0 (`skills/taskalisk/schemas/taskalisk.mission_manifest.schema.json`). It is at most 65,536 bytes.

```json
{
  "_schema": {"id": "taskalisk.mission_manifest", "version": "1.0.0"},
  "mission": "W1",
  "outcome": "The coordinator dispatches only authorized tasks.",
  "executor": "taskalisk-runner[bot]",
  "baseline_plan_digest": "sha256:0123…",
  "authorized_tasks": ["owner/repo#12", "owner/repo#13"],
  "acceptance_witnesses": ["cargo test --workspace --locked"],
  "authority": {"waive_merge_gates": false, "admit_plan_delta": false}
}
```

| Member | Rule |
| --- | --- |
| `mission` | An ASCII letter or digit, then up to 63 letters, digits, `-` or `_`. It names the store ref. |
| `outcome` | 1 to 2,000 characters. |
| `executor` | The GitHub login of the identity that executes the mission, or an app's `NAME[bot]`. |
| `baseline_plan_digest` | `sha256:` and 64 lower-case hexadecimal digits. |
| `authorized_tasks` | 1 to 1,000 `OWNER/REPO#N` tasks, each once, compared without regard to case. |
| `acceptance_witnesses` | 1 to 100 entries of 1 to 1,000 characters. |
| `authority` | Optional. `waive_merge_gates` and `admit_plan_delta` are booleans. An absent object, or an absent flag, is `false`. |

_Table 1. The members of a manifest._

The reader is strict. An unknown member, an unknown authority flag, a flag that is not a boolean (including `null`), and a key given twice are all refused. JSON readers disagree on which copy of a repeated key counts. Text can hold any printable character, including bidirectional marks, and `--human` escapes those marks. A control character other than a line break or a tab is refused. A manifest's text is data. It is stored and returned exactly as written, and nothing in it is ever run or followed.

## Pinning

```sh
STORE="${STORE:?set STORE to a pin store outside the executing agent's worktree}"
taskalisk mission pin --file manifest.json --approve sha256:DIGEST \
  --store "$STORE" --scope owner/repo --trust-owner owner-login
```

| Flag | Meaning |
| --- | --- |
| `--file FILE` | The manifest. |
| `--approve sha256:DIGEST` | The SHA-256 of the exact bytes the owner reviewed (`shasum -a 256 manifest.json`). |
| `--store DIR` | The pin store: a bare Git repository, or a checkout whose `.git` is a directory. |
| `--scope OWNER/REPO` | A repository the mission may touch. Repeat it for each repository. |
| `--trust-owner LOGIN` | An owner who may pin. Repeat it for each owner. |

_Table 2. The flags of `mission pin`. Each one is required._

The command checks the following, in order, and stops at the first local refusal:

1. The file's digest is the approved one. Otherwise the refusal is `digest_mismatch`, and the file is not parsed.
2. The manifest is valid. Otherwise the refusal is `manifest_invalid`, and `problems` gives one sentence for each problem.
3. Every authorized task is in a `--scope` repository. Otherwise the refusal is `task_outside_scope`.
4. The command reads every pin of the mission and checks the chain (see *The store*).
5. It reads the pinning identity with `gh api user`. The identity must be a `--trust-owner`, or the refusal is `pinner_untrusted`. It must also not be the executor of this manifest or of any manifest already pinned for the mission, or the refusal is `pinner_is_executor`. The executor is refused even when it is also listed as a trusted owner. It therefore can never amend its own authority, even by naming another executor.

Pinning the digest that is already current is idempotent: `pinned` is true and `changed` is false. Any other digest becomes a new pin on top of the current one. The command exits 0 when the manifest is pinned and 1 when it is refused. It writes one `taskalisk.mission_pin` 1.0.0 line in either case. The line carries the manifest `digest`, the pinning `identity`, `pinned_by`, `previous_digest`, the `commit`, and the `authority` with its defaults applied. The run's receipt keeps that line and the SHA-256 of the manifest input. An unreadable file, an unreadable identity or a store error exits 2 with a `parley.error`: `mission.manifest_unreadable`, `mission.identity_unavailable`, `mission.store_unavailable`, `mission.store_corrupt` or `mission.store_contended`.

## Amending

An amendment is a new pin of a new manifest by a trusted owner who is not an executor. The new pin's `previous_digest` names the pin it replaces. The earlier manifest stays in the store and can be read by its digest:

```sh
STORE="${STORE:?set STORE to a pin store outside the executing agent's worktree}"
taskalisk mission show --store "$STORE" --mission W1 --digest sha256:OLD
```

`mission show` writes one `taskalisk.mission` 1.0.0 line. The line holds the pinned `manifest`, its `digest`, `pinned_by`, `pinned_at`, `previous_digest`, `commit`, `pins` (the number of pins), and `current`, which is true for the newest pin. Without `--digest`, it shows the current pin. A mission or digest that the store does not hold is the error `mission.not_found`.

## The store

Each mission has one ref, `refs/taskalisk/missions/<mission>`. Each pin is a commit whose tree holds exactly two files. `manifest.json` holds the manifest's exact bytes. `pin.json` holds one `taskalisk.mission-pin/1` record with `format`, `mission`, `digest`, `pinned_by`, `previous_digest` and `at` (POSIX milliseconds). The first pin is a root commit. Each later pin has the earlier one as its only parent. The ref moves only by compare-and-swap from the tip that was read, so two pins that race cannot both land. The loser gets `mission.store_contended`.

Every read checks every pin. If a manifest's digest differs from its record's, a record names another mission or breaks the `previous_digest` chain, a commit has two parents, or a tree holds anything else, the store is corrupt (`mission.store_corrupt`). Nothing is shown or pinned from it.

## Where the pin lives

The trust story depends on where the store is. The executing agent must not be able to write the store.

- On one host, put the store outside the executing agent's worktree. The production runner confines the agent to its task worktree (the Seatbelt sandbox in `[seatbelt]`), so a store elsewhere is outside its write scope.
- Across hosts, keep the store on a dedicated remote where only trusted owners can update `refs/taskalisk/missions/*`, through branch or ref protection. Give agents no credential that can push to that remote.

The tool adds a check of its own on top: an executor identity is refused even when its credential can write the store. That check depends on `gh api user`, so it is only as strong as the separation between the owner's and the agent's GitHub credentials. An agent that runs under its owner's own token is that owner as far as GitHub is concerned. Give each executor a distinct identity, such as a GitHub App's `NAME[bot]`.

## Verification evidence

`crates/taskalisk/tests/mission.rs` covers the following cases: the golden pin and its receipt, refusal of an amendment by the executor with two identities, an untrusted pinner, an amendment by a trusted owner that keeps the old manifest, an idempotent re-pin, the authority defaults, the Test Plan's edge cases (an unknown flag, a non-boolean flag, duplicate tasks, a task outside the scope and a duplicated key), a manifest edited after approval, a manifest forged in the store, hostile text, and parser fuzzing.
