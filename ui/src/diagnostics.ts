import type { DiagnosticObservation, OpenIssue } from "./observation.js";
import type { Run } from "./run.js";
import { isObject } from "./schema.js";
import { check, decode, digest, issueId, parse } from "./validation.js";

// GitHub returns UTC DateTime strings. Round-trip to reject dates JS normalizes.
function checkRevision(updatedAt: unknown, startedAt: number) {
  check(typeof updatedAt === "string" && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{3})?Z$/.test(updatedAt),
    "Expected the issue update time in UTC");
  const time = Date.parse(updatedAt);
  check(time <= startedAt && new Date(time).toISOString() ===
    (updatedAt.includes(".") ? updatedAt : updatedAt.replace("Z", ".000Z")),
    "Stale plan or invalid issue update time");
}

function issue(row: unknown, run: Run): OpenIssue {
  check(isObject(row) && row.state === "OPEN" && typeof row.number === "number" &&
    Number.isSafeInteger(row.number) && row.number > 0, "Expected an open issue");
  const id = run.capture.repository + "#" + row.number;
  checkRevision(row.updatedAt, run.startedAt);
  if (run.untrusted.has(id.toLowerCase())) {
    return { id, untrusted: true, title: null, milestone: null };
  }
  check(typeof row.title === "string" && row.title.trim().length > 0, "Missing issue title");
  const milestone = row.milestone === null ? null : isObject(row.milestone) ? row.milestone.title : undefined;
  check(milestone === null || typeof milestone === "string",
    "Invalid issue milestone");
  return { id, untrusted: false, title: row.title, milestone };
}

function checkTitle(row: OpenIssue | undefined, observed: unknown) {
  // An offline bundle omits trusted titles. The inventory can supply them.
  if (!row || row.untrusted || observed === "(title not recorded in the bundle)") return;
  check(observed === row.title, "The inventory title disagrees with the plan");
}

function checkCoverage(run: Run, byId: Map<string, OpenIssue>) {
  const home = run.capture.repository.toLowerCase() + "#";
  for (const node of run.details) checkTitle(byId.get(node.id.toLowerCase()), node.title);
  const required = new Set(run.details.map((d) => d.id.toLowerCase()));
  const closed = new Set(run.details.flatMap((d) => d.completed_parents.map((id) => id.toLowerCase())));
  const optional = new Set<string>();
  for (const { subject, code, detail } of run.findings) {
    const id = subject?.toLowerCase();
    if (code === "issue.unmodeled" || code === "issue.opaque" || code === "container.excluded") {
      check(id && issueId(id) && detail && detail.id === subject, "Invalid discovery finding");
      checkTitle(byId.get(id), detail.title);
    }
    if (code === "parent.not_planned") {
      check(id && issueId(id) && detail?.parent === subject, "Missing closed parent");
      closed.add(id);
    } else if (code === "issue.untrusted" || code === "issue.opaque") {
      check(id && detail && detail.id === subject && (detail.state === "open" || detail.state === "closed"),
        "Missing issue identity or state");
      if (detail.state === "open") required.add(id);
      else closed.add(id);
    } else if (code === "issue.unmodeled" || code === "graph.cyclic_node" ||
      code === "prerequisite.unknown" || code.startsWith("taskalisk.")) {
      // The supported task-writing findings come from task_body::findings,
      // which considers only open issues, even on an uncompiled plan.
      check(id && issueId(id), "Missing finding subject");
      required.add(id);
    } else if (id && (code === "container.excluded" || code === "frontmatter.violation")) {
      // A referenced container or invalid document can be closed. These
      // findings alone carry no open/closed state.
      optional.add(id);
    }
  }
  for (const id of required) {
    if (id.startsWith(home)) check(byId.has(id), "The inventory omits an observed open issue");
  }
  for (const id of byId.keys()) {
    // Without a compiled graph, Rust emits no rows for unaffected tasks.
    check(!closed.has(id) && (run.plan.outcome !== "compiled" || required.has(id) || optional.has(id)),
      "The inventory includes an unexpected issue");
  }
}

export async function diagnostics(run: Run, plan: ArrayBuffer, bytes: ArrayBuffer): Promise<DiagnosticObservation> {
  const { capture } = run;
  check(!run.plan.ok && capture.roots.length === 0, "Diagnostics require a failed repository-wide plan");
  const inventory = parse(decode(bytes));
  check(isObject(inventory) && inventory.repository === capture.repository && inventory.run === capture.run &&
    inventory.planSha256 === await digest(plan), "Inventory belongs to another plan");
  check(Array.isArray(inventory.issues) && inventory.issues.length > 0 &&
    inventory.totalCount === inventory.issues.length, "Incomplete open issue inventory");
  const issues = inventory.issues.map((row: unknown) => issue(row, run));
  const byId = new Map(issues.map((row) => [row.id.toLowerCase(), row]));
  check(byId.size === issues.length, "Duplicate inventory issue");
  checkCoverage(run, byId);
  return { ...capture, kind: "diagnostics", scope: "repository", errors: run.plan.error_codes, issues };
}
