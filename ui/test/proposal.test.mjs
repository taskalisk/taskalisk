import assert from "node:assert/strict";
import { test } from "node:test";
import { projectScene } from "../dist/scene.js";
import { advice, capture, guide, jsonl, node, open, press, rows, text } from "./planning-fixtures.mjs";

async function plan(value, name = "planning/partial", output) {
  return projectScene(press(await open(capture(name, { guide: advice(value) }, output)), "p"));
}

for (const [field, name, target] of [
  ["author", "proposal-status", v => v],
  ["objective", "proposal-objective", v => v],
  ["uncertainty", "proposal-uncertainty", v => v],
  ["next_action", "proposal-next", v => v],
  ["why", "step:0", v => v.steps[0]],
  ["claim", "claim:0:0", v => v.steps[0].claims[0]],
]) {
  test(field + " retains visible joined text and refuses formatting alone", async () => {
    const visible = "नमस्ते 👩‍💻";
    const sample = async content => {
      const value = guide();
      target(value)[field] = content;
      const { scene } = await plan(value);
      assert.deepEqual(node(scene, "plan-batch").metadata.issueIds, ["o/r#1", "o/r#2"]);
      return scene;
    };
    assert.ok(text(await sample(visible), name).includes(visible));
    assert.ok(text(await sample("\u2801"), name).includes("\u2801"), field + " accepts Braille dot one");
    const blank = await sample("\u2800");
    assert.equal(node(blank, "proposal-status").metadata.status, "unavailable", field + " rejects U+2800 alone");
    assert.equal(node(blank, "step:0"), undefined);
    const cases = ["\u200b", "\u2060", " \t ", "\u0000\u202e", "\u3164\ufe0f", " \u200d\u2060\t", " \u2800\u200b"];
    const results = await Promise.all(cases.map(sample));
    assert.deepEqual(results.map(scene => node(scene, "proposal-status").metadata.status),
      cases.map(() => "unavailable"));
    assert.ok(results.every(scene => !node(scene, "step:0")));
  });
}

test("the accessible proposal identifies its author, purpose, revision and limits without enabling adoption", async () => {
  const value = guide();
  const { scene } = await plan(value);
  const proposal = scene.nodes.filter(n => n.parentId === "proposal");
  const lines = proposal.map(n => n.text.value);
  assert.ok(lines.length >= 8);
  assert.ok(lines.every(line => line.startsWith("[AI] ")));
  assert.ok(lines.some(s => s.includes(value.author)));
  assert.ok(lines.some(s => s.includes(value.objective)));
  assert.ok(lines.some(s => s.includes(value.artifact_hash)));
  assert.ok(lines.some(s => s.includes(value.planning_profile)));
  assert.ok(lines.some(s => s.includes(value.uncertainty)));
  assert.ok(lines.some(s => s.includes(value.next_action)));
  assert.match(text(scene, "proposal-status"), /proposal.*read.only.*adoption.*disabled/i);
  assert.equal(node(scene, "proposal-status").metadata.disabled, true);
  assert.ok(proposal.every(n => !n.actions?.length));
  assert.deepEqual(node(scene, "plan-batch").metadata.issueIds, ["o/r#1", "o/r#2"]);
  assert.doesNotMatch(text(scene, "plan-batch"), /\[AI\]/);
});

