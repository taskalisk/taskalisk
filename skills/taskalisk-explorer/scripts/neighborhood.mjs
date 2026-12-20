import { mkdtempSync, writeFileSync, rmSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { check } from './graph.mjs'

// Only Taskalisk classifies a successor. Retain coverage and truncation with every answer.
function query(dir, id, hash, neighbors, byId) {
  const proc = spawnSync(
    'taskalisk',
    ['neighborhood', '--from-dag', 'dag.json', '--focus', id, '--limit', '50'],
    { cwd: dir, encoding: 'utf8', timeout: 15000 },
  )
  if (proc.error) throw proc.error
  check(
    proc.status === 0,
    'Taskalisk neighborhood failed for ' +
      id +
      '. Check that the binary supports neighborhood or omit --what-if.',
  )
  const rows = proc.stdout
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line))
  const results = rows.filter((r) => r._schema?.id === 'taskalisk.neighborhood')
  const [row] = results
  check(
    results.length === 1 &&
      row._schema.version === '1.0.0' &&
      row.artifact_hash === hash &&
      row.focus?.id === id &&
      row.run &&
      rows.every((r) => r.run === row.run) &&
      rows.at(-1)._schema?.id === 'parley.end' &&
      rows.at(-1).status === 0,
    'Incomplete or mismatched neighborhood report.',
  )
  const { coverage, truncated, observed, items } = row.successors
  check(
    ['complete', 'unknown'].includes(coverage) &&
      Array.isArray(items) &&
      typeof truncated === 'boolean' &&
      observed === neighbors.size &&
      (truncated ? items.length < observed : items.length === observed),
    'Invalid neighborhood coverage.',
  )
  const projected = items.map((s) => {
    check(
      neighbors.has(s.id) && ['blocked', 'held', 'unblocked'].includes(s.after_completion),
      'Unexpected successor.',
    )
    neighbors.delete(s.id)
    const rest = s.remaining_blockers
    check(
      rest.items.every((i) => byId.has(i)) &&
        Number.isInteger(rest.observed) &&
        typeof rest.truncated === 'boolean' &&
        s.hold_reasons.every((r) => typeof r === 'string'),
      'Unknown neighborhood evidence.',
    )
    return {
      id: s.id,
      after_completion: s.after_completion,
      hold_reasons: s.hold_reasons,
      remaining_blockers: { items: rest.items, observed: rest.observed, truncated: rest.truncated },
    }
  })
  return { coverage, truncated, observed, items: projected }
}

export function impact(data, bytes) {
  // Isolate Parley retention. A large graph can require more than fifty read-only queries.
  const dir = mkdtempSync(join(tmpdir(), 'taskalisk-impact-'))
  try {
    writeFileSync(join(dir, 'dag.json'), bytes, { flag: 'wx', mode: 0o600 })
    const ids = new Map(data.nodes.map((n) => [n.id, n]))
    const children = new Map()
    for (const { from, to } of data.edges.declared) {
      const n = ids.get(from)
      if (n.state === 'done' || n.opaque || n.untrusted) continue
      if (!children.has(from)) children.set(from, new Set())
      children.get(from).add(to)
    }
    const answers = {}
    for (const [id, targets] of children) answers[id] = query(dir, id, data.artifact_hash, targets, ids)
    return answers
  } finally {
    rmSync(dir, { recursive: true })
  }
}
