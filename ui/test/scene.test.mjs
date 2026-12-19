import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  compareUiSceneLowerings, hashUiSceneValue, lowerBijouBlockToUiScene, lowerUiSceneToBrowserProof,
  lowerUiSceneToTerminalProof, validateUiSceneIr,
} from "@flyingrobots/bijou";
import { FileTaskalisk } from "../dist/files.js";
import { createFrame, describeFrame, updateFrame } from "../dist/frame.js";
import { dispatchAction, projectScene } from "../dist/scene.js";

const file = name => new Blob([readFileSync(new URL("./fixtures/" + name, import.meta.url))]);
const read = name => new FileTaskalisk({
  repository: "o/r", plan: file(name + ".jsonl"),
  ...(name === "failed" ? { inventory: file("failed.inventory.json") } : { graph: file(name + ".dag.json") }),
}).read();
const press = (frame, ...keys) => keys.reduce((f, key) => updateFrame(f, { type: "key", key }).frame, frame);
const node = (scene, id) => scene.nodes.find(n => n.id === id);
const text = (scene, id) => node(scene, id)?.text?.value;
const rows = scene => scene.nodes.filter(n => n.id.startsWith("issue:"));
const keys = scene => scene.actions.flatMap(a => a.keybindings);
const request = (frame, actionId, targetNodeId) => ({ sceneHash: projectScene(frame).sceneHash, actionId, targetNodeId });

test("one validated Block projection supplies both lowerers with the same labels and action targets", async () => {
  const { block, scene, sceneHash } = projectScene(createFrame(await read("root")));
  const { sourceHash, ...body } = block;
  assert.equal(block.artifactVersion, "bijou-block/1");
  assert.equal(sourceHash, hashUiSceneValue(body));
  assert.equal(scene.sourceHash, sourceHash);
  assert.deepEqual(scene.actions, lowerBijouBlockToUiScene(block).actions);
  assert.deepEqual([...new Set(scene.nodes.map(n => n.kind))], ["group", "text"]);
  assert.deepEqual(validateUiSceneIr(scene), { ok: true, issues: [] });
  assert.equal(hashUiSceneValue(JSON.parse(JSON.stringify(scene))), sceneHash);
  const terminal = lowerUiSceneToTerminalProof(scene);
  const browser = lowerUiSceneToBrowserProof(scene);
  assert.equal(terminal.receipt.sceneHash, sceneHash);
  assert.equal(browser.receipt.sceneHash, sceneHash);
  assert.deepEqual(terminal.receipt.actionIds, browser.receipt.actionIds);
  const { findings } = compareUiSceneLowerings(terminal.lowering, browser.lowering);
  const labels = findings.filter(f => f.fact === "text");
  assert.equal(labels.length, block.fields.length);
  assert.ok(labels.length > 0 && labels.every(f => f.terminal && f.status === "equal"));
  assert.deepEqual(findings.filter(f => f.fact === "action").map(f => [f.browser, f.nodeId]),
    scene.actions.map(a => [a.id, a.targetNodeId]));
});

