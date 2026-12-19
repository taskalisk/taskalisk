import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { FileTaskalisk } from "../dist/files.js";

const text = (name) => readFileSync(new URL("./fixtures/" + name, import.meta.url), "utf8");
const sha256 = (data) => createHash("sha256").update(data).digest("hex");
const read = (files) => new FileTaskalisk(files).read();

function capture(name) {
  const records = text(name + ".jsonl").trimEnd().split("\n").map(JSON.parse);
  const graph = name === "failed" ? null : JSON.parse(text(name + ".dag.json"));
  const inventory = name === "failed" ? JSON.parse(text("failed.inventory.json")) : null;
  return { records, graph, inventory };
}

// After a semantic edit, seal the file again to exercise checks beyond byte integrity.
function seal({ records, graph, inventory }) {
  const data = JSON.stringify(graph);
  if (graph) {
    const artifact = records.find((line) => line.kind === "graph");
    artifact.bytes = Buffer.byteLength(data);
    artifact.sha256 = sha256(data);
  }
  const plan = records.map((line) => JSON.stringify(line)).join("\n") + "\n";
  if (inventory) inventory.planSha256 = sha256(plan);
  return {
    repository: "o/r",
    plan: new Blob([plan]),
    ...(graph ? { graph: new Blob([data]) } : { inventory: new Blob([JSON.stringify(inventory)]) }),
  };
}

function files(name) {
  const companion = name === "failed"
    ? { inventory: new Blob([text("failed.inventory.json")]) }
    : { graph: new Blob([text(name + ".dag.json")]) };
  return { repository: "o/r", plan: new Blob([text(name + ".jsonl")]), ...companion };
}

test("a rooted graph retains capture identity, observed status and the ordered plan", async () => {
  const graph = await read(files("root"));
  assert.equal(graph.kind, "graph");
  assert.equal(graph.scope, "rooted");
  assert.equal(graph.repository, "o/r");
  assert.deepEqual(graph.roots, ["o/r#1"]);
  assert.equal(graph.run, "01M9ZATYQT8MDGQM7P925YDQFE");
  assert.equal(graph.capturedAt, 1797421628156);
  assert.equal(graph.artifactHash, "0e5953c45888c273693c959d77483072770f01a81f405aefb659620cbf4d973f");
  assert.deepEqual(graph.edges.declared, [{ from: "o/r#2", to: "o/r#1" }]);
  assert.deepEqual(graph.frontier, ["o/r#2"]);
  assert.deepEqual(graph.batch, ["o/r#2"]);
  assert.equal(graph.metrics.critical_path_length, 2);
  assert.equal(graph.nodes[1].state, "blocked");
  assert.equal(graph.nodes[1].status, "open");
  assert.equal(graph.nodes[1].sizeHours, null);
  assert.equal(graph.nodes[0].priorityScore, 121);
  assert.equal(graph.nodes[1].rank, null);
});

test("open graph nodes keep the plan workstream and completed nodes omit it", async () => {
  const rooted = await read(files("root"));
  assert.deepEqual(rooted.nodes.map((node) => node.workstream), ["feature", "feature"]);
  const full = await read(files("full"));
  assert.equal(full.nodes[0].workstream, "feature");
  assert.equal(full.nodes[1].state, "done");
  assert.equal(full.nodes[1].workstream, null);
});

test("a full graph keeps completed blockers and their unknown values", async () => {
  const graph = await read(files("full"));
  assert.equal(graph.scope, "repository");
  assert.deepEqual(graph.roots, []);
  assert.deepEqual(graph.edges.completed, [{ from: "o/r#2", to: "o/r#1" }]);
  assert.equal(graph.nodes[1].state, "done");
  assert.equal(graph.nodes[1].title, null);
  assert.equal(graph.nodes[1].untrusted, null);
  assert.equal(graph.nodes[1].priorityScore, null);
  assert.equal(graph.nodes[1].wave, null);
  assert.deepEqual(graph.nodes.map((node) => node.id), ["o/r#1", "o/r#2"]);
});

test("a completed empty plan is a graph", async () => {
  const graph = await read(files("empty"));
  assert.equal(graph.kind, "graph");
  assert.deepEqual(graph.nodes, []);
  assert.equal(graph.metrics.open_node_count, 0);
});

test("nested snapshot data cannot be edited", async () => {
  const graph = await read(files("root"));
  assert.throws(() => { graph.nodes[0].rank = 9; }, TypeError);
  assert.throws(() => graph.metrics.critical_path.pop(), TypeError);
  assert.throws(() => { graph.edges.declared[0].from = "o/r#8"; }, TypeError);
  assert.throws(() => { graph.kind = "diagnostics"; }, TypeError);
});

