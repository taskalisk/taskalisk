# Views: the generated comment on a container

Reference for the view contract. [ADR 0003](decisions/0003-milestone-and-roadmap-upkeep.md) proposes the views, ADRs [0004](decisions/0004-views-live-in-a-generated-comment.md) to [0013](decisions/0013-define-the-root-failure-scope-and-board-partition.md) decide where they are published, by whom and under what limits, and [ADR 0017](adr/0017-witnessed-view-publication-and-drift-repair.md) establishes the external Git publication ledger, failure precedence, and explicit drift repair. The exact failure matrix and board predicates were adopted in the [decision rulings](decisions/decision-rulings.md). Status: the renderer is implemented as `taskalisk views render` (flyingrobots/taskalisk#277; see [The renderer](#the-renderer-taskalisk-views-render)), the publication ledger's storage as a library (flyingrobots/taskalisk#378; see [The publication ledger](#the-publication-ledger)), and the writer as `taskalisk views publish` (taskalisk/taskalisk#279; see [Write protocol](#write-protocol)), which reads the enrolment inventory. The enrolment workflow that creates comments, the sync workflow and the doctor rules are not built yet; each unbuilt rule names the witness that will show it.

## Roles and scope

- **ROADMAP:** the container named by the `roadmap` input of the sync workflow (`owner/repo#N`). Discovery never picks it. Its children must be milestones.
- **Milestone:** a child of the ROADMAP. Its children must be tasks, or gates, which are ordinary tasks.
- **Task:** any issue the compiler admits. Within the selected ROADMAP, a task belongs to at most one milestone. This rule constrains the view's selection; it does not change what the format lets a container hold.
- **Selected members:** the tasks reached from the named root through its milestones. A view describes that set and no other. V1 has no "Unassigned" row, because a traversal from a root cannot list the tasks that belong nowhere.
- Membership is `.children` only. No frontmatter field is added. Views never change the graph.
- Membership and publication are limited to the home repository. A member's prerequisite in another repository stays an edge, and the compiler observes it as it does today.

A root that holds tasks directly is not a ROADMAP. No ROADMAP view is published for it until it has the shape root, milestones, tasks ([0013](decisions/0013-define-the-root-failure-scope-and-board-partition.md)).

## The generated comment

Each enrolled container has one designated comment, and all of its views are published there ([0004](decisions/0004-views-live-in-a-generated-comment.md)). A milestone's comment holds a summary, a board and a dependency graph. The ROADMAP's comment holds a table of its milestones.

The comment's first line is a machine-readable record:

```text
<!-- taskalisk:view v1 container=owner/repo#N kind=milestone renderer=1 profile=<version> digest=<sha256> text=<sha256> -->
```

- `v1` is the comment protocol. Parsing rules are fixed by it.
- `kind` is `milestone` or `roadmap`.
- `renderer` and `profile` are stored apart from the digest, so the writer can tell a version change from an input change without another hash.
- `digest` is the view digest defined below. The visible footer shows its first 16 hex characters.
- `text` is the SHA-256 of every byte after the record's line. It is supplementary metadata only and is never treated as authentication. Authoritative prior-content evidence lives outside the comment in the Git-backed publication ledger ([ADR 0017](adr/0017-witnessed-view-publication-and-drift-repair.md)), covering the entire comment body including its machine-readable record.
- The record is the only HTML comment the writer generates.

The footer links to the workflow's status page, a stable address, and says that a failed refresh leaves the previous view in place. A view describes the observation it was rendered from. It does not promise the current state of the world.

## The renderer: `taskalisk views render`

`taskalisk views render --repo . --roadmap OWNER/REPO#N` compiles the same plan as `taskalisk plan` with the same discovery, trust and `--profile` flags, and renders the generated comment of the named ROADMAP and of each of its milestones from that one compile. It writes nothing to GitHub: it is the text a writer would publish. Each comment is one `taskalisk.view` line (1.0.0, [output contract](topics/output/README.md#generated-view-comments)), the ROADMAP's first and then the milestones' in written order; `--human` prints each comment's text.

What is implemented, with its witnesses in `crates/taskalisk/tests/views_render.rs` and the `view_comments` unit tests:

- *Roles and scope* and the topology checks of *Failures*: `roadmap.none`, `roadmap.multiple`, `view.topology`, `milestone.mixed_children`, `milestone.multi_membership`, `view.cross_repo` and `view.unclassified` each refuse the whole run, and no view is printed. A plan that is not `ok` renders nothing and reports the plan's own findings and errors.
- *The generated comment*: the first-line record, exactly as specified, with `profile` set to the planning profile's identity (for example `taskalisk/cross-repository-pull-requests/1`) and `text` the SHA-256 of every byte after the record's line. The footer shows the first 16 hex characters of the digest.
- *View inputs and digest*, *Board classification* and *Estimates*, read from the compiler's status, frontier, dispatchable set and close reasons. The compiler now records each closed node's close reason (`issue_dag_core::CloseReason`); nothing is recomputed.
- *Size and degradation*: budgets counted in Unicode scalar values, the graph, then the board, then the counts dropped whole, the undegraded text in `full_text`, and `view.size` for a comment that still does not fit. A board of more than 20 items is folded in `<details>`.
- *Board form*, *Escaping* and *Trust*: a Markdown table board and the status-coloured Mermaid graph with the legend of the build artifacts; Markdown cells use the C5 cell encoder and Mermaid labels the status diagram's encoder; an untrusted member shows its identifier and `(untrusted issue)`.

Where this page is silent, the renderer does the following:

- A milestone's graph draws every member, in written order, coloured as the `dag.json` projection colours it, and closed members as `done`; a not-planned member's label starts with `(not planned)`. It draws every declared edge into a member, dotted when the compiler counts the closed prerequisite as complete, and each prerequisite outside the milestone as a node labelled with its identifier and state only, the inputs the digest covers.
- A child repeated within one container is selected once, at its first place.
- A declared secret's value is redacted from the titles before rendering and hashing, as the build artifacts redact theirs. A comment whose rendered text still spells a secret's value is refused alone with `view.secret`, a code this page does not list.
- The ROADMAP's comment holds its totals (the counts section) and a table of its milestones (the board section). It has no graph.
- The footer links to the repository's Actions page, `https://github.com/OWNER/REPO/actions`, because the workflow and its file name do not exist yet. The workflow issue should replace it with the workflow's own status page.

## Local build artifacts

Every `plan` whose plan is `ok` writes the compiled DAG as local files beside
its receipt: `dag.json`, `dag.md` (the status-coloured Mermaid diagram and
its legend), `dag.dot`, `dag.html` (a self-contained viewer of the same
diagram, flyingrobots/taskalisk#236) and `manifest.json`, under `.parley/receipts/<run>/`
(flyingrobots/taskalisk#234). They are not views in the sense of this page.
Nothing publishes them, and [0004](decisions/0004-views-live-in-a-generated-comment.md)
still governs what is published. A published view can be rendered from the
same `dag.json`, which holds the compiler's result and is never recomputed
by a renderer. The output contract describes the files under
[Build artifacts](topics/output/README.md#build-artifacts).

`dag.html` has a search box, *Find an issue* (`/` moves to it;
flyingrobots/taskalisk#237). It matches what is typed, ignoring case, in
each node's issue reference, title, repository and milestone, lists the
matches and announces their count to assistive technology. The up and
down arrows move through the matches and Enter chooses one. Choosing a
node centres the view on it, zoomed to fit its network: its ancestors and
descendants over the edges of `dag.json`, never the drawing. Every other
node and every arrow that leaves the network is dimmed; no node moves.
Escape, or an empty search, restores the full view.

`dag.html` also has four filter buttons (flyingrobots/taskalisk#238): All,
Open Frontier, Closed Issues and Critical Path. Each lights exactly the set
`dag.json` records for it: its `frontier`, its nodes whose `state` is
`done`, or its `critical_path`. The page reads the sets and computes none.
Every other node, and every arrow with an end outside the set, is dimmed;
no node moves. The buttons are toggle buttons (`aria-pressed`), one
pressed at a time; pressing the pressed filter again returns to All, and a
live region announces how many issues are shown. A filter combines with a
chosen search result: an issue stays lit only when it is in both the
filter's set and the chosen network.

## Enrolment

Enrolment is what makes a comment a publication target. It is a separate, approved operation, and regeneration never performs it ([0006](decisions/0006-generated-writes-are-exempt-from-propose-then-apply.md)).

- The enrolment list is `.taskalisk/views/enrollments.json` in the home repository, versioned and reviewed at the default branch. Its schema is:
  ```json
  {
    "version": 1,
    "enrollments": [
      {
        "container": "owner/repo#146",
        "comment_id": 1234567890,
        "expected_author": "github-actions[bot]"
      }
    ]
  }
  ```
  Each entry names the `container` (`owner/repo#N` in the home repository), the comment's immutable integer `comment_id`, and the normalised `expected_author` login. It changes only through a reviewed pull request.
- Enrolling a container uses a dedicated, explicitly approved enrolment workflow running with `GITHUB_TOKEN` (no trust allowlist entry, per [0005](decisions/0005-publish-with-the-workflow-token.md)). It creates the comment, captures and verifies the initial comment in the publication ledger before admitting the enrolment, records the comment's ID, and adds one stable link to the issue body. For a new container this makes it the first comment under the body.
- The body link is the only body edit in this design, and it is a proposed, approved edit like any other.

A target is valid only when all four identities match: the repository, the parent issue, the comment ID and the author. A marker, a matching record or the shared bot author alone never identifies a target. A deleted or missing comment is not recreated and not rebound to another comment.

## What the writer may touch

The writer updates the designated comments of enrolled containers, and nothing else. It never writes an issue body, never writes a comment a person wrote, and never creates or deletes a comment.

No-loss is therefore scoped: issue bodies and human-authored comments cannot be overwritten, because the writer has no path to them. The generated comment itself is disposable. A person or a privileged workflow can still edit it, and the writer treats that as drift.

## View inputs and digest

A view's inputs are the values its text is rendered from, and nothing else:

1. Member identity and written order from `.children`.
2. For each member: its state (open or closed), its close reason as the compiler normalises it (completed, not planned, or unrecognised), its status after rule S2, whether it is in the frontier (Q1), whether it is dispatchable (Q2), its estimate or a missing marker, and its display text.
3. For each external prerequisite a member names: its identity and state. External prerequisites are never counted as members.
4. For a milestone, the dependency edges between members, each by identifier and state. Without them, two members that swap their prerequisite would produce the same digest, and a stale diagram would stay published.
5. For the ROADMAP, everything that can change a displayed row: each milestone's identity, order, title and state, its selected task membership, and the counts and estimates rolled up from those tasks. A digest over the root's direct children alone is not enough.
6. The profile version, the renderer version and the view kind.

```text
view_digest = SHA-256(canonical JSON of [kind, renderer_version, profile_version, inputs])
```

Rules:

- The digest covers no timestamp and no global compile hash. A change to an issue outside a view's inputs does not change that view.
- Display text of an untrusted issue is replaced by its identifier. The digest uses the replacement, so untrusted text never enters the digest.
- The writer's own output is never an input. Designated generated comments are excluded from planning and from completion evidence. Trusted completion comments that the active profile allows ([0001](decisions/0001-rust-issue-dag-contract.md), section 7) keep their role; the exclusion names the generated comment, not comments in general.

Witnesses:

| Change | Required result |
| --- | --- |
| A task moves between two milestones | Both milestones' views and the ROADMAP's change; the planning result may not |
| An open member closes as not planned | `open` falls by one and `not_planned` rises by one; `done` is unchanged |
| An unrelated issue changes | No view of an unaffected milestone changes |
| The sync writes a view | A second sync with no input change makes zero comment mutations |
| A prerequisite edge moves between two members, every other input unchanged | The milestone's digest changes, and its graph changes |
| A task's estimate changes | Its milestone's view and the ROADMAP's row both change |
| The generated comment is edited | The planning result and the completion evidence are unchanged |

## Board classification

Every selected member is assigned exactly one column, closed members included. Closed-state rules come first. The first rule that applies wins.

| Order | Predicate | Column or result |
| --- | --- | --- |
| 1 | Closed, with the compiler's reason completed | Done |
| 2 | Closed, with the compiler's reason not planned | Not planned |
| Guard | Closed with an unrecognised reason, or an unsupported or incomplete compiler state | Finding; the run makes zero comment mutations |
| 3 | Open, status `in-review` | In review |
| 4 | Open, status `wip` or `in-progress` | Active |
| 5 | Open, status `parked` | Parked |
| 6 | Open, status `blocked`, including an opaque blocker reported this way | Blocked |
| 7 | Open, in the frontier (Q1) and dispatchable (Q2) | Ready |
| 8 | Open, not in the frontier, with no earlier match | Waiting |
| Guard | Any state no rule matches, such as in the frontier but not dispatchable with no earlier status | Finding; the run makes zero comment mutations |

The classification reads the compiler's outputs. It never inspects pull requests and never reimplements admission or a profile rule. Three consequences follow:

- A completed task stays Done even when a linked pull request is still open.
- A task with draft and non-draft pull requests appears in one column, the one S2 chose.
- A task with status `blocked` and no open prerequisites is in the frontier but not dispatchable. It appears in Blocked, never in Ready.

A later profile's rules, such as the `/3` hold, stay in that profile. The renderer does not apply them early.

Summary arithmetic, over the same member set as the board:

```text
members = done + not_planned + open
open = in_review + active + parked + blocked + ready + waiting
```

Within a column, members appear in `.children` written order.

## Estimates

- The total is the sum of `.size_hours` over open members that have one.
- The count of open members without an estimate is printed beside the total. The total is never presented as complete.
- External prerequisites never contribute to the total.

## Size and degradation

- The writer budgets **60,000** characters for the comment's whole payload: the record, headings, links, notices and every section. Each section is capped at **24,000**.
- These are application budgets, chosen to stay under GitHub's limit for a comment. The server's limit and its counting unit are checked against the real API before the job is enabled.
- The issue body's length uses none of this budget.
- When the budget is exceeded, the writer degrades the form in this order: graph, then board, then counts. A degraded view never truncates a graph mid-node; the graph is dropped whole.
- If the payload is still over budget after degradation, that comment is refused.
- The full, undegraded render goes into the job summary, and the comment names it as the place to look.
- Boards with more than 20 items are wrapped in `<details>` with a summary line giving the item count.

## Board form

The board is a Markdown table in v1, and the status-coloured Mermaid dependency graph stays ([0010](decisions/0010-a-table-board-with-a-dependency-graph.md)). The board shows the status partition; the graph shows dependencies. Both come from one compile and one profile. A Mermaid `kanban` board is outside v1. It needs its own proposal, with a live render on GitHub.

## Escaping

- Titles of trusted issues are escaped with the cell and code-span encoders for Markdown text.
- Mermaid labels use a separate encoder. The Markdown encoders are not a Mermaid encoding contract.
- Display text, and any other interpolated content, must never contain `<!--` or `-->`. A test asserts both: the record is present and exact, and no interpolated text carries a comment delimiter.
- The tool builds every link from owner, repository and number.

## Trust

- The comment publisher authenticates with the workflow's `GITHUB_TOKEN`. The ledger push authenticates with the deploy key named in the trust boundary below. No identity is added to the trust allowlist, and the trust gate does not change ([0005](decisions/0005-publish-with-the-workflow-token.md)). Permission to publish does not make the bot trusted.
- Untrusted issues and pull requests (`issue.untrusted`, `pull_request.untrusted`) show their identifier and a marker. Their titles never appear.
- An untrusted pull request does not set a status. Pull requests that are not admitted are not read for their draft flag, so an untrusted pull request cannot move a task to Active.
- Untrusted frontmatter cannot cause exit 2. It is a finding about that issue; the run's validity is decided by admitted issues only.
- The writer never publishes a view for a container that is not admitted.

## Write protocol

The writer has two phases. Preflight decides what the run may write and can refuse the whole run. Publication then writes one comment at a time using a write-ahead intent and reconciliation protocol backed by the durable Git ledger on `refs/heads/taskalisk/views-state` ([ADR 0017](adr/0017-witnessed-view-publication-and-drift-repair.md)). A first publication needs the reviewed default-branch inventory and a captured ledger; the writer fails closed when either is missing.

**Preflight, before the first mutation:**

1. Reconcile every open publication intent (an interrupted run or an `outcome-unknown` target) recorded in `refs/heads/taskalisk/views-state` before attempting new writes. If reconciliation observes neither the previous nor intended body digest (unexpected mutation) or cannot observe the comment, refuse the run.
2. Compile once. Every view in the run is rendered from this one observation set. One compile is one collected observation set, not an atomic GitHub snapshot: its reads happen one after another, and GitHub can change between them.
3. Check the basis and the hierarchy. A failure here is global (see *Failures*).
4. Check every enrolled target's identity. A failure here is global.
5. Read each enrolled target comment (its full body bytes) and compare its digest against the external publication ledger's last verified `body_digest`.
   - If required prior-content evidence is missing from the ledger (`view.unverified`), refuse the run globally.
   - If the observed full-body digest differs from the ledger's last verified digest (`view.drifted`), refuse the run globally. Independently established drift takes precedence over presentation defects, even when the edit also broke the machine-readable record or sections.
6. Parse each target comment and its record. Once external ledger evidence confirms the observed bytes match the previously authorized bytes, a comment whose record or sections cannot be parsed, that uses an unknown protocol, carries a renderer newer than the binary's, or is over budget after degradation is refused locally (`view.malformed`, `view.version`, `view.size`). The writer never downgrades, migrates, recreates or rebinds it.
7. Classify every remaining target, comparing the stored `renderer` and `profile` before the digest:

   | Renderer or profile | Inputs | Result |
   | --- | --- | --- |
   | Unchanged | Unchanged, and the rendered text equals the stored text | `unchanged`; nothing to write |
   | Unchanged | Changed | Write |
   | Changed | Unchanged | Needs an explicit reviewed run; otherwise the run makes zero comment mutations |
   | Changed | Changed | Needs an explicit reviewed run; otherwise the run makes zero comment mutations |
   | Unchanged | Unchanged, but the rendered text differs from the stored text | Refuse (`view.divergence`); the run makes zero comment mutations |

   A version change needs the explicit run whether or not the inputs changed too, so an input change cannot carry a renderer upgrade through ([0007](decisions/0007-the-bulk-write-guard-classifies-changes.md), amended). `view.divergence` (identical rendering inputs and identities producing different output) indicates potential renderer nondeterminism and must be investigated and fixed rather than cleared by repair.
8. Apply the backstop. Count the comments the run would write, not their sections. The bound is derived from the reviewed enrolment inventory in `.taskalisk/views/enrollments.json`. If the count exceeds the bound, the run makes zero comment mutations. A locally refused target is never removed from the count to bring a run under the bound.

A refusal in steps 1, 3, 4, 5, 7 (version/divergence) or 8 means zero comment mutations for the run; reconciliation in step 1 may still append ledger receipts. Drift is cleared only by a separate, explicitly approved, digest-bound repair command (`taskalisk views repair --propose OWNER/REPO#N` followed by `taskalisk views repair --apply <proposal-digest>`), never by a generic `--force` flag.

**Publication, batched intents before and settlement after comment writes:**

Because ledger writes (`contents: write`) and comment writes (`issues: write`) run in isolated jobs, the workflow records the batch of publication intents on `refs/heads/taskalisk/views-state` before the comment publisher job runs, updates each approved comment one target at a time in the publisher job, and settles the observed outcomes in a downstream ledger job. The current `taskalisk views publish` command performs that sequence in one process; the isolated jobs remain the unbuilt workflow:

9. In the preflight/intent job, persist a publication intent on `refs/heads/taskalisk/views-state` for every target that will be written, binding `previous_body_digest`, `intended_body_digest`, `view_digest`, `renderer`, `profile`, and `run`. Ordinary unchanged runs avoid ledger commits.
10. In the comment publisher job, recheck each target comment immediately before writing and update the comment by its ID with the intended text. (GitHub's comment update API offers no body-digest compare-and-swap; rechecking narrows the race window without claiming atomicity.)
11. Read the comment back and hand its full-body digest, or the fact that it could not be read, to the settlement job. The settlement job settles each open intent from that observation ([The publication ledger](#the-publication-ledger)); the observation, not the API response, decides the outcome.
12. Each target ends with one outcome in the run report. The ledger records only the outcomes that change a target's evidence:

    | Outcome | Meaning | Ledger record |
    | --- | --- | --- |
    | `unchanged` | The intended text equals the verified text; nothing was written | None: no intent was recorded |
    | `refused` | Preflight refused this comment | None: no intent was recorded |
    | `written-and-verified` | The read-back is the intended body | A `written-and-verified` receipt; the intended body becomes the verified one |
    | `failed` | The read-back is still the previous body: the write was rejected or is not visible | A `failed` receipt; the previous body stays the verified one, and a later run may publish again. If the write shows up after this receipt, the next run sees a body that is not the verified one and is refused as `view.drifted`, although Taskalisk wrote it |
    | `mismatch` | The read-back is neither the previous nor the intended body | A `mismatch` receipt; the target has drifted, and, while only Taskalisk writes the ledger, every later write is `view.drifted` until repair |
    | `outcome-unknown` | The comment could not be read back (the request timed out, its response was lost, or the read failed) | None: the intent stays open, and that open intent is the record; while only Taskalisk writes the ledger, every later write is `view.unverified` until a run reconciles it |

    The open intent as the only record of `outcome-unknown`, and `failed` as an observation rather than proof of rejection, are ratified in [ADR 0017's amendment](adr/0017-witnessed-view-publication-and-drift-repair.md#amendment).
13. On `outcome-unknown`, observe the comment again (and reconcile against the recorded intent on the next run) before any retry. Never retry a write blind. If the run ends before the outcome is known, it ends unsuccessful and reports the target as unknown.
14. On `mismatch`, do not write again. Report both texts in the job summary.

GitHub offers no transaction across comments. The guarantee of zero comment mutations belongs to preflight. After publication starts, a failure can leave some comments written and others not. The run reports every target's outcome, is marked unsuccessful if any target ended `refused`, `failed`, `mismatch` or `outcome-unknown`, and never claims atomicity. The intended outputs of a run share one compile, but the comments visible at one moment can come from different runs.

The update in step 10 is the only step that writes to GitHub comments. Rate limits are measured against the real API before the job is enabled; the fake `gh` is not evidence for production cost.

### The publication ledger

The ledger's storage is implemented as a library, `taskalisk::views_ledger` over the state-branch helpers of `issue-dag-git` (flyingrobots/taskalisk#378). The writer (`taskalisk views publish`, taskalisk/taskalisk#279) fetches, opens, writes and pushes `refs/heads/taskalisk/views-state`; the workflow will too. Its witnesses are `crates/taskalisk/tests/views_ledger.rs` and `crates/issue-dag-git/tests/state_ref.rs`.

- **Layout.** `refs/heads/taskalisk/views-state` holds one flat tree with one JSON log per enrolled target, `OWNER~REPO~ISSUE~COMMENT_ID.json` (`~` is in no GitHub owner or repository name): `version` (1), `target` (`repository`, `issue`, `comment_id`, `expected_author`) and `entries`, oldest first. An entry is an `intent` (the target, `previous_body_digest`, `intended_body_digest`, `view_digest`, `renderer`, `profile`, `run`) or a `receipt` (the same, plus `observed_body_digest` and `outcome`). Witness: `the_ledger_file_is_one_json_log_per_target`.
- **Capture.** The first entry is a `captured` receipt of the enrolled comment's initial body. A target is never captured twice, and neither is its comment ID under another issue, repository or author, because a GitHub comment ID names one comment. Owner, repository and author are compared in lower case, and a log is never read for another author. Capture creates a missing branch and cannot tell a deleted branch from one never created, so a writer must not capture over an unexplained missing branch. Witnesses: `a_captured_target_is_never_captured_again`, `a_comment_id_is_captured_for_one_target_only`, `owner_and_repository_case_never_make_a_second_target`, `a_log_is_never_read_for_another_author`, `comment_identities_outside_github_names_are_refused`.
- **Intent and settlement.** An intent is recorded only when the observed body is the last verified one and no intent is open; settling it records a receipt. An unchanged run commits nothing: the capture is one commit, an intent and its settlement two more, and an unchanged re-run none. Witnesses: `golden_intent_then_settlement_then_unchanged_rerun_commits_twice_then_never`, `an_intent_is_refused_unless_the_observed_body_is_the_verified_one`.
- **Reconciliation.** Settling in the same run and reconciling an interrupted run on the next one are the same step. The previous digest records a `failed` receipt (the change is not visible; the previous body stays verified and a new publication may be attempted; a write that shows up after the receipt is then refused as `view.drifted`, although Taskalisk made it, which fails closed as [ADR 0017's amendment](adr/0017-witnessed-view-publication-and-drift-repair.md#amendment), item 2, records); the intended digest records `written-and-verified`; neither records `mismatch` and refuses as `view.drifted`, which, while only Taskalisk writes the ledger, every later intent also is until repair; a comment that cannot be observed writes nothing, keeps the intent open and refuses as `view.unverified`. Only outcomes that change the evidence are recorded: `unchanged`, `refused` and `outcome-unknown` write nothing, and an open intent is the record of an unknown outcome. Witnesses: `reconcile_previous_closes_the_intent_and_keeps_the_previous_baseline`, `reconcile_intended_settles_through_observation`, `reconcile_neither_records_the_mismatch_and_refuses_as_drift`, `reconcile_cannot_observe_keeps_the_intent_open_and_refuses_as_unverified`, `a_write_visible_after_a_failed_receipt_is_refused_as_drift`.
- **Missing, unreadable or corrupt evidence** is `view.unverified`, never an empty ledger. Any git failure while reading the ledger counts:
  - a missing branch, or a target with no log. Capture creates a missing branch and cannot tell a deleted branch from one never created, so a writer must not capture over an unexplained missing branch; one open `Ledger` refuses a branch deleted under it as `NotFastForward`. Witnesses: `a_missing_state_branch_is_unverified`, `a_target_without_evidence_is_unverified`, `a_deleted_state_branch_is_never_recreated_by_an_open_ledger`.
  - a symbolic state branch, dangling or not, a branch that points at something other than a commit or at an object the store does not hold, a log that is not a regular file, or a log whose blob is missing. Witnesses: `a_symbolic_state_ref_is_unverified_and_never_moves_its_target`, `unreadable_evidence_is_unverified`, `evidence_git_cannot_read_is_unverified`.
  - a log that does not decode or names another target, including when `capture` meets it. Witnesses: `a_corrupted_receipt_log_is_unverified`, `a_capture_over_a_corrupt_log_is_unverified`.
  - a well-formed log of another version, or one that records a history the protocol cannot produce: no leading capture, two captures, a capture for another target or that does not observe its own body, an intent for another target, from a body that is not the verified one or that changes nothing, a receipt with no open intent or that differs from its intent in any bound field, a receipt with no observed body or one that does not match its outcome, an entry after a mismatch, or two open intents. Witnesses: `a_well_formed_history_the_protocol_cannot_produce_is_unverified`, and `a_digest_is_exactly_64_lower_case_hexadecimal_digits` for the digests in it.
- **Fast-forward only, within one open ledger.** Each operation of an open `Ledger` re-reads the branch and refuses one that no longer descends from the commit it last read; each commit is a compare-and-swap fast-forward, so a writer that moved the branch first is refused (`Contended`, which may be retried: the retry re-reads and re-checks) and nothing is overwritten. A rewritten branch (`NotFastForward`) is not retried. A new `Ledger` is checked against an earlier run's tip and the remote's before it opens (next item). Ledger commits never touch `HEAD`, the index or a work tree, and never follow a symbolic ref. Witnesses: `a_rewritten_state_branch_is_refused_as_non_fast_forward`, `a_competing_fast_forward_is_read_and_built_on`, `a_writer_that_moves_the_branch_first_makes_the_update_contended` (a unit test in `crates/taskalisk/src/views_ledger.rs`), and `a_symbolic_ref_is_refused_and_its_target_never_moves`, `a_competing_update_is_refused_and_leaves_the_ref`, `a_non_fast_forward_update_is_refused_even_from_the_current_value`, `commits_files_without_touching_head_index_or_work_tree` in `state_ref.rs`.
- **Checked against the earlier run and the remote before opening** (flyingrobots/taskalisk#456). Every ledger commit records the tip it leaves in the local ref `refs/taskalisk/views-state-tip`, which default refspecs neither fetch nor push; a recorded tip that already descends from it, left by another ledger, is kept. That record is made after the commit lands, so a `LedgerError::Git` from `capture`, `record_intent` or `settle` can mean the branch has already moved: the caller re-reads the ledger rather than assume nothing was written. `Ledger::open` takes the name of a remote the configuration gives a URL and reads that remote's `refs/heads/taskalisk/views-state` with `git ls-remote`, which fetches nothing and moves no ref. It opens only when the local branch descends from the recorded tip, when one exists, and from the remote's tip; a remote commit the local object store does not hold is one the branch does not descend from. A missing remote branch is consistent only when neither the local branch nor a recorded tip exists and no published baseline exists, which the check reads as a first run, and a missing local branch descends from nothing, so neither is read as agreement. Otherwise it refuses before any write with `Diverged`, which is `view.unverified`, and names the remedy: fetch and fast-forward a branch behind the remote; push a branch the remote lacks; restore a branch rewritten or deleted after the last run, or, after a deliberate manual repair, record the repaired tip with `git update-ref refs/taskalisk/views-state-tip <commit>`. A remote name that `git remote` does not list, that has no configured URL or that starts with `-`, a remote that cannot be read, and a recorded tip that cannot be read as a commit are each `view.unverified`, never a missing branch or a first run. Reading the remote runs the transport commands the user's own configuration or environment names, which the module comment of `crates/issue-dag-git/src/lib.rs` lists. `Ledger::open_unchecked` skips the check, for a caller that has made it and for tests of the ledger's own protocol. Every ledger commit also records the tip it leaves in `refs/heads/taskalisk/views-baseline`. The publisher pushes that branch after `refs/heads/taskalisk/views-state`, and only the publisher writes it. `Ledger::open` reads the remote baseline with `git ls-remote --symref` before any write, and never peels a symbolic baseline. When a baseline exists, the remote state branch must exist and descend from it, so a fresh clone, including every job of the [workflow](#workflow), refuses a remote branch that was rewound, rewritten or deleted since the last publication. A missing remote baseline is a first publication only when no baseline exists anywhere: neither that remote branch, nor a local state branch, nor a recorded tip. An unreadable baseline is `view.unverified`, never a first run. Git omits a dangling symbolic baseline from `ls-remote`. When the remote URL is a local repository, the direct read inspects that repository and refuses a symbolic baseline, dangling or not. A remote that is not a local repository cannot show a dangling symbolic ref over the wire. A lost baseline blocks publication until an operator verifies `refs/heads/taskalisk/views-state` and re-initialises `refs/heads/taskalisk/views-baseline` (taskalisk/taskalisk#495). The views-state ruleset named `Taskalisk views-state protection` (taskalisk/taskalisk#455) is live as ruleset `29982181`. Witnesses: `a_ledger_that_descends_from_the_earlier_run_and_the_remote_opens`, `a_local_branch_behind_the_remote_is_refused_before_any_write`, `a_local_branch_rewritten_after_the_last_run_is_refused_before_any_write`, `a_missing_remote_branch_is_refused_once_a_ledger_exists`, `a_missing_local_branch_is_refused_after_an_earlier_run_or_against_the_remote`, `a_remote_that_cannot_be_read_is_unverified`, `a_recorded_tip_that_cannot_be_read_is_unverified`, `a_local_branch_rewound_after_the_last_run_is_refused_before_any_write`, `a_refusal_against_the_remote_names_its_remedy`, `publication_records_a_durable_baseline_the_publisher_can_push`, `a_fresh_clone_opens_over_an_unchanged_remote`, `a_fresh_clone_is_refused_when_the_remote_was_rewound_past_the_baseline`, `a_fresh_clone_is_refused_when_the_remote_was_rewritten_since_the_baseline`, `a_first_publication_is_told_apart_from_a_deleted_remote_branch`, `an_unreadable_baseline_fails_closed`, `a_dangling_remote_baseline_fails_closed`, `docs_no_longer_say_a_fresh_clone_cannot_detect_a_rewound_remote` (integration tests in `crates/taskalisk/tests/views_ledger.rs`), `a_later_recorded_tip_is_kept`, `a_recorded_tip_that_moves_during_the_update_is_retried` (unit tests in `crates/taskalisk/src/views_ledger.rs`), and `a_remote_branch_is_read_exactly_and_without_fetching`, `a_remote_ref_that_ls_remote_matches_by_its_tail_is_never_the_branch`, `a_remote_that_is_not_configured_or_cannot_be_read_is_never_a_missing_branch`, `a_configured_remote_whose_name_is_an_option_is_never_passed_to_git`, `a_listed_remote_without_a_url_is_never_read_as_a_url`, `a_remote_whose_url_git_does_not_use_is_never_read_as_a_url`, `a_malformed_remote_branch_name_is_refused_before_git_sees_it`, `reading_a_remote_runs_the_transport_command_the_users_configuration_names`, `ancestry_is_read_between_full_commit_ids`, `a_symbolic_remote_ref_is_unreadable_when_read_directly`, `a_dangling_symbolic_remote_ref_is_unreadable_when_read_directly` (integration tests in `crates/issue-dag-git/tests/state_ref.rs`), and `a_remote_listing_is_matched_by_exact_name_and_refused_when_malformed` (a unit test in `crates/issue-dag-git/src/state_ref.rs`).
- **Failures while writing.** A ref lock another process holds fails the update as a git error with no finding; nothing is written, and the caller reports or retries it. `Contended` is `view.unverified` for a run that stops on it; a retry that succeeds leaves no finding. File names on the branch are one plain path component, never a dot file or `.git` under any case or its short name `GIT~1`. Witnesses: `a_held_ref_lock_is_a_git_error_and_writes_nothing`, and `names_and_revisions_that_are_not_plain_are_refused`, `a_dangling_symbolic_ref_is_refused_not_absent` in `state_ref.rs`.
- **Trust boundary.** Ledger content is not authenticated. Fast-forward-only holds within one open `Ledger`, and across runs only as far as the check above reaches. In a clone that keeps its recorded tip, a local branch rewound, rewritten or deleted after the last run is refused, and in any clone a local branch that does not descend from the remote's tip is refused. The published baseline on `refs/heads/taskalisk/views-baseline` survives a fresh checkout, so a remote branch rewound, rewritten or deleted since the last publication is refused even when no local tip remains (taskalisk/taskalisk#495). A descendant commit is never detected. The baseline is not authenticated: anyone who can rewrite both the state branch and the baseline can hide a rewind, which is why the ruleset is required. Any job with `contents: write`, or any collaborator with write access, can append a descendant commit that replaces a target's log, for example erasing a `mismatch` receipt or an open intent, unless a ruleset restricts updates to `refs/heads/taskalisk/views-state`. The recorded tip is a local ref, so it protects against changes to the branch made outside the ledger, not against someone who also moves that ref. The guarantees on this page hold only while Taskalisk alone writes the ledger. The ruleset named `Taskalisk views-state protection` (taskalisk/taskalisk#455) is specified in `.github/rulesets/views-state.json` and is live on `taskalisk/taskalisk` as ruleset `29982181`. It targets `refs/heads/taskalisk/views-state`, restricts creation, updates and deletions, and blocks non-fast-forward pushes. Enforcement is `active`. Its only bypass actor is `DeployKey`, with a null actor id, so a write deploy key of this repository can update the branch. The publisher identity is the write deploy key titled `taskalisk views publisher`. The private key is the Actions secret `TASKALISK_VIEWS_DEPLOY_KEY`, and it is not stored in the repository. Comment writes still authenticate with the workflow `GITHUB_TOKEN` ([0005](decisions/0005-publish-with-the-workflow-token.md)); that token is not a bypass actor. The live listing returns the update rule without echoing `update_allows_fetch_and_merge`; the specification keeps that parameter false. A repository ruleset on `taskalisk/taskalisk` refused `Integration` `15368` with HTTP 422, because GitHub requires that app to belong to the ruleset source or the owner organization, and the Actions app does not. A bypass list that includes the repository admin role would let every admin update the branch and would defeat the restriction. Any write deploy key of this repository can bypass this ruleset, and the key can push a ref that no other ruleset protects. The `main` ruleset has an empty bypass list, so this key cannot update `main`. On 2026-12-19 a non-bypass create, update and delete of `refs/heads/taskalisk/views-state` were refused, and a push authenticated as the deploy key created, fast-forwarded and deleted that branch. The test branch was removed after those checks. The owner's ruling of 2026-12-07 (M2) requires this ruleset before automatic publication.

## Failures

The scope of a failure depends on what failed. A semantic, authority or guard failure stops the whole run. A presentation problem in one known comment stops that comment only ([0013](decisions/0013-define-the-root-failure-scope-and-board-partition.md)).

| Condition | Result | Finding |
| --- | --- | --- |
| Invalid frontmatter, a cycle, or an incomplete observation (`gh` or `git` failure) | The run makes zero comment mutations | The compiler's own finding |
| A required prerequisite that is unresolved or cannot be read, including one in another repository | The run makes zero comment mutations; the edge is kept and reported as incomplete | The compiler's own finding |
| No root, or more than one root named | The run makes zero comment mutations | `roadmap.none`, `roadmap.multiple` |
| The root holds a task, a milestone holds a container, a task is in two selected milestones, or a member is in another repository | The run makes zero comment mutations | `view.topology`, `milestone.mixed_children`, `milestone.multi_membership`, `view.cross_repo` |
| A member that no board rule classifies, including an unrecognised close reason | The run makes zero comment mutations | `view.unclassified` |
| A target whose repository, parent, comment ID or author does not match, a missing target, or an ambiguous enrolment | The run makes zero comment mutations | `view.identity` |
| A renderer or profile change without an explicit reviewed run | The run makes zero comment mutations | `view.upgrade` |
| Missing prior-content evidence in the publication ledger, or an unresolved interrupted publication | The run makes zero comment mutations | `view.unverified` |
| Observed comment bytes differ from the ledger's last verified digest (takes precedence over presentation defects) | The run makes zero comment mutations; requires `taskalisk views repair` | `view.drifted` |
| Rendered text differs with every identity and input unchanged | The run makes zero comment mutations; investigate and fix the renderer | `view.divergence` |
| The backstop count is exceeded | The run makes zero comment mutations | `view.bulk` |
| A known enrolled comment whose bytes match the ledger is malformed, uses an unknown protocol, has a renderer newer than the binary's, or is over budget after degradation | That comment is refused; valid peers may publish; the run is unsuccessful | `view.malformed`, `view.version`, `view.size` |
| An API or network failure after preflight | Earlier writes may remain; each outcome is recorded | Per-target outcome |
| An untrusted member | Its identifier is shown, without its title | None |

A refused milestone comment does not remove that milestone from the ROADMAP: its tasks came from the same complete compile, so the ROADMAP still counts them. If an implementation cannot keep semantic validation independent of a comment's formatting, it must refuse the whole run instead.

A failing view is reported, never silently absent. A run that is refused in preflight leaves every comment unchanged. A run that fails during publication leaves unchanged only the comments it had not yet written; those it wrote keep their new text. In both cases the run report and the workflow status show the failure. A failed compile does not prove a view is wrong; it means the view's current correctness is unverified.

## Triggers

| Event | Why it matters |
| --- | --- |
| `issues`: opened, edited, closed, reopened, transferred, and deleted | Membership, state, body edits, identity |
| `pull_request`: opened, edited, reopened, ready for review, converted to draft, closed | Linked pull requests drive S2 status |
| `workflow_dispatch` | Manual reconciliation, the explicit reviewed run, and the hook for other writers |
| `schedule` (nightly) | Catches events that were not delivered; best effort, since scheduled runs can be delayed |

Labels do not trigger runs: S2 does not read labels. The workflow never uses `pull_request_target`. That trigger runs with the base repository's write permissions for events from forks, and this workflow needs neither a pull request's code nor its secrets.

Writes made with `GITHUB_TOKEN` do not start workflows. The publisher therefore cannot trigger itself, and other workflows that edit issues with that token must dispatch this one or accept the nightly delay.

## Workflow

- Hosted as a reusable workflow in `flyingrobots/taskalisk`, called by full SHA from each consumer repository. A consumer's file is about ten lines.
- Inputs: the `roadmap` reference, the pinned Taskalisk revision, and a flag that marks an explicit reviewed run.
- Permissions: the comment-publishing job keeps `contents: read`, `issues: write`, `pull-requests: read`, and authenticates comment writes with `GITHUB_TOKEN`. Dedicated preflight/intent and settlement jobs push `refs/heads/taskalisk/views-state` and then `refs/heads/taskalisk/views-baseline` with the deploy key in `TASKALISK_VIEWS_DEPLOY_KEY`, not with `GITHUB_TOKEN`. The live ruleset `Taskalisk views-state protection` (`29982181`) restricts creation, updates, deletion and non-fast-forward pushes on `refs/heads/taskalisk/views-state`, and its only bypass actor is a repository deploy key. Any permission not listed is `none` once a `permissions` block exists.
- Guard: the publishing job runs only when the event's pull request is from the same repository. Fork pull requests get a read token and no write path. The job never runs a pull request's code.
- Build: the approved Rust revision is built from source with locked dependencies ([0008](decisions/0008-build-the-approved-source-revision.md)). The build identity is the full source commit, the lockfile digest, the toolchain, the target and the features. The run records that identity and the digest of the executable it actually ran. A cache entry is used only when its provenance is this trusted workflow; a cache key alone proves nothing. One cold and one warm build are measured when the workflow exists.
- Concurrency: `group: taskalisk-views-<repository>` with `cancel-in-progress: false`. GitHub then keeps one running run and one pending run; a newer pending run replaces the older one. That eviction is intended: every run recomputes the whole view set from current state.
- Each run collects current state after it enters the concurrency group, so a superseded run never publishes stale input.
- The job summary carries the full renders and the per-target outcomes.

## Stopping and rollback

- To stop writes, disable the workflow and cancel both the queued run and the run in progress. A run that has started publication may already have written some comments; cancelling it stops the rest and does not undo those. Removing a container from the enrolment list stops future writes to its comment.
- Removing an enrolment leaves the comment in place. A person deletes it. The body link is removed by a proposed, approved edit.

## Doctor rules

The doctor is not built. Its rules are specified here, and they reuse the validators the sync job already runs.

| Code | Finding |
| --- | --- |
| `roadmap.none`, `roadmap.multiple` | The named root does not exist, or more than one root is named |
| `roadmap.not_pinned` | The root is not pinned. GitHub documents a limit of three pinned issues per repository, so pinning is checked, not forced |
| `milestone.orphan` | A milestone is not a child of the root |
| `milestone.empty` | A milestone has no children |
| `milestone.multi_membership` | A task is a child of two selected milestones |
| `milestone.mixed_children` | A container has both task and container children |
| `milestone.state_mismatch` | A milestone is open with every child closed, or closed with open children. Reported; never closed automatically |
| `view.topology` | The root holds a task directly |
| `view.identity` | An enrolled target is missing, or its repository, parent, ID or author does not match |
| `view.stale` | A comment's digest differs from the digest of its current inputs |
| `view.drifted` | A comment's bytes differ from the publication ledger's last verified digest, which means something edited it |
| `view.unverified` | Prior-content evidence in the publication ledger is missing or cannot be verified |
| `view.malformed` | A comment's record or sections cannot be parsed |
| `view.size` | A section or the comment is at its budget |
| `view.version` | A comment's renderer is newer than the binary's |
| `view.cross_repo` | A member is in another repository, which v1 does not support |

Stale, drifted and unverified are different states, and the doctor reports them separately. V1 has no finding for native GitHub milestones: without a defined correspondence, a mismatch has no expected value ([0009](decisions/0009-native-milestones-are-observational.md)).

## Acceptance witnesses

Each witness is a test or a recorded live check, named when it is implemented. The renderer's witnesses are implemented in `crates/taskalisk/tests/views_render.rs`, the publication ledger's are listed under [The publication ledger](#the-publication-ledger), and the writer's are implemented in `crates/taskalisk/tests/views_publish.rs`; the workflow and live witnesses have not run.

- A membership change without a dependency change: affected views change, and the planning result is unchanged. Planning means the frontier, the ranking and the batch. Implemented: `a_membership_change_changes_the_affected_views_and_not_the_plan`.
- A second sync with no input change makes zero comment mutations. Implemented: `a_first_publish_writes_each_enrolled_comment_and_a_second_writes_nothing`.
- Every board overlap above, an empty milestone, and unique membership. Implemented: `each_member_is_in_exactly_one_column_by_the_first_rule_that_applies`, `the_roadmap_and_its_milestones_render_as_the_golden_comments`, `a_task_in_two_milestones_is_refused`.
- Wrong repository, wrong parent, wrong comment ID and wrong author are each refused, and so are an ambiguous enrolment and a deleted target. None is rebound. Implemented: `a_wrong_repository_parent_comment_id_or_author_is_refused_and_never_rebound`, `an_ambiguous_enrolment_or_a_deleted_target_is_refused`.
- A run of the publisher leaves every issue body and every human-authored comment byte for byte unchanged. Implemented: `a_publish_run_leaves_issue_bodies_and_human_comments_unchanged`.
- The four combinations of version change and input change behave as the preflight table says. Implemented: `the_four_version_and_input_combinations_follow_the_preflight_table`.
- A comment edited by hand is never overwritten by an ordinary run; independently established drift causes global preflight refusal and requires `taskalisk views repair`. Implemented: `drifted_or_unverified_evidence_stops_the_whole_run_even_when_the_marker_is_broken`.
- One comment whose bytes match the publication ledger but whose record cannot be parsed is refused locally while two valid peers publish, and the run is unsuccessful. Implemented: `a_verified_malformed_comment_is_refused_locally_while_valid_peers_publish`.
- One ledger-matched generated comment whose sections cannot be parsed is refused locally while two valid peers publish, and the run is unsuccessful. Implemented: `a_ledger_matched_comment_whose_sections_cannot_be_parsed_is_refused_locally`.
- A feature-branch enrolment inventory does not select write targets when the default branch has none. Implemented: `a_feature_branch_inventory_does_not_select_targets_when_the_default_branch_has_none`.
- A rewritten local `origin/HEAD` does not select a feature-branch inventory. Implemented: `a_rewritten_origin_head_does_not_select_a_feature_branch_inventory`.
- An update whose read-back differs ends `mismatch`, and a lost response that is never resolved ends `outcome-unknown`; each makes the run unsuccessful. Implemented: `mismatch_and_outcome_unknown_make_the_run_unsuccessful`.
- A topology error, a missing required prerequisite, an identity failure and a guard refusal each produce zero comment mutations. The renderer's part, a topology error rendering no view, is implemented: the `*_is_refused` tests. The writer's part is implemented: `topology_identity_and_guard_refusals_write_nothing`.
- The first target is written and the second request fails or is lost: the run reports both, and the unknown outcome is observed before any retry. Implemented: `a_partial_publication_reports_every_target`, `an_unknown_outcome_is_observed_before_any_retry`.
- A long comment stays within budget by degrading, or is refused. Implemented: `a_graph_over_its_section_budget_is_dropped_whole`, `a_board_over_budget_goes_after_the_graph`, `a_comment_that_cannot_fit_is_refused` (unit tests in `crates/taskalisk/src/view_comments.rs`).
- A pull request changes the sync code: the workflow still runs the pinned revision, and the run records the executable's digest.
- Rate limits: a representative real run is measured for REST and GraphQL calls and elapsed time before the job is enabled.
- Mermaid: the constructs that Taskalisk emits, including titles with quotes, brackets and backticks, render on GitHub. The golden milestone graphs (`tests/fixtures/render/views/comments/*.mmd`) parse with the CI-pinned mermaid-cli; a live render on GitHub is still owed.

The boundary witnesses in `crates/taskalisk/tests/views_publish.rs` pass, so the regeneration exemption is in `AGENTS.md`.

## Remaining live checks before production enablement

The design questions from #278 are settled in [ADR 0017](adr/0017-witnessed-view-publication-and-drift-repair.md). Only live platform checks remain before enabling the workflow in production:

- **Comment size and Unicode counting**: GitHub's documented limit is `65,536` characters (`body is too long (maximum is 65536 characters)`, checked 2026-12-06); verify the exact server-side Unicode counting unit (UTF-16 code units vs. Unicode scalar values) against the real API before enabling production writes (retaining `60,000` overall and `24,000` per section in the meantime).
- **`issues: deleted` trigger**: GitHub Actions' `issues` trigger documents `deleted` when the workflow is on the default branch (checked 2026-12-06); verify live delivery/behavior in a test workflow run.
- **State-branch permissions and recovery**: validate `refs/heads/taskalisk/views-state` branch protection, isolated `contents: write` job permissions, and interrupted-write reconciliation in a live workflow run.
- **Three-pin limit**: check the three-pin limit against the live repository before `doctor` relies on `roadmap.not_pinned`.
- **Production API cost**: measure REST and GraphQL call counts and elapsed time on a representative run before enabling the nightly schedule.
