---
title: Explorer observations, input frame and portable scene
summary: Open a saved Taskalisk plan, project one Bijou scene for the terminal and browser, and replay actions offline.
type: reference
visibility: public
created: 2026-12-16T04:02:00-08:00
---

# Explorer observations, input frame and portable scene

Use [`TaskaliskPort.read()`](src/observation.ts) to open one immutable snapshot of a captured plan. [`FileTaskalisk`](src/files.ts) accepts local `File` or `Blob` values. It reads no paths from the capture and makes no GitHub requests. Rust supplies the dependency graph, rankings and batch.

Enable the [planning perspectives](planning.md) to inspect a one-completion preview, compare the compiler’s critical paths and review optional agent guidance alongside the batch.

## Open a fixture

Run the following commands in `ui/` with Node.js 22 or later and npm. The initial install needs the npm registry or a populated cache. The build imports the [repository’s Taskalisk schemas](../skills/taskalisk/schemas/), so keep this directory inside the checkout.

```sh
npm ci --ignore-scripts
npm run typecheck
npm test
```

_Listing 1. Install the locked dependencies and compile the reader. The [file tests](test/files.test.mjs) exercise complete and rejected captures offline. The [error sequence tests](test/error-sequences.test.mjs) check the receipt size threshold._

After the build, run this example in the same directory.

```sh
node --input-type=module <<'JS'
import { readFile } from "node:fs/promises";
import { FileTaskalisk } from "./dist/files.js";

const file = async (name) => new Blob([await readFile("test/fixtures/" + name)]);
const port = new FileTaskalisk({
  repository: "o/r",
  plan: await file("root.jsonl"),
  graph: await file("root.dag.json"),
});
const snapshot = await port.read();
console.log(JSON.stringify({ kind: snapshot.kind, scope: snapshot.scope, roots: snapshot.roots }));
JS
```

_Listing 2. Load the rooted fixture. The output is `{"kind":"graph","scope":"rooted","roots":["o/r#1"]}`. Tasks outside that root’s dependency closure can be absent._

## Capture files

Supply the expected `repository` as `owner/repo`, the complete UTF-8 stdout of a single [ordinary plan](../docs/topics/output/README.md) as `plan`, and exactly one companion file. Preserve the JSON Lines bytes, including the final newline. Keep stderr separate.

| Companion | Required evidence | Snapshot |
| --- | --- | --- |
| `graph` | Exit status 0, a compiled successful plan, all five artifact records and the exact `dag.json` bytes | `graph` retains roots, observed nodes, declared and reduced edges, waves, frontier, batch and metrics. Open nodes keep the plan `workstream`. Completed prerequisites store `workstream: null`. Missing node fields stay `null`. |
| `inventory` | Exit status 2, a repository-wide structural failure with supporting findings and a [matching open issue inventory](test/fixtures/failed.inventory.json) | `diagnostics` contains open issues, errors and findings. It withholds graph data, scheduling, advice and simulations even if the failed plan contains a batch. |

_Table 1. The companion must match the plan outcome. Only the graph case can have `scope: "rooted"`._

Both variants retain the run ID, plan artifact hash and completion time in Unix milliseconds. A graph’s `state` is its observed display state. For example, a task with `status: "open"` can appear as `state: "blocked"`. Treat all strings as text. Untrusted blockers keep the compiler’s placeholder. Inventory entries for untrusted issues expose neither title nor milestone.

### Inventory format

The inventory is a private Explorer input supplied by the capture host. Bind it to the failed stdout with `repository`, `run` and `planSha256` (lowercase hexadecimal SHA-256 of the original stdout bytes). Set `totalCount` to the independent open issue count and include every page in `issues`. Each row has a unique positive integer `number`, `state: "OPEN"`, a `title`, a nullable `milestone` object with a `title`, and a UTC `updatedAt` string such as `2026-12-10T12:00:00Z`. An update later than the start of the plan invalidates the pair.

The reader checks known open and closed issues against the inventory. An issue with a task-writing warning must be present. A parent closed as `not_planned` must be absent. Trusted titles must match when the plan recorded them. Offline bundles omit titles, so the inventory can supply them. A cycle or unresolved reference can prevent Rust from listing unaffected tasks. In that case, completeness for those tasks depends on the capture host’s count and pagination. Matching hashes establish consistency between local files. They cannot authenticate the producer or establish current GitHub state.

