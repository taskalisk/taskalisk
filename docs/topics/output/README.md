# Output contract

Reference for what the `taskalisk` binary writes. Every line on stdout and
stderr is one JSON object that conforms to the [Parley protocol](https://github.com/flyingrobots/parley)
(spec 0.2.1) and names its schema in `_schema`. The schemas are under `skills/taskalisk/schemas/`
(the repository-root `schemas/` is a link to that directory, so the installed skill carries them).
The decision behind this page is [0002](../../decisions/0002-parley-output-contract.md); the
tests are indexed in the [test plan](test-plan.md). The opt-in [standalone compatibility profile](#skill-compatibility) uses a single result receipt and its own exit table.

For the operator procedure and a worked name-reuse example, see [Validate retirement of a repository alias](retiring-repository-aliases.md). [Rehearse a repository move](repository-move-rehearsal.md) records the move procedure, its refusals and its rollback as rehearsed on GitHub.

[Task claim evidence](task-claim-evidence.md) describes the Rust authority boundary and retained receipts.

## Commands

| Command | Reads | Writes beyond its receipt |
| --- | --- | --- |
| [`compat --contract FILE`](#skill-compatibility) | one local skill contract and embedded capability inventory | nothing, including disk receipts |
| [`--skill-contract FILE graph export --from-bundle FILE --plan FILE --graph FILE --to FILE`](#guarded-skill-operations) | local contract, observation bundle, plan stdout and graph | a new file containing the verified graph |
| [`--skill-contract FILE templates install --to DIR [--repo OWNER/REPO]`](#guarded-skill-operations) | one local skill contract and embedded templates | a new `DIR/task.md` or the complete set for a repository |
| [`capabilities --json`](#capability-catalog) | embedded capability revisions, fixtures and SDL sources | nothing |
| `plan` | the home default-branch commit and published `.taskalisk/scope.toml`, GitHub issues, edit history, pull requests, permissions, CODEOWNERS and local branches, or a saved bundle or evaluation record | the plan's build artifacts when the plan is `ok` (see *Build artifacts*); a bundle and record when capture is requested |
| `edit` | the live inputs to `plan` | one child issue's `.blocked_by` |
| [`parked`](#deliberately-held-tasks) | the live inputs to `plan` | nothing |
| [`views render --roadmap OWNER/REPO#N`](#generated-view-comments) | the live inputs to `plan` | nothing |
| [`views publish --roadmap OWNER/REPO#N`](#published-view-comments) | the live inputs to `plan`, `.taskalisk/views/enrollments.json` on the default branch, enrolled issue comments, and `refs/heads/taskalisk/views-state` | each enrolled generated comment, and the publication ledger |
| [`create --repo OWNER/REPO --title TITLE --body-file FILE`](#create-a-task-issue) | a local task draft | nothing |
| [`create ... --collect-inventory [--max-pages N] [--capture-inventory FILE]`](#create-a-task-issue) | the local task draft, target repository metadata, and paginated GitHub issues (open and closed, pull requests excluded) | an optional new inventory capture file when `--capture-inventory FILE` is given |
| [`create ... --from-inventory FILE`](#create-a-task-issue) | the local task draft and one captured inventory file | nothing |
| [`create ... --approve DIGEST`](#create-a-task-issue) | the same draft and the GitHub writer's access | a new issue and its self ID |
| [`rfc --rfc FILE --repo OWNER/REPO [--filed ROW=OWNER/REPO#N]`](#draft-tasks-from-an-rfc) | one local RFC | nothing |
| [`rfc --rfc FILE --repo OWNER/REPO --issues FILE`](#report-rfc-rows-that-drifted-from-their-issues) | one local RFC and one local issues file | nothing |
| `doctor` | the home default-branch commit and published `.taskalisk/scope.toml`, then GitHub observations for the home repository or `--repo OWNER/NAME` | nothing |
| `doctor --bundle FILE` | a saved observation bundle | nothing |
| `doctor --repository-moves --repo OWNER/NAME` | GitHub repository identities, an optional graph capture, and an optional baseline | nothing |
| `compare-plans --from-bundle FILE --before PROFILE --after PROFILE` | one saved observation bundle | nothing |
| [`neighborhood --from-dag FILE --focus OWNER/REPO#N [--limit N]`](#one-hop-from-a-saved-plan) | one saved `dag.json` | nothing |
| [`explore`](#offline-explorer-page) | a live plan, a saved bundle, a `dag.json`, or a failed-plan capture | one new HTML file |
| [`compare-repo-moves --baseline FILE --candidate FILE`](repository-move-comparison.md) | two retained alias captures or evaluation records and optional execution scope | nothing |
| [`compare-repo-moves --rewrite-preflight --baseline FILE --alias-settings FILE`](repository-move-comparison.md#before-a-frontmatter-rewrite) | one retained alias capture or evaluation record and one alias settings file | nothing |
| `budget-plan --from-bundle FILE --catalog FILE [--order ISSUE,ISSUE]` | one saved observation bundle and one budget catalog | nothing |
| [`execute --preview-body OWNER/REPO#N`](#executor-preflight) | the published default-branch scope, one task and its edit history, the checkout's repository, permissions and optional operator settings | nothing |
| [`--skill-contract FILE execute --dry-run --offline --from-bundle FILE --approved-body ISSUE=SHA256`](#isolated-execution-preflight) | one local skill contract and a captured observation bundle | nothing |
| `execute --dry-run --config-dir DIR` | the published default-branch scope, a live plan, current main check runs, git-locks inventory and operator settings | nothing |
| [`gate OWNER/REPO#N [--trust LOGIN]`](#merge-gate-report) | one pull request's head, threads, review requests, comments and head checks, its base branch's required checks, and the permission of each review receipt's author | nothing |
| [`admit OWNER/REPO#N --head SHA [--require-reviewer LOGIN] [--check NAME] [--trust LOGIN]`](#merge-admission) | what `gate` reads, and the head once more | nothing |
| [`audit --repo PATH`](#lifecycle-audit) | GitHub issue history, trusted closing PRs, branch ancestry and worktree inventory | nothing |
| [`audit --capabilities [--repo PATH\|OWNER/REPO] [--max-pages N] [--max-comparisons N]`](#backlog-capability-audit) | target repository metadata, paginated GitHub issues (open and closed, pull requests excluded), and open pull requests | nothing |
| [`audit --capabilities --from-inventory FILE [--repo OWNER/REPO] [--max-comparisons N]`](#backlog-capability-audit) | one captured `taskalisk-create-inventory/1` JSON file | nothing |
| [`review-audit OWNER/REPO [--observations FILE] [--limit N] [--trust LOGIN]`](#review-audit-of-closed-pull-requests) | the closed pull requests of one repository with their reviews, threads and comments, and the permission of each disposition or receipt author; or recorded pages of them | nothing |
| [`mission pin --file FILE --approve sha256:DIGEST --store DIR --scope OWNER/REPO --trust-owner LOGIN`](../missions.md) | one local manifest, the pin store and the GitHub account (`gh api user`) | one commit on `refs/taskalisk/missions/<mission>` in the pin store |
| [`mission show --store DIR --mission ID [--digest sha256:DIGEST]`](../missions.md#amending) | the pin store | nothing |

Name the command before its flags. The legacy `--from-github`, `--add-edge`
and `--remove-edge` forms still select a command. Use a command's `--help`
to see its result and error schemas. Use `doctor --relationships` for live
relationship drift. Inventory, hand-written DAG verification, and receipt
comparisons belonged to the previous compiler. Its released schema files
remain available for readers of old receipts.

### Capability catalog

Run `taskalisk capabilities --json` to discover supported skill operation revisions offline. The working directory must allow Parley to create its receipt without making it stageable by Git. The receipt path must also pass the declared secret checks. The Parley result uses [`taskalisk.capabilities` 1.0.0](../../../crates/taskalisk/generated/capabilities/taskalisk.capabilities.schema.json). The usual bootstrap and end lines bracket the result. `taskalisk capabilities --help` emits its schema, and `--human` lists the supported pairs and their operation names.

If redaction would change the catalog or its description, Taskalisk withholds that output and exits with status 2. This also applies to the catalog description in global help. The error code is the first identifier that redaction leaves intact in this order, `catalog.redaction_required`, `output.masked`, `1.1`, `2.2`, `3.3`, `4.4`. Treat each as a refusal to emit the catalog. Run discovery offline in an environment without GitHub credentials.

The catalog lists [`execute.preflight@1`](#isolated-execution-preflight), `graph.export@1`, `plan.replay@1` and `templates.install@1`. Each entry states deprecation, remediation and the supported operation. A consumer selects a pair using exact equality of `id` and `version`. The runtime lookup returns no match for an absent ID or revision. See [guarded skill operations](#guarded-skill-operations) for each operation’s required arguments and effects.

The catalog carries `catalog_version`, `binary_version` and `binary_schema_digest`. The digest identifies the exact SDL inputs bundled into the binary. Compute the SHA-256 of `taskalisk.graphql` and `capabilities.graphql` separately, render the two lower-case hexadecimal digests as `taskalisk.graphql:DIGEST\ncapabilities.graphql:DIGEST\n` in that order, and hash those UTF-8 bytes. The pair lookup depends only on the explicitly implemented revisions.

The `two-tasks-one-edge` fixture embeds a complete synthetic observation bundle as the `bundle_json` string. Save the decoded string as `bundle.json` in a fresh writable directory and execute `taskalisk plan --offline --from-bundle bundle.json`. Expect exit 0, the frontier `example/tasks#1` and the declared edge from `example/tasks#1` to `example/tasks#2` in the emitted `dag.json`. The catalog also includes these expected observations in `expected_exit`, `expected_frontier` and `expected_edges` for an independent consumer. The fixture is part of the binary's source package under [`fixtures/capabilities/plan-replay-v1.json`](../../../crates/taskalisk/fixtures/capabilities/plan-replay-v1.json).

For developers, the [SDL](../../../crates/taskalisk/schemas/capabilities.graphql) is the source for the result schema and generated Rust types. Generate them with the version-matched Wesley 0.3.0-alpha.4 and Wesley Parley-vous 0.1.0-alpha.2 development executables. Set `WESLEY_03_BIN` to the explicitly selected Wesley executable and run the following from the repository root with `wesley-parley-vous` on PATH.

```bash
set -euo pipefail
"${WESLEY_03_BIN:?select Wesley 0.3.0-alpha.4}" schema lower --schema crates/taskalisk/schemas/capabilities.graphql --json | wesley-parley-vous json-schema --out crates/taskalisk/generated/capabilities
"${WESLEY_03_BIN:?select Wesley 0.3.0-alpha.4}" schema lower --schema crates/taskalisk/schemas/capabilities.graphql --json | wesley-parley-vous rust --out crates/taskalisk/generated/capabilities/messages.rs
python3 scripts/refine_compat_schema.py
cp crates/taskalisk/generated/capabilities/taskalisk.capabilities.schema.json skills/taskalisk/schemas/taskalisk.capabilities.schema.json
cp crates/taskalisk/generated/capabilities/parley.compat.schema.json skills/taskalisk/schemas/parley.compat.schema.json
```

_Listing 1. Regenerate the schemas and Rust types, refine the compatibility receipt and synchronize the skill’s schema copies._

Wesley Parley-vous 0.1.0-alpha.2 emits the SDL’s required `NullableJson!` fields as unconstrained JSON. The [receipt generation step](../../../scripts/refine_compat_schema.py) adds typed null alternatives only to `parley.compat`. It reuses the generated skill contract’s `CapabilityPair` item schema and the catalog’s digest pattern. Run it after Wesley generation and before copying the schemas so the binary and skill publish identical constraints.

The installed executable embeds the catalog, its fixture and its schema. Generation is a development step, and each emitted result can be validated against the published schema independently of the generator.

### Skill compatibility

Run `taskalisk compat --contract FILE` to compare the declared binary version range and exact required capability revisions against the installed inventory. The command reads one UTF-8 JSON regular file (at most 1 MiB) once and emits one [`parley.compat` 1.0.0](../../../crates/taskalisk/generated/capabilities/parley.compat.schema.json) receipt on stdout. It creates no disk receipt and uses no network. Capture stdout and the process exit status together. The profile has no ordinary Parley bootstrap or end line because Parley's started-run status 3 is reserved, while RFC-0021 uses 3 for capability-only failure. Other commands use the ordinary run protocol.

The [input schema](../../../crates/taskalisk/generated/capabilities/taskalisk.skill_contract.schema.json) describes the required fields. All object keys must be unique and declared. The contract version is 1, IDs match `^[a-z][a-z0-9.-]*$`, capability revisions are positive signed 64-bit integers, and required capability IDs are unique in a nonempty list. Skill and binary versions are stable numeric triples with no leading zeroes. The range is a comma-separated conjunction of `=`, `>=`, `>`, `<=` or `<` comparisons with stable triples. ASCII spaces around clauses and between operator and version are allowed. Invalid syntax takes precedence over comparisons.

| Process exit | Receipt status | Observation |
| --- | --- | --- |
| 0 | `compatible` | Range and all pairs pass |
| 0 | `deprecated` | Range and all pairs pass, at least one pair is deprecated |
| 2 | `incompatible` | Range fails, pairs pass |
| 3 | `incompatible` | Range passes, pairs fail |
| 4 | `incompatible` | Range and pairs fail |
| 5 | `invalid_request` | Invalid arguments or contract |
| 6 | `indeterminate` | Read or evaluation failure |

_Table 1. Compatibility decision table. Interpret the complete result with its process exit status._

`compatible` is true in both zero-exit results. `skill`, `skill_version`, `binary_version`, `required_range` and `remediation` are strings or null. Both checks are booleans or null when unknown. `missing` and `deprecated_pairs` contain arrays of `{id, version}` pairs sorted by ID then revision, or null when the checks were not performed. `contract_digest` is a lowercase SHA-256 hex string over the exact bytes read, or null when unavailable. `binary_schema_digest` uses the catalog's digest derivation. Remediation is null on `compatible` and actionable text otherwise. The receipt schema requires every field, including those whose value is null. Each pair must contain exactly `id` and `version`, with a capability identifier and a positive integer revision.

The command emits a `parley.error` diagnostic on stderr for nonzero decisions. The `deprecated` result gives the supported pair's remediation while still exiting 0. `compat --help` and `compat --schema` publish the command, its result schema, the standalone input schema and the error schema. A sink failure exits 6 and may leave output incomplete. A declared secret that would alter a result leads to an indeterminate check, with unavailable identity fields null, or missing output if an intact receipt cannot be emitted. Interpret missing, truncated or inconsistent output as indeterminate regardless of process exit.

The decision establishes only declared compatibility. Operational results have their own authority, effects and success criteria.

### Guarded skill operations

Supply `--skill-contract FILE` or `--skill-contract=FILE` exactly once on the operation itself. Taskalisk resolves the operation and reads the contract once. It checks the binary range, every requested revision and the declaration of the exact pair for this operation before it starts a run. A successful standalone `compat` check cannot substitute for this check. Compatibility grants no additional authority.

For `plan.replay@1`, run `taskalisk --skill-contract contract.json plan --offline --from-bundle bundle.json`. The ordinary parser can also infer `plan` from `--from-bundle`. An empty bundle path exits 5 before the contract check. The operation retains the usual plan results, build artifacts and exit status.

For `graph.export@1`, declare this pair explicitly. The catalog uses the same two-task fixture as replay. Capture the complete JSON Lines stdout of `taskalisk plan --offline --from-bundle bundle.json` as `plan.jsonl` with the same binary. Copy that run’s graph artifact to `dag.json` unchanged. Each input file can hold up to 64 MiB. Use a fresh destination in a writable directory.

Run `taskalisk --skill-contract contract.json graph export --from-bundle bundle.json --plan plan.jsonl --graph dag.json --to verified.json`. The binary replays the bundle offline and checks the result lines, artifact records and successful end of one unredacted run. It compares the exact graph bytes with the replay’s `taskalisk.dag` 1.0.0 projection and the captured graph’s byte count and SHA-256. It never opens a path from stdout or starts a viewer.

After exit 0, use `verified.json`. The receipt step records `source_run`, `artifact_hash`, `sha256` and `bytes` in `detail`. This verifies consistency with the supplied observations. It cannot authenticate their origin. Keep the original plan output intact, including key order and whitespace. Reformatting, extra views and repository alias previews are outside this revision.

When `create` accepts a title such as `--skill-contract=example.json` as the value of `--title`, the title stays literal. A separate contract option still triggers the capability check.

For `templates.install@1`, choose an existing writable directory and run `taskalisk --skill-contract contract.json templates install --to DIR` with that directory in place of `DIR`. This guarded operation exclusively creates `task.md` from the embedded [canonical template](../../../skills/taskalisk/templates/issue/task.md), leaving `OWNER/REPO#NEW` intact. The catalog’s `canonical-task-template` fixture encodes the destination directory, expected filename and SHA-256 in the `bundle_json` string. Use a fresh working directory for the fixture’s `.` destination. Compare the installed bytes with the fixture digest. The expected frontier and edge lists are empty because installation produces no plan.

To install the [complete set](../../../skills/taskalisk/templates/issue/) for a repository, use the same capability and append `--repo OWNER/REPO`. For example, with an existing writable `.github/ISSUE_TEMPLATE` directory and a compatible contract, run

```sh
taskalisk --skill-contract contract.json templates install --to .github/ISSUE_TEMPLATE --repo Example/Repo_1.2
```

The binary creates seven task templates, four container templates and `config.yml`. Each form uses `.id: Example/Repo_1.2#NEW`. The two name components accept ASCII letters, digits, dots, hyphens and underscores. Neither may be empty, `.` or `..`. Taskalisk checks the spelling offline and preserves case. It does not check whether the repository exists.

On refusal, read the single `parley.compat` result with the [compatibility exit table](#skill-compatibility). No operation starts and no disk receipt is created. The `missing` list includes any required pair the contract omitted, as well as unsupported declarations. An operation outside this catalog fails the capability check even when all declared pairs exist. Its `missing` list can be empty. Invalid guarded arguments exit 5. Treat absent or incomplete output as indeterminate.

On admission, read the ordinary bootstrap and `parley.end` status. In the named disk receipt, find the `receipt.step` containing `detail.operation` and `detail.compat`. The latter has the `parley.compat` 1.0.0 shape, the operation’s run ID and the digest of the exact contract bytes. This decision remains compatible if a later domain failure exits 2, for example an invalid replay bundle.

An install records one step per installed file with its byte count and digest. Taskalisk checks all selected names before writing. An existing entry, including a dangling symlink, stops installation with `templates.install_failed` and leaves the destination unchanged. Each file uses exclusive creation. A concurrent change or I/O failure during writing can leave partial output. Inspect the destination before retrying in a fresh directory.

### Isolated execution preflight

Use `execute.preflight@1` to check whether one reviewed task was eligible in a captured batch. This check grants no launch authority. It uses only the recorded planning inputs and the supplied approval digest. It skips live main checks, lease inventory, operator settings, disk and sandbox checks. It acquires no claim and starts no broker or worker.

Save the [catalog fixture](#capability-catalog) `two-tasks-one-edge` as `bundle.json` in a fresh directory. For binary 0.1.0, save this example as `contract.json`.

```json
{"contract_version":1,"skill":"taskalisk-execute","skill_version":"1.0.0","requires":{"taskalisk":"=0.1.0","capabilities":[{"id":"execute.preflight","version":1}]}}
```

Keep the operation arguments in the order shown. Use exactly one fully qualified issue and its reviewed SHA-256 in lowercase hexadecimal. Normalize CRLF and CR to LF before hashing the UTF-8 body.

```sh
taskalisk --skill-contract contract.json execute --dry-run --offline --from-bundle bundle.json --approved-body example/tasks#1=560b51b390e766bb5d7238535e272611008955b4fbe684b4e9d626c706c1ba37
```

Expect exit 0 and a bootstrap and end line on stdout. Open the receipt named in `paths.receipt`. Check the [operation admission](#guarded-skill-operations) and the `receipt.inputs` digest of the exact bundle. The invocation identity (`receipt.inputs.inv`) includes the supplied digest through `receipt.head.resolved.approved_sha256`. The `receipt.step` with `detail.preflight` identifies the `issue`, `planning_profile`, replayed `artifact_hash`, observed `body_sha256` and supplied `approved_sha256`. The fixture gives `eligible: true`, `reason: null` and `authorizes_launch: false`.

Change the task prose in the bundle and keep the original digest. The command exits 2 with `preflight.ineligible`, `eligible: false` and `reason: "needs-reapproval"`. A matching digest cannot override a status or a prerequisite. Tasks outside the batch use the [executor exclusions](#executor-preflight). A missing or invalid observation, an unsuccessful plan, an unmodeled home issue, an absent or untrusted open task, or a decision requiring redaction also fails the check. Treat an incomplete receipt as indeterminate.

### Executor preflight

From the local checkout, run `taskalisk execute --dry-run --repo . --config-dir DIR`. The `--repo .` option selects the current checkout. Replace `DIR` with the path to the operator directory outside the checkout that contains `settings.toml`.

The dry run reports which tasks from the live plan pass its planning checks and which agent is configured. It starts no workers. The command checks the GitHub main tip, its check runs and its combined commit status, reads the lease inventory, and writes a receipt.

`git locks list --no-init` uses the store selected for acquisition by the
checkout's lock configuration and the operator's environment. Preflight
treats the explicit `store-missing` response as an empty inventory. A
git-locks version without `--no-init`, an invalid store, or an unreadable
inventory prevents candidate selection.

Put `settings.toml` in the operator directory. It must contain at least one `[[agent]]` table with a unique `name` and an `argv` array whose first item is the agent executable. An optional top-level `trust` array lists additional trusted GitHub identities; each `--trust LOGIN` on the command line adds one more for that run. The planner admits an issue or pull request by such an identity as it admits one by a collaborator. The file must also configure the production sandbox: a `[seatbelt]` table and a `[github_broker]` table for the GitHub App that issues the agent's scoped credentials. Without both, or on a platform with no production sandbox (anything other than macOS today), the command refuses with `preflight.sandbox` and reports no candidates. The error detail's `reason` is `sandbox-not-configured`, `broker-not-configured` or `platform-unsupported`. Settings inside the checkout never supply these tables. The dry run reports the first configured agent. The runtime probe can confirm availability only when the agent runner starts inside its sandbox.

Run `taskalisk execute --preview-body OWNER/REPO#N` from the checkout to review one open task. Use `--repo DIR` for another checkout. The preview checks the repository scope, author, editors and task frontmatter. Supply the same `--config-dir DIR` and `--trust LOGIN` options as preflight if you rely on additional trusted identities. Preview runs separately from `--dry-run`, grants no approval, writes nothing to GitHub and starts no worker.

Save the `taskalisk.body_preview` line from stdout if you need to reproduce the digest offline. The receipt omits it. The `issue` and `body` fields identify the task and the exact text to review. Taskalisk converts CRLF and lone CR to LF and preserves all other whitespace. To reproduce `body_sha256`, decode the JSON `body` string and hash its UTF-8 bytes with SHA-256, without adding a final newline. With `--human`, each body line is a quoted JSON string with control characters escaped. The copyable flag follows the body.

Only after reviewing the body, pass the `approved_body` value to `execute --dry-run --config-dir DIR` as `--approved-body OWNER/REPO#N=SHA256`. Supplying that digest grants approval for that body. All other preflight checks still apply. A mismatch excludes the task as `needs-reapproval`. Review the new preview before approving again. `--approve OWNER/REPO#N` alone only changes the exclusion reason from `approval-required` to `approval-digest-required`. Use `--ack-unmodeled OWNER/REPO#N` for an open home issue deliberately kept outside the graph.

The `taskalisk.preflight` result carries the normal plan's artifact hash, its planning profile, the observed main commit, the candidate tasks, and the reason for each exclusion. A trusted draft with a live task lease is in flight. A trusted draft whose lease has expired or is absent is stalled. `rejected_pull_requests` lists every linked pull request the planner did not admit: one whose head is not a branch of the home repository, such as a fork, and one whose author is not trusted. A rejected pull request never makes its issue in flight or stalled. `ignored_repository_settings` is true when the checkout contains `.taskalisk/settings.toml`; that file is never read. With `--human`, each rejected pull request prints as `Rejected pull request OWNER/REPO#N`, and an ignored settings file prints as `Ignored repository settings in .taskalisk/settings.toml`. The dry run performs no GitHub writes and launches no agents. Its `sandbox` field is `configured`: the operator settings name the sandbox and its broker. The dry run creates no task checkout, so the runner verifies the sandbox against each task's own checkout at launch.

The result also reports local work in the home checkout that exists nowhere else (flyingrobots/taskalisk#259). `unpushed_branches` lists each local branch with commits that no remote-tracking branch reaches, with `commits`, the number of such commits; a branch with no upstream is judged the same way, and in a shallow clone only the local commits count. `stale_worktrees` lists each registered worktree, in path order, whose directory is missing (`directory-missing`) or whose checked-out branch no longer exists (`branch-missing`), with its `path` (the home directory written as `~`), its `branch` (`null` when detached) and its `reasons`. The report only reads: it deletes, prunes and pushes nothing, and cleaning up is the operator's decision. With `--human`, they print as `Unpushed branch NAME: N commits on no remote` and `Stale worktree PATH (branch NAME): REASONS`.

An optional `[disk]` table in `settings.toml` sets the host's disk floor for dispatch (flyingrobots/taskalisk#258): `min_free_mib`, the free space every measured volume must keep, in MiB, and `build_output`, where builds write. `build_output` is a path relative to each worktree (the default is `target`, made only of plain directory names) or one absolute directory that every worktree shares. With a floor, the command measures free space with `df -P -k` on the volume of the home checkout and on the volume of its build output, at the nearest existing ancestor when the directory does not exist yet, and refuses with `preflight.disk` when either is below the floor. The refusal's detail has `reason` `below-floor`, `required_bytes` and `volumes`, each with its `role` (`worktree` or `build-output`), `path`, `free_bytes` and `below_floor`. A reading that cannot be taken refuses with `reason` `unmeasurable` and the `role` and `path` it failed on; it never counts as enough. Otherwise the result's `disk` holds the same `required_bytes` and `volumes`; without a floor it is `null` and nothing is measured. Whatever the floor, `build_outputs` lists the build-output size of each registered worktree whose directory exists, in path order, with its `worktree`, `path` and `bytes` (regular files only, a hard-linked file counted once, symbolic links not followed, 0 when the directory does not exist). With a shared absolute build output there is one row, whose `worktree` is `null`. The command deletes nothing: reclaiming space is the operator's decision. With `--human`, they print as `Free disk for ROLE PATH: N bytes (floor M)` and `Build output PATH: N bytes`.

Main is green only when every one of these holds for the commit at the tip of `main`. The check runs for that commit are listed completely, there is at least one, and every one completed with conclusion `success`; a skipped, neutral, cancelled, failed or unfinished run fails the check. The combined commit status has no statuses, or every status is `success`. Every check that a ruleset or classic branch protection requires on `main` has a successful run or status, from the same GitHub App when the requirement names one. The tip of `main` is unchanged when read again at the end. Any refusal below exits non-zero and reports no candidates.

| Error code | When |
| --- | --- |
| `preflight.plan` | The checkout or its GitHub repository cannot be resolved, a GitHub read failed, or the live plan is not `ok` or has frontmatter violations. The detail carries the plan's `artifact_hash` and `error_codes` when a plan was rendered. |
| `preflight.preview_incomplete` | The checkout, repository, task body, permissions or complete edit history could not be verified. No preview or approval value is emitted. |
| `preflight.preview_refused` | The reference is outside scope or does not identify a trusted open task with valid frontmatter at that address. |
| `preflight.preview_redacted` | A declared secret would prevent the preview from showing the exact text and digest. |
| `preflight.unmodeled` | An open home issue has no frontmatter and was not acknowledged with `--ack-unmodeled`. The detail lists the `issues`. |
| `preflight.main` | Main is not green as described above, or its checks cannot be read. |
| `preflight.settings` | The operator `settings.toml` is missing or unreadable, is not a regular file, has more than one hard link, resolves inside the checkout (directly or through a symbolic link), is larger than the size limit, or is invalid. This includes unknown keys, no `[[agent]]`, duplicate agent names, a bad `trust` entry, relative sandbox or broker paths, and a `[disk]` table with no positive `min_free_mib` or a `build_output` that is empty or climbs out of the worktree. |
| `preflight.leases` | `git locks list --no-init` failed or printed an unreadable inventory, other than the `store-missing` notice. |
| `preflight.sandbox` | The settings lack `[seatbelt]` or `[github_broker]`, or the platform has no production sandbox. The detail's `reason` says which. |
| `preflight.local` | The home checkout's local branches or worktrees cannot be read, or a listed worktree holds another repository's or another worktree's `.git`, or a build-output directory cannot be read. |
| `preflight.disk` | The operator set a `[disk]` floor and the home checkout's or its build output's volume has less free space (`reason` `below-floor`), or its free space cannot be measured (`reason` `unmeasurable`). The detail names the measured and required values. |

_Table 1. The executor preflight's refusals. Each one exits non-zero before any candidate is reported._

### Merge gate report

`taskalisk gate OWNER/REPO#N` reports the merge-gate inputs of one pull request, each observed at the same head SHA. It reads and reports; it never merges, and its result is evidence for the operator, never authorization: `authorizes_merge` is always `false`. It reads GitHub only, and makes no GitHub write.

One GraphQL query reads the pull request's head, author, base branch, state, draft flag, whether the head is in another repository, mergeability, open review requests and review threads. Further queries read its comments, page by page, and the checks and statuses of the head commit, by its SHA: the pull request's own commit list stops at 250 commits, so it is never used to find the head. The command then reads the checks the base branch requires (its active rulesets and classic branch protection, as `execute --dry-run` reads them for `main`; when GraphQL shows no classic rule, which it also does to a token that cannot administer the repository, the REST branch read says whether classic protection is enabled and which checks it requires, and a branch whose protection neither can read fails the run) and the permission of each review receipt's author, and reads the head again last. Threads and head checks are read in one page of 100, and comments up to 1,000 in pages of 100. Run the command once, right before a merge; it is a snapshot, never something to poll. Every error below exits 2 and reports no result:

| Error code | When |
| --- | --- |
| `gate.head_moved` | The head moved during the read, so the inputs belong to no single head. Retryable. |
| `gh.list_limit_reached` | A list is longer than the gate reads (100 threads, 100 head checks, 1,000 comments); it is never reported short (threat model C15). |
| `gh.response_invalid` | GitHub answered in a shape the read does not expect, the checks read belong to another commit than the head, or the base branch's name cannot be put in a request path unescaped. |
| `gh.command_failed` | `gh` failed, including a review receipt author's permission that cannot be read; it is never read as untrusted. |

_Table 2. The merge gate report's errors._

The `taskalisk.merge_gate` result carries:

| Field | Meaning |
| --- | --- |
| `pull_request`, `pull_request_author`, `head`, `base` | The pull request, its author (a bot as `name[bot]`; null for a deleted account), the head SHA every field was observed at, and its base branch. |
| `state`, `draft`, `cross_repository` | `open`, `closed` or `merged`; the draft flag; whether the head is in another repository, such as a fork. |
| `ci_trusted` | `false` when `cross_repository` is true: CI of such a head runs that repository's workflow files, so its `ci` does not count toward the gate (threat model C13, owed by flyingrobots/taskalisk#14). |
| `review` | `status` is `current` when a trusted review receipt names this head, `stale` when the latest trusted receipt names another head, `missing` when there is none, and `unsettled` when a trusted author posted a hidden, malformed or edited receipt after the one that would be reported (see *Review receipts*). Only `status: current` with `decision: READY` meets the Baker Street condition of the merge gate: a stale review's decision is for another head. `decision`, `receipt_head` and `reviewer` describe the receipt reported (the latest for this head, else the latest), and are null exactly when the review is missing or unsettled. `self_receipt` is true when the receipt's author is the pull request's author. `untrusted_receipts`, `malformed_receipts`, `hidden_receipts` and `edited_receipts` count the receipts ignored (see *Review receipts*). |
| `unresolved_threads`, `open_review_requests` | The review threads not resolved, and the review requests still open. |
| `mergeable` | `mergeable`, `conflicting` or `unknown`, as GitHub computes it. |
| `ci` | Computed from the latest run of each check. `not_started` when none of the gating checks has reported for the head; `failed` when a gating check failed; `pending` when a gating check is not complete, waits for action (`ACTION_REQUIRED`), or a required check has not reported while another has; else `passed`. The gating checks are the required ones. When the base branch requires none, they are the check runs: a commit status alone never makes `ci` pass, and with no check run reported for the head `ci` is `not_started` (fail closed). GitHub starts no `pull_request` run on a conflicting pull request, so such a pull request reports `not_started`, even when another service posted a commit status for the head, unless the base branch requires that status. Act on `mergeable: conflicting` in any case: merge the base branch into the pull request first. |
| `checks` | The latest run of each check run and status context of the head, in the order GitHub first listed each: `name`, `kind` (`check_run` or `status`), `required`, and `state` (`passed`, `pending` or `failed`; a neutral or skipped run passes, as GitHub counts a required check). GitHub lists every run of a check for a commit, a rerun included; only the latest counts. A run is later when it started later (a status: was created later), and a run that has not started yet, such as a queued rerun, is the latest. Runs that started at the same time are all the latest, and the check reports the worst of their states. A completed run with no start time cannot be ordered: it is never chosen over another run, but its state still counts, so it can only make the check worse. |
| `required_missing` | The required checks with no report for the head, sorted. |

_Table 3. The fields of a merge gate report._

With `--human` the line prints as one sentence that starts `Merge gate of OWNER/REPO#N at HEAD (evidence, not authorization)`.

#### Review receipts

The review decision is read only from a review receipt, never from prose or from GitHub's review state. The coordinator or a maintainer posts the review receipt for one head, quoting the fresh-context reviewer's decision word for word, never its own judgment. The receipt is a pull request comment that holds a [`taskalisk.review_receipt` 1.0.0](../../../skills/taskalisk/schemas/taskalisk.review_receipt.schema.json) or [1.1.0](../../../skills/taskalisk/schemas/taskalisk.review_receipt.v1.1.0.schema.json) object, laid out exactly so:

1. The comment's first line is `<!-- taskalisk.review_receipt -->`. Nothing may come before it, not even a blank line.
2. The second line is ```` ```json ````.
3. The lines that follow, up to the first line that is ```` ``` ````, are one JSON object. That fence line must exist.
4. Anything after it is prose and is not read.

Lines end in LF or CRLF, and trailing blanks on a line are ignored. Any other layout of a comment that holds the marker is malformed.

````markdown
<!-- taskalisk.review_receipt -->
```json
{"_schema": {"id": "taskalisk.review_receipt", "version": "1.0.0"}, "pull_request": "flyingrobots/taskalisk#404", "head": "0123456789abcdef0123456789abcdef01234567", "decision": "READY"}
```

Baker Street reviewed this head.
````

_Listing 1. A review receipt comment._

A 1.0.0 object has exactly these four members, each once: a key repeated at any depth makes the receipt malformed, because JSON readers disagree on which copy counts. `_schema` is exactly `{"id": "taskalisk.review_receipt", "version": "1.0.0"}`. A 1.1.0 object has the same members with `"version": "1.1.0"`, and two more (flyingrobots/taskalisk#313). `scope` is `full` when the review covered the complete candidate at the head, or `delta` when it covered only the change since an earlier review. `open_findings` is a whole number: the findings that are not yet adjudicated, either fixed with a test or answered and accepted. `taskalisk gate` reads either version as a decision, but only a 1.1.0 receipt with scope `full` and `open_findings: 0` can admit a candidate (see *Merge admission*). `pull_request` names the pull request read, compared without regard to case. `head` is the full lowercase head SHA the review covers, and `decision` is one of `READY`, `CHANGES_REQUIRED`, `INVESTIGATION_REQUIRED`, `BLOCKED` or `REFERRAL`. A comment holds the marker when it has an HTML comment anywhere whose text is `taskalisk.review_receipt`, in any case or spacing; a comment without one is not a receipt. A comment that holds the marker other than on its first line, after a blank line, a space, a byte order mark or a heading, or without the spaces, is malformed, never ignored as prose: it may hold a decision the command cannot read. Of the comments that hold the marker, whoever wrote them:

- a hidden (minimized) comment is counted in `hidden_receipts` and ignored;
- one that holds anything else, names another pull request, or holds another decision is counted in `malformed_receipts` and ignored;
- one edited after it was posted is counted in `edited_receipts` and ignored. Threat model C1 trusts a body only when every editor is trusted, and GitHub lets an account with write access, an app included, edit another person's comment. The command does not judge the editors: no edited receipt is a decision. To change a decision, the coordinator or a maintainer posts a new receipt.

Such an ignored comment may still hold a newer decision. When a trusted author (by the rule below) posted a hidden, malformed or edited marker comment after the receipt that would be reported, the review is `unsettled` and names no decision: an older `READY` is never reported over a later `BLOCKED` that the command cannot read. The same comment from an untrusted author, or one posted before the receipt reported, changes nothing. To settle it, the coordinator or a maintainer posts a fresh receipt for the head, quoting a fresh-context review of it; a fresh receipt posted after the ignored comment settles the review again.

Anyone can comment on a pull request (threat model T03), so a receipt counts only when its author has `write`, `maintain` or `admin` permission on the repository, or is named with `--trust LOGIN`; a named login is never looked up. A bot counts only when named as `--trust NAME[bot]` or `--trust app/NAME`, which name the same bot and never a person called `NAME`; a deleted account never counts. Any other receipt is counted in `untrusted_receipts` and ignored. A permission that cannot be read fails the run; it is never read as untrusted. A receipt from the pull request's own author counts, and `self_receipt` says so: binding a gate to a reviewer other than the author is threat model C12, which flyingrobots/taskalisk#14 owes, so before a merge check that the receipt quotes a fresh-context reviewer, word for word, and is not the author's own judgment. `taskalisk gate --help` prints both schemas.

On macOS, an agent in a progress-enabled runner session uses `taskalisk progress COMMIT` to report the full current head SHA of its approved draft. The broker chooses the draft from the grant and checks its current state. A confirmed comment produces a receipt step and exits 0. A definitive refusal or an unconfirmed write exits 2 with a distinct error code. Check the draft before repeating an unconfirmed write.

### Merge admission

`taskalisk admit OWNER/REPO#N --head SHA` decides merge admission for one pull request at one candidate head (flyingrobots/taskalisk#313). A trusted required check runs it for the head commit it reports on. The check fails unless the review evidence covers the complete candidate. Passing CI, no open review request and a merge-ready pull request are not enough on their own. Pull request #161 was undrafted fourteen seconds before its merge, before the full-candidate review had arrived, and admission refuses that case. The command reads what `taskalisk gate` reads, with the same trust rules, read limits and errors (Table 2). It then reads the head once more. It writes nothing to GitHub and never merges. It exits 0 when it admits the candidate and 1 when it refuses, with one `taskalisk.merge_admission` 1.0.0 result line either way. Any read that fails exits 2 with no result. A required check that cannot get its evidence therefore fails closed.

| Flag | Meaning |
| --- | --- |
| `--head SHA` | Required. The candidate: the full lowercase SHA of the commit the check is published on. Evidence read for any other head is refused. |
| `--require-reviewer LOGIN` | Repeatable. The required-review roster. Each named reviewer must have their own receipt for the head: trusted by the rules in *Review receipts*, the latest of theirs, `READY`, scope `full`, with `open_findings: 0`. Another account's receipt never stands in for one. |
| `--check NAME` | Repeatable. A check that does not count toward `ci`: the admission check's own name. Its run is still in progress while it reads, and the base branch may require it, so without this it would refuse itself as pending. |
| `--trust LOGIN` | As for `gate`: a receipt author trusted without a permission read. |
| `--axio-shadow-dir DIR` | Opt in to writing the observed merge input and a comparison audit under `DIR`. |
| `--axio-bin PATH` | Select the evaluator for shadow mode. Defaults to `axio` on `PATH`. |
| `--axio-timeout-ms MS` | Set a positive evaluation timeout in shadow mode. Defaults to 5000 ms. |

_Table 4. The flags of `taskalisk admit`._

The optional Axio comparison uses the subject ID `taskalisk:OWNER/REPO#N@HEAD:INTEGRATION:BASE:TARGET`. The three commits identify the head, integration candidate and base. The target is the branch name. A receipt from another branch or base commit, including an older receipt that omits both fields, produces `subject_mismatch`. Incomplete coordinates cannot establish agreement or disagreement. The audit always records `authorizes_merge: false`. An unavailable evaluator or a different shadow result leaves admission and its exit status unchanged.

The candidate is admitted only when `refusals` is empty, and then `admitted` is true. The refusals, in the order they are reported:

| Refusal | When |
| --- | --- |
| `head_mismatch` | The pull request's head is not `--head`: the check runs for a commit that is no longer the candidate. |
| `head_moved` | The head read again after every other read (`head_now`) is not the head the evidence was read at. |
| `not_open`, `draft` | The pull request is closed or merged, or is a draft. |
| `review_not_current` | The latest trusted receipt is not for the head, or the review is `missing` or `unsettled`. |
| `review_not_ready` | That receipt's decision is not `READY`. |
| `review_scope_undeclared` | That receipt is a 1.0.0 receipt and declares no scope. |
| `review_delta_only` | That receipt's scope is `delta`: it covers only the change since an earlier review, never the complete candidate. A delta `READY` posted after a full `READY` for the same head is the latest decision, so it refuses too. |
| `review_findings_open` | That receipt reports findings that are not yet adjudicated. |
| `required_review_pending` | A roster member's own review does not admit the head. The member's `roster` entry says why. |
| `ci_untrusted` | The head is in another repository (threat model C13). |
| `ci_not_passed` | `ci`, computed as `gate` computes it without the checks named with `--check`, is not `passed`. |
| `unresolved_threads`, `open_review_requests` | A review thread is unresolved, or a review request is open. |
| `conflicting` | GitHub reports the pull request as conflicting. `unknown` mergeability does not refuse, because GitHub itself refuses a conflicting merge. |

_Table 5. The refusals of a merge admission._

The result also carries:

- `pull_request`, `expected_head`, `head` and `head_now`;
- `state`, `draft` and `ci_trusted`;
- `review`, which holds the gate's review with the receipt's `scope` and `open_findings`;
- `roster`, one entry per `--require-reviewer`, with `satisfied`;
- `unresolved_threads`, `open_review_requests`, `mergeable`, `ci` and `required_missing`;
- `ignored_checks`, the names given with `--check`, sorted.

When evidence is unavailable, the result says how. A receipt that has not arrived is `missing`. A receipt for an earlier head is `stale`. A later receipt that cannot be read leaves the review `unsettled`. Each of these refuses. With `--human` the line prints as one sentence that starts `Merge admission of OWNER/REPO#N at SHA: admitted` or `: refused (CODES)`.

Admission is evidence bound to one head. It is not a merge. GitHub enforces it only when the base branch requires the check and the workflow that runs it is trusted. The workflow must come from the base branch and never from the pull request's head, for example a `pull_request_target` workflow that does not check out the head. It must also pass the pull request's head SHA as `--head` and publish its status on that SHA. A push makes a new head, which has no admission until the check runs again. Re-run the check whenever a receipt, review request or thread changes, because its last result for the head is what GitHub reads. Enable the check in a staging repository before any rollout. This repository does not require it yet.

### Lifecycle audit

Run `taskalisk audit --repo .` from a checkout that has the default branch's current commit. The command reads each open and merged pull request, includes foreign closing PRs linked from issues, and checks trust in the PR's own repository. It compares local branch tips with the default branch commit observed on GitHub. The first worktree is protected. Detached, dirty, missing, locked and unverified worktrees need attention.

Each `taskalisk.lifecycle_finding` identifies its rule, subject and evidence. L1 reports unrepresented current work. L1h reports merged PRs with missing associations. L2 reports committed task work lacking an open PR. L3 checks code-delivery merges, closing relationships, closure attribution and the need for a durable record for other task types. L4 describes leftover worktrees and branches. Only L2 carries a dispatch hold. Exit 1 means one or more findings need attention. Exit 2 means the audit could not validate a required observation or document. Valid findings can accompany an error for a different issue.

To apply L2 during dispatch, select `taskalisk plan --repo . --profile taskalisk/lifecycle-audit/1 --capture-bundle`. It keeps a dependency-ready task on the frontier when its local task branch has commits beyond the observed default branch. With no admitted open PR, the task stays out of the batch. An unavailable PR inventory on such a branch produces an unavailable L2 finding and the same hold. The receipt records the compared tips and counts. `plan --from-record ... --offline` reproduces the frontier and batch from those captured inputs.

### Backlog capability audit

Run `taskalisk audit --capabilities --repo .` (or `--repo OWNER/REPO`) to audit required prerequisite capabilities across an existing repository backlog without modifying `issue-dag/2` frontmatter or scheduling (`taskalisk/taskalisk#667`). For offline replay without `gh`, Git, or a model call, supply a `taskalisk-create-inventory/1` capture with `--from-inventory FILE`:

```sh
taskalisk audit --capabilities \
  --from-inventory tests/fixtures/capability_audit/sample-backlog-inventory.json \
  --human
```

Observed output (`<receipt-path>` varies per working directory):

```text
CA-CAP-SATISFIED/1  example/tasks#4 [apparent-frontier]  [satisfied]  Requires Ed25519 signature verifier v1. provider=example/tasks#1
  condition: scope=example/tasks target=client version=v1 availability=available
  consumer_location: issue:example/tasks#4 [Prerequisites]:20 Requires Ed25519 signature verifier v1.
  provider_location: issue:example/tasks#1 [Title]:1 Supply Ed25519 signature verifier v1
  reason: Completed provider example/tasks#1 supplies the required capability with matching target and version.
CA-CAP-MISSING-EDGE/1  example/tasks#4 [apparent-frontier]  [missing_edge]  Requires detached attestation manifest builder. provider=example/tasks#2
  condition: scope=example/tasks target=client version=any availability=planned_open
  consumer_location: issue:example/tasks#4 [Prerequisites]:21 Requires detached attestation manifest builder.
  provider_location: issue:example/tasks#2 [Title]:1 Supply detached attestation manifest builder
  proposed_edge: example/tasks#4.blocked_by += example/tasks#2
  reason: Existing open issue example/tasks#2 supplies the required capability with compatible target and version, and is not reachable from example/tasks#4 in recorded .blocked_by edges.
CA-CAP-NO-PROVIDER/1  example/tasks#4 [apparent-frontier]  [no_known_provider]  Requires hardware enclave unsealing for production client release. provider=none
  condition: scope=example/tasks target=client version=any availability=unavailable
  consumer_location: issue:example/tasks#4 [Prerequisites]:22 Requires hardware enclave unsealing for production client release.
  provider_location: issue:example/tasks#3 [Title]:1 Prove hardware enclave unsealing in staging demo
  reason: No admissible provider satisfies 'Requires hardware enclave unsealing for production client release.': example/tasks#3 covers only a demo/prototype target, while example/tasks#4 requires client/production delivery.
Capability audit for example/tasks (taskalisk/capability-audit/1): complete (4/2000 issue(s), 9/50000 comparison(s))
Edges: 1 observed (unchanged), 1 proposed
Findings: 3 total (1 satisfied, 1 missing_edge, 1 no_known_provider, 0 conflicting_evidence, 0 insufficient_information)
end: status 1; receipt at <receipt-path>
```

Under rule set `taskalisk/capability-audit/1`, Taskalisk indexes explicit requirement clauses (`Prerequisites`, ordering/dependency clauses, and declared `.blocked_by` edges) across open tasks, including apparent frontier nodes and tasks linked to active pull requests (`consumer_active_prs`). Each requirement is compared against pinned baseline contract observations and existing backlog issues using `scope`, `target` (separating runtime profiles such as `linux` versus `macos` or `browser` versus `native`, and separating `demo` prototypes from `client` or `production` delivery), `version`, and `availability`:

| Rule ID | Disposition | Meaning |
| --- | --- | --- |
| `CA-CAP-SATISFIED/1` | `satisfied` | A verified baseline capability or a compatible completed or already-reachable provider satisfies the requirement. |
| `CA-CAP-MISSING-EDGE/1` | `missing_edge` | An existing open compatible provider supplies the capability without a recorded `.blocked_by` path (`proposed_edge` names `DEPENDENT.blocked_by += BLOCKER`). |
| `CA-CAP-NO-PROVIDER/1` | `no_known_provider` | Observation coverage is complete and explicit requirement evidence exists, yet no baseline capability or admissible backlog issue provides it (including missing tickets, wrong runtime profiles, `demo`-only proofs for `client` requirements, and `not_planned` or unavailable closed issues). `candidate_provider` is always `null`, never a fabricated issue ID; near-miss issues appear in `rejected_candidates`. |
| `CA-CAP-CONFLICT/1` | `conflicting_evidence` | Requirement evidence contradicts recorded reverse `.blocked_by` reachability (`observed_reachability: "reverse"`) or forms a mutual prerequisite cycle; `proposed_edge` is `null`. |
| `CA-CAP-INSUFFICIENT/1` | `insufficient_information` | Incomplete inventory scan, comparison budget exhaustion, unverified close reason, or an unarchived upstream observation gap prevents proving or refuting satisfaction; always includes an actionable `verification_question`. |

Shared file paths, shared domain vocabulary, common authors, and low graph edge density never create an edge on their own, and silence in `Prerequisites: None` never proves a capability missing or present. Each run bounds work to 2,000 issues and `--max-comparisons N` pairwise comparisons (default 50,000, maximum 500,000; live pagination bounded by `--max-pages N`, default 50, maximum 1,000). Permuting issue or page arrival order reproduces the exact same canonically sorted [`taskalisk.capability_finding` 1.0.0](../../../skills/taskalisk/schemas/taskalisk.capability_finding.schema.json) lines followed by one [`taskalisk.capability_audit` 1.0.0](../../../skills/taskalisk/schemas/taskalisk.capability_audit.schema.json) summary record, keeping `observed_edges` separate from `proposed_edges` and `forge_writes` at `0`. Exit `0` means coverage is complete and every finding is `satisfied`; exit `1` means one or more findings or incomplete coverage reasons need attention; exit `2` reports an unreadable, invalid, or repository-mismatched input on stderr.

## Review audit of closed pull requests

`taskalisk review-audit OWNER/REPO` reports the review findings of a repository's closed pull requests and the evidence that adjudicated each one (flyingrobots/taskalisk#316). It reads the closed and merged pull requests oldest first, 25 to a page, up to `--limit N` pull requests (default 200, at most 10000). With `--observations FILE` it replays recorded pages instead and reads nothing from GitHub. The command writes nothing to GitHub in either mode, and it never decides what a closure means for completion; #263 owns that decision.

A finding is a review that asks for changes, an ordinary `COMMENTED` review with a body, a dismissed review, or a review thread. Approvals and pending reviews are not findings. Each finding is one `taskalisk.review_finding` 1.0.0 line with these fields:

- `finding`: the GitHub node ID of the review or thread.
- `reviewed_sha`: the commit the review covered, or the commit the thread's first comment was written against.
- `timing`: `pre_merge` when the finding was posted at or before the merge, `post_merge` when it was posted after the merge (the case of PR #161), `unmerged` when the pull request was closed without a merge, or `unknown` when no time was read.
- `resolution`: `standing` or `dismissed` for a review, and `resolved` or `unresolved` for a thread, as it is now.
- `blocking`: true for a pre-merge change request still standing, or a pre-merge thread still unresolved.
- `adjudication` and `disposition` (see below).

Each pull request first gets one `taskalisk.review_audit_pull_request` 1.0.0 line. It records the merge and close times, the last head, and the lists that were longer than one page (`incomplete`). It also carries the latest trusted `taskalisk.review_receipt` with its `open_findings`. One `taskalisk.review_audit` 1.0.0 line ends the run with the totals.

A finding is adjudicated only by a declared disposition. Resolving a thread is not one. The disposition is a pull request comment or a thread reply in the review receipt's layout. Its first line is exactly `<!-- taskalisk.finding_disposition -->`, and a fenced `json` block holding a [`taskalisk.finding_disposition` 1.0.0](../../../skills/taskalisk/schemas/taskalisk.finding_disposition.schema.json) object follows:

```json
{"_schema": {"id": "taskalisk.finding_disposition", "version": "1.0.0"}, "pull_request": "OWNER/REPO#N", "finding": "PRRT_...", "disposition": "fixed", "evidence": "<40-character commit SHA>"}
```

`disposition` is `fixed`, with the fixing commit's full SHA as `evidence`, or `superseded` or `exception`, with a reference to the superseding work or the decision. The audit applies the receipt's trust rules to a disposition. It counts only when its author has write permission or is named with `--trust`, and only when it was never edited or hidden. A well-formed disposition by anyone else is counted in `untrusted_dispositions` and adjudicates nothing.

When evidence is unavailable, the result says so. A finding with no disposition is `unadjudicated` only when every comment that could hold one was read. Otherwise its adjudication is `unknown`, and `unknown_because` names the reason:

- `comments_incomplete`, `threads_incomplete` or `thread_comments_incomplete`: GitHub said that list goes on past the page read.
- `unreadable_disposition`: a trusted author posted a disposition marker that cannot be read, because it is malformed, edited or hidden.

A list of pull requests cut by `--limit`, or a recording that ends before its last page, sets `pull_requests_complete` to false. `complete` is true only when every list was read to its end.

The recorded observations are `{"pages": [...], "collaborators": {"LOGIN": "PERMISSION"}}`. Each page is the GraphQL response of the audit query, as `gh api graphql` prints it, and `collaborators` stands in for the permission reads. A replay is reproducible evidence for an incident census, and the receipt records the file's digest.

### Batch lock arguments

Batch schema 1.1.0 adds `members[].lock_args`. Consume the batch only after Taskalisk exits successfully and its plan reports `ok: true`. Pass the array as individual
arguments to `git locks with` after the caller's job and holder options and
before the `--` that introduces the command. In 1.1.0, a missing field means
the member has no resource claims. A `null` value means the member has a claim
that this projection cannot represent. Resolve that claim before attempting
admission. A batch with no resource claims uses schema 1.0.0. Historical
1.0.0 batches can contain resource claims and carry no lock arguments.

Use arguments from a trusted Taskalisk run. If a batch comes from an external source, recompute the arguments from the approved task even when its schema validates.

Repeated claims on one meter produce one `--sem` pair with their total slot
count. The argument is `NAME` for one slot or `NAME*COUNT` up through
`4294967295` slots. A semaphore name starts with an ASCII letter or digit
and then uses letters, digits, periods, underscores, or hyphens. Taskalisk
reserves the `taskalisk-hex-` prefix in its lock stores. A meter name outside
the semaphore grammar, or starting with the reserved prefix, maps to that
prefix followed by the lowercase hexadecimal encoding of its bytes. Set
up each semaphore independently. Every caller that contends for the same resource must use the same store and the same emitted semaphore name. Migrate existing callers together if a meter's emitted name changes. `--sem-capacity` configures planning capacity, so provision matching capacity in the lock store before admission.

Holds become repo-relative subtree keys with a trailing slash. Leading
hyphens are escaped with `./` so they remain positional arguments.
Taskalisk marks the entire projection unavailable if a hold has an absolute
path, an empty, dot, or parent component, or an ASCII control character.
The batch is advice. For admission, use Git Locks 0.9.0 or a compatible implementation that acquires all emitted semaphores and holds in one transaction. Check the installed binary with `git locks version` before forwarding these arguments. [Git Locks weighted admission](https://github.com/git-stunts/locks/pull/126)

### Pull requests across repositories

A live plan uses the `taskalisk/cross-repository-pull-requests/1` profile.
It lists open pull requests in the home repository and in each discovered
repository that contains a trusted open task. A PR can mark a discovered
task in flight when its head is in its own repository and its author is
trusted there. Closing references never expand discovery. An unavailable
or incomplete required PR list prevents Taskalisk from emitting a compiled
graph.

The plan’s `source.repository` identifies the home repository. Only
issues in that repository can have `recoverable_branches` entries.
Taskalisk reads branches from the local checkout. An empty list on a
remote node carries no information about branches in that repository.

In node and frontier schema 1.1.0, a linked pull request with a different repository has `linked_open_prs[].repository`. Use that repository with the PR number to identify the link, including in an offline replay where `url` may be absent. Other links use the issue’s repository. A rejected PR from an additional repository uses finding schema 1.1.0 and names its repository in `detail.repository`. For a 1.0.0 rejected PR, use the plan’s `source.repository`.

The profile captures remote inventories in `repository_open_pull_requests`
under the `taskalisk-repository-pulls-observations/1` envelope. The
published and weighted profiles use the home inventory for PR status.
Select the published rules with `--profile issue-dag-planning/2`.

### Mixed-format planning

Run `taskalisk plan --profile issue-dag-planning/3 --capture-bundle` to plan over both `issue-dag/2` and `issue-dag/3` issues. The profile uses the home repository’s pull request inventory. An open task with `.deferred: <reason>` or `.status: blocked` can still appear in the dependency-ready frontier, but it stays out of the dispatch batch. Its dependents still wait for it to close. Declared `active` and `parked` states do not add ranking bonuses under this profile.

The capture uses the `taskalisk-mixed-format-observations/1` envelope. Its `format` identifies the newest document format that the profile can read. The evaluation record lists both admitted formats. Replay the capture with `plan --from-bundle` or `plan --from-record` to reuse the recorded profile offline.

Use `--profile issue-dag-planning/3` with `taskalisk edit` for a version-three issue. The edit applies the same profile to its checks and the resulting plan. The default version-two edit refuses a version-three child before making a GitHub write.

A `taskalisk.plan` result for this profile uses schema 1.2.0. It names the selected `planning_profile`, lists both admitted document formats in `source.formats`, and identifies the newest admitted format in `source.schema`.

Use `--profile issue-dag-planning/4` to plan, edit, or run live diagnostics with version-four documents. The same capture and replay commands apply. Both mixed-format profiles use the home repository's pull request inventory. If the backlog has in-flight pull requests in other task repositories, capture with the current default `taskalisk plan --capture-bundle` before relabelling any issues. Compare that capture with `taskalisk compare-plans --from-bundle FILE --before taskalisk/cross-repository-pull-requests/1 --after issue-dag-planning/4`.

A plan under the version-four profile uses schema 1.3.0 and lists all three admitted formats. A `doctor.issue` row containing `format.L5` uses schema 1.3.0 or later. A row containing `taskalisk.outcome-empty` uses schema 1.4.0 or later.

### Estimated critical path

Run `taskalisk plan --profile taskalisk/weighted-critical-path/1` to rank
open tasks using estimated hours in the `critical_path_depth` score term.
The hours apply to the plan’s weighted ranking, and the other score terms
keep their existing weights. The batch uses the published hop-based
dispatch ranking, and `taskalisk.batch.members[].priority_score` reports
that dispatch score. The `frontier_node` lines report weighted scores.

The `plan` event identifies the opt-in `planning_profile`. Its `metrics`
include `weighted_critical_path`, `weighted_critical_path_hours`, and
`default_size_hours`. The default is one hour for each missing estimate.
`critical_path` and `critical_path_length` retain their hop-based meaning.
`--capture-bundle` records the same profile in the evaluation and in a
`taskalisk-weighted-observations/1` envelope. Replay either captured file
with `plan --from-record` or `plan --from-bundle`. A published
`issue-dag-observations/1` bundle continues to replay under
`issue-dag-planning/2`. Use either envelope with `doctor --bundle` or
`compare-plans`. `taskalisk plan --help` lists all supported plan schema versions.

### Deliberately held tasks

Run `taskalisk parked --repo . --human` to list every task the backlog holds
on purpose. The command compiles the same plan as `taskalisk plan` with the
same discovery, trust and `--profile` flags, and it makes no GitHub write.
Add `--profile issue-dag-planning/3` to read `.deferred` reasons. A plan view,
replay, capture or alias flag is a usage error (exit 3).

It lists each open, trusted task that declares `.status: parked` or
`.status: blocked`, or carries an `issue-dag/3` `.deferred` reason. A task
that only waits on open prerequisites is not listed, an untrusted issue is
never listed (threat model C3), and a closed issue is complete whatever its
frontmatter says. The result is one `taskalisk.parked` line (1.0.0). It
names the plan's `artifact_hash` and `planning_profile`. Each entry in
`tasks` has these fields:

- `declared_status`: `parked`, `blocked`, or null for a task held only by
  `.deferred`.
- `reason`: the `.deferred` text exactly as decoded, or null, because
  `.status` carries no reason. `--human` prints each C0 control character
  (U+0000 to U+001F), DEL (U+007F), each C1 control character (U+0080 to
  U+009F), U+2028, U+2029, and each bidirectional embedding, override or
  isolate (U+202A to U+202E, U+2066 to U+2069) in it as `\uXXXX`. It prints
  all other text as is, markup included (C5).
- `held_by`: `declaration` when every prerequisite is complete, or
  `prerequisites` when `open_prerequisites` also hold the task. It says why
  the task is listed, not that dispatch skips it. A ready `.status: parked`
  task stays dispatchable. With no trusted linked pull request it gains +500
  (`score.terms.parked`) under the profiles that keep declared bonuses (all
  but `issue-dag-planning/3` and `/4`). With one, its status is `wip` or
  `in-review` and it gains the in-flight weight instead. Only an effective
  `blocked` status keeps a ready task out of the batch. That status comes from
  `.status: blocked` while no trusted pull request links the task. Under
  `issue-dag-planning/3`, `issue-dag-planning/4` and the
  `taskalisk/unconditional-hold-preview/1` comparison profile, it comes from
  `.status: blocked` even when a trusted pull request links the task. Under
  the two `issue-dag-planning` profiles, `.deferred` also sets it.
- `recoverable_branches`: the branch names of the home checkout, local
  (`refs/heads`) and remote-tracking (`refs/remotes`), that contain the
  issue number with no digit on either side, so `task-228` does not count
  for issue 2. It is null for a task in another repository, whose branches
  are not read.
- `linked_pull_requests`: the admitted open pull requests that close the
  task.

The format defines parked work as started and stopped. A home task that
declares `.status: parked` with no recoverable branch and no linked pull
request draws the [`taskalisk.parked-without-work`](../findings/README.md#taskaliskparked-without-work)
warning in `warnings`. The warning leaves the plan, its ranking and the exit
status unchanged. A plan that is not valid lists nothing: the command emits the
findings of the compiled graph (`render::lines`: for example
`frontmatter.violation`, `prerequisite.unknown`, `issue.untrusted`,
`container.excluded` and `graph.cyclic_node`), in JSON and with `--human`,
then reports the plan's errors and exits 2. It does not emit the task-body
lint warnings (`taskalisk.*-missing` and similar) that `plan` adds.
`parked --help` declares every `taskalisk.finding` version `plan --help` does.

## Generated view comments

Run `taskalisk views render --repo . --roadmap OWNER/REPO#N --human` to print
the generated comment of the named ROADMAP and of each of its milestones,
as [views.md](../../views.md) specifies. The command compiles the same plan as
`taskalisk plan` with the same discovery, trust and `--profile` flags, and it
makes no GitHub write. A plan view, replay, capture or alias flag is a usage
error (exit 3), and so is `--roadmap` on any other command.

The result is one `taskalisk.view` line (1.0.0) per comment: the ROADMAP's
first, then each milestone's in the ROADMAP's written order. Each line names
the plan's `artifact_hash` and `planning_profile`, and has these fields:

- `container` and `kind` (`roadmap` or `milestone`).
- `renderer`, `profile`, `digest` and `text_sha256`: the values of the
  comment's first-line record. `digest` is the view digest, over the view's
  inputs only; `text_sha256` covers every byte after the record's line.
- `text`: the comment, record first. `--human` prints it, each control or
  bidirectional character escaped as `\uXXXX`.
- `characters`, `degraded` and `full_text`: the comment's length in Unicode
  scalar values, the sections dropped to stay within the 60,000-character
  budget (`graph`, then `board`, then `counts`), and the undegraded text when
  any was dropped.
- `counts` and `estimate`: the partition of the view's members by board
  column (`members = done + not_planned + open`) and the open estimate.
- `board` for a milestone: each member and its column, by column then
  written order. `milestones` for the ROADMAP: each milestone's state, counts
  and estimate. The other is null.

A ROADMAP whose shape is not root, milestones, tasks, or that cannot be
classified, renders nothing. The run reports each refusal as an error with
the code of [views.md](../../views.md#failures) (`roadmap.none`,
`roadmap.multiple`, `view.topology`, `milestone.mixed_children`,
`milestone.multi_membership`, `view.cross_repo`, `view.unclassified`), with
the issue it concerns in `detail`, and exits 2. A comment still over budget
after degradation is refused alone (`view.size`); the other views are
printed, and the run exits 2. A plan that is not `ok` renders nothing and
reports its findings and errors, as `parked` does.

A declared secret's value (a token variable that `gh help environment`
names) is redacted from the titles before any comment is rendered and
hashed, so each comment matches its own record. A comment whose rendered
text still spells a secret's value is refused alone (`view.secret`) and is
not printed.

## Published view comments

Run `taskalisk views publish --repo . --roadmap OWNER/REPO#N` to write each
enrolled container's generated comment under the write protocol of
[views.md](../../views.md#write-protocol). The command compiles the same plan
as `taskalisk views render`, reads the enrolment inventory from the reviewed
default branch, fetches and pushes `refs/heads/taskalisk/views-state`, and
updates comments by ID. A first publication needs that default-branch
inventory and a captured ledger; the writer fails closed when either is
missing. It never writes an issue body or a human-authored comment, and it
never creates or deletes a comment. `--reviewed` marks an explicit reviewed
run for a renderer or profile change.

The result is one `taskalisk.publication` line (1.0.0) per enrolled
container that the run reports: `container`, `comment_id`, `outcome`
(`unchanged`, `written-and-verified`, `refused`, `failed`, `mismatch` or
`outcome-unknown`), `digest` and `unsuccessful`. `--human` prints one prose
line per target. A preflight refusal exits 2 and writes no comment. A run
that ends with any unsuccessful target reports `view.publication_failed` and
exits 2.

## Create a task issue

Run `taskalisk create --repo OWNER/REPO --title TITLE --body-file FILE --human`
to preview a task on GitHub.com. Its issue-dag/2 frontmatter must omit `.id`.
Human output shows each body line as a quoted JSON string, preserving line
breaks and literal escapes. Review the exact draft, then rerun with the displayed `--approve DIGEST`.
The approval digest covers the destination, title and body. A changed draft
requires a fresh preview. The preview appears on stdout. Its body does not
enter the local receipt. Plain draft previews need no live GitHub connection.

Add `--collect-inventory` to collect a read-only inventory of existing issues in
`--repo` before filing (taskalisk/taskalisk#663). The preflight reads repository
metadata and up to `--max-pages N` pages of 100 items (default 50, maximum
1000) from `repos/OWNER/REPO/issues?state=all&sort=created&direction=asc`,
excluding pull requests and sorting collected issues by number ascending
(excluded pull requests still occupy slots on GitHub's 100-item `/issues` pages,
so raise `--max-pages` on pull-request-heavy repositories). It
includes open, active, parked, blocked, reopened, unmodeled, completed, and
declined (`not_planned` or `duplicate`) issues, preserving canonical identities,
state reasons, revision evidence (`body_sha256`, timestamps, author, and
association), and decoded frontmatter graph context (including `stale_id`
documents that still carry an old repository spelling in `.id`, plus within-repo
`blocks_in_inventory` dependents). Inventory collection does not run the C1
trust gate: issues authored by untrusted accounts appear in `issues`, `counts`
(including `counts.modeled`, `counts.open`, and `counts.closed` when their body
parses as `issue-dag` frontmatter), and `blocks_in_inventory` alongside
maintainer issues. Issue titles, bodies, and references remain
inert data: cross-repository `.blocked_by` or `.children` entries never expand
read scope or confer write authority.

Add `--capture-inventory FILE` alongside `--collect-inventory` to save a
deterministic `taskalisk-create-inventory/1` JSON capture (`O_EXCL`, never
overwriting an existing file, with declared secrets scrubbed; write capture
files to an untracked or scratch path because they store raw issue bodies), and replay it offline without `gh` or network
access using `--from-inventory FILE`. For example, run the checked-in replay
fixture from a scratch working directory:

```sh
taskalisk create --repo example/tasks \
  --title "Collect repository issue evidence before task creation" \
  --body-file tests/fixtures/create_inventory/sample-draft.md \
  --from-inventory tests/fixtures/create_inventory/sample-inventory.json \
  --human
```

Observed abridged output (`<run-id>` and `<receipt-path>` vary per run, and the
quoted draft body lines between `Create` and `Review the draft` are omitted for
brevity):

```text
Issue inventory for example/tasks (canonical example/tasks): complete (2/50 page(s), 6 issue(s), 2 pull request(s) excluded)
Fingerprint: ccf583876a3a98cce5f57a3e44e33140eec0ac1d4bddf3503eded3a36a79336c
Counts: 6 total, 4 open, 2 closed, 5 modeled, 1 unmodeled, 1 parked, 1 completed, 1 declined, 1 reopened
  example/tasks#1  [completed]  valid  Establish base issue-dag parser
  example/tasks#2  [declined]  valid  Prototype title-only search
  example/tasks#3  [reopened]  valid  Handle reopened pagination regression
  example/tasks#4  [parked]  valid  Resume parked discovery cache
  example/tasks#5  [open]  stale_id  Migrate historical issue references
  example/tasks#6  [unmodeled]  unmodeled  Audit seed discovery limits on last page
Candidate suggestions for example/tasks#DRAFT (coverage complete): 0 duplicate(s), 1 blocked_by, 0 blocks, 0 abstained
Possible duplicates: none
Suggested blocked_by (prerequisites) (1):
  example/tasks#1  [completed]  graph=already_declared  uncertainty=low  rev=076c34f08351  Establish base issue-dag parser
    edit: none (already_declared)
    matched: draft [Prerequisites] <-> existing [Outcome]
    reason: Draft cites example/tasks#1 as a required prerequisite (rule explicit_prerequisite_ref).
Suggested blocks (dependents): none
Create "Collect repository issue evidence before task creation" in example/tasks
...
Review the draft, then rerun with --approve 71a7aafcb83a3e5336f39808f8eb540ad25a80a99ab569ef27b76b36542d6a17. Creation sets .id from the issue reference GitHub assigns.
run <run-id>; receipt at <receipt-path>
```

Right after `taskalisk.create_inventory`, `create` emits one
[`taskalisk.create_suggestions` 1.0.0](../../../skills/taskalisk/schemas/taskalisk.create_suggestions.schema.json)
result line (`draft_reference` as `OWNER/REPO#DRAFT`, `inventory_fingerprint`,
`coverage_complete`, `counts`, `duplicates`, `blocked_by`, `blocks`,
`abstained`, and `forge_writes: 0`, taskalisk/taskalisk#664). The baseline
matcher runs deterministically offline without a model or external inference
service, resolving same-number `stale_id` self IDs to canonical repository
identities and treating all issue text as inert data:

1. **`duplicates` (*Possible duplicates*)**: Existing issues covering the same
   primary outcome while respecting negation polarity, `Out of scope`
   exclusions, and distinct delivery targets (such as a trusted demo versus
   client distribution). Each entry names `uncovered` `Acceptance` or `Scope`
   items in the draft that the existing issue does not cover.
2. **`blocked_by` (*Suggested prerequisites*)**: Existing issues supplying a
   capability that the draft's `Prerequisites`, ordering clauses (including
   reversed passive wording such as `"A is required before B"`), or integration
   stage consumes. Actionable proposals read
   `OWNER/REPO#DRAFT.blocked_by += OWNER/REPO#N`.
3. **`blocks` (*Suggested dependents*)**: Open existing issues whose
   `Prerequisites`, ordering clauses, or verification stage consume what the
   draft supplies. Actionable proposals read
   `OWNER/REPO#N.blocked_by += OWNER/REPO#DRAFT`, keeping edges exclusively in
   the dependent's `.blocked_by` without introducing a `.blocks` frontmatter
   key.
4. **`abstained` (*Ambiguous direction*)**: Coupled peer tasks sharing specific
   contract identifiers or conflicting bidirectional prerequisite cues where
   producer-consumer direction cannot be established (`direction: "ambiguous"`,
   `uncertainty: "high"`, `actionable: false`, `proposed_edit: null`).

Every candidate carries canonical `issue`, `authored_id`, `frontmatter`,
`work_state`, `rule_id`, `score`, `uncertainty`, `reason`, `matched_fields`
(`draft`, `existing`, and bounded `evidence` snippets), and `revision`
(`database_id`, `body_sha256`, `updated_at`). Before proposing an edit on
`blocked_by` or `blocks`, Taskalisk classifies `graph_status` and suppresses
`proposed_edit` (`null`, `actionable: false`) on `already_declared`,
`redundant_path`, `would_cycle`, `completed_prerequisite`,
`closed_not_planned`, `container`, `invalid_graph_region`, `unmodeled_target`,
or `incomplete_inventory`.

For a worked `A -> B -> C` dependency pipeline (`example/tasks#10` supplies a
deterministic Wasm sandbox runtime, the draft embeds it in the worker host, and
`example/tasks#11` tests that embedding), run the checked-in fixture from a
scratch working directory:

```sh
taskalisk create --repo example/tasks \
  --title "Embed deterministic Wasm sandbox runtime in worker host" \
  --body-file tests/fixtures/create_suggestions/abc-runtime-draft-b.md \
  --from-inventory tests/fixtures/create_suggestions/abc-runtime-inventory.json \
  --human
```

Observed suggestions section from the `--human` output:

```text
Candidate suggestions for example/tasks#DRAFT (coverage complete): 0 duplicate(s), 1 blocked_by, 1 blocks, 0 abstained
Possible duplicates: none
Suggested blocked_by (prerequisites) (1):
  example/tasks#10  [open]  graph=actionable  uncertainty=low  rev=fb1a7aef4bf8  Supply deterministic Wasm sandbox runtime
    edit: example/tasks#DRAFT.blocked_by += example/tasks#10
    matched: draft [Title, Outcome, Scope, Prerequisites, Acceptance] <-> existing [Title, Outcome, Scope, Acceptance]
    reason: Draft prerequisite capability is supplied by example/tasks#10 (rule prerequisite_matches_outcome).
Suggested blocks (dependents) (1):
  example/tasks#11  [open]  graph=actionable  uncertainty=low  rev=7cb07979adc9  Test deterministic Wasm sandbox runtime embedding
    edit: example/tasks#11.blocked_by += example/tasks#DRAFT
    matched: draft [Title, Outcome, Scope, Acceptance] <-> existing [Title, Outcome, Scope, Prerequisites, Acceptance]
    reason: Existing issue prerequisite capability is supplied by draft (rule prerequisite_matches_outcome).
```

When coverage is complete, `create` emits [`taskalisk.create_inventory`
1.0.0](../../../skills/taskalisk/schemas/taskalisk.create_inventory.schema.json)
and `taskalisk.create_suggestions` 1.0.0 followed by `taskalisk.create`
(`status: approval_required`). When a scan cannot verify complete coverage,
`coverage.complete` is `false` with one or more sorted `coverage.reasons`
(`ambiguous_redirect`, `page_failure`, `permission_denied`, `rate_limited`,
`repeated_page`, `stale_observation`, or `truncated`): `create` emits the
incomplete `taskalisk.create_inventory` line and `taskalisk.create_suggestions`
(`coverage_complete: false`, marking any otherwise-open edits
`incomplete_inventory`), withholds any approval preview, writes no GitHub
issue, and exits 2 with `create.inventory_incomplete`. Passing `--approve`
together with `--collect-inventory` or `--from-inventory` also writes nothing
and exits 2 with `create.inventory_read_only`. Capture and replay failures exit
2 with `create.inventory_capture_failed`, `create.inventory_unreadable`,
`create.inventory_invalid`, or `create.inventory_repo_mismatch`.

The approved invocation (without inventory preflight flags) verifies the writer, creates one issue, then fills
`.id` from the returned issue reference. Taskalisk rereads the draft before
the second write to detect an intervening change. That check is optimistic.
If creation is unconfirmed or the second write fails, inspect GitHub before
trying another create. The error names the issue when its reference is known.

## Draft tasks from an RFC

Run `taskalisk rfc --rfc FILE --repo OWNER/REPO` to draft one task issue for
each row of an RFC's task table. The command reads only that file. It makes
no `gh` or `git` call and writes nothing to GitHub. Filing a draft is a
separate `taskalisk create`, which needs its own approval.

The task table is the one table whose header names a `Task`, a `Depends on`
and a `Done when` column. A `#` column names each row; without one, a row is
named by its position. The command refuses an RFC with no such table
(`rfc.no_task_table`) or with more than one (`rfc.task_tables_ambiguous`), a
row named twice (`rfc.duplicate_row`), and a `Depends on` cycle (`rfc.cycle`,
with the rows that cannot be ordered in `detail.rows`).

Each row becomes one `taskalisk.rfc_draft` line. The lines come in filing
order: each row after the rows it depends on, otherwise in table order. A
draft's body is the canonical task template. It fills Outcome from the Task
cell, Acceptance from the Done when cell, and Prerequisites from the Depends
on cell; every other section keeps its template prompt. Its title is the
Task cell's opening bold text. Its frontmatter omits `.id`, keeps the
template's `.size_hours: 2`, and carries two notes:

- `rfc`: the row marker `PATH#SECTION/ROW`, where SECTION is the number of
  the heading above the table (`PATH#ROW` when the heading has none). The
  marker survives a reworded row.
- `rfc_row_sha256`: the SHA-256 of the row's cells, which changes when the
  row is reworded.

Each entry of a `Depends on` cell, split at commas and semicolons, resolves
to one of three things:

- a row of the table, optionally written `task N` or `row N`;
- an issue, written `OWNER/REPO#N`, or `#N` for an issue in `--repo`;
- otherwise, `unresolved`, kept as written. `none` and an empty cell name nothing.

A row that is not filed yet cannot be a `.blocked_by` entry, so the draft
lists it in `waits_on_rows` instead. After filing that row, run the command
again with `--filed ROW=OWNER/REPO#N`: later drafts then name that issue in
`.blocked_by`, and the filed row is not drafted again. A draft is `ready` when
it waits on no row and has no unresolved entry. Only then is its `.blocked_by`
complete. Like `create`'s preview, the drafts appear on stdout and their bodies
do not enter the local receipt.

## Report RFC rows that drifted from their issues

Run `taskalisk rfc --rfc FILE --repo OWNER/REPO --issues ISSUES` to compare
each row of the task table with the issues drafted from it. ISSUES is a local
JSON array of objects, each with a positive `number` and a string `body`; other
keys are ignored, so `gh issue list --repo OWNER/REPO --state all --json
number,body` can write it. The command reads only the two files. It makes no
`gh` or `git` call, writes nothing to GitHub, and drafts nothing. `--issues`
and `--filed` cannot be given together.

An issue belongs to a row when its frontmatter's `rfc` note is that row's
marker. Notes naming another RFC, and issues with no frontmatter or no `rfc`
note, are skipped. No other text of a body is read or reported. The command
refuses an issues file that is not such an array (`rfc.issues_invalid`), and
an RFC the drafting run would refuse for its table (`rfc.no_task_table`,
`rfc.task_tables_ambiguous`, `rfc.duplicate_row`). A `Depends on` cycle does not stop the report.

Each `taskalisk.rfc_drift` line carries one code:

| Code | Severity | Meaning |
| --- | --- | --- |
| `rfc.row_current` | info | The issue's `rfc_row_sha256` note equals the row's hash. |
| `rfc.row_drifted` | warning | The row changed after the issue was drafted, or the issue's note is not 64 lowercase hex digits. Rewording a row keeps its marker, so its issue is drifted, never lost. |
| `rfc.row_unfiled` | warning | No issue carries the row's marker: a new row, or one half of a split row that got a new row name. |
| `rfc.row_removed` | warning | An issue carries a marker of this RFC that names no row of the table: a deleted or renamed row. |

Rows come in table order. A row gets one line for each issue that carries its
marker, by issue number, or one `rfc.row_unfiled` line. Lines for removed
rows come last, by issue number. Each line names the `row` (null when
removed), the `marker`, the `issue` (null when unfiled), the issue's
`recorded_sha256` and the row's `current_sha256`. The report suggests no edit.
Rewriting a drifted issue is an issue write that needs the user's approval.

## Messages

Each message type is versioned on its own, independently of the compiler's version.
The table gives each one's version. A version is a draft until a release names it in
`CHANGELOG.md`.

| `_schema.id` | Version | `event` | One line per |
| --- | --- | --- | --- |
| `taskalisk.capabilities` | 1.0.0 | `capabilities` | successful catalog request |
| `parley.compat` | 1.0.0 | `compat` | standalone compatibility receipt |
| `taskalisk.plan` | 1.0.0 (default), 1.1.0 (weighted), 1.2.0 (`issue-dag-planning/3`), 1.3.0 (`issue-dag-planning/4`), 1.4.0 (verified repository alias replay) | `plan` | plan (always first among a plan's results) |
| `taskalisk.frontier_node` | 1.0.0, 1.1.0 with qualified PR identities | `frontier_node` | Wave 0 node, rank 1 first |
| `taskalisk.batch` | 1.0.0, 1.1.0 with lock arguments | `batch` | plan that compiled |
| `taskalisk.node` | 1.0.0, 1.1.0 with qualified PR identities | `node` | node in Wave 1 or later |
| `taskalisk.wave` | 1.0.0 | `wave` | wave, with its ids in rank order |
| `taskalisk.edge` | 1.0.0 | `edge` | edge of the reduced graph, with its evidence |
| `taskalisk.finding` | 1.0.0, 1.1.0 with qualified PR identities, 1.2.0 for task-writing warnings, 1.3.0 for a title join with its `detail`, 1.4.0 for an empty Outcome | `finding` | thing a reader must see (codes below) |
| `taskalisk.create` | 1.0.0 | `create` | exact draft and approval digest, or the completed issue reference |
| `taskalisk.create_inventory` | 1.0.0 | `create_inventory` | read-only repository issue inventory, coverage report, and fingerprint before `create` preview (see *Create a task issue*) |
| `taskalisk.create_suggestions` | 1.0.0 | `create_suggestions` | ranked duplicate, `blocked_by`, `blocks`, and `abstained` candidate suggestions for a task draft against a `create` inventory (see *Create a task issue*) |
| `taskalisk.rfc_draft` | 1.0.0 | `rfc_draft` | row of an RFC's task table, in filing order (see *Draft tasks from an RFC*) |
| `taskalisk.rfc_drift` | 1.0.0 | `rfc_drift` | row of an RFC's task table against its issues, then issue whose row was removed (see *Report RFC rows that drifted from their issues*) |
| `taskalisk.artifact` | 1.0.0 | `artifact` | build artifact an `ok` plan wrote beside its receipt: `dag.json`, `dag.md`, `dag.dot`, then `manifest.json` (see *Build artifacts*) |
| `taskalisk.rendering` | 1.1.0 | `rendering` | `--emit-roadmap` or `--emit-mermaid`, text in `text`; at 1.1.0 `--emit-mermaid` is the status-coloured flowchart, with its legend in `legend` (see *Views*) |
| `taskalisk.edge_edit` | 2.0.0 | `edge_edit` | edit (first among an edit's results) |
| `taskalisk.doctor` | 1.0.0 | `doctor` | Rust `doctor` run (first): its counts and `ok` |
| `taskalisk.doctor.issue` | 1.0.0 (default), 1.1.0 (relationships), 1.2.0 (`format.V13`), 1.3.0 (`format.L5`), 1.4.0 (`taskalisk.outcome-empty`), 1.5.0 (`taskalisk.estimate-too-large`) | `doctor.issue` | Rust `doctor` subject, with its findings |
| `taskalisk.doctor.issue_transfers` | 1.0.0 | `doctor.issue_transfers` | completed diagnosis with `--issue-transfers` (see *Individual issue transfers*) |
| `taskalisk.plan_comparison` | 1.0.0, 1.1.0 with closed prerequisite changes, 1.2.0 with hold conflict changes | `plan_comparison` | comparison of two profiles on one bundle |
| `taskalisk.budget_plan` | 1.0.0 | `budget_plan` | budget evaluation on one observation bundle |
| `taskalisk.explanation` | 1.0.0 | `explanation` | one issue in a live `plan --explain` run |
| `taskalisk.neighborhood` | 1.0.0 | `neighborhood` | declared dependencies of one open issue and the effect of completing it in a saved graph |
| `taskalisk.explore` | 1.0.0 | `explore` | one explorer HTML page written from a compiled graph or a failed-plan backlog |
| `taskalisk.repository_alias_destination` | 1.0.0 | `repository_alias_destination` | live `plan --alias-settings FILE --check-alias-destination ISSUE` run, after the plan's results (see *Check live destination policy*) |
| `taskalisk.body_preview` | 1.0.0 | `body_preview` | One normalized task body and its execution digest, on stdout only (see *Executor preflight*) |
| `taskalisk.preflight` | 1.0.0 | `preflight` | `execute --dry-run` run: its candidates and exclusions (see *Executor preflight*) |
| `taskalisk.parked` | 1.0.0 | `parked` | `parked` run: its held tasks and warnings (see *Deliberately held tasks*) |
| `taskalisk.merge_gate` | 1.0.0 | `merge_gate` | `gate` run: one pull request's merge-gate inputs at its exact head (see *Merge gate report*) |
| `taskalisk.merge_admission` | 1.0.0 | `merge_admission` | `admit` run: whether the review evidence, the roster and CI cover the complete candidate at the expected head (see *Merge admission*) |
| `taskalisk.lifecycle_finding` | 1.0.0 | `lifecycle_finding` | Lifecycle rule, subject, evidence and dispatch consequence |
| `taskalisk.capability_finding` | 1.0.0 | `capability_finding` | `audit --capabilities` run: one prerequisite capability finding with rule ID, condition, locations, disposition, and optional proposed `.blocked_by +=` edge (see *Backlog capability audit*) |
| `taskalisk.capability_audit` | 1.0.0 | `capability_audit` | `audit --capabilities` run (last): coverage completeness, comparison counts, separated `observed_edges` and `proposed_edges`, and counts by disposition (see *Backlog capability audit*) |
| `taskalisk.review_audit_pull_request` | 1.0.0 | `review_audit_pull_request` | `review-audit` run: one closed pull request, before its findings (see *Review audit of closed pull requests*) |
| `taskalisk.review_finding` | 1.0.0 | `review_finding` | `review-audit` run: one review finding with its timing, resolution and adjudication |
| `taskalisk.review_audit` | 1.0.0 | `review_audit` | `review-audit` run (last): the totals and whether every list was read |
| `taskalisk.mission_pin` | 1.0.0 | `mission_pin` | `mission pin` run: whether the manifest was pinned, its digest, the pinning identity and every refusal (see [Mission manifests](../missions.md)) |
| `taskalisk.mission` | 1.0.0 | `mission` | `mission show` run: one pinned manifest, the current one or an earlier one by digest |
| `taskalisk.view` | 1.0.0 | `view` | generated comment of a `views render` run (see *Generated view comments*) |
| `taskalisk.publication` | 1.0.0 | `publication` | one enrolled container's outcome of a `views publish` run (see *Published view comments*) |

Errors and warnings are the writer's `parley.error` (2.0.0) and `parley.warning` lines on stderr;
discovery is `parley.command` and `parley.schema`; a usage error is `parley.startup.failed`.

### Line order, and why

Edge-edit results use version 2.0.0 and omit the former `reason` field. The [1.0.0 schema](../../../skills/taskalisk/schemas/taskalisk.edge_edit.schema.json) remains available for saved receipts. The result still records the operation, task references and whether the dependency changed. The receipt head's `resolved.options.edge` records the operation and edge.

A plan's stdout is: the bootstrap line; `edge_edit` (an edit only); `plan`; every
`frontier_node` in rank order; `batch`; then `node`, `wave`, `edge`,
`finding`, `artifact` and `rendering`; `end` last. Errors follow the results on stderr.

The plan line is first because it is the smallest thing that answers "what next": its `frontier`
lists the frontier ids in planning rank order and `batch` lists them in dispatch rank order. Its `ok` says whether the results can be trusted. A caller
that wants only that reads two lines and stops. The frontier nodes come next because the next
question is "why this order", which their `score` answers. The batch follows the frontier it is
drawn from. Everything after it is detail for audit and rendering, which most callers skip.

### A planning profile comparison

Use `taskalisk compare-plans --from-bundle FILE --before issue-dag-planning/2 --after taskalisk/unconditional-hold-preview/1` to evaluate the same captured observations with both named profiles. This command identifies the input by SHA-256 and records the evaluator version, the profile names and whether each plan compiled. It reads neither GitHub nor git.

The preview gives `.status: blocked` precedence over linked PR status. The hold preview is available through `compare-plans`. The default live plan keeps the published status precedence.

`newly_ready` and `newly_blocked` show changes in eligibility for dispatch. A task with all its prerequisites complete can still be held from dispatch. `rank_changes` shows positions and scores before and after. `resource_conflict_changes` compares skips caused by holds or full semaphores. These four fields are null if either plan is invalid. `finding_consequence_changes` compares which findings cause rejection or remain advisory. A successful comparison is finite evidence about the supplied bundle. A comparison of two evaluable outcomes exits 0, including outcomes with invalid graphs. An unreadable bundle or a required missing observation reports a Parley error and exits 2.

Use `--after taskalisk/completed-prerequisites-preview/1` to evaluate
the completed-closure rule against a retained bundle. A closed prerequisite
satisfies its edges only when its recorded close reason is `completed`.
Canceled work, a null close reason, and unrecognized reasons leave the edge
unsatisfied. A task waiting for such an edge has no forecast wave, and its
dependents stay out of the forecast until it can run.

A comparison that names this preview on either side emits schema 1.1.0, or 1.2.0 when it also names the repository-holds preview.
Its `closed_prerequisite_changes` lists edges that become newly unsatisfied
or newly satisfied, including edges into a task that was already blocked by
another prerequisite. The field is null if either plan is invalid. Ordinary
planning continues to use the published closed-prerequisite rule.

Use `--after taskalisk/repository-holds-preview/1` to compare
[repository-scoped holds](../../frontmatter-model.md#resources) with published
/2 rules. A result naming this preview uses schema 1.2.0. Its
`hold_conflict_changes` lists the declared key pairs added or removed,
including pairs whose tasks are currently waiting on prerequisites.
The field is null if either plan is invalid. The usual
`resource_conflict_changes` still records batch skips. Ordinary plans
continue to use the published resource rules.

### Cumulative merge budgets

Capture an observation bundle with `taskalisk plan --capture-bundle`.
Run the offline budget evaluator with a catalog containing capacity,
current usage, measurement basis, and a date for every budget.

```bash
taskalisk budget-plan --from-bundle bundle.json --catalog budget-catalog.json \
  --order 'owner/repo#1,owner/repo#2'
```

Place a single top-level `taskalisk-budget` fenced JSON block after the
issue-dag block of an issue. Each integer is an estimated change in usage.
Use `0` for zero and JSON integer tokens for other estimates, usage, and
capacity. Taskalisk rejects fraction and exponent syntax even when a JSON
Schema validator accepts the numeric value. If a budget name or an estimate key contains a declared
secret, the command refuses the report with `budget.secret_in_key`.

```taskalisk-budget
{"schema":"taskalisk-budget/1","deltas":{"package-bytes":-1024}}
```

The result lists the admitted estimates, reports headroom after each
recommended merge, and identifies unscheduled tasks and advisory edges. The optional order can
describe a prefix and reports its first failure. `batch.fits` means no
prefix in any order of the existing dispatch batch can leave the valid
usage range. The result includes bounds and budget names when a batch is
unsafe. A flagged order or batch is a successful analysis. Invalid
inputs or a failed plan exit 2. [Budget catalog](taskalisk-budget-catalog.schema.json) · [Design](../../rfc/0005-cumulative-merge-budgets.md)

### The plan line

`mode` is `github` or `dag_spec`. `outcome` is `compiled`, `cycle` or `unresolved`; only a
compiled plan has `metrics`, `frontier`, `batch` and `open_frontier_count`, and only it is followed
by node, batch, wave and edge lines. `ok` is false when the plan did not compile or the run
reports an error (invalid frontmatter in the closure, a failed relationship lookup); then
`error_codes` lists the errors in the order they follow, and **nothing may be dispatched from the
plan**. `source` (github mode) holds the repository, the roots and the trust in force.

### A frontier node's score

The default live profile uses the 1.x scoring formula. The plan schemas
use the following weights and report the result in `score.terms`.

| Term | Value | Weight |
| --- | --- | --- |
| `in_flight` | 1 when the status is `wip`, `in-review`, `in-progress`, `active` or `ready-to-merge` | 1000 |
| `parked` | 1 when the status is `parked` | 500 |
| `descendants` | open nodes this one transitively unblocks | 100 |
| `critical_path_depth` | the longest remaining chain starting here, including this task, measured in nodes by default or estimated hours under the weighted profile | 10 |
| `out_degree` | nodes it directly unlocks in the reduced graph | 1 |

Each term is `{value, weight, points}` with `points = value * weight`; `score.total` is their sum
and equals `priority_score`.

### Finding codes

| Code | About |
| --- | --- |
| `issue.untrusted` | an issue that failed the trust gate; `detail` has id, url, state, author, reasons, referenced_by, and never a title |
| `pull_request.untrusted` | a pull request that closes a task but is not trusted (threat model C4) |
| `issue.unmodeled` | an open home issue with no frontmatter |
| `issue.opaque` | a referenced issue with no frontmatter: it blocks until it closes |
| `container.excluded` | a container, which is not a node |
| `parent.not_planned` | a blocker closed as not planned, which still satisfies the edge |
| `frontmatter.violation`, `frontmatter.warning` | one per rule an issue breaks or strains; `subject` is the issue |
| `edge.redundant` | an edge implied by a longer path, left out of the reduced graph |
| `prerequisite.unknown` | why a plan is `unresolved` |
| `graph.cyclic_node` | a node on or behind a cycle |

A finding's `message` is built from ids, states, logins and the rule broken; the only issue text
it can carry is a trusted issue's frontmatter line in a `frontmatter.violation`.

Plan also reports task-writing warnings under the issue's `subject`. These
findings use schema 1.2.0 and carry `severity: warning`. The checks look for
missing Outcome, Scope or Acceptance headings, an empty Outcome section,
multiple Outcome sentences or items, and title joins (`and`, `;`, `&` or `+`). A `taskalisk.title-joins`
finding uses schema 1.3.0 and names the joiner and its offset in `detail`. A
`taskalisk.outcome-empty` finding uses schema 1.4.0.
Replay checks the retained body. Its bundle
contains no title. The warnings leave dependency edges, rank, dispatch batch,
the plan artifact hash and exit status unchanged.

A node line's `size_hours` is an integer or null. An issue whose `.size_hours` is not an integer is
a `frontmatter.violation` (the plan is not `ok`), and its line carries null; the plan's
`artifact_hash` is computed over the 1.x document, which keeps the value as written.

### Explain one issue

Run `taskalisk plan --explain OWNER/REPO#N` to inspect an issue against the
live plan. This form reports one `explanation` result instead of the plan’s
ordinary result lines. It makes no tracker writes.

For a blocked task, `blocker_edges` lists the reduced open prerequisites
back to `frontier_blockers`. Each edge names its `.blocked_by` evidence.
A ready task skipped for a resource lists the conflicting keys and earlier
batch members, or the full semaphore, its capacity, the requested slots,
and the earlier holders. A selected task and issues that do not represent
dispatchable work receive a status and the frontier and batch booleans. When an explicit `.status: blocked` holds a ready task from dispatch, `dispatch_hold` is `status_blocked`. A ready task held only by `.deferred` has `status: not_dispatchable` and omits `dispatch_hold`.

An issue outside the compiled graph can be identified as closed from a
metadata lookup within the plan’s existing read scope. A transferred
lookup is recorded against the requested reference without attributing the
destination’s state or digests to that reference. Repositories outside that
scope are never queried. An unknown issue returns an explanation and exits
1. A failed read or an invalid plan produces the normal plan diagnostics.
Use `--human` for prose. The `--explain` form takes live planning options and
cannot be combined with offline replay or either view flag.

### One hop from a saved plan

Run `taskalisk neighborhood --from-dag dag.json --focus 'o/r#2'` to see which tasks would lose their last open prerequisite if issue 2 closed. Use the `graph` file from a successful plan’s [build artifacts](#build-artifacts). The command reads that file offline, writes the usual receipt and leaves the plan and issues unchanged.

The [result](../../../skills/taskalisk/schemas/taskalisk.neighborhood.schema.json) identifies the plan by its recorded `artifact_hash`, home repository and roots. `predecessors.items` lists each prerequisite of the focus with its `completed` flag. `successors.items` follows direct declarations in `edges.declared`, including redundant edges. Each successor lists its captured `status`, `hold_reasons` and the open `remaining_blockers` after removing the focus. A parked or blocked status gives `after_completion: held` even when prerequisites remain. Otherwise the result is `blocked` if any remain and `unblocked` if none do. The graph retains resolved status only. It cannot supply deferral text or establish worker eligibility.

Check `coverage` and `truncated` separately. Successor coverage is `complete` only for a home issue in a capture with an explicit empty roots list, and covers open tasks admitted from the home repository. A rooted capture, a foreign focus or missing scope evidence gives `unknown`. Missing repository or roots appear as `null`. An opaque focus also has `unknown` predecessor coverage.

For example, the [offline fixture](../../../crates/taskalisk/tests/neighborhood.rs) gives `"coverage":"unknown","items":[],"observed":0,"truncated":false` for the successors of `o/r#2` when rooted at that issue. With all open home issues captured, the same query gives `"coverage":"complete"` and `"observed":4`. Issue 3 becomes unblocked, issue 4 still needs 7 and 8, issue 5 remains parked and issue 9 still needs 3. Issue 6 depends only on 3 and stays outside the result.

`--limit N` accepts 1 through 50 and defaults to 20. It caps each list independently, including roots and each successor’s blockers. Neighbor and blocker lists use repository and numeric issue order. `observed` counts all captured matches before the cap. Check `truncated` on each list and `source.roots_truncated` for roots. A successful query exits 0 even when coverage is unknown or a list is truncated.

### Offline explorer page

Run `taskalisk explore --dag dag.json --out graph.html` to write the card-view page from a saved `taskalisk.dag` 1.0.0 file. `--repo .` compiles a live plan first. `--bundle bundle.json` replays a saved capture. A failed repository-wide plan with invalid front matter, unresolved prerequisites or a cycle writes a diagnostic backlog. Offline backlog replay needs `--issues`, `--plan` and `--bundle`. The command refuses an existing output path and a non-`.html` name. Opening the written file needs no server.

The [result](../../../skills/taskalisk/schemas/taskalisk.explore.schema.json) is one `taskalisk.explore` 1.0.0 line. `kind` is `written` for a graph page and `backlog` for a failed-plan inventory. A successful write exits 0. The page embeds escaped JSON and does not load a network resource.

## Errors and exit status

The ordinary run protocol follows this exit table. Standalone `compat` uses [its compatibility decision table](#skill-compatibility).

| Code | When | `retryable` |
| --- | --- | --- |
| `gh.command_failed` | a `gh` call failed, a trust lookup included | true |
| `gh.list_limit_reached` | a list filled its limit and may be truncated | false |
| `gh.response_invalid` | a `gh` answer had the wrong shape (no `isDraft`, no edit-history connection, unparseable JSON), an edit history repeated a cursor or ran past 1,000 pages, or a native relationship appeared twice across pages | true only for repeated native relationships |
| `gh.mutation_failed` | the `PATCH` of a child's body failed. The Rust binary reports it with `retryable` false: the write may have been applied (`detail.write_outcome` is `unknown`), and it is never retried or undone (E9) | false |
| `git.command_failed` | a `git` call failed | true |
| `root.invalid_reference` | never from the command line: there a `--root` that is not `owner/repo#N` is a startup failure (`startup.arguments_invalid`, exit 3, no `retryable`, no receipt). The code remains for discovery called without that check | false |
| `scope.published_invalid`, `scope.published_unreadable` | the published default-branch `.taskalisk/scope.toml` is invalid or could not be read as a regular file | false |
| `root.out_of_scope` | a `--root` outside the trusted scope | false |
| `edge.out_of_scope`, `edge.child_not_issue`, `edge.child_untrusted`, `edge.child_frontmatter_missing`, `edge.child_frontmatter_invalid`, `edge.rewrite_impossible` | an edit refused before any write | false |
| `edge.cycle`, `edge.graph_invalid` | the plan with the edit, compiled in memory before any write, has a cycle, or a violation, out-of-scope reference or unknown prerequisite, that the plan without it lacks (edge-edit rules E6, E6a). `edge.graph_invalid` with `detail.compared: false` means the plan without the edit is incomplete and `detail.findings` could not be shown to be there already; it does not say that the edit brings them | false |
| `edge.writer_untrusted` | the account `gh` writes as (`gh api user`) is not admitted in the child's repository under the trust policy (E7) | false |
| `edge.conflict` | the final reread of the child, just before the write, observed a changed address, body or editor admission (E7); `detail.conflict` is `address`, `body` or `trust`, `detail.child` names the issue; nothing was written | false |
| `frontmatter.invalid` | an issue in the closure has invalid frontmatter | false |
| `issue.not_found` | a reference resolves to nothing, for the cause the core recorded; `detail.rule` is `D11`, `D12` or `D13` | false |
| `bundle.capture_failed` | `--capture-bundle` could not write the bundle or its record | false |
| `plan.unreadable`, `graph.unreadable` | the captured stdout or graph could not be read as UTF-8 within 64 MiB | false |
| `graph.unverified` | the supplied plan or graph failed verification before export. Capture a fresh replay and retain its own graph. | false |
| `graph.export_failed` | the new graph could not be created, written or synchronized. Existing files are preserved. Inspect possible partial output before retrying. | false |
| `templates.install_failed` | a selected template path was occupied or a file could not be checked, created, written or synchronized | false |
| `artifact.unwritable` | an `ok` plan could not write one of its build artifacts beside its receipt; `detail.kind` and `detail.path` name it, and the run exits 4 (see *Build artifacts*) | false |
| `bundle.unreadable`, `bundle.invalid` | the `--from-bundle` file cannot be read or is over 64 MiB, or is not a supported observation bundle (`detail.at`, `detail.problem`) | false |
| `dag.unreadable`, `dag.invalid` | the graph cannot be read, exceeds 64 MiB, or has unsupported or inconsistent graph data. Use `taskalisk.dag` 1.0.0 with references of at most 256 bytes | false |
| `neighborhood.focus_missing` | the focus is absent from the graph or appears only as a completed prerequisite | false |
| `bundle.incomplete` | the bundle lacks a slot the run reads (bundle rule OB5); `detail.missing` is its path | false |
| `observation.unavailable` | a replayed bundle records a slot the run needs as unavailable (OB4); `detail.unavailable` is the recorded reason | false |
| `evaluation.unreadable`, `evaluation.invalid`, `evaluation.unavailable`, `evaluation.differs` | the `--from-record` file cannot be read, is not a supported Taskalisk evaluation record, does not retain a bundle this binary can plan, or plans to another result than it records | false |
| `repository_alias.refused` | Retained alias evidence could not verify repository interpretation. The detail names the refusal and the relevant repository or identity. When a live plan refuses an approved alias whose destination is outside the read scope (`destination_outside_scope`), the remedy names each approved alias to that destination and the settings members that grant it: the repository in `parameters.read_scope.repositories` or its owner in `parameters.read_scope.owners`. An alias never extends trust, so the run refuses until the operator grants one (flyingrobots/taskalisk#282). | false |
| `repository_alias.settings.unreadable`, `repository_alias.settings_invalid` | the `--alias-settings` file cannot be read at the start of the run (`settings.unreadable`, with a dot; nothing was read from GitHub), or is not valid operator alias settings (`settings_invalid`). A live alias edit that changes the body rereads the file after its GitHub checks and before the write, so `settings_invalid` can also follow GitHub reads; nothing was written | false |
| `repository_alias.destination_refused` | `--check-alias-destination` could not verify current destination identity or policy for the requested issue. `detail.reason` matches the result's `reason`, and `detail.target` names the issue. GitHub was only read | false |
| `repository_alias.settings_unreadable`, `repository_alias.effect_refused` | a live alias edit stopped before its write; nothing was written. `settings_unreadable` (with an underscore, unlike the start-of-run `settings.unreadable`): the operator settings could not be reread after the edit was prepared. `effect_refused`: destination authority or the candidate graph could not be verified (`detail.reason`), including a settings reload after the final GitHub checks that fails or differs (`OperatorSettingsChanged`) | false |
| `repository_alias.refresh_failed` | a live alias edit was confirmed, but the follow-up plan failed (`detail.phase` is `after_edit`). Run a separate read-only plan; do not repeat the edit | false |
| `repository_move.unreadable` | a `--baseline` or `--candidate` file of `compare-repo-moves` (with or without `--rewrite-preflight`) cannot be read or is over 64 MiB. The remedy is to name a readable file of at most 64 MiB; `detail` has `source` (the flag), `error`, `limit` and `phase: replay`. Nothing else was read | false |
| `repository_move.comparison_refused` | `compare-repo-moves` could not compare the two inputs: one is not a reproducible alias capture or record, its alias evidence is refused, it has no evaluated graph, or a compared issue or the canonical home has no enrolled repository identity (`no verified repository identity was enrolled for ...`). The remedy is to provide verified alias captures with complete repository identity and supported planning evidence; `detail.phase` is `comparison`. No receipt line is printed | false |
| `repository_move.baseline_not_alias_intact` | `compare-repo-moves --rewrite-preflight` found that the baseline is no alias-intact capture, so a frontmatter rewrite would leave the comparison nothing to compare. `detail.reason` is `no_approved_alias` (the baseline approves no alias, or not the alias the planned settings approve; `detail.repositories` names each such historical name), `references_already_canonical` (the baseline's frontmatter already names a moved repository by its canonical name, so the rewrite has begun) or `no_historical_reference` (the baseline never names an approved moved repository). Nothing was read from GitHub | false |
| `repository_move.enrolment_missing` | `compare-repo-moves --rewrite-preflight` found a repository the baseline reaches that one side does not enrol, so the comparison would refuse for want of a verified identity. Each entry of `detail.repositories` names the `repository`, the `side` (`baseline` or `settings`) and the `missing` members: `enrolled_repositories` (the identity, as an enrolment or an approved alias's canonical name), `ordering` or `historical_ids`; an entry with another ID, or an ordering entry whose anchor differs from the baseline's, counts as missing | false |
| `repository_move.rewrite_preflight_refused` | `compare-repo-moves --rewrite-preflight` could not show the comparison would accept: `detail.reason` is `baseline_invalid` (not a reproducible alias capture or record), `baseline_incomplete` (its plan has no complete rank and batch), `settings_refused` (the planned settings would not verify against the baseline's repository bindings; `detail.refusal` is the alias refusal), `settings_home_differs` (the planned settings resolve another home than the baseline's; `detail.baseline` and `detail.settings` name both) or `settings_roots_differ` (their roots, respelt through the approvals with canonical names, differ from the baseline's; `detail.baseline` and `detail.settings` list both). Respelling the home or a root with its canonical name passes | false |
| `plan.reads_disabled` | `--offline` with no `--from-bundle` or `--from-record` | false |
| `graph.cycle`, `graph.unresolved_prerequisites` | the graph could not be ranked | false |
| `create.inventory_incomplete` | `create` with `--collect-inventory` or `--from-inventory` observed incomplete repository issue coverage (`detail.reasons` lists `ambiguous_redirect`, `page_failure`, `permission_denied`, `rate_limited`, `repeated_page`, `stale_observation`, or `truncated`) and withheld the approval preview without writing to GitHub | true on live `--collect-inventory` when every reason is transient (`page_failure`, `rate_limited`, `repeated_page`, or `stale_observation`); false otherwise and always false on `--from-inventory` |
| `create.inventory_read_only` | `--approve` was combined with `--collect-inventory` or `--from-inventory`; nothing was written | false |
| `create.inventory_capture_failed` | `--capture-inventory` could not create or write the new `taskalisk-create-inventory/1` file (`O_EXCL`, or a declared secret remained after scrubbing) | false |
| `create.inventory_unreadable`, `create.inventory_invalid` | the `--from-inventory` file could not be read as UTF-8 within 64 MiB, or was not a valid `taskalisk-create-inventory/1` bundle within schema bounds | false |
| `create.inventory_repo_mismatch` | the `--from-inventory` capture's `repository.requested` differed from `--repo` | false |

An error from a `gh` or `git` call carries `detail: {source, error, phase}`, where `phase` is
`edge_edit` (before or at the write), or `discovery`.

| Status | Meaning |
| --- | --- |
| 0 | the command succeeded |
| 2 | it failed and reported one or more `parley.error` lines |
| 3 | a usage error before the run began, or a schema file of the declaration that cannot be read (`startup.declaration_unreadable`): one `parley.startup.failed` line on stderr, nothing on stdout, no receipt |
| 4 | an output or receipt sink failed, a build artifact included (`artifact.unwritable`), or the `parley.startup.failed` line of a run that could not start could not be written or flushed to stderr |
| 1 | `doctor` produced an error finding or a strict warning, or `plan --explain` found no issue in scope |

1.x used 1 for "the graph or frontmatter is invalid" and 2 for "GitHub could not be read". Both are
now 2, because Parley reserves 2 for a reported error; the error code's namespace (`gh.`, `git.`
against the rest) and `retryable` carry the distinction instead. The old argparse usage error,
which printed text and exited 2, is now a startup failure, exit 3.

Arguments are validated before the bootstrap line, as Parley asks (spec 3.2; decided on
flyingrobots/parley#91 and #98): a flag that does not parse (an abbreviated flag such as `--from`
included: every flag must be spelled in full), flags that contradict each other (a mode flag
naming another command than the one given, such as `inventory --from-github`, included), a
`--root` or an edge that is not `owner/repo#N`, and a self-edge are startup failures, exit 3, with
no receipt, because a mistaken call did no work. Whatever needs GitHub to decide (a root outside
the scope, an untrusted child) is a command error with a receipt.

## Receipts, `inv` and `artifact_hash`

The Rust writer creates a receipt under `.parley/receipts/` and keeps the
newest 50. A receipt carries the redacted question, input digests, steps,
results, and the final status. The copied results can contain titles of
trusted issues, and for `create` with `--collect-inventory` or
`--from-inventory` also contain titles of all collected repository
issues—including untrusted issues—as inert data. Issue bodies are omitted from receipts. A captured observation
bundle can contain trusted issue bodies and lives alongside the receipt.

`artifact_hash` on the plan line is the SHA-256 of the canonical result document (keys sorted,
compact separators, a trailing newline), computed exactly as 1.x computed `meta.artifact_hash`; the
Rust renderer's hash differs from it in the cases the next paragraph lists. `inv` names the question
and its inputs; `artifact_hash` names the answer. The same `inv` with a different `artifact_hash`
means live context outside the declared inputs changed.

**The Rust renderer's `artifact_hash` (a permanent exception).** The Rust binary hashes the artifact
it emits: the result document in the 1.x shape, built from its own lines, written as Python's
`json.dumps` writes it (every character outside U+0020 to U+007E escaped, astral characters as
surrogate pairs). The schema requires the field, so it is always present. It can differ from historical Python
hashes when the documents differ. This includes frontmatter finding prose,
missing display input on replay, or a different order for excluded containers.
On the live Taskalisk backlog the two documents differed only by the order
of the six excluded containers (#32). An untrusted
issue or pull request is no exception: the core keeps the trust gate's reasons, and the renderer
words them as the Python does (#46). Otherwise it is a different, equally
deterministic hash of a different document. Compare `artifact_hash` values from one implementation
and profile only. The weighted profile hashes the weighted metrics and scores in its result.
The parity tests (`crates/taskalisk/tests/parity.rs`) assert equality where it holds and,
elsewhere, that the hash is 64 hexadecimal digits and the same on every run.

Where the specification records a difference from the Python
(`tests/fixtures/issue-dag/notes/python-differences.md`), the Rust binary follows the
specification, and the parity tests leave that corpus case and its `--python` twin out. For
example, a task that names the same not-planned prerequisite twice gives one `parent.not_planned`
finding in Rust and one per mention in 1.x (difference 10, a compatibility exception; corpus
`graph/g3-duplicate-not-planned-prerequisite`).

One difference is the renderer's own, not the specification's: when a run has both an unknown
prerequisite (X3) and a cycle (G4), the core reports every finding of both (F4, F5), but the 1.x
document, like the Python, which checks prerequisites before cycles, is `unresolved` with
`graph.unresolved_prerequisites` and names no cyclic node. Read the core's findings, not the
1.x document, for the cycle in such a run.

## Build artifacts

Every `plan` whose plan is `ok`, live or replayed, writes the compiled DAG
as five files into the run's own directory beside its receipt,
`.parley/receipts/<run>/` (flyingrobots/taskalisk#234). A plan that is not
`ok` writes none (doctrine 4). `edit` and `plan --explain` write none, and
their receipts declare none.

| File | Kind | Schema | Holds |
| --- | --- | --- | --- |
| `dag.json` | `graph` | `taskalisk.dag` 1.0.0 | the compiled graph as data: nodes with their state, declared, reduced, redundant and completed edges, waves, frontier, critical path, and each node's milestone |
| `dag.md` | `mermaid` | none | the status-coloured Mermaid diagram in a `mermaid` fence, then its legend: the same diagram as the `--emit-mermaid` line's `text` |
| `dag.dot` | `dot` | none | the same graph for Graphviz: a cluster per wave, each node with its state as `class` and that state's colours, dotted edges from completed prerequisites |
| `dag.html` | `html` | none | a self-contained page that draws the status diagram as an SVG with the vendored Pele 1.13.0, its nodes grouped by milestone, each linked to its issue; it holds `dag.json` whole in its data block and loads nothing (flyingrobots/taskalisk#236, see *The viewer*) |
| `manifest.json` | `manifest` | `taskalisk.artifact_manifest` 1.0.0 | the run, the plan's `artifact_hash`, the receipt's path, and each other file's kind, path, bytes and SHA-256; every path is relative to the manifest |

_Table 4. The build artifacts of a plan, in the order they are written._

Each file gets one `taskalisk.artifact` line, after the findings and
before any `rendering` line, with the file's `kind`, absolute `path`,
`bytes` and `sha256`. `plan --help` describes the line's schema and both
file schemas. The receipt head's `effects.writes` names the five files.

- **Where, and why there.** The files go where `--capture-bundle` writes its
  bundle. `.parley/.gitignore` keeps them out of git and is checked before
  every run (`startup.receipt_stageable`). Retention deletes them with their
  receipt (the newest 50 receipts of the tool are kept). Nothing else
  deletes them. To keep a run's artifacts, copy them out of
  `.parley/receipts/` first.
- **Computed once.** `dag.json` is the compiler's result as data: every
  field is copied from the result lines, and each node's `state` is the
  class the status-coloured diagram gives it. `dag.md` and `dag.dot` are
  drawn from `dag.json` alone, so they agree with it on nodes, edges and
  states. No renderer recomputes readiness, rank or the critical path,
  `dag.html` included: its script reads every state, link and group from
  its data block.
- **Order.** `nodes` lists the open nodes wave by wave in rank order, then
  the completed prerequisites by repository and number. A completed
  prerequisite has state `done` and null `title`, `url`, `status`, `wave`,
  `rank`, `opaque` and `untrusted`: the result names it and nothing more.
  `edges.declared` is the other three edge lists together.
- **Milestones.** Every node's `milestone` is null in 1.0.0: the compiler
  does not observe native milestones (decision 0009).
- **Titles.** A title in `dag.json` is display text from GitHub, held as
  data; escape it for the language you draw it in. An untrusted issue's is
  `(untrusted issue)` (threat model C3). `dag.dot` doubles every `\` and
  escapes every `"` in a label, after the folding and replacements the
  Mermaid label applies (C5).
- **Paths.** The `taskalisk.artifact` line's `path` is absolute and
  machine-local, as the receipt path is. Never copy it into tracked or
  published text (doctrine 7). The manifest holds relative paths only.
- **Determinism.** The same plan gives byte-identical `dag.json`, `dag.md`,
  `dag.dot` and `dag.html`; the manifest names the run, so its bytes are the run's.
- **Failure.** A file that cannot be written is `artifact.unwritable` on
  stderr and exit 4, never a silent skip. The files written before it stay,
  each with its line; the later ones are not attempted. The plan's result
  lines are complete.
- **Secrets.** A declared secret's value is redacted from the graph before
  any file is written, as from every line. The receipt step `wrote the plan's
  build artifacts` lists the JSON Pointers redacted.

### The viewer

`dag.html` (flyingrobots/taskalisk#236) is one file to open in a browser,
from `file://`, offline. Its code is `crates/taskalisk/src/artifacts/viewer.rs`
and the template beside it, `crates/taskalisk/src/artifacts/viewer/`.

- **Self-contained.** The page inlines Pele 1.13.0 (MIT;
  `crates/taskalisk/vendor/pele/`, its SHA-256 and its tarball's recorded in
  `RELEASE`, the full licence in `LICENSE` and in the page), its style, its
  script and a data block. A content security policy sets `default-src`,
  `connect-src`, `form-action` and `base-uri` to `'none'` and allows only
  the page's two inline scripts, by hash: the page makes no request, and a
  load it attempted would be refused. CI's provenance job compares the
  vendored file with the published release.
- **What it draws.** Pele draws `dag.md`'s status diagram, line for line
  (nodes, edges, links, classes), with the nodes regrouped: one group per
  repository and milestone, named `owner/repo: milestone`, one group named
  `No milestone`, and inside a group one per wave. A group draws no edge.
  While every `milestone` is null, every node is in `No milestone`.
- **The data block.** `<script type="application/json" id="dag-data">`
  holds `graph` (`dag.json` whole), `diagram` (the Mermaid text Pele
  draws), `groups` (each `key` and `label`), `nodes` (each node's `id`, its
  `key` in the diagram, `state`, canonical `url` and `group`), `legend` and
  `pele` (version and SHA-256). It is not a versioned schema: read
  `dag.json` instead.
- **Reading it.** Each node is a link to its issue,
  `https://github.com/OWNER/REPO/issues/N`, made from the issue reference
  and never from display metadata, opening in a new tab with
  `rel="noopener"`. Each state has a mark beside its colour, listed in the
  legend: done (grey, dashed), open frontier (green), work in progress
  with a draft pull request (blue), active (teal), in review (purple),
  blocked (dark grey), parked or deferred (yellow). The page follows the
  reader's light or dark theme; its legend text meets WCAG AA contrast in
  both. Drag or the arrow keys pan, the wheel or `+` and `-` zoom, `0` or
  *Fit all* fits the diagram; Tab moves from issue to issue.
- **Filters.** Four toggle buttons (flyingrobots/taskalisk#238), All, Open
  Frontier, Closed Issues and Critical Path, light `graph.frontier`, the
  `graph.nodes` whose `state` is `done`, or `graph.critical_path`, and dim
  the rest without moving a node. They combine with a search's chosen
  network (flyingrobots/taskalisk#237).
- **Titles.** No title reaches the markup. In the data block, `<`, `>`,
  `&` and the line separators are `\u` escapes; in the diagram, labels are
  the status diagram's (C5), which Pele escapes again as SVG text. The
  script sets text as text or attribute values only.

## Human output and discovery

`--human` prints a ranked table, batch, and findings, then the path of each
build artifact (`artifact graph: PATH`). A run that succeeds ends with
`run RUN; receipt at PATH`, so a reader can match what was printed to its
receipt. The receipt still uses JSON Lines. A command's `--help` describes
the command and its result and error schemas.

## Secrets and paths

`GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN` and `GITHUB_ENTERPRISE_TOKEN`, every token
variable `gh help environment` names, are declared secrets: their values are
replaced by `[redacted]` in every line and in the receipt, and the receipt head names which were
set. The GitHub adapter also scrubs credential-bearing URL userinfo and
common secret parameters in `gh` diagnostics. For example, it redacts
values for `token`, `key`, and `password` where it recognizes them.
GitHub and Git command diagnostics replace the home directory with `~`.
The bootstrap and end records use absolute receipt paths.

## Implementation details

`crates/taskalisk` builds a binary, `taskalisk`, whose `plan` command writes this contract
(flyingrobots/taskalisk#31). It is named as the tool is named: the receipts of both
implementations say `tool: taskalisk`, because they are one tool under one contract and the binary
replaces the script at the cutover (#32); `v` is the crate's version, so a receipt says which one
ran. The envelope is a port of the vendored writer's, not a call to it, and keeps its rules:
the bootstrap line, one sequence across the streams and the receipt, the receipt under
`.parley/receipts/` of the working directory, `inv` over the declared input `github:issues`, the
`gh` token variables redacted, sidecars past 65,536 bytes, retention of 50 receipts, `--human`. A command’s own retention pass preserves receipts needed to resolve its explicitly selected input, including symlink targets. It prunes other eligible receipts. If it cannot resolve the input path, it defers pruning.
Every line is written with its keys in sorted order, the envelope's included.

The CLI integration tests cover these behaviors:

- **Commands and flags.** The command table above lists the supported commands. `--repo`, `--root`, `--sem-capacity`, `--trust`,
  `--trust-owner`, `--trust-repo`, `--trust-codeowners`, `--from-github`, `--human` and `--help`
  are accepted, with the binary's own `--capture-bundle`, `--from-bundle`, `--from-record` and
  `--offline` for `plan` (see *Capture and replay*). A live plan accepts `--profile`
  (see *Estimated critical path*) and `--explain OWNER/REPO#N`. Plan also accepts
  `--emit-roadmap` and `--emit-mermaid` (see *Views* below). The `edit` command
  accepts `--add-edge`, `--remove-edge`, and `--profile` (versions two through four).
  The former `--reason` option is removed. Unsupported options such as `--dry-run` and
  `--compare-relationships` produce `startup.arguments_invalid` and exit 3. A
  flag's value may follow `=`. `--help` describes `plan` with the schemas of the lines
  it writes and of `parley.error` and `parley.startup.failed` (copies of the writer's, held equal
  by `tests/test_binary_schemas.py`).
- **Frontmatter messages.** A frontmatter finding's message is the core's fixed text (see
  `artifact_hash` above). Every line validates against its schema; an `issue.untrusted` or
  `pull_request.untrusted` finding carries the trust gate's reasons and message as the Python
  words them (#46).
- **The receipt.** The steps are fewer: the home repository, the branches, the pull requests,
  `observed N issue(s)`, the evaluation record and retention, and no step per trust decision. In
  the observed list a body that was not read (an untrusted author's, a pull request's) has a null
  `body_sha256`, so `inv` differs from the Python's for the same backlog.
- **The evaluation record.** Every plan the core answers (a plan, an invalid graph, an incomplete
  read, a rejected root) records its `taskalisk-evaluation/1` record, from
  `issue-dag-bundle::unretained`, as the receipt step `recorded the evaluation
  (taskalisk-evaluation/1)`, in `detail.record`. Without `--capture-bundle` the observation bundle
  is not retained, so the record's `observations` and `not_observed` are unavailable and its
  replay is unavailable. The record holds no issue body or title. With `--capture-bundle` the
  retained record is written beside the receipt instead (it holds the bundle, and so issue
  bodies, which a receipt never does), and the receipt step `captured the observation bundle and
  its evaluation record` names both files.
- **Capture and replay** (flyingrobots/taskalisk#59). The Python has no equivalent.
  - `--capture-bundle` (off by default) writes, into the run's own directory beside its receipt,
    `.parley/receipts/<run>/bundle.json`, an observation bundle holding every slot the
    `gh` adapter read. The default profile writes `taskalisk-repository-pulls-observations/1`.
    The published profile writes `issue-dag-observations/1`. The weighted profile writes
    `taskalisk-weighted-observations/1`. Capture also writes
    `.parley/receipts/<run>/evaluation.json`, the run's
    `taskalisk-evaluation/1` record made by `issue-dag-bundle::evaluate`, which retains that
    bundle. They are where sidecars go: under `.parley/.gitignore` (`*`), created new
    (`O_EXCL`), and deleted with their receipt by retention. They hold every read issue's body
    and the trust observations (authors, associations, permissions, pull requests); a bundle
    holds no title, URL, label or branch (bundle rule OB12). Every declared secret's value is
    redacted from both before they are written, and the step lists the JSON Pointers redacted; a
    value the redaction cannot reach (an object key) refuses the capture,
    `bundle.capture_failed`. The step records each file's path relative to
    `.parley/receipts/`, its SHA-256 and its size.
  - `--from-bundle FILE` plans from a bundle, and `--from-record FILE` from an evaluation
    record, which it first replays through `issue-dag-bundle::replay` (decision D14): the record
    must retain its bundle and plan to the result it records, or the run is
    `evaluation.unavailable` or `evaluation.differs`, exit 2, with no plan. Either reads no `gh`
    and no `git`: the bundle answers through a recorded forge, `effects.network` is false, and
    the file is the declared input (role `observations`), so `inv` covers it. The flags a
    bundle answers (`--profile`, `--repo`, `--root`, `--sem-capacity`, the trust flags, `--from-github`,
    `--capture-bundle`) are refused with them, exit 3. A slot the bundle does not hold is
    `bundle.incomplete` (OB5), and one it records as unavailable `observation.unavailable` (or
    `issue.not_found` when it records a cause), exit 2: never read as empty. A file larger than
    64 MiB (67,108,864 bytes) is refused unread, `bundle.unreadable` or `evaluation.unreadable`
    with `detail.limit`, rather than read whole into memory; a thousand-issue bundle is a few
    megabytes. The plan's decisions
    are the captured run's; its display is not, because a bundle records none: each issue's
    title is `(title not recorded in the bundle)`, its URL null and its recoverable branches
    empty, so `artifact_hash` differs from the live run's.
  - `--offline` disables the `gh` and `git` reads. With `--from-bundle` or `--from-record` it
    changes nothing; without them the run is `plan.reads_disabled`, exit 2.
  - `tests/fixtures/bundles/flyingrobots-taskalisk.bundle.json` is a bundle of this repository
    captured this way, read-only, with the result it planned to beside it; the suite replans
    from it offline.
- **Views** (flyingrobots/taskalisk#68). `--emit-roadmap` and `--emit-mermaid` (one of them;
  both together is exit 3) write one `taskalisk.rendering` line after every other result, only
  for a plan that is `ok`, live or replayed. A live run's receipt records which in
  `resolved.options.emit`. A replay's `resolved` holds the question alone and has no `options`:
  its receipt records the view in `argv` and in its copy of the line. They are
  rendered by `crates/taskalisk/src/views.rs`, which does no I/O.
  - The binary writes the line at version 1.1.0, whose schema is
    `skills/taskalisk/schemas/taskalisk.rendering.v1.1.0.schema.json`. The Python writes 1.0.0,
    which release 2.0.0 shipped and which is kept as shipped (decision 0002: a change after
    the first release is a new version; `tests/test_binary_schemas.py` holds the digest of each
    released schema). 1.1.0 adds the optional `legend`, and its `format: "mermaid"` is the
    status-coloured flowchart, not the plain one. A reader selects by `_schema.version`.
  - `--emit-roadmap` writes the Python's ROADMAP block. Its artifact hash is the Rust
    document's (see `artifact_hash` above).
  - `--emit-mermaid` uses `blocked` for a deferred task under `issue-dag-planning/3`, even when it has an admitted linked PR. Otherwise an admitted PR ready for review gives the node `review`, and all-draft admitted PRs give it `wip`. Without an admitted PR, declared active and parked work uses `active` and `parked`. These four styles remain visible while a task has open prerequisites. For the remaining nodes, `blocked` covers explicitly blocked tasks, opaque nodes, and waiting tasks. `open` is unclaimed ready work, and dashed `done` nodes with dotted edges represent completed prerequisites. Node keys encode the issue ID, and status labels clip long titles at a word boundary, keeping at least 70 characters where clipping applies. Mermaid viewers that enable node interaction follow the canonical GitHub issue link. Whole words can extend past the preferred 96-character clipping window. If the viewer rejects a large diagram, use `--root` to render a smaller scope. Paste the `legend` field below the diagram.
  - A Mermaid label also turns `{` and `}` into parentheses and drops control and
    bidirectional characters (threat model C5); the Python keeps them. A title in the ROADMAP
    block also has each backtick escaped (`` \` ``), so it cannot pair with the fence of a
    resource key's code span; the Python leaves it, and the key can then leave its span. The
    plain flowchart and
    the ROADMAP block are otherwise the Python's byte for byte on every captured fixture
    (`crates/taskalisk/tests/views.rs`), and the coloured one is held by golden files in
    `tests/fixtures/render/views/rust/`.
  - `--human` prints the view as written, each line made safe, then the legend.
  - No view shows the title of an untrusted issue: its node reads `(untrusted issue)` (threat
    model C3; `no_view_shows_the_title_of_an_untrusted_issue` in `crates/taskalisk/tests/cli.rs`).
- **Refused where the Python relocates.** The binary has no state-directory fallback; each case is
  a startup failure, exit 3, with no receipt. A `.parley` that cannot be written is
  `startup.receipt_unwritable`. A receipt path that would carry a declared secret's value (the
  working directory's path holds it) is `startup.secret_in_path`. A `.parley/.gitignore` that
  would let `git add` stage a receipt is `startup.receipt_stageable`: one with no line `*`, or a
  line the writer's rule cannot rule out, a negation that can match `receipts` or a line holding
  a NUL byte (the Python writer's `_negation_reaches_receipts`, ported rule for rule, so
  `!.gitignore` is accepted). The file is the user's and is left alone; the binary creates it,
  holding `*`, only when it is absent, written to a temporary name and linked into place so a
  concurrent first run never reads it empty. A run id is judged by the whole receipt path it
  composes, `.parley/receipts/<run>.jsonl`, so a secret that spans the directory, the id and the
  suffix counts: an id whose path carries a declared secret is drawn again up to 16 times, then
  the run is `startup.secret_in_path`, before anything is created or printed. The `run` of every
  `parley.startup.failed` line is drawn the same way, but since that line names no receipt path,
  the id alone is judged: it holds no declared secret. When every candidate carries one, it is a
  26-character id built without the ULID's time prefix that holds no declared secret, or
  `[redacted]` when the secrets cover every printable character (flyingrobots/taskalisk#320).
- **Redaction.** A declared secret's value is replaced by `[redacted]` in every string of every
  line, `resolved` included: the head records the argument indexes, the JSON Pointers into
  `resolved` and the variable names in `redacted`, and `inv` is computed over the redacted
  `resolved`, as the Python writer does. A secret inside an object key is not redacted.
  The input descriptors are redacted too: `redacted.inputs` lists the indexes of the inputs
  whose path or role carried a value, and `inv` is computed over the redacted descriptors. The
  head's `effects` are scrubbed, and each replaced effect gets a `parley.redaction` line whose
  `in` is the head's `seq`. In the head and `parley.receipt.inputs`, the strings under `sha256`,
  `inv`, `tool`, `v`, `name`, `id`, `version`, `code`, `op` and `error` are kept as written.
  Values are replaced longest first.
- **A reference that resolves to nothing.** When the core records why a read found nothing
  (bundle rule OB17), the run's `parley.error` is `issue.not_found`, with `detail.rule` the
  profile rule (`D11` no such owner, `D12` no such repository, `D13` no such number),
  `detail.not_found` the cause (`owner`, `repository` or `number`) and `detail.reference` the
  reference whose lookup recorded the cause, as the core reports it, never parsed out of the
  reason; exit 2. For `repository` the problem says that a private repository the token cannot
  see looks the same as a missing one. `plan`, a replay and `edit` print the same problem. The
  core's catalogued codes (`profile.D11` and the rest) are not used as error codes, because a
  `parley.error` code is lower case. Without a recorded cause it is `gh.response_invalid`.
- **Symlinks are followed**, as the Python writer follows them: `.parley`, `receipts/` and `--repo`
  may be links. Every file the binary writes is created new (`O_EXCL`), so it never overwrites a
  file a link points at.
- **Not ported from the writer.** The capture of stray output, `--dry-run` and `--schema`.
- **The edge edit** (flyingrobots/taskalisk#1; the edge-edit contract,
  `tests/fixtures/issue-dag/contracts/edge-edit.md`). Tested in `crates/taskalisk/tests/edit.rs`.
  The binary never writes first. In order: the scope, the child's admission and its task
  document, the rewrite of its `.blocked_by` line; when the body changes, the plan with the edit
  compiled in memory against the plan without it, the child among the seeds even when `--root`
  does not reach it; the writer (`gh api user`) admitted under the same trust policy; a final
  reread of the child through a fresh read, refused on a changed address, body or editor
  admission; then one `PATCH`. A failed lookup at any step is reported before any write (phase
  `edge_edit`). A no-op writes nothing and asks for no writer. Removing a reference outside the
  scope is allowed, and that parent is never read. Only the plan with the edit must be complete
  (E6): removing a reference to an issue that does not exist is allowed when the plan with the
  edit is complete, though the plan without the edit is incomplete. An incomplete plan has no
  findings to compare with, so the binary works out which errors are already there. A removal
  is never refused for a cycle (E6a). An error on another issue, or one of the child about
  another reference, is already there and does not refuse the removal. Three kinds of error are
  not shown to be already there: one on the removed parent or about it, one in the child's own
  document, and the finding that a transferred `--root` receives about itself when no issue in
  the plan names it (`profile.D5`). Of these, only the last is known to occur. The edit is then refused as `edge.graph_invalid`
  with `detail.compared: false`; the problem says that the findings could not be compared, not
  that the edit brings them. An add through an incomplete plan is refused as incomplete,
  because the plan with the edit is incomplete too. A failed `PATCH` is `gh.mutation_failed` with
  `detail.write_outcome: unknown`: never retried, never undone. `edge_edit` has no `rolled_back`.
  The plan that follows is the run's plan over the validated proposal, not a new read of GitHub.
  **The check is optimistic** (E8): GitHub documents no conditional update of an issue, so an
  edit to the child made between the final reread and the `PATCH` can be lost, and an edit to
  another issue after the checks can make the graph cyclic or invalid; the next plan reports it.
- **Exit status of an edit.** This contract reserves 1 (see the status table) and gives 2 to
  every reported error; the code carries the distinction. As flyingrobots/taskalisk#1 asks, a
  conflict exits 2 with `edge.conflict`, which names the issue in `problem` and `detail.child`,
  and a lookup failure exits 2 with a `gh.` code or `issue.not_found`.
- **An applied edit can exit 2.** Exit status alone does not tell an applied write from a
  refusal. The plan follows the write. When the backlog already had an error that the edit did
  not introduce (E6 allows such an edit), such as `graph.cycle` or `frontmatter.invalid`, the run
  writes the body, prints `edge_edit`, reports that error and exits 2. The one exception is the
  refusal with `detail.compared: false` described under the edge edit above. The error line does not
  mention the write. The `edge_edit` line on stdout is the signal. With `changed: true` the body
  was written. With `changed: false` the edit was a no-op and nothing was written. With no
  `edge_edit` line the edit was refused and nothing was written, with two exceptions. One is
  `gh.mutation_failed`, where the outcome is unknown. The other is exit 4, where the output was
  lost: the run does not stop before the `PATCH` when nothing reads its stdout, so the body may
  have been written with no line and no error. After exit 4, read the issue. Running the same edit again after an applied write is a no-op.
- **`doctor`** (flyingrobots/taskalisk#49), described below. The Python has no equivalent.

### `doctor`

`taskalisk --help`, with no command, lists `doctor` after `plan`.
`taskalisk doctor --help` describes its options and result schemas.

`taskalisk doctor` reads from GitHub and prints findings for the open issues of the current
repository. Use `--repo OWNER/NAME` to select another repository and repeat `--root OWNER/REPO#N`
to seed discovery from specific issues. Live roots must belong to the selected repository owner. For roots from another owner, run `doctor` separately with `--repo OWNER/NAME`. A failed GitHub read ends the run with status 2 and no diagnostic summary.

Live diagnostics use `issue-dag-planning/2` by default. Select `--profile issue-dag-planning/3` or `--profile issue-dag-planning/4` to diagnose a mixed-format backlog. Body checks and native relationship checks apply to a document after the selected profile admits its format and frontmatter.

`taskalisk doctor --bundle FILE` reads a recorded observation bundle through a recorded
forge and uses its recorded planning profile. It accepts `issue-dag-observations/1`, `taskalisk-weighted-observations/1`, `taskalisk-repository-pulls-observations/1`, and `taskalisk-mixed-format-observations/1`. This mode runs without `gh` or `git`, declares `effects.network` as false, and uses the file as its `observations` input. Supply either `--bundle FILE` or live discovery options.
Both modes accept `--strict`, `--json`, `--human`, and `--help`. JSON lines are the default and
`--json` conflicts with `--human`.

The summary uses schema 1.0.0. The minimum schema for a subject line is 1.0.0 by default and 1.1.0 with `--relationships`. Each line uses the highest version its findings require. These include 1.2.0 for `format.V13`, 1.3.0 for `format.L5`, 1.4.0 for `taskalisk.outcome-empty` and 1.5.0 for `taskalisk.estimate-too-large`. The schemas live under `skills/taskalisk/schemas/`.

| `_schema.id` | `event` | One line per |
| --- | --- | --- |
| `taskalisk.doctor` | `doctor` | run (first): the home repository, the plan's `outcome` (`planned`, `invalid` or `incomplete`), the `errors` and `warnings` counted over every finding, `strict`, and `ok` |
| `taskalisk.doctor.issue` | `doctor.issue` | subject: an issue or pull request, in the order of its reference, then (`subject` null) the plan as a whole; its `findings`, sorted by code, then the reference they concern |
| `taskalisk.doctor.issue_transfers` | `doctor.issue_transfers` | completed diagnosis with `--issue-transfers`, after the subject lines |

A finding carries its `code`, an entry of `issue-dag-core`'s catalogue `CODES`
(`docs/topics/findings/README.md`, which the schema's enum equals), the catalogue's `severity`, its
`family`, the diagnostic `message`, `concerns` when its rule has one, and a `detail` of what its check
measured. The families are `document` and `profile` (the run's own findings), `cause` (the part of
a reference that resolves to nothing, D11 to D13, for an incomplete run; its detail holds the
reason the bundle records), `body` (body warnings of each open issue the run admitted), `shape`, `plan` and `trust`. The native audit also uses the `relationship` family. Title checks are outside the coverage of both doctor modes. An untrusted issue's body
is never judged. Nor is a closed issue's, a pull request's, or the body recorded under a
transferred reference, which the run did not admit. No line carries a title or a line of a body.

An incomplete bundle run prints its cause finding. The finding's subject is the
reference whose lookup recorded the cause, as the run reports it (flyingrobots/taskalisk#51). It
is always a reference the run read. When several slots the run read record the same reason and
cause, it is the least of those references. For `profile.D12` the message says that a private
repository the token cannot see looks the same as a missing one.

`doctor` changes no issue and no file of the repository. Like `plan`, it writes its receipt under
`.parley/receipts/` in the working directory and keeps the newest 50 receipts there. It deletes
older receipts with their sidecar files, a captured `bundle.json` included. To diagnose a bundle
again later, copy it out of `.parley/receipts/` first. `--human` prints the summary,
then each subject and its findings indented under it, every GitHub-sourced string escaped as
`plan --human` escapes it.

| Status | Meaning |
| --- | --- |
| 0 | no error finding, and under `--strict` no warning finding |
| 1 | an error finding, or under `--strict` a warning finding; the `end` line's `status` is 1 |
| 2 | a reported `parley.error` and no diagnostic summary. A live GitHub read failed, or the bundle cannot be read or is over 64 MiB (`bundle.unreadable`), is not a bundle (`bundle.invalid`), is incomplete evidence (`bundle.incomplete`), records a needed observation as unavailable with no cause (`observation.unavailable`), or holds rejected run parameters (`root.out_of_scope` and the rest) |
| 3, 4 | as for `plan` |

A reference that resolves to nothing produces a `profile.D11`, `D12`, or
`D13` finding with `doctor --bundle`, exit 1. Live `doctor` and `plan` report
`issue.not_found`, exit 2.

### Project estimate limits

Run `taskalisk doctor --require-size-below 8` to check that each open task has an estimate of fewer than eight hours. The same option works with `--bundle FILE`. It checks the diagnosed graph, including blocked tasks, and skips containers, closed tasks and opaque nodes. The planning profile stays unchanged.

By default, `.size_hours` is optional. A missing estimate already draws one [`taskalisk.estimate-missing`](../findings/README.md#taskaliskestimate-missing) warning. The format warns above eight hours (`format.V10`). With a limit of eight, seven hours passes and both eight and nine hours draw one [`taskalisk.estimate-too-large`](../findings/README.md#taskaliskestimate-too-large) warning each. This warning replaces `format.V10` only when both apply to the same task.

Supply `--require-size-below HOURS` once with a whole number from 1 through 4294967295. Invalid limits and combinations with `--repository-moves` produce a usage error (exit 3). Add `--strict` to exit 1 on any warning, including those unrelated to sizing.

### Individual issue transfers

Use `taskalisk doctor --issue-transfers --repo OWNER/NAME` to preview
frontmatter repairs after an issue moves. Use `--bundle FILE` instead of
`--repo OWNER/NAME` for a saved run. Both forms reuse ordinary doctor
observations. They make no additional requests, grant no trust and change
no issues. Run `--relationships` and `--repository-moves` separately.

The [preview result](../../../skills/taskalisk/schemas/taskalisk.doctor.issue_transfers.schema.json)
groups `transfers` by the requested `source` and observed `destination`.
Each entry in `changes` gives the document's `issue`, the `field`, the
`original` spelling and the `proposed` reference. For example, when the
lookup of `o/r#7` returns `o/s#70`, a container's `.children` entry
`O/R#7` and a task's `.blocked_by` entry `o/r#7` both propose `o/s#70`.
The destination's own `.id` qualifies only if the lookup points to that
document. A mismatched `.id` alone cannot establish a transfer.

Review `unresolved` for locations without a proposal. The `reason` identifies
a missing witness (`unwitnessed`), a chain, shared destination or conflicting
pull request (`ambiguous_destination`), an `out_of_scope` or
`untrusted_destination` result, or a change that would name the wrong
document, create a self-reference or duplicate, or name a known container
as a prerequisite (`address_conflict`).

Coverage is limited to visited, trusted open documents whose frontmatter
passes the selected format checks apart from a mismatched self ID. An
incomplete run has no preview. Findings and exit status stay the same.
A transfer can yield a proposed repair without `profile.D5`. For example,
a lookup seeded only by the home listing can establish a new address while
the destination's stale self ID produces `profile.X1`. For a
whole repository move, use [repository move diagnostics](#repository-move-diagnostics).

### Native GitHub relationships

`taskalisk doctor --relationships` compares validated `.blocked_by` and
`.children` declarations with GitHub’s visible blocked-by and sub-issue
lists. It compares each admitted open issue whose frontmatter is valid
and in discovery scope. Related references keep their repository IDs
and are compared as links without following them into other repositories.

Each difference is one `taskalisk.relationship-drift` warning. Its subject
owns the link, `concerns` names the related issue, and `detail` identifies
`kind` (`blocked_by` or `sub_issues`) and `side` (`frontmatter` or `github`).
Duplicates in a declaration represent a single comparison link. Warnings
contribute to the normal summary and `--strict` exit status.

The flag performs live reads only and cannot be combined with `--bundle`.
Both native lists must be read successfully. A failed read, malformed page
or duplicate result across pages exits 2 before emitting a diagnosis.
When a result appears twice while paginating, the error is retryable.
The receipt identifies the comparison input separately from the ordinary
issue observations. The minimum `doctor.issue` schema is 1.1.0 for this mode
and 1.0.0 for ordinary diagnostics. Findings can require a later schema.
Ordinary diagnostics make no relationship requests.

## Conformance

The Rust workspace checks live-mode CLI behavior against the fake GitHub,
the pinned issue-dag corpus and saved Python reference output. The CLI
tests check emitted lines with the independent Parley validator in
`tests/vendor/parley/`. Historical protocol captures are in `tests/fixtures/doctor/`.

### Repository move diagnostics

Use `doctor --repository-moves` to record GitHub repository IDs before a rename or transfer and compare the same names afterward. Provide a trusted `plan --capture-bundle` observation bundle to locate affected issue fields.

```sh
taskalisk doctor --repo flyingrobots/taskalisk --repository-moves --bundle bundle.json > repository-baseline.jsonl
taskalisk doctor --repo flyingrobots/taskalisk --repository-moves --bundle bundle.json --repository-baseline repository-baseline.jsonl
```

_Listing. Capture and compare repository identities. Use the bundle from a plan run before the move and keep the original baseline._

Supply the historical home repository explicitly during comparison. The home owner defines the initial metadata read scope. Repeat `--trust-repo OWNER/NAME` to check specific repositories, including repositories outside the home owner. The diagnostic reads only live repository metadata. It gets issue locations from the captured graph, including reached and trusted closed prerequisites and container members. The captured graph carries no authority to broaden the live metadata scope.

The `taskalisk.doctor.repositories` result reports `unchanged`, `verified_move`, `missing_baseline`, `old_name_reused`, `ambiguous_absence`, `unavailable`, or `out_of_scope` for each name. `verified_move` means the new observed address has the numeric ID recorded at the historical name. A comparison with no baseline ID for a name reports `missing_baseline` even if the live address still matches. GitHub can use the same HTTP 404 response for missing and inaccessible repositories, so a 404 remains ambiguous.

A successful report exits 0 even when individual identities are unresolved. `discovery_complete` means the recorded plan reached its roots and references within the capture’s read scope. It excludes locations beyond that scope. The `discovery` field distinguishes an evaluated capture from a missing capture or one with incomplete issue observations. Partial captures retain locations from bodies whose recorded author and editors can be admitted. Linked PR observations have no bearing on issue location coverage. A malformed baseline or bundle exits 2 before making GitHub requests. Save a trusted pre-move JSON Lines baseline. The `--human` view displays affected fields for reading. The report changes no issue bodies, planning identities, or execution authority.

### Verified repository aliases preview

The internal core API `plan_with_repository_aliases` evaluates the `taskalisk/verified-repository-aliases-preview/1` profile. It inherits V4 planning semantics, including home-only open pull request inventory. [ADR 0016](../../adr/0016-transparent-repository-moves.md)

1. Provide direct alias approvals, trusted historical repository IDs, separate destination approvals, and fresh bindings for both requested names within the current read scope. Specify the current repository names and IDs enrolled for stable ordering, along with their verified baseline names. Alias approvals enroll their canonical destinations automatically. Only intentionally unenrolled repositories use their current names for order ties.
2. Configure both home inventories of the supplied `RepositoryAliasForge` for the verified canonical home. Expose the forge’s configured home through `home_binding`, including its direct observed repository ID when the home is enrolled. Before reading either inventory, the planner checks the resolved home’s scope and compares its name and enrolled ID against that binding.
3. Handle `AliasRefusal` before examining `AliasedPlan.outcome`. An outer `Ok` can still contain a rejected, incomplete, or invalid outcome. Use `AliasedPlan.ranking` and `AliasedPlan.batch` as the preview outputs when available.

The planner resolves the home, roots, and frontmatter references to canonical addresses, collapses mixed spellings, and retains authored field values and source line spans. Reused names, changed destinations, ambiguous evidence, conflicting declarations, and unverified ordering enrollment stop evaluation. Existing profiles retain their evaluation rules. Live edits and the read-only destination policy check are described below. Worker launch and resume remain unavailable under this profile.

The GitHub adapter’s internal `GhForge::plan_verified_aliases` entry point reads fresh GitHub.com bindings for approved names within an explicit metadata scope. It binds inventory reads to the verified canonical home. If GitHub returns a different binding or cannot verify a linked PR, the adapter stops the compile. For linked PRs, the alias preview checks the listed node ID against the PR details and verifies the base and head repository identities. Legacy planning retains its existing inventory behavior.

`GhForge::recheck_live_aliases` compares the original plan’s bindings against fresh GitHub metadata under the current operator’s scope and approvals. This check covers identity and planning settings. The internal `GhForge::check_alias_effect` and `recheck_alias_effect` checks also compare the authenticated actor, the actor’s current destination permission, the current canonical task, and its observed body. They require separate operator effect scope.

Both issue edits and dispatch checks observe the active rules on the destination’s `main` branch, verify that the active rules match their ruleset details, and refuse unavailable or changed policy. Both checks require access to each active ruleset’s bypass list. GitHub can withhold that list from an actor who has permission to edit issues but lacks write access to the ruleset. A withheld list leaves policy unverified and Taskalisk refuses the effect. [GitHub ruleset API](https://docs.github.com/en/rest/repos/rules#get-a-repository-ruleset)

The checks pin contents reads to one `main` commit. If CODEOWNERS is unavailable at its supported locations, the checks verify contents access before treating the file as absent. Dispatch additionally requires rules for signed commits and pull requests, CODEOWNERS review when applicable, and an empty bypass list for each required protection. The runtime still verifies the scoped credential and current claim before launch.

The GitHub adapter can prepare and apply an edge edit using the same verified alias plan. It checks the original and proposed graphs, preserves the authored `.id`, and rechecks the proposed edit and live authority before replacing the issue body by its GitHub node ID. This preview write requires an open child and complete, valid graphs. GitHub provides no conditional issue-body update. If the final request returns an uncertain result, inspect the issue before taking another action. The adapter sends the mutation once.

### Run the live alias preview

Use `taskalisk plan --alias-settings FILE --capture-bundle` to read GitHub and retain the plan for replay. Use `taskalisk edit --alias-settings FILE --add-edge 'old/widgets#12->new/widgets#17'` to validate and apply an approved dependency edit. The `--remove-edge` form takes the same address syntax. Taskalisk reloads the settings file after the final GitHub checks and before applying a changed edit. If a confirmed edit is followed by a failed refresh, run a separate read-only plan. Supply the file explicitly from a trusted operator-controlled location.

```json
{
  "settings": "taskalisk-repository-alias-settings/1",
  "profile": "taskalisk/verified-repository-aliases-preview/1",
  "parameters": {
    "home": "old/widgets",
    "roots": [],
    "read_scope": {"owners": [], "repositories": ["new/widgets"]},
    "trust": {"policy": "taskalisk/threat-model", "logins": [], "codeowners": false},
    "capacities": {}
  },
  "metadata_scope": {"owners": [], "repositories": ["old/widgets", "new/widgets"]},
  "effect_scope": {"owners": [], "repositories": []},
  "alias_evidence": {
    "approvals": [{"historical": "old/widgets", "canonical": "new/widgets", "id": 123456}],
    "historical_ids": {"old/widgets": 123456},
    "approved_destinations": ["new/widgets"],
    "enrolled_repositories": {},
    "ordering": {"123456": "old/widgets"}
  }
}
```

Use the numeric ID and historical name from a verified pre-move observation. Set `effect_scope.repositories` to include the canonical repository only when the operator authorizes the edit. The read-only destination check (`--check-alias-destination`) also needs the canonical repository in `effect_scope`; without it, the check refuses with `outside_effect_scope`. The settings file controls roots and trust for this run. Legacy flags for roots, trust, capacities, replay and planning profile cannot override the file. Taskalisk obtains live bindings from GitHub. Use a retained bundle or evaluation record with the offline replay commands.

### Check live destination policy

Run `taskalisk plan --alias-settings FILE --check-alias-destination 'new/widgets#17' --capture-bundle` with the current canonical issue address. The issue must be in the proposed batch. The command verifies the repository identity, actor, execution scope and current rules on `main`, then rechecks for changes in the graph, rank, batch and destination authority. For a move comparison, use the bundle captured by this same run. A refusal exits with status 2. The plan and any completed capture remain available for comparison and replay.

The `taskalisk.repository_alias_destination` result records the target and policy verdict. The command performs GitHub reads only. The executor still needs a current claim, the approved runtime and fresh admission at launch. [Result schema](../../../skills/taskalisk/schemas/taskalisk.repository_alias_destination.schema.json)

### Settle claims before a repository move

Pause dispatch for the affected scope before cutover. Drain or explicitly settle every claim under its existing task key. Reconcile in-flight effects before releasing ownership. The alias profile can interpret historical issue addresses and produce a proposed batch. It leaves worker launch and resume unavailable. After cutover, an alias-aware executor must verify fresh destination preflight and the exact current acquisition and deadline before any launch or publication. A stale acquisition stays stale after a name resolves. The destination check accepts only the canonical address of a task in the proposed batch, so a historical address refuses with `ineligible_target` even when both names are in effect scope. For a coordinated lease, whose task identity is the repository and issue database IDs, the claim authority refuses an operation whose observed canonical address differs from the requested one (`canonical_address_changed`). A local lease is keyed by the issue address itself (ADR 0015 D2), so a request under the other address names a different task. A renewal or release under the other address is refused: with the reason `scope_or_task_changed`, or, finding no lease under that key, with the outcome `superseded`. An acquisition under the canonical address against a local store that holds the lease under the historical key is not refused: it finds no lease under its own key and can acquire, which is why claims must be drained before cutover. The alias profile has no launch or resume path, so resuming a claim through an alias is unavailable, not refused by a check. The end-to-end refusal of a stale resume belongs to [flyingrobots/taskalisk#15](https://github.com/flyingrobots/taskalisk/issues/15). [ADR 0015](../../decisions/0015-task-claiming.md) · [ADR 0016](../../adr/0016-transparent-repository-moves.md)

### Preflight a frontmatter rewrite

After a move, the issues still name the moved repository by its historical name, and the approved alias resolves it. Rewriting that frontmatter to the canonical name is an issue write, and it has an order: approve the alias, capture an alias-intact baseline from the unchanged frontmatter, and only then rewrite. A rewrite made first leaves `compare-repo-moves` nothing to compare, and a reached repository that either side does not enrol makes the comparison refuse after the writes (flyingrobots/taskalisk#214). Run the offline preflight before the first write:

```sh
taskalisk compare-repo-moves --rewrite-preflight --baseline candidate.json --alias-settings settings-after-rewrite.json
```

_Listing. Check the baseline and the planned settings before any frontmatter rewrite. `candidate.json` is the step 7 capture of the [rehearsal procedure](repository-move-rehearsal.md); the settings are those the rewritten graph will be planned with._

The command reads the two files and nothing else: no GitHub or Git call. It exits 0 with one `taskalisk.repository_rewrite_preflight` result (`verdict: ready`, `rewrite_may_proceed: true`, `comparison_would_accept: true`) only when the baseline is alias-intact and every repository its plan reaches is enrolled on both sides. Otherwise it exits 2 with `repository_move.baseline_not_alias_intact`, `repository_move.enrolment_missing` or `repository_move.rewrite_preflight_refused` (see *Errors and exit status*); both of the first two are reported when both apply. The planned settings must resolve the baseline's home and name the baseline's roots; each may be respelt from the historical to the canonical name, but another home or an added, removed or changed root refuses (`settings_home_differs`, `settings_roots_differ`). A ready result authorizes no transfer, dispatch or launch. The preflight cannot prove from the file alone that the baseline is the step 7 capture of the [rehearsal procedure](repository-move-rehearsal.md); it checks what the capture records, not when it was taken. [Repository move comparison](repository-move-comparison.md#before-a-frontmatter-rewrite) gives the checks. [Result schema](../../../skills/taskalisk/schemas/taskalisk.repository_rewrite_preflight.schema.json)

### Replay verified repository aliases

Use `taskalisk plan --from-bundle FILE` for a `taskalisk-repository-alias-observations/1` capture, or `taskalisk plan --from-record FILE` for the corresponding `taskalisk-repository-alias-evaluation/1` record. Both commands use the shared alias planner with the retained forge and make no GitHub or Git reads. A successful replay emits `taskalisk.plan` 1.4.0 with planning profile `taskalisk/verified-repository-aliases-preview/1` and its enrolled rank and batch. Existing bundle and record versions continue to use their recorded profiles.

The bundle retains the original parameters and canonical issue observations alongside `alias_evidence`. That object records the configured home inventory name and ID, explicit approvals, historical IDs, fresh bindings, destination approvals, current ordering enrollment, and baseline ordering names. A binding can be bound, definitively absent, or unavailable. An omitted binding is missing evidence. To write the artifacts in Rust, serialize the value returned by `AliasCapture::envelope` as the observation bundle. Pass that JSON and the producing `Evaluator` to `issue_dag_bundle::evaluate`, then save the resulting record with `EvaluationRecord::to_json`. The [alias replay fixture](../../../tests/fixtures/live/alias-replay.json) can be replayed directly with `taskalisk plan --from-bundle tests/fixtures/live/alias-replay.json`. The [capture round-trip test](../../../crates/issue-dag-bundle/tests/repository_alias_replay.rs) exercises that same fixture through the Rust writer and evaluator. The default live `plan --capture-bundle` retains the profile it actually ran.

The evaluation record retains the bundle, the exact result including each task’s retained resource claims, and authored reference provenance with byte ranges in the original issue bodies. `--from-record` compares the recomputed result before emitting any plan. Captured refusals replay as refusals, required missing forge observations stop the run, and unsupported profile identities produce an explicit error. Replay compares evidence and decisions offline. Current destination authority is established separately at execution.
