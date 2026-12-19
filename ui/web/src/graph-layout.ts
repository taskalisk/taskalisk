import type { Frame } from "../../dist/frame.js";
import type { Field } from "./scene";

export const CARD = { width: 240, height: 148, gapX: 80, gapY: 16, pad: 24, heading: 36 };

export type GroupBy = "milestone" | "workstream";

export interface GraphNodeView {
  readonly id: string;
  readonly title: string | null;
  readonly milestone: string | null;
  readonly workstream?: string | null;
  readonly sizeHours?: number | null;
  readonly state?: string | null;
}

export interface Placed {
  readonly row: Field;
  readonly x: number;
  readonly y: number;
}

export interface Band {
  readonly id: string;
  readonly label: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly cards: readonly Placed[];
}

export interface GraphLayout {
  readonly width: number;
  readonly height: number;
  readonly bands: readonly Band[];
}

const findings = new Map([
  ["taskalisk.acceptance-missing", "Missing acceptance heading"],
  ["taskalisk.outcome-missing", "Missing outcome heading"],
  ["taskalisk.scope-missing", "Missing scope heading"],
  ["container.excluded", "Container represented by its children"],
  ["issue.untrusted", "Issue from an untrusted source"],
  ["issue.opaque", "Issue content unavailable"],
  ["frontmatter.violation", "Invalid issue frontmatter"],
]);

export function findingLabel(code: string) {
  return findings.get(code) ?? code.replace(/[.-]/g, " ");
}

export function graphNodes(frame: Frame) {
  const observation = frame.observation;
  const nodes = observation.kind === "graph" ? observation.nodes : observation.issues;
  return new Map(nodes.map(node => [node.id, node]));
}

export function issueWarnings(frame: Frame, issueId: string) {
  const key = issueId.toLowerCase();
  return frame.observation.findings
    .filter(finding => finding.subject?.toLowerCase() === key)
    .map(finding => findingLabel(finding.code));
}

export function isolated(frame: Frame, issueId: string) {
  return frame.observation.kind === "graph" && frame.observation.metrics.isolated_open_nodes.includes(issueId);
}

export function matchesQuery(row: Field, node: GraphNodeView | undefined, query: string) {
  if (!query) return true;
  const haystack = [row.facts.issueId, node?.title, row.label].filter(Boolean).join(" ").toLowerCase();
  return haystack.includes(query.toLowerCase());
}

export function neighbours(frame: Frame, issueId: string) {
  const ids = new Set([issueId]);
  if (frame.observation.kind !== "graph") return ids;
  for (const edge of frame.observation.edges.declared) {
    if (edge.from === issueId) ids.add(edge.to);
    if (edge.to === issueId) ids.add(edge.from);
  }
  return ids;
}

export function layoutGraph(rows: readonly Field[], nodes: Map<string, GraphNodeView>, groupBy: GroupBy): GraphLayout {
  const groups = new Map<string, Field[]>();
  for (const row of rows) {
    const node = nodes.get(String(row.facts.issueId));
    const label = groupBy === "workstream"
      ? (node?.workstream || "unassigned")
      : (typeof node?.milestone === "string" && node.milestone ? node.milestone : "No milestone");
    const list = groups.get(label) ?? [];
    list.push(row);
    groups.set(label, list);
  }
  const bands: Band[] = [];
  let y = CARD.pad;
  let width = CARD.pad * 2 + CARD.width;
  for (const [label, members] of groups) {
    const columns = new Map<number, Field[]>();
    for (const row of members) {
      const wave = typeof row.facts.wave === "number" ? row.facts.wave : 0;
      const column = columns.get(wave) ?? [];
      column.push(row);
      columns.set(wave, column);
    }
    const waves = [...columns.keys()].sort((a, b) => a - b);
    const cards: Placed[] = [];
    let bandHeight = CARD.heading;
    waves.forEach((wave, column) => {
      const list = columns.get(wave) ?? [];
      list.forEach((row, index) => {
        cards.push({
          row,
          x: CARD.pad + column * (CARD.width + CARD.gapX),
          y: y + CARD.heading + index * (CARD.height + CARD.gapY),
        });
      });
      bandHeight = Math.max(bandHeight, CARD.heading + list.length * (CARD.height + CARD.gapY));
      width = Math.max(width, CARD.pad * 2 + (column + 1) * CARD.width + column * CARD.gapX);
    });
    bands.push({
      id: groupBy + ":" + label, label, x: CARD.pad, y, width: width - CARD.pad * 2, height: bandHeight, cards,
    });
    y += bandHeight + CARD.pad;
  }
  return { width, height: Math.max(y, CARD.pad * 2), bands };
}

export function cardCenter(layout: GraphLayout, issueId: string) {
  for (const band of layout.bands) {
    const card = band.cards.find(item => item.row.facts.issueId === issueId);
    if (card) return { x: card.x + CARD.width / 2, y: card.y + CARD.height / 2, card };
  }
  return null;
}
