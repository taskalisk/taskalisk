import { isLine, isObject } from "./schema.js";
import type { Line, Report } from "./schema.js";
import { endSequence, receiptPosition } from "./sequence.js";
import { check, equal, issueId, parse } from "./validation.js";

type PlanLine = Extract<Line, { event: "plan" }>;

const order = ["plan", "frontier_node", "batch", "node", "wave", "edge", "finding", "artifact"];

function frame(value: unknown, id: string, version: string) {
  check(isObject(value) && isObject(value._schema) &&
    value._schema.id === id && value._schema.version === version,
    "Missing or unsupported Parley envelope");
  check(typeof value.run === "string" && /^[A-Za-z0-9_-]+$/.test(value.run) &&
    typeof value.t === "number" && Number.isSafeInteger(value.t) && value.t >= 0 &&
    typeof value.seq === "number" && Number.isSafeInteger(value.seq), "Invalid run metadata");
  return { record: value, run: value.run, time: value.t, seq: value.seq };
}

export function readEnvelope(text: string) {
  check(text.endsWith("\n"), "Incomplete JSON Lines file");
  const rows = text.slice(0, -1).split("\n");
  const start = frame(parse(rows.shift() ?? ""), "parley.run.bootstrap", "1.1.1");
  const end = frame(parse(rows.pop() ?? ""), "parley.end", "1.0.0");
  const { paths, tool, v, event } = start.record;
  check(event === "run" && start.seq === 0 && tool === "taskalisk" &&
    typeof v === "string" && v.length > 0 && isObject(paths) &&
    typeof paths.receipt === "string" && paths.receipt.endsWith("/" + start.run + ".jsonl"),
    "Invalid Taskalisk bootstrap");
  check(end.record.event === "end" && end.run === start.run &&
    end.record.receipt === paths.receipt && typeof end.record.redacted === "boolean" &&
    end.time >= start.time, "Mismatched or incomplete run");

  return { start, end, rows, receipt: paths.receipt };
}

function records(text: string) {
  const { start, end, rows, receipt } = readEnvelope(text);
  let previous = 0;
  let position = 0;
  const lines = rows.map((raw) => {
    const row = parse(raw);
    check(isLine(row), "Invalid or unsupported Taskalisk record");
    const index = order.indexOf(row.event);
    check(row.run === start.run && row.t >= start.time && row.t <= end.time &&
      (previous === 0 || row.seq === previous + 1) && index >= position,
      "Missing, mixed or out-of-order plan records");
    previous = receiptPosition(row.seq, raw);
    position = index;
    return row;
  });
  return { start, end, lines, receipt, previous };
}

function checkOutcome(plan: PlanLine, findings: Report[]) {
  const violations = new Set(findings.filter((f) => f.code === "frontmatter.violation").map((f) => f.subject));
  const cycle = findings.some((f) => f.code === "graph.cyclic_node");
  const unresolved = findings.some((f) => f.code === "prerequisite.unknown");
  const codes = [];
  if (cycle) codes.push("graph.cycle");
  if (unresolved) codes.push("graph.unresolved_prerequisites");
  if (violations.size > 0) codes.push("frontmatter.invalid");
  check((plan.outcome === "cycle") === cycle && (plan.outcome === "unresolved") === unresolved &&
    plan.violating_issues === violations.size && equal(plan.error_codes, codes) &&
    plan.ok === (codes.length === 0), "The plan outcome disagrees with its findings");
}

function untrustedSubjects(findings: Report[]) {
  const untrusted = new Set<string>();
  for (const { code, subject, detail } of findings) {
    if (code !== "issue.untrusted") continue;
    check(subject && issueId(subject) && detail?.id === subject &&
      (detail.state === "open" || detail.state === "closed"), "Invalid untrusted issue finding");
    untrusted.add(subject.toLowerCase());
  }
  return untrusted;
}

