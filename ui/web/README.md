---
title: Open Explorer in a browser
summary: Build the offline fixture, select a captured issue and check its diagnostics with the keyboard or touch.
type: how-to
visibility: public
created: 2026-12-16T08:24:00-08:00
---

# Open Explorer in a browser

Open a saved Taskalisk plan to inspect an issue and its prerequisites. The browser needs no server, credentials or GitHub access. The fixture reads local assets and makes no changes to the plan. The CLI and its existing `dag.html` remain available.

## Build the local fixture

Use Node.js 22.13 or later and npm. Start at the repository root. The two packages have separate lockfiles. The first build supplies the shared reader, frame and scene.

```sh
cd ui
npm ci
npm run build
cd web
npm ci
npm run typecheck
npm run build
```

_Listing 1. Build both packages. The browser bundle embeds observations verified by the [file reader](../src/files.ts) at build time._

Open `ui/web/dist/index.html` directly in a browser. Keep the adjacent scripts and stylesheet together. You should see a rooted graph grouped by milestone, with a declared arrow from **#2** to **#1** and **#2** selected. The scope line reads **2 issues**. This rooted fixture contains no recorded titles. The inspector shows the same placeholder as the cards. If the build cannot find `../dist/files.js`, rebuild the parent package first.

## Select an issue

Click **#1**, or move focus to it with the arrow keys and press `Enter`. **Task details** now shows **Blocked** and lists `o/r#2` as a prerequisite. Press `?` for **Help**, then `Escape` to return to the same card.

![The grouped graph with the blocked card checked and focused. Task details lists its prerequisite.](captures/keyboard.png)

_Figure 1. After Help closes, the focus outline returns to issue #1. The check mark identifies the selection independently of color._

