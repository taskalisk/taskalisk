import { lowerUiSceneToSurface } from "@flyingrobots/bijou";
import type { Frame } from "./frame.js";
import { projectScene, type HostAction } from "./scene.js";
import { issueId } from "./validation.js";

export interface Field {
  readonly id: string;
  readonly group: string | undefined;
  readonly text: string;
  readonly current: boolean;
  readonly reference: string | undefined;
  readonly source: string | undefined;
  readonly action: HostAction | undefined;
  readonly keys: readonly string[];
}

// The portable profile is a rectangle as wide as its longest field. Avoid
// allocating and hashing millions of padding cells for a single long title.
// On that path the viewport still draws the scene literals into a Surface.
const maxSourceCells = 100_000;

export function terminalFields(frame: Frame): readonly Field[] {
  const { scene, sceneHash } = projectScene(frame);
  const profile = scene.targetProfiles.find(p => p.kind === "bijou-terminal");
  const lowered = profile && profile.cols * profile.rows <= maxSourceCells
    ? lowerUiSceneToSurface(scene) : undefined;
  const spans = new Map(lowered?.cellSourceMap.map(span => [span.nodeId, span]));
  const actions = new Map(scene.actions.map(action => [action.targetNodeId, action]));
  const fields: Field[] = [];
  for (const node of scene.nodes) {
    if (node.kind !== "text" || node.text?.kind !== "literal") continue;
    const span = spans.get(node.id);
    const text = lowered && span
      ? lowered.surface.getRow(span.y, span.x, span.width).map(cell => cell.char).join("")
      : node.text.value;
    const targetNodeId = span?.nodeId ?? node.id;
    const declared = actions.get(targetNodeId);
    const source = node.metadata?.source;
    const reference = node.metadata?.issueId;
    fields.push({
      id: node.id, group: node.parentId, text,
      current: node.metadata?.selected === true || node.metadata?.current === true,
      reference: typeof reference === "string" && issueId(reference) ? reference : undefined,
      source: typeof source === "string" ? source : undefined,
      action: declared && { sceneHash, targetNodeId, actionId: declared.id },
      keys: declared?.keybindings ?? [],
    });
  }
  return fields;
}
