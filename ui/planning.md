---
title: Explorer planning perspectives
summary: Inspect dependencies, critical paths, the dispatch batch and optional agent guidance from a single capture.
type: reference
visibility: public
created: 2026-12-16T08:19:42-08:00
---

# Explorer planning perspectives

**Explore** shows how completing the selected issue would affect its direct dependents. **Critical path** shows the compiler’s paths by task count and effort. **Plan** separates the captured batch from optional agent recommendations. Each perspective is read-only. The snapshot cannot establish live status or approval to execute.

## Open the perspectives

After the [Explorer build](README.md#open-a-fixture), run this example in `ui/`. It prints the text shared by the two hosts. The [sample guide](test/fixtures/planning/guide.json) uses fictional tasks and an illustrative citation.

```sh
node --input-type=module <<'JS'
import { readFile } from "node:fs/promises";
import { FileTaskalisk } from "./dist/files.js";
import { createFrame, updateFrame } from "./dist/frame.js";
import { projectScene } from "./dist/scene.js";

const file = async name => new Blob([await readFile("test/fixtures/planning/" + name)]);
const observation = await new FileTaskalisk({
  repository: "o/r",
  plan: await file("partial.jsonl"),
  graph: await file("partial.dag.json"),
  planning: {
    neighborhoods: [await file("preview.jsonl")],
    guide: await file("guide.json"),
  },
}).read();

let frame = createFrame(observation);
for (const key of ["e", "c", "p"]) {
  frame = updateFrame(frame, { type: "key", key }).frame;
  const { block } = projectScene(frame);
  for (const field of block.fields) {
    if (["preview", "critical", "plan", "proposal"].includes(field.groupId)) {
      console.log(field.text.value);
    }
  }
}
JS
```

_Listing 1. Load one graph and its optional evidence. The loop reads the planning groups from the same portable scene that supplies the workspace, inspector and controls._

Pass `planning: {}` to [FileTaskalisk](src/files.ts) to enable the three perspectives without supplementary files. Omit `planning` to keep the original scene and keys. A failed plan stays in diagnostics even with planning inputs. A successful graph opens in **Explore**. Press `e`, `c` or `p` in the workspace to select a perspective without changing the selected issue or view. An overlay retains its own keys until dismissed.

The scene root records `perspective` (`explore`, `critical` or `plan`) and `planningProfile` alongside the plan hash and scope. Hosts can use the [existing scene actions](README.md#host-bindings-and-limits) for these keys. Switching perspectives invalidates requests bearing the previous scene hash.

## Compiler-to-view comparison

The checked-in [weighted plan](test/fixtures/planning/partial.jsonl), [DAG](test/fixtures/planning/partial.dag.json) and [neighborhood](test/fixtures/planning/preview.jsonl) are Rust outputs from an offline replay. The JSON Lines files use relative receipt paths. Listing 2 shows selected lines from Listing 1, with the extra proposal details omitted.

```text
Compiler preview · If o/r#1 completes · coverage unknown · successors 4 of 4 · no dispatch decision
o/r#3 · would be blocked · still needs o/r#2, o/r#8
o/r#4 · would be blocked · still needs o/r#2
o/r#5 · would be held · parked
o/r#6 · would be dependency-ready
By task count · 3 tasks · o/r#2 → o/r#4 → o/r#7 · 5 h known · 0 missing
By effort · 21 h · 20 h known · 1 missing · compiler default 1 h per missing estimate · o/r#1 → o/r#6
Missing estimates in this graph — o/r#1, o/r#8
Ranked frontier — o/r#1, o/r#2, o/r#8
Compiler batch — o/r#1, o/r#2 · execution requires approval
[AI] Proposal by Example planning agent · read-only · adoption and execution disabled
```

_Listing 2. The rooted graph has four observed successors of `o/r#1`. The compiler reports that one would become dependency-ready. Its observed state stays blocked._

### Explore

**Declared dependents** lists links from `edges.declared`, including redundant links. Supply a complete UTF-8 stdout file from `taskalisk neighborhood` for each selected issue as a `Blob` in `planning.neighborhoods`. [Neighborhood 1.0.0](../skills/taskalisk/schemas/taskalisk.neighborhood.schema.json) gives the plan hash and source. The matching plan supplies the profile. The [reader](src/neighborhood.ts) checks the run, identity, scope, limits, holds and blocker references against the captured graph. Each preview considers only the selected issue.

Rooted captures and queries about another repository can omit reverse dependencies. **Coverage unknown** applies even when all observed successors fit. Replace `preview.jsonl` with the [limit-one response](test/fixtures/planning/bounded.jsonl) to see independent warnings for truncated roots, successor lists and remaining blockers. A missing, invalid or duplicate result leaves the affected preview unavailable. Select an issue with one matching response to see it again.

An opaque issue has **prerequisite coverage unknown**. Other issues can still declare it as a blocker. In the [captured response for `o/r#8`](test/fixtures/planning/opaque.jsonl), completing that issue would leave `o/r#3` blocked on both `o/r#1` and `o/r#2`. The inspector keeps the untrusted issue’s placeholder. The [neighborhood tests](test/neighborhood.test.mjs) compare these results and reject a false claim of complete prerequisite coverage.

### Critical path

The [comparison tests](test/planning.test.mjs) check the count and effort paths against the compiler’s ordered IDs and hours. The [weighted profile](../skills/taskalisk/schemas/taskalisk.plan.v1.1.0.schema.json) supplies the default for a missing estimate. The known subtotal includes only explicit estimates. A graph-wide list identifies every incomplete node without a size. An inconsistent total or invalid size rejects the capture with `InvalidObservation`. These paths describe captured dependencies and effort. They cannot predict a delivery date.

A plan without weighted metrics keeps its task-count path. Capture the `taskalisk/weighted-critical-path/1` profile to inspect effort. Plan 1.0.0 has no schema-declared profile, so profile-bound guidance and previews are unavailable. A redacted plan also withholds those optional inputs.

### Plan

**Ranked frontier** and **Compiler batch** retain the plan’s reported order. An empty batch remains empty. An optional `planning.guide` is a UTF-8 JSON `Blob` with the fields in Table 1.

| Field | Meaning |
| --- | --- |
| `artifact_hash`, `planning_profile` | Match the captured plan exactly. A different revision or profile marks the guidance stale and hides its contents. |
| `author`, `objective`, `uncertainty`, `next_action` | Nonempty text identifying the agent, goal, limits and suggested next step. |
| `evidence` | A nonempty list of captured issue IDs supporting the overall proposal. |
| `steps` | One or more unique proposed issues with `id` and a nonempty `why`. Any included prerequisites must come earlier. Omitted blockers still apply. |
| `steps[].claims` | Optional assertions. Each item supplies a nonempty `claim` and may include `sources`. |
| `steps[].sources`, `steps[].claims[].sources` | Optional arrays of references for that rationale or that claim only. Missing citations display **no sources provided**. |

_Table 1. The [proposal tests](test/proposal.test.mjs) check that overall evidence never substitutes for sources of individual claims. All proposed steps, explanations and citations have an accessible `[AI]` label._

Each required text field must contain at least one character outside whitespace, Unicode control and format characters, default-ignorable code points and the blank Braille cell (`U+2800`). The check preserves nonblank Braille, embedded blank cells and joiners in text such as `👩‍💻`. It does not measure glyphs in a particular font.

Issue references must identify modeled, unfinished tasks in this graph. Opaque and untrusted references are ineligible. A citation can also name an HTTPS GitHub file permalink pinned to a 40-digit hexadecimal commit with a single line or ascending line range such as `#L5-L8`. Explorer displays the reference as unverified text. It never fetches the file or checks the claim.

An invalid or redacted guide leaves the compiler results available. If the revision changes, recheck the proposed order, rationale and sources against the new capture before supplying a new guide.