export function readRun(text: string, repository: string) {
  const { start, end, lines, receipt, previous } = records(text);
  const plan = lines[0];
  check(plan?.event === "plan" && lines.filter((line) => line.event === "plan").length === 1 &&
    plan.mode === "github" && plan.source, "Expected one GitHub issue plan");
  const source = plan.source;
  check(issueId(repository + "#1") && source.repository.toLowerCase() === repository.toLowerCase() &&
    source.roots.every(issueId), "Invalid plan repository or roots");
  const findings = lines.filter((line) => line.event === "finding");
  checkOutcome(plan, findings);
  check(end.record.status === (plan.ok ? 0 : 2), "The plan did not complete as reported");

  check(end.seq === endSequence(previous, start.run, start.time, end.time, plan.error_codes, findings),
    "Invalid end sequence");
  const artifacts = lines.filter((line) => line.event === "artifact");
  const kinds = plan.ok ? ["graph", "mermaid", "dot", "html", "manifest"] : [];
  check(equal(artifacts.map((line) => line.kind), kinds), "Missing or unexpected plan artifacts");
  const graph = artifacts[0];
  const directory = receipt.slice(0, -".jsonl".length) + "/";
  const names = ["dag.json", "dag.md", "dag.dot", "dag.html", "manifest.json"];
  check(artifacts.every((file, i) => file.path === directory + names[i]),
    "Artifact path belongs to another run");
  const untrusted = untrustedSubjects(findings);
  const details = lines.filter((line) => line.event === "frontier_node" || line.event === "node");
  const batches = lines.filter((line) => line.event === "batch");
  const waves = lines.filter((line) => line.event === "wave");
  const edges = lines.filter((line) => line.event === "edge");
  if (plan.outcome === "compiled") {
    const members = batches[0]?.members;
    check(batches.length === 1 && members && plan.batch && plan.frontier && plan.metrics &&
      details.length === plan.metrics.open_node_count &&
      plan.open_frontier_count === plan.frontier.length &&
      equal(details.filter((d) => d.event === "frontier_node").map((d) => d.id), plan.frontier) &&
      equal(members.map((d) => d.id), plan.batch), "Incomplete plan details");
    check(waves.every((row, i) => row.wave === i && row.ids.length > 0) &&
      equal(waves.flatMap((row) => row.ids), details.map((d) => d.id)) &&
      details.every((d) => d.derived_status === (d.wave === 0 ? "open-frontier" : "blocked")) &&
      edges.length === plan.metrics.reduced_open_edge_count, "Incomplete wave or edge records");
    const byId = new Map(details.map((d) => [d.id, d]));
    check(waves.every((row) => row.ids.every((id) => byId.get(id)?.wave === row.wave)) &&
      byId.size === details.length && new Set(plan.batch).size === members.length &&
      members.every(({ id, title }) => {
        const d = byId.get(id);
        return d?.event === "frontier_node" && d.title === title && !d.untrusted;
      }), "Invalid batch or duplicate node");
    // Weighted plans can use a different priority in the dispatch batch.
    check(details.every((d) => d.event !== "frontier_node" || d.priority_score === d.score.total),
      "Frontier priority disagrees with its score total");
    check(details.every((d, i) => issueId(d.id) && (d.event !== "frontier_node" || d.rank === i + 1) &&
      d.untrusted === untrusted.has(d.id.toLowerCase()) &&
      (!d.untrusted || (d.opaque && d.title === "(untrusted issue)" && d.milestone === null))),
      "Invalid issue identity, rank or redaction");
  } else {
    check(!details.length && !batches.length && !waves.length && !edges.length,
      "Unexpected schedule in an uncompiled plan");
  }
  const capture = {
    repository: source.repository, roots: source.roots, run: start.run,
    capturedAt: end.time, artifactHash: plan.artifact_hash,
    findings: findings.map(({ code, subject, message }) => ({ code, subject: subject ?? null, message })),
  };
  // Plan 1.0 permits extensions but does not attest a profile. Later supported
  // versions each require their specific profile by schema.
  const profile = plan._schema.version === "1.0.0" ? null : plan.planning_profile ?? null;
  return { plan, capture, startedAt: start.time, details, waves, edges, findings, untrusted, graph,
    profile, redacted: end.record.redacted === true };
}

export type Run = ReturnType<typeof readRun>;
