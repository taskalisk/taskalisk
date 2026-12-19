import { applyRuntimeCommandBuffer, createRuntimeCommandBuffer } from "@flyingrobots/bijou-tui";
import { describeFrame, focusTarget, routeKey } from "./frame-keys.js";
import type { Command, FocusIntent, FocusPort, FocusResult, Frame, Message, Overlay, Route, Step } from "./frame-types.js";
import type { Observation } from "./observation.js";

export { describeFrame };
export type * from "./frame-types.js";

function issues(observation: Observation) {
  return observation.kind === "graph" ? observation.nodes : observation.issues;
}

// The reader already freezes the observation. Only freeze the frame's own data here.
function freeze(frame: Frame): Frame {
  Object.freeze(frame.hidden);
  Object.freeze(frame.panes);
  frame.overlays.forEach(Object.freeze);
  Object.freeze(frame.overlays);
  Object.freeze(frame.pending);
  return Object.freeze(frame);
}

export function createFrame(observation: Observation, hidden: readonly string[] = []): Frame {
  const excluded = new Set(hidden);
  return freeze({
    ...(observation.kind === "graph" && observation.planning ? { perspective: "explore" as const } : {}),
    observation, hidden: [...excluded], view: observation.kind === "graph" ? "graph" : "issues",
    panes: { graph: "viewport", issues: "viewport" },
    selected: issues(observation).find(issue => !excluded.has(issue.id))?.id ?? null,
    overlays: [], sequence: 0, pending: null,
  });
}

function apply(frame: Frame, command: Command): Frame {
  const { overlays, view, panes } = frame;
  switch (command.type) {
    case "perspective":
      return { ...frame, perspective: command.perspective };
    case "open": {
      const kind = command.layer;
      const layer: Overlay = kind === "palette" ? { kind, query: "" } : { kind, index: 0 };
      return { ...frame, overlays: [...overlays, layer] };
    }
    case "move": {
      const top = overlays.at(-1);
      if (!top || top.kind === "palette") return frame;
      const count = top.kind === "help" ? describeFrame(frame).help.length : frame.observation.findings.length;
      const index = Math.max(0, Math.min(top.index + command.delta, count - 1));
      return { ...frame, overlays: [...overlays.slice(0, -1), { ...top, index }] };
    }
    case "edit":
      return { ...frame, overlays: [...overlays.slice(0, -1), { kind: "palette", query: command.query }] };
    case "dismiss":
      return { ...frame, overlays: overlays.slice(0, -1) };
    case "tab":
      return { ...frame, panes: { ...panes, [view]: panes[view] === "list" ? "viewport" : "list" } };
    case "switch":
      return { ...frame, view: view === "graph" ? "issues" : "graph" };
    case "reveal":
      return {
        ...frame, selected: command.issueId, hidden: frame.hidden.filter(id => id !== command.issueId),
        panes: { ...panes, [view]: "viewport" }, overlays: [],
      };
    case "focus": {
      const sequence = frame.sequence + 1;
      const pending = {
        run: frame.observation.run, view, sequence, target: focusTarget(frame), issueId: frame.selected,
      };
      return { ...frame, sequence, pending };
    }
    default:
      return command satisfies never;
  }
}

function matches(current: FocusIntent | null, request: FocusIntent): boolean {
  return current !== null && current.view === request.view && current.run === request.run
    && current.sequence === request.sequence && current.target === request.target && current.issueId === request.issueId;
}

export function updateFrame(frame: Frame, message: Message): Step {
  const idle: Step = { frame, commands: [], effect: null, route: null, diagnostic: null };
  let commands: readonly Command[];
  let route: Route | null = null;
  switch (message.type) {
    case "focus-result":
      if (!matches(frame.pending, message.request)) return { ...idle, diagnostic: "stale-focus" };
      return {
        ...idle, frame: freeze({ ...frame, pending: null }), diagnostic: message.ok ? null : "focus-failed",
      };
    case "key":
      ({ commands, route } = routeKey(frame, message.key));
      break;
    case "row":
    case "palette": {
      const from = message.type === "row" ? message.from : "palette";
      if (from !== (frame.overlays.at(-1)?.kind ?? frame.view)) return { ...idle, diagnostic: "inactive-source" };
      commands = [{ type: "reveal", issueId: message.issueId }];
      break;
    }
    default:
      return message satisfies never;
  }

  const action = commands[0];
  if (!action) return { ...idle, route };
  if (action.type === "reveal" && !issues(frame.observation).some(issue => issue.id === action.issueId)) {
    return { ...idle, route, diagnostic: "stale-target" };
  }
  // Focus runs last so it always names the new pane and selection.
  if (action.type !== "move" && action.type !== "edit") commands = [...commands, { type: "focus" }];
  const { state, applied } = applyRuntimeCommandBuffer(frame, createRuntimeCommandBuffer(commands), apply);
  const effect = state.sequence === frame.sequence ? null : state.pending;
  return { frame: freeze(state), commands: applied, effect, route, diagnostic: null };
}

export async function performFocus(request: FocusIntent, port: FocusPort): Promise<FocusResult> {
  try {
    return { type: "focus-result", request, ok: await port.focus(request) };
  } catch {
    return { type: "focus-result", request, ok: false };
  }
}
