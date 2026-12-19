import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { emitKeypressEvents } from "node:readline";
import { PassThrough, Writable } from "node:stream";
import { test } from "node:test";
import { openTerminal } from "../dist/terminal-node.js";

const file = name => new Blob([readFileSync(new URL("./fixtures/" + name, import.meta.url))]);
const files = () => ({ repository: "o/r", plan: file("full.jsonl"), graph: file("full.dag.json") });

// The only fake is the terminal device. Node still decodes the byte stream.
function device(onFrame = () => {}) {
  const input = Object.assign(new PassThrough(), {
    isTTY: true, isRaw: false,
    setRawMode(raw) { this.isRaw = raw; return this; },
  });
  const frames = [];
  const output = Object.assign(new Writable({
    write(chunk, _encoding, done) { frames.push(chunk.toString()); onFrame(chunk.toString()); done(); },
  }), { columns: 100, rows: 18, isTTY: true });
  return { input, output, term: "xterm", frames };
}

test("a redirected stream receives one complete readable transcript without terminal controls", async () => {
  const io = device();
  io.output.isTTY = false;
  await openTerminal(files(), io);
  const text = io.frames.join("");
  assert.match(text, /Wave 0[\s\S]+Completed prerequisites/);
  assert.match(text, /Prerequisites — o\/r#2/);
  assert.doesNotMatch(text, /\x1b/);
  assert.equal(io.input.listenerCount("data"), 0);
  assert.equal(io.input.isRaw, false);
});

test("a dumb terminal stays out of raw mode", async () => {
  const io = device();
  await openTerminal(files(), { ...io, term: "dumb" });
  assert.match(io.frames.join(""), /Selected — o\/r#1/);
  assert.doesNotMatch(io.frames.join(""), /\x1b/);
  assert.equal(io.input.isRaw, false);
});

test("a byte trace uses arrow keys, restores the terminal on quit and leaves no input handlers", async () => {
  const io = device();
  io.input.end("\x1b[B\t?"); // EOF closes the session after all pending keys
  await openTerminal(files(), io);
  const text = io.frames.join("");
  assert.match(text, /Selected — o\/r#2/);
  assert.match(text, /Focus — list/);
  assert.match(text, /Focus — help/);
  assert.ok(text.includes("\x1b[?1049h") && text.endsWith("\x1b[?1049l"));
  assert.equal(io.input.isRaw, false);
  assert.equal(io.input.listenerCount("data"), 0);
  assert.equal(io.output.listenerCount("resize"), 0);
});

test("quit stops input immediately and preserves an already raw terminal", async () => {
  const io = device();
  io.input.setRawMode(true);
  io.input.end("qj");
  await openTerminal(files(), io);
  assert.match(io.frames.join(""), /Selected — o\/r#1/);
  assert.doesNotMatch(io.frames.join(""), /Selected — o\/r#2/);
  assert.equal(io.input.isRaw, true);
});

test("a failed paint restores raw mode and removes session listeners", async () => {
  const io = device();
  io.output.write = () => { throw new Error("paint rejected"); };
  await assert.rejects(openTerminal(files(), io), /paint rejected/);
  assert.equal(io.input.isRaw, false);
  assert.equal(io.input.listenerCount("data"), 0);
  assert.equal(io.output.listenerCount("resize"), 0);
});

test("a rejected capture cannot start an interactive session", async () => {
  const io = device();
  io.input.end("q");
  await assert.rejects(openTerminal({ ...files(), graph: file("empty.dag.json") }, io));
  assert.deepEqual(io.frames, []);
  assert.equal(io.input.isRaw, false);
});

test("a lone Escape byte closes only Help and leaves the diagnostic row active", async () => {
  // Schedule a second decoder after the host sees Escape. Its keypress
  // marks the end of Node's Escape ambiguity window without a fixed sleep.
  const marker = new PassThrough();
  emitKeypressEvents(marker);
  marker.once("keypress", () => io.input.end("q"));
  const io = device(text => {
    if (text.includes("Focus — help")) marker.write("\x1b");
  });
  io.input.write("dj?\x1b");
  await openTerminal(files(), io);
  marker.destroy();
  const trace = io.frames.join("");
  assert.match(trace, /Focus — help[\s\S]*Focus — diagnostics[\s\S]*> o\/r#1/);
  assert.ok(trace.endsWith("\x1b[?1049l"));
  assert.equal(io.input.isRaw, false);
});

test("terminal restoration is the last write when input fails during a task change", async () => {
  const io = device(text => {
    if (text.includes("Selected — o/r#1")) {
      // Let the first paint finish and inject the fault during the focus effect.
      setImmediate(() => {
        io.input.write("j");
        queueMicrotask(() => io.input.emit("error", new Error("read failed")));
      });
    }
  });
  await assert.rejects(openTerminal(files(), io), /read failed/);
  await new Promise(resolve => setImmediate(resolve));
  const writes = io.frames.map(text => text.startsWith("\x1b[H") ? "paint" : text);
  assert.equal(writes.at(-1), "\x1b[?25h\x1b[?1049l", "Last write must restore the shell " + JSON.stringify(writes));
  assert.equal(io.input.isRaw, false);
});
