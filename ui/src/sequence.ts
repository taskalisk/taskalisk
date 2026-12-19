import type { Report } from "./schema.js";
import { check, InvalidObservation, issueId } from "./validation.js";

const encoder = new TextEncoder();

// parley::Run::emit measures the compact record before the LF. Its receipt
// sidecar, when present, consumes the next sequence number.
export function receiptPosition(seq: number, raw: string): number {
  return seq + (encoder.encode(raw).byteLength > 65_536 ? 1 : 0);
}

// The plan capture contains stdout only. Mirror cli::plan_errors for the
// three supported structural failures to measure the missing stderr lines.
// Object key order and the order of the issue IDs do not affect byte length.
function errorPayload(code: string, findings: Report[]) {
  const subjects = (name: string) => findings.filter((f) => f.code === name).map(({ subject }) => {
    check(subject && issueId(subject), "Invalid structural finding subject");
    return subject;
  });
  switch (code) {
    case "graph.cycle":
      return {
        problem: "Cycle detected in hard structural edges",
        remedy: "split the shared foundation into a predecessor issue, or remove the edge that closes the cycle",
        detail: { cyclic_nodes: subjects("graph.cyclic_node") },
      };
    case "frontmatter.invalid": {
      const issues = new Set(subjects("frontmatter.violation").map((id) => id.toLowerCase()));
      return {
        problem: issues.size + " issue(s) have invalid frontmatter",
        remedy: "fix each frontmatter.violation finding; do not dispatch from this plan",
        detail: { violating_issues: [...issues] },
      };
    }
    case "graph.unresolved_prerequisites":
      return {
        problem: "Unresolved prerequisites: unknown references and/or stale (merged) hints",
        remedy: "fix the references the prerequisite findings name",
        detail: {
          unknown: subjects("prerequisite.unknown").length,
          stale_merged_hints: subjects("prerequisite.stale_merged_hint").length,
        },
      };
    default:
      throw new InvalidObservation("Unsupported structural error");
  }
}

export function endSequence(previous: number, run: string, start: number, end: number,
  codes: readonly string[], findings: Report[]): number {
  // Success writes an artifact step. Failure writes an error for each code.
  let position = codes.length === 0 ? previous + 1 : previous;
  for (const code of codes) {
    const seq = position + 1;
    const payload = errorPayload(code, findings);
    const at = (t: number) => receiptPosition(seq, JSON.stringify({
      _schema: { id: "parley.error", version: "2.0.0" },
      event: "error", run, seq, t, code, retryable: false, ...payload,
    }));
    // The error timestamp is absent from stdout. Refuse an ambiguous
    // interval if its decimal width could change the sidecar decision.
    position = at(end);
    if (String(start).length !== String(end).length) {
      check(position === at(start), "Ambiguous error sidecar interval");
    }
  }
  // cli::input_specs declares observations for every plan. receipt.inputs
  // and parley.end each consume one final slot.
  return position + 2;
}
