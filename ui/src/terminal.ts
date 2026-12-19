import { describeFrame, performFocus, updateFrame, type Frame } from "./frame.js";
import { dispatchAction, type HostAction, type SceneStep } from "./scene.js";
import { terminalFields, type Field } from "./terminal-fields.js";
import { paint, type TerminalScreen } from "./terminal-screen.js";

export type { TerminalScreen, TerminalTarget } from "./terminal-screen.js";

export class TerminalExplorer {
  #frame: Frame;
  #fields: readonly Field[];
  #display: ReturnType<typeof paint>;
  #choice = 0;

  constructor(frame: Frame, columns: number, rows: number) {
    this.#frame = frame;
    this.#fields = terminalFields(frame);
    this.#display = paint(frame, this.#fields, columns, rows, this.#choice, 0);
  }

  get frame(): Frame { return this.#frame; }
  get screen(): TerminalScreen { return this.#display.screen; }

  resize(columns: number, rows: number): void {
    this.#display = paint(this.#frame, this.#fields, columns, rows, this.#choice, 0);
  }

  #redraw(offset: number): void {
    const { width, height } = this.screen.surface;
    this.#display = paint(this.#frame, this.#fields, width, height, this.#choice, offset);
  }

  async #apply(step: SceneStep): Promise<SceneStep> {
    if (step.frame === this.#frame) return step;
    this.#frame = step.frame;
    this.#fields = terminalFields(this.#frame);
    this.#choice = 0;
    this.#redraw(0);
    if (!step.effect) return step;

    const result = await performFocus(step.effect, {
      focus: async request => describeFrame(this.#frame).focus === request.target
        && this.#frame.selected === request.issueId,
    });
    const reply = updateFrame(this.#frame, result);
    this.#frame = reply.frame;
    return { ...step, frame: reply.frame, diagnostic: reply.diagnostic };
  }

  activate(request: HostAction): Promise<SceneStep> {
    return this.#apply(dispatchAction(this.#frame, request));
  }

  async press(key: string): Promise<SceneStep> {
    const frame = this.#frame;
    const top = frame.overlays.at(-1);
    const idle: SceneStep = { frame, commands: [], effect: null, route: null, diagnostic: null };

    if (key === "pageup" || key === "pagedown" || key === "home" || key === "end") {
      const { offset, pageSize } = this.#display;
      const delta = key === "pageup" ? -pageSize : pageSize;
      this.#redraw(key === "home" ? 0 : key === "end" ? Infinity : Math.max(0, offset + delta));
      return idle;
    }

    if (top?.kind === "palette") {
      const choices = this.#fields.filter(field => field.id.startsWith("choice:"));
      if (key === "up" || key === "down") {
        this.#choice = Math.max(0, Math.min(choices.length - 1, this.#choice + (key === "down" ? 1 : -1)));
        this.#redraw(0);
        return idle;
      }
      const choice = choices[this.#choice]?.action;
      if (key === "enter" && choice) return this.activate(choice);
    } else {
      if (key === "j") key = "down";
      if (key === "k") key = "up";
    }

    if (!top) {
      if (key === "down" || key === "up") {
        const tasks = this.#fields.filter(field => field.id.startsWith("issue:"));
        const index = tasks.findIndex(field => field.current);
        const next = tasks[index + (key === "down" ? 1 : -1)]?.action;
        return next ? this.activate(next) : idle;
      }
      if (key === "h" || key === "left" || key === "l" || key === "right") {
        const destination = key === "h" || key === "left" ? "list" : "viewport";
        if (frame.panes[frame.view] === destination) return idle;
        key = "tab";
      }
    }
    if (top?.kind === "diagnostics" && key === "enter") {
      const finding = this.#fields.find(field => field.group === "diagnostics" && field.current);
      if (finding?.action) return this.activate(finding.action);
    }
    const binding = this.#fields.find(field => field.keys.includes(key))?.action;
    // Palette characters and unavailable finding subjects use the frame's
    // raw key path. The active layer still owns propagation and diagnostics.
    return binding ? this.activate(binding) : this.#apply(updateFrame(frame, { type: "key", key }));
  }
}
