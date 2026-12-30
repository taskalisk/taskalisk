# Skill inventory

The distribution tracks three first-party skill roots. Use this inventory to check each skill’s operations, inputs and integration requirements.

## Distribution roots

The baseline is Taskalisk revision `dccc833bae40b1fd4ef65a362e34faf00e4968c6`. The entries below reconcile the committed `skills/` tree with the `SKILLS` declaration in [the release builder](../../../scripts/build_skill_release.py). The counts refer to the baseline. Status reflects the current builder inputs.

| Root | Status | Tracked entries at baseline | Resources |
| --- | --- | ---: | --- |
| `skills/taskalisk` | Shipped | 89 | Planning SKILL.md, contract.json, WRITING-TASKS.md, templates, schemas, references, license and notice |
| `skills/taskalisk-execute` | Shipped | 3 | Execution SKILL.md, contract.json, license and notice |
| `skills/taskalisk-explorer` | Shipped | 0 | Explorer guide, contract.json, embedded viewer template, rebuild sources, dependency lock, vendored components, tests, license and notice |

_Table 1. Current release roots with historical baseline counts._

The builder produces a combined ZIP using Git blobs at a committed revision, resolving tracked links to regular files, and generates a checksum manifest per root. Explorer contributes 46 tracked entries plus its generated checksum manifest. The binary embeds the same template.

## Planning