test("issue titles remain inert Unicode strings even when they resemble markup", async () => {
  const input = capture("root");
  const title = "</script><strong>☃</strong>\u202e\u0000";
  input.graph.nodes[1].title = title;
  input.records.find((line) => line.event === "node").title = title;
  const graph = await read(seal(input));
  assert.equal(graph.nodes[1].title, title);
});

test("a structural failure exposes diagnostics only, even if Rust emitted a batch", async () => {
  const result = await read(files("failed"));
  assert.equal(result.kind, "diagnostics");
  assert.equal(result.scope, "repository");
  assert.deepEqual(result.errors, ["frontmatter.invalid"]);
  assert.deepEqual(result.findings.map((f) => f.code), ["issue.untrusted", "frontmatter.violation"]);
  assert.deepEqual(Object.keys(result).sort(), [
    "artifactHash", "capturedAt", "errors", "findings", "issues", "kind", "repository", "roots", "run", "scope",
  ]);
  assert.equal(result.issues[0].title, "Fix the index");
  assert.deepEqual(result.issues[1], { id: "o/r#3", untrusted: true, title: null, milestone: null });
  assert.doesNotMatch(JSON.stringify(result), /Secret untrusted title|Hidden milestone/);
});

test("all rows survive a large inventory without a display limit", async () => {
  const input = capture("failed");
  const { issues } = input.inventory;
  issues.push(...Array.from({ length: 5000 }, (_, i) => ({ ...issues[0], number: i + 4 })));
  input.inventory.totalCount = issues.length;
  // render::discovery_findings reports every unmodeled home seed, including its ID.
  const end = input.records.pop();
  const next = input.records.at(-1).seq + 1;
  input.records.push(...issues.slice(2).map(({ number, title }, i) => {
    const subject = "o/r#" + number;
    return {
      _schema: { id: "taskalisk.finding", version: "1.0.0" },
      event: "finding", run: end.run, seq: next + i, t: end.t,
      code: "issue.unmodeled", subject, detail: { id: subject, title, url: null },
      message: subject + " is an open home issue without frontmatter",
    };
  }));
  input.records.push({ ...end, seq: end.seq + 5000 });
  const result = await read(seal(input));
  assert.equal(result.issues.length, 5002);
  assert.equal(result.issues.at(-1).id, "o/r#5003");
});

const rejects = (input) => assert.rejects(read(input), { name: "InvalidObservation" });

for (const [name, edit] of [
  ["an incorrect byte count", (s) => s.replace('"bytes":1305', '"bytes":1304')],
  ["a changed digest", (s) => s.replace(/"sha256":"[a-f0-9]+"/, '"sha256":"' + "0".repeat(64) + '"')],
  ["a truncated last line", (s) => s.slice(0, -8)],
  ["a missing end record", (s) => s.slice(0, s.lastIndexOf("\n", s.length - 2) + 1)],
  ["an embedded blank record", (s) => s.replace("\n", "\n\n")],
]) {
  test("refuses " + name, async () => {
    const original = text("root.jsonl");
    const edited = edit(original);
    assert.notEqual(edited, original);
    await rejects({ ...files("root"), plan: new Blob([edited]) });
  });
}

for (const [name, edit] of [
  ["a different requested repository", (f) => { f.repository = "o/other"; }],
  ["a graph from a different run", (f) => { f.graph = files("full").graph; }],
  ["mixed graph and inventory files", (f) => { f.inventory = files("failed").inventory; }],
  ["a missing graph", (f) => { delete f.graph; }],
  ["invalid UTF-8", (f) => { f.plan = new Blob([new Uint8Array([255]), f.plan]); }],
]) {
  test("refuses " + name, async () => {
    const input = files("root");
    edit(input);
    await rejects(input);
  });
}

