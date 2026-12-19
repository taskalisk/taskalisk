import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";

let browser;
before(async () => { browser = await chromium.launch({ channel: "chrome" }); });
after(async () => { await browser.close(); });

async function open(t, { sample = "", ...options } = {}) {
  const page = await browser.newPage({ colorScheme: "light", viewport: { width: 1280, height: 800 }, ...options });
  const errors = [];
  const requests = [];
  page.setDefaultTimeout(5000);
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", event => { if (event.type() === "error") errors.push(event.text()); });
  page.on("request", request => requests.push(request.url()));
  t.after(async () => {
    await page.close();
    assert.deepEqual(errors, []);
    assert.deepEqual(requests.filter(url => !url.startsWith("file:")), []);
  });
  await page.context().setOffline(true);
  await page.goto(new URL("../dist-test/index.html" + sample, import.meta.url).href);
  assert.ok(await page.evaluate(() => Boolean(window.fixture?.frame)), "local fixture mounts");
  return page;
}

const node = (page, id) => page.locator('[data-bijou-node-id="' + id + '"]');
const frame = page => page.evaluate(() => window.fixture.frame);
const selected = page => node(page, "selection").innerText();

async function remount(page, observation) {
  await page.evaluate(next => {
    window.fixture.destroy();
    window.fixture = TaskaliskExplorer.mount(document.querySelector("main"), next);
  }, observation);
}

function cloneNode(template, id, extras) {
  return { ...template, id, ...extras };
}

async function sevenNode(page) {
  return page.evaluate(() => {
    const base = structuredClone(window.fixture.frame.observation);
    const template = base.nodes[0];
    const nodes = [
      ["o/r#1", "open", 0, "Docs", "feature", "Root capture"],
      ["o/r#2", "blocked", 1, "Docs", "feature", "Write the guide"],
      ["o/r#3", "blocked", 1, "Docs", "review", "Review the guide"],
      ["o/r#4", "open", 0, "Runtime", "feature", "Keep selection"],
      ["o/r#5", "blocked", 1, "Runtime", "feature", "Reveal the card"],
      ["o/r#6", "blocked", 2, "Runtime", "review", "Zoom the graph"],
      ["o/r#7", "open", 0, null, "unassigned", "Isolated task"],
    ].map(([id, state, wave, milestone, workstream, title]) => ({
      ...template, id, state, status: state === "open" ? "open" : "open", wave,
      rank: wave === 0 ? 1 : null, milestone, workstream, title,
      sizeHours: id === "o/r#4" ? null : 2, opaque: false, untrusted: false,
    }));
    const declared = [
      { from: "o/r#1", to: "o/r#2" }, { from: "o/r#1", to: "o/r#3" },
      { from: "o/r#4", to: "o/r#5" }, { from: "o/r#5", to: "o/r#6" },
    ];
    return {
      ...base, scope: "rooted", roots: ["o/r#1"], nodes, edges: {
        declared, reduced: declared, redundant: [], completed: [],
      },
      waves: [
        { wave: 0, label: "Wave 0", ids: ["o/r#1", "o/r#4", "o/r#7"] },
        { wave: 1, label: "Wave 1", ids: ["o/r#2", "o/r#3", "o/r#5"] },
        { wave: 2, label: "Wave 2", ids: ["o/r#6"] },
      ],
      frontier: ["o/r#1", "o/r#4", "o/r#7"], batch: ["o/r#1"],
      findings: [{ subject: "o/r#2", code: "taskalisk.acceptance-missing", message: "Missing acceptance heading" }],
      metrics: { ...base.metrics, isolated_open_nodes: ["o/r#7"], isolated_open_node_count: 1, open_node_count: 7 },
    };
  });
}

