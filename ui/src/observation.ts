import type { Planning } from "./planning.js";

export interface TaskaliskPort {
  read(): Promise<Observation>;
}

export type Observation = GraphObservation | DiagnosticObservation;

interface Capture {
  readonly repository: string;
  readonly roots: readonly string[];
  readonly run: string;
  readonly capturedAt: number;
  readonly artifactHash: string;
  readonly findings: readonly Finding[];
}

export interface Finding {
  readonly subject: string | null;
  readonly code: string;
  readonly message: string;
}

export interface GraphObservation extends Capture {
  readonly kind: "graph";
  readonly planning?: Planning;
  readonly scope: "repository" | "rooted";
  readonly nodes: readonly GraphNode[];
  readonly edges: {
    readonly declared: readonly Edge[];
    readonly reduced: readonly Edge[];
    readonly redundant: readonly (Edge & { readonly implied_via: string })[];
    readonly completed: readonly Edge[];
  };
  readonly waves: readonly Wave[];
  readonly frontier: readonly string[];
  readonly batch: readonly string[];
  readonly metrics: Metrics;
}

export interface Edge {
  readonly from: string;
  readonly to: string;
}

export interface Wave {
  readonly wave: number;
  readonly label: string;
  readonly ids: readonly string[];
}

export interface GraphNode {
  readonly id: string;
  readonly title: string | null;
  readonly url: string | null;
  readonly state: "done" | "blocked" | "open" | "wip" | "active" | "review" | "parked";
  readonly status: string | null;
  readonly wave: number | null;
  readonly rank: number | null;
  readonly milestone: string | null;
  readonly opaque: boolean | null;
  readonly untrusted: boolean | null;
  readonly sizeHours: number | null;
  readonly priorityScore: number | null;
  readonly workstream: string | null;
}

export interface Metrics {
  readonly merged_count: number;
  readonly open_node_count: number;
  readonly raw_open_edge_count: number;
  readonly reduced_open_edge_count: number;
  readonly transitive_redundant_edges_removed_count: number;
  readonly edge_density: number;
  readonly edge_density_band_ok: boolean;
  readonly max_parallel_width: number;
  readonly critical_path_length: number;
  readonly critical_path: readonly string[];
  readonly isolated_open_node_count: number;
  readonly isolated_open_nodes: readonly string[];
  readonly weighted_critical_path?: readonly string[];
  readonly weighted_critical_path_hours?: number;
  readonly default_size_hours?: number;
}

export interface DiagnosticObservation extends Capture {
  readonly kind: "diagnostics";
  readonly scope: "repository";
  readonly errors: readonly string[];
  readonly issues: readonly OpenIssue[];
}

export interface OpenIssue {
  readonly id: string;
  readonly title: string | null;
  readonly milestone: string | null;
  readonly untrusted: boolean;
}
