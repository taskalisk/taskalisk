import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  compileGraphqlBijouBlock,
  hashUiSceneValue,
  lowerBijouBlockToUiScene,
  validateUiSceneIr,
} from "@flyingrobots/bijou";
import { bindTargets, prove } from "./proof.js";

const sourceName = "diagnostic.graphql";
const graphql = readFileSync(new URL("../diagnostic.graphql", import.meta.url), "utf8");
const terminal = { kind: "bijou-terminal", cols: 40, rows: 4 } as const;
const browser = { kind: "geordi-browser", width: 640, height: 160 } as const;

function freeze(value: object): void {
  for (const item of Object.values(value)) {
    if (item !== null && typeof item === "object") freeze(item);
  }
  Object.freeze(value);
}

function fixture() {
  const block = compileGraphqlBijouBlock(graphql, { sourceName });
  freeze(block);
  return block;
}

test("the GraphQL compiler stays terminal-only while binding derives a new scene identity", () => {
  const block = fixture();
  const before = hashUiSceneValue(block);
  assert.throws(
    () => compileGraphqlBijouBlock(graphql.replace("bijou-terminal", "geordi-browser")),
    /Unsupported GraphQL Bijou block target kind: geordi-browser/,
  );
  const scene = bindTargets(block);
  assert.equal(hashUiSceneValue(block), before);
  assert.equal(block.artifactVersion, "bijou-block/1");
  assert.deepEqual(block.targetProfiles, [terminal]);
  assert.notEqual(scene.id, block.id);
  assert.equal(scene.sourceHash, block.sourceHash);
  assert.deepEqual(scene, {
    ...lowerBijouBlockToUiScene(block),
    id: scene.id,
    targetProfiles: [terminal, browser],
  });
  assert.deepEqual(validateUiSceneIr(scene).issues, []);
});

test("both proof lowerers and receipts identify the same frozen scene", () => {
  const block = fixture();
  const scene = bindTargets(block);
  freeze(scene);
  const expected = hashUiSceneValue(scene);
  const { terminal, browser, report } = prove(block, scene);
  assert.equal(terminal.sceneHash, expected);
  assert.equal(browser.sceneHash, expected);
  assert.equal(report.sceneHash, expected);
  assert.equal(report.terminal.sceneHash, expected);
  assert.equal(report.browser.sceneHash, expected);
  assert.equal(report.parity.sceneHash, expected);
  assert.equal(report.terminal.outputs.terminal?.surfaceHash, terminal.surfaceHash);
  assert.equal(report.browser.outputs.browser?.witnessHash, hashUiSceneValue(browser.markup));
});

test("the Surface and HTML retain the selected issue, finding and severity", () => {
  const block = fixture();
  const { terminal, browser, report } = prove(block, bindTargets(block));
  assert.equal(terminal.surface.width, 40);
  assert.match(browser.markup, /<span [^>]*data-bijou-node-id="example\/atlas#42"[^>]*data-bijou-action="open-issue"/);
  const texts = report.parity.findings.filter(f => f.fact === "text");
  assert.deepEqual(texts.map(f => [f.nodeId, f.status, f.terminal, f.browser]), [
    ["example/atlas#42", "equal", "Open example/atlas#42", "Open example/atlas#42"],
    ["severity", "equal", "Error", "Error"],
    ["finding", "equal", "Unresolved prerequisite", "Unresolved prerequisite"],
    ["selection", "equal", "Selected", "Selected"],
  ]);
  assert.deepEqual(report.terminal.actionIds, ["open-issue"]);
  assert.deepEqual(report.browser.actionIds, ["open-issue"]);
  assert.deepEqual(report.parity.findings.filter(f => f.fact === "action"), [{
    nodeId: "example/atlas#42", fact: "action", status: "gap",
    gap: "browser-only-fact", browser: "open-issue",
  }]);
});

test("independent compilations reproduce the recorded source, receipts and findings", () => {
  const run = () => {
    const block = fixture();
    return prove(block, bindTargets(block)).report;
  };
  const report = run();
  assert.deepEqual(run(), report);
  assert.deepEqual(report, JSON.parse(readFileSync(new URL("../evidence.json", import.meta.url), "utf8")));
});

for (const missing of [terminal.kind, browser.kind]) {
  test("refuses a scene missing " + missing, () => {
    const block = fixture();
    const scene = bindTargets(block);
    const targetProfiles = scene.targetProfiles.filter(p => p.kind !== missing);
    assert.throws(() => prove(block, { ...scene, targetProfiles }), new RegExp(missing));
  });
}

for (const targetNodeId of ["absent", "severity"]) {
  test("refuses a missing or redirected action target " + targetNodeId, () => {
    const block = fixture();
    const scene = bindTargets(block);
    const actions = scene.actions.map(a => ({ ...a, targetNodeId }));
    assert.throws(() => prove(block, { ...scene, actions }), /action.target/i);
  });
}

test("refuses an unsupported image node", () => {
  const block = fixture();
  const scene = bindTargets(block);
  const nodes = scene.nodes.map(n => n.id === "finding" ? { ...n, kind: "image" as const } : n);
  assert.throws(() => prove(block, { ...scene, nodes }), /image/);
});

test("rejects clipping even when Bijou identifies it as a presentation gap", () => {
  const block = fixture();
  const scene = bindTargets(block);
  const nodes = scene.nodes.map(n => n.id === "severity" ? { ...n, layout: { x: 38, y: 1 } } : n);
  assert.throws(() => prove(block, { ...scene, nodes }), /text-clipped/);
});

test("rejects missing selection text even when both targets agree", () => {
  const block = fixture();
  const scene = bindTargets(block);
  const nodes = scene.nodes.filter(n => n.id !== "selection").map(n =>
    n.kind === "group" ? { ...n, children: n.children?.filter(id => id !== "selection") ?? [] } : n,
  );
  const sourceMap = scene.sourceMap.filter(entry => entry.nodeId !== "selection");
  const i18nUses = scene.i18nUses.filter(use => use.nodeId !== "selection");
  assert.throws(() => prove(block, { ...scene, nodes, sourceMap, i18nUses, bindings: [] }), /selection/);
});
