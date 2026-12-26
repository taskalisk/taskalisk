import { group, path, select } from 'd3'
import { categories, inventoryLayout } from './findings'
export const data = JSON.parse(document.getElementById('task-data').textContent)
export const backlog = data.view === 'backlog'
export const {
  nodes = data.issues,
  repository,
  frontier,
  batch,
  steps = [],
  roots = [],
  artifact_hash,
  critical_path,
  weighted_critical_path,
} = data
const lookup = new Map(nodes.map((n) => [n.id, n]))
export const get = (id) => lookup.get(id)
export const key = (n) => (n.repo === repository ? '#' + n.id.split('#')[1] : n.id)
export const status = backlog ? categories : {
  wip: ['Draft', 'Work started on a draft pull request.'],
  active: ['Active', 'Taskalisk reports work in progress.'],
  review: ['In review', 'Taskalisk reports a pull request in review.'],
  blocked: ['Blocked', 'Check open prerequisites and the recorded status.'],
  open: ['Open', 'Unclaimed on the compiled frontier.'],
  parked: ['Parked', 'Work is paused. Dependencies may remain.'],
  done: ['Done', 'Completed prerequisite recorded by the compiler.'],
}
export const notes = new Map(steps.map(({ id, why }, i) => [id, { why, step: i + 1 }]))
export const choices = [
  ...(steps.length ? [['agent', 'Agent advice']] : []),
  ...(batch ? [['batch', 'Plan batch']] : []),
  ['rank', 'Ranked frontier'],
]
export const proposal = data.proposal
export const reason = steps.length
  ? 'Read the numbered steps in order. Inspect a task for the agent’s reasoning.'
  : batch
    ? 'Taskalisk selected this batch from the captured plan. Recheck before dispatch.'
    : 'In compiler rank order. The frontier may include opaque blockers. Dispatch eligibility requires a full plan.'
for (const n of nodes) {
  n.repo = n.id.split('#')[0]
  n.closed = n.state === 'done'
  n.parents = []
  n.children = []
}
for (const { from, to } of backlog ? [] : data.edges.declared) {
  get(to).parents.push(from)
  get(from).children.push(to)
}
for (const n of nodes) n.wait = n.parents.filter((id) => !get(id).closed)
const drawing = backlog ? [] : [...data.edges.reduced, ...data.edges.completed]
export const W = 198,
  H = 96,
  DX = 244,
  DY = 116,
  WIDTH = 1230

