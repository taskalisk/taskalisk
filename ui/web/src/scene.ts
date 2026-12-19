import { projectScene, type ExplorerScene, type HostAction } from "../../dist/scene.js";
import type { Frame } from "../../dist/frame.js";

type Node = ExplorerScene["scene"]["nodes"][number];

export interface Field {
  id: string;
  label: string;
  facts: Readonly<Record<string, unknown>>;
  request: HostAction | undefined;
  attrs: {
    "data-bijou-node-id": string;
    "data-bijou-action": string | undefined;
  };
}

export function reference(repository: string, row: Field) {
  const id = String(row.facts.issueId);
  return id.toLowerCase().startsWith(repository.toLowerCase() + "#") ? id.slice(repository.length) : id;
}

function literal(node: Node): string {
  if (node.kind === "text" && node.text?.kind === "literal") return node.text.value;
  throw new Error("Unsupported Explorer field " + node.id);
}

export function display(frame: Frame) {
  const { scene, sceneHash } = projectScene(frame);
  const groups = new Map<string, Field[]>();
  const fields = new Map<string, Field>();
  const shortcuts = new Map<string, Field>();
  const actions = new Map(scene.actions.map(action => [action.targetNodeId, action]));
  for (const node of scene.nodes) {
    if (node.kind === "group") groups.set(node.id, []);
  }
  for (const node of scene.nodes) {
    if (node.kind === "group") continue;
    const { id, parentId } = node;
    const group = parentId && groups.get(parentId);
    const action = actions.get(id);
    if (!group || (node.actions?.length ?? 0) > 1) throw new Error("Unsupported Explorer control " + id);
    const field: Field = {
      id, label: literal(node), facts: node.metadata ?? {},
      request: action && { sceneHash, targetNodeId: id, actionId: action.id },
      attrs: { "data-bijou-node-id": id, "data-bijou-action": action?.id },
    };
    fields.set(id, field);
    group.push(field);
    for (const key of action?.keybindings ?? []) shortcuts.set(key, field);
  }

  const lanes = [];
  const readouts = [];
  for (const [id, items] of groups) {
    if (id.startsWith("wave:") || id === "inventory" || id === "completed") {
      const [heading, ...rows] = items;
      if (!heading) throw new Error("Missing Explorer heading " + id);
      lanes.push({ id, heading, rows });
    } else if (![scene.rootNodeId, "workspace", "footer", "inspector", "dependencies",
      "help", "diagnostics", "palette"].includes(id)) {
      if (items.some(field => field.request)) throw new Error("Unsupported interactive Explorer group " + id);
      const label = scene.nodes.find(node => node.id === id)?.metadata?.label;
      readouts.push({ id, label: typeof label === "string" ? label : id, items });
    }
  }
  const top = frame.overlays.at(-1);
  const layer = top?.kind;
  const group = (id: string) => groups.get(id) ?? [];
  const { repository, run, artifactHash, kind } = frame.observation;
  return {
    sceneHash, fields, group, lanes, readouts, layer, shortcuts,
    hasDrawer: frame.overlays.some(overlay => overlay.kind === "diagnostics"),
    repository, artifactHash, captureKey: JSON.stringify([repository, run, artifactHash, kind]),
    query: top?.kind === "palette" ? top.query : "",
    overlay: layer ? group(layer) : [],
    hints: group("footer").filter(field => field.request),
  };
}

export type Display = ReturnType<typeof display>;