for (const [name, edit] of [
  ["a mixed run ID", ({ records }) => { records[2].run = "different"; }],
  ["an unknown bootstrap version", ({ records }) => { records[0]._schema.version = "1.2.0"; }],
  ["an unknown plan schema", ({ records }) => { records[1]._schema.id = "taskalisk.other"; }],
  ["a future node schema", ({ records }) => { records[2]._schema.version = "9.0.0"; }],
  ["a failed end", ({ records }) => { records.at(-1).status = 2; }],
  ["a mismatched receipt", ({ records }) => { records.at(-1).receipt = "other.jsonl"; }],
  ["a duplicate plan", ({ records }) => records.splice(1, 0, records[1])],
  ["a missing node detail", ({ records }) => records.splice(4, 1)],
  ["a missing batch", ({ records }) => records.splice(3, 1)],
  ["an omitted finding", ({ records }) => records.splice(8, 1)],
  ["a forged rank", ({ records }) => { records[2].rank = 2; }],
  ["a malformed nested score", ({ records }) => { delete records[2].score.terms.parked.points; }],
  ["a mismatched batch", ({ records }) => { records[1].batch = []; }],
  ["a mismatched metric", ({ records }) => { records[1].metrics.open_node_count++; }],
  ["an unsupported DAG version", ({ graph }) => { graph._schema.version = "2.0.0"; }],
  ["a mismatched artifact hash", ({ graph }) => { graph.artifact_hash = "0".repeat(64); }],
  ["a different DAG repository", ({ graph }) => { graph.source.repository = "o/other"; }],
  ["a widened capture", ({ graph }) => { graph.source.roots = []; }],
  ["a duplicate graph node", ({ graph }) => graph.nodes.push(graph.nodes[0])],
  ["a missing declared edge", ({ graph }) => { graph.edges.declared = []; }],
  ["a graph with a dangling edge", ({ graph }) => { graph.edges.reduced[0].from = "o/r#9"; }],
  ["an unknown state", ({ graph }) => { graph.nodes[0].state = "maybe"; }],
  ["an untrusted title in a graph", ({ graph, records }) => {
    graph.nodes[0].untrusted = records[2].untrusted = true;
  }],
]) {
  test("refuses " + name + " even with matching graph bytes", async () => {
    const input = capture("root");
    edit(input);
    await rejects(seal(input));
  });
}

for (const [name, edit] of [
  ["a rooted failure", ({ records }) => { records[1].source.roots = ["o/r#1"]; }],
  ["a transport error", ({ records }) => { records[1].error_codes = ["gh.command_failed"]; }],
  ["a failure missing its structural finding", ({ records }) => records.splice(-2, 1)],
  ["an incomplete failure", ({ records }) => { records.at(-1).status = 4; }],
  ["a successful end on a failed plan", ({ records }) => { records.at(-1).status = 0; }],
  ["a mismatched inventory run", ({ inventory }) => { inventory.run = "old"; }],
  ["a mismatched inventory repository", ({ inventory }) => { inventory.repository = "o/other"; }],
  ["an incomplete inventory", ({ inventory }) => { inventory.totalCount++; }],
  ["a duplicate issue", ({ inventory }) => { inventory.issues[1].number = 1; }],
  ["a closed issue", ({ inventory }) => { inventory.issues[0].state = "CLOSED"; }],
  ["a changed issue set", ({ inventory }) => { inventory.issues[0].number = 2; }],
  ["a stale plan", ({ inventory }) => { inventory.issues[0].updatedAt = "2036-12-01T00:00:00Z"; }],
  ["a changed untrusted issue", ({ inventory }) => { inventory.issues[1].updatedAt = "2036-12-01T00:00:00Z"; }],
  ["an invalid timestamp", ({ inventory }) => { inventory.issues[0].updatedAt = "2026-02-31T00:00:00Z"; }],
  ["a missing timestamp", ({ inventory }) => { delete inventory.issues[0].updatedAt; }],
]) {
  test("diagnostics refuse " + name, async () => {
    const input = capture("failed");
    edit(input);
    await rejects(seal(input));
  });
}

test("the inventory digest pins the entire failed stdout", async () => {
  const input = files("failed");
  input.plan = new Blob([text("failed.jsonl").replace("NONE", "none")]);
  await rejects(input);
});

// Byte-level fuzz target. A one-bit change always invalidates the sealed DAG.
const original = Buffer.from(text("empty.dag.json"));
for (const offset of [0, 1, 31, 63, 127, 255, original.length - 1]) {
  test("DAG byte corruption at offset " + offset + " fails closed", async () => {
    const bytes = Buffer.from(original);
    bytes[offset] ^= 1;
    await rejects({ ...files("empty"), graph: new Blob([bytes]) });
  });
}

test("a matching total cannot add an unseen issue to a compiled inventory", async () => {
  const input = capture("failed");
  input.inventory.issues.push({ ...input.inventory.issues[0], number: 8 });
  input.inventory.totalCount++;
  await rejects(seal(input));
});

function cycleCapture() {
  const input = capture("failed");
  const [start, plan] = input.records;
  const end = input.records.at(-1);
  delete plan.metrics;
  delete plan.frontier;
  delete plan.open_frontier_count;
  delete plan.batch;
  Object.assign(plan, { outcome: "cycle", error_codes: ["graph.cycle"], violating_issues: 0 });
  const findings = input.inventory.issues.map(({ number }, i) => ({
    _schema: { id: "taskalisk.finding", version: "1.0.0" },
    event: "finding", run: end.run, seq: 4 + i, t: end.t,
    code: "graph.cyclic_node", subject: "o/r#" + number, message: "On or behind a cycle",
  }));
  input.records = [start, plan, ...findings, { ...end, seq: 8 }];
  input.inventory.issues.push({ ...input.inventory.issues[0], number: 7 });
  input.inventory.totalCount++;
  return input;
}

