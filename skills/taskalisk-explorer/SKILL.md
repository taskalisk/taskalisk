---
name: taskalisk-explorer
description: Build or open an offline Taskalisk graph or a full issue backlog when compilation fails. Inspect issue diagnostics, workstreams, blockers, critical paths, compiled batches, agent proposals and completion previews. Read-only.
---

# Taskalisk Explorer

Use the compiler as the source of truth. A successful `taskalisk plan` already writes a standalone `dag.html`. When the user just wants that page, open the `html` artifact of the requested run. For the card view with a persistent inspector, the Plan tab or a completion preview, run `taskalisk explore`. The binary embeds the bundled [template](assets/viewer.html). Runtime rendering needs no Node.js, package install, web server or browser network access.

## Export a verified graph offline

Use this workflow for a portable verified export. It needs a Taskalisk binary,
the extracted skill and captured inputs. No checkout, interpreter, viewer or
network access is required. The other workflows below cannot replace it.

Resolve `BIN` once. Use `TASKALISK_BIN` as one absolute executable path when
set. Only when unset, resolve `taskalisk` on PATH. Stop on an empty, missing
or unusable override. Set `CONTRACT` to the absolute path of
[contract.json](contract.json) beside this guide. Stop if it is unavailable.
Replace each uppercase placeholder in these arrays with one literal value.
Launch the executable directly without a shell.

Use an observation `BUNDLE`, the complete unmodified JSON Lines stdout
`PLAN` of `taskalisk plan --offline --from-bundle BUNDLE` from the same binary
and its original `dag.json` as `DAG`. Use absolute file paths and a fresh
`VERIFIED` destination. The binary checks `graph.export@1`, replays the
bundle and verifies the graph before exporting.

```json
["BIN","--skill-contract","CONTRACT","graph","export","--from-bundle","BUNDLE","--plan","PLAN","--graph","DAG","--to","VERIFIED"]
```

On refusal, report the exit status, diagnostic and any `parley.compat`
missing pairs and remediation. Never retry without the contract, execute
source files or use an unverified graph. Require exit 0, a matching successful
`parley.end` and the new file. The export receipt records the source run,
artifact hash, byte count and SHA-256. <!-- claim: explorer-export-receipt --> Treat incomplete output as indeterminate.

### Optional external viewer

Only on a request to render, use `TASKALISK_VIEWER` as `VIEWER`, an explicitly
configured absolute executable path to a compatible Taskalisk Explorer
renderer. Use this path independently of `BIN`. If unset, empty or unusable,
report `TASKALISK_VIEWER unavailable`, give the path to the retained export
and stop. Never fall back to PATH, the export binary or bundled source.

Use the verified file, the same plan stdout and a new absolute `HTML` path.

```json
["VIEWER","explore","--dag","VERIFIED","--plan","PLAN","--out","HTML"]
```

Require a successful process, a `written` result and a successful end
before opening the local page. Check a known edge and the critical path.
Preserve the verified graph even if the viewer fails.
Report the viewer diagnostic if rendering fails.

## Pick one input for other Explorer workflows

Run from the project checkout for a live plan. Choose a new output filename in a location the user controls. The renderer refuses to overwrite files.

```sh
taskalisk explore --repo . --out task-graph.html
```

_Listing 1. Compile and render in one command. The compiler keeps its own artifacts._

- **Live plan.** `--repo` accepts a local checkout directory, including a name such as `checkout`, or `OWNER/REPO`. An existing directory wins when both readings are possible. Repeat `--root OWNER/REPO#N` for an explicitly scoped view. `--weighted` opts into Taskalisk’s weighted planning profile, which can change frontier ranking. Use it when the user requests time-based planning. Preserve existing plan settings when replaying.
- **Captured plan.** Use `--dag dag.json --plan plan.jsonl` with the original graph and the same command’s complete JSON Lines **stdout**. A Parley receipt has a different format. The renderer verifies run completion, graph SHA-256, byte count and artifact hash. The plan supplies estimates, workstreams and the dispatch batch. Prefer this input for a follow-up on an existing run.
- **Graph only.** Use `--dag dag.json` for a portable, offline `taskalisk.dag` 1.0.0 snapshot. The ranked frontier is visible. Batch and estimate details require plan output.
- **Replay.** Use `--bundle bundle.json` with a compatible Taskalisk binary. Some bundles omit issue titles. Prefer the original graph for display when available. A replay may have a different artifact hash.

Check the exit code and the `written` result for `path`, `graph`, `artifact_hash` and `sha256`. `taskalisk explore --help` names the `taskalisk.explore` 1.0.0 result schema. Use `--human` for prose. Check for a distinct `backlog` result before reporting a successful compilation. Identify any older or narrower snapshot you show. Never silently repair IDs, invent links, display untrusted content or describe a backlog as a valid plan.

## Inspect a failed repository plan

For a full `--repo` run with invalid front matter, unresolved prerequisites or a cycle, Explorer uses authenticated `gh` to page through the repository’s open issues. It combines the inventory with the completed run’s findings locally. The `backlog` result gives the repository, issue count, error codes, output path and SHA-256. Exit status zero means the diagnostic page was written. Critical path, Plan, dependency edges, agent advice and completion previews are unavailable. Rooted failures, access failures and incomplete captures produce no page.

