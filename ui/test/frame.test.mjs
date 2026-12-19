import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { FileTaskalisk } from "../dist/files.js";
import { createFrame, describeFrame, performFocus, updateFrame } from "../dist/frame.js";

const file = (name) => new Blob([readFileSync(new URL("./fixtures/" + name, import.meta.url))]);
const read = (name) => new FileTaskalisk({
  repository: "o/r",
  plan: file(name + ".jsonl"),
  ...(name === "failed" ? { inventory: file("failed.inventory.json") } : { graph: file(name + ".dag.json") }),
}).read();

const key = (key) => ({ type: "key", key });
const press = (frame, ...keys) => keys.reduce((state, k) => updateFrame(state, key(k)).frame, frame);
const reveal = [{ type: "reveal", issueId: "o/r#1" }, { type: "focus" }];
const trigger = { type: "row", from: "diagnostics", issueId: "o/r#1" };

test("a graph → diagnostics → Help → dismiss → select trace replays exactly", async () => {
  const graph = await read("full");
  function replay() {
    let frame = createFrame(graph, ["o/r#1"]);
    return ["d", "down", "?", "down", "escape", "enter"].map((k) => {
      const step = updateFrame(frame, key(k));
      frame = step.frame;
      const { layers, focus, footer, help } = describeFrame(frame);
      return [k, layers, focus, frame.selected, step.commands.map(c => c.type),
        footer[0]?.source, help[0]?.source ?? null];
    });
  }
  const trace = replay();
  const drawer = ["graph", "diagnostics"];
  const help = [...drawer, "help"];
  assert.deepEqual(trace, [
    ["d", drawer, "diagnostics", "o/r#2", ["open", "focus"], "diagnostics", null],
    ["down", drawer, "diagnostics", "o/r#2", ["move"], "diagnostics", null],
    ["?", help, "help", "o/r#2", ["open", "focus"], "help", "diagnostics"],
    ["down", help, "help", "o/r#2", ["move"], "help", "diagnostics"],
    ["escape", drawer, "diagnostics", "o/r#2", ["dismiss", "focus"], "diagnostics", null],
    ["enter", ["graph"], "viewport", "o/r#1", ["reveal", "focus"], "frame", null],
  ]);
  assert.deepEqual(replay(), trace);
});

test("Help passes through the drawer to the frame and describes the covered bindings", async () => {
  const drawer = press(createFrame(await read("full")), "d");
  const step = updateFrame(drawer, key("?"));
  assert.deepEqual(step.route, { visited: ["diagnostics", "graph"], handledBy: "graph", stoppedBy: null });
  const { footer, help } = describeFrame(step.frame);
  assert.deepEqual(help, describeFrame(drawer).footer);
  assert.deepEqual(footer.map(h => h.key), ["up", "down", "escape"]);
  assert.ok(help.some(h => h.key === "enter" && h.description === "Reveal issue"));
  assert.equal(press(step.frame, "down").overlays.at(-1).index, 1);
});

for (const [name, k] of [["explicit stop on repeated open", "d"], ["unhandled key in a blocking layer", "tab"]]) {
  test(name + " prevents the workspace from receiving input", async () => {
    const drawer = press(createFrame(await read("full")), "d");
    const step = updateFrame(drawer, key(k));
    assert.deepEqual(step.route, { visited: ["diagnostics"], handledBy: null, stoppedBy: "diagnostics" });
    assert.deepEqual(step.frame, drawer);
    assert.deepEqual(step.commands, []);
    assert.equal(step.effect, null);
  });
}

test("a covered row cannot reveal a target behind Help", async () => {
  const help = press(createFrame(await read("full")), "d", "?");
  const step = updateFrame(help, trigger);
  assert.equal(step.diagnostic, "inactive-source");
  assert.deepEqual(step.frame, help);
  assert.equal(step.effect, null);
});

test("palette typing owns repeated shortcuts, spaces and Unicode", async () => {
  const frame = press(createFrame(await read("full")), "/", "?", "d", "d", " ", "🐈", "x", "backspace");
  assert.deepEqual(frame.overlays, [{ kind: "palette", query: "?dd 🐈" }]);
  assert.equal(describeFrame(frame).focus, "palette");
  assert.equal(press(frame, "escape").overlays.length, 0);
});

test("frame-first resolves each key once and advertises the focused pane ahead of the page", async () => {
  const frame = press(createFrame(await read("full")), "tab");
  const { keyPriority, footer } = describeFrame(frame);
  assert.equal(keyPriority, "frame-first");
  assert.deepEqual(footer.filter(h => h.key === "enter"), [
    { key: "enter", source: "pane", description: "Reveal selected row" },
  ]);
  assert.deepEqual(footer.map(h => h.source), ["frame", "frame", "pane", "global", "page", "page"]);
  assert.deepEqual(updateFrame(frame, key("enter")).commands, reveal);
});

test("dismissal restores each triggering pane across nested overlays and view changes", async () => {
  const frame = press(createFrame(await read("full")), "tab", "d", "?");
  const drawer = updateFrame(frame, key("escape"));
  assert.equal(drawer.effect?.target, "diagnostics");
  const graph = updateFrame(drawer.frame, key("escape"));
  assert.equal(graph.effect?.target, "list");
  const issues = press(graph.frame, "v");
  assert.equal(issues.view, "issues");
  assert.equal(describeFrame(issues).focus, "viewport");
  assert.equal(describeFrame(press(issues, "v")).focus, "list");
});

