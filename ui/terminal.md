---
title: Inspect a saved plan in the terminal
summary: Navigate a Taskalisk capture with the keyboard and follow a diagnostic to the task it describes.
type: how-to
visibility: public
created: 2026-12-16T08:17:00-08:00
---

# Inspect a saved plan in the terminal

Open the [Explorer fixture](test/fixtures/full.jsonl) to see which prerequisite explains the selected task. The development host reads local files. It makes no GitHub requests and starts only when you call `openTerminal`.

## Open the fixture

Use Node.js 22 or later. In `ui/`, [install the locked dependencies](README.md#open-a-fixture) and run `npm run build`. Then run this example from the same directory.

```sh
node --input-type=module -e '
import { readFile } from "node:fs/promises";
import { openTerminal } from "./dist/terminal-node.js";
const file = async path => new Blob([await readFile(path)]);
await openTerminal({
  repository: process.argv[1],
  plan: await file(process.argv[2]),
  [process.argv[3]]: await file(process.argv[4]),
});
' o/r test/fixtures/full.jsonl graph test/fixtures/full.dag.json
```

_Listing 1. Open the graph for `o/r`. The first selected task is `o/r#1`. Press `q` to leave the session._

For your own [capture files](README.md#capture-files), replace the repository, plan path, companion type and companion path on the last line. A structural failure needs `inventory` as the companion type. Try `o/r test/fixtures/failed.jsonl inventory test/fixtures/failed.inventory.json` to see **Graph unavailable**, an open inventory and diagnostics. A mismatched pair rejects the call before the host changes terminal settings.

## Wide terminal

At 80 columns or more, **Tasks** stays beside the **Inspector**. The task list groups rows by wave or completion. The `>` marks the selected task. **Focus** names the active pane or overlay.

```text
o/r · graph · Repository graph
Focus — viewport                                                                                              q quit
  Tasks ──────────────────────────────────────────── │ ● Inspector ─────────────────────────────────────────────────
Wave 0                                               │ Selected — o/r#1 · open · (title not recorded in the bundle)
> o/r#1 · open · (title not recorded in the bundle)  │ Prerequisites — o/r#2
Completed prerequisites                              │ Dependents — none
o/r#2 · done · (title unavailable)                   │ Compiler frontier — yes
                                                     │ Dispatch batch — yes
                                                     │
                                                     │
                                                     │
j/k tasks  h/l panes  PgUp/PgDn
? · Open Help  / · Open palette  v · Switch view  tab · Switch pane  d · Open diagnostics  enter · Reveal issue
```

_Listing 2. The initial 116 × 13 screen shows `o/r#2` under **Completed prerequisites** and in the inspector for `o/r#1`._

An ellipsis marks a clipped row. The inspector wraps the title and the declared relationships. Use `Page Down` and `Page Up` to read a long title or a list of blockers.

## Keyboard controls

Use these keys with the [Explorer input frame](README.md#focus-and-keys). The footer follows the active layer. When space is short, it lists keys alone.

| Where | Keys | Result |
| --- | --- | --- |
| Workspace | `j` or Down, `k` or Up | Reveal the next or previous task and focus its inspector. |
| Workspace | `h` or Left, `l` or Right, `Tab` | Focus the list, focus the inspector or switch panes. |
| Workspace | `v` | Switch between graph and issues on a successful capture. Selection stays on the same task. |
| Workspace | `d`, `?`, `/` | Open Diagnostics, Help or the palette. |
| Diagnostics | `j` or Down, `k` or Up, `Enter`, `?` | Move between findings, reveal a captured task or open Help. A finding marked `[no captured task]` keeps the drawer open on Enter. |
| Help | `j` or Down, `k` or Up | Move through the covered layer’s commands. Brackets name the binding source. |
| Palette | Printable keys, Backspace, Up, Down, `Enter` | Edit the query, move through the complete capture or reveal the highlighted task. Typing leaves the list unfiltered. |
| Inspector or Help | Page Up, Page Down, Home, End | Read more text or return to the current item. |
| Diagnostics or palette | Page Up, Page Down, Home, End | Read the marked item’s wrapped text. Its first line stays visible. For a long reference, the marker shows the row number and the end of the reference. Use Up and Down to change the task Enter will reveal. |
| Overlay | Escape | Dismiss only the top overlay. Allow a moment for Node to distinguish Escape from an arrow sequence. |
| Session | `q` outside the palette, Ctrl-C or Ctrl-D anywhere | Exit and restore the original terminal mode. |

_Table 1. The [keyboard tests](test/terminal.test.mjs) replay these controls on wide and narrow surfaces. The [stream tests](test/terminal-node.test.mjs) exercise Node’s byte decoding and terminal cleanup._

An empty graph shows **No issue selected**. The list reads **No visible issues**. An empty drawer reads **No diagnostics**.

## Narrow terminal

Below 80 columns, one pane fills the screen. Resize the fixture to 38 columns and 13 rows. Press `j` to select `o/r#2`, then `d`, `j`, `?`. Help now describes the diagnostic drawer.

```text
o/r · graph · Repository graph
Focus — help                    q quit
● Help · diagnostics ─────────────────
> up · Previous  [diagnostics]
down · Next  [diagnostics]
enter · Reveal issue  [diagnostics]
? · Open Help  [frame]
escape · Dismiss  [diagnostics]



j/k move  PgUp/PgDn
up  down  escape
```

_Listing 3. Help at 38 × 13 shows which commands belong to Diagnostics. The frame supplies `?`._

Press Escape to return to the second finding. Press Enter to reveal its subject.

```text
o/r · graph · Repository graph
Focus — viewport                q quit
● Inspector ──────────────────────────
Selected — o/r#1 · open · (title not
recorded in the bundle)
Prerequisites — o/r#2
Dependents — none
Compiler frontier — yes
Dispatch batch — yes


j/k tasks  h/l panes  PgUp/PgDn
?  /  v  tab  d  enter
```

_Listing 4. The 38 × 13 inspector now selects `o/r#1` and shows the same prerequisite as Listing 2._

Press `Tab` to see the selected row. Widen the terminal to see both panes again.

## Plain text

For a screen reader, set `TERM=dumb` on the Node invocation in Listing 1. The host writes one unwrapped transcript and returns without entering raw mode. Redirecting either stream or starting below 24 columns or eight rows gives the same result. The transcript includes every field of the initial scene, including keyboard hints. It accepts no input.

The [terminal entry](src/terminal-node.ts) uses the same [capture reader](src/files.ts) and [portable scene](README.md#portable-scene) as the other Explorer views. Captured control characters cannot move the cursor. Untrusted titles stay hidden.
