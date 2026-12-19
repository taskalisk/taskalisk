import { diagnostics } from "./diagnostics.js";
import { graphObservation } from "./graph.js";
import { readPreviews } from "./neighborhood.js";
import type { Observation, TaskaliskPort } from "./observation.js";
import { readProposal } from "./proposal.js";
import { readRun } from "./run.js";
import { check, decode } from "./validation.js";

export { InvalidObservation } from "./validation.js";

export interface PlanningFiles {
  readonly neighborhoods?: readonly Blob[];
  readonly guide?: Blob;
}

export type CaptureFiles = {
  readonly repository: string;
  readonly plan: Blob;
  readonly planning?: PlanningFiles;
} & (
  | { readonly graph: Blob; readonly inventory?: never }
  | { readonly inventory: Blob; readonly graph?: never }
);

function freeze<T>(value: T): T {
  if (value !== null && typeof value === "object") {
    for (const child of Object.values(value)) freeze(child);
    Object.freeze(value);
  }
  return value;
}

export class FileTaskalisk implements TaskaliskPort {
  readonly #files: CaptureFiles;

  constructor(files: CaptureFiles) {
    this.#files = files;
  }

  async read(): Promise<Observation> {
    const { repository, plan, graph, inventory, planning } = this.#files;
    check(typeof repository === "string" && plan instanceof Blob, "Expected a repository and a plan file");
    const bytes = await plan.arrayBuffer();
    const run = readRun(decode(bytes), repository);
    if (run.plan.ok) {
      check(graph instanceof Blob && inventory === undefined, "Supply only the matching DAG");
      const snapshot = await graphObservation(run, await graph.arrayBuffer());
      if (!planning) return freeze(snapshot);
      const { profile, redacted } = run;
      const previews = await readPreviews(snapshot, redacted || !profile ? [] : planning.neighborhoods);
      const proposal = await readProposal(snapshot, profile, redacted, planning.guide);
      return freeze({ ...snapshot, planning: { profile, redacted, previews, proposal } });
    }
    check(inventory instanceof Blob && graph === undefined, "Supply only the matching inventory");
    return freeze(await diagnostics(run, bytes, await inventory.arrayBuffer()));
  }
}
