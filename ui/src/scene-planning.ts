import type { Frame } from "./frame-types.js";
import type { GraphObservation } from "./observation.js";
import type { Planning, Proposal } from "./planning.js";
import type { ExplorerBlock } from "./scene-block.js";

function coverage(page: { items: readonly unknown[]; observed: number; truncated: boolean }) {
  return page.items.length + " of " + page.observed + (page.truncated ? " · truncated" : "");
}

function explore(block: ExplorerBlock, selected: string | null, { previews, profile, redacted }: Planning) {
  const add = block.group("preview", "One-completion preview");
  const report = selected ? previews.byFocus[selected] : undefined;
  if (!report) {
    const reason = !selected ? "select an issue" : redacted ? "redacted plan"
      : !profile ? "missing planning profile" : report === null ? "duplicate neighborhood records"
      : previews.rejected ? "invalid or mismatched neighborhood input"
      : "no neighborhood captured for " + selected;
    add("preview-summary", "Preview unavailable — " + reason, "observation.planning.previews", { disabled: true });
    return;
  }

  const source = "observation.planning.previews.byFocus[" + JSON.stringify(selected) + "]";
  const { successors, predecessors, run, artifact_hash, limit } = report;
  const scope = (predecessors.coverage === "unknown" ? "prerequisite coverage unknown · successor " : "")
    + "coverage " + successors.coverage + (report.source.roots_truncated ? " · roots truncated" : "");
  add("preview-summary", "Compiler preview · If " + selected + " completes · " + scope + " · successors " + coverage(successors)
    + (predecessors.truncated ? " · prerequisites " + coverage(predecessors) : "") + " · no dispatch decision",
    source, { run, artifactHash: artifact_hash, profile, limit, focus: selected, coverage: successors.coverage,
      predecessorCoverage: predecessors.coverage, observed: successors.observed, truncated: successors.truncated,
      rootsTruncated: report.source.roots_truncated });
  successors.items.forEach((result, index) => {
    const { id, after_completion, hold_reasons, remaining_blockers: rest } = result;
    const status = after_completion === "unblocked" ? "dependency-ready" : after_completion;
    const holds = hold_reasons.length ? " · " + hold_reasons.join(", ") : "";
    const blockers = rest.observed ? " · still needs " + rest.items.join(", ") : "";
    add("preview:" + id, id + " · would be " + status + holds + blockers + (rest.truncated ? " · " + coverage(rest) : ""),
      source + ".successors.items[" + index + "]", { result });
  });
}

function critical(block: ExplorerBlock, graph: GraphObservation) {
  const add = block.group("critical", "Compiler critical paths");
  const { metrics, nodes } = graph;
  const count = metrics.critical_path;
  const hours = new Map(nodes.filter(n => n.state !== "done").map(n => [n.id, n.sizeHours]));
  const missing = [...hours].filter(([, h]) => h === null).map(([id]) => id);
  const estimates = (ids: readonly string[]) => {
    const known = ids.flatMap(id => hours.get(id) ?? []);
    const total = known.length ? known.reduce((sum, h) => sum + h, 0) + " h known" : "no known estimates";
    return total + " · " + (ids.length - known.length) + " missing";
  };
  add("count-path", "By task count · " + metrics.critical_path_length + (count.length === 1 ? " task" : " tasks")
    + " · " + (count.join(" → ") || "none") + " · " + estimates(count),
    "observation.metrics.critical_path", { issueIds: count, length: metrics.critical_path_length });

  const { weighted_critical_path: weighted, weighted_critical_path_hours: total, default_size_hours: fallback } = metrics;
  if (weighted && total !== undefined && fallback !== undefined) {
    add("weighted-path", "By effort · " + total + " h · " + estimates(weighted) + " · compiler default "
      + fallback + " h per missing estimate · " + (weighted.join(" → ") || "none"),
      "observation.metrics.weighted_critical_path", { issueIds: weighted, hours: total, defaultSizeHours: fallback });
  } else {
    add("weighted-path", "Effort path unavailable — capture the weighted critical path profile",
      "observation.planning.profile", { disabled: true });
  }
  add("estimates", "Missing estimates in this graph — " + (missing.join(", ") || "none"),
    "observation.nodes", { missing });
}

