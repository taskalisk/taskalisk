/** Optional evidence attached to a single validated graph capture. */
export interface Planning {
  readonly profile: string | null;
  readonly redacted: boolean;
  readonly previews: {
    /** A duplicate focus has no unique answer. */
    readonly byFocus: Readonly<Record<string, Neighborhood | null>>;
    readonly rejected: number;
  };
  readonly proposal: Proposal;
}

interface Task {
  readonly id: string;
  readonly status: string;
  readonly hold_reasons: readonly string[];
}

interface Page<T> {
  readonly observed: number;
  readonly truncated: boolean;
  readonly items: readonly T[];
}

interface Covered<T> extends Page<T> {
  readonly coverage: "complete" | "unknown";
}

interface Successor extends Task {
  readonly after_completion: "blocked" | "held" | "unblocked";
  readonly remaining_blockers: Page<string>;
}

export interface Neighborhood {
  readonly run: string;
  readonly t: number;
  readonly seq: number;
  readonly artifact_hash: string;
  readonly source: {
    readonly repository: string | null;
    readonly roots: readonly string[] | null;
    readonly roots_truncated: boolean;
  };
  readonly focus: Task;
  readonly limit: number;
  readonly predecessors: Covered<{ readonly id: string; readonly completed: boolean }>;
  readonly successors: Covered<Successor>;
}

interface Claim {
  readonly claim: string;
  readonly sources: readonly string[];
}

export interface Recommendation {
  readonly id: string;
  readonly why: string;
  readonly sources: readonly string[];
  readonly claims: readonly Claim[];
}

export type Proposal =
  | { readonly kind: "unavailable" | "stale"; readonly reason: string }
  | {
    readonly kind: "proposal";
    readonly artifact_hash: string;
    readonly planning_profile: string;
    readonly author: string;
    readonly objective: string;
    readonly evidence: readonly string[];
    readonly uncertainty: string;
    readonly next_action: string;
    readonly steps: readonly Recommendation[];
  };
