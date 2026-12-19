import {
  BIJOU_BLOCK_ARTIFACT_VERSION, graphemeWidth, hashUiSceneValue, lowerBijouBlockToUiScene, validateUiSceneIr,
  type BijouBlockArtifact, type BijouBlockField, type BijouBlockGroup, type UiSceneIr,
} from "@flyingrobots/bijou";
import type { Message } from "./frame-types.js";

export interface ExplorerScene {
  readonly block: BijouBlockArtifact;
  readonly scene: UiSceneIr;
  readonly sceneHash: string;
}

type Intent = Exclude<Message, { type: "focus-result" }>;
interface Action {
  readonly id: string;
  readonly message: Intent;
}

// Keep captured text out of GraphQL source and terminal control sequences.
function line(text: string): string {
  return text.replace(/\r\n|[\t-\r\u0085\u2028\u2029]/gu, " ").replace(/[\p{Cc}\p{Bidi_Control}]/gu, "");
}

// One builder per projection. Only its validated data crosses the host boundary.
export class ExplorerBlock {
  readonly messages = new Map<string, Intent>();
  private readonly fields: BijouBlockField[] = [];
  private readonly groups: BijouBlockGroup[] = [];
  private readonly metadata = new Map<string, object>();
  private cols = 1;

  group(id: string, label: string, residual?: string) {
    const source = "Explorer." + id;
    this.groups.push({ id, label: line(label), source, layout: {} });
    if (residual) this.metadata.set(id, { residual: { name: residual, fallback: id } });

    const add = (nodeId: string, text: string, path: string, facts: object = {}, action?: Action) => {
      const value = line(text);
      const y = this.fields.length;
      this.cols = Math.max(this.cols, graphemeWidth(value));
      this.metadata.set(nodeId, facts);
      if (action) this.messages.set(action.id, action.message);
      this.fields.push({
        fieldName: "line" + y, graphqlType: "String!", nodeId, groupId: id,
        source: source + "." + nodeId, layout: { x: 0, y }, text: { kind: "literal", value },
        binding: { id: "bind:" + nodeId, targetProperty: "text", source: { kind: "computed", path } },
        action: action && {
          id: action.id, command: action.message.type,
          keybindings: action.message.type === "key" ? [action.message.key] : [],
        },
      });
    };
    return add;
  }

  project(root: object): ExplorerScene {
    const rows = this.fields.length;
    const body = {
      artifactVersion: BIJOU_BLOCK_ARTIFACT_VERSION,
      id: "explorer", component: "Explorer", sourceTypeName: "Explorer", sourceName: "Explorer",
      rootNodeId: "explorer.root", groups: this.groups, fields: this.fields,
      targetProfiles: [{ kind: "bijou-terminal", cols: this.cols, rows }],
    } satisfies Omit<BijouBlockArtifact, "sourceHash">;
    const block = { ...body, sourceHash: hashUiSceneValue(body) };
    const lowered = lowerBijouBlockToUiScene(block);
    this.metadata.set(block.rootNodeId, root);
    const scene: UiSceneIr = {
      ...lowered, id: "explorer.terminal-browser",
      nodes: lowered.nodes.map(node => ({
        ...node, metadata: { ...node.metadata, ...this.metadata.get(node.id) },
      })),
      targetProfiles: [...lowered.targetProfiles, { kind: "geordi-browser", width: this.cols * 8, height: rows * 16 }],
    };
    const result = validateUiSceneIr(scene);
    if (!result.ok) throw new Error(result.issues.map(i => i.message).join("\n"));
    return { block, scene, sceneHash: hashUiSceneValue(scene) };
  }
}
