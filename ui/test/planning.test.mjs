import assert from "node:assert/strict";
import { test } from "node:test";
import {
  compareUiSceneLowerings, lowerUiSceneToBrowserProof, lowerUiSceneToTerminalProof,
} from "@flyingrobots/bijou";
import { dispatchAction, projectScene } from "../dist/scene.js";
import { advice, capture, file, guide, jsonl, node, open, press, rows, sceneOf, text } from "./planning-fixtures.mjs";

test("opt-in planning uses existing key actions, overlay priority and stale-scene protection", async () => {
  const frame = await open(capture("planning/partial", {}));
  const { scene, sceneHash } = projectScene(frame);
  assert.equal(node(scene, scene.rootNodeId).metadata.perspective, "explore");
  assert.equal(node(scene, scene.rootNodeId).metadata.planningProfile, rows("planning/partial")[1].planning_profile);
  assert.match(text(scene, "perspective"), /Explore/);
  const action = { sceneHash, actionId: "key:c", targetNodeId: "hint:c" };
  const critical = dispatchAction(frame, action).frame;
  assert.equal(critical.perspective, "critical");
  assert.equal(critical.selected, frame.selected);
  assert.equal(dispatchAction(critical, action).diagnostic, "stale-action");
  assert.equal(press(press(critical, "?"), "p").perspective, "critical");
  assert.equal(press(press(critical, "p"), "e").perspective, "explore");
  assert.equal(node(sceneOf(await open(capture("planning/partial"))), "perspective"), undefined);
  const failed = await open({
    repository: "o/r", plan: file("failed.jsonl"), inventory: file("failed.inventory.json"),
    planning: { guide: advice(guide()) },
  });
  assert.deepEqual(press(failed, "p"), failed);
  assert.doesNotMatch(JSON.stringify(sceneOf(failed)), /Example planning agent|plan-batch|perspective|preview/);
});

for (const name of ["planning/partial", "planning/complete"]) {
  test(name + " projects the two Rust paths verbatim with estimate coverage", async () => {
    const { metrics, planning_profile } = rows(name)[1];
    const scene = sceneOf(press(await open(capture(name, {})), "c"));
    assert.match(text(scene, "perspective"), /Critical path/);
    assert.equal(node(scene, scene.rootNodeId).metadata.planningProfile, planning_profile);
    assert.deepEqual(node(scene, "count-path").metadata.issueIds, metrics.critical_path);
    assert.deepEqual(node(scene, "weighted-path").metadata.issueIds, metrics.weighted_critical_path);
    assert.ok(text(scene, "count-path").includes(metrics.critical_path_length + " tasks"));
    assert.ok(text(scene, "weighted-path").includes(metrics.weighted_critical_path_hours + " h"));
    assert.equal(node(scene, "weighted-path").metadata.defaultSizeHours, metrics.default_size_hours);
    assert.ok(text(scene, "weighted-path").includes(metrics.weighted_critical_path.join(" → ")));
    assert.ok(text(scene, "count-path").includes(metrics.critical_path.join(" → ")));
    const missing = rows(name).filter(row => row.size_hours === null).map(row => row.id);
    assert.deepEqual(node(scene, "estimates").metadata.missing, missing);
    assert.equal(node(scene, "preview-summary"), undefined);
  });
}

test("weighted default stays distinct from a known estimate on a rooted path", async () => {
  const scene = sceneOf(press(await open(capture("planning/partial", {})), "c"));
  assert.match(text(scene, "scope"), /Rooted.*incomplete/i);
  assert.match(text(scene, "weighted-path"), /21 h.*20 h known.*1 missing.*default.*1 h/i);
  assert.match(text(scene, "estimates"), /missing.*o\/r#1.*o\/r#8/i);
});

// Rust's issue-dag rule L4 bounds explicit sizes. rank_with_profile includes
// the recorded default for each missing estimate on the reported path.
for (const [problem, edit] of [
  ["negative estimate", records => records.find(row => row.id === "o/r#2").size_hours = -1],
  ["zero estimate", records => records.find(row => row.id === "o/r#2").size_hours = 0],
  ["out-of-range estimate", records => records.find(row => row.id === "o/r#2").size_hours = 2_147_483_648],
  ["omitted default", records => records[1].metrics.weighted_critical_path_hours = 20],
  ["inflated total", records => records[1].metrics.weighted_critical_path_hours = 22],
]) {
  test("refuse inconsistent effort evidence with " + problem, async () => {
    const records = rows("planning/partial");
    edit(records);
    await assert.rejects(open(capture("planning/partial", {}, jsonl(records))),
      { name: "InvalidObservation", message: /estimate|weighted path/i });
  });
}

test("an unprofiled capture keeps the count and never assigns zero hours to unknown effort", async () => {
  const frame = await open(capture("root", {}));
  const scene = sceneOf(press(frame, "c"));
  assert.match(text(scene, "count-path"), /2 tasks.*o\/r#2.*o\/r#1/);
  assert.match(text(scene, "weighted-path"), /unavailable.*profile/i);
  assert.match(text(scene, "estimates"), /missing.*o\/r#2.*o\/r#1/i);
  assert.doesNotMatch(text(scene, "count-path"), /0 h/);
  assert.equal(node(scene, scene.rootNodeId).metadata.planningProfile, null);
});

test("the compiler batch and frontier remain available without advice", async () => {
  const scene = sceneOf(press(await open(capture("planning/partial", {})), "p"));
  const plan = rows("planning/partial")[1];
  assert.match(text(scene, "perspective"), /Plan/);
  assert.match(text(scene, "plan-batch"), /Compiler batch.*o\/r#1.*o\/r#2/);
  assert.deepEqual(node(scene, "plan-batch").metadata.issueIds, plan.batch);
  assert.deepEqual(node(scene, "plan-frontier").metadata.issueIds, plan.frontier);
  assert.match(text(scene, "proposal-status"), /unavailable.*guide/i);
  assert.doesNotMatch(JSON.stringify(scene), /\[AI\]/);
});

for (const [key, label] of [["e", "Explore"], ["c", "Critical path"], ["p", "Plan"]]) {
  test(label + " emits the same evidence and navigation for both scene lowerers", async () => {
    const frame = await open(capture("planning/partial", {
      guide: advice(guide()), neighborhoods: [file("planning/preview.jsonl")],
    }));
    const { scene, block, sceneHash } = projectScene(press(frame, key));
    const terminal = lowerUiSceneToTerminalProof(scene);
    const browser = lowerUiSceneToBrowserProof(scene);
    const findings = compareUiSceneLowerings(terminal.lowering, browser.lowering).findings;
    const labels = findings.filter(f => f.fact === "text");
    assert.equal(labels.length, block.fields.length);
    assert.ok(labels.some(f => f.terminal?.includes(label)));
    assert.ok(labels.every(f => f.status === "equal"));
    assert.deepEqual(terminal.receipt.actionIds, browser.receipt.actionIds);
    assert.equal(browser.receipt.sceneHash, sceneHash);
    assert.equal(terminal.receipt.sceneHash, sceneHash);
    assert.ok(scene.actions.some(a => a.id === "key:" + key && a.targetNodeId === "hint:" + key));
  });
}