function guidance(block: ExplorerBlock, proposal: Proposal) {
  const add = block.group("proposal", "Agent guidance");
  const source = "observation.planning.proposal";
  if (proposal.kind !== "proposal") {
    const status = proposal.kind === "stale" ? "[AI] Stale proposal" : "Proposal unavailable";
    const next = proposal.kind === "stale" ? " · review the guide against this capture" : "";
    add("proposal-status", status + " — " + proposal.reason + next, source, { disabled: true, status: proposal.kind });
    return;
  }

  add("proposal-status", "[AI] Proposal by " + proposal.author + " · read-only · adoption and execution disabled",
    source + ".author", { disabled: true, status: proposal.kind });
  add("proposal-objective", "[AI] Objective — " + proposal.objective, source + ".objective");
  add("proposal-revision", "[AI] Graph " + proposal.artifact_hash + " · " + proposal.planning_profile,
    source, { artifactHash: proposal.artifact_hash, profile: proposal.planning_profile });
  add("proposal-evidence", "[AI] Proposal evidence — " + proposal.evidence.join(", "),
    source + ".evidence", { issueIds: proposal.evidence });
  const citations = (id: string, label: string, refs: readonly string[], path: string) => {
    const description = refs.length ? "unverified sources — " + refs.join(", ") : "no sources provided";
    add(id, "[AI] " + label + " · " + description, path + ".sources", { sources: refs });
  };
  proposal.steps.forEach(({ id, why, sources, claims }, index) => {
    const step = source + ".steps[" + index + "]";
    const name = "Step " + (index + 1);
    add("step:" + index, "[AI] " + name + " · " + id + " — " + why, step, { issueId: id });
    citations("step-sources:" + index, name, sources, step);
    claims.forEach((item, j) => {
      const path = step + ".claims[" + j + "]";
      const key = index + ":" + j;
      const label = "Claim " + (index + 1) + "." + (j + 1);
      add("claim:" + key, "[AI] " + label + " — " + item.claim, path + ".claim");
      citations("claim-sources:" + key, label, item.sources, path);
    });
  });
  add("proposal-uncertainty", "[AI] Uncertainty — " + proposal.uncertainty, source + ".uncertainty");
  add("proposal-next", "[AI] Suggested next action — " + proposal.next_action, source + ".next_action");
}

export function planning(block: ExplorerBlock, { observation, perspective, selected }: Frame) {
  if (observation.kind !== "graph" || !perspective || !observation.planning) return {};
  const { profile, proposal } = observation.planning;
  const name = { explore: "Explore", critical: "Critical path", plan: "Plan" }[perspective];
  const add = block.group("planning", "Planning perspective");
  add("perspective", name + " · " + (profile ?? "profile unavailable"), "perspective");
  add("revision", "Captured graph — " + observation.artifactHash, "observation.artifactHash");
  switch (perspective) {
    case "explore":
      explore(block, selected, observation.planning);
      break;
    case "critical":
      critical(block, observation);
      break;
    case "plan": {
      const report = block.group("plan", "Compiler plan");
      const { frontier, batch } = observation;
      report("plan-frontier", "Ranked frontier — " + (frontier.join(", ") || "empty"),
        "observation.frontier", { issueIds: frontier });
      report("plan-batch", "Compiler batch — " + (batch.join(", ") || "empty") + " · execution requires approval",
        "observation.batch", { issueIds: batch });
      guidance(block, proposal);
      break;
    }
    default:
      return perspective satisfies never;
  }
  return { perspective, planningProfile: profile };
}
