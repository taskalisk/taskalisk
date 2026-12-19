import { describeFrame, updateFrame, type Frame, type Step } from "./frame.js";
import { findingTargets } from "./frame-keys.js";
import { ExplorerBlock, type ExplorerScene } from "./scene-block.js";
import { inspector, issueRows, workspace } from "./scene-issues.js";
import { planning } from "./scene-planning.js";
import { issueId } from "./validation.js";

export type { ExplorerScene };

export interface HostAction {
  readonly sceneHash: string;
  readonly actionId: string;
  readonly targetNodeId: string;
}

export type SceneStep = Omit<Step, "diagnostic"> & {
  readonly diagnostic: Step["diagnostic"] | "stale-action" | "undeclared-action";
};

function project(frame: Frame) {
  const { observation, overlays, selected, view } = frame;
  const { focus, footer, help, layers } = describeFrame(frame);
  const block = new ExplorerBlock();
  const rows = issueRows(observation);
  workspace(block, frame, rows);
  inspector(block, frame, rows);
  const perspective = planning(block, frame);

  const { findings } = observation;
  const drawer = overlays.find((layer): layer is { kind: "diagnostics"; index: number } =>
    layer.kind === "diagnostics");
  const top = overlays.at(-1);
  const showFindings = drawer !== undefined || observation.kind === "diagnostics";
  const targets = showFindings ? findingTargets(frame) : [];
  if (showFindings) {
    const add = block.group("diagnostics", "Diagnostics", "drawer-layout");
    if (!findings.length) add("no-findings", "No diagnostics", "observation.findings");
    findings.forEach(({ subject, code, message }, index) => {
      const current = drawer?.index === index;
      const label = [subject, code, message].filter(Boolean).join(" · ");
      const target = targets[index];
      const reference = target ?? (subject && issueId(subject) ? subject : null);
      add("finding:" + index, (current ? "> " : "") + label, "observation.findings[" + index + "]",
        { current, issueId: reference, code }, top?.kind === "diagnostics" && target
          ? { id: "diagnose:" + index, message: { type: "row", from: "diagnostics", issueId: target } }
          : undefined);
    });
  }

  if (top?.kind === "palette") {
    const add = block.group("palette", "Palette", "palette-layout");
    add("query", "Query — " + top.query, "overlays[" + (overlays.length - 1) + "].query");
    for (const { id, label, path } of rows) {
      add("choice:" + id, label, path, { issueId: id },
        { id: "choose:" + id, message: { type: "palette", issueId: id } });
    }
  }

  // The frame reports stale-target for raw Enter on findings outside the capture.
  // Keep Help's original indices, but expose no action for that binding.
  const missing = drawer && !targets[drawer.index];
  if (top?.kind === "help") {
    const add = block.group("help", "Help", "help-layout");
    help.forEach((hint, index) => {
      const current = top.index === index;
      const suffix = missing && hint.key === "enter" ? " (unavailable)" : "";
      add("help:" + hint.key, (current ? "> " : "") + hint.key + " · " + hint.description + suffix,
        "description.help[" + index + "]", { ...hint, current });
    });
  }

  const add = block.group("footer", "Available keys");
  add("focus", "Focus — " + focus, "description.focus");
  footer.forEach((hint, index) => {
    const { key, description } = hint;
    if (missing && key === "enter") return;
    add("hint:" + key, key + " · " + description, "description.footer[" + index + "]", hint,
      { id: "key:" + key, message: { type: "key", key } });
  });
  const { run, artifactHash, scope, roots } = observation;
  const projection = block.project({ run, artifactHash, scope, roots, view, selected, focus, layers, ...perspective });
  return { projection, messages: block.messages };
}

export function projectScene(frame: Frame): ExplorerScene {
  return project(frame).projection;
}

export function dispatchAction(frame: Frame, request: HostAction): SceneStep {
  const { projection, messages } = project(frame);
  const idle = { frame, commands: [], effect: null, route: null };
  if (request.sceneHash !== projection.sceneHash) return { ...idle, diagnostic: "stale-action" };
  const action = projection.scene.actions.find(a => a.id === request.actionId && a.targetNodeId === request.targetNodeId);
  const message = action && messages.get(action.id);
  if (!message) return { ...idle, diagnostic: "undeclared-action" };
  return updateFrame(frame, message);
}
