import type { Frame } from "./frame-types.js";
import type { Observation } from "./observation.js";
import type { ExplorerBlock } from "./scene-block.js";

export function issueRows(observation: Observation) {
  const subjects = (code: string) => new Set(observation.findings
    .filter(f => f.code === code).map(f => f.subject?.toLowerCase()));
  const violations = subjects("frontmatter.violation");
  const opaqueSubjects = subjects("issue.opaque");
  const untrustedSubjects = subjects("issue.untrusted");
  const graph = observation.kind === "graph" ? observation : null;
  const frontier = new Set(graph?.frontier);
  const batch = new Set(graph?.batch);
  const issues = observation.kind === "graph" ? observation.nodes : observation.issues;
  return issues.map((issue, index) => {
    const { id } = issue;
    const key = id.toLowerCase();
    const node = "state" in issue ? issue : null;
    // Completed graph nodes omit both flags. C3 makes untrusted references
    // opaque, while an inventory entry alone establishes no reference.
    const untrusted = untrustedSubjects.has(key) ? true : issue.untrusted;
    const opaque = opaqueSubjects.has(key) || (node && untrusted) ? true : node?.opaque ?? null;
    const malformed = violations.has(key);
    const title = untrusted ? "(untrusted issue)" : issue.title || "(title unavailable)";
    const state = node?.state ?? null;
    const flags = [state, malformed && "malformed", opaque && "opaque", untrusted && "untrusted"].filter(Boolean);
    return {
      id, label: [id, ...flags, title].join(" · "),
      path: "observation." + (graph ? "nodes" : "issues") + "[" + index + "]",
      facts: {
        issueId: id, state, status: node?.status ?? null, wave: node?.wave ?? null, rank: node?.rank ?? null,
        opaque, untrusted, malformed,
        frontier: graph ? frontier.has(id) : null, batch: graph ? batch.has(id) : null,
      },
    };
  });
}

type Rows = ReturnType<typeof issueRows>;

export function workspace(block: ExplorerBlock, frame: Frame, rows: Rows) {
  const { observation, selected, view } = frame;
  const scope = observation.kind === "diagnostics" ? "Graph unavailable — " + observation.errors.join(", ")
    : observation.scope === "rooted" ? "Rooted at " + observation.roots.join(", ") + " · dependents may be incomplete"
    : "Repository graph";
  const header = block.group("workspace", "Workspace");
  header("scope", observation.repository + " · " + view + " · " + scope, "observation");
  const hidden = new Set(frame.hidden);
  const visible = rows.filter(row => !hidden.has(row.id));
  if (!visible.length) header("empty", "No visible issues", "hidden");

  // Graph nodes already follow compiler wave order. Preserve inventory order on failure.
  const waves = observation.kind === "graph" ? observation.waves : [];
  const groups = new Map<string, ReturnType<ExplorerBlock["group"]>>();
  for (const { id, label, path, facts } of visible) {
    const wave = facts.wave;
    const group = wave !== null ? "wave:" + wave : facts.state === "done" ? "completed" : "inventory";
    let add = groups.get(group);
    if (!add) {
      const name = wave !== null ? waves[wave]?.label || "Wave " + wave
        : group === "completed" ? "Completed prerequisites" : "Open inventory";
      add = block.group(group, name);
      add("heading:" + group, name, wave === null ? "observation" : "observation.waves[" + wave + "]");
      groups.set(group, add);
    }
    const current = id === selected;
    add("issue:" + id, (current ? "> " : "") + label, path, { ...facts, selected: current },
      frame.overlays.length ? undefined : { id: "reveal:" + id, message: { type: "row", from: view, issueId: id } });
  }
}

export function inspector(block: ExplorerBlock, frame: Frame, rows: Rows) {
  const { selected, observation } = frame;
  const row = rows.find(r => r.id === selected);
  const add = block.group("inspector", "Inspector");
  add("selection", row ? "Selected — " + row.label : "No issue selected", "selected", { issueId: selected });
  if (!row || observation.kind !== "graph") return;

  const links = block.group("dependencies", "Dependencies", "graph-layout");
  const edges = observation.edges.declared;
  const prerequisites = edges.filter(e => e.to === selected).map(e => e.from);
  const dependents = edges.filter(e => e.from === selected).map(e => e.to);
  const empty = observation.planning && row.facts.opaque ? "unknown" : "none";
  links("prerequisites", "Prerequisites — " + (prerequisites.join(", ") || empty),
    "observation.edges.declared", { issueIds: prerequisites });
  const label = observation.planning ? "Declared dependents" : "Dependents";
  links("dependents", label + " — " + (dependents.join(", ") || "none"),
    "observation.edges.declared", { issueIds: dependents });
  links("readiness", "Compiler frontier — " + (row.facts.frontier ? "yes" : "no"), "observation.frontier");
  links("batch", "Dispatch batch — " + (row.facts.batch ? "yes" : "no"), "observation.batch");
}
