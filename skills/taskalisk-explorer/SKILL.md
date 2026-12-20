---
name: taskalisk-explorer
description: Build or open an offline Taskalisk graph or a full issue backlog when compilation fails. Inspect issue diagnostics, workstreams, blockers, critical paths, compiled batches, agent proposals and completion previews. Read-only.
---

# Taskalisk Explorer

Use the compiler as the source of truth. A successful `taskalisk plan` already writes a standalone `dag.html`. When the user just wants that page, open the `html` artifact of the requested run. For the card view with a persistent inspector, the Plan tab or a completion preview, use [the renderer](scripts/explore.mjs). It needs Node.js 20+ and the bundled [template](assets/viewer.html). No package install, web server or browser network access is needed.

## Pick one input

Run from the project checkout for a live plan. Set `SKILL_DIR` to the directory of the `SKILL.md` you loaded. If that directory is not known, find each local directory that holds this skill's `SKILL.md`, `scripts/explore.mjs` and `assets/viewer.html`, and use the one the user chooses. Choose a new output filename in a location the user controls. The renderer refuses to overwrite files.

```sh
SKILL_DIR="${SKILL_DIR:?set SKILL_DIR to the installed taskalisk-explorer skill directory}"
node "$SKILL_DIR/scripts/explore.mjs" --repo . --out task-graph.html
```

_Listing 1. Compile and render in one command. The compiler keeps its own artifacts._

- **Live plan.** `--repo` accepts a local checkout directory, including a name such as `checkout`, or `OWNER/REPO`. An existing directory wins when both readings are possible. Repeat `--root OWNER/REPO#N` for an explicitly scoped view. `--weighted` opts into Taskalisk’s weighted planning profile, which can change frontier ranking. Use it when the user requests time-based planning. Preserve existing plan settings when replaying.
- **Captured plan.** Use `--dag dag.json --plan plan.jsonl` with the original graph and the same command’s complete JSON Lines **stdout**. A Parley receipt has a different format. The renderer verifies run completion, graph SHA-256, byte count and artifact hash. The plan supplies estimates, workstreams and the dispatch batch. Prefer this input for a follow-up on an existing run.
- **Graph only.** Use `--dag dag.json` for a portable, offline `taskalisk.dag` 1.0.0 snapshot. The ranked frontier is visible. Batch and estimate details require plan output.
- **Replay.** Use `--bundle bundle.json` with a compatible Taskalisk binary. Some bundles omit issue titles. Prefer the original graph for display when available. A replay may have a different artifact hash.

Check the exit code and the `written` result for `path`, `graph`, `artifact_hash` and `sha256`. The [result schema](schemas/explorer.json) also describes errors. Use `--help` for options or `--human` for prose. Check for a distinct `backlog` result before reporting a successful compilation. Identify any older or narrower snapshot you show. Never silently repair IDs, invent links, display untrusted content or describe a backlog as a valid plan.

## Inspect a failed repository plan

For a full `--repo` run with invalid front matter, unresolved prerequisites or a cycle, Explorer uses authenticated `gh` to page through the repository’s open issues. It combines the inventory with the completed run’s findings locally. The `backlog` result gives the repository, issue count, error codes, output path and SHA-256. Exit status zero means the diagnostic page was written. Critical path, Plan, dependency edges, agent advice and completion previews are unavailable. Rooted failures, access failures and incomplete captures produce no page.

Choose **All findings** to filter by a specific problem, or group by milestone. Each open issue appears once. Findings may overlap. **Other** covers issues outside the four main categories and does not mean ready to dispatch. Open **Compilation failed** to see the scope, run and causes. Rerun the same command with a new output path after correcting the source issues.

For offline replay, pass `--issues issues.json --plan failed.jsonl --out backlog.html`. Use the full failed plan stdout and a matching GitHub inventory object with `repository` (`OWNER/REPO`), `totalCount` and `issues`. Each issue has a positive integer `number`, `state` of `OPEN`, `title`, and optionally `updatedAt` and `milestone.title`. Omit bodies. The renderer checks repository, counts, unique IDs and supplied timestamps. Every captured issue must appear in that plan as a node, frontier node or finding. The inventory and plan are separate reads, so capture them together and refresh both when the backlog changes.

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

The editable source is in [viewer/app.jsx](viewer/app.jsx). Runtime rendering uses the bundled `assets/viewer.html` and does not need Bijou or Footprint. A maintainer rebuild installs this skill's npm packages and bundles the vendored UI fragments in [viewer/vendor/ai-badge.tsx](viewer/vendor/ai-badge.tsx). D3 comes from npm. The shadcn registry pieces and the web UI components live in this skill as source fragments. From the skill directory, run `npm ci` and `npm run build`. For tests, make Ajv 8 available via Node’s module search path and run `node --test tests/explore.test.mjs`. Set `TEST_TASKALISK=1` with a neighborhood-capable binary on PATH to include the real compiler check. Set `TEST_CHROME=1` with Chrome installed and Playwright on Node’s module search path to check the rendered arrowheads before and after selection.
