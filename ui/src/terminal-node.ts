import { emitKeypressEvents, type Key } from "node:readline";
import { PassThrough } from "node:stream";
import type { ReadStream, WriteStream } from "node:tty";
import { FileTaskalisk, type CaptureFiles } from "./files.js";
import { createFrame } from "./frame.js";
import { TerminalExplorer } from "./terminal.js";

export interface TerminalIO {
  readonly input: ReadStream;
  readonly output: WriteStream;
  readonly term: string | undefined;
}

function write(output: WriteStream, text: string): Promise<void> {
  return new Promise((resolve, reject) => {
    // A Writable reports a failed write to its callback and then emits
    // "error", including when the transcript is redirected to a pipe.
    output.once("error", reject);
    try {
      output.write(text, error => {
        if (error) return reject(error);
        output.off("error", reject);
        resolve();
      });
    } catch (error) {
      output.off("error", reject);
      reject(error);
    }
  });
}

const enter = "\x1b[?1049h\x1b[?25l";
const leave = "\x1b[?25h\x1b[?1049l";

async function interact(terminal: TerminalExplorer, { input, output }: TerminalIO) {
  // Node's key decoder owns internal listeners. Attach it to a private
  // stream so another host never inherits its state or pending Escape.
  const decoder = new PassThrough();
  emitKeypressEvents(decoder);
  const raw = input.isRaw;
  const flowing = input.readableFlowing;
  let stopped = false;
  function display() {
    // An input failure can close the session during an awaited focus effect.
    if (!stopped) return write(output, "\x1b[H\x1b[2J" + terminal.screen.text.replaceAll("\n", "\r\n"));
  }
  let stop!: () => void;
  let fail!: (error: Error) => void;
  const ended = new Promise<void>((resolve, reject) => {
    stop = () => { stopped = true; resolve(); };
    fail = error => { stopped = true; reject(error); };
  });

  // Decode immediately, but finish each command and its focus effect before
  // the next key, resize or EOF. A single read may contain several keys.
  let pending = Promise.resolve();
  function enqueue(action: () => Promise<void> | void) {
    pending = pending.then(() => { if (!stopped) return action(); }).catch(fail);
  }
  const data = (bytes: Buffer) => decoder.write(bytes);
  const end = () => enqueue(stop);
  const resize = () => enqueue(() => {
    terminal.resize(output.columns, output.rows);
    return display();
  });
  function keypress(text: string | undefined, key: Key) {
    enqueue(async () => {
      const typing = terminal.frame.overlays.at(-1)?.kind === "palette";
      if ((key.ctrl && (key.name === "c" || key.name === "d")) || (!typing && text === "q")) {
        stop();
        return;
      }
      // Node marks a lone Escape as Meta after its ambiguity timeout.
      if (key.ctrl || (key.meta && key.sequence !== "\x1b")) return;
      const name = key.name === "return" ? "enter" : key.name;
      const value = text && !/\p{Cc}/u.test(text) ? text : name;
      if (!value) return;
      await terminal.press(value);
      await display();
    });
  }
  const signals = input === process.stdin ? ["SIGHUP", "SIGINT", "SIGTERM"] as const : [];
  let entered = false;
  try {
    input.on("error", fail);
    output.on("error", fail);
    for (const signal of signals) process.once(signal, stop);
    input.setRawMode(true);
    enqueue(async () => {
      entered = true;
      await write(output, enter);
      await display();
    });
    decoder.on("keypress", keypress);
    output.on("resize", resize);
    input.on("data", data);
    input.on("end", end);
    input.on("close", end);
    input.resume();
    await ended;
    await pending;
  } finally {
    stopped = true;
    for (const signal of signals) process.off(signal, stop);
    input.off("data", data).off("end", end).off("close", end);
    output.off("resize", resize);
    decoder.off("keypress", keypress);
    decoder.destroy();
    try {
      try {
        if (!flowing) input.pause();
        input.setRawMode(raw);
      } finally {
        if (entered && !output.destroyed) await write(output, leave);
      }
    } finally {
      input.off("error", fail);
      output.off("error", fail);
    }
  }
}

// Development entry only. Importing this module never starts a session.
export async function openTerminal(files: CaptureFiles, io: TerminalIO = {
  input: process.stdin, output: process.stdout, term: process.env.TERM,
}): Promise<void> {
  const frame = createFrame(await new FileTaskalisk(files).read());
  const { input, output, term } = io;
  const interactive = input.isTTY && output.isTTY && term !== "dumb" && output.columns >= 24 && output.rows >= 8;
  const terminal = new TerminalExplorer(frame, interactive ? output.columns : 80, interactive ? output.rows : 24);
  if (interactive) await interact(terminal, io);
  else await write(output, terminal.screen.transcript + "\n");
}
