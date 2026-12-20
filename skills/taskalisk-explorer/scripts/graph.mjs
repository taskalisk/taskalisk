// Read compiled facts. Only presentation, grouping and traversal belong to the viewer.
export function check(ok, message) {
  if (!ok) throw new Error(message)
}
const slug = /^[A-Za-z0-9-]+\/(?!\.{1,2}$)[\w.-]+$/
export function reference(id) {
  if (typeof id !== 'string') return false
  const [repo, num, ...rest] = id.split('#')
  return !rest.length && slug.test(repo) && /^[1-9][0-9]*$/.test(num)
}
const text = (x) => (typeof x === 'string' && x.trim() ? x.trim() : null)
const natural = (n) => Number.isSafeInteger(n) && n >= 0
const names = ['open', 'blocked', 'wip', 'active', 'parked', 'review', 'done']
const sectionFindings = new Map([
  ['taskalisk.outcome-missing', 'Outcome'],
  ['taskalisk.outcome-empty', 'Outcome'],
  ['taskalisk.scope-missing', 'Scope'],
  ['taskalisk.acceptance-missing', 'Acceptance'],
])
function list(items, why) {
  check(Array.isArray(items), why)
  return items
}
function unique(ids, why) {
  check(new Set(list(ids, why)).size === ids.length, why)
  return ids
}

export function readPlan(stdout) {
  const lines = stdout
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line))
  const bySchema = (name) => lines.filter((x) => x?._schema?.id === name)
  const [start] = lines,
    end = lines.at(-1)
  const plans = bySchema('taskalisk.plan'),
    files = bySchema('taskalisk.artifact').filter((x) => x.kind === 'graph')
  check(
    start?._schema?.id === 'parley.run.bootstrap' &&
      text(start.run) &&
      lines.every((l) => l.run === start.run) &&
      bySchema('parley.run.bootstrap').length === 1 &&
      bySchema('parley.end').length === 1 &&
      end?._schema?.id === 'parley.end' &&
      end.status === 0 &&
      plans.length === 1 &&
      plans[0].ok === true &&
      files.length === 1,
    'Expected one complete successful plan with a graph artifact. Inspect the Taskalisk diagnostics.',
  )
  const details = new Map(
    [...bySchema('taskalisk.frontier_node'), ...bySchema('taskalisk.node')].map((n) => [n.id, n]),
  )
  // Only retain known structure findings, never raw finding text or issue bodies.
  const sections = new Map()
  for (const { subject, code, severity } of bySchema('taskalisk.finding')) {
    const section = sectionFindings.get(code)
    if (!section || severity !== 'warning' || !reference(subject)) continue
    if (!sections.has(subject)) sections.set(subject, new Set())
    sections.get(subject).add(section)
  }
  return { plan: plans[0], file: files[0], details, sections }
}

function issueWarning(n, sections) {
  if (n.state === 'done') return
  // Taskalisk also marks untrusted references opaque. Their document is unknown.
  if (n.untrusted) return { title: 'Untrusted issue' }
  if (n.opaque) return { title: 'Missing Taskalisk front matter' }
  if (sections?.size) {
    return { title: 'Incomplete issue description', sections: [...sections] }
  }
}

function node(n, observed) {
  const id = n?.id
  check(reference(id) && names.includes(n.state), 'Invalid node identity or state in graph.')
  const done = n.state === 'done'
  check(done ? n.wave === null : natural(n.wave), 'Invalid node wave.')
  check(n.rank === null || (natural(n.rank) && n.rank > 0), 'Invalid node rank.')
  check(
    [n.opaque, n.untrusted].every((flag) => typeof flag === 'boolean' || (flag === null && done)),
    'Invalid node trust flags.',
  )
  const limited = done || n.untrusted || n.opaque
  const issue = limited ? null : observed?.details.get(id)
  return {
    id,
    state: n.state,
    rank: n.rank,
    wave: n.wave,
    opaque: !!n.opaque,
    untrusted: !!n.untrusted,
    warning: issueWarning(n, observed?.sections?.get(id)),
    title: n.untrusted
      ? 'Untrusted issue'
      : done
        ? 'Completed prerequisite'
        : text(n.title)
          ? n.title
          : 'Untitled issue',
    milestone: limited ? null : text(n.milestone),
    workstream: text(issue?.workstream),
    size: natural(issue?.size_hours) ? issue.size_hours : null,
  }
}

