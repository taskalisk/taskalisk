import {
  createRuntimeRetainedLayouts,
  createRuntimeViewStack,
  pushRuntimeView,
  routeRuntimeInput,
  type CreateFramedAppOptions,
  type RuntimeInputRouteOutcome,
} from "@flyingrobots/bijou-tui";
import type { Command, Description, Frame, Hint, Message, Overlay, Route } from "./frame-types.js";
import { issueId as isIssueId } from "./validation.js";

const keyPriority = "frame-first" satisfies CreateFramedAppOptions<Frame, Message>["keyPriority"];
const priority = { "frame-first": ["frame", "pane", "global", "page"] } as const;
const graphemes = new Intl.Segmenter("en", { granularity: "grapheme" });

interface Binding extends Hint {
  readonly command: Command;
}

function bind(source: Hint["source"], key: string, description: string, command: Command): Binding {
  return { source, key, description, command };
}

function workspace(frame: Frame): Binding[] {
  const { selected, panes, view } = frame;
  const sources = {
    frame: [
      bind("frame", "?", "Open Help", { type: "open", layer: "help" }),
      bind("frame", "/", "Open palette", { type: "open", layer: "palette" }),
    ],
    pane: panes[view] === "list" && selected !== null
      ? [bind("pane", "enter", "Reveal selected row", { type: "reveal", issueId: selected })] : [],
    global: frame.observation.kind === "graph"
      ? [bind("global", "v", "Switch view", { type: "switch" })] : [],
    page: [
      bind("page", "tab", "Switch pane", { type: "tab" }),
      bind("page", "d", "Open diagnostics", { type: "open", layer: "diagnostics" }),
    ],
  };
  if (selected !== null) {
    sources.page.push(bind("page", "enter", "Reveal issue", { type: "reveal", issueId: selected }));
  }
  if (frame.perspective) {
    sources.page.push(
      bind("page", "e", "Explore", { type: "perspective", perspective: "explore" }),
      bind("page", "c", "Critical path", { type: "perspective", perspective: "critical" }),
      bind("page", "p", "Plan", { type: "perspective", perspective: "plan" }),
    );
  }
  // Keep the first owner for both routing and hints.
  const owners = new Map<string, Binding>();
  for (const source of priority[keyPriority]) {
    for (const binding of sources[source]) {
      if (!owners.has(binding.key)) owners.set(binding.key, binding);
    }
  }
  return [...owners.values()];
}

// Preserve the finding as written. Resolve only its navigation target to the
// capture's spelling, including rows currently hidden by the frame.
export function findingTargets({ observation }: Frame) {
  const issues = observation.kind === "graph" ? observation.nodes : observation.issues;
  const byId = new Map(issues.map(issue => [issue.id.toLowerCase(), issue.id]));
  return observation.findings.map(({ subject }) =>
    subject && isIssueId(subject) ? byId.get(subject.toLowerCase()) : undefined);
}

function controls(frame: Frame, overlay: Overlay, root: readonly Binding[]): Binding[] {
  const { kind } = overlay;
  const dismiss = bind(kind, "escape", "Dismiss", { type: "dismiss" });
  if (kind === "palette") {
    const last = graphemes.segment(overlay.query).containing(overlay.query.length - 1);
    const query = overlay.query.slice(0, last?.index ?? 0);
    return [bind(kind, "backspace", "Delete character", { type: "edit", query }), dismiss];
  }
  const bindings = [
    bind(kind, "up", "Previous", { type: "move", delta: -1 }),
    bind(kind, "down", "Next", { type: "move", delta: 1 }),
  ];
  if (kind === "diagnostics") {
    // Raw Enter still reports stale-target for a subject outside the capture.
    const issueId = findingTargets(frame)[overlay.index] ?? frame.observation.findings[overlay.index]?.subject;
    if (issueId != null) bindings.push(bind(kind, "enter", "Reveal issue", { type: "reveal", issueId }));
    bindings.push(...root.filter(binding => binding.key === "?"));
  }
  return [...bindings, dismiss];
}

function stackFor(frame: Frame) {
  const root = workspace(frame);
  let stack = createRuntimeViewStack({
    id: frame.view, kind: frame.view, model: root, blocksBelow: false, dismissible: false,
  });
  for (const overlay of frame.overlays) {
    stack = pushRuntimeView(stack, {
      id: overlay.kind, kind: overlay.kind, model: controls(frame, overlay, root),
      blocksBelow: true, dismissible: true,
    });
  }
  return stack;
}

export function focusTarget(frame: Frame) {
  return frame.overlays.at(-1)?.kind ?? frame.panes[frame.view];
}

export function describeFrame(frame: Frame): Description {
  const { layers } = stackFor(frame);
  const hints = (index: number) => layers.at(index)?.model?.map(({ key, source, description }) => ({
    key, source, description,
  })) ?? [];
  return {
    keyPriority, layers: layers.map(layer => layer.id), focus: focusTarget(frame),
    footer: hints(-1), help: layers.at(-1)?.kind === "help" ? hints(-2) : [],
  };
}

export function routeKey(frame: Frame, key: string): { commands: readonly Command[]; route: Route } {
  const result = routeRuntimeInput(stackFor(frame), createRuntimeRetainedLayouts(), { kind: "key", key },
    ({ layer }): RuntimeInputRouteOutcome<Command> | undefined => {
      const top = frame.overlays.at(-1);
      if (top?.kind === "palette" && !/\p{Cc}/u.test(key) && graphemes.segment(key).containing(0)?.segment === key) {
        return { handled: true, commands: [{ type: "edit", query: top.query + key }] };
      }
      if (layer.kind === "diagnostics" && key === "d") return { stop: true };
      const binding = layer.model?.find(b => b.key === key);
      if (!binding) return undefined;
      if (!layer.root && binding.source === "frame") return { bubble: true };
      return { handled: true, commands: [binding.command] };
    });
  return {
    commands: result.commands,
    route: {
      visited: result.visitedViewIds,
      handledBy: result.handledByViewId ?? null,
      stoppedBy: result.stoppedByViewId ?? null,
    },
  };
}
