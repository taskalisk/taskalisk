// Maintainer checks for the bundled viewer, independent of the runtime CLI.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { badgeDetails } from '../viewer/advice.mjs'

const a = 'sample/demo#1',
  b = 'sample/tools#1',
  c = 'sample/demo#2',
  d = 'sample/demo#3',
  hash = 'a'.repeat(64)
const issue = (id, state, wave, rank = null) => ({
  id, state, wave, rank, title: id, opaque: false, untrusted: false,
})
const edge = (from, to) => ({ from, to })
const graph = {
  repository: 'sample/demo',
  roots: [c],
  steps: [],
  batch: null,
  impact: {},
  estimate: { known: 0, missing: 3, weighted: null, withPlan: false },
  artifact_hash: hash,
  nodes: [
    issue(a, 'wip', 0, 1),
    {
      ...issue(b, 'blocked', 0, 2),
      opaque: true,
      untrusted: true,
      title: 'private-title',
      url: 'private-url',
      milestone: 'private-milestone',
    },
    issue(c, 'blocked', 1),
    issue(d, 'done', null),
  ],
  edges: {
    reduced: [edge(a, c), edge(b, c)],
    completed: [edge(d, a)],
    redundant: [],
    declared: [edge(a, c), edge(b, c), edge(d, a)],
  },
  waves: [
    { wave: 0, label: 'Wave 0', ids: [a, b] },
    { wave: 1, label: 'Wave 1', ids: [c] },
  ],
  frontier: [a, b],
  critical_path: [b, c],
  weighted_critical_path: [a, c],
}
const guide = {
  artifact_hash: hash,
  author: 'Example agent',
  objective: 'Verify the adapter first.',
  steps: [
    { id: a, why: 'Start with the adapter.' },
    { id: c, why: 'Confirm the full flow once prerequisites close.' },
  ],
}

const template = readFileSync(new URL('../assets/viewer.html', import.meta.url), 'utf8')
const render = (snapshot) => template.replace('__TASKALISK_GRAPH_JSON__', () => JSON.stringify(snapshot))

test('the bundled viewer permits only its own script', () => {
  const scripts = [...template.matchAll(/<script>([\s\S]*?)<\/script>/g)]
  assert.equal(scripts.length, 1)
  const digest = createHash('sha256').update(scripts[0][1]).digest('base64')
  assert.ok(template.includes("script-src 'sha256-" + digest + "'"))
  assert.ok(template.includes("default-src 'none'"))
})