test("proposal evidence, step rationale and individual claims keep separate, unverified citations", async () => {
  const value = guide();
  const { scene } = await plan(value);
  const [step] = value.steps;
  assert.match(text(scene, "proposal-evidence"), /o\/r#1.*o\/r#6/);
  assert.deepEqual(node(scene, "proposal-evidence").metadata.issueIds, value.evidence);
  assert.ok(text(scene, "step:0").includes(step.why));
  assert.deepEqual(node(scene, "step-sources:0").metadata.sources, step.sources);
  assert.ok(text(scene, "claim:0:0").includes(step.claims[0].claim));
  assert.deepEqual(node(scene, "claim-sources:0:0").metadata.sources, step.claims[0].sources);
  assert.ok(text(scene, "claim-sources:0:0").includes(step.claims[0].sources[0]));
  assert.match(text(scene, "claim-sources:0:0"), /unverified/i);
  assert.match(text(scene, "claim-sources:0:1"), /no sources/i);
  assert.deepEqual(node(scene, "claim-sources:0:1").metadata.sources, []);
  assert.doesNotMatch(text(scene, "claim-sources:0:1"), /o\/r|https/);
});

test("agent prose stays literal and cannot add a control or a line to either target", async () => {
  const value = guide();
  value.steps[0].why = 'Check\n\u001b[31m\u202e"key:run"';
  const output = await plan(value);
  assert.match(text(output.scene, "step:0"), /Check .*"key:run"/);
  assert.doesNotMatch(JSON.stringify(output), /\\u001b|\u202e|Check\\n/);
  assert.ok(!output.scene.actions.some(a => a.id === "key:run"));
});

for (const [problem, change, reason] of [
  ["mismatched hash", v => v.artifact_hash = "0".repeat(64), /stale.*hash/i],
  ["mismatched profile", v => v.planning_profile = "issue-dag-planning/4", /stale.*profile/i],
  ["missing profile", v => delete v.planning_profile, /profile/i],
  ["untrusted step", v => v.steps[0].id = "o/r#8", /unavailable/i],
  ["unknown support", v => v.evidence = ["o/r#99"], /unavailable/i],
  ["duplicate step", v => v.steps.push(v.steps[0]), /unavailable/i],
  ["inverted transitive prerequisite", v => v.steps.unshift({ id: "o/r#7", why: "Try it first" }), /unavailable/i],
  ["missing objective", v => v.objective = " ", /unavailable/i],
  ["redacted guidance", v => v.uncertainty = "[redacted]", /unavailable/i],
]) {
  test(problem + " withholds the proposal without hiding the compiler batch", async () => {
    const value = guide();
    change(value);
    const output = await plan(value);
    assert.match(text(output.scene, "proposal-status"), reason);
    assert.doesNotMatch(JSON.stringify(output), /Example planning agent|Inspect the prerequisite|query\.graphql/);
    assert.deepEqual(node(output.scene, "plan-batch").metadata.issueIds, ["o/r#1", "o/r#2"]);
  });
}

const permalink = guide().steps[0].claims[0].sources[0];
for (const [problem, source] of [
  ["branch", permalink.replace(/[0-9a-f]{40}/, "main")],
  ["line zero", permalink.replace("#L5-L8", "#L0")],
  ["descending range", permalink.replace("#L5-L8", "#L8-L1")],
  ["unsafe host", permalink.replace("github.com", "github.com@evil.example")],
  ["script", "javascript:alert(1)"],
  ["path escape", permalink.replace("src/", "../")],
  ["empty path", permalink.replace("src/query.graphql", "/")],
  ["directory", permalink.replace("src/query.graphql", "src/")],
  ["leading path separator", permalink.replace("src/", "/src/")],
  ["redaction", "[redacted]"],
  ["untrusted issue", "o/r#8"],
  ["unknown issue", "o/r#17"],
]) {
  test("reject " + problem + " as per-claim evidence", async () => {
    const value = guide();
    value.steps[0].claims[0].sources = [source];
    const output = await plan(value);
    assert.match(text(output.scene, "proposal-status"), /unavailable/i);
    assert.doesNotMatch(JSON.stringify(output), /Example planning agent|query\.graphql|javascript:|\[redacted\]/);
  });
}

test("a redacted plan cannot support a current recommendation even with a matching hash", async () => {
  const records = rows("planning/partial");
  records.at(-1).redacted = true;
  const output = await plan(guide(), "planning/partial", jsonl(records));
  assert.match(text(output.scene, "proposal-status"), /unavailable.*redact/i);
  assert.doesNotMatch(JSON.stringify(output), /Example planning agent/);
});