async function inventory(page, count, openCount) {
  return page.evaluate(({ count, openCount }) => {
    const base = structuredClone(window.fixture.frame.observation);
    const template = base.nodes[0];
    const nodes = Array.from({ length: count }, (_, i) => {
      const open = i < openCount;
      return {
        ...template, id: "o/r#" + (i + 1), title: "Issue " + (i + 1),
        state: open ? "open" : "blocked", status: "open", wave: open ? 0 : 1,
        rank: open ? i + 1 : null, milestone: i % 2 ? "Docs" : "Runtime",
        workstream: i % 3 ? "feature" : "review", sizeHours: i % 5 === 0 ? null : 1,
        opaque: false, untrusted: false,
      };
    });
    return {
      ...base, scope: "repository", roots: [], nodes,
      edges: { declared: [], reduced: [], redundant: [], completed: [] },
      waves: [
        { wave: 0, label: "Wave 0", ids: nodes.filter(node => node.wave === 0).map(node => node.id) },
        { wave: 1, label: "Wave 1", ids: nodes.filter(node => node.wave === 1).map(node => node.id) },
      ],
      frontier: nodes.filter(node => node.state === "open").map(node => node.id),
      batch: ["o/r#1"], findings: [],
      metrics: { ...base.metrics, isolated_open_nodes: [], isolated_open_node_count: 0, open_node_count: openCount },
    };
  }, { count, openCount });
}

test("the rooted fixture draws the declared prerequisite-to-dependent arrow", async t => {
  const page = await open(t);
  const arrow = page.locator('[data-explorer-edge="o/r#2>o/r#1"]');
  assert.equal(await arrow.count(), 1, "declared arrow from o/r#2 to o/r#1");
  assert.equal(await page.locator("[data-explorer-edge]").count(), 1, "only supplied declared edges");
});

test("an empty graph draws no arrows and keeps the empty list", async t => {
  const page = await open(t, { sample: "#empty" });
  assert.equal(await page.locator("[data-explorer-edge]").count(), 0);
  assert.equal(await page.getByText("No visible issues").count(), 1);
});

test("a seven-node rooted graph draws only declared arrows and groups by milestone and workstream", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  assert.deepEqual(
    (await page.locator("[data-explorer-edge]").evaluateAll(edges => edges.map(edge => edge.dataset.explorerEdge))).sort(),
    ["o/r#1>o/r#2", "o/r#1>o/r#3", "o/r#4>o/r#5", "o/r#5>o/r#6"],
  );
  assert.match(await page.locator("[data-explorer-board]").innerText(), /Docs/);
  assert.match(await page.locator("[data-explorer-board]").innerText(), /Runtime/);
  assert.match(await page.locator("[data-explorer-board]").innerText(), /feature/);
  assert.match(await page.locator("[data-explorer-board]").innerText(), /review/);
  assert.match(await node(page, "scope").innerText(), /rooted/i);
});

test("observed status, issue warnings and unknown estimates stay distinct on the cards", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  assert.match(await node(page, "issue:o/r#1").innerText(), /open/i);
  assert.match(await node(page, "issue:o/r#2").innerText(), /blocked/i);
  assert.match(await node(page, "issue:o/r#2").innerText(), /Missing acceptance heading|acceptance/i);
  assert.match(await node(page, "issue:o/r#4").innerText(), /unknown estimate/i);
  assert.doesNotMatch(await node(page, "issue:o/r#1").innerText(), /unknown estimate/i);
  assert.match(await node(page, "issue:o/r#7").innerText(), /isolated/i);
});

test("the inspector stays visible on a desktop viewport", async t => {
  const page = await open(t, { viewport: { width: 1280, height: 800 } });
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  assert.equal(await inspector.isVisible(), true);
  const box = await inspector.boundingBox();
  assert.ok(box && box.width >= 200 && box.height >= 200, "desktop inspector remains on screen");
});