## Refusals

A malformed, truncated, mixed or stale capture rejects `read()` with `InvalidObservation` before returning any data. Capture the plan and its companion again together. A valid empty plan produces an empty graph.

The reader accepts `parley.run.bootstrap` 1.1.1, `parley.end` 1.0.0 and `taskalisk.dag` 1.0.0. The [schema imports](src/schema.ts) list accepted result versions, including plan 1.0.0 through 1.3.0. Use plain JSON Lines without optional rendering or alias records. The reader checks receipt paths and sequence numbers, including the mandatory input record and one receipt-only sidecar after each result or error larger than 65,536 UTF-8 bytes excluding the newline. For failed runs the reader reconstructs the size of each structural error from the findings. Two oversized errors consume two extra sequence numbers. An unexplained gap, including one caused by a receipt-only redaction between results, prevents verification. Each frontier priority must match its score total. The dispatch batch can use a different priority.

The supported structural errors are `frontmatter.invalid`, `graph.cycle` and `graph.unresolved_prerequisites`. A rooted failure, lookup failure or missing inventory cannot establish a repository-wide diagnostic snapshot.

## Explorer input frame

Pass the snapshot to [`createFrame(observation, hidden)`](src/frame.ts). The optional `hidden` array lists issue IDs to hide initially. The frame selects the first visible issue in capture order, or `null` if none are visible. Each call to `updateFrame(frame, message)` returns the next immutable `frame`, ordered `commands`, an optional focus `effect`, the key `route` and a `diagnostic`. A missing effect, route or diagnostic is `null`. Use the returned frame for the next input.

### Focus and keys

Send `{ type: "key", key: "d" }` to open diagnostics. Use lowercase key names and literal printable characters. Bijou routes each key from the top layer down. In the workspace, `frame-first` gives priority to the frame, then the focused pane, global bindings and the page. [`describeFrame(frame)`](src/frame-keys.ts) reports the layers from bottom to top, current focus and hints from the winning bindings.

| Layer | Input | Result |
| --- | --- | --- |
| Workspace | `tab`, `v` | Switch between viewport and list, or between graph and issues. Each view remembers its pane. A failed capture has only the issues view. |
| Workspace | `enter`, `d`, `?`, `/` | Reveal the selection, open diagnostics, open Help or open the palette. |
| Diagnostics | `up`, `down`, `enter` | Move among findings or reveal the current subject. An empty drawer keeps focus. Repeated `d` stops here. Only `?` passes through to the frame. |
| Help | `up`, `down` | Move among the covered layer’s commands in `help`. The `footer` shows Help navigation. |
| Palette | Printable text, `backspace` | Append or remove one character. Shortcuts such as `?` enter text. |
| Any overlay | `escape` | Close just the top layer and return focus to its trigger. |

_Table 2. The top overlay blocks unhandled keys. Opening Help over diagnostics preserves both the finding and the workspace selection._

The [replay test](test/frame.test.mjs) starts with `o/r#1` hidden in the full fixture. Send `d`, `down`, `?`, `down`, `escape`, `enter`. Focus moves from the viewport to diagnostics, then Help, back to diagnostics and finally to the viewport. The selection stays on `o/r#2` until the last input reveals `o/r#1`.

### Commands and effects

An active row sends `{ type: "row", from: "diagnostics", issueId: "o/r#1" }`. Workspace rows use `"graph"` or `"issues"` for `from`. A palette choice sends `{ type: "palette", issueId: "o/r#1" }`. These [messages](src/frame-types.ts) and `enter` share the same command sequence. First `reveal` selects the issue, removes it from `hidden` and closes the overlays. Then `focus` requests the viewport. A covered or closed source returns `inactive-source`. An ID absent from this capture returns `stale-target`. Both leave the frame unchanged.

For each non-null `effect`, the host calls `await performFocus(effect, port)` and sends the resulting `focus-result` to `updateFrame` with the latest frame. The host implements `FocusPort.focus` and returns whether focus succeeded. Failure or rejection produces `focus-failed`. A reply must match the pending run, view, sequence, target and issue ID. Duplicate or superseded replies yield `stale-focus` and leave the current request alone.

## Portable scene

