---
title: Check a Bijou Block on both Explorer targets
summary: Reproduce the terminal Surface and semantic HTML for one synthetic diagnostic.
type: how-to
visibility: public
created: 2026-12-16T03:58:00-08:00
---

# Check a Bijou Block on both Explorer targets

Use Node.js 22 or later and npm from the repository root. This fixture pins `@flyingrobots/bijou@8.0.0-alpha.5` because that package exports both target lowerers and the parity checker. Only the install needs registry access on a cold cache.

```sh
cd ui/proof
npm ci --ignore-scripts
npm test
```

_Listing 1. Install the locked dependencies, compile the TypeScript fixture and run the offline checks._

Expect 11 passing tests. Each run regenerates the [receipts and parity findings](evidence.json) in memory and compares them with the saved values. The [synthetic diagnostic](diagnostic.graphql) produces these four rows on the terminal Surface, a grid of cells.

```text
Open example/atlas#42
Error
Unresolved prerequisite
Selected
```

_Listing 2. Terminal text with trailing spaces omitted. The same four strings appear in the browser’s HTML._

## Verify the common input

The GraphQL compiler accepts only `bijou-terminal` and rejects `geordi-browser`. The [proof](proof.ts) calls `lowerBijouBlockToUiScene()` on the frozen `bijou-block/1` artifact. It gives the derived scene a distinct ID and adds a 640 × 160 browser profile alongside the original 40 × 4 terminal profile. It preserves Bijou’s `sourceHash`, which covers the canonical Block body. The separate `artifactHash` covers the entire Block, including that digest.

The proof validates and hashes one `ui-scene-ir/1` value before passing it to both lowerers. Check that `terminal.sceneHash`, `browser.sceneHash` and `parity.sceneHash` match the top-level `sceneHash`. A missing profile, unsupported node, clipped field, lost text or redirected action fails the [checks](proof.test.ts).

## Interpret the gaps

Bijou compares the Surface and its cell source map with the browser element tree. The fixture records 20 equal facts and eight gaps of two kinds.

| Gap | Explanation |
| --- | --- |
| `group-not-drawn` | The root group holds the four text nodes in HTML and occupies no terminal cells. |
| `browser-only-fact` | HTML carries five component attributes, one action ID and one selection binding ID. Cells carry text and placement. |

_Table 1. The proof permits these presentation differences and rejects other gaps and mismatches._

Both receipts list `open-issue`. The scene supplies its command and target. The check matches that target to the terminal’s mapped issue text and the HTML element bearing `data-bijou-action="open-issue"`. The fixture checks the declared action and selection label without dispatching commands or evaluating live state.