test("selection identity survives regrouping and repeated zoom", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await node(page, "issue:o/r#5").click();
  assert.equal((await frame(page)).selected, "o/r#5");
  await page.getByRole("button", { name: "Group by workstream" }).click();
  assert.equal((await frame(page)).selected, "o/r#5");
  assert.equal(await node(page, "issue:o/r#5").getAttribute("aria-pressed"), "true");
  await page.getByRole("button", { name: "Zoom in" }).click();
  await page.getByRole("button", { name: "Zoom in" }).click();
  await page.getByRole("button", { name: "Zoom out" }).click();
  assert.equal((await frame(page)).selected, "o/r#5");
  assert.equal(await node(page, "issue:o/r#5").count(), 1);
  await page.getByRole("button", { name: "Fit" }).click();
  assert.equal((await frame(page)).selected, "o/r#5");
});

test("selecting an off-screen task brings that card into view", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  for (let i = 0; i < 6; i++) await page.getByRole("button", { name: "Zoom in" }).click();
  await page.keyboard.press("/");
  await page.keyboard.type("o/r#6");
  await node(page, "choice:o/r#6").click();
  assert.equal((await frame(page)).selected, "o/r#6");
  const visible = await node(page, "issue:o/r#6").evaluate(card => {
    const board = card.closest("[data-explorer-board]").getBoundingClientRect();
    const rect = card.getBoundingClientRect();
    return rect.bottom > board.top && rect.top < board.bottom && rect.right > board.left && rect.left < board.right;
  });
  assert.equal(visible, true, "the selected off-screen card is brought into the board");
});

test("a compatible filter stays and a hidden selection explains the cleared filter", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await page.getByRole("button", { name: "Show open issues" }).click();
  assert.equal(await node(page, "issue:o/r#1").count(), 1);
  assert.equal(await node(page, "issue:o/r#2").count(), 0);
  await node(page, "issue:o/r#1").click();
  assert.equal(await page.getByRole("button", { name: "Show open issues" }).getAttribute("aria-pressed"), "true");
  await page.keyboard.press("/");
  await node(page, "choice:o/r#2").click();
  assert.equal((await frame(page)).selected, "o/r#2");
  assert.equal(await node(page, "issue:o/r#2").count(), 1);
  assert.match(await page.locator("[data-explorer-filter-note]").innerText(), /cleared|filter/i);
});

test("applying a filter that hides the selected issue reveals that card", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await node(page, "issue:o/r#5").click();
  await page.getByRole("button", { name: "Show open issues" }).click();
  assert.equal((await frame(page)).selected, "o/r#5");
  assert.equal(await node(page, "issue:o/r#5").count(), 1);
  assert.match(await page.locator("[data-explorer-filter-note]").innerText(), /cleared|filter/i);
});

test("search that excludes the selected title reveals that card", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await node(page, "issue:o/r#5").click();
  await page.getByRole("searchbox", { name: "Search issues" }).fill("Root capture");
  assert.equal((await frame(page)).selected, "o/r#5");
  assert.equal(await node(page, "issue:o/r#5").count(), 1);
  assert.match(await page.locator("[data-explorer-filter-note]").innerText(), /cleared|filter/i);
});

test("choosing the already selected hidden issue reveals that card", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await node(page, "issue:o/r#5").click();
  await page.getByRole("button", { name: "Show open issues" }).click();
  await page.keyboard.press("/");
  await node(page, "choice:o/r#5").click();
  assert.equal((await frame(page)).selected, "o/r#5");
  assert.equal(await node(page, "issue:o/r#5").count(), 1);
});

test("search keeps matching cards and preserves the selected issue", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await node(page, "issue:o/r#5").click();
  await page.getByRole("searchbox", { name: "Search issues" }).fill("Reveal");
  assert.equal(await node(page, "issue:o/r#5").count(), 1);
  assert.equal(await node(page, "issue:o/r#1").count(), 0);
  assert.equal((await frame(page)).selected, "o/r#5");
});