[`projectScene(frame)`](src/scene.ts) returns a Bijou `block`, the validated `scene` and its `sceneHash`. Give that same scene to either target. To replay the rooted fixture, append this example to the JavaScript in Listing 2.

```js
import { createFrame } from "./dist/frame.js";
import { dispatchAction, projectScene } from "./dist/scene.js";

const frame = createFrame(snapshot);
const { scene, sceneHash } = projectScene(frame);
const action = scene.actions.find(a => a.targetNodeId === "issue:o/r#1");
const request = { sceneHash, actionId: action.id, targetNodeId: action.targetNodeId };
const step = dispatchAction(frame, request);
console.log(sceneHash, action.id, step.frame.selected, step.effect.target);
console.log(dispatchAction(step.frame, request).diagnostic);
```

_Listing 3. The first line ends with `reveal:o/r#1 o/r#1 viewport`. Replaying that request after selection changes prints `stale-action`._

[`dispatchAction(frame, request)`](src/scene.ts) projects the latest frame, checks the hash and looks up the declared action and target together. A different hash yields `stale-action`. An unknown ID or mismatched target yields `undeclared-action`. Both preserve the same frame with no command or focus effect. A valid request sends the frame’s typed message and returns its step. Pass the returned frame to the next projection.

### Scene vocabulary

The [Block builder](src/scene-block.ts) creates `bijou-block/1` data directly so captured strings stay literal. Bijou lowers the Block to `ui-scene-ir/1`. The derived scene keeps the Block’s source hash and adds the browser profile and Explorer metadata. Its hash covers both target profiles and all declared actions. The root records the run, plan hash, scope, roots, view, layers, focus and selection.

| Node | Evidence or action |
| --- | --- |
| `issue:<id>` | The full issue reference stays stable across filtering. Rows follow capture order in wave, completed prerequisite or open inventory groups. Metadata separates display `state`, recorded `status`, rank, frontier and batch membership. |
| `selection`, `prerequisites`, `dependents` | The inspector follows the selection. Declared edges include completed and hidden prerequisites. A rooted capture can omit dependents. |
| `readiness`, `batch` | Separate labels report membership in the compiler’s frontier and dispatch batch. Neither grants execution approval. A missing selection or failed plan omits these labels. |
| `finding:<index>` | Each finding keeps its capture index and original text. Enter and row actions match issue references case-insensitively and reveal the captured ID, even when hidden. Host action and target IDs require exact matches. A subject outside the capture has no reveal action. A failed plan lists errors and findings with the inventory and omits dependencies. |
| `choice:<id>`, `query` | The palette lists captured issues including hidden rows. Printable input edits the query through the frame. The projection applies no search or ranking. |
| `hint:<key>`, `help:<key>` | The footer declares the available keys and their binding owners. Help describes the covered layer. Only the active layer exposes actions. |

_Table 3. The [scene tests](test/scene.test.mjs) exercise these groups and text nodes against saved observations, including empty results, hidden rows and stacked overlays._

The [issue rows](src/scene-issues.ts) mark malformed frontmatter from `frontmatter.violation` and withhold untrusted titles. Explorer matches `issue.untrusted` findings case-insensitively, including for completed prerequisites whose graph records omit the trust flags. An untrusted graph node is [an opaque reference](../docs/threat-model.md#c3-untrusted-issues-are-never-nodes--implemented). An inventory row needs an explicit `issue.opaque` finding to establish opacity. Unknown fields stay `null`. A missing title displays a placeholder. In diagnostic mode graph state, rank, frontier and batch are unavailable.

### Host bindings and limits

In the terminal, match a text node from the cell source map to its scene action. In the browser, read `data-bijou-node-id` and `data-bijou-action`. Send the displayed scene’s hash and the two IDs. Never construct a command from a label or interpret a binding path as executable code. Each computed binding names its source in the frame or its `description` from `describeFrame`. Render captured strings as text.

The [two-target proof](proof/README.md) covers groups and text. The fallback uses one line per field, measured in terminal cells. Group metadata names each layout the host can supply in `residual.name` and its text group in `residual.fallback`. The terminal and browser can replace `graph-layout`, `drawer-layout`, `palette-layout` and `help-layout` with native arrangements. Scrolling, hit testing, graph drawing and native widgets belong to the host.
