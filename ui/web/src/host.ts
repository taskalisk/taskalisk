import { nextTick, shallowRef, type ShallowRef } from "vue";
import { createFrame, performFocus, updateFrame, type FocusIntent, type Frame } from "../../dist/frame.js";
import { dispatchAction, type HostAction } from "../../dist/scene.js";
import { display, type Display, type Field } from "./scene";

export type Input = HostAction | { readonly value: string };
type Trigger = string | HTMLElement | undefined;
const graphemes = new Intl.Segmenter("en", { granularity: "grapheme" });
const split = (s: string) => Array.from(graphemes.segment(s), part => part.segment);

let nextId = 0;

export class Host {
  readonly id = String(++nextId);
  readonly screen: ShallowRef<Display>;
  private current: Frame;
  private active = true;
  private readonly triggers: Trigger[] = [];
  private press: { pointer: number; request: HostAction } | undefined;
  private space: { button: EventTarget; request: HostAction } | undefined;

  constructor(
    readonly target: HTMLElement,
    observation: Frame["observation"],
    private readonly emit?: (input: Input) => void,
  ) {
    this.current = createFrame(observation);
    this.screen = shallowRef(display(this.current));
  }

  get frame() { return this.current; }

  get popup() {
    return this.target.ownerDocument.querySelector<HTMLElement>('[data-explorer-popup="' + this.id + '"]');
  }

  render(next: Frame) {
    if (!this.active) return;
    const screen = display(next);
    if (screen.captureKey !== this.screen.value.captureKey) this.triggers.length = 0;
    this.current = next;
    this.screen.value = screen;
  }

  destroy() { this.active = false; }

  control({ attrs, request }: Field) {
    return {
      ...attrs,
      onPointerdown: (event: PointerEvent) => {
        if (request) this.press = { pointer: event.pointerId, request };
      },
      onPointercancel: () => { this.press = undefined; },
      onKeydown: (event: KeyboardEvent) => {
        if (event.key === " " && !event.repeat && request && event.currentTarget) {
          this.space = { button: event.currentTarget, request };
        }
      },
      onBlur: () => { this.space = undefined; },
      onClick: (event: MouseEvent) => {
        // Pointer and Space release can click a retained button after its binding changes.
        if (event instanceof PointerEvent && this.press?.pointer === event.pointerId) {
          const held = this.press;
          this.press = undefined;
          this.dispatch(held.request);
        } else if (event instanceof MouseEvent && event.detail === 0 && this.space?.button === event.currentTarget) {
          const held = this.space;
          this.space = undefined;
          this.dispatch(held.request);
        } else {
          this.dispatch(request);
        }
      },
    };
  }

  dispatch(request: HostAction | undefined) {
    if (!this.active || !request) return;
    const step = dispatchAction(this.current, request);
    if (step.diagnostic) return;
    const command = step.commands[0];
    const source = this.target.ownerDocument.activeElement;
    if (command?.type === "open") {
      this.triggers.push(source instanceof HTMLElement ? source.dataset.bijouNodeId ?? source : undefined);
    }
    const restore = command?.type === "dismiss" ? this.triggers.pop() : undefined;
    if (command?.type === "reveal") this.triggers.length = 0;
    this.render(step.frame);
    this.emit?.(request);
    if (step.effect) void this.reply(step.effect, restore);
    if (command?.type === "move") {
      void nextTick(() => this.popup?.querySelector<HTMLElement>('[aria-current="true"]')?.focus());
    }
  }

  edit(hash: string, value: string) {
    const top = this.current.overlays.at(-1);
    if (!this.active || hash !== this.screen.value.sceneHash || top?.kind !== "palette" || value === top.query) return;
    const before = split(top.query);
    const after = split(value);
    let start = 0;
    while (start < before.length && before[start] === after[start]) start++;
    // A native edit may replace any range. Replay the changed suffix through the frame.
    let next = this.current;
    for (let i = before.length; i > start; i--) {
      const deletion = display(next).shortcuts.get("backspace")?.request;
      if (!deletion) throw new Error("The palette cannot delete text");
      next = dispatchAction(next, deletion).frame;
    }
    for (const key of after.slice(start)) next = updateFrame(next, { type: "key", key }).frame;
    const accepted = next.overlays.at(-1);
    if (accepted?.kind !== "palette" || accepted.query === top.query) return;
    this.render(next);
    this.emit?.({ value: accepted.query });
  }

  private async reply(request: FocusIntent, restore: Trigger) {
    await nextTick();
    // A different frame instance can have the same run, sequence and target.
    if (!this.active || this.current.pending !== request) return;
    const result = await performFocus(request, { focus: intent => this.focus(intent, restore) });
    if (this.active && this.current.pending === request) this.current = updateFrame(this.current, result).frame;
  }

  private async focus(request: FocusIntent, restore: Trigger) {
    const popup = this.popup;
    const root = popup ?? this.target;
    const elements = Array.from(root.querySelectorAll<HTMLElement>("[data-bijou-node-id]"));
    const find = (id: string) => elements.find(el => el.dataset.bijouNodeId === id);
    const trigger = typeof restore === "string" ? find(restore)
      : restore?.isConnected && root.contains(restore) ? restore : undefined;
    const destination = trigger || (popup
      ? popup.querySelector<HTMLElement>('input, [aria-current="true"]') ?? popup
      : find("issue:" + request.issueId) ?? this.target.querySelector<HTMLElement>("[data-explorer-board]"));
    destination?.focus();
    destination?.scrollIntoView({ block: "nearest", inline: "nearest" });
    return !!destination && destination.ownerDocument.activeElement === destination;
  }
}
