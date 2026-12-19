import { Ajv2020 } from "ajv/dist/2020.js";
import dag from "../../skills/taskalisk/schemas/taskalisk.dag.schema.json" with { type: "json" };
import plan from "../../skills/taskalisk/schemas/taskalisk.plan.schema.json" with { type: "json" };
import weighted from "../../skills/taskalisk/schemas/taskalisk.plan.v1.1.0.schema.json" with { type: "json" };
import v3 from "../../skills/taskalisk/schemas/taskalisk.plan.v1.2.0.schema.json" with { type: "json" };
import v4 from "../../skills/taskalisk/schemas/taskalisk.plan.v1.3.0.schema.json" with { type: "json" };
import frontier from "../../skills/taskalisk/schemas/taskalisk.frontier_node.schema.json" with { type: "json" };
import frontier11 from "../../skills/taskalisk/schemas/taskalisk.frontier_node.v1.1.0.schema.json" with { type: "json" };
import node from "../../skills/taskalisk/schemas/taskalisk.node.schema.json" with { type: "json" };
import node11 from "../../skills/taskalisk/schemas/taskalisk.node.v1.1.0.schema.json" with { type: "json" };
import batch from "../../skills/taskalisk/schemas/taskalisk.batch.schema.json" with { type: "json" };
import batch11 from "../../skills/taskalisk/schemas/taskalisk.batch.v1.1.0.schema.json" with { type: "json" };
import wave from "../../skills/taskalisk/schemas/taskalisk.wave.schema.json" with { type: "json" };
import edge from "../../skills/taskalisk/schemas/taskalisk.edge.schema.json" with { type: "json" };
import finding from "../../skills/taskalisk/schemas/taskalisk.finding.schema.json" with { type: "json" };
import finding11 from "../../skills/taskalisk/schemas/taskalisk.finding.v1.1.0.schema.json" with { type: "json" };
import finding12 from "../../skills/taskalisk/schemas/taskalisk.finding.v1.2.0.schema.json" with { type: "json" };
import finding13 from "../../skills/taskalisk/schemas/taskalisk.finding.v1.3.0.schema.json" with { type: "json" };
import finding14 from "../../skills/taskalisk/schemas/taskalisk.finding.v1.4.0.schema.json" with { type: "json" };
import artifact from "../../skills/taskalisk/schemas/taskalisk.artifact.schema.json" with { type: "json" };
import neighborhood from "../../skills/taskalisk/schemas/taskalisk.neighborhood.schema.json" with { type: "json" };
import type { Edge, GraphNode, GraphObservation, Metrics, Wave } from "./observation.js";
import type { Neighborhood } from "./planning.js";

export interface Plan {
  event: "plan";
  mode: string;
  ok: boolean;
  error_codes: string[];
  outcome: "compiled" | "cycle" | "unresolved";
  source?: { repository: string; roots: string[] };
  artifact_hash: string;
  planning_profile?: string;
  violating_issues?: number;
  metrics?: Metrics;
  frontier?: string[];
  open_frontier_count?: number;
  batch?: string[];
}

export interface NodeDetail {
  id: string;
  title: string;
  url: string | null;
  milestone: unknown;
  status: string;
  derived_status: string;
  untrusted: boolean;
  opaque: boolean;
  wave: number;
  priority_score: number;
  size_hours: number | null;
  workstream: string;
  completed_parents: string[];
  open_parents: string[];
  directly_unlocks: string[];
}

export interface Report {
  event: "finding";
  code: string;
  subject?: string;
  message: string;
  detail?: Record<string, unknown>;
}

export interface Artifact {
  event: "artifact";
  kind: string;
  path: string;
  bytes: number;
  sha256: string;
}

export type Line = {
  run: string;
  seq: number;
  t: number;
  _schema: { id: string; version: string };
} & (
  | Plan
  | ({ event: "frontier_node"; rank: number; score: { total: number } } & NodeDetail)
  | ({ event: "node" } & NodeDetail)
  | { event: "batch"; members: { id: string; title: string }[] }
  | ({ event: "wave" } & Wave)
  | ({ event: "edge" } & Edge)
  | Report
  | Artifact
);

interface Dag {
  source: { repository: string; roots: string[] };
  artifact_hash: string;
  nodes: Omit<GraphNode, "priorityScore" | "sizeHours" | "workstream">[];
  edges: GraphObservation["edges"];
  frontier: string[];
  waves: Wave[];
  critical_path: string[];
  weighted_critical_path?: string[];
}

// Only repository-owned schemas reach the compiler. Each checks both schema tag fields.
const ajv = new Ajv2020({ strictTypes: false, strictRequired: false, ownProperties: true });
const validators = new Map([
  plan, weighted, v3, v4, frontier, frontier11, batch, batch11, node, node11,
  wave, edge, finding, finding11, finding12, finding13, finding14, artifact,
].map((schema) => {
  const { id, version } = schema.properties._schema.properties;
  return [id.const + "@" + version.const, ajv.compile<Line>(schema)] as const;
}));

export const isDag = ajv.compile<Dag>(dag);
export const isNeighborhood = ajv.compile<Neighborhood>(neighborhood);

export function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function isLine(value: unknown): value is Line {
  if (!isObject(value) || !isObject(value._schema)) return false;
  const { id, version } = value._schema;
  if (typeof id !== "string" || typeof version !== "string") return false;
  const validate = validators.get(id + "@" + version);
  const record: unknown = value;
  if (!validate?.(record)) return false;
  if (record.event === "plan" && record.metrics) {
    // The published plan schema permits extensions. No untyped properties
    // (including weighted fields on an unweighted plan) enter the snapshot.
    const shape = version === "1.1.0" ? weighted : plan;
    const fields = shape.properties.metrics.properties;
    return Object.keys(record.metrics).every((key) => Object.hasOwn(fields, key));
  }
  return true;
}