Choose **All findings** to filter by a specific problem, or group by milestone. Each open issue appears once. Findings may overlap. **Other** covers issues outside the four main categories and does not mean ready to dispatch. Open **Compilation failed** to see the scope, run and causes. Rerun the same command with a new output path after correcting the source issues.

For offline replay, pass `--issues issues.json --plan failed.jsonl --bundle bundle.json --out backlog.html`. Use the full failed plan stdout, the capture bundle from that same plan, and a matching GitHub inventory object with `repository` (`OWNER/REPO`), `totalCount` and `issues`. Each issue has a positive integer `number`, `state` of `OPEN`, `title`, and optionally `updatedAt` and `milestone.title`. Omit bodies. The renderer checks repository, counts, unique IDs and supplied timestamps. The inventory IDs must exactly match the bundle’s `home_open_issues` list. Explorer replays recorded observations to check trust and structural findings before showing titles or milestones. It refuses incomplete or contradictory evidence and masks metadata for untrusted issues. A healthy complete-section task can be absent from failed-plan stdout and still belong in the backlog. A later capture issue that the bundle never named is refused, and its title is not printed. The inventory, plan and bundle are separate reads, so capture them together and refresh them when the backlog changes.

## Inspect and compare

**Explore** opens on connected groups. Switch to workstream when the plan provides useful names. Repository, milestone, wave and status give other views. An empty milestone field means the capture provided none. Select a task to inspect declared dependencies across groups. Isolate connections to see its ancestors and descendants. Search with `/`, navigate with `h j k l` or arrows, and press Escape to open commands.

Append an open issue number such as `#273` to the page URL to select that issue in the home repository. Search for `warning` to find issues marked with a triangle. Task details distinguish missing Taskalisk front matter from untrusted references. A matching plan also supplies warnings for missing or empty issue sections. An absent estimate alone raises no warning.

**Critical path** displays the compiler’s task-count path and its weighted path when supplied. Report known hours and missing estimates separately. Taskalisk’s weighted profile assigns one hour to missing estimates. Neither measure predicts the finish date.

**Plan** lets the reader switch between the ranked frontier, the captured batch when present, and optional agent advice. Only advice carries the robot icon. A task being on the frontier says nothing about approval to execute it. Hover, tap or press Enter on the AI badge in the legend to inspect the proposed order. The badge in task details shows that step’s rationale and recorded dependencies. Press Escape to close the popover. Append `#plan` to the local page URL to open Plan directly.

### Add an agent proposal

When asked for your recommendation, inspect the exact snapshot, identify the objective, then save a small JSON guide outside the skill. This example uses illustrative values. Replace the hash, author, goal and steps with real evidence.

```json
{
  "artifact_hash": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "author": "Example planning agent",
  "objective": "Verify the reader before introducing writes.",
  "steps": [
    {"id": "example/project#8", "why": "Check the read path while the second task is blocked."},
    {"id": "example/project#9", "why": "Once the reader lands, verify the first write."}
  ]
}
```

_Listing 2. A proposal binds its rationale and suggested sequence to one plan._

Pass `--guide guide.json` with the same inputs and a new output path. Use qualified task IDs and order any included prerequisites before their dependents. Omitted blockers still apply. A rejected hash means the proposal needs review against the new graph. Never update the hash alone. The page can attest a match to its embedded snapshot only. Label current status unknown until rechecked.

### Preview one completion

Add `--what-if` when `taskalisk neighborhood --help` is supported. The renderer runs offline neighborhood queries in private scratch space for modeled open tasks with captured dependents. Each result comes from Taskalisk. In the task panel choose **What if I finish…** to distinguish dependency-ready, still blocked and held successors. Preserve coverage warnings and truncation. Rooted plans and cross-repository captures can miss reverse dependencies.

Never combine independent one-task results into a multi-task forecast or treat hypothetical readiness as dispatch, approval or a change to the graph.

## Deliver

For graphs check a known edge, the critical path and the Plan source against the input. For backlogs check the open count, a finding and disabled scheduling. For deterministic verification render the same inputs twice to different files and compare the returned SHA-256 digests. Open the output in the default browser when requested. Give the user a local link and identify scope, missing evidence and any advice you supplied. The HTML contains project data. Keep it local unless the user authorizes sharing.

## Maintaining the template

The editable source is in [viewer/app.jsx](viewer/app.jsx). Runtime rendering uses `taskalisk explore`, which embeds `assets/viewer.html` and does not need Bijou, Footprint or Node.js. A maintainer rebuild installs this skill's npm packages and bundles the vendored UI fragments in [viewer/vendor/ai-badge.tsx](viewer/vendor/ai-badge.tsx). D3 comes from npm. The shadcn registry pieces and the web UI components live in this skill as source fragments. From the skill directory, run `npm ci` and `npm run build`. Runtime checks are `cargo test --locked -p taskalisk --test explore`.