test("the 277-issue inventory distinguishes capture scope from a filtered subset", async t => {
  const page = await open(t);
  await remount(page, await inventory(page, 277, 106));
  assert.match(await node(page, "scope").innerText(), /277 issues/);
  assert.doesNotMatch(await node(page, "scope").innerText(), /106 of 277/);
  assert.match(await node(page, "scope").innerText(), /inventory|repository/i);
  await page.getByRole("button", { name: "Show open issues" }).click();
  assert.match(await node(page, "scope").innerText(), /106 of 277 issues/);
  assert.equal(await page.locator('[data-bijou-node-id^="issue:"]').count(), 106);
});

test("a rooted capture is not labelled as the entire inventory", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  const scope = await node(page, "scope").innerText();
  assert.match(scope, /rooted/i);
  assert.match(scope, /7 issues/);
  assert.doesNotMatch(scope, /277 issues/);
});

test("keyboard-only traversal moves among graph cards without dropping the selection", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await node(page, "issue:o/r#1").click();
  await node(page, "issue:o/r#1").focus();
  await page.keyboard.press("l");
  const after = await page.evaluate(() => document.activeElement?.getAttribute("data-bijou-node-id"));
  assert.match(String(after), /^issue:o\/r#/);
  assert.notEqual(after, "issue:o/r#1");
  await page.keyboard.press("Enter");
  assert.equal((await frame(page)).selected, String(after).slice("issue:".length));
  assert.match(await selected(page), new RegExp(String(after).slice("issue:".length).replace("#", "\\#")));
});

test("removing a node keeps the remaining selection and resize does not change it", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await node(page, "issue:o/r#4").click();
  await page.evaluate(() => {
    const current = window.fixture.frame;
    window.fixture.render({ ...current, hidden: ["o/r#7"] });
  });
  assert.equal((await frame(page)).selected, "o/r#4");
  assert.equal(await node(page, "issue:o/r#7").count(), 0);
  await page.setViewportSize({ width: 900, height: 640 });
  assert.equal((await frame(page)).selected, "o/r#4");
  assert.equal(await node(page, "issue:o/r#4").getAttribute("aria-pressed"), "true");
});

test("a long title remains literal on the selected card", async t => {
  const page = await open(t);
  const title = "Keep the selected issue visible while the grouped graph uses a very long title that wraps without becoming markup <b>plain</b>";
  await remount(page, await sevenNode(page));
  await page.evaluate(title => {
    const observation = structuredClone(window.fixture.frame.observation);
    observation.nodes[4].title = title;
    window.fixture.destroy();
    window.fixture = TaskaliskExplorer.mount(document.querySelector("main"), observation);
  }, title);
  assert.ok((await node(page, "issue:o/r#5").innerText()).includes("very long title"));
  assert.equal(await page.locator("b").count(), 0);
});

test("isolate connections keeps the selected issue and its declared neighbours", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await node(page, "issue:o/r#5").click();
  await page.getByRole("button", { name: "Isolate connections" }).click();
  assert.equal((await frame(page)).selected, "o/r#5");
  assert.equal(await node(page, "issue:o/r#5").count(), 1);
  assert.equal(await node(page, "issue:o/r#4").count(), 1);
  assert.equal(await node(page, "issue:o/r#6").count(), 1);
  assert.equal(await node(page, "issue:o/r#1").count(), 0);
});

test("the same fixture stays a list when spatial layout is unavailable", async t => {
  const page = await open(t);
  await remount(page, await sevenNode(page));
  await page.evaluate(() => { document.querySelector("[data-explorer-board]").dataset.spatial = "unavailable"; });
  await page.getByRole("button", { name: "Switch pane" }).click();
  assert.equal(await node(page, "issue:o/r#1").count(), 1);
  assert.equal(await node(page, "issue:o/r#6").count(), 1);
  assert.match(await page.locator("[data-explorer-board]").innerText(), /Keep selection|Root capture/);
  assert.equal((await frame(page)).selected, "o/r#1");
});

test("a failed plan remains a list without invented graph arrows", async t => {
  const page = await open(t, { sample: "#failed" });
  assert.equal(await page.locator("[data-explorer-edge]").count(), 0);
  assert.equal(await node(page, "issue:o/r#3").count(), 1);
});