test("rooted waves distinguish declared links from the compiler frontier and batch", async () => {
  const { scene } = projectScene(createFrame(await read("root")));
  assert.deepEqual(rows(scene).map(({ parentId, metadata: m }) =>
    [parentId, m.issueId, m.state, m.status, m.frontier, m.batch]), [
    ["wave:0", "o/r#2", "open", "open", true, true],
    ["wave:1", "o/r#1", "blocked", "open", false, false],
  ]);
  assert.match(text(scene, "scope"), /o\/r#1.*dependents may be incomplete/i);
  assert.deepEqual(["prerequisites", "dependents", "readiness"].map(id => text(scene, id)),
    ["Prerequisites — none", "Dependents — o/r#1", "Compiler frontier — yes"]);
  assert.equal(scene.bindings.find(b => b.targetNodeId === "readiness")?.source.path, "observation.frontier");
  assert.deepEqual(node(scene, "dependencies").metadata.residual, { name: "graph-layout", fallback: "dependencies" });
});

test("filtering a list hides its actions but keeps the selected issue’s captured prerequisites", async () => {
  const frame = press(createFrame(await read("root"), ["o/r#2"]), "v");
  const { scene } = projectScene(frame);
  assert.deepEqual(rows(scene).map(n => [n.id, n.actions]), [["issue:o/r#1", ["reveal:o/r#1"]]]);
  assert.equal(text(scene, "prerequisites"), "Prerequisites — o/r#2");
  assert.equal(text(scene, "readiness"), "Compiler frontier — no");
  assert.ok(!scene.actions.some(a => a.id === "reveal:o/r#2"));
});

test("selection, inspector, focus and winning hints change in one typed row step", async () => {
  const frame = press(createFrame(await read("root")), "tab");
  const before = projectScene(frame);
  assert.equal(node(before.scene, "hint:enter").metadata.source, "pane");
  const step = dispatchAction(frame, request(frame, "reveal:o/r#1", "issue:o/r#1"));
  assert.deepEqual(step, updateFrame(frame, { type: "row", from: "graph", issueId: "o/r#1" }));
  const after = projectScene(step.frame);
  assert.notEqual(after.sceneHash, before.sceneHash);
  assert.equal(node(after.scene, "selection").metadata.issueId, "o/r#1");
  assert.equal(node(after.scene, after.scene.rootNodeId).metadata.focus, "viewport");
  assert.equal(node(after.scene, "hint:enter").metadata.source, "page");
  assert.deepEqual(keys(after.scene), describeFrame(step.frame).footer.map(h => h.key));
});

test("Help describes the covered drawer and exposes only its own navigation", async () => {
  const frame = press(createFrame(await read("root")), "d", "?", "down");
  const { scene } = projectScene(frame);
  assert.deepEqual(scene.actions.map(a => a.id), ["key:up", "key:down", "key:escape"]);
  assert.equal(node(scene, "help:down").metadata.current, true);
  assert.equal(node(scene, "help:down").metadata.source, "diagnostics");
  assert.equal(node(scene, "help").metadata.residual.fallback, "help");
  assert.deepEqual(dispatchAction(frame, request(frame, "key:escape", "hint:escape")).frame, press(frame, "escape"));
});

test("empty results have no selection, reveal or inferred readiness", async () => {
  const { scene } = projectScene(createFrame(await read("empty")));
  assert.deepEqual(rows(scene), []);
  assert.equal(text(scene, "selection"), "No issue selected");
  assert.equal(text(scene, "empty"), "No visible issues");
  assert.equal(node(scene, "readiness"), undefined);
  assert.ok(!keys(scene).includes("enter"));
});

test("a failed plan labels malformed and untrusted inventory without a graph or scheduling facts", async () => {
  const { scene, block } = projectScene(createFrame(await read("failed")));
  assert.deepEqual(rows(scene).map(({ metadata: m }) => [m.issueId, m.malformed, m.untrusted, m.frontier]),
    [["o/r#1", true, false, null], ["o/r#3", false, true, null]]);
  assert.match(text(scene, "scope"), /graph unavailable.*frontmatter.invalid/i);
  assert.equal(node(scene, "dependencies"), undefined);
  assert.equal(node(scene, "readiness"), undefined);
  assert.match(text(scene, "finding:1"), /frontmatter.violation/);
  assert.doesNotMatch(JSON.stringify({ scene, block }), /Secret untrusted title|Hidden milestone/);
});

test("completed parents retain missing evidence and stay distinct from opaque blockers", async () => {
  const graph = await read("full");
  const [child, parent] = graph.nodes;
  const { scene } = projectScene(createFrame({ ...graph, nodes: [{ ...child, opaque: true }, parent] }));
  assert.match(text(scene, "issue:o/r#1"), /opaque/i);
  assert.match(text(scene, "issue:o/r#2"), /title unavailable/i);
  assert.deepEqual(rows(scene).map(({ metadata: m }) => [m.state, m.opaque, m.untrusted]),
    [["open", true, false], ["done", null, null]]);
  assert.equal(text(scene, "prerequisites"), "Prerequisites — o/r#2");
});

test("a completed prerequisite inherits a mixed-case trust finding in its row and inspector", async () => {
  const graph = await read("full");
  const parent = "o/r#2";
  const finding = { code: "issue.untrusted", subject: "O/r#2", message: "Failed the trust gate" };
  const flagged = { ...graph, findings: [...graph.findings, finding] };
  const select = observation => projectScene(createFrame(observation, ["o/r#1"]));
  const { scene } = select(flagged);
  const facts = node(scene, "issue:" + parent).metadata;
  // C3 treats a referenced untrusted issue as opaque even when the DAG omits both flags.
  assert.deepEqual([facts.untrusted, facts.opaque, text(scene, "issue:" + parent), text(scene, "selection")], [
    true, true, "> o/r#2 · done · opaque · untrusted · (untrusted issue)",
    "Selected — o/r#2 · done · opaque · untrusted · (untrusted issue)",
  ]);
  const unknown = node(select(graph).scene, "issue:" + parent).metadata;
  assert.deepEqual([unknown.untrusted, unknown.opaque], [null, null]);
  const [child, completed] = graph.nodes;
  const withTitle = select({ ...flagged, nodes: [child, { ...completed, title: "Private title" }] });
  assert.doesNotMatch(JSON.stringify(withTitle), /Private title/);
});

test("duplicate findings are independently addressable and absent subjects have no reveal", async () => {
  const graph = await read("full");
  const findings = [...graph.findings, graph.findings[1], { subject: null, code: "notice", message: "No subject" }];
  const frame = press(createFrame({ ...graph, findings }, ["o/r#1"]), "d");
  const { scene } = projectScene(frame);
  assert.equal(node(scene, "finding:0").actions, undefined);
  assert.equal(node(scene, "finding:5").actions, undefined);
  assert.ok(!keys(scene).includes("enter"));
  assert.equal(text(scene, "finding:1"), text(scene, "finding:4"));
  assert.notDeepEqual(node(scene, "finding:1").actions, node(scene, "finding:4").actions);
  const [actionId] = node(scene, "finding:4").actions;
  assert.equal(dispatchAction(frame, request(frame, actionId, "finding:4")).frame.selected, "o/r#1");
});

test("a mixed-case diagnostic reveals the hidden inventory ID through Enter and row actions", async () => {
  const plan = (await file("failed.jsonl").text()).replaceAll("o/r#3", "O/R#3");
  const inventory = JSON.parse(await file("failed.inventory.json").text());
  inventory.planSha256 = createHash("sha256").update(plan).digest("hex");
  const capture = await new FileTaskalisk({
    repository: "o/r", plan: new Blob([plan]), inventory: new Blob([JSON.stringify(inventory)]),
  }).read();
  const frame = press(createFrame(capture, ["o/r#3"]), "d");
  const { scene, sceneHash } = projectScene(frame);
  const invoke = (actionId, targetNodeId) => dispatchAction(frame, { sceneHash, actionId, targetNodeId });
  const steps = [updateFrame(frame, { type: "key", key: "enter" }),
    invoke("key:enter", "hint:enter"), invoke("diagnose:0", "finding:0")];
  assert.deepEqual(steps.map(step => step.diagnostic), [null, null, null]);
  assert.deepEqual(steps.map(({ frame, effect }) => [frame.selected, frame.hidden, effect.issueId]),
    Array(3).fill(["o/r#3", [], "o/r#3"]));
  assert.equal(node(scene, "finding:0").metadata.issueId, "o/r#3");
  assert.match(text(scene, "finding:0"), /O\/R#3 failed the trust gate/);
  assert.equal(invoke("DIAGNOSE:0", "finding:0").diagnostic, "undeclared-action");
  assert.equal(invoke("diagnose:0", "FINDING:0").diagnostic, "undeclared-action");
});

test("the palette can reveal a hidden issue without a renderer constructing a message", async () => {
  const frame = press(createFrame(await read("root"), ["o/r#1"]), "/", "1");
  assert.match(text(projectScene(frame).scene, "query"), /1/);
  assert.deepEqual(dispatchAction(frame, request(frame, "choose:o/r#1", "choice:o/r#1")),
    updateFrame(frame, { type: "palette", issueId: "o/r#1" }));
});

test("an obsolete action cannot run after its row is covered or its key retargeted", async () => {
  const frame = createFrame(await read("root"));
  const next = press(frame, "d");
  for (const event of [request(frame, "reveal:o/r#2", "issue:o/r#2"), request(frame, "key:enter", "hint:enter")]) {
    const step = dispatchAction(next, event);
    assert.equal(step.diagnostic, "stale-action");
    assert.equal(step.frame, next);
    assert.deepEqual(step.commands, []);
    assert.equal(step.effect, null);
  }
});

for (const [actionId, target] of [["invented", "issue:o/r#1"], ["reveal:o/r#1", "issue:o/r#2"]]) {
  test("an undeclared action and target pair is inert for " + actionId, async () => {
    const frame = createFrame(await read("root"));
    const step = dispatchAction(frame, request(frame, actionId, target));
    assert.equal(step.diagnostic, "undeclared-action");
    assert.equal(step.frame, frame);
    assert.deepEqual(step.commands, []);
    assert.equal(step.effect, null);
  });
}

test("long references remain distinct through lowering and hostile titles stay literal", async () => {
  const graph = await read("empty");
  const [issue] = (await read("root")).nodes;
  const nodes = [1, 2].map(n => ({ ...issue, id: "o/" + "r".repeat(100) + "#" + n, title: "<em>\n\u001b\u202E" }));
  const { scene } = projectScene(createFrame({ ...graph, nodes }));
  assert.deepEqual(rows(scene).map(n => n.id), nodes.map(n => "issue:" + n.id));
  assert.doesNotMatch(JSON.stringify(scene), /\\u001b|\u202E|\\n/u);
  const html = lowerUiSceneToBrowserProof(scene).lowering.markup;
  assert.ok(html.includes("&lt;em&gt;") && !html.includes("<em>"));
  const { surface } = lowerUiSceneToTerminalProof(scene).lowering;
  const y = rows(scene)[1].layout.y;
  assert.ok(Array.from({ length: surface.width }, (_, x) => surface.get(x, y).char).join("").includes(nodes[1].id));
});

test("equivalent filter sets project in capture order and produce one deterministic hash", async () => {
  const graph = await read("full");
  const hashes = [["o/r#1", "o/r#3"], ["o/r#3", "o/r#1"], ["o/r#1", "o/r#3", "o/r#1"]]
    .map(ids => projectScene(createFrame(graph, ids)).sceneHash);
  assert.equal(new Set(hashes).size, 1);
});

test("wide titles survive both the selected issue row and inspector on the terminal", async () => {
  const graph = await read("root");
  const title = "東京".repeat(55) + "🚢🐋";
  const nodes = [{ ...graph.nodes[0], title }, graph.nodes[1]];
  const { scene } = projectScene(createFrame({ ...graph, nodes }));
  const terminal = lowerUiSceneToTerminalProof(scene);
  const browser = lowerUiSceneToBrowserProof(scene);
  const { findings } = compareUiSceneLowerings(terminal.lowering, browser.lowering);
  const labels = findings.filter(f => f.fact === "text" && f.browser?.includes(title));
  assert.deepEqual(labels.map(f => [f.nodeId, f.gap ?? f.status]),
    [["issue:o/r#2", "equal"], ["selection", "equal"]]);
});
