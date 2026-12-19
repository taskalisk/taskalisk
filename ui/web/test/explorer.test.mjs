import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";
import { updateFrame } from "../../dist/frame.js";
import { dispatchAction, projectScene } from "../../dist/scene.js";

let browser;
before(async () => { browser = await chromium.launch({ channel: "chrome" }); });
after(async () => { await browser.close(); });

async function open(t, { sample = "", ...options } = {}) {
  const page = await browser.newPage({ colorScheme: "light", ...options });
  const errors = [];
  const requests = [];
  page.setDefaultTimeout(2500);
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
const action = (page, id) => page.locator('[data-bijou-action="' + id + '"]');
const frame = page => page.evaluate(() => window.fixture.frame);
const focused = page => page.evaluate(() => document.activeElement?.getAttribute("data-bijou-node-id"));
const selected = page => node(page, "selection").innerText();

async function observe(page) {
  await page.evaluate(() => {
    const { observation } = window.fixture.frame;
    window.fixture.destroy();
    window.messages = [];
    window.fixture = TaskaliskExplorer.mount(document.querySelector("main"), observation,
      message => window.messages.push(message));
  });
}

async function capture(page, name) {
  if (process.env.EXPLORER_CAPTURES) {
    await page.evaluate(() => Promise.allSettled(document.getAnimations().map(animation => animation.finished)));
    await page.screenshot({ path: process.env.EXPLORER_CAPTURES + "/" + name + ".png" });
  }
}

test("the registry workspace supplies all styles and application templates compose components", () => {
  const src = new URL("../src/", import.meta.url);
  const files = readdirSync(src, { recursive: true });
  assert.deepEqual(files.filter(path => path.endsWith(".css")), ["components/workspace.css"]);
  for (const file of files.filter(path => path.endsWith(".vue") && !path.startsWith("components/"))) {
    const component = readFileSync(new URL(file, src), "utf8");
    assert.doesNotMatch(component, /<style\b|\bstyle\s*=/, file);
    const template = component.slice(component.indexOf("<template>"));
    assert.doesNotMatch(template, /<(?!template\b|component\b|slot\b)[a-z][\w-]*(?=\s|>)/, file);
  }
});

test("the light and dark primary tokens come from the flyingrobots registry theme", async t => {
  const page = await open(t);
  const root = node(page, "explorer.root");
  const primary = () => root.evaluate(el => {
    const token = getComputedStyle(el).getPropertyValue("--primary").trim();
    const [lightness, chroma, hue] = token.slice(6, -1).split(/\s+/);
    const value = lightness.endsWith("%") ? parseFloat(lightness) / 100 : Number(lightness);
    return [Number(value.toFixed(4)), Number(chroma), Number(hue)];
  });
  assert.deepEqual(await primary(), [0.4206, 0.0739, 185.72], "light primary in OKLCH");
  await page.emulateMedia({ colorScheme: "dark" });
  await page.locator('[data-bijou-node-id="explorer.root"].dark').waitFor();
  assert.deepEqual(await primary(), [0.7599, 0.0666, 190.94], "dark primary in OKLCH");
});

for (const colorScheme of ["light", "dark"]) {
  test(colorScheme + " scrollbars follow the workspace theme in the board, inspector and drawer", async t => {
    const page = await open(t, { colorScheme, viewport: { width: 375, height: 585 } });
    await page.keyboard.press("d");
    await page.getByRole("dialog", { name: "Diagnostics" }).waitFor();
    const styles = () => page.evaluate(() => {
      const theme = getComputedStyle(document.querySelector('[data-bijou-node-id="explorer.root"]'));
      // Custom properties keep percentages. Computed colors use fractional lightness.
      const colors = value => Array.from(value.matchAll(/oklch\(([^)]+)\)/g), ([, channels]) =>
        channels.split(/\s+/).map(part => Number((parseFloat(part) / (part.endsWith("%") ? 100 : 1)).toFixed(5))));
      const surface = selector => {
        const style = getComputedStyle(document.querySelector(selector));
        return {
          scheme: style.colorScheme, width: style.scrollbarWidth, adjust: style.forcedColorAdjust,
          color: style.scrollbarColor === "auto" ? "auto" : colors(style.scrollbarColor),
        };
      };
      return {
        palette: colors(theme.getPropertyValue("--muted-foreground") + " " + theme.getPropertyValue("--muted")),
        board: surface("[data-explorer-board]"),
        inspector: surface('[data-bijou-node-id="inspector"] [aria-live="polite"]'),
        drawer: surface('[data-slot="drawer-content"] [data-slot="card-content"]'),
      };
    });
    const { palette, ...normal } = await styles();
    assert.equal(palette.length, 2, "both muted theme tokens resolve");
    const expected = { scheme: colorScheme, color: palette, width: "thin", adjust: "auto" };
    assert.deepEqual(normal, { board: expected, inspector: expected, drawer: expected });
    await page.emulateMedia({ forcedColors: "active" });
    const forced = await styles();
    for (const surface of [forced.board, forced.inspector, forced.drawer]) {
      assert.equal(surface.adjust, "auto");
      assert.equal(surface.color, "auto", "forced colors retain the system scrollbar palette");
      assert.equal(surface.width, "auto", "forced colors retain the system scrollbar width");
    }
  });
}

