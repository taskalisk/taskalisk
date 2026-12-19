import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { FileTaskalisk } from "../dist/files.js";

// Recorded from Rust plan --offline. Varying the number of four-digit issue
// numbers moves stderr across the byte threshold without changing the node
// count. Pin the observed error sizes and end counters independently of the
// reader. "both" uses a cycle in which each task has invalid frontmatter.
const cases = [
  // mode, issues, four-digit numbers, stderr bytes excluding LF, end.seq
  ["cycle",   709, 60, [65535],        715],
  ["cycle",   709, 61, [65536],        715],
  ["cycle",   709, 62, [65537],        716],
  ["invalid", 709, 73, [65535],       1428],
  ["invalid", 709, 74, [65536],       1428],
  ["invalid", 709, 75, [65537],       1429],
  ["both",    709, 59, [65535,65521], 1425],
  ["both",    709, 60, [65536,65522], 1425],
  ["both",    709, 61, [65537,65523], 1426],
  ["both",    850,  0, [78448,78434], 1709],
];

function capture(mode, count, fourDigits, endSeq) {
  const fixture = new URL("./fixtures/failed.jsonl", import.meta.url);
  const [start, plan, node, batch, wave, , violation, end] =
    readFileSync(fixture, "utf8").trimEnd().split("\n").map(JSON.parse);
  const repository = "example-org/" + "a".repeat(73);
  const numbers = Array.from({ length: count }, (_, i) => i < count - fourDigits ? i + 1 : i + 1000);
  const ids = numbers.map((n) => repository + "#" + n);
  const ranked = ids.toSorted();
  const records = [start, plan];
  plan.source.repository = repository;
  plan.source.trust.owners = ["example-org"];
  plan.violating_issues = mode === "cycle" ? 0 : count;
  let seq = plan.seq + 1;
  if (mode === "invalid") {
    plan.frontier = plan.batch = ranked;
    plan.open_frontier_count = count;
    Object.assign(plan.metrics, {
      critical_path: [ranked.at(-1)], edge_density_band_ok: false, isolated_open_node_count: count,
      isolated_open_nodes: ranked, max_parallel_width: count, merged_count: 0, open_node_count: count,
    });
    // The recorded plan and batch each have their own receipt sidecar.
    seq++;
    records.push(...ranked.map((id, i) => ({ ...node, id, completed_parents: [], rank: i + 1, seq: seq++ })));
    records.push({ ...batch, members: ranked.map((id) => ({ ...batch.members[0], id })), seq: seq++ });
    seq++;
    records.push({ ...wave, ids: ranked, seq: seq++ });
  } else {
    plan.outcome = "cycle";
    plan.error_codes = mode === "both" ? ["graph.cycle", "frontmatter.invalid"] : ["graph.cycle"];
    delete plan.frontier;
    delete plan.batch;
    delete plan.metrics;
    delete plan.open_frontier_count;
  }
  if (mode !== "cycle") {
    records.push(...ids.map((subject) => ({
      ...violation, subject, seq: seq++, message: "a format key is not a key of issue-dag/2",
    })));
  }
  if (mode !== "invalid") {
    records.push(...ranked.map((subject) => ({
      ...violation, subject, seq: seq++, code: "graph.cyclic_node",
      message: subject + " is on or behind a cycle of hard edges",
    })));
  }
  records.push({ ...end, seq: endSeq });
  const stdout = records.map((row) => JSON.stringify(row)).join("\n") + "\n";
  const inventory = {
    repository, run: plan.run, totalCount: count,
    planSha256: createHash("sha256").update(stdout).digest("hex"),
    issues: numbers.map((number) => ({
      number, title: "Example", state: "OPEN", updatedAt: "2026-01-01T00:00:00Z", milestone: null,
    })),
  };
  return new FileTaskalisk({
    repository, plan: new Blob([stdout]), inventory: new Blob([JSON.stringify(inventory)]),
  });
}

for (const [mode, count, fourDigits, sizes, end] of cases) {
  const name = mode + " with " + sizes.join(" and ") + " stderr bytes";
  test(name + " accepts the recorded terminal sequence", async () => {
    const result = await capture(mode, count, fourDigits, end).read();
    assert.equal(result.kind, "diagnostics");
    assert.equal(result.issues.length, count);
  });
  for (const change of [-1, 1]) {
    test(name + " rejects a shifted end by " + change, async () => {
      await assert.rejects(capture(mode, count, fourDigits, end + change).read(),
        { name: "InvalidObservation", message: "Invalid end sequence" });
    });
  }
}

test("two oversized errors cannot both omit their receipt sidecars", async () => {
  await assert.rejects(capture("both", 850, 0, 1707).read(),
    { name: "InvalidObservation", message: "Invalid end sequence" });
});