function readEdges(raw, index) {
  const edges = {},
    declared = new Set(),
    parents = new Map()
  const edgeKey = (e) => e.from + ' ' + e.to
  for (const kind of ['declared', 'reduced', 'completed', 'redundant']) {
    edges[kind] = list(raw?.[kind], 'Missing edge list.').map((e) => {
      const a = index.get(e?.from),
        b = index.get(e?.to)
      check(
        a && b && b.wave !== null && (a.wave ?? -1) < b.wave,
        'Edge has an unknown node or contradicts graph order.',
      )
      if (kind === 'declared') {
        declared.add(edgeKey(e))
        if (!parents.has(b.id)) parents.set(b.id, [])
        parents.get(b.id).push(a.id)
      } else {
        check(
          declared.has(edgeKey(e)) && (kind === 'completed') === (a.state === 'done'),
          'Edge absent from declared edges or wrong kind.',
        )
      }
      const pair = { from: a.id, to: b.id }
      if (kind === 'redundant') {
        check(index.has(e.implied_via), 'Invalid redundant edge.')
        pair.implied_via = e.implied_via
      }
      return pair
    })
    unique(edges[kind].map(edgeKey), 'Duplicate edge in graph.')
  }
  const visible = [...edges.reduced, ...edges.completed, ...edges.redundant].map(edgeKey)
  check(
    unique(visible, 'Duplicate edge classification.').length === declared.size,
    'Unclassified declared edge.',
  )
  return { edges, declared, parents }
}

function readAdvice(guide, hash, index, parents) {
  if (guide === undefined) return []
  check(text(guide?.author) && text(guide?.objective), 'The guide needs an author and objective.')
  check(guide?.artifact_hash === hash, 'Guide belongs to a different graph. Review the new plan first.')
  const steps = list(guide.steps, 'Expected a guide steps array.')
  check(steps.length, 'The guide needs one or more steps.')
  const selected = new Set(
    unique(
      steps.map((s) => s?.id),
      'Duplicate guide step.',
    ),
  )
  const earlier = new Set()
  return steps.map((s) => {
    const n = index.get(s?.id)
    check(
      n && !n.untrusted && !n.opaque && n.state !== 'done' && text(s.why),
      'Invalid guide step. Use open modeled tasks and give each a reason.',
    )
    const queue = [...(parents.get(n.id) ?? [])],
      seen = new Set()
    while (queue.length) {
      const parent = queue.pop()
      if (seen.has(parent)) continue
      seen.add(parent)
      check(
        !selected.has(parent) || earlier.has(parent),
        'Guide puts a dependent before its prerequisite.',
      )
      for (const id of parents.get(parent) ?? []) queue.push(id)
    }
    earlier.add(n.id)
    return { id: n.id, why: s.why.trim() }
  })
}

export function snapshot(g, observed, guide) {
  check(
    g?._schema?.id === 'taskalisk.dag' && g._schema.version === '1.0.0',
    'Expected graph schema taskalisk.dag 1.0.0.',
  )
  check(
    typeof g.artifact_hash === 'string' &&
      /^[a-f0-9]{64}$/.test(g.artifact_hash) &&
      typeof g.source?.repository === 'string' &&
      slug.test(g.source.repository),
    'Invalid graph hash or repository.',
  )
  check(list(g.source.roots, 'Missing graph roots.').every(reference), 'Invalid graph roots.')
  if (observed) check(g.artifact_hash === observed.plan.artifact_hash, 'Plan and graph hashes differ.')
  const nodes = list(g.nodes, 'Missing graph nodes.').map((n) => node(n, observed))
  const index = new Map(nodes.map((n) => [n.id, n]))
  check(index.size === nodes.length, 'Duplicate node reference.')
  const { edges, declared, parents } = readEdges(g.edges, index)
  function path(ids) {
    check(
      unique(ids, 'Invalid critical path.').every(
        (id, i) =>
          index.has(id) && index.get(id).state !== 'done' && (!i || declared.has(ids[i - 1] + ' ' + id)),
      ),
      'Critical path does not follow graph edges.',
    )
    return ids
  }
  const frontier = unique(g.frontier, 'Invalid graph frontier.')
  check(
    frontier.every((id, i) => index.get(id)?.wave === 0 && index.get(id).rank === i + 1) &&
      nodes.filter((n) => n.wave === 0).length === frontier.length,
    'Inconsistent graph frontier.',
  )
  const batch = observed ? unique(observed.plan.batch, 'Invalid plan batch.') : null
  if (batch)
    check(
      batch.every((id) => frontier.includes(id) && !index.get(id).opaque && !index.get(id).untrusted),
      'Invalid plan batch member.',
    )
  const steps = readAdvice(guide, g.artifact_hash, index, parents)
  const proposal = steps.length
    ? { author: guide.author.trim(), objective: guide.objective.trim(), artifact_hash: g.artifact_hash }
    : null
  const remaining = nodes.filter((n) => n.state !== 'done')
  const weighted = observed?.plan.metrics?.weighted_critical_path_hours
  const estimate = {
    known: remaining.reduce((sum, n) => sum + (n.size ?? 0), 0),
    missing: remaining.filter((n) => n.size === null).length,
    weighted: natural(weighted) ? weighted : null,
    withPlan: !!observed,
  }
  return {
    artifact_hash: g.artifact_hash,
    repository: g.source.repository,
    roots: g.source.roots,
    nodes,
    edges,
    critical_path: path(g.critical_path),
    weighted_critical_path:
      g.weighted_critical_path === undefined ? null : path(g.weighted_critical_path),
    frontier,
    batch,
    steps,
    proposal,
    estimate,
    impact: {},
  }
}
