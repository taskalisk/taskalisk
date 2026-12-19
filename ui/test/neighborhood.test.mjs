import assert from "node:assert/strict";
import { test } from "node:test";
import { dispatchAction, projectScene } from "../dist/scene.js";
import { capture, file, jsonl, node, open, rows, sceneOf, text } from "./planning-fixtures.mjs";

const preview = (...neighborhoods) => open(capture("planning/partial", { neighborhoods }));
const successors = scene => scene.nodes.filter(n => n.id.startsWith("preview:"));

async function selectOpaque(neighborhood) {
  const frame = await preview(neighborhood);
  const request = { sceneHash: projectScene(frame).sceneHash, actionId: "reveal:o/r#8", targetNodeId: "issue:o/r#8" };
  return sceneOf(dispatchAction(frame, request).frame);
}

test("an opaque focus has unknown prerequisites and preserves the compiler's remaining blockers", async () => {
  const scene = await selectOpaque(file("planning/opaque.jsonl"));
  const report = rows("planning/opaque")[1];
  assert.deepEqual(successors(scene).map(n => n.metadata.result), report.successors.items);
  assert.match(text(scene, "preview:o/r#3"), /blocked.*o\/r#1.*o\/r#2/i);
  assert.equal(node(scene, "preview-summary").metadata.predecessorCoverage, report.predecessors.coverage);
  assert.match(text(scene, "preview-summary"), /prerequisite coverage unknown/i);
  assert.match(text(scene, "prerequisites"), /unknown/i);
  assert.match(text(scene, "selection"), /opaque.*untrusted.*\(untrusted issue\)/i);
  assert.equal(node(scene, "issue:o/r#8").metadata.batch, false);
});

for (const [problem, change] of [
  ["false complete coverage", row => row.predecessors.coverage = "complete"],
  ["missing untrusted hold", row => row.focus.hold_reasons = []],
  ["run redaction", (_, end) => end.redacted = true],
]) {
  test("an opaque preview becomes unavailable with " + problem, async () => {
    const records = rows("planning/opaque");
    assert.equal(successors(await selectOpaque(jsonl(records))).length, 1);
    change(records[1], records[2]);
    const scene = await selectOpaque(jsonl(records));
    assert.match(text(scene, "preview-summary"), /unavailable/i);
    assert.deepEqual(successors(scene), []);
  });
}

test("one captured completion leaves the other blocker and keeps observed readiness unchanged", async () => {
  const frame = await preview(file("planning/preview.jsonl"));
  const { scene, sceneHash } = projectScene(frame);
  const report = rows("planning/preview")[1];
  assert.match(text(scene, "preview-summary"), /if.*o\/r#1.*coverage unknown/i);
  assert.equal(node(scene, "preview-summary").metadata.run, report.run);
  assert.equal(node(scene, "preview-summary").metadata.artifactHash, report.artifact_hash);
  assert.deepEqual(node(scene, "dependents").metadata.issueIds, ["o/r#3", "o/r#4", "o/r#5", "o/r#6"]);
  assert.deepEqual(successors(scene).map(n => n.metadata.result), report.successors.items);
  assert.match(text(scene, "preview:o/r#4"), /blocked.*o\/r#2/i);
  assert.match(text(scene, "preview:o/r#5"), /held.*parked/i);
  assert.match(text(scene, "preview:o/r#6"), /dependency-ready/i);
  assert.deepEqual(successors(scene).filter(n => /ready/i.test(n.text.value)).map(n => n.id), ["preview:o/r#6"]);
  assert.equal(node(scene, "issue:o/r#6").metadata.frontier, false);
  assert.equal(node(scene, "issue:o/r#6").metadata.state, "blocked");
  assert.ok(successors(scene).every(n => !n.actions?.length));
  const next = dispatchAction(frame, { sceneHash, actionId: "reveal:o/r#6", targetNodeId: "issue:o/r#6" }).frame;
  assert.equal(next.observation, frame.observation);
  assert.equal(text(sceneOf(next), "readiness"), "Compiler frontier — no");
  assert.match(text(sceneOf(next), "preview-summary"), /unavailable.*neighborhood/i);
  assert.deepEqual(successors(sceneOf(next)), []);
});

test("a complete repository neighborhood displays its coverage and a hypothetical result", async () => {
  const frame = await open(capture("planning/complete", { neighborhoods: [file("planning/ready.jsonl")] }));
  const scene = sceneOf(frame);
  assert.match(text(scene, "preview-summary"), /coverage complete/i);
  assert.match(text(scene, "preview:o/r#2"), /dependency-ready/i);
  assert.ok(Object.isFrozen(frame.observation.planning));
});

test("truncated roots, successor list and remaining blockers carry separate warnings", async () => {
  const scene = sceneOf(await preview(file("planning/bounded.jsonl")));
  assert.match(text(scene, "preview-summary"), /coverage unknown.*roots truncated.*1 of 4.*truncated/i);
  assert.match(text(scene, "preview:o/r#3"), /blocked.*o\/r#2.*1 of 2.*truncated/i);
  assert.deepEqual(successors(scene).map(n => n.id), ["preview:o/r#3"]);
});

test("declared dependents alone do not supply a one-completion answer", async () => {
  const scene = sceneOf(await preview());
  assert.match(text(scene, "preview-summary"), /unavailable.*neighborhood/i);
  assert.match(text(scene, "dependents"), /o\/r#4/);
  assert.deepEqual(successors(scene), []);
});

for (const [problem, change] of [
  ["mismatched hash", row => row.artifact_hash = "0".repeat(64)],
  ["wrong repository", row => row.source.repository = "o/other"],
  ["wrong roots", row => row.source.roots.pop()],
  ["wrong focus", row => row.focus.id = "o/r#2"],
  ["mixed run", row => row.run = "foreign"],
  ["duplicate successor", row => row.successors.items[0] = row.successors.items[1]],
  ["unsupported version", row => row._schema.version = "1.1.0"],
  ["false scope", row => row.successors.coverage = "complete"],
  ["invented blocker", row => row.successors.items[1].remaining_blockers.items = ["o/r#7"]],
  ["contradictory readiness", row => row.successors.items[1].after_completion = "unblocked"],
  ["missing hold", row => row.successors.items[2].hold_reasons = []],
  ["missing successor", row => row.successors.items.pop()],
  ["failed end", (_, end) => end.status = 2],
  ["redacted result", (_, end) => end.redacted = true],
  ["end gap", (_, end) => end.seq++],
]) {
  test("refuse a neighborhood with " + problem + " without losing the observed graph", async () => {
    const records = rows("planning/preview");
    change(records[1], records[2]);
    const scene = sceneOf(await preview(jsonl(records)));
    assert.match(text(scene, "preview-summary"), /unavailable/i);
    assert.deepEqual(successors(scene), []);
    assert.match(text(scene, "dependents"), /o\/r#4/);
  });
}

test("two conflicting limits for one focus fail closed independent of input order", async () => {
  const full = file("planning/preview.jsonl");
  const short = file("planning/bounded.jsonl");
  const scene = sceneOf(await preview(full, short));
  assert.match(text(scene, "preview-summary"), /unavailable.*duplicate/i);
  assert.deepEqual(successors(scene), []);
  assert.deepEqual(scene, sceneOf(await preview(short, full)));
});

test("every truncated JSON Lines prefix fails closed", async () => {
  const raw = await file("planning/preview.jsonl").text();
  const incomplete = Array.from({ length: raw.length }, (_, i) => new Blob([raw.slice(0, i)]));
  const scene = sceneOf(await preview(...incomplete));
  assert.match(text(scene, "preview-summary"), /unavailable.*invalid/i);
  assert.deepEqual(successors(scene), []);
});
