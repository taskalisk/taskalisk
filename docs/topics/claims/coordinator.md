# Multi-host coordinator

The Rust library authorizes multi-host execution through one coordinator per deployment scope (ADR 0015 D1, D6 and D9; flyingrobots/taskalisk#199). The module is `taskalisk::coordinator`. The coordinator owns the claim authority (in a multi-host scope, the [coordinated claim journal](journal.md)) and the [trusted publisher](README.md#publishing-through-the-trusted-publisher), and it supplies authority time. Supervised worker hosts ask it to acquire, renew and release claims and to admit protected effects. No CLI command, transport or executor calls it yet. The executor lifecycle in flyingrobots/taskalisk#10 is its first caller, and the [ADR 0015 rollout gates](../../decisions/0015-task-claiming.md#rollout-gates) decide when a scope may use it.

## Principals and roles

Each request carries a `Credential`: a registered principal ID and its secret. The coordinator keeps only a SHA-256 digest of each secret, taken from the operator-approved `Registration`s in its `Config`. An unknown principal, a wrong secret or an isolated host is `Unauthenticated`. Each principal has exactly one role.

| Role | May request |
| --- | --- |
| `worker` | `acquire`, `renew`, `release`, `effect` and `report_shutdown`, for its own host only |
| `inspector` | `inspect` |
| `operator` | `inspect`, `isolate`, `recover`, `reconcile` and `resume` |

_Table 1. Roles. Any other request is `Forbidden`. An operator cannot act as a worker, and a worker cannot inspect or recover._

An acquisition belongs to the host that acquired it. A renewal, release, effect or shutdown report must come from that host and name the acquisition. A mismatch returns `Stale`. For a protected effect, a lost acquisition or reported shutdown also returns `Stale`. For a live holder, the coordinator returns `DeadlinePassed` as soon as the stop margin begins, including at and after expiry. If the authority no longer confirms the acquisition before that cutoff, the effect returns `Stale`.

## Authority time

The coordinator's clock is the only clock that decides expiry. `Timing::ADR_0015` is the pilot timing: a 60-second lease, renewal every 15 seconds and a 10-second stop margin. A grant (`Granted`) gives the host the acquisition, the deadline in coordinator time, the renewal interval, the stop margin, and the lease as a duration. That duration is the time left when the grant was confirmed, never more than the configured lease. The host adds it to the instant it sent the request to get a conservative deadline on its monotonic clock (`claim_watch::Grant`). The host never compares its own clock with coordinator time.

A clock that is unusable or that runs backwards past the last recorded time pauses admission. A clock that returns to an earlier time does not revive an expired lease.

## Admitting an effect

`Coordinator::effect` admits one protected setup, launch or forge write. The coordinator checks the following, in order:

1. The credential belongs to a worker.
2. The host holds the named acquisition, and that acquisition is not lost or shut down.
3. Coordinator time is before the deadline less the stop margin.
4. A fresh observation at the claim authority confirms the exact acquisition.

The admission is recorded, and only then does the callback run with the publisher. The publisher still makes its own ledger and claim-watch checks. A lost confirmation marks the acquisition lost. An unavailable authority pauses admission.

## Pausing, barriers and handoff

| Condition | Result |
| --- | --- |
| The authority is unavailable, a transition is unconfirmed, or the clock is unusable | Admission pauses. A new `acquire` is `Paused` until an operator calls `resume`. Renewals and effects still need fresh confirmation. |
| A claim transition's reply was lost | The transition stays pending. The task admits no acquisition (`ReconciliationRequired`) until an operator's `reconcile` finds its disposition at the authority. |
| The holder's lease expired, or the authority no longer confirms it, or the holder reported shutdown | The task needs recovery (`RecoveryRequired`). It is never taken over automatically. |
| The publisher has a pending write for the task | The task admits no acquisition and no recovery (`EffectsUnresolved`). |

_Table 2. Barriers. Every barrier survives a restart._

`recover` hands a task off. It needs positive evidence that the holder can act no more: either the holder host's own `report_shutdown`, or an operator's `isolate` of that host. An expired lease alone is not evidence (`ShutdownEvidenceRequired`). The publisher then reconciles every pending write. Any write still unknown refuses the recovery. Finally the coordinator releases a live lease, or recovers an expired one with the claim authority's `recover` operation. Only after that can another host acquire. The coordinator records the isolation in its history and refuses that host’s credential while the isolation record remains in effect.

## The recover operation

`claim_authority::Operation::Recover(acquisition)` clears a lease whose deadline has passed. It is admitted only when it names the current acquisition and that acquisition's deadline is at or before authority time. A live lease is `held`, and another acquisition is `superseded`. Like a release, it needs no eligibility, and a confirmed recovery is `released`. The journal records it as a `recover` transition with no deadline. Its verification accepts the transition only at or after the recorded deadline. A recovery submitted while the owner is live is `contended`, and nothing is written. The `taskalisk.claim-evidence/1` schema accepts `recover` as an operation kind. Existing records still replay unchanged.

## State and history

The coordinator's state directory, created with mode `0700`, holds two files.

| File | Contents |
| --- | --- |
| `coordinator.lock` | Locked with `flock` for the coordinator's lifetime. A second instance on the same state fails to start with `AmbiguousOwnership`. |
| `transitions.jsonl` | One `taskalisk.coordinator-transition/1` record per line: `format`, `version` (consecutive from 1), `coordinator`, `scope`, `at` (coordinator time, or `null` when the clock was unusable), `actor` (the authenticated principal and role, or `null`) and `event`. |

_Table 3. The coordinator's state. Each record is appended and synced before it takes effect._

The events are `started`, `paused`, `resumed`, `submitted` (a claim transition and its host, recorded before it is sent), `settled` (the `taskalisk.claim-evidence/1` record of the request), `reconciled`, `lost`, `cleared`, `effect_admitted`, `shutdown_reported` and `host_isolated`. On start, the coordinator rebuilds its state from the history. Pauses, holders, pending transitions, shutdown evidence and isolations therefore survive a restart. A torn final line is a write that never completed, and the coordinator drops it. A gap, a malformed record or an inconsistent transition refuses to start (`Unavailable`). A record written by another coordinator ID or for another scope refuses to start (`AmbiguousOwnership`). The pilot has no automatic failover. Moving a scope to another coordinator is an operator migration (ADR 0015 D9).

## Configuration

| Input | Requirement |
| --- | --- |
| `coordinator` | This coordinator's ID. Every record names it. |
| `scope` | The deployment scope. A subject from another scope is `Foreign`. |
| `state` | The state directory, absolute. Its parent must exist. |
| `publisher_ledger` | The trusted publisher's ledger directory, absolute. |
| `registrations` | The operator-approved principals. A principal registered twice is `InvalidConfig`. |
| `timing` | `Timing::ADR_0015` for the pilot. The renewal interval and the stop margin must be shorter than the lease. The authority's own lease must match: for the journal, `claim_journal::Config::lease_ms`. |

_Table 4. Inputs to `Coordinator::open`, with the claim authority, the forge and the coordinator clock. The same clock should drive the journal (`claim_journal::Clock`)._

## Limits

| Limit | Owner |
| --- | --- |
| Credential revocation depends on the coordinator’s state. A fresh state directory or an edited history that omits the isolation loses that revocation. A restart with the original history preserves it. | Deployment operator |
| There is no transport. A deployment must carry credentials to the coordinator over an authenticated, confidential channel, and must keep each secret on its host. | Executor lifecycle (flyingrobots/taskalisk#10) and the multi-host staging gate |
| The coordinator cannot check that its claim authority uses the same scope, store and lease as its own configuration. The operator configures both. | Multi-host staging gate |
| Recovery needs an operator. Automatic takeover waits for a proven fence on every protected effect (ADR 0015 COULD). | ADR 0015 |
| The history grows with every renewal and is replayed in full at start. | Pilot measurements |
| These tests run on one machine. The authority is in memory, with the journal's lease rules. Real hosts, real partitions and a protected remote belong to the staging gate. | [Multi-host staging gate](../../decisions/0015-task-claiming.md#rollout-gates) |

_Table 5. Behaviour outside this module and who owns it._

## Verification evidence

The tests in `crates/taskalisk/tests/coordinator.rs` drive an in-memory claim authority with the journal's lease rules. The authority shares the coordinator's simulated clock, so a test can partition it, lose its replies, skew the clock, or restart the coordinator on the same state. The forge is scripted, so a write can stay unresolved. The `recover` operation is tested against the claim authority in `crates/taskalisk/tests/claim_authority.rs` and against real Git and signatures in `crates/taskalisk/tests/claim_journal.rs`.

| Acceptance case (flyingrobots/taskalisk#199) | Tests |
| --- | --- |
| An unregistered host or stale acquisition cannot request an effect | `an_unregistered_or_misauthenticated_host_cannot_request_anything`, `a_stale_or_borrowed_acquisition_cannot_request_an_effect`, `an_acquisition_the_authority_no_longer_confirms_is_stale`, `an_effect_inside_the_stop_margin_is_refused`, `roles_separate_worker_requests_inspection_and_operator_recovery`, `a_foreign_scope_is_refused` |
| Simulated skew, renewal failure, partition and restart cannot make two hosts authoritative for one task | `clock_skew_never_makes_two_hosts_authoritative`, `a_renewal_failure_pauses_admission_and_hands_off_to_nobody`, `a_partitioned_holder_is_replaced_only_after_isolation_and_resolved_effects`, `a_lost_acquisition_reply_holds_the_task_until_it_is_reconciled`, `a_restart_keeps_every_barrier`, `a_restart_with_an_unrecorded_reply_reconciles_before_admission`, `a_second_coordinator_for_the_same_state_is_refused` |
| Positive shutdown or isolation evidence and resolved effects before handoff; attributable, versioned transitions | `a_handoff_needs_shutdown_evidence_and_resolved_effects`, `a_partitioned_holder_is_replaced_only_after_isolation_and_resolved_effects`, `transitions_are_attributable_and_versioned`, `a_tampered_history_refuses_to_start`, `a_torn_final_record_is_not_a_transition`; for the `recover` operation, `recovery_clears_only_the_current_acquisition_after_its_deadline`, `an_expired_lease_is_recovered_only_after_its_deadline` and `a_recovery_recorded_before_the_deadline_is_an_illegal_transition` |
| Pilot timing: 60-second lease, 15-second renewal, 10-second stop margin | `grants_carry_the_pilot_timing_in_coordinator_time`, `an_effect_inside_the_stop_margin_is_refused` |

_Table 6. Acceptance cases and the tests that show them. They run in the default `cargo test --workspace --locked`._

Dependent work needs these versions: `taskalisk.coordinator-transition/1`, `taskalisk.claim-evidence/1` with the `recover` operation, `taskalisk.claim-journal/1` with the `recover` transition, `taskalisk.publisher-ledger/1`, and `Timing::ADR_0015`.