The [shared frame](../README.md#explorer-input-frame) owns selection, overlays and available actions. Shadcn controls show the scene’s labels, with UI SDK buttons for its actions. Each scene button carries the node ID and action ID. If the scene changes while you hold `Space` or a pointer button, release and press again to activate the updated control. A late input event from an earlier scene leaves the current palette query intact.

| Control | What to check |
| --- | --- |
| Issue cards | Use `h`, `j`, `k`, `l` or the arrows to move focus in document order. `Enter` or `Space` activates a focused button. On a phone, scroll the inspector below the cards in portrait or beside them in landscape. |
| **Search issues** | Type in the footer field to keep matching cards. A compatible filter stays when you select a visible card. A query that would hide the selected card is cleared and explained. |
| **Show open issues** | Hide blocked cards. Selecting a hidden issue, or applying a filter that would hide the current selection, clears the filter and explains that change. |
| **Group by workstream** | Toggle grouping between milestone and workstream. The selected issue stays selected. |
| **Zoom in**, **Zoom out**, **Fit** | Change the viewport scale. **Fit** shows the whole graph. Selecting an off-screen card brings it back into view. |
| **Isolate connections** | Keep the selected issue and its declared neighbours. |
| **Switch view** | Press `v` to change the frame’s view. In the issues view, each group starts on a new row. |
| **Switch pane** | Click the button in the footer or focus it and press `Enter` or `Space` to switch between the viewport and list. When spatial layout is unavailable, the same cards stay readable as a list. |
| **Open palette** | Press `/` or `Esc` in the workspace. Type in **Find an issue** or choose a row. The shared palette records the query and lists the captured choices without filtering them. Shortcuts stay out of text composition. |
| **Open diagnostics** | Press `d` to open the bottom drawer. Use the arrows to move between findings and `Enter` to reveal a captured issue. Open **Compiler details** for the original message. |
| **Help** | Press `?` while diagnostics are open to read their shortcuts. `Esc` dismisses one layer at a time and returns focus to the initiating control if it is still available in the same capture. |
| **Theme** | Select **Light**, **Dark** or **System**. System follows the browser’s preference. The menu owns keyboard input while open. |

_Table 1. The toolbar and footer show actions for the active layer. Use `Tab` and `Shift+Tab` to move focus between controls._

The browser renders the [portable scene](../README.md#portable-scene) with keyed groups and literal text. It presents dependency fields and extra read-only groups in the inspector. Unsupported widgets and unknown interactive groups raise an error. The [entry point](src/index.ts) also accepts a verified observation via `TaskaliskExplorer.mount(element, observation, emit)`. The optional callback receives `{ sceneHash, actionId, targetNodeId }` or `{ value }`. Text edits emit the query that the frame accepted, only when it changes. The returned handle exposes `frame`, `render(frame)` and `destroy()`.

During text composition, `render(frame)` preserves the preview when the query and capture stay the same. If either changes, finishing the old composition restores the current query without sending an edit. Removing the field discards the unfinished composition.

## Navigate the grouped graph

Keep the selected issue while you regroup, zoom and filter the captured graph. Coordinates and zoom are local presentation state. Relationships, status and the selected ID stay in the shared frame.

![A rooted two-issue graph with a declared arrow, milestone grouping and a visible inspector.](captures/graph.png)

_Figure 2. The rooted fixture draws only the supplied prerequisite-to-dependent arrow. Cards show observed status, the plan workstream, unknown estimates and finding reasons as separate labels._

The scope line names the capture and the visible count. An unfiltered rooted capture reads **2 issues**. A repository inventory reads **inventory** with the captured count. A filter that hides cards reads **N of M issues**. A short window falls back to the list so the same cards stay reachable. A failed plan stays a list and draws no arrows.

Use the footer **Search issues** field, then **Group by workstream**, **Zoom in** and **Fit**. The selected card remains the same issue. That identity is the check for this view.

## Check diagnostics by touch

Tap **Open diagnostics**, then tap **o/r#1** beside **Missing acceptance heading**. The drawer closes and the inspector changes to issue #1.

![The diagnostics drawer on a phone with the first issue highlighted and its compiler details collapsed.](captures/touch.png)

_Figure 3. The findings scroll within the drawer while the action buttons stay visible._

Findings outside the capture have no reveal button. When the only finding concerns an excluded container, **Capture note** explains why the graph shows its children. Expand **Compiler details** to read the original subject, code and message. Press `?` and then `Esc` to return to the same expanded details and scroll position. **Previous** and **Next** appear only when there are multiple findings.

For a failed plan, add `#failed` to the file address and reload. The initial view lists findings and the open inventory. It omits graph facts. Use `#empty` and reload to see **No visible issues**. Remove the fragment and reload to return to the rooted capture.

## Verify the browser mapping

Run the [browser checks](test/explorer.test.mjs) and the [graph checks](test/graph.test.mjs) in `ui/web` with Google Chrome installed. Playwright launches an isolated, offline browser context for each case.

```sh
npm test
```

_Listing 2. Check keyboard, pointer, touch and graph navigation against the shared model. To save the screenshots in a separate folder, run `EXPLORER_CAPTURES=./dist-test/captures npm test`._

Expect zero failures and zero skipped tests. The checks inspect Chrome’s accessibility tree for unnamed buttons, exercise focus and input retention, and reject external requests or page errors. They also check both themes, reduced motion, a 375-pixel viewport, declared arrows, grouping, filters, zoom and the 277-issue inventory count.

## Refresh the registry components

The local `@flyingrobots/workspace-vue` block supplies the shadcn-vue components and the [workspace stylesheet](src/components/workspace.css). Explorer imports that stylesheet directly, including the light and dark palettes that theme-book generated for `@flyingrobots/theme`. It uses Drawer and Table for diagnostics and Dialog for Help and the palette. Keep both the [registry license](src/components/LICENSE) and the [shadcn-vue license](src/components/ui/LICENSE) with the components.

To refresh the block, start in `ui/web` with shadcn-vue 2.9.0 on the path. Set `REGISTRY_ROOT` to the local registry checkout containing the built block. Check for local component edits before running the command.

```sh
npm_config_save_exact=true shadcn-vue add "$REGISTRY_ROOT/public/r/workspace-vue.json" -y -o
```

_Listing 3. Reinstall the registry block and keep dependency versions exact. Compare the installed components with the registry item, then repeat the type check, build and browser checks._
