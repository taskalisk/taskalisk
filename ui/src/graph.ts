import type { Edge, GraphNode, GraphObservation, Metrics } from "./observation.js";
import type { Run } from "./run.js";
import { isDag } from "./schema.js";
import { check, decode, digest, equal, issueId, parse } from "./validation.js";

type Edges = GraphObservation["edges"];

function sameEdges(actual: readonly Edge[], expected: readonly Edge[]) {
  const keys = new Set(expected.map(({ from, to }) => from + ">" + to));
  return actual.length === expected.length && actual.every(({ from, to }) =>
    issueId(from) && issueId(to) && keys.delete(from + ">" + to));
}

function checkEdges(run: Run, edges: Edges, metrics: Metrics) {
  const completed = run.details.flatMap(({ id, completed_parents }) =>
    completed_parents.map((from) => ({ from, to: id })));
  const outgoing = run.details.flatMap(({ id, directly_unlocks }) =>
    directly_unlocks.map((to) => ({ from: id, to })));
  const incoming = run.details.flatMap(({ id, open_parents }) =>
    open_parents.map((from) => ({ from, to: id })));
  const redundant = run.findings.filter((f) => f.code === "edge.redundant");
  const open = new Set(run.details.map((d) => d.id));
  check(sameEdges(edges.reduced, run.edges) && sameEdges(edges.reduced, outgoing) &&
    sameEdges(edges.reduced, incoming) && sameEdges(edges.completed, completed) &&
    sameEdges(edges.declared, [...edges.completed, ...edges.reduced, ...edges.redundant]) &&
    edges.redundant.length === redundant.length &&
    edges.redundant.every(({ from, to, implied_via }, i) => {
      const detail = redundant[i]?.detail;
      return open.has(from) && open.has(to) && open.has(implied_via) &&
        detail?.from === from && detail.to === to && detail.implied_via === implied_via;
    }), "Graph edges disagree with plan records");
  check(metrics.raw_open_edge_count === edges.reduced.length + edges.redundant.length &&
    metrics.reduced_open_edge_count === edges.reduced.length &&
    metrics.transitive_redundant_edges_removed_count === edges.redundant.length,
    "Graph edge counts disagree with the plan");
}

function readDag(bytes: ArrayBuffer) {
  const value = parse(decode(bytes));
  check(isDag(value), "Invalid or unsupported Taskalisk DAG");
  return value;
}

function nodesOf(run: Run, dag: ReturnType<typeof readDag>): GraphNode[] {
  const details = new Map(run.details.map((d) => [d.id, d]));
  const completed = new Set(dag.edges.completed.map((edge) => edge.from));
  const seen = new Set<string>();
  const nodes = dag.nodes.map((node) => {
    const { id, status, wave, state, rank, title, url, milestone, opaque, untrusted } = node;
    check(issueId(id) && !seen.has(id.toLowerCase()), "Invalid or duplicate graph node");
    seen.add(id.toLowerCase());
    const detail = details.get(id);
    if (state === "done") {
      check(!detail && completed.delete(id) && [status, wave, rank, title, url, milestone, opaque, untrusted]
        .every((value) => value === null), "Invalid completed prerequisite");
      return { ...node, priorityScore: null, sizeHours: null, workstream: null };
    }
    check(detail && detail.status === status && detail.wave === wave &&
      (detail.event === "frontier_node" ? detail.rank : null) === rank &&
      detail.title === title && detail.url === url && detail.milestone === milestone &&
      detail.untrusted === untrusted && detail.opaque === opaque, "Graph node disagrees with the plan");
    // issue-dag L4 uses null for absent estimates and 1..=MAX_NUMBER for explicit hours.
    check(detail.size_hours === null || (detail.size_hours > 0 && detail.size_hours <= 2_147_483_647),
      "Invalid task estimate");
    check(typeof detail.workstream === "string" && detail.workstream.length > 0, "Invalid task workstream");
    // Check the two Rust presentations of a state. Use the artifact's
    // state directly, and never infer readiness from links in Explorer.
    check((status === "open" && state === (wave === 0 ? "open" : "blocked")) ||
      (status === "blocked" && state === "blocked") || (status === "wip" && state === "wip") ||
      (status === "parked" && state === "parked") || (status === "in-review" && state === "review") ||
      (status === "in-progress" && state === "active"), "Inconsistent observed node state");
    check(url === null || url.toLowerCase() === "https://github.com/" + id.toLowerCase().replace("#", "/issues/"),
      "Invalid issue URL");
    details.delete(id);
    return { ...node, sizeHours: detail.size_hours, priorityScore: detail.priority_score, workstream: detail.workstream };
  });
  check(!details.size && !completed.size, "Graph omits observed nodes");
  return nodes;
}

export async function graphObservation(run: Run, bytes: ArrayBuffer): Promise<GraphObservation> {
  const { capture, plan, graph, waves } = run;
  const { metrics, frontier, batch } = plan;
  check(plan.ok && metrics && frontier && batch && graph, "Expected a successful graph capture");
  check(graph.bytes === bytes.byteLength && graph.sha256 === await digest(bytes),
    "Graph bytes or SHA-256 disagree with the artifact record");
  const dag = readDag(bytes);
  check(dag.artifact_hash === capture.artifactHash && dag.source.repository === capture.repository &&
    equal(dag.source.roots, capture.roots), "Mismatched DAG source or plan hash");
  check(equal(dag.frontier, frontier) && equal(dag.critical_path, metrics.critical_path) &&
    metrics.critical_path_length === dag.critical_path.length &&
    (dag.weighted_critical_path === undefined) === (metrics.weighted_critical_path === undefined) &&
    equal(dag.weighted_critical_path ?? [], metrics.weighted_critical_path ?? []),
    "Graph frontier or critical path disagrees with the plan");
  check(dag.waves.length === waves.length && dag.waves.every(({ ids, label, wave }, i) => {
    const observed = waves[i];
    return observed && wave === i && observed.wave === wave && observed.label === label && equal(observed.ids, ids);
  }) && equal(dag.waves.flatMap((w) => w.ids), dag.nodes.filter((n) => n.state !== "done").map((n) => n.id)),
    "Graph waves disagree with the plan");
  checkEdges(run, dag.edges, metrics);
  const nodes = nodesOf(run, dag);
  const open = new Set(run.details.map((d) => d.id));
  check(metrics.critical_path.every((id) => open.has(id)) &&
    (metrics.weighted_critical_path ?? []).every((id) => open.has(id)) &&
    metrics.isolated_open_nodes.every((id) => open.has(id)) &&
    metrics.isolated_open_node_count === metrics.isolated_open_nodes.length &&
    metrics.merged_count >= nodes.length - open.size &&
    metrics.max_parallel_width === waves.reduce((width, w) => Math.max(width, w.ids.length), 0),
    "Graph metrics disagree with observed nodes");
  const { weighted_critical_path: path, weighted_critical_path_hours: total, default_size_hours: fallback } = metrics;
  if (path && fallback !== undefined) {
    // Cross-check the supplied path and total, without choosing a path or a default.
    const sizes = new Map(nodes.map(node => [node.id, node.sizeHours]));
    check(path.reduce((sum, id) => sum + (sizes.get(id) ?? fallback), 0) === total,
      "Weighted path hours disagree with recorded estimates");
  }
  return {
    ...capture, kind: "graph", scope: capture.roots.length ? "rooted" : "repository",
    nodes, edges: dag.edges, waves: dag.waves, frontier, batch, metrics,
  };
}