for (const [source, keys, message] of [
  ["keyboard", ["d", "down"], key("enter")],
  ["row", ["d"], trigger],
  ["palette", ["/"], { type: "palette", issueId: "o/r#1" }],
]) {
  test(source + " reveals a hidden stable ID before requesting viewport focus", async () => {
    const frame = press(createFrame(await read("full"), ["o/r#1"]), "tab", ...keys);
    const step = updateFrame(frame, message);
    assert.deepEqual(step.commands, reveal);
    assert.equal(step.frame.selected, "o/r#1");
    assert.deepEqual(step.frame.hidden, []);
    assert.deepEqual(step.frame.overlays, []);
    assert.deepEqual(step.effect, {
      run: frame.observation.run, view: "graph", sequence: frame.sequence + 1, target: "viewport", issueId: "o/r#1",
    });
    assert.equal(step.diagnostic, null);
    assert.equal(frame.selected, "o/r#2");
    assert.deepEqual(frame.hidden, ["o/r#1"]);
    assert.ok(Object.isFrozen(step.frame) && Object.isFrozen(step.frame.panes) && Object.isFrozen(frame.overlays));
  });
}

test("a finding outside the graph reports a stale target without dismissing the drawer", async () => {
  const drawer = press(createFrame(await read("full")), "d");
  // The first finding concerns o/r#3, which has no node in the captured graph.
  const step = updateFrame(drawer, key("enter"));
  assert.equal(step.diagnostic, "stale-target");
  assert.deepEqual(step.frame, drawer);
  assert.equal(step.effect, null);
});

test("the empty graph advertises no reveal and declines a stale palette selection", async () => {
  const frame = createFrame(await read("empty"));
  assert.equal(frame.selected, null);
  assert.equal(describeFrame(frame).footer.some(h => h.key === "enter"), false);
  const step = updateFrame(press(frame, "/"), { type: "palette", issueId: "o/r#1" });
  assert.equal(step.diagnostic, "stale-target");
  assert.equal(step.effect, null);
});

test("a failed capture limits navigation to its inventory", async () => {
  const frame = press(createFrame(await read("failed")), "v", "d", "down", "enter");
  assert.equal(frame.view, "issues");
  assert.equal(frame.selected, "o/r#1");
  assert.equal(describeFrame(frame).footer.some(h => h.key === "v"), false);
});

test("focus results return once to their originating view and report failure", async () => {
  const step = updateFrame(createFrame(await read("full")), key("d"));
  assert.equal(step.effect?.target, "diagnostics");
  const message = await performFocus(step.effect, { focus: async request => request.target === "viewport" });
  assert.deepEqual(message, { type: "focus-result", request: step.effect, ok: false });
  const result = updateFrame(step.frame, message);
  assert.equal(result.diagnostic, "focus-failed");
  assert.equal(result.frame.pending, null);
  assert.equal(updateFrame(result.frame, message).diagnostic, "stale-focus");
});

test("a callback cannot retarget another view or an identical later focus request", async () => {
  const step = updateFrame(createFrame(await read("full")), key("enter"));
  assert.equal(step.effect?.view, "graph");
  const message = await performFocus(step.effect, { focus: async () => true });
  const issues = press(step.frame, "v");
  assert.equal(updateFrame(issues, message).diagnostic, "stale-focus");
  const newer = updateFrame(step.frame, key("enter"));
  const stale = updateFrame(newer.frame, message);
  assert.equal(stale.diagnostic, "stale-focus");
  assert.deepEqual(stale.frame, newer.frame);
  const ack = updateFrame(step.frame, message);
  assert.equal(ack.frame.pending, null);
  assert.equal(ack.diagnostic, null);
  assert.equal(ack.effect, null);
});

test("an empty drawer still owns input and returns to the list on dismissal", async () => {
  const drawer = press(createFrame(await read("empty")), "tab", "d", "down", "up");
  assert.equal(describeFrame(drawer).focus, "diagnostics");
  assert.equal(describeFrame(drawer).footer.some(h => h.key === "enter"), false);
  assert.deepEqual(press(drawer, "enter", "tab", "d"), drawer);
  assert.equal(describeFrame(press(drawer, "?", "escape", "escape")).focus, "list");
});

test("a rejected focus request returns a typed failure to the frame", async () => {
  const step = updateFrame(createFrame(await read("full")), key("d"));
  const message = await performFocus(step.effect, { focus: async () => { throw new Error("unavailable"); } });
  assert.equal(updateFrame(step.frame, message).diagnostic, "focus-failed");
  assert.deepEqual(message, { type: "focus-result", request: step.effect, ok: false });
});

for (const [field, value] of [
  ["run", "other"], ["sequence", 0], ["view", "issues"], ["target", "list"], ["issueId", "o/r#2"],
]) {
  test("a stale focus " + field + " cannot consume the pending request", async () => {
    const step = updateFrame(createFrame(await read("full")), key("d"));
    const request = { ...step.effect, [field]: value };
    const result = updateFrame(step.frame, { type: "focus-result", request, ok: true });
    assert.equal(result.diagnostic, "stale-focus");
    assert.equal(result.frame, step.frame);
  });
}
