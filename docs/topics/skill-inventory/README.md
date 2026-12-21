# Skill inventory

The current distribution has two tracked first-party skill roots. RC-3 requires a third, Explorer, through taskalisk/taskalisk#608. Use this inventory to identify the operations and integration requirements that must be accounted for before migrating each skill's domain operations into the executable.

## Distribution roots

The baseline is Taskalisk revision `dccc833bae40b1fd4ef65a362e34faf00e4968c6`. The entries below reconcile the committed `skills/` tree with the `SKILLS` declaration in [the release builder](../../../scripts/build_skill_release.py). A Required root denotes a release obligation with delivery still pending.

| Root | Status | Tracked entries at baseline | Resources |
| --- | --- | ---: | --- |
| `skills/taskalisk` | Shipped | 89 | Planning SKILL.md, WRITING-TASKS.md, templates, schemas, references, license and notice |
| `skills/taskalisk-execute` | Shipped | 3 | Execution SKILL.md, license and notice |
| `skills/taskalisk-explorer` | Required | 0 | Existing separately maintained renderer, graph and backlog modules, viewer template, schema and tests. Delivery owed by taskalisk/taskalisk#608 |

_Table 1. Tracked release roots and the pending RC-3 root._

The builder produces a combined ZIP using Git blobs at a committed revision, resolving tracked links to regular files, and generates a checksum manifest per root. Both shipped roots contain guidance and data. The [separate Explorer snapshot](https://github.com/taskalisk/taskalisk/tree/d862c3b8a23b7177248156c6bc276f88d5802d9f/skills/taskalisk-explorer) has 50 tracked entries outside this baseline. Its current layout and dependencies below are inputs to the port. Reconcile them again against the actual port before certifying the release. The existing builder still declares two roots.

## Planning

The [planning skill](../../../skills/taskalisk/SKILL.md) uses the binary on PATH. Source installation needs Cargo, Rust and an approved checkout with the workspace dependencies available. Live operations use Git and authenticated GitHub CLI (`gh`), an accessible target repository and enough permission for the required trust lookups. Offline operations use explicit captured inputs. The [output reference](../output/README.md#commands) enumerates the binary's operation-specific reads and effects. Every ordinary run also needs a writable, Git-ignored receipt location in its working directory.

| Operation | Reads, paths and prerequisites | Effects and migration boundary | Source |
| --- | --- | --- | --- |
| Discover output contracts | `taskalisk plan --help`, `taskalisk edit --help` or `taskalisk doctor --help`, embedded schemas and the ordinary receipt location | Emit `parley.command` and `parley.schema` events and finish the run before executing the operation | SKILL.md 345–355, [CLI dispatch](../../../crates/taskalisk/src/cli.rs#L851-L857) |
| Install templates | Skill-root `templates/issue/`, WRITING-TASKS.md, selected skill directory, target repository argument and working directory. Shell, `mkdir`, `sed`, `basename`, globs and redirection | Creates or replaces target `.github/ISSUE_TEMPLATE/` files after approval. Move installation into a declared product operation | SKILL.md 69–103 |
| Live `plan`, `--explain`, root filtering, profile, resource capacity, alias destination check | Named checkout or qualified repo, default branch scope, issues, issue history, permissions, CODEOWNERS, PR links and branches via Git/gh | Validation, readiness, metrics, frontier and batch calculated by binary, graph files on success | SKILL.md 328–388, 509–606 |
| `plan --capture-bundle`, offline `--from-bundle` and `--from-record` replay | Live inputs for capture, then named bundle or evaluation record for replay. Matching profile and committed observations | Bundle, evaluation and graph artifacts in receipt sidecar directory. Preserve distinction between live and replay | SKILL.md 389–456, 678–705, 750–755 |
| `compare-plans`, `neighborhood` | Captured bundle and two profiles or saved DAG and qualified issue ID | Binary compares profiles or reports dependency neighborhood and coverage | SKILL.md 367–388, 678–705 |
| `doctor`, `doctor --bundle`, `doctor --issue-transfers`, repository moves | Live scope/identity inputs or saved bundle, target repo, optional graph capture and baseline as applicable | Findings, transfer preview, repository identity evidence. Preflight before live plan and after approved writes | SKILL.md 367–388, 678–705, 798–801 |
| `compare-repo-moves`, rewrite preflight | Explicit baseline/candidate captures or baseline and alias settings files, optional execution scope | Comparison and rewrite preflight report | SKILL.md 367–388 |
| `budget-plan` | Captured bundle, budget catalog and optional order | Cumulative merge budget proposal | SKILL.md 367–388 |
| `parked` | Live plan, home branches, linked PRs, declaration and prerequisite state | Held-task report | SKILL.md 689–710 |
| `edit --add-edge`, `edit --remove-edge` | Live graph and child issue, authenticated writer and current body | Approved one-edge write via binary, with post-write recompile and uncertain-outcome reconciliation | SKILL.md 608–642, 820–846 |
| `create` preview and approved create | Local body file and title, target repo, approval digest, authenticated writer for apply | Preview or approved creation and self-ID binding. Preserve digest, retry and uncertainty semantics | SKILL.md 775–785 |
| `rfc` drafting and drift comparison | Named RFC, filed-row assignments, saved issue number/body inventory from `gh issue list` | Drafts and drift report, no remote mutation | SKILL.md 787–796 |
| Container drafting, creation, membership, moves and task splitting | Templates, existing issue bodies, reverse dependencies and memberships in compiled scope, GitHub-assigned IDs. Agent reasoning, web form or gh writes | Manual approved create, body/membership edits, edge changes, verification and closure. Requires operation coverage beyond existing task create/edge edit commands | SKILL.md 105–186, 757–775, 852–879 |
| Backlog inventory and lifecycle audit | Open/recently closed issues and PRs via gh, tracked design docs, `git worktree list`, `git branch --all --no-merged` against actual default branch, lifecycle observations | Human baseline reconciliation and binary audit findings. Propose missing frontmatter, dependencies and resource declarations | SKILL.md 367–388, 802–836 |
| Resource claims | Approved `.holds` and `.meters`, runtime resource keys and external git-locks | Lock held around runtime resource use through `git locks with`. Declare integration | SKILL.md 188–230, 830–836 |
| Receipt inspection, display and frontier extraction | Bootstrap run and receipt path, JSON Lines/schema pair, `jq`, shell capture, `printf`, stderr, `--human` | Parse complete successful run, display/retain selected results, copy durable evidence and avoid repeating writes. Replace shell data processing with binary output when migrating | SKILL.md 328–575 |
| Roadmap, diagrams, generated view rendering | Plan and rendering records, root and optional `ROADMAP.md` marker block, `jq`, shell pipes and redirection, browser for bundled HTML | Local markdown block, Mermaid, DOT, HTML and manifest, optional approved issue comment edit. Binary also supports `views render` for enrolled topology | SKILL.md 557–575, 645–677, 711–725, 838–843 |
| `views publish` | Live plan and reviewed default-branch `.taskalisk/views/enrollments.json`, comment IDs and publication ledger | Enrolled generated-comment updates and ledger. Keep separate from enrollment and manual comments | SKILL.md 727–739 |
| `review-audit` | Closed PRs, reviews and threads, comments and trust permissions or recorded observations file | Review-audit findings | SKILL.md 377–382 |
| `mission pin`, `mission show` | Approved manifest, digest, explicitly selected Git-backed store outside executor write scope and scope/owner identity | Pin commit or read verified pin chain | SKILL.md 377–382 |
| `execute --preview-body`, `execute --dry-run`, `gate`, `admit`, `progress` | Live repo/task/check evidence, exact PR head, operator settings, sandbox/broker where required | Preview, preflight and merge admission evidence, or macOS progress comment. See execution inventory below | SKILL.md 367–388 |

_Table 2. Planning operations, their inputs and their migration boundaries._

Bundled schemas and references resolve relative to the loaded skill. Receipts and sidecars resolve from the working directory and the run's bootstrap record, which may differ from the target repo. `TASKALISK_RECEIPT_ARCHIVE` optionally names an absolute external archive directory for retention. The normal run can prune older evidence, so preserve the run actually used. These runtime path assumptions matter for portable distribution.

## Execution

The [execution skill](../../../skills/taskalisk-execute/SKILL.md) currently describes a human and agent coordination workflow. It expects the sibling planning skill and inherits its trust and approval policy. Its task-specific toolchain, repository gates and agent host vary with the assigned repository.

| Operation | Reads and prerequisites | Effects and migration boundary | Source |
| --- | --- | --- | --- |
| Dispatch and duplicate-claim check | Live plan, target open PRs and branches via gh/Git, coordinator ledger (session or approved comment), trusted task | Coordinator assigns worker, workspace and constraints. Ledger is manually maintained | SKILL.md 20–49 |
| Worker lifecycle | Full issue, dedicated branch/worktree off default branch, repository AGENTS.md, CI config, contributing guide, test plan. Git, gh, repo-specific development tools and gates | Draft PR, implementation and test runs, commits, pushes, comments from body files | SKILL.md 51–75 |
| Read/display evidence | Current run bootstrap and exact receipt, possible sidecars, human projection or captured bundle | Copy evidence to durable ignored/external location and redact public excerpts. Shared planning operation | SKILL.md 77–110 |
| Independent review and handoff | Exact PR head, review case, author identity, tests/checks and review state | Fresh-context reviewer verdict, handoff with head and wait reason, coordinator decision | SKILL.md 112–138 |
| Wait for CI and bot review | `command -v gh-wait`, GitHub CLI review query, exact head, named checks, bot login, timeout | Bounded `gh-wait checks` or `gh-wait review` with outcome. Optional installation requires Git, Bun, sibling parley-vous and gh-wait checkouts and their install script after approval | SKILL.md 140–154 |
| Alternate event wait | `gh event listen --help`, authenticated event subscription, `gh pr checks` and reviews on attach/reconnect/event, timeout | Bounded event-driven coordination and handoff | SKILL.md 155–170 |
| Merge-gate snapshot and admission | `taskalisk gate` / `admit`, authenticated gh, PR head, base requirements, review receipts, thread and request states, CI and trust evidence | Structured report. Coordinator posts exact-head review receipt, handles reviews, then approved GitHub merge where authorized | SKILL.md 172–220 |
| Post-merge coordination | Task, merged PR, fresh plan, branch and ledger state | Proposes issue closures and dependency changes, synchronizes base state and dispatches eligible work under existing policy | SKILL.md 231–261 |

_Table 3. Execution workflow operations and external integrations._

The product's preflight has additional prerequisites visible in [preflight.rs](../../../crates/taskalisk/src/preflight.rs) and [runner modules](../../../crates/taskalisk/src/runner/). These include Git, git-locks, `df`, configured agent executable, macOS containment facilities, shell/process inspection utilities, and configured GitHub broker facilities. The latter have platform and operator requirements. Treat execution and ordinary offline planning as distinct operation profiles. Repository-specific build and test tools and human review remain requirements of the execution workflow.

## Explorer (required port)

The separate Explorer skill requires Node.js 20+, `scripts/explore.mjs`, its sibling modules and `assets/viewer.html`, accessed from the loaded skill directory. Set `SKILL_DIR` to the loaded skill's directory. Line references in Table 4 point to the [Explorer guide at the separate snapshot](https://github.com/taskalisk/taskalisk/blob/d862c3b8a23b7177248156c6bc276f88d5802d9f/skills/taskalisk-explorer/SKILL.md). Rendering writes a new local HTML file, and a browser is needed to view it. A local Node runtime and optional external integrations are current prerequisites to resolve during the required port.

| Operation | Reads, subprocesses and paths | Effects | Existing source |
| --- | --- | --- | --- |
| Inspect the renderer contract | Node runs `scripts/explore.mjs` with `--help` or `--schema`. Both read `schemas/explorer.json` relative to the script via `../schemas/explorer.json` | Emit help followed by the schema or just the schema. Return before planning or rendering. Preserve the schema with the port | scripts/explore.mjs 121–126 |
| Open native graph | Run's `dag.html` artifact path, browser | Opens existing standalone graph | SKILL.md 8 |
| Live render | Project checkout or repo and optional roots/profile, binary on PATH, authenticated live Git/gh access. Node spawns `taskalisk plan` | Validated graph and new HTML output | SKILL.md 12–21 |
| Captured plan / graph-only render | Explicit `--dag` and optional matching complete `--plan` stdout file, graph bytes, schema and hashes | Offline viewer, with captured estimates/batch only if plan present | SKILL.md 22–23 |
| Bundle replay | Explicit `--bundle` file and compatible binary on PATH, Node spawns plan replay | Replayed graph and new HTML | SKILL.md 24 |
| Failed live-plan backlog | Completed eligible full-repo failed plan and authenticated gh subprocess, open issue inventory with pagination | Diagnostic HTML without scheduling views | SKILL.md 28–32 |
| Offline failed backlog | Matching explicit `--issues` inventory JSON and failed plan stdout | Validated diagnostic page | SKILL.md 34 |
| Explore / critical path / plan | Local HTML with embedded artifacts, web browser | Local search, grouping, edge inspection, frontier, estimates and batch displays | SKILL.md 36–45 |
| Agent proposal | Explicit `--guide` JSON, matching snapshot artifact hash, evidence and proposed order | Labeled advice in local viewer, separate from compiler results | SKILL.md 46–65 |
| Completion preview | `--what-if`, neighborhood-capable binary on PATH, Node temporary directory, graph bytes. Spawns `taskalisk neighborhood` | Private scratch graph and per-task hypothetical results, removes scratch on completion | SKILL.md 66–70 |
| Delivery and verification | New destination filename, original input and returned artifact hash/SHA-256, optional default browser | Local report, no overwrite, repeat rendering for determinism | SKILL.md 72–74 |
| Maintainer template and test workflow | Node, npm, the skill's pinned dependencies, vendored viewer components, `viewer/build.cjs` and Ajv 8. Optional `TEST_TASKALISK=1` binary, `TEST_CHROME=1` Chrome and Playwright | Rebuild template or run Node tests during development | SKILL.md 76–78 |

_Table 4. Explorer's existing capabilities and their prerequisites, pending delivery in Taskalisk._

Move shared graph semantics into the binary, preserve captured evidence and the browser's view behavior, and reconcile the real port's input and subprocess inventory before declaring portability.

## Verification and maintenance

From a Taskalisk checkout, run `python3 -m unittest discover -s tests -p test_skill_inventory.py -v`. The TD01 test compares the roots harvested from the actual committed Git tree with the builder's declaration and the Shipped rows of Table 1. It also checks Explorer's required classification and removes the real execution root from an in-memory copy of the document to observe the reconciliation refusal. Update the root table and builder declaration together when adding a root. Once Explorer is delivered, change its row to Shipped and census the real port. The baseline source census and omission control do not establish artifact installation, per-operation compatibility, or runtime success. Those observations belong to the subsequent release obligations.

Agent-written inventory, dated 2026-12-20, pending human review.