// Keep each connected component together, even when a group filter hides the bridge.
const networks = new Map()
function components() {
  const seen = new Set(),
    sets = []
  for (const n of nodes) {
    if (seen.has(n.id) || n.closed) continue
    const queue = [n.id],
      ids = []
    while (queue.length) {
      const id = queue.pop()
      if (seen.has(id) || get(id).closed) continue
      seen.add(id)
      ids.push(id)
      const m = get(id)
      for (const neighbor of [...m.wait, ...m.children]) queue.push(neighbor)
    }
    sets.push(ids)
  }
  sets.sort((a, b) => b.length - a.length)
  for (const ids of sets) {
    const last = ids.map(get).reduce((a, b) => (a.wave >= b.wave ? a : b))
    const name = ids.length === 1 ? 'Independent tasks' : key(last) + ' · ' + last.title
    for (const id of ids) networks.set(id, name)
  }
  for (const n of nodes)
    if (n.closed) networks.set(n.id, networks.get(n.children[0]) ?? 'Completed prerequisites')
}
if (!backlog) components()
const groupBy = {
  network: (n) => networks.get(n.id),
  repository: (n) => n.repo,
  milestone: (n) => (n.milestone ? n.repo + ' · ' + n.milestone : 'No milestone'),
  work: (n) => (n.workstream ? 'Workstream · ' + n.workstream : 'No workstream'),
  status: (n) => status[n.state][0],
  depth: (n) => (n.closed ? 'Completed prerequisites' : 'Wave ' + n.wave),
}
function related(id) {
  const seen = new Set([id])
  for (const key of ['parents', 'children']) {
    const queue = [...get(id)[key]]
    while (queue.length) {
      const x = queue.pop()
      if (seen.has(x)) continue
      seen.add(x)
      for (const next of get(x)[key]) queue.push(next)
    }
  }
  return nodes.filter((n) => seen.has(n.id))
}
function pathSummary(ids, scope) {
  const estimates = ids.map((id) => get(id).size)
  const missing = estimates.filter((n) => n === null).length
  const hours = estimates.reduce((a, b) => a + (b ?? 0), 0)
  const known = hours
    ? hours + 'h estimated for ' + (ids.length - missing) + ' of ' + ids.length + ' tasks'
    : 'No estimates supplied'
  const basis =
    scope === 'weighted' && data.estimate.weighted != null
      ? ' · ' + data.estimate.weighted + 'h weighted by Taskalisk'
      : ''
  return known + (missing ? ' · ' + missing + ' missing' : ' · Complete coverage') + basis
}
function groupsFor({ mode, scope, grouping, filter, done, focus }) {
  if (mode === 'critical') {
    const ids = scope === 'weighted' ? weighted_critical_path : critical_path
    return [
      {
        name: scope === 'weighted' ? 'Estimated critical path' : 'Critical path',
        list: ids.map(get),
        desc: pathSummary(ids, scope),
      },
    ]
  }
  if (mode === 'recommend') {
    const pick = scope || choices[0][0]
    const ids = pick === 'agent' ? steps.map((s) => s.id) : pick === 'batch' ? batch : frontier
    const desc =
      pick === 'agent'
        ? proposal.author + ' · ' + proposal.objective
        : pick === 'batch'
          ? 'Selected by Taskalisk at compile time. Recheck before dispatch.'
          : 'Planning rank only. The frontier can include opaque or held issues.'
    return [{ name: choices.find(([k]) => pick === k)[1], list: ids.map(get), desc }]
  }
  if (mode === 'focus')
    return [
      {
        name: 'Dependencies of ' + key(get(focus)),
        list: related(focus),
        desc: 'All captured prerequisites and dependents, including completed work.',
      },
    ]
  const visible = nodes.filter((n) => (done || !n.closed) && (!filter || n.state === filter))
  const groups = [...group(visible, groupBy[grouping])]
  if (grouping === 'network')
    groups.sort(([a, aa], [b, bb]) =>
      a === 'Independent tasks' ? 1 : b === 'Independent tasks' ? -1 : bb.length - aa.length,
    )
  return groups.filter(([name]) => !scope || name === scope).map(([name, list]) => ({ name, list }))
}
function pack(list, edges, mode) {
  if (mode === 'critical') return list.map((n, i) => ({ n, x: i, y: 0 }))
  const linked = new Set(edges.flat())
  const columns = [
    ...group(
      list.filter((n) => linked.has(n.id)),
      (n) => n.wave ?? -1,
    ),
  ].sort(([a], [b]) => a - b)
  const height = Math.max(0, ...columns.map(([, col]) => col.length))
  const points = []
  columns.forEach(([, col], x) => col.forEach((n, y) => points.push({ n, x, y })))
  const free = Math.max(0, 5 - columns.length)
  list
    .filter((n) => !linked.has(n.id))
    .forEach((n, i) => {
      if (i < free * height) points.push({ n, x: columns.length + (i % free), y: Math.floor(i / free) })
      else {
        const j = i - free * height
        points.push({ n, x: j % 5, y: height + Math.floor(j / 5) })
      }
    })
  return points
}
export function lanesFor(config, size) {
  if (backlog) return inventoryLayout(nodes, config, size)
  const lanes = groupsFor(config).filter((l) => l.list.length)
  const laneById = new Map()
  for (const lane of lanes) {
    lane.edges = []
    for (const n of lane.list) laneById.set(n.id, lane)
  }
  if (config.mode !== 'recommend') {
    for (const { from, to } of drawing) {
      const lane = laneById.get(from)
      if (lane && lane === laneById.get(to)) lane.edges.push([from, to])
    }
  }
  let y = 12,
    width = WIDTH
  for (const lane of lanes) {
    const points = pack(lane.list, lane.edges, config.mode)
    const origin = lane.desc ? 90 : 61
    let bottom = y
    for (const p of points) {
      p.x = p.x * DX + 28
      p.y = y + origin + p.y * DY
      width = Math.max(width, p.x + W + 28)
      bottom = Math.max(bottom, p.y + H + 22)
    }
    Object.assign(lane, { points, y, height: bottom - y })
    y = bottom + 10
  }
  const points = lanes.flatMap((l) => l.points)
  return { lanes, height: y + 36, width, count: points.length, points }
}