test("a cycle lists the affected issues even when Rust cannot compile any nodes", async () => {
  const input = cycleCapture();
  const result = await read(seal(input));
  assert.equal(result.kind, "diagnostics");
  assert.deepEqual(result.errors, ["graph.cycle"]);
  assert.deepEqual(result.issues.map((row) => row.id), ["o/r#1", "o/r#3", "o/r#7"]);
});

function appendFinding(input, finding) {
  const end = input.records.pop();
  input.records.push({
    run: end.run, t: end.t, seq: input.records.at(-1).seq + 1, event: "finding",
    _schema: { id: "taskalisk.finding", version: "1.0.0" }, ...finding,
  }, { ...end, seq: end.seq + 1 });
}

test("a not-planned parent cannot appear as an open issue in a failed inventory", async () => {
  const input = cycleCapture();
  appendFinding(input, {
    code: "parent.not_planned", subject: "o/r#7", message: "Closed as not planned",
    detail: { parent: "o/r#7", child: "o/r#1", title: "(title not recorded in the bundle)" },
  });
  await rejects(seal(input));
});

test("an open task with a writing warning must be present even without compiled nodes", async () => {
  const input = cycleCapture();
  // task_body::findings only examines open issues.
  appendFinding(input, {
    _schema: { id: "taskalisk.finding", version: "1.2.0" },
    code: "taskalisk.scope-missing", subject: "o/r#4", severity: "warning", message: "Missing scope",
  });
  await rejects(seal(input));
});

function titledCapture() {
  const input = capture("failed");
  input.records[2].title = "Revised title";
  input.records[3].members[0].title = "Revised title";
  return input;
}

test("a concrete plan title must agree with the inventory", async () => {
  await rejects(seal(titledCapture()));
});

test("a current trusted title survives verification", async () => {
  const input = titledCapture();
  input.inventory.issues[0].title = "Revised title";
  const result = await read(seal(input));
  assert.equal(result.issues[0].title, "Revised title");
});

test("a concrete unmodeled issue title must agree with the inventory", async () => {
  const input = cycleCapture();
  appendFinding(input, {
    code: "issue.unmodeled", subject: "o/r#7", message: "Unmodeled issue",
    detail: { id: "o/r#7", title: "Revised title", url: null },
  });
  await rejects(seal(input));
});

// parley::Run::emit counts UTF-8 bytes before the LF. A sidecar consumes
// one receipt-only sequence number, including after the final finding.
function sizedFinding(name, bytes, sidecar) {
  const input = capture(name);
  const index = input.records.findLastIndex((record) => record.event === "finding");
  const finding = input.records[index];
  finding.message = "☃";
  finding.message += "x".repeat(bytes - Buffer.byteLength(JSON.stringify(finding)));
  assert.equal(Buffer.byteLength(JSON.stringify(finding)), bytes);
  for (const line of input.records.slice(index + 1)) line.seq += sidecar;
  return seal(input);
}

for (const [bytes, sidecar] of [[65535, 0], [65536, 0], [65537, 1]]) {
  test("a " + bytes + "-byte result uses the Rust sidecar interval", async () => {
    const graph = await read(sizedFinding("root", bytes, sidecar));
    assert.equal(graph.kind, "graph");
  });
}

test("a long final finding advances the receipt before a failed run ends", async () => {
  const result = await read(sizedFinding("failed", 65537, 1));
  assert.equal(result.kind, "diagnostics");
});

test("a long result without its sidecar interval is incomplete", async () => {
  await rejects(sizedFinding("root", 65537, 0));
});

test("a result exactly at the threshold cannot explain a missing record", async () => {
  await rejects(sizedFinding("root", 65536, 1));
});

for (const name of ["root", "failed"]) {
  test("a " + name + " run requires the receipt inputs interval", async () => {
    const input = capture(name);
    input.records.at(-1).seq--;
    await rejects(seal(input));
  });
}

test("frontier priority must agree with its own score total", async () => {
  const input = capture("root");
  input.records[2].priority_score = 1;
  await rejects(seal(input));
});

test("dispatch priority can differ from the frontier score", async () => {
  const input = capture("root");
  input.records[3].members[0].priority_score = 1;
  const graph = await read(seal(input));
  assert.equal(graph.nodes[0].priorityScore, 121);
});