The [planning skill](../../../skills/taskalisk/SKILL.md) uses one absolute executable from `TASKALISK_BIN` or resolves `taskalisk` on PATH when the override is unset. An invalid override stops dispatch. The [planning contract](../../../skills/taskalisk/contract.json) guards offline bundle replay and template installation. Both run without a shell or interpreter. Source installation needs Cargo, Rust and an approved checkout with the workspace dependencies available. Live operations use Git and authenticated GitHub CLI (`gh`), an accessible target repository and enough permission for the required trust lookups. Offline operations use explicit captured inputs. The [output reference](../output/README.md#commands) enumerates the binary's operation-specific reads and effects. Every ordinary run also needs a writable, Git-ignored receipt location in its working directory.

| Operation | Reads, paths and prerequisites | Effects and migration boundary | Source |
| --- | --- | --- | --- |
| Discover output contracts | `taskalisk plan --help`, `taskalisk edit --help` or `taskalisk doctor --help`, embedded schemas and the ordinary receipt location | Emit `parley.command` and `parley.schema` events and finish the run before executing the operation | SKILL.md 345–355, [CLI dispatch](../../../crates/taskalisk/src/cli.rs#L851-L857) |
| Install templates | `templates.install@1`, bundled contract, approved repository and existing destination directory | Exclusively creates the eleven forms and config.yml from embedded templates after approval | [Issue templates](../../../skills/taskalisk/SKILL.md#issue-templates) |
| Live `plan`, `--explain`, root filtering, profile, resource capacity, alias destination check | Named checkout or qualified repo, default branch scope, issues, issue history, permissions, CODEOWNERS, PR links and branches via Git/gh | Validation, readiness, metrics, frontier and batch calculated by binary, graph files on success | SKILL.md 328–388, 509–606 |
| `plan --capture-bundle`, offline `--from-bundle` and `--from-record` replay | Live inputs for capture, then `plan.replay@1` with bundled contract for bundle replay or separate evaluation record replay. Matching profile and committed observations | Bundle, evaluation and graph artifacts in receipt sidecar directory. Preserve distinction between live and replay | SKILL.md 389–456, 678–705, 750–755 |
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

The [execution skill](../../../skills/taskalisk-execute/SKILL.md) ships an [isolated preflight contract](../../../skills/taskalisk-execute/contract.json). Live coordination additionally requires the planning skill and its trust and approval policy. Its task-specific toolchain, repository gates and agent host vary with the assigned repository.

| Operation | Reads and prerequisites | Effects and migration boundary | Source |
| --- | --- | --- | --- |
| `execute.preflight@1` | Executable from TASKALISK_BIN or PATH, skill-relative contract, recorded bundle and explicit task approval | Check status and digest in the [isolated preflight receipt](../output/README.md#isolated-execution-preflight). No launch or claim | [Execution archive scenario](../../../tests/execution_archive.py) |
| Dispatch and duplicate-claim check | Live plan, target open PRs and branches via gh/Git, coordinator ledger (session or approved comment), trusted task | Coordinator assigns worker, workspace and constraints. Ledger is manually maintained | SKILL.md 40–47 |
| Worker lifecycle | Full issue, dedicated branch/worktree off default branch, repository AGENTS.md, CI config, contributing guide, test plan. Git, gh, repo-specific development tools and gates | Draft PR, implementation and test runs, commits, pushes, comments from body files | SKILL.md 48–62 |
| Read/display evidence | Current run bootstrap and exact receipt, possible sidecars, human projection or captured bundle | Copy evidence to durable ignored/external location and redact public excerpts. Shared planning operation | SKILL.md 63–73 |
| Independent review and handoff | Exact PR head, review case, author identity, tests/checks and review state | Fresh-context reviewer verdict, handoff with head and wait reason, coordinator decision | SKILL.md 74–81 |
| Wait for CI and bot review | `command -v gh-wait`, GitHub CLI review query, exact head, named checks, bot login, timeout | Bounded `gh-wait checks` or `gh-wait review` with outcome. Optional installation requires Git, Bun, sibling parley-vous and gh-wait checkouts and their install script after approval | SKILL.md 82–85 |
| Alternate event wait | `gh event listen --help`, authenticated event subscription, `gh pr checks` and reviews on attach/reconnect/event, timeout | Bounded event-driven coordination and handoff | SKILL.md 86–91 |
| Merge-gate snapshot and admission | `taskalisk gate` / `admit`, authenticated gh, PR head, base requirements, review receipts, thread and request states, CI and trust evidence | Structured report. Coordinator posts exact-head review receipt, handles reviews, then approved GitHub merge where authorized | SKILL.md 92 |
| Post-merge coordination | Task, merged PR, fresh plan, branch and ledger state | Proposes issue closures and dependency changes, synchronizes base state and dispatches eligible work under existing policy | SKILL.md 103 onward |

_Table 3. Execution workflow operations and external integrations._

The live executor preflight has additional prerequisites visible in [preflight.rs](../../../crates/taskalisk/src/preflight.rs) and [runner modules](../../../crates/taskalisk/src/runner/). These include Git, git-locks, `df`, configured agent executable, macOS containment facilities, shell/process inspection utilities, and configured GitHub broker facilities. The latter have platform and operator requirements. Treat execution and ordinary offline planning as distinct operation profiles. Repository-specific build and test tools and human review remain requirements of the execution workflow.

## Explorer

The [Explorer guide](../../../skills/taskalisk-explorer/SKILL.md) uses `graph.export@1` from [its contract](../../../skills/taskalisk-explorer/contract.json) for portable export. It needs no viewer, checkout or interpreter to export. A separate renderer accepts the verified graph on request through `taskalisk explore`. Rendering requires the binary and a writable receipt location. The viewer opens offline. Node.js and npm are maintainer tools for rebuilding the template.

| Operation | Reads, subprocesses and paths | Effects | Source |
| --- | --- | --- | --- |
| Verified offline export | Absolute `TASKALISK_BIN` override or PATH lookup when unset, extracted contract, bundle, complete plan stdout and matching graph | Validate the run and create a new graph file without invoking a viewer | SKILL.md 10–38 |
| Optional external viewer | Explicit absolute `TASKALISK_VIEWER` executable, verified graph and original plan stdout | Create a new HTML page. Report a missing viewer and retain the graph without a fallback. | SKILL.md 39–57 |
| Inspect the renderer contract | `taskalisk explore --help` and the embedded [result schema](../../../skills/taskalisk/schemas/taskalisk.explore.schema.json) | Describe the command without rendering a page | `explore.rs` |
| Open native graph | Run's `dag.html` artifact path, browser | Opens existing standalone graph | SKILL.md 8 |
| Live render | Project checkout or repo and optional roots/profile, binary on PATH, authenticated live Git/gh access. The executable invokes its own `taskalisk plan` | Validated graph and new HTML output | SKILL.md 59–68 |
| Captured plan / graph-only render | Explicit `--dag` and optional matching complete `--plan` stdout file, graph bytes, schema and hashes | Offline viewer, with captured estimates/batch only if plan present | SKILL.md 69–70 |
| Bundle replay | Explicit `--bundle` file. The current executable invokes plan replay | Replayed graph and new HTML | SKILL.md 71 |
| Failed live-plan backlog | Completed eligible full-repo failed plan and authenticated gh subprocess, open issue inventory with pagination | Diagnostic HTML without scheduling views | SKILL.md 75–79 |
| Offline failed backlog | Full failed plan stdout, its capture bundle and matching open issue inventory | Diagnostic HTML for the captured home issues, including issues absent from stdout | SKILL.md 81 |
| Explore / critical path / plan | Local HTML with embedded artifacts, web browser | Local search, grouping, edge inspection, frontier, estimates and batch displays | SKILL.md 83–92 |
| Agent proposal | Explicit `--guide` JSON, matching snapshot artifact hash, evidence and proposed order | Labeled advice in local viewer, separate from compiler results | SKILL.md 93–112 |
| Completion preview | `--what-if`, graph bytes and a private temporary directory. The binary invokes its own neighborhood command | Per-task hypothetical results in the page | SKILL.md 115 |
| Delivery and verification | New destination filename, original input and returned artifact hash/SHA-256, optional default browser | Local report, no overwrite, repeat rendering for determinism | SKILL.md 119–122 |
| Maintainer template and tests | Node.js, npm, pinned dependencies, vendored components and `viewer/build.cjs`. Optional Playwright and Chrome for layout tests | Rebuild the viewer with `npm ci` and `npm run build`. Run `node --test tests/viewer.test.mjs` from the skill root | SKILL.md 123–125 |

_Table 4. Explorer operations and prerequisites._

Run `python3 tests/explorer_archive.py ABSOLUTE_TASKALISK_BINARY HEAD` from the checkout to extract `taskalisk-explorer.zip` from the combined release archive and exercise it twice under fresh Unicode paths. The test provisions a separate copy of the supplied binary as the external viewer, inspects the rendered page data and removes that copy to check the missing-viewer path. Python runs the test harness only.

The Rust CLI tests cover saved graphs, proposal checks, completion previews, backlog inventory matching and output refusals. The maintainer tests cover the bundled viewer separately.

## Verification and maintenance

From a Taskalisk checkout, run `python3 -m unittest discover -s tests -p test_skill_inventory.py -v`. The TD01 test compares the roots harvested from the actual committed Git tree with the builder's declaration and the Shipped rows of Table 1. It also checks Explorer's classification and removes the real execution root from an in-memory copy of the document to observe the reconciliation refusal. Update the root table and builder declaration together when adding a root. The baseline source census and omission control do not establish artifact installation, per-operation compatibility, or runtime success. Those observations belong to the subsequent release obligations.

For TD05, run `python3 tests/skill_candidate.py ABSOLUTE_TASKALISK_BINARY HEAD` from a clean checkout. Supply the absolute path of the executable built from that revision. The [candidate check](../../../tests/skill_candidate.py) builds one combined ZIP. It checks every required guide and contract against the checkout before selecting any skill. It rejects a copy missing each required root in turn and another containing a root with no scenario.

Each workflow runs twice under fresh Unicode paths with spaces. The test host uses Python and Git to prepare and inspect the scenarios. Only the copied binary is on the operation search path. Explorer also exercises an explicitly selected viewer. The checks remove a capability declaration from each extracted contract and verify refusal. Keep the output with the tested revision, command and exit status. These local observations cover the selected executable and checkout. Transfer checks and cross-platform release validation remain separate.

### Verify isolated consumers

Run [the TD08 consumer check](../../../tests/isolated_consumer.py) from a clean checkout on Linux, macOS or Windows. Use Python 3.13, Git and the pinned Rust toolchain on the test host. Set `CARGO_TARGET_DIR` to a dedicated absolute build directory outside the checkout. For a fresh native rehearsal, run `python3 tests/isolated_consumer.py`. Preparation fetches locked dependencies and builds a single-platform [TD07 candidate](../../../README.md#verify-a-local-release-candidate).

To check an existing candidate, run `python3 tests/isolated_consumer.py --candidate DIR --sha256 DIGEST`. Supply its directory and the independently retained SHA-256 of the top-level checksum file. Use only trusted builds. The harness copies the candidate into a temporary Unicode path with spaces outside the checkout and verifies it before running the selected host binary. On Linux or macOS, add `--install-source` to install the transferred Cargo packages and repeat all three scenarios. Follow the [source verification prerequisites](../source-packages/README.md) for the Cargo cache and concrete toolchain paths.

The host prepares inputs and checks effects. Each operation receives only the isolated executable directory on PATH. The check rejects extra entries there. Explorer also tests a separately named viewer. This tests command lookup and observable effects. It does not sandbox absolute OS paths or trace system calls.

Require exit 0 and retain the log with the candidate identity, platform, executable, archives and scenario revision. Each skill must pass twice per executable. In the planning control, compatibility succeeds before installation and stays true in the conflicting invocation. The second install must fail with status 2 and leave every installed byte unchanged. Compare skill ZIP digests across the native job logs before combining evidence from different hosts.

Inventory updated 2026-12-26, pending human review.