test("every declared scene action has its target and a screen reader name", async t => {
  const page = await open(t);
  const { scene } = projectScene(await frame(page));
  const controls = await page.locator("[data-bijou-action]").evaluateAll(elements => elements.map(
    el => [el.dataset.bijouAction, el.dataset.bijouNodeId],
  ));
  assert.deepEqual(controls.sort(), scene.actions.map(a => [a.id, a.targetNodeId]).sort());
  const session = await page.context().newCDPSession(page);
  const { nodes } = await session.send("Accessibility.getFullAXTree");
  const buttons = nodes.filter(n => !n.ignored && n.role.value === "button");
  assert.ok(buttons.length >= controls.length);
  assert.deepEqual(buttons.filter(button => !button.name?.value), []);
  assert.match(await node(page, "issue:o/r#1").innerText(), /blocked/i);
  assert.match(await node(page, "issue:o/r#2").innerText(), /open/i);
  assert.match(await node(page, "scope").innerText(), /dependents may be incomplete/);
});

test("pointer selection and inspector agree with the shared action bridge", async t => {
  const page = await open(t);
  await observe(page);
  const initial = await frame(page);
  const request = {
    sceneHash: projectScene(initial).sceneHash, actionId: "reveal:o/r#1", targetNodeId: "issue:o/r#1",
  };
  const expected = dispatchAction(initial, request);
  const row = action(page, request.actionId);
  assert.equal(await row.count(), 1, "a clickable issue card");
  await row.click();
  assert.deepEqual(await page.evaluate(() => window.messages), [request]);
  assert.equal((await frame(page)).selected, expected.frame.selected);
  assert.equal(await row.getAttribute("aria-pressed"), "true");
  assert.match(await selected(page), /o\/r#1/);
  assert.match(await node(page, "prerequisites").innerText(), /o\/r#2/);
  assert.equal(await focused(page), request.targetNodeId);
  assert.equal((await frame(page)).pending, null);
});

test("keyboard selects a card, enters Help and returns focus to the card", async t => {
  const page = await open(t);
  const row = node(page, "issue:o/r#1");
  assert.equal(await row.count(), 1, "a keyboard reachable issue");
  await row.focus();
  await page.keyboard.press("Enter");
  assert.match(await selected(page), /o\/r#1/);
  await page.keyboard.press("?");
  const dialog = page.getByRole("dialog", { name: "Help" });
  await dialog.waitFor();
  assert.match(await dialog.innerText(), /Open diagnostics/);
  await page.keyboard.press("v");
  assert.equal((await frame(page)).view, "graph");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  assert.equal(await focused(page), "issue:o/r#1");
  await capture(page, "keyboard");
});

test("touch opens a finding and reveals its subject in the narrow inspector", async t => {
  const page = await open(t, { hasTouch: true, viewport: { width: 375, height: 812 }, reducedMotion: "reduce" });
  const diagnostics = action(page, "key:d");
  assert.equal(await diagnostics.count(), 1, "touch diagnostics trigger");
  await diagnostics.tap();
  const finding = action(page, "diagnose:0");
  await finding.waitFor();
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 375);
  assert.deepEqual(await page.evaluate(() => document.getAnimations().map(a => a.playState)), []);
  await capture(page, "touch");
  await finding.tap();
  await page.getByRole("dialog").waitFor({ state: "hidden" });
  assert.equal((await frame(page)).selected, "o/r#1");
  assert.match(await selected(page), /o\/r#1/);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 375);
});

for (const width of [568, 600]) {
  test("touch selection leaves a readable inspector at " + width + " × 320", async t => {
    const page = await open(t, {
      viewport: { width, height: 320 }, hasTouch: true, isMobile: true, reducedMotion: "reduce",
    });
    await node(page, "issue:o/r#1").tap();
    assert.equal((await frame(page)).selected, "o/r#1");
    const dimensions = await node(page, "selection").evaluate(selection => {
      const viewport = selection.closest('[aria-live="polite"]');
      return { height: viewport.clientHeight, line: parseFloat(getComputedStyle(selection).lineHeight) };
    });
    assert.ok(dimensions.height >= dimensions.line, "inspector visible height " + dimensions.height);
    const last = node(page, "batch");
    await last.scrollIntoViewIfNeeded();
    assert.ok(await last.evaluate(el => {
      const viewport = el.closest('[aria-live="polite"]').getBoundingClientRect();
      const rect = el.getBoundingClientRect();
      return rect.top >= viewport.top && rect.bottom <= viewport.bottom && rect.bottom <= innerHeight;
    }), "the last inspector field is reachable");
  });
}

test("Diagnostics opens a bottom drawer with an issue and finding table", async t => {
  const page = await open(t, { reducedMotion: "reduce" });
  await page.keyboard.press("d");
  const drawer = page.getByRole("dialog", { name: "Diagnostics" });
  assert.equal(await drawer.getAttribute("data-slot"), "drawer-content");
  assert.ok(await drawer.evaluate(el => Math.abs(innerHeight - el.getBoundingClientRect().bottom) < 2));
  assert.equal(await drawer.getByRole("heading", { name: "Diagnostics" }).count(), 1);
  const table = drawer.getByRole("table");
  assert.equal(await table.getAttribute("data-slot"), "table");
  assert.deepEqual(await table.getByRole("columnheader").allInnerTexts(), ["Issue", "Finding"]);
  const rows = table.getByRole("row");
  assert.equal(await rows.count(), 1 + (await frame(page)).observation.findings.length);
  assert.match(await rows.nth(1).innerText(), /missing acceptance heading/i);
  assert.doesNotMatch(await rows.nth(1).innerText(), /taskalisk\.acceptance-missing/);
  assert.equal(await focused(page), "finding:0");
});

test("an excluded container is a capture note with keyboard-accessible compiler evidence", async t => {
  const page = await open(t);
  const finding = {
    code: "container.excluded", subject: "o/r#562",
    message: "o/r#562 is a container: its children are nodes and it is not",
  };
  await page.evaluate(finding => {
    const current = window.fixture.frame;
    window.fixture.render({ ...current, observation: { ...current.observation, findings: [finding] } });
  }, finding);
  await page.keyboard.press("d");
  const drawer = page.getByRole("dialog", { name: "Diagnostics" });
  assert.equal(await drawer.getByRole("heading", { name: "Capture note" }).count(), 1);
  const note = node(page, "finding:0");
  assert.match(await note.innerText(), /#562 groups the tasks in this plan\. Only its children appear in the graph\./);
  assert.doesNotMatch(await note.innerText(), /container\.excluded|o\/r#562/);
  assert.equal(await action(page, "diagnose:0").count(), 0);
  const details = drawer.getByRole("button", { name: "Compiler details" });
  await details.press("Enter");
  assert.ok((await drawer.innerText()).includes([finding.subject, finding.code, finding.message].join(" · ")));
  await page.keyboard.press("Escape");
  assert.equal((await frame(page)).overlays.length, 0);
});

test("one finding has no previous or next controls", async t => {
  const page = await open(t);
  await page.evaluate(() => {
    const { observation } = window.fixture.frame;
    const findings = observation.findings.slice(0, 1);
    window.fixture.render({ ...window.fixture.frame, observation: { ...observation, findings } });
  });
  await page.keyboard.press("d");
  assert.equal(await action(page, "key:up").count(), 0);
  assert.equal(await action(page, "key:down").count(), 0);
  assert.equal(await action(page, "diagnose:0").count(), 1);
  await page.keyboard.press("Enter");
  assert.equal((await frame(page)).selected, "o/r#1");
});

test("stacked Help describes diagnostics and restores the current finding", async t => {
  const page = await open(t);
  await page.keyboard.press("d");
  assert.equal(await action(page, "key:down").count(), 1, "diagnostics bindings");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("?");
  assert.match(await node(page, "help:down").innerText(), /Next/);
  await page.keyboard.press("Escape");
  assert.equal(await focused(page), "finding:1");
  await page.keyboard.press("Enter");
  assert.match(await selected(page), /o\/r#1/);
  assert.equal((await frame(page)).overlays.length, 0);
});

for (const [surface, index] of [["drawer", 4], ["failed plan", 1], ["capture note", 0]]) {
  test("Help returns to the expanded Compiler details in the " + surface, async t => {
    const page = await open(t, {
      sample: surface === "failed plan" ? "#failed" : "",
      viewport: { width: 375, height: 585 }, reducedMotion: "reduce",
    });
    if (surface === "capture note") {
      await page.evaluate(() => {
        const current = window.fixture.frame;
        const findings = [{ code: "container.excluded", subject: "o/r#562", message: "Container groups its children" }];
        window.fixture.render({ ...current, observation: { ...current.observation, findings } });
      });
    }
    if (surface !== "failed plan") await page.keyboard.press("d");
    const trigger = page.getByRole("button", { name: "Compiler details" }).nth(index);
    if (surface === "failed plan") await trigger.focus();
    else for (let i = 0; i < index * 2 + 1; i++) await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    const read = () => trigger.evaluate(button => {
      const scroller = button.closest('[data-slot="drawer-content"] [data-slot="card-content"], [data-explorer-board]');
      return {
        focus: document.activeElement === button ? "opener" : document.activeElement.dataset.bijouNodeId,
        expanded: button.ariaExpanded, scroll: scroller.scrollTop,
      };
    });
    const before = await read();
    assert.equal(before.focus, "opener");
    assert.equal(before.expanded, "true");
    if (surface === "drawer") assert.ok(before.scroll > 0, "opened a finding below the fold");
    await page.keyboard.press("?");
    const help = page.getByRole("dialog", { name: "Help" });
    await help.waitFor();
    await page.keyboard.press("Escape");
    await help.waitFor({ state: "hidden" });
    assert.deepEqual(await read(), before, "return to the same control, disclosure and scroll position");
    await page.keyboard.press("Enter");
    assert.equal((await read()).expanded, "false");
  });
}

for (const change of ["capture", "finding"]) {
  test("Help does not reopen evidence on a replacement " + change, async t => {
    const page = await open(t);
    await page.keyboard.press("d");
    const disclosure = page.getByRole("button", { name: "Compiler details" }).nth(4);
    await disclosure.press("Enter");
    assert.equal(await disclosure.getAttribute("aria-expanded"), "true");
    await page.keyboard.press("?");
    await page.evaluate(change => {
      const next = structuredClone(window.fixture.frame);
      if (change === "capture") next.observation.run += "-next";
      else next.observation.findings.reverse();
      window.fixture.render(next);
    }, change);
    await page.keyboard.press("Escape");
    assert.equal(await disclosure.getAttribute("aria-expanded"), "false", "keep replacement evidence closed");
    assert.equal(await focused(page), "finding:0");
  });
}

test("IME and literal shortcuts edit only the palette through frame text input", async t => {
  const page = await open(t);
  await observe(page);
  await page.keyboard.press("/");
  const input = page.getByRole("textbox", { name: "Find an issue" });
  assert.equal(await input.count(), 1, "named palette input");
  assert.equal(await focused(page), "query");
  await input.dispatchEvent("compositionstart");
  await input.dispatchEvent("keydown", { key: "Escape", isComposing: true });
  await input.dispatchEvent("keydown", { key: "d", isComposing: true });
  await input.dispatchEvent("compositionend");
  await page.keyboard.insertText("漢字");
  await page.keyboard.type("dv?/");
  assert.equal(await input.inputValue(), "漢字dv?/");
  assert.deepEqual((await frame(page)).overlays, [{ kind: "palette", query: "漢字dv?/" }]);
  assert.deepEqual(await page.evaluate(() => window.messages.at(-1)), { value: "漢字dv?/" });
  await input.fill("🍀edited");
  await page.keyboard.press("Home");
  await page.keyboard.press("Delete");
  assert.deepEqual((await frame(page)).overlays, [{ kind: "palette", query: "edited" }]);
});

for (const ending of ["frame replacement", "external dismissal", "IME commit"]) {
  test("the next palette accepts typing and Escape after " + ending, async t => {
    const page = await open(t);
    await observe(page);
    const initial = await frame(page);
    const session = await page.context().newCDPSession(page);
    const input = node(page, "query");
    const edits = () => page.evaluate(() => window.messages.filter(m => "value" in m).map(m => m.value));
    await page.keyboard.press("/");
    await session.send("Input.imeSetComposition", { text: "あ", selectionStart: 1, selectionEnd: 1 });
    assert.equal(await input.inputValue(), "あ");
    assert.equal((await frame(page)).overlays.at(-1).query, "");
    assert.deepEqual(await edits(), []);
    const committed = ending === "IME commit";
    if (committed) {
      await page.evaluate(() => window.fixture.render({ ...window.fixture.frame, hidden: ["o/r#2"] }));
      assert.equal(await input.inputValue(), "あ", "an unrelated render retains the composition");
      await session.send("Input.insertText", { text: "亜" });
      assert.equal((await frame(page)).overlays.at(-1).query, "亜");
    }
    const next = ending === "external dismissal"
      ? updateFrame(await frame(page), { type: "key", key: "escape" }).frame : initial;
    await page.evaluate(next => window.fixture.render(next), next);
    assert.equal(await input.count(), 0);
    const previous = committed ? ["亜"] : [];
    assert.deepEqual(await edits(), previous, "only a committed composition emits an edit");
    await page.keyboard.press("/");
    await page.keyboard.type("test");
    const text = await input.inputValue();
    const query = (await frame(page)).overlays.at(-1).query;
    await page.keyboard.press("Escape");
    const overlays = (await frame(page)).overlays;
    assert.deepEqual({ text, query, edits: await edits(), overlays }, {
      text: "test", query: "test", edits: [...previous, "t", "te", "tes", "test"], overlays: [],
    });
  });
}

for (const [change, query, committed] of [
  ["unrelated refresh", "a", "a亜"],
  ["new query", "replacement", "replacement"],
  ["new capture", "a", "a"],
  ["new capture and query", "replacement", "replacement"],
]) {
  test("IME commits only to the original palette query and capture after " + change, async t => {
    const page = await open(t);
    await observe(page);
    const session = await page.context().newCDPSession(page);
    const input = node(page, "query");
    await page.keyboard.press("/");
    await page.keyboard.type("a");
    await session.send("Input.imeSetComposition", { text: "あ", selectionStart: 1, selectionEnd: 1 });
    assert.equal(await input.inputValue(), "aあ");
    await page.evaluate(({ change, query }) => {
      const next = structuredClone(window.fixture.frame);
      if (change.includes("capture")) next.observation.run += "-next";
      next.overlays.at(-1).query = query;
      next.hidden = ["o/r#2"];
      window.fixture.render(next);
    }, { change, query });
    await session.send("Input.insertText", { text: "亜" });
    const text = await input.inputValue();
    const model = (await frame(page)).overlays.at(-1).query;
    const edits = await page.evaluate(() => window.messages.slice(1));
    assert.deepEqual({ text, model, edits }, {
      text: committed, model: committed, edits: committed === query ? [{ value: "a" }] : [{ value: "a" }, { value: committed }],
    });
    assert.equal(await focused(page), "query");
    await page.keyboard.press("End");
    await page.keyboard.type("!");
    assert.equal((await frame(page)).overlays.at(-1).query, committed + "!");
    await page.keyboard.press("Escape");
    assert.equal((await frame(page)).overlays.length, 0);
  });
}

test("the palette reports accepted edits once and ignores a rejected tab", async t => {
  const page = await open(t);
  await observe(page);
  await page.keyboard.press("/");
  const input = node(page, "query");
  for (const [text, query] of [["one", "one"], ["\ttwo", "onetwo"], ["\t", "onetwo"], ["three", "onetwothree"]]) {
    await page.keyboard.insertText(text);
    assert.equal(await input.inputValue(), query);
    assert.equal((await frame(page)).overlays.at(-1).query, query);
  }
  assert.deepEqual(await page.evaluate(() => window.messages.slice(1)), [
    { value: "one" }, { value: "onetwo" }, { value: "onetwothree" },
  ]);
});

test("an unrelated render retains the input node, caret, focus and palette scrolling", async t => {
  const page = await open(t, { viewport: { width: 360, height: 460 } });
  await page.evaluate(() => {
    const { observation } = window.fixture.frame;
    window.fixture.destroy();
    const nodes = Array.from({ length: 40 }, (_, i) => ({ ...observation.nodes[0], id: "o/r#" + (i + 1) }));
    window.fixture = TaskaliskExplorer.mount(document.querySelector("main"), { ...observation, nodes });
  });
  await page.keyboard.press("/");
  const input = node(page, "query");
  assert.equal(await input.count(), 1, "editable query above scrolling choices");
  await input.fill("unchanged");
  const state = await input.evaluate(async field => {
    field.setSelectionRange(1, 4);
    let list = document.querySelector('[data-bijou-node-id="choice:o/r#1"]');
    while (list && list.scrollHeight <= list.clientHeight) list = list.parentElement;
    if (!list) throw new Error("palette needs a scroll container");
    list.scrollTop = 40;
    const before = window.fixture.frame;
    window.fixture.render({ ...before, hidden: ["o/r#2"] });
    await new Promise(requestAnimationFrame);
    return [field === document.activeElement, field.value, field.selectionStart, field.selectionEnd, list.scrollTop];
  });
  assert.deepEqual(state, [true, "unchanged", 1, 4, 40]);
});

test("a second click delivered from a superseded scene cannot select the old row", async t => {
  const page = await open(t);
  await observe(page);
  assert.equal(await action(page, "reveal:o/r#1").count(), 1, "selectable first issue");
  await page.evaluate(() => {
    const old = document.querySelector('[data-bijou-action="reveal:o/r#2"]');
    document.querySelector('[data-bijou-action="reveal:o/r#1"]').click();
    old.click();
  });
  assert.equal((await frame(page)).selected, "o/r#1");
  assert.equal(await page.evaluate(() => window.messages.length), 1);
});

test("a displaced focus reply cannot consume an identical request on another frame", async t => {
  const page = await open(t);
  const initial = await frame(page);
  const other = updateFrame(initial, { type: "row", from: "graph", issueId: "o/r#1" }).frame;
  assert.equal(await node(page, "issue:o/r#1").count(), 1, "first frame has a focus target");
  await page.evaluate(replacement => {
    document.querySelector('[data-bijou-action="reveal:o/r#1"]').click();
    window.fixture.render(replacement);
  }, other);
  assert.deepEqual((await frame(page)).pending, other.pending);
});

test("the theme menu owns its keys and follows light, dark and system choices", async t => {
  const page = await open(t);
  const menu = page.getByRole("button", { name: /Theme/i });
  assert.equal(await menu.count(), 1, "theme chooser");
  const color = () => page.locator("main").evaluate(el => getComputedStyle(el.firstElementChild).color);
  const light = await color();
  await menu.click();
  await page.keyboard.press("d");
  assert.equal((await frame(page)).overlays.length, 0);
  await page.getByText("Dark", { exact: true }).click();
  assert.notEqual(await color(), light);
  await menu.click();
  await page.getByText("Light", { exact: true }).click();
  assert.equal(await color(), light);
  await page.emulateMedia({ colorScheme: "dark" });
  await menu.click();
  await page.getByText("System", { exact: true }).click();
  assert.notEqual(await color(), light);
});

test("hostile titles stay literal in cards, inspector and choices without network access", async t => {
  const page = await open(t);
  const title = '</script><img src="https://invalid.example/title"><b>plain</b> · #7';
  await page.evaluate(title => {
    const observation = structuredClone(window.fixture.frame.observation);
    observation.nodes[0].title = title;
    window.fixture.destroy();
    window.fixture = TaskaliskExplorer.mount(document.querySelector("main"), observation);
  }, title);
  assert.equal(await page.getByText(title, { exact: false }).count(), 2);
  await page.keyboard.press("/");
  assert.ok((await node(page, "choice:o/r#2").textContent()).includes(title));
  assert.equal(await page.locator("img, b").count(), 0);
});

test("failed plans show the initial diagnostic list without invented graph facts", async t => {
  const page = await open(t, { sample: "#failed" });
  assert.equal(await node(page, "finding:0").count(), 1, "initial finding");
  assert.match(await node(page, "finding:1").innerText(), /frontmatter.violation/);
  assert.match(await node(page, "issue:o/r#3").innerText(), /untrusted/);
  assert.equal(await node(page, "readiness").count(), 0);
});

test("an empty capture shows the declared empty state with no selection action", async t => {
  const page = await open(t, { sample: "#empty" });
  assert.equal(await page.getByText("No visible issues").count(), 1);
  assert.equal(await action(page, "key:enter").count(), 0);
});

test("UI SDK exposes named controls and can press an issue by its visible name", async t => {
  const page = await open(t);
  const controls = await page.evaluate(() => {
    window.agent = TaskaliskExplorer.createAgent();
    return window.agent.snapshot();
  });
  assert.ok(controls.length > 0, "UI SDK found controls");
  assert.deepEqual(controls.filter(c => !c.label), []);
  const issue = controls.find(c => c.label.includes("o/r#1"));
  assert.ok(issue, "UI SDK exposes the blocked issue");
  const result = await page.evaluate(ref => window.agent.act({ steps: [{ ref, action: "press" }] }), issue.label);
  assert.equal(result.ok, true, JSON.stringify(result));
  assert.match(await selected(page), /o\/r#1/);
});

test("dismissing Help restores the exact shortcut that opened it", async t => {
  const page = await open(t);
  await action(page, "key:?").click();
  await page.getByRole("dialog", { name: "Help" }).waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("dialog").waitFor({ state: "hidden" });
  assert.equal(await focused(page), "hint:?", "focus returns to the Help button");
});

test("a pointer press cannot activate a replacement binding on the same keyed card", async t => {
  const page = await open(t);
  await observe(page);
  const card = node(page, "issue:o/r#1");
  await card.hover();
  await page.mouse.down();
  const otherView = updateFrame(await frame(page), { type: "key", key: "v" }).frame;
  await page.evaluate(next => window.fixture.render(next), otherView);
  await card.hover();
  await page.mouse.up();
  assert.equal(await page.evaluate(() => window.messages.length), 0, "ignore a press that crossed scenes");
  assert.equal((await frame(page)).selected, otherView.selected);
});

test("a held Space cannot select the same issue card after a view change", async t => {
  const page = await open(t);
  await observe(page);
  await node(page, "issue:o/r#1").focus();
  await page.keyboard.down("Space");
  const other = updateFrame(await frame(page), { type: "key", key: "v" }).frame;
  await page.evaluate(next => window.fixture.render(next), other);
  await page.keyboard.up("Space");
  assert.deepEqual(await page.evaluate(() => window.messages), [], "reject Space from the old view");
  assert.equal((await frame(page)).selected, other.selected);
  await page.keyboard.press("Space");
  assert.equal((await frame(page)).selected, "o/r#1");
});

test("a held Space cannot reveal a different subject in a reordered finding", async t => {
  const page = await open(t);
  await observe(page);
  await page.keyboard.press("d");
  assert.equal(await focused(page), "finding:0");
  await page.keyboard.down("Space");
  await page.evaluate(() => {
    const { observation } = window.fixture.frame;
    const findings = [...observation.findings.slice(3), ...observation.findings.slice(0, 3)];
    window.fixture.render({ ...window.fixture.frame, observation: { ...observation, findings } });
  });
  assert.match(await node(page, "finding:0").innerText(), /o\/r#2/);
  await page.keyboard.up("Space");
  assert.deepEqual(await page.evaluate(() => window.messages.map(m => m.actionId)), ["key:d"],
    "ignore a release over a different finding");
  assert.equal((await frame(page)).overlays.at(-1)?.kind, "diagnostics");
  await page.keyboard.press("Space");
  assert.equal((await frame(page)).overlays.length, 0);
  assert.equal((await frame(page)).selected, "o/r#2");
});

for (const query of ["replacement", "abc"]) {
  test("an obsolete input event cannot change the displayed or stored query " + query, async t => {
    const page = await open(t);
    await observe(page);
    await page.keyboard.press("/");
    const field = node(page, "query");
    await field.fill("abc");
    await field.evaluate((old, query) => {
      const overlays = [{ kind: "palette", query }];
      window.fixture.render({ ...window.fixture.frame, overlays, hidden: ["o/r#1"] });
      old.value = "abcd";
      old.dispatchEvent(new InputEvent("input", { bubbles: true, data: "d", inputType: "insertText" }));
    }, query);
    const read = () => field.evaluate(el => ({
      text: el.value, model: window.fixture.frame.overlays.at(-1).query, values: window.messages.slice(1),
    }));
    assert.deepEqual(await read(), { text: query, model: query, values: [{ value: "abc" }] },
      "the rendered query, frame and emitted edits must agree");
    await action(page, "key:backspace").click();
    assert.equal(await field.inputValue(), query.slice(0, -1));
    await field.press("End");
    await page.keyboard.type("!");
    assert.equal((await frame(page)).overlays.at(-1).query, query.slice(0, -1) + "!");
  });
}

for (const key of ["?", "/"]) {
  test(key + " opened from Theme returns to that host control on Escape", async t => {
    const page = await open(t);
    const theme = page.getByRole("button", { name: /Theme/ });
    await theme.focus();
    await page.keyboard.press(key);
    await page.getByRole("dialog").waitFor();
    await page.keyboard.press("Escape");
    await page.getByRole("dialog").waitFor({ state: "hidden" });
    assert.ok(await theme.evaluate(el => document.activeElement === el), "restore Theme focus");
    const view = action(page, "key:v");
    await view.focus();
    await page.keyboard.press(key);
    await page.keyboard.press("Escape");
    assert.ok(await view.evaluate(el => document.activeElement === el), "restore the toolbar trigger");
  });
}

for (const [change, expected] of [
  ["frame copy", "hint:?"],
  ["observation copy", "hint:?"],
  ["title edit", "hint:?"],
  ["new run", "issue:o/r#2"],
  ["new artifact", "issue:o/r#2"],
]) {
  test("Help restores its opener only in the same capture (" + change + ")", async t => {
    const page = await open(t);
    await action(page, "key:?").click();
    await page.getByRole("dialog").waitFor();
    await page.evaluate(change => {
      const current = window.fixture.frame;
      const next = change === "observation copy"
        ? { ...current, observation: structuredClone(current.observation) }
        : structuredClone(current);
      if (change === "title edit") next.observation.nodes[1].title = "Revised title";
      if (change === "new run") next.observation.run += "-another";
      if (change === "new artifact") next.observation.artifactHash = "a".repeat(64);
      window.fixture.render(next);
    }, change);
    await page.keyboard.press("Escape");
    await page.getByRole("dialog").waitFor({ state: "hidden" });
    assert.equal(await focused(page), expected);
  });
}

test("Switch pane is an explicit button without a Tab keycap", async t => {
  const page = await open(t);
  await observe(page);
  const button = action(page, "key:tab");
  assert.equal(await button.innerText(), "Switch pane");
  assert.equal(await button.locator("kbd").count(), 0);
  await button.press("Enter");
  assert.deepEqual(await page.evaluate(() => window.messages.map(m => m.actionId)), ["key:tab"]);
});

test("Help describes native Tab focus traversal", async t => {
  const page = await open(t);
  await page.keyboard.press("?");
  const text = await node(page, "help:tab").innerText();
  assert.match(text, /tab\s+move focus/i);
  assert.doesNotMatch(text, /tab\s+switch pane/i);
});

for (const sample of ["#empty", "#failed", ""]) {
  test("native Tab reaches the toolbar and footer on " + (sample || "the graph"), async t => {
    const page = await open(t, { sample });
    await observe(page);
    const order = await page.getByRole("button").evaluateAll(buttons => buttons.map(button => button.ariaLabel));
    assert.ok(order.length >= 5 && order.includes("Switch pane"));
    const active = () => page.evaluate(() => document.activeElement.ariaLabel);
    const forward = [];
    for (const _ of order) {
      await page.keyboard.press("Tab");
      forward.push(await active());
    }
    assert.deepEqual(forward, order, "Tab follows native button order from page load");
    await page.keyboard.press("Shift+Tab");
    assert.equal(await active(), order.at(-2));
    await page.getByRole("region", { name: "Issues" }).focus();
    await page.keyboard.press("Tab");
    assert.equal(await page.evaluate(() => document.activeElement.tagName), "BUTTON");
    assert.deepEqual(await page.evaluate(() => window.messages), [], "Tab does not switch panes");
    await action(page, "key:tab").click();
    assert.deepEqual(await page.evaluate(() => window.messages.map(m => m.actionId)), ["key:tab"]);
  });
}