// The path ends at the center of the triangle's base. Reserve the whole
// arrowhead in graph coordinates so highlighting never moves the tip.
const arrowSize = { primary: 15, 'muted-foreground': 10 }
function edgeShape(a, b, head, rows) {
  const x = a.x + W,
    y = a.y + H / 2,
    u = b.x - 5 - head,
    v = b.y + H / 2
  const curve = path()
  curve.moveTo(x, y)
  function sweep(x0, y0, x1, y1) {
    const mid = (x0 + x1) / 2
    curve.bezierCurveTo(mid, y0, mid, y1, x1, y1)
  }
  if (b.x - a.x <= DX) {
    sweep(x, y, u, v)
    return curve.toString()
  }

  // Use the open space in the source row, then travel between rows
  // on the target side. The final sweep stays in the last column gap.
  const obstacle = rows.get(a.y).find((p) => p.x > x && p.x < b.x)
  const track = y + (v < y ? -DY : DY) / 2
  const exit = b.x - (DX - W)
  if (obstacle) {
    sweep(x, y, obstacle.x, track)
    curve.lineTo(exit, track)
    sweep(exit, track, u, v)
  } else if (y === v) {
    curve.lineTo(u, v)
  } else {
    // With a clear source row, keep rising or falling at the join.
    // Reflect the control point so the two cubics share a tangent.
    const reach = (u - exit) / 2
    curve.bezierCurveTo((x + exit) / 2, y, exit - reach, y, exit, track)
    curve.bezierCurveTo(exit + reach, 2 * track - y, exit + reach, v, u, v)
  }
  return curve.toString()
}

export function connections(el, layout, active, mode) {
  if (backlog) return
  const g = select(el)
  g.selectAll('*').remove()
  const defs = g.append('defs')
  for (const [c, size] of Object.entries(arrowSize)) {
    defs
      .append('marker')
      .attr('id', 'arrow-' + c)
      .attr('viewBox', '0 -5 10 10')
      .attr('refX', 0)
      .attr('refY', 0)
      .attr('markerUnits', 'userSpaceOnUse')
      .attr('markerWidth', size)
      .attr('markerHeight', size)
      .attr('orient', 'auto')
      .append('path')
      .attr('d', 'M0,-5 L10,0 L0,5 Z')
      .attr('fill', 'var(--' + c + ')')
  }
  for (const lane of layout.lanes) {
    const coords = new Map(lane.points.map((p) => [p.n.id, p]))
    const rows = group(lane.points, (p) => p.y)
    const edges = lane.edges.map(([a, b]) => {
      const hot = mode === 'critical' || [a, b].includes(active)
      const color = hot ? 'primary' : 'muted-foreground'
      return { a, b, hot, color, path: edgeShape(coords.get(a), coords.get(b), arrowSize[color], rows) }
    })
    edges.sort((a, b) => Number(a.hot) - Number(b.hot))
    g.append('g')
      .selectAll('path')
      .data(edges)
      .join('path')
      .attr('d', (d) => d.path)
      .attr('fill', 'none')
      .attr('stroke', (d) => 'var(--' + d.color + ')')
      .attr('stroke-dasharray', (d) => (get(d.a).closed ? '5 4' : null))
      .attr('stroke-width', (d) => (d.hot ? 2.8 : 1.8))
      .attr('opacity', (d) => (d.hot ? 1 : 0.67))
      .attr('marker-end', (d) => 'url(#arrow-' + d.color + ')')
  }
}
