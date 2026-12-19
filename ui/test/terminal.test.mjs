import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { graphemeWidth, isPackedSurface } from "@flyingrobots/bijou";
import { FileTaskalisk } from "../dist/files.js";
import { createFrame, describeFrame } from "../dist/frame.js";
import { projectScene } from "../dist/scene.js";
import { TerminalExplorer } from "../dist/terminal.js";

const file = name => new Blob([readFileSync(new URL("./fixtures/" + name, import.meta.url))]);
const read = (name = "full") => new FileTaskalisk({
  repository: "o/r", plan: file(name + ".jsonl"),
  ...(name === "failed" ? { inventory: file("failed.inventory.json") } : { graph: file(name + ".dag.json") }),
}).read();

for (const columns of [116, 38]) {
  test(columns + " columns · a diagnostic survives Help and reveals its hidden task", async () => {
    const terminal = new TerminalExplorer(createFrame(await read(), ["o/r#1"]), columns, 16);
    const trace = [];
    for (const key of ["d", "j", "?", "down", "escape", "enter"]) {
      const { commands } = await terminal.press(key);
      const { selected, pending } = terminal.frame;
      const { focus, help } = describeFrame(terminal.frame);
      trace.push([selected, focus, help[0]?.source, commands[0]?.type, pending]);
      assert.ok(terminal.screen.text.includes("Focus — " + focus), key + " → " + focus);
    }
    assert.deepEqual(trace, [
      ["o/r#2", "diagnostics", undefined, "open", null],
      ["o/r#2", "diagnostics", undefined, "move", null],
      ["o/r#2", "help", "diagnostics", "open", null],
      ["o/r#2", "help", "diagnostics", "move", null],
      ["o/r#2", "diagnostics", undefined, "dismiss", null],
      ["o/r#1", "viewport", undefined, "reveal", null],
    ]);
    assert.deepEqual(terminal.frame.hidden, []);
    assert.match(terminal.screen.text, /Selected — o\/r#1/);
    assert.match(terminal.screen.text, /Prerequisites — o\/r#2/);
  });
}

test("a real cell target selects the declared task and expires with its scene", async () => {
  const frame = createFrame(await read());
  const terminal = new TerminalExplorer(frame, 120, 20);
  const { surface, targets, text } = terminal.screen;
  assert.ok(isPackedSurface(surface));
  assert.deepEqual([surface.width, surface.height], [120, 20]);
  assert.match(text, /Wave 0/);
  assert.match(text, /Completed prerequisites/);
  assert.match(text, /o\/r#2 · done/);
  assert.match(text, /Selected — o\/r#1 · open/);
  const target = targets.find(t => t.targetNodeId === "issue:o/r#2");
  assert.equal(target.sceneHash, projectScene(frame).sceneHash);
  assert.equal(target.actionId, "reveal:o/r#2");
  assert.equal(surface.get(target.x, target.y).char, "o");
  const mismatch = await terminal.activate({ ...target, actionId: "reveal:o/r#1" });
  assert.equal(mismatch.diagnostic, "undeclared-action");
  const step = await terminal.activate(target);
  assert.deepEqual(step.commands, [{ type: "reveal", issueId: "o/r#2" }, { type: "focus" }]);
  assert.equal(terminal.frame.selected, "o/r#2");
  assert.equal((await terminal.activate(target)).diagnostic, "stale-action");
});

for (const [next, previous, list, viewport] of [["j", "k", "h", "l"], ["down", "up", "left", "right"]]) {
  test([next, previous, list, viewport].join(" ") + " navigate without losing selection on resize or view switch", async () => {
    const terminal = new TerminalExplorer(createFrame(await read("root")), 110, 18);
    await terminal.press(next);
    assert.equal(terminal.frame.selected, "o/r#1");
    terminal.resize(34, 12);
    await terminal.press(list);
    assert.match(terminal.screen.text, /Focus — list/);
    assert.match(terminal.screen.text, /> o\/r#1 · blocked/);
    await terminal.press("v");
    assert.equal(terminal.frame.view, "issues");
    assert.equal(terminal.frame.selected, "o/r#1");
    await terminal.press("tab");
    assert.equal(describeFrame(terminal.frame).focus, "list");
    await terminal.press(viewport);
    assert.match(terminal.screen.text, /Focus — viewport/);
    assert.match(terminal.screen.text, /Prerequisites — o\/r#2/);
    terminal.resize(110, 18);
    assert.equal(terminal.frame.selected, "o/r#1");
    await terminal.press(previous);
    assert.equal(terminal.frame.selected, "o/r#2");
  });
}

test("a long title wraps at cell boundaries and pages through the last relationship", async () => {
  const graph = structuredClone(await read());
  const title = "日本語👩🏽‍💻a\u0301".repeat(32) + "TAIL";
  graph.nodes[0].title = title;
  const terminal = new TerminalExplorer(createFrame(graph), 31, 10);
  assert.ok(terminal.screen.transcript.includes(title));
  const pages = [terminal.screen.text];
  for (let index = 0; index < 6; index++) {
    await terminal.press("pagedown");
    pages.push(terminal.screen.text);
  }
  const lines = pages.flatMap(page => page.split("\n"));
  assert.ok(lines.length > 10 && lines.every(line => graphemeWidth(line) <= 31));
  assert.ok(lines.every(line => !line.includes("�")));
  assert.match(pages.join("\n"), /TAIL/);
  assert.match(pages.at(-1), /Prerequisites — o\/r#2/);
  await terminal.press("home");
  assert.match(terminal.screen.text, /Selected — o\/r#1/);
});

test("a failed graph shows the inventory and withholds untrusted text on every surface", async () => {
  const terminal = new TerminalExplorer(createFrame(await read("failed")), 120, 20);
  assert.match(terminal.screen.text, /Graph unavailable/);
  assert.match(terminal.screen.text, /Open inventory/);
  await terminal.press("d");
  assert.match(terminal.screen.text, /issue\.untrusted/);
  await terminal.press("enter");
  assert.equal(terminal.frame.selected, "o/r#3");
  assert.match(terminal.screen.text, /untrusted issue/);
  assert.doesNotMatch(terminal.screen.text + terminal.screen.transcript,
    /Secret untrusted title|Hidden milestone|Compiler frontier/);
});

test("captured controls cannot move the cursor, reorder facts or inject lines", async () => {
  const graph = structuredClone(await read());
  graph.nodes[0].title = "safe\x1b[2J\x9b31m\u202e\x00title\nspoof";
  graph.findings[0].message = "safe\x1b]0;forged\x07\u2066line\u2028spoof";
  const terminal = new TerminalExplorer(createFrame(graph), 120, 20);
  const before = terminal.screen;
  await terminal.press("d");
  const after = terminal.screen;
  assert.match(before.transcript, /title spoof/);
  assert.match(after.transcript, /line spoof/);
  assert.doesNotMatch([before.text, before.transcript, after.text, after.transcript].join("").replaceAll("\n", ""),
    /[\p{Cc}\p{Bidi_Control}\u2028\u2029]/u);
});

test("a missing diagnostic target cannot activate a different row", async () => {
  const terminal = new TerminalExplorer(createFrame(await read()), 90, 14);
  await terminal.press("d");
  assert.equal((await terminal.press("enter")).diagnostic, "stale-target");
  assert.equal(describeFrame(terminal.frame).focus, "diagnostics");
  assert.equal(terminal.frame.selected, "o/r#1");
});

test("two hosts sharing an initial frame keep palette input and callbacks isolated", async () => {
  const initial = createFrame(await read());
  const first = new TerminalExplorer(initial, 44, 12);
  const second = new TerminalExplorer(initial, 44, 12);
  await Promise.all([first.press("/"), second.press("d")]);
  await first.press("j");
  await first.press("?");
  assert.deepEqual(first.frame.overlays, [{ kind: "palette", query: "j?" }]);
  await first.press("backspace");
  await first.press("down");
  await first.press("enter");
  assert.equal(first.frame.selected, "o/r#2");
  assert.deepEqual(second.frame.overlays, [{ kind: "diagnostics", index: 0 }]);
  assert.equal(second.frame.selected, "o/r#1");
  assert.ok(Object.isFrozen(first.frame) && Object.isFrozen(second.frame));
  assert.deepEqual(initial.overlays, []);
});

test("empty captures keep a readable empty state even after navigation", async () => {
  const terminal = new TerminalExplorer(createFrame(await read("empty")), 84, 14);
  await terminal.press("j");
  assert.equal(terminal.frame.selected, null);
  assert.match(terminal.screen.text, /No visible issues/);
  assert.match(terminal.screen.text, /No issue selected/);
  await terminal.press("d");
  assert.match(terminal.screen.text, /No diagnostics/);
});

test("the narrow inspector keeps words together when they fit on the next line", async () => {
  const graph = structuredClone(await read());
  graph.nodes[0].title = "Load a verified observation into Explorer";
  const terminal = new TerminalExplorer(createFrame(graph), 38, 16);
  assert.match(terminal.screen.text, /Load a\s+verified\s+observation\s+into\s+Explorer/);
});

for (const [overlay, key, columns, id] of [
  ["diagnostic", "d", 38, "o/r#3"],
  ["palette", "/", 24, "o/r#1"],
]) {
  for (const page of ["end", "pagedown"]) {
    test(overlay + " " + page + " keeps the task Enter will reveal visible", async () => {
      const terminal = new TerminalExplorer(createFrame(await read("failed")), columns, 8);
      await terminal.press(key);
      await terminal.press(page);
      const displayed = terminal.screen.text;
      await terminal.press("enter");
      assert.equal(terminal.frame.selected, id);
      assert.ok(displayed.includes("> " + id), "Expected the active row > " + id + " in\n" + displayed);
      assert.equal(describeFrame(terminal.frame).focus, "viewport");
    });
  }
}

test("paging through a long finding keeps its target visible through the last line", async () => {
  const capture = structuredClone(await read("failed"));
  capture.findings[0].message = Array.from({ length: 48 }, (_, i) => "word-" + i + ".").join(" ");
  const terminal = new TerminalExplorer(createFrame(capture), 38, 8);
  await terminal.press("d");
  const pages = [terminal.screen.text];
  for (let i = 0; i < 8; i++) {
    await terminal.press("pagedown");
    pages.push(terminal.screen.text);
  }
  assert.ok(pages.every(page => page.includes("> o/r#3")), "Page Down lost the active finding");
  const words = new Set(pages.join("\n").match(/word-\d+\./g));
  assert.deepEqual(words, new Set(capture.findings[0].message.split(" ")));
  await terminal.press("down");
  assert.match(terminal.screen.text, /> o\/r#1/);
  await terminal.press("enter");
  assert.equal(terminal.frame.selected, "o/r#1");
});
