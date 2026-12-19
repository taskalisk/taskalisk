import {
  compareUiSceneLowerings,
  hashUiSceneValue,
  lowerBijouBlockToUiScene,
  lowerUiSceneToBrowserProof,
  lowerUiSceneToTerminalProof,
  validateUiSceneIr,
  type BijouBlockArtifact,
  type UiSceneBrowserLowering,
  type UiSceneIr,
  type UiSceneParityComparison,
  type UiSceneReceipt,
  type UiSceneSurfaceLowering,
} from "@flyingrobots/bijou";

export interface Proof {
  readonly terminal: UiSceneSurfaceLowering;
  readonly browser: UiSceneBrowserLowering;
  readonly report: {
    readonly source: Pick<BijouBlockArtifact, "id" | "artifactVersion" | "sourceName" | "sourceHash">;
    readonly artifactHash: string;
    readonly irVersion: UiSceneIr["irVersion"];
    readonly sceneId: string;
    readonly sceneHash: string;
    readonly targetProfiles: UiSceneIr["targetProfiles"];
    readonly actions: UiSceneIr["actions"];
    readonly terminal: UiSceneReceipt;
    readonly browser: UiSceneReceipt;
    readonly parity: UiSceneParityComparison;
  };
}

export function bindTargets(block: BijouBlockArtifact): UiSceneIr {
  const original = lowerBijouBlockToUiScene(block);
  const [terminal] = original.targetProfiles;
  if (terminal?.kind !== "bijou-terminal" || original.targetProfiles.length !== 1) {
    throw new Error("Expected one bijou-terminal profile from the GraphQL compiler");
  }
  return {
    ...original,
    id: original.id + ".terminal-browser",
    targetProfiles: [terminal, { kind: "geordi-browser", width: 640, height: 160 }],
  };
}

function checkScene(block: BijouBlockArtifact, scene: UiSceneIr): void {
  const validation = validateUiSceneIr(scene);
  if (!validation.ok) {
    throw new Error(validation.issues.map(i => i.code + ": " + i.message).join("\n"));
  }
  if (scene.sourceHash !== block.sourceHash || scene.id === block.id) {
    throw new Error("Expected a distinct scene with the original Block source hash");
  }
  for (const kind of ["bijou-terminal", "geordi-browser"]) {
    if (scene.targetProfiles.filter(p => p.kind === kind).length !== 1) {
      throw new Error("Expected exactly one target profile for " + kind);
    }
  }
  if (scene.targetProfiles.length !== 2) throw new Error("Unexpected target profile");
  for (const node of scene.nodes) {
    if (node.kind !== "group" && node.kind !== "text") {
      throw new Error("Unsupported " + node.kind + " node " + node.id);
    }
  }
}

function checkParity(block: BijouBlockArtifact, report: Proof["report"]): void {
  const { findings } = report.parity;
  for (const finding of findings) {
    if (finding.status === "equal") continue;
    if (finding.gap === "group-not-drawn") continue;
    const metadata = ["component", "action", "binding"].includes(finding.fact);
    if (metadata && finding.gap === "browser-only-fact") continue;
    throw new Error([finding.nodeId, finding.fact, finding.gap ?? finding.status].join(" "));
  }

  // Two outputs can agree while both omit a field. Use the Block as the oracle.
  for (const { nodeId, text, action, binding } of block.fields) {
    const facts = findings.filter(f => f.nodeId === nodeId);
    const expected = text.kind === "literal" ? text.value : text.fallback;
    const actual = facts.find(f => f.fact === "text");
    if (!expected || actual?.terminal !== expected || actual.browser !== expected) {
      throw new Error("Missing or changed required text for " + nodeId);
    }
    if (action) {
      // The Surface has no commands. Follow the scene action to the text node
      // witnessed above and compare it to the browser's action on that node.
      const target = report.actions.find(a => a.id === action.id);
      const targets = findings.filter(f => f.fact === "action" && f.browser === action.id);
      if (
        target?.targetNodeId !== nodeId || target.command !== action.command ||
        !report.terminal.actionIds.includes(action.id) || !report.browser.actionIds.includes(action.id) ||
        targets.length !== 1 || targets[0]?.nodeId !== nodeId
      ) {
        throw new Error("Action target mismatch for " + action.id + " on " + nodeId);
      }
    }
    if (binding && !facts.some(f => f.fact === "binding" && f.browser === binding.id)) {
      throw new Error("Missing binding for " + nodeId);
    }
  }
}

export function prove(block: BijouBlockArtifact, scene: UiSceneIr): Proof {
  checkScene(block, scene);
  const sceneHash = hashUiSceneValue(scene);
  const terminal = lowerUiSceneToTerminalProof(scene);
  const browser = lowerUiSceneToBrowserProof(scene);
  const parity = compareUiSceneLowerings(terminal.lowering, browser.lowering);
  const witnesses = [terminal.receipt, browser.receipt, parity];
  if (witnesses.some(witness => witness.sceneHash !== sceneHash)) {
    throw new Error("Scene changed during lowering");
  }
  const { id, artifactVersion, sourceName, sourceHash } = block;
  const report = {
    source: { id, artifactVersion, sourceName, sourceHash },
    artifactHash: hashUiSceneValue(block),
    irVersion: scene.irVersion,
    sceneId: scene.id,
    sceneHash,
    targetProfiles: scene.targetProfiles,
    actions: scene.actions,
    terminal: terminal.receipt,
    browser: browser.receipt,
    parity,
  };
  checkParity(block, report);
  return { terminal: terminal.lowering, browser: browser.lowering, report };
}
