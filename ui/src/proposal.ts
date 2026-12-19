import type { GraphObservation } from "./observation.js";
import type { Proposal, Recommendation } from "./planning.js";
import { isObject } from "./schema.js";
import { check, decode, InvalidObservation, parse } from "./validation.js";

function prose(value: unknown) {
  // The blank Braille cell is a symbol. Preserve it and joiners inside substantive text.
  check(typeof value === "string" && /[^\s\u2800\p{Cc}\p{Cf}\p{Default_Ignorable_Code_Point}]/u.test(value)
    && !/\[redacted\]/i.test(value), "Missing or redacted proposal text");
  return value.trim();
}

// Literal citations only. No branch names, query parameters, relative paths,
// encoded separators or redirects. This validates syntax, not the cited claim.
function permalink(source: string) {
  const prefix = "https://github.com/";
  if (!source.startsWith(prefix)) return false;
  const target = source.slice(prefix.length);
  const link = /^[A-Za-z0-9-]+\/[\w.-]+\/blob\/[\da-fA-F]{40}\/[\w@.\/~+-]+#L([1-9]\d*)(?:-L([1-9]\d*))?$/.exec(target);
  if (!link) return false;
  const path = target.slice(0, target.indexOf("#"));
  if (path.split("/").some(part => !part || part === "." || part === "..")) return false;
  const first = Number(link[1]);
  const last = Number(link[2] ?? link[1]);
  return Number.isSafeInteger(first) && Number.isSafeInteger(last) && first <= last;
}

function references(value: unknown, modeled: Set<string>, allowCode: boolean): string[] {
  check(Array.isArray(value), "Expected a list of references");
  return value.map((ref: unknown) => {
    check(typeof ref === "string" && (modeled.has(ref) || (allowCode && permalink(ref))),
      "Unsupported proposal reference");
    return ref;
  });
}

function recommendation(step: unknown, modeled: Set<string>): Recommendation {
  check(isObject(step) && typeof step.id === "string" && modeled.has(step.id), "Unknown proposal step");
  const sources = (value: unknown) => references(value === undefined ? [] : value, modeled, true);
  const items = step.claims === undefined ? [] : step.claims;
  check(Array.isArray(items), "Expected a list of claims");
  const claims = items.map((item: unknown) => {
    check(isObject(item), "Expected a claim");
    return { claim: prose(item.claim), sources: sources(item.sources) };
  });
  return { id: step.id, why: prose(step.why), sources: sources(step.sources), claims };
}

// Omitted prerequisites still apply. For each step, reject a prerequisite
// that the author also proposed but placed later, including indirect ones.
function checkOrder(steps: readonly Recommendation[], graph: GraphObservation) {
  const pending = new Set(steps.map(step => step.id));
  check(pending.size === steps.length, "Repeated proposal step");
  const parents = new Map<string, string[]>();
  for (const { from, to } of graph.edges.declared) {
    if (!parents.has(to)) parents.set(to, []);
    parents.get(to)?.push(from);
  }
  const checked = new Set<string>();
  for (const { id } of steps) {
    const queue = [id];
    for (const item of queue) {
      if (checked.has(item)) continue;
      checked.add(item);
      for (const parent of parents.get(item) ?? []) {
        check(!pending.has(parent), "Proposal inverts a prerequisite");
        queue.push(parent);
      }
    }
    pending.delete(id);
  }
}

function readGuide(value: unknown, graph: GraphObservation, profile: string): Proposal {
  check(isObject(value), "Invalid guide");
  if (!value.planning_profile) return { kind: "unavailable", reason: "missing guide profile" };
  check(typeof value.artifact_hash === "string" && /^[0-9a-f]{64}$/.test(value.artifact_hash),
    "Missing or invalid proposal hash");
  if (value.planning_profile !== profile) return { kind: "stale", reason: "different planning profile" };
  if (value.artifact_hash !== graph.artifactHash) return { kind: "stale", reason: "different graph hash" };
  const modeled = new Set(graph.nodes.filter(n => n.state !== "done" && !n.opaque && !n.untrusted).map(n => n.id));
  const evidence = references(value.evidence, modeled, false);
  check(evidence.length && Array.isArray(value.steps) && value.steps.length, "Missing evidence or steps");
  const steps = value.steps.map((item: unknown) => recommendation(item, modeled));
  checkOrder(steps, graph);
  return {
    kind: "proposal", artifact_hash: graph.artifactHash, planning_profile: profile,
    author: prose(value.author), objective: prose(value.objective), evidence,
    uncertainty: prose(value.uncertainty), next_action: prose(value.next_action), steps,
  };
}

export async function readProposal(graph: GraphObservation, profile: string | null,
  redacted: boolean, guide?: Blob): Promise<Proposal> {
  if (!guide) return { kind: "unavailable", reason: "no guide supplied" };
  if (redacted) return { kind: "unavailable", reason: "redacted plan" };
  if (!profile) return { kind: "unavailable", reason: "missing plan profile" };
  try {
    check(guide instanceof Blob, "Expected a guide file");
    return readGuide(parse(decode(await guide.arrayBuffer())), graph, profile);
  } catch (error) {
    if (!(error instanceof InvalidObservation || error instanceof DOMException)) throw error;
    return { kind: "unavailable", reason: "invalid or redacted guide, steps or sources" };
  }
}
