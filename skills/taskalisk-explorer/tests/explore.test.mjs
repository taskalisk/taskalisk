import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { execFileSync, spawnSync } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { createRequire } from 'node:module'
const cli = fileURLToPath(new URL('../scripts/explore.mjs', import.meta.url))
const digest = (data) => createHash('sha256').update(data).digest('hex')
const a = 'sample/demo#1',
  b = 'sample/tools#1',
  c = 'sample/demo#2',
  d = 'sample/demo#3',
  hash = 'a'.repeat(64)
const title = 'Work on </script><b>titles</b> & $&' + '\u2028'
const issue = (id, state, wave, rank = null) => ({
  id,
  state,
  wave,
  rank,
  title,
  status: state,
  url: 'private-url',
  opaque: false,
  untrusted: false,
  milestone: null,
})
const edge = (from, to) => ({ from, to })
const graph = {
  _schema: { id: 'taskalisk.dag', version: '1.0.0' },
  artifact_hash: hash,
  source: { repository: 'sample/demo', roots: [c] },
  nodes: [
    issue(a, 'wip', 0, 1),
    {
      ...issue(b, 'blocked', 0, 2),
      opaque: true,
      untrusted: true,
      title: 'private-title',
      milestone: 'private-milestone',
    },
    issue(c, 'blocked', 1),
    { ...issue(d, 'done', null), title: null, status: null, opaque: null, untrusted: null },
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
function lines() {
  const item = (id, extra) => ({ _schema: { id, version: '1.0.0' }, run: 'run-A', ...extra })
  return [
    item('parley.run.bootstrap', {}),
    item('taskalisk.plan', { ok: true, artifact_hash: hash, batch: [a] }),
    item('taskalisk.frontier_node', { id: a, workstream: 'User interface', size_hours: 4 }),
    item('taskalisk.artifact', {
      kind: 'graph',
      bytes: Buffer.byteLength(JSON.stringify(graph)),
      sha256: digest(JSON.stringify(graph)),
      path: 'ignored-path',
    }),
    item('parley.end', { status: 0 }),
  ]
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
function run({ dag = graph, plan, issues, advice, extra = [], existing = false } = {}) {
  const cwd = mkdtempSync(join(tmpdir(), 'taskalisk-explorer-'))
  const args = [cli, issues ? '--issues' : '--dag', 'dag.json', '--out', 'view.html', ...extra]
  const path = join(cwd, 'view.html')
  if (existing) writeFileSync(path, 'kept')
  writeFileSync(join(cwd, 'dag.json'), JSON.stringify(issues ?? dag))
  if (plan) {
    args.push('--plan', 'plan.jsonl')
    writeFileSync(join(cwd, 'plan.jsonl'), plan.map((r) => JSON.stringify(r)).join('\n'))
  }
  if (advice) {
    args.push('--guide', 'guide.json')
    writeFileSync(join(cwd, 'guide.json'), JSON.stringify(advice))
  }
  const proc = spawnSync(process.execPath, args, { cwd, encoding: 'utf8' })
  const html = existsSync(path) ? readFileSync(path, 'utf8') : null
  rmSync(cwd, { recursive: true })
  return { html, proc }
}
function success(result) {
  assert.equal(result.proc.status, 0, result.proc.stderr)
  const info = JSON.parse(result.proc.stdout)
  assert.equal(info.kind, 'written')
  assert.equal(digest(result.html), info.sha256)
  return JSON.parse(
    result.html.match(/<script id="task-data" type="application\/json">([^<]+)<\/script>/)[1],
  )
}
function refused(result, pattern) {
  assert.equal(result.proc.status, 2, result.proc.stderr)
  assert.equal(result.html, null)
  const err = JSON.parse(result.proc.stderr)
  assert.equal(err.kind, 'error')
  assert.match(err.message, pattern)
}
test('the same inputs produce identical bytes across directories and preserve both compiler paths', () => {
  const one = run(),
    two = run()
  const data = success(one)
  assert.equal(one.html, two.html)
  assert.deepEqual(data.critical_path, [b, c])
  assert.deepEqual(data.weighted_critical_path, [a, c])
  assert.deepEqual(data.frontier, [a, b])
  assert.equal(data.batch, null)
  assert.equal(data.steps.length, 0)
})
test('only the approved script runs and text, references and trust boundaries survive serialization', () => {
  const one = run(),
    data = success(one)
  assert.equal(data.nodes[0].title, title)
  assert.deepEqual(
    data.nodes.map((n) => n.id),
    [a, b, c, d],
  )
  assert.doesNotMatch(one.html, /private-url|private-title|private-milestone|<\/script><b>titles/)
  const scripts = [...one.html.matchAll(/<script>([\s\S]*?)<\/script>/g)]
  assert.equal(scripts.length, 1)
  assert.ok(
    one.html.includes(
      "script-src 'sha256-" + createHash('sha256').update(scripts[0][1]).digest('base64') + "'",
    ),
  )
  assert.ok(one.html.includes("default-src 'none'"))
})
test('opaque blockers distinguish missing front matter from untrusted content without a plan', () => {
  const dag = structuredClone(graph)
  dag.nodes[1].untrusted = false
  const data = success(run({ dag }))
  assert.equal(data.nodes[1].warning?.title, 'Missing Taskalisk front matter')
  assert.equal(data.nodes[1].size, null)
  assert.equal(data.nodes[1].state, 'blocked')
  assert.deepEqual(data.edges, graph.edges)
  assert.equal(data.nodes[0].warning, undefined)
  assert.equal(data.nodes[2].warning, undefined)
  assert.equal(data.nodes[3].warning, undefined)
  const untrusted = success(run())
  assert.equal(untrusted.nodes[1].warning?.title, 'Untrusted issue')
  assert.doesNotMatch(JSON.stringify(untrusted), /private-title|private-url|private-milestone/)
})
test('missing issue sections get one warning without treating absent estimates as malformed', () => {
  const plan = lines()
  const finding = (subject, code) => ({
    _schema: { id: 'taskalisk.finding', version: '1.2.0' },
    run: 'run-A', severity: 'warning', code, subject, message: 'private-finding',
  })
  plan.splice(-1, 0,
    finding(a, 'taskalisk.title-joins'),
    finding(b, 'taskalisk.scope-missing'),
    finding(c, 'taskalisk.scope-missing'),
    finding(c, 'taskalisk.acceptance-missing'),
    finding(c, 'taskalisk.scope-missing'),
    finding(d, 'taskalisk.outcome-empty'),
  )
  const data = success(run({ plan }))
  assert.equal(data.nodes[0].warning, undefined)
  assert.equal(data.nodes[1].warning?.title, 'Untrusted issue')
  assert.deepEqual(data.nodes[2].warning?.sections, ['Scope', 'Acceptance'])
  assert.equal(data.nodes[3].warning, undefined)
  assert.doesNotMatch(JSON.stringify(data), /private-finding/)
  const plain = success(run({ plan: lines() }))
  assert.equal(plain.nodes[2].size, null)
  assert.equal(plain.nodes[2].warning, undefined)
})
test('the plan batch and agent advice stay independent of graph facts', () => {
  const data = success(run({ plan: lines(), advice: guide }))
  assert.deepEqual(data.batch, [a])
  assert.deepEqual(data.steps, guide.steps)
  assert.deepEqual(data.proposal, {
    author: guide.author,
    objective: guide.objective,
    artifact_hash: hash,
  })
  assert.equal(data.estimate.known, 4)
  assert.equal(data.estimate.missing, 2)
  assert.deepEqual(data.edges, graph.edges)
  assert.equal(data.nodes[0].workstream, 'User interface')
  assert.equal(data.nodes[0].size, 4)
})
test('AI badge evidence comes from the matched guide and declared graph alone', async () => {
  const { badgeDetails } = await import('../viewer/advice.mjs')
  const plain = success(run({ plan: lines() }))
  assert.equal(badgeDetails(plain), null)
  assert.equal(badgeDetails(plain, a), null)
  const data = success(run({ plan: lines(), advice: guide }))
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
test('a graph with no remaining tasks is a valid snapshot', () => {
  const data = success(
    run({
      dag: {
        ...graph,
        nodes: [],
        waves: [],
        frontier: [],
        critical_path: [],
        weighted_critical_path: [],
        edges: { declared: [], reduced: [], completed: [], redundant: [] },
      },
    }),
  )
  assert.deepEqual(data.nodes, [])
})
test('failed, incomplete, mismatched and mixed plan streams create no page', () => {
  for (const update of [
    (p) => p.pop(),
    (p) => (p[1].ok = false),
    (p) => (p.at(-1).status = 2),
    (p) => (p[1].artifact_hash = 'b'.repeat(64)),
    (p) => (p[3].sha256 = 'b'.repeat(64)),
    (p) => (p[2].run = 'stale'),
    (p) => (p[1].batch = [b]),
  ]) {
    const plan = lines()
    update(plan)
    refused(run({ plan }), /plan|batch|artifact/i)
  }
})
test('a guide cannot change the plan, recommend opaque or completed work, or reverse prerequisites', () => {
  for (const advice of [
    { ...guide, artifact_hash: 'f'.repeat(64) },
    { ...guide, steps: [...guide.steps].reverse() },
    ...[b, d, 'sample/demo#999', a].map((id) => ({
      ...guide,
      steps: [guide.steps[0], { id, why: 'Try this.' }],
    })),
  ]) {
    refused(run({ advice }), /guide/i)
  }
})
test('refuse bad references, dangling edges and unsupported schemas', () => {
  for (const change of [
    (g) => (g.nodes[0].id = '////bad#1'),
    (g) => (g.nodes[1].id = a),
    (g) => (g.edges.declared[0].to = 'sample/demo#4'),
    (g) => (g._schema.version = '2.0.0'),
    (g) => (g.critical_path = [c, a]),
    (g) => (g.nodes[0].state = 'finished'),
    (g) => (g.nodes[0].untrusted = 'false'),
  ]) {
    const dag = structuredClone(graph)
    change(dag)
    refused(run({ dag }), /graph|path|node|edge|schema/i)
  }
})
test('an existing file stays intact', () => {
  const result = run({ existing: true })
  assert.equal(result.proc.status, 2)
  assert.equal(result.html, 'kept')
  assert.match(JSON.parse(result.proc.stderr).message, /exist/i)
})
function backlogInput() {
  const record = (id, fields) => ({ _schema: { id, version: '1.0.0' }, run: 'one', ...fields })
  const finding = (subject, code, fields) => record('taskalisk.finding', { subject, code, ...fields })
  return {
    issues: {
      repository: 'sample/demo', totalCount: 5,
      issues: [1, 2, 3, 4, 5].map((number) => ({
        number, state: 'OPEN', title: number === 4 ? 'private-title' : title,
        body: 'private-body', milestone: { title: number === 4 ? 'private-milestone' : 'M1' },
      })),
    },
    plan: [
      record('parley.run.bootstrap', {}),
      record('taskalisk.plan', { ok: false, source: { repository: 'sample/demo', roots: [] },
        error_codes: ['frontmatter.invalid', 'graph.unresolved_prerequisites'] }),
      finding(a, 'frontmatter.violation', {
        message: '.id is not the address of the issue that holds the document',
      }),
      finding(a, 'prerequisite.unknown', { detail: { unknown_prerequisite: b } }),
      finding(c, 'issue.unmodeled'),
      finding(d, 'issue.opaque', { detail: { referenced_by: [a] } }),
      finding('sample/demo#4', 'issue.untrusted', { message: 'private-reason' }),
      finding('sample/demo#4', 'frontmatter.violation', { message: 'private-diagnostic' }),
      finding(b, 'frontmatter.violation', { message: 'private-external' }),
      record('taskalisk.frontier_node', { id: a }),
      record('taskalisk.node', { id: 'sample/demo#5' }),
      record('parley.end', { status: 2, t: 1700000000000 }),
    ],
  }
}

test('failed full plan preserves the complete issue inventory without producing a schedule', () => {
  const first = run(backlogInput())
  assert.equal(first.proc.status, 0, first.proc.stderr)
  const receipt = JSON.parse(first.proc.stdout)
  assert.equal(receipt.kind, 'backlog')
  assert.equal(receipt.issues, 5)
  assert.equal(receipt.sha256, digest(first.html))
  assert.equal(first.html, run(backlogInput()).html)
  assert.doesNotMatch(first.html, /private-(title|milestone|body|reason|diagnostic|external)|<\/script><b>titles/)
  const data = JSON.parse(first.html.match(/<script id="task-data" type="application\/json">([^<]+)<\/script>/)[1])
  assert.equal(data.view, 'backlog')
  for (const k of ['nodes', 'edges', 'frontier', 'batch', 'critical_path', 'impact', 'proposal'])
    assert.ok(!(k in data), k + ' must be absent')
  const byId = new Map(data.issues.map((issue) => [issue.id, issue]))
  assert.equal(byId.size, 5)
  assert.equal(byId.get(a).title, title)
  assert.equal(byId.get(a).milestone, 'M1')
  assert.equal(byId.get(a).state, 'invalid')
  assert.deepEqual(byId.get(a).findings.map((f) => f.kind), ['identity', 'unknown'])
  assert.deepEqual(byId.get(a).findings[1].refs, [b])
  assert.equal(byId.get(c).state, 'unmodeled')
  assert.equal(byId.get(d).state, 'opaque')
  assert.deepEqual(byId.get(d).findings[0].refs, [a])
  assert.equal(byId.get('sample/demo#4').state, 'untrusted')
  assert.equal(byId.get('sample/demo#5').state, 'other')
  assert.equal(data.externalCount, 1)
})

test('backlog maps graph.cyclic_node findings to invalid cycle issues', () => {
  const input = backlogInput()
  input.plan[1].error_codes = ['graph.cycle']
  input.plan.splice(-1, 0, {
    _schema: { id: 'taskalisk.finding', version: '1.0.0' },
    run: 'one',
    subject: 'sample/demo#5',
    code: 'graph.cyclic_node',
    message: 'cycle detected',
  })
  const res = run(input)
  assert.equal(res.proc.status, 0, res.proc.stderr)
  const data = JSON.parse(res.html.match(/<script id="task-data" type="application\/json">([^<]+)<\/script>/)[1])
  const cyclic = data.issues.find((i) => i.id === 'sample/demo#5')
  assert.equal(cyclic.state, 'invalid')
  assert.deepEqual(cyclic.findings, [{ kind: 'cycle', refs: [] }])
})

test('backlog refuses a capture issue the failed plan never observed', () => {
  const input = backlogInput()
  input.issues.issues.push({
    number: 6, state: 'OPEN', title: 'late-untrusted-title',
    updatedAt: '2020-01-01T00:00:00Z',
  })
  input.issues.totalCount = 6
  const result = run(input)
  refused(result, /plan|capture|issue/i)
  assert.equal(result.html, null)
})

test('a failed plan for a checkout directory writes a backlog without a path prefix', () => {
  const cwd = mkdtempSync(join(tmpdir(), 'taskalisk-explorer-checkout-'))
  const bin = join(cwd, 'bin')
  mkdirSync(join(cwd, 'checkout'))
  mkdirSync(bin)
  const plan = backlogInput().plan.map((row) => JSON.stringify(row)).join('\n')
  writeFileSync(join(bin, 'taskalisk'), '#!/usr/bin/env node\nprocess.stdout.write(' +
    JSON.stringify(plan + '\n') + ')\nprocess.exit(2)\n')
  writeFileSync(join(bin, 'gh'), '#!/usr/bin/env node\n' +
    'const issues = ' + JSON.stringify(backlogInput().issues) + '\n' +
    'process.stdout.write(JSON.stringify([{ data: { repository: { nameWithOwner: issues.repository, issues: {\n' +
    '  totalCount: issues.totalCount, pageInfo: { hasNextPage: false }, nodes: issues.issues } } } }]))\n')
  chmodSync(join(bin, 'taskalisk'), 0o755)
  chmodSync(join(bin, 'gh'), 0o755)
  const proc = spawnSync(process.execPath, [cli, '--repo', 'checkout', '--out', 'view.html'], {
    cwd, encoding: 'utf8', env: { ...process.env, PATH: bin + ':' + process.env.PATH },
  })
  const htmlPath = join(cwd, 'view.html')
  const html = existsSync(htmlPath) ? readFileSync(htmlPath, 'utf8') : null
  rmSync(cwd, { recursive: true })
  assert.equal(proc.status, 0, proc.stderr)
  assert.equal(JSON.parse(proc.stdout).kind, 'backlog')
  assert.ok(html)
})

test('backlog rejects incomplete, mixed, scoped or unrelated inputs and scheduling options', () => {
  for (const change of [
    ({ plan }) => plan.pop(),
    ({ plan }) => (plan[2].run = 'two'),
    ({ plan }) => (plan[1].source.roots = [a]),
    ({ plan }) => (plan[1].ok = true),
    ({ plan }) => (plan[1].error_codes = ['gh.query_failed']),
    ({ issues }) => (issues.repository = 'sample/elsewhere'),
    ({ issues }) => issues.issues.pop(),
    ({ issues }) => (issues.issues[1].number = 1),
    ({ issues }) => (issues.issues[0].state = 'CLOSED'),
    ({ issues }) => (issues.issues[0].updatedAt = '2025-01-01T00:00:00Z'),
    (input) => (input.extra = ['--what-if']),
    (input) => (input.advice = guide),
  ]) {
    const input = backlogInput()
    change(input)
    refused(run(input), /issue|backlog|plan|capture/i)
  }
})

test('GitHub pagination must finish with a consistent repository and issue count', async () => {
  const { inventory } = await import('../scripts/backlog.mjs')
  const { issues } = backlogInput()
  const pages = [issues.issues.slice(0, 3), issues.issues.slice(3)].map((nodes, i) => ({
    data: { repository: { nameWithOwner: issues.repository, issues: {
      nodes, totalCount: 5, pageInfo: { hasNextPage: i === 0 },
    } } },
  }))
  assert.deepEqual(inventory(issues.repository, pages), issues)
  assert.throws(() => inventory(issues.repository, pages.slice(0, 1)), /inventory/i)
  assert.throws(() => inventory('other/project', pages), /inventory/i)
  pages[1].data.repository.issues.totalCount = 6
  assert.throws(() => inventory(issues.repository, pages), /inventory/i)
})

test('success, failure, help and schema messages validate against the published schema', () => {
  const Ajv = createRequire(import.meta.url)('ajv/dist/2020')
  const schema = JSON.parse(readFileSync(new URL('../schemas/explorer.json', import.meta.url)))
  const validate = new Ajv().compile(schema)
  const checks = [
    run(backlogInput()).proc.stdout,
    run().proc.stdout,
    run({ dag: {} }).proc.stderr,
    ...['--help', '--schema'].map((arg) =>
      execFileSync(process.execPath, [cli, arg], { encoding: 'utf8' }),
    ),
  ]
  for (const stream of checks)
    for (const line of stream.trim().split('\n')) {
      const msg = JSON.parse(line)
      assert.ok(validate(msg), JSON.stringify(validate.errors))
      if (msg.kind === 'schema') assert.deepEqual(msg.schema, schema)
    }
})

test('dependency shafts meet the base midpoint with a stable tip clearance',
  { skip: !process.env.TEST_CHROME }, async () => {
    const { chromium } = createRequire(import.meta.url)('playwright')
    const dir = mkdtempSync(join(tmpdir(), 'explorer-arrows-'))
    const browser = await chromium.launch({ channel: 'chrome', headless: true })
    try {
      const path = join(dir, 'view.html')
      writeFileSync(path, run().html)
      const page = await browser.newPage({ offline: true })
      await page.goto(pathToFileURL(path).href)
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
      rmSync(dir, { recursive: true })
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
    const result = run({ dag })
    success(result)
    const { chromium } = createRequire(import.meta.url)('playwright')
    const browser = await chromium.launch({ channel: 'chrome', headless: true })
    try {
      const page = await browser.newPage({ offline: true })
      await page.setContent(result.html)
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

test('advice must say who proposed it and why', () => {
  for (const field of ['author', 'objective'])
    refused(run({ advice: { ...guide, [field]: '' } }), /guide/i)
})
test(
  'compiler neighborhood facts stay separate from observed state',
  { skip: !process.env.TEST_TASKALISK },
  () => {
    const example = structuredClone(graph)
    example.nodes[2].status = 'open'
    const result = success(run({ dag: example, extra: ['--what-if'] }))
    const view = result.impact[a]
    assert.equal(view.coverage, 'unknown')
    assert.equal(view.items[0].id, c)
    assert.equal(view.items[0].after_completion, 'blocked')
    assert.deepEqual(view.items[0].remaining_blockers.items, [b])
    assert.equal(result.nodes[2].state, 'blocked')
    assert.deepEqual(result.frontier, graph.frontier)
    const single = structuredClone(example)
    single.critical_path = [a, c]
    for (const kind of ['declared', 'reduced'])
      single.edges[kind] = single.edges[kind].filter((e) => e.from !== b)
    const next = success(run({ dag: single, extra: ['--what-if'] }))
    assert.equal(next.impact[a].items[0].after_completion, 'unblocked')
    single.nodes[2].state = single.nodes[2].status = 'parked'
    const held = success(run({ dag: single, extra: ['--what-if'] }))
    assert.equal(held.impact[a].items[0].after_completion, 'held')
    assert.deepEqual(held.impact[a].items[0].hold_reasons, ['parked'])
  },
)