test('AI badge evidence comes from the matched guide and declared graph alone', () => {
  const plain = graph
  assert.equal(badgeDetails(plain), null)
  assert.equal(badgeDetails(plain, a), null)
  const data = { ...graph, batch: [a], proposal: guide, steps: guide.steps }
  const overview = badgeDetails(data)
  assert.match(overview.provenance, /Example agent/)
  assert.ok(overview.provenance.includes(hash.slice(0, 10)))
  assert.equal(overview.explanation, guide.objective)
  assert.deepEqual(overview.evidence.map((item) => item.id), [a, c])
  assert.match(overview.nextAction, /check/i)
  assert.equal(badgeDetails(data, b), null)
  const step = badgeDetails(data, c)
  assert.equal(step.explanation, guide.steps[1].why)
  assert.match(step.subject, /#2/)
  assert.deepEqual(step.evidence.map((item) => item.id), [c, a, b])
  assert.equal(step.evidence[1].href, 'https://github.com/sample/demo/issues/1')
  assert.match(step.evidence[1].label, /prerequisite/i)
  assert.equal(step.evidence[2].href, undefined)
  assert.doesNotMatch(JSON.stringify(step), /private-title|private-url/)
  assert.match(badgeDetails(data, a).evidence.find((item) => item.id === c).label, /dependent/i)
})

test('dependency shafts meet the base midpoint with a stable tip clearance',
  { skip: !process.env.TEST_CHROME }, async () => {
    const { chromium } = createRequire(import.meta.url)('playwright')
    const browser = await chromium.launch({ channel: 'chrome', headless: true })
    try {
      const page = await browser.newPage({ offline: true })
      await page.setContent(render(graph))
      const links = page.locator('.links g path[marker-end]')
      await links.first().waitFor({ state: 'attached' })
      const measure = () => links.evaluateAll((paths) => paths.map((p) => {
        const marker = document.querySelector(p.getAttribute('marker-end').slice(4, -1))
        const box = marker.querySelector('path').getBBox()
        const end = p.getPointAtLength(p.getTotalLength())
        const target = document.querySelector('[data-issue="' + p.__data__.b + '"]')
        const scale = marker.markerWidth.baseVal.value / marker.viewBox.baseVal.width *
          (marker.getAttribute('markerUnits') === 'userSpaceOnUse' ? 1 : +p.getAttribute('stroke-width'))
        return {
          offset: [marker.refX.baseVal.value - box.x, marker.refY.baseVal.value - box.y - box.height / 2],
          gap: target.offsetLeft - end.x - box.width * scale,
          y: end.y - target.offsetTop - target.offsetHeight / 2,
          hot: p.__data__.hot,
        }
      }))
      const before = await measure()
      assert.deepEqual(before.map((r) => r.hot), [false, true])
      await page.locator('[data-issue="' + c + '"]').click()
      const after = await measure()
      assert.ok(after.every((r) => r.hot))
      for (const arrow of [...before, ...after]) {
        assert.deepEqual(arrow.offset, [0, 0])
        assert.ok(Math.abs(arrow.gap - 5) < 0.01)
        assert.ok(Math.abs(arrow.y) < 0.01)
      }
    } finally {
      await browser.close()
    }
  })

test('a dependency skipping a column curves toward its target and clears the intervening card',
  { skip: !process.env.TEST_CHROME }, async () => {
    const via = 'sample/demo#4'
    const dag = structuredClone(graph)
    dag.nodes[2].wave = 2
    dag.nodes.push(issue(via, 'blocked', 1))
    dag.waves.splice(1, 1, { wave: 1, label: 'Wave 1', ids: [via] }, { wave: 2, label: 'Wave 2', ids: [c] })
    dag.edges.reduced = [edge(a, via), edge(via, c), edge(b, c)]
    dag.edges.declared = [...dag.edges.reduced, ...dag.edges.completed]
    dag.critical_path = dag.weighted_critical_path = [a, via, c]
    const { chromium } = createRequire(import.meta.url)('playwright')
    const browser = await chromium.launch({ channel: 'chrome', headless: true })
    try {
      const page = await browser.newPage({ offline: true })
      await page.setContent(render(dag))
      const edges = page.locator('.links g path[marker-end]')
      await edges.first().waitFor({ state: 'attached' })
      const trace = await edges.evaluateAll((paths, { b, via }) => {
        const path = paths.find((p) => p.__data__.a === b)
        const middle = document.querySelector('[data-issue="' + via + '"]')
        const length = path.getTotalLength()
        const points = Array.from({ length: Math.ceil(length) + 1 }, (_, i) => path.getPointAtLength(i))
        const crossing = points.filter((p) =>
          p.x >= middle.offsetLeft && p.x <= middle.offsetLeft + middle.offsetWidth)
        return {
          clearance: Math.min(...crossing.map((p) => p.y)) - middle.offsetTop - middle.offsetHeight,
          downward: points.some((p, i) => i && p.y > points[i - 1].y + 0.01),
          backward: points.some((p, i) => i && p.x < points[i - 1].x - 0.01),
          corners: path.getAttribute('d').match(/[QLV]/gi),
        }
      }, { b, via })
      assert.ok(trace.clearance >= 5)
      assert.equal(trace.downward, false, 'an upward edge must not detour below the source')
      assert.equal(trace.backward, false)
      assert.equal(trace.corners, null)
    } finally {
      await browser.close()
    }
  })
