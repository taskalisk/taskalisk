---
title: Taskalisk FAQ
summary: Answers common questions from first-time visitors, contributors, and operators evaluating Taskalisk.
type: explanation
audience: first-time visitors, contributors, and operators
visibility: public
authors: [James Ross, Gemini 4 Hydrogen (Medium)]
created: 2026-12-08T00:00:00-08:00
updated: 2026-12-20T03:38:00-08:00
related: [taskalisk/taskalisk#573]
---

# Taskalisk FAQ

This FAQ answers common questions from skeptical first-time visitors, contributors, and operators evaluating Taskalisk. Overlapping questions from the two source questionnaires are merged and incremented in rank (Rank 2 at the top, followed by Rank 1), so the most frequently asked questions appear first.

## Typical workflow

1. Clone this git repo
2. Fire up an agent in this directory
3. Say "Please build and install this globally for my agents, including the SKILLs."
4. Say "Please use Taskalisk to plan feature XYZ, then use Taskalisk to execute it."

That's it. Sometimes your agents will ask you to approve things. Otherwise, keep an eye on them and steer as needed.

## Table of contents

- [Typical workflow](#typical-workflow)
- [Top questions (Rank 2)](#top-questions-rank-2)
- [What and why (Rank 1)](#what-and-why-rank-1)
- [Setup and daily use (Rank 1)](#setup-and-daily-use-rank-1)
- [Safety and trust (Rank 1)](#safety-and-trust-rank-1)
- [Ranking and scheduling (Rank 1)](#ranking-and-scheduling-rank-1)
- [Scale and ecosystem (Rank 1)](#scale-and-ecosystem-rank-1)
- [Format and stability (Rank 1)](#format-and-stability-rank-1)
- [Project and evidence (Rank 1)](#project-and-evidence-rank-1)
- [Appendices](#appendices)

## Top questions (Rank 2)

These eleven questions appeared in both question sets and carry Rank 2. They cover how Taskalisk works day to day, why it stores edges in issue frontmatter instead of GitHub's native relationships, how it protects against untrusted public issues, and what its output format does.

### What does a normal workflow or first session look like, from clone to merged PR?

A normal session starts by compiling the open backlog with `taskalisk plan`, picking conflict-free tasks from the ranked frontier, executing each task on a branch behind a draft PR, and merging only after review and checks pass.

In practice, you build or install the `taskalisk` binary and install the `taskalisk`, `taskalisk-execute`, and `taskalisk-explorer` skills into your agent host, then start a new session in the project checkout you want to plan. Archives through `v2.1.2` package only `taskalisk/`. The agent runs `taskalisk plan --repo .` in that project checkout, proposes new `issue-dag/2` tasks or `--add-edge` edits for your approval (*Propose, then apply*), and once approved, dispatches workers through `taskalisk-execute` to open a draft PR, drive tests from red to green, run a fresh-context Baker Street review, wait for bot review, and pass the merge gate (`READY` decision, zero unresolved threads, green CI). Every step leaves a JSONL receipt in `.parley/receipts/`.

Once the initial backlog has frontmatter, subsequent sessions start straight at `taskalisk plan` and the ranked frontier.

### Why store dependencies in fenced YAML frontmatter instead of GitHub's native `blocked_by`, sub-issues, labels, or milestones?

Taskalisk uses fenced YAML frontmatter (`issue-dag/2`) as the single source of truth because GitHub's native relationships and labels bypass the body-edit-history trust gate and create a second mutable store.

Under Control C1 in [the threat model](threat-model.md), a `triage` collaborator on GitHub can set native `blocked_by` relationships and labels without having `write` permission, whereas `taskalisk` verifies both the issue author and every editor in GitHub's body edit history (`userContentEdits`). Native relationships also cannot enforce strict schema validation (unknown `.` keys failing loudly, `owner/repo#N` qualified references, or forbidding containers from blocking), and storing edges in both frontmatter and GitHub's UI would introduce sync drift; native relationships and milestones are therefore treated strictly as observational or drift-comparison mirrors (`--compare-relationships`).

Frontmatter keeps the graph tool-neutral, versioned, and protected by the same authorship and edit-history checks as the issue text itself.

### Do I have to write `.dag: issue-dag/2` frontmatter and memorize CLI flags myself?

No; the `taskalisk` agent skill is designed to draft the templates, write the `issue-dag/2` frontmatter, and invoke the `taskalisk` CLI commands on your behalf.

You only need to describe what you want to build or change, review the drafted issue bodies or edge commands the agent proposes, and approve them before the agent writes to GitHub. Advanced users and scripts can run `taskalisk plan`, `taskalisk edit`, `taskalisk doctor`, and `taskalisk create` directly, and `taskalisk --help` documents every flag and schema.

The human's job is reviewing scope and approving changes, not hand-formatting YAML blocks.

### What do I have to approve, and how much autonomy does the agent have?

Under the skill's *Propose, then apply* rule, the agent cannot silently mutate GitHub issues, add or remove edges, or merge pull requests on its own.

Read-only planning (`taskalisk plan`, `taskalisk doctor`, `taskalisk parked`) runs freely. Any GitHub issue write—creating a task or container, editing frontmatter or body scope, running `taskalisk edit --add-edge` / `--remove-edge`, posting comments, or closing an issue—must be shown to you verbatim and approved first, with the one exception of generated view comments in designated view issues ([ADR 0006](decisions/0006-generated-writes-are-exempt-from-propose-then-apply.md)). Merging to `main` requires explicit human authorization by default, and `decision` issues always require human merge.

In short, planning and local exploration are autonomous, while durable GitHub state changes and merges are gated on your approval.

### Can I adopt Taskalisk on an existing backlog, and what happens to normal issues without frontmatter?

Yes; you can adopt Taskalisk incrementally on an existing repository without converting every old issue first.

An issue in the home repository without `issue-dag/2` frontmatter is classified as *unmodeled*: it is listed for visibility and does not become a graph node or block your modeled work. If a trusted modeled task explicitly names an unmodeled issue in `.blocked_by`, that referenced issue becomes an *opaque node*—it blocks its dependents until closed, contributes no edges or resource holds of its own, and is never dispatched.

This lets you model one new feature or milestone in `issue-dag/2` while normal teammate and external issues continue to live in the same repository undisturbed.

### Why build from source and verify release ZIP checksums instead of `brew install` or `cargo install taskalisk`?

Building from a pinned, verified source revision is currently the primary path for supply-chain integrity, while pre-built binaries via GitHub Releases, `crates.io`, Homebrew, and `npm` are planned.

Select the same approved revision for the binary source and the skill release archives. Verifying `SHA256SUMS` checks the archive bytes, and `cargo build --release --locked` (or `cargo install --path crates/taskalisk --locked`) locks dependencies; neither check proves that the ZIP and the checkout are the same revision. Building from source will remain fully supported and encouraged even after pre-built packages are published across GitHub Releases, `crates.io`, Homebrew, and `npm`.

Checksum verification and source builds give cautious operators a verifiable baseline today while package distribution catches up.

### Which AI coding agents and operating systems are supported, and does execution work on Linux?

The skills are tested with Claude Code (`claude`), Antigravity (`agy`), and Codex (`codex`); planning works on both Linux and macOS, while the built-in OS execution sandbox (`[seatbelt]`) currently supports macOS only.

Any host that supports `SKILL.md`-based agent skills can load `skills/taskalisk/`, `skills/taskalisk-execute/`, and `skills/taskalisk-explorer/`. The Rust compiler (`taskalisk plan`, `edit`, `doctor`, `views`) relies only on Rust, `git`, and `gh`, so it runs on Linux and macOS. However, the built-in production runner sandbox in `crates/taskalisk/src/runner/seatbelt.rs` uses macOS `sandbox-exec` (`seatbelt`), and [the output contract](topics/output/README.md) documents that non-macOS hosts currently refuse sandboxed runner preflight with `preflight.sandbox` (`platform-unsupported`).

If you run planning and agent-driven execution via `taskalisk-execute` in your own host workflow, Linux and macOS both work; if you use the binary's built-in sandboxed runner, macOS is required today.

### What executes the DAG: a compiled program or an agent following instructions?

Today, `taskalisk` is a compiled Rust planner and CLI, while `taskalisk-execute` (`skills/taskalisk-execute/SKILL.md`) is a written procedure for AI agents rather than an autonomous daemon.

As [README.md](../README.md) and [skills/taskalisk-execute/SKILL.md](../skills/taskalisk-execute/SKILL.md) state explicitly, `taskalisk-execute` is a specification that tells a coordinator agent how to pick frontier tasks, check for existing branches/PRs, dispatch worker agents, enforce RED-to-GREEN tests, run Baker Street review, and check the merge gate. Meanwhile, supporting Rust modules for a coordinator, publisher, claim journal, and macOS seatbelt runner already exist in `crates/taskalisk/src/` as the programmatic execution infrastructure is built out.

Right now, Rust computes and validates the DAG deterministically, and your coding agent drives the execution loop.

### Anyone can file an issue or fork PR on a public repo—what stops it from hijacking my agent?

Taskalisk's trust gate (Controls C1–C4 and C7 in [docs/threat-model.md](threat-model.md)) refuses to admit untrusted issues or fork PRs into the compiled graph or agent prompts.

When `taskalisk plan` reads GitHub, it checks the author's repository permission (`OWNER` or `write`/`maintain`/`admin`, or explicit `--trust` / `--trust-codeowners` allowlist) and checks **every editor** in the issue's body edit history (`userContentEdits`). Issues authored or edited by strangers or `read`/`triage` collaborators emit an `issue.untrusted` finding, their bodies are never parsed, their titles are redacted to `(untrusted issue)` in outputs and views, and they are excluded from worker start prompts; fork PRs from untrusted authors emit `pull_request.untrusted` and never count as completion evidence.

A public stranger can file an issue, but the compiler drops its body and title before any agent sees them as actionable work.

### How does Taskalisk work across repositories and owners, and what happens when an issue or repository moves?

Taskalisk supports cross-repository and cross-owner DAGs using `owner/repo#N` references. Live reads use the home owner, the published default-branch `.taskalisk/scope.toml`, and any `--trust-owner` or `--trust-repo` flags. It detects repository transfers transparently or fails loudly when an unmapped move occurs.

Every `.id`, `.blocked_by`, and `.children` entry must be fully qualified (`owner/repo#N`). Discovery follows references into any repository inside that read scope, including repositories named by the published `.taskalisk/scope.toml`. When GitHub redirects a transferred issue or renamed repository, `taskalisk` detects the mismatch against `.id` (`reference X moved to Y (transferred)`), and the repository-move mechanism ([ADR 0016](adr/0016-transparent-repository-moves.md)) lets an operator record verified repository aliases so cross-repo edges survive renames cleanly.

Cross-repo graphs stay explicit and never silently point at the wrong issue after a transfer.

### Why is every output line JSON, and what are `.parley/receipts/` for?

Every command emits versioned [Parley](https://github.com/flyingrobots/parley) JSON Lines by default so agents and scripts get deterministic, schema-validated records while humans can pass `--human` for prose.

As specified in [Decision 0002](decisions/0002-parley-output-contract.md), each output line carries a declared schema ID and version (such as `taskalisk.plan` or `taskalisk.error`), ordered with the summary first, then the ranked frontier, batch, and details. Each run writes its scrubbed receipt to `.parley/receipts/` (under a `.parley/.gitignore` of `*`, with the last 50 receipts retained) so you or an agent can audit what happened, compare frontiers across runs, or inspect exact error codes—without ever committing `.parley/` to Git.

You do not need to read or commit `.parley/receipts/` in normal work; pass `--human` when you want terminal prose, and inspect receipts only when debugging or auditing a run.

This completes the Rank 2 questions; the sections below cover the remaining Rank 1 questions grouped by theme.

## What and why (Rank 1)

These questions cover what Taskalisk is at a glance, what failures it prevents, who it is for, and how it compares to letting an agent improvise or using standalone task trackers.

### What does Taskalisk do, in one sentence, without the word "DAG"?

Taskalisk turns structured dependency headers in GitHub issues into a verified, conflict-free list of what your team or coding agents can safely work on next without stepping on each other or starting blocked work.

### What goes wrong without it? Give one concrete failure it prevents.

Without an enforced dependency graph and resource check, an agent or contributor picks up Task B while Task A—which defines the schema or API Task B assumes—is still open or in an unmerged PR, causing wasted implementation, merge conflicts, and rework on an outdated base.

Taskalisk prevents this by verifying prerequisite closure across repositories, holding dependent tasks out of the open frontier until their blockers merge, and checking `.holds` and `.meters` so two parallel agents do not claim the same exclusive worktree or device at the same time.

### Who is it for, and who should not use it?

Taskalisk is for solo engineers and small teams running multiple parallel branches or AI coding agents on GitHub who want deterministic ordering, strict security boundaries around public issues, and auditable merges.

You should **not** use it if you want a zero-setup visual Kanban board, if your team refuses structured YAML headers in issue bodies, if your issues live exclusively in Jira or Linear today, or if you work strictly sequentially on one small repository where a flat issue list is enough.

### Why not let the agent read the issue list and decide?

An LLM reading a raw issue list improvises dependencies from noisy prose, misses transitive blockers across repositories, has no shared resource lock model, and will happily ingest prompt injections planted in public issues or fork PRs.

Taskalisk moves dependency resolution, cycle detection, transitive reduction, ranking, and trust verification into a deterministic offline Rust compiler so the agent acts on verified facts rather than guesses.

### How is this different from Beads, Taskwarrior, or Task Master?

Taskalisk stores its graph directly inside GitHub issues as `issue-dag/2` YAML frontmatter rather than in a separate local database or JSON file, and pairs that graph with a GitHub authorship/edit-history security gate.

Tools like Taskwarrior, Task Master, or local-first trackers (like Beads) maintain task state in local files or custom stores that sit beside your issue tracker. Taskalisk keeps the issue body as the single source of truth on GitHub, supports cross-repo and cross-owner edges, enforces GitHub collaborator and edit-history trust before admitting any issue, and emits versioned Parley JSONL receipts.

## Setup and daily use (Rank 1)

These questions explain what tools you need installed and how the binary and skill versions relate to each other.

### What do I need installed, and which tools are required for planning only?

The table below lists each dependency and whether it is needed for planning only, execution, or development tests.

| Tool | Required for | Notes |
| --- | --- | --- |
| Rust (`rustc` / `cargo` >= 1.100, Edition 2024) | Building from source (or tests) | Required until pre-built binaries are published for your platform |
| `gh` (authenticated GitHub CLI) | Live planning and edits | Not needed for `--offline --from-bundle` / `--from-record` |
| `git` (>= 2.36) | Planning (`plan` checks branches) and execution | Required for repo branch inspection and worktrees |
| Git Locks (`git-locks`) | Parallel execution / run-time resource locking | Not required for `taskalisk plan` alone |
| Parley (`parley_emit.py`) | Repository test suite only | Vendored in `tests/vendor/parley/`; not installed separately by users |

_Table 1. Tooling requirements by workflow phase. Planning requires only the `taskalisk` binary, `git`, and an authenticated `gh` CLI._

Offline replay (`taskalisk plan --offline --from-bundle FILE`) requires only the `taskalisk` binary itself.

### What is implemented, what is a written procedure, and what is planned?

The compiler, trust gate, replay/bundle engine, view renderer, and PR merge-gate checks are implemented in Rust, while agent orchestration is a written procedure (`taskalisk-execute`) and multi-host execution infrastructure is partially built.

| Area | Current state | Where it lives |
| --- | --- | --- |
| Graph compiler, transitive reduction, ranking, `.holds`/`.meters`, trust gate (C1–C4, C15, C18), `plan`, `edit`, `doctor`, `parked`, `views`, `gate`, `--capture-bundle` / replay | Implemented in Rust and tested | `crates/issue-dag-core`, `crates/issue-dag-gh`, `crates/taskalisk` |
| Coordinator-assigned dispatch, RED-to-GREEN loop, Baker Street review, bot-review wait, human merge for decisions | Written procedure for agents | `skills/taskalisk-execute/SKILL.md` |
| Offline graph and backlog inspection | `taskalisk explore` plus the explorer skill | `skills/taskalisk-explorer/SKILL.md` |
| Coordinator, signed claim journal, trusted publisher, macOS seatbelt runner | Library/internal modules in Rust (not all wired as public CLI subcommands yet) | `crates/taskalisk/src/coordinator.rs`, `claim_journal.rs`, `publisher.rs`, `runner/` |
| Non-macOS OS sandbox, Linear/Jira adapters, pre-built binary packages | Planned | [docs/rfc/0003-issue-sources.md](rfc/0003-issue-sources.md), [docs/topics/output/README.md](topics/output/README.md) |

_Table 2. Implementation status across Taskalisk subsystems._

In short, everything needed to plan, validate, edit, render views, and check merge gates is live Rust code today.

### What is the coordinator, journal, and reservations code for, if no CLI command calls it?

Modules like `coordinator.rs`, `claim_journal.rs`, `git_locks_reservations.rs`, and `publisher.rs` implement the Rust backend for multi-host task claiming, lease renewal, and scoped-authority publishing designed in [ADR 0015](decisions/0015-task-claiming.md) and [RFC 0007](rfc/0007-task-claiming.md).

They are tested in the workspace test suite (`crates/taskalisk/tests/coordinator.rs`, `claim_journal.rs`, `git_locks_reservations.rs`, `publisher.rs`) as the programmatic foundation that will replace manual agent-side coordination with machine-enforced leases and signed claim journals.

### Why is the binary `0.1.0` while the skill is `2.1.2`?

The skill version (`2.x`) tracks the Taskalisk skill and `issue-dag/2` workflow lineage (including the earlier Python compiler), whereas the Rust crate in [crates/taskalisk/Cargo.toml](../crates/taskalisk/Cargo.toml) started at `0.1.0` during the Rust rebuild ([Decision 0001](decisions/0001-rust-issue-dag-contract.md)).

The binary and skill share the same `issue-dag/2` and Parley output contracts even though their package version numbers are on separate counters.

### Why does `.id` have to repeat `owner/repo#123` inside the issue body?

Repeating `.id: owner/repo#N` inside the frontmatter ensures a copied YAML block or a GitHub issue transfer fails loudly instead of silently misidentifying a task.

As explained in [docs/frontmatter-model.md](frontmatter-model.md), if someone pastes another issue's frontmatter or GitHub transfers an issue to a different repository, the `.id` inside the body no longer matches the issue's fetched `owner/repo#N` address, so the compiler rejects it immediately rather than planning against stale identity data.

## Safety and trust (Rank 1)

These questions explain why a planner needs a threat model, which protections are enforced in code versus agent discipline, and how credentials and denial-of-service risks are handled.

### Why does an issue planner need a full threat model and trust gate?

Because on public GitHub repositories, untrusted users can open issues and fork PRs, and any AI agent that reads those issues as work items is vulnerable to indirect prompt injection, fake completion claims, and unauthorized dependency manipulation.

[docs/threat-model.md](threat-model.md) treats every GitHub issue and PR from outside the trusted collaborator set as untrusted data, ensuring an attacker cannot inject tasks into your frontier, spoof a `Closes #N` PR to unblock dependent work, or trick an agent into running arbitrary instructions.

### Which protections are enforced by code today, and which depend on the agent following instructions?

Graph admission, trust checks, secret redaction, and PR gate verification are enforced by Rust code, while workflow discipline (asking before editing issues, running Baker Street review, not following prose commands) depends on the agent following `SKILL.md` unless running inside a configured sandbox.

| Protection | Enforced by |
| --- | --- |
| Author & body-edit-history trust gate (C1), repo scope (C2), untrusted exclusion & title redaction (C3), trusted PR checks (C4), secret scrubbing (C6) | **Rust code** (`issue-dag-core`, `issue-dag-gh`, `taskalisk`) |
| `taskalisk gate` verification (Baker Street receipt, unresolved threads, CI checks) | **Rust code** (`taskalisk::gate`) |
| *Propose, then apply* before `taskalisk edit` or `gh issue create`, running `taskalisk-execute` steps, ignoring instructions inside trusted issue prose | **Agent following skill instructions** (plus OS sandbox / scoped broker when using the macOS runner) |

_Table 3. Split between code-enforced controls and agent-procedure controls._

Never run an agent with permission checks bypassed on GitHub-derived prompts outside a sandbox.

### What can Taskalisk write to GitHub, and with whose credentials?

The `taskalisk` CLI is read-only for `plan`, `doctor`, `parked`, `gate`, and `views render`; its only issue-write commands are `edit` (updating one `.blocked_by` line via `gh api -X PATCH`) and `create` (filing a task), both using your authenticated `gh` user credentials.

During `edit`, `taskalisk` verifies that the authenticated `gh api user` login passes the same C1 trust policy and refuses to write if the token's identity cannot be verified or lacks editor trust. Under the ADR 0015 / C14 publisher architecture, protected worker writes are routed through a scoped trusted publisher rather than giving worker agents direct broad GitHub tokens.

### Can someone stall my planning by flooding the repo with issues?

An attacker can fill a public repo's open issue list up to the configured fetch limit (default 1,000 open issues in `Limits`, C15), which causes `taskalisk` to fail closed rather than silently planning on a truncated list—though `--root` scopes planning to a specific subgraph.

Because `GhForge` filters out untrusted authors before running expensive GraphQL body-edit-history batches (C15), untrusted issues do not trigger per-issue GraphQL edit-history lookups. If a repository exceeds the open-issue list cap, passing `--root owner/repo#N` lets you compile only the closure reachable from that root.

### Is the trust gate worth it on a private repo where everyone has write? Can I relax it?

Even on a private repo, the trust gate still prevents accidental edits by bots, deleted users, or read/triage accounts, and catches copied or transferred frontmatter—and you can easily allowlist any additional logins or bots with `--trust <login>` or `--trust-codeowners`.

There is no flag to disable C1 completely because failing closed is a core design invariant, but collaborators who already have `write`, `maintain`, or `admin` permission pass C1 automatically without extra flags.

## Ranking and scheduling (Rank 1)

These questions explain how Taskalisk orders ready tasks, handles urgency, and models shared resources.

### How is "what next" ranked, and why those weights?

`taskalisk` scores every open, unblocked node using five weighted terms defined in `crates/issue-dag-core/src/rank.rs` (`Terms::WEIGHTS`), designed to finish started work first and unlock the widest downstream graph next.

| Term | Weight | Meaning |
| --- | --- | --- |
| `in_flight` | `1000` | `1` when `.status` is in flight (or has an open trusted PR/branch), else `0` |
| `parked` | `500` | `1` when `.status: parked`, else `0` (kept visible above unstarted cold tasks unless weighted otherwise) |
| `descendants` | `100` | Number of open nodes transitively unblocked by this task |
| `critical_path_depth` | `10` | Longest remaining chain from this node (hops, or `.size_hours` under weighted profile) |
| `out_degree` | `1` | Direct children in the transitively reduced graph |

_Table 4. Ranking weights in `crates/issue-dag-core/src/rank.rs`._

The score is the weighted sum of the five terms, so the weights are not strict tiers. An in-flight task gains 1000 points, but enough downstream dependents can outweigh it. Ties break deterministically by identifier.

### How do I tell it something is urgent, given there is no priority field?

Taskalisk intentionally omits a subjective `.priority` field; you express urgency structurally by putting the urgent task on the critical path (as a prerequisite in `.blocked_by` of the work that depends on it) or starting it so it becomes `in_flight`.

Because downstream dependents add `100` points per transitive descendant and `10` points per critical-path step, foundational or blocking work rises to the top of the frontier automatically without priority inflation.

### What do `.holds` and `.meters` do, and when should I use them?

`.holds` declares exclusive resource keys (conflicts on exact match or subtree prefix, with `host/` sharing a machine-wide namespace across repos), while `.meters` declares counted semaphore slots (`name` for 1 slot or `name*N`, capped by `--sem-capacity name=N`).

Use `.holds` or `.meters` only when two tasks must share something for their entire duration—such as a single non-worktree checkout, a hardware device, or a limited test environment. Do **not** put short-lived build locks or separate git worktrees into `.holds`; short command locks belong to runtime `git locks`.

### Why does in-flight work get the largest single weight?

In-flight tasks add `1000` points because finishing work that already has an open branch or pull request frees held resources, prevents branch rot and merge conflicts, and reduces work-in-progress. That bonus does not always outrank an unstarted task with many downstream dependents.

## Scale and ecosystem (Rank 1)

These questions cover GitHub API behavior, rate limits, non-GitHub trackers, and offline observation bundles.

### How many API calls and how long does a plan take at 50, 500, and 5,000 issues?

The repository does not publish fixed wall-clock benchmarks for 50, 500, and 5,000 issues, because latency depends on how many issues pass the author check and require edit-history pagination; however, the query pattern is bounded by design.

`GhForge` lists open issues (`Limits::issues = 1000`) and open PRs (`Limits::pull_requests = 500`) via `gh` REST calls, checks collaborator permissions once per unique non-`OWNER` author, and batches GraphQL metadata and `userContentEdits` queries in groups of `DISCOVERY_BATCH_SIZE = 20` issues per call—skipping untrusted authors altogether (C15). At 5,000 open issues in one repo, a full home-repo scan hits the default `Limits::issues = 1000` safety cap and requires scoping with `--root`.

### How does it behave under GitHub rate limits?

Taskalisk fails closed when `gh` returns an API or rate-limit error: it records a `GhError` (`gh.command_failed`, exit `2`) and never silently compiles a partial or empty graph.

Within a run, `GhForge` caches every slot lookup (issues, owners, repositories, collaborator permissions) so each resource is fetched at most once per run, and you can capture a run with `--capture-bundle` to replay and inspect the exact graph offline with zero API calls.

### Does it work with GitHub Enterprise, Linear, or Jira?

Planning through `gh` can use a GitHub Enterprise host when `gh` is authenticated there, and Taskalisk redacts `GH_ENTERPRISE_TOKEN` and `GITHUB_ENTERPRISE_TOKEN`. `taskalisk create` forces `GH_HOST` to `github.com`, so it cannot create an issue on an Enterprise host and may target a matching repository on github.com when the writer is authorized there. Linear and Jira are **not** implemented today.

[RFC 0003](rfc/0003-issue-sources.md) explores read-only probes for Linear and Jira Cloud, and `issue-dag-core` is forge-neutral (tested against local JSON fixtures), but production adapters currently exist only for GitHub via `issue-dag-gh`.

### What is an offline observation bundle (`--capture-bundle`), and when would I actually use it?

`taskalisk plan --capture-bundle` saves the exact GitHub observations (`bundle.json`) and evaluation record (`evaluation.json`) into the run's `.parley/receipts/<run>/` directory (with tokens redacted) so you can replay the exact plan offline with `--offline --from-bundle FILE` or `--from-record FILE`.

You use it to debug a surprising plan or `doctor` finding reproducibly without hitting GitHub's API, or to verify deterministic replay after a compiler upgrade. A bundle retains trusted issue bodies. Redaction removes declared token values, not other confidential text, so inspect the bundle and restrict who receives it before sharing it.

## Format and stability (Rank 1)

These questions explain the evolution of `issue-dag` versions, compatibility guarantees, and standalone use of the format.

### Why are there four format versions in a month, and which should I write?

Write `issue-dag/2` for new issues unless you specifically need `.deferred` (`issue-dag/3`) or strict backtick-free `.holds` keys (`issue-dag/4`).

Because `issue-dag` rejects unknown `.` keys so typos never silently drop dependencies, any new `.` key or rule change increments the format version ([docs/frontmatter-model.md](frontmatter-model.md)): `issue-dag/1` (retired) allowed bare `#N` references, `issue-dag/2` (current default) requires `owner/repo#N`, `issue-dag/3` adds `.deferred`, and `issue-dag/4` forbids backticks in `.holds` keys (opt-in via `--profile issue-dag-planning/3` or `/4`).

### What is the compatibility promise for the format and the output schemas?

Both the `issue-dag` frontmatter format and Parley output schemas are strictly versioned: a released message schema or format version is never mutated incompatibly in place; breaking or additive changes get a new version number.

As [Decision 0002](decisions/0002-parley-output-contract.md) and [docs/frontmatter-model.md](frontmatter-model.md) specify, existing `issue-dag/2` issues remain readable under newer planning profiles (`issue-dag-planning/3` and `/4` admit version 2 through 3 or 4), and retired versions fail with an explicit migration message.

### Is `issue-dag` usable without Taskalisk?

Yes; `issue-dag` is explicitly designed as a tool-neutral data format whose `.` keys never reference Taskalisk by name, and the core Rust parser/planner lives in a standalone `issue-dag-core` crate with no GitHub or Taskalisk CLI coupling.

Any tool can parse the first fenced `yaml` block in an issue body and apply its own trust and admission gates before acting on it.

### What will you not add?

Taskalisk explicitly refuses to add trust or approval claims inside frontmatter (Control C17), subjective priority fields, automatic silent writes to human-authored issue bodies, or edges sourced from GitHub labels, milestones, or native `blocked_by` relationships.

## Project and evidence (Rank 1)

These questions answer honestly how Taskalisk was built, how much it has been used, and who maintains it.

### Does it measurably help? Fewer collisions, less rework, less idle time compared with a flat list?

While no formal controlled A/B benchmark is published in the repository, the author's own multi-repo usage showed a dramatic throughput jump—from barely breaking 500 commits on a good day before Taskalisk to 1,268–2,548 commits per day across repositories during a week of driving parallel agents with Taskalisk.

### Who uses it besides the author?

Taskalisk is primarily the author's personal tool (built to work cleanly for anyone), and while there is no telemetry or user registry, a couple of external contributors have already submitted pull requests on GitHub.

### How many tasks has it taken from frontier to merge, and across how many repos?

Roughly 20,000 commits across about 30 repositories have been completed using Taskalisk across the author's projects.

### Is this maintained by one person? What is the support expectation?

Yes; Taskalisk is authored and maintained by one person as an open-source Apache-2.0 project, with best-effort support and external contributions welcome.

### How was it built, and how much of the code has a human reviewed?

The codebase was built by the author driving coding agents iteratively in response to real-world pain points (for example, transparent repository moves were added after renaming a Git repository).

Every piece of Rust code goes through repeated adversarial review loops—running [Baker Street](https://github.com/flyingrobots/baker-street), Codex, and CodeRabbit until all three approve—combined with the offline conformance corpus, clippy (`pedantic` and `nursery` denied), and strict Parley contract tests.

## Appendices

### Colophon

- **Date:** 2026-12-08
- **Authors:** James (maintainer, answers to `†` questions and repository design) and Antigravity (`Gemini 4 Hydrogen (Medium)`)
- **Review status:** Agent-written draft; pending human editorial review
