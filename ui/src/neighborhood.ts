import type { GraphNode, GraphObservation } from "./observation.js";
import type { Neighborhood, Planning } from "./planning.js";
import { readEnvelope } from "./run.js";
import { isNeighborhood } from "./schema.js";
import { receiptPosition } from "./sequence.js";
import { check, decode, equal, InvalidObservation, parse } from "./validation.js";

function report(text: string) {
  const { start, end, rows } = readEnvelope(text);
  const [raw] = rows;
  check(rows.length === 1 && raw && end.record.status === 0 && end.record.redacted === false,
    "Expected one complete, unredacted neighborhood result");
  const row = parse(raw);
  // Rust records the DAG read before the answer and receipt inputs after it.
  check(isNeighborhood(row) && row.run === start.run && row.t >= start.time && row.t <= end.time &&
    row.seq === 2 && end.seq === receiptPosition(row.seq, raw) + 2, "Invalid neighborhood run");
  return row;
}

function index(graph: GraphObservation) {
  const nodes = new Map(graph.nodes.map(node => [node.id, node]));
  const parents = new Map<string, string[]>();
  const children = new Map<string, string[]>();
  for (const { from, to } of graph.edges.declared) {
    if (!parents.has(to)) parents.set(to, []);
    if (!children.has(from)) children.set(from, []);
    parents.get(to)?.push(from);
    children.get(from)?.push(to);
  }
  return { graph, nodes, parents, children };
}

function matches(task: Neighborhood["focus"], node: GraphNode | undefined) {
  if (!node || node.status !== task.status) return false;
  const hold = node.untrusted ? "untrusted" : node.opaque ? "opaque"
    : node.status === "blocked" || node.status === "parked" ? node.status : null;
  return equal(task.hold_reasons, hold ? [hold] : []);
}

function checkPage(page: { observed: number; truncated: boolean }, ids: readonly string[], all: string[], limit: number) {
  const expected = new Set(all);
  check(page.observed === expected.size && page.truncated === (page.observed > limit) &&
    ids.length === Math.min(limit, page.observed) && ids.every(id => expected.delete(id)),
    "Neighborhood page disagrees with declared graph links");
}

// Check the evidence attached to a Rust answer. Never fill an absent or
// truncated answer from the index, or assign a classification in Explorer.
function verify(row: Neighborhood, { graph, nodes, parents, children }: ReturnType<typeof index>) {
  const { focus, limit, source, predecessors, successors } = row;
  const subject = nodes.get(focus.id);
  check(row.artifact_hash === graph.artifactHash && row.run !== graph.run &&
    source.repository === graph.repository && source.roots && equal(source.roots, graph.roots.slice(0, limit)) &&
    source.roots_truncated === (graph.roots.length > limit) && subject &&
    matches(focus, subject), "Wrong graph or focus for neighborhood");
  const home = focus.id.split("#")[0]?.toLowerCase() === graph.repository.toLowerCase();
  // An opaque prerequisite can still have dependents that declared it.
  // Its own prerequisite list has unknown coverage in the Rust report.
  const opaque = subject.opaque || subject.untrusted;
  check((successors.coverage === "complete") === (home && graph.scope === "repository") &&
    predecessors.coverage === (opaque ? "unknown" : "complete") &&
    predecessors.items.every(p => p.completed === (nodes.get(p.id)?.state === "done")),
    "Inconsistent scope or completion evidence");
  checkPage(predecessors, predecessors.items.map(p => p.id), parents.get(focus.id) ?? [], limit);
  checkPage(successors, successors.items.map(s => s.id), children.get(focus.id) ?? [], limit);
  for (const successor of successors.items) {
    const { id, after_completion, hold_reasons, remaining_blockers: rest } = successor;
    const others = (parents.get(id) ?? []).filter(p => p !== focus.id && nodes.get(p)?.state !== "done");
    checkPage(rest, rest.items, others, limit);
    check(matches(successor, nodes.get(id)) &&
      (after_completion === "held") === (hold_reasons.length > 0) &&
      (after_completion === "held" || (after_completion === "unblocked") === (rest.observed === 0)),
      "Inconsistent neighborhood status or blocker evidence");
  }
}

export async function readPreviews(graph: GraphObservation, files: readonly Blob[] = []): Promise<Planning["previews"]> {
  const byFocus: Record<string, Neighborhood | null> = {};
  if (!Array.isArray(files)) return { byFocus, rejected: 1 };
  if (!files.length) return { byFocus, rejected: 0 };
  const lookup = index(graph);
  const runs = new Map<string, string>();
  let rejected = 0;
  for (const file of files) {
    try {
      check(file instanceof Blob, "Expected a neighborhood file");
      const row = report(decode(await file.arrayBuffer()));
      verify(row, lookup);
      const id = row.focus.id;
      const duplicate = runs.get(row.run);
      if (duplicate) byFocus[duplicate] = null;
      byFocus[id] = duplicate !== undefined || Object.hasOwn(byFocus, id) ? null : row;
      runs.set(row.run, id);
    } catch (error) {
      if (!(error instanceof InvalidObservation || error instanceof DOMException)) throw error;
      rejected++;
    }
  }
  return { byFocus, rejected };
}
