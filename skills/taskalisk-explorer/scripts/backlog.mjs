// GitHub supplies the inventory. Only Taskalisk can report issue diagnostics.
import { spawnSync } from 'node:child_process'
import { check, reference } from './graph.mjs'

const eligible = new Set(['frontmatter.invalid', 'graph.unresolved_prerequisites', 'graph.cycle'])

export function failedPlan(stdout, status) {
  const lines = stdout.trim().split('\n').map((line) => JSON.parse(line))
  const bySchema = (id) => lines.filter((line) => line?._schema?.id === id)
  const [start] = lines, end = lines.at(-1)
  const plans = bySchema('taskalisk.plan')
  const [plan] = plans
  check(
    start?._schema?.id === 'parley.run.bootstrap' &&
      typeof start.run === 'string' && /^[\w.-]+$/.test(start.run) &&
      lines.every((line) => line?.run === start.run) &&
      bySchema('parley.run.bootstrap').length === 1 &&
      bySchema('parley.end').length === 1 && end?._schema?.id === 'parley.end' &&
      [1, 2].includes(end.status) && (status === undefined || end.status === status) &&
      plans.length === 1 && plan.ok === false &&
      Array.isArray(plan.source?.roots) && !plan.source.roots.length &&
      typeof plan.source.repository === 'string' && reference(plan.source.repository + '#1') &&
      Array.isArray(plan.error_codes) && plan.error_codes.length &&
      plan.error_codes.every((code) => eligible.has(code)) &&
      !bySchema('taskalisk.artifact').some((file) => file.kind === 'graph'),
    'Backlog requires a complete failed repository-wide plan with structural errors.',
  )
  const observed = new Set()
  for (const line of lines) {
    const schema = line?._schema?.id
    if (schema === 'taskalisk.finding' && reference(line.subject)) observed.add(line.subject)
    if ((schema === 'taskalisk.node' || schema === 'taskalisk.frontier_node') && reference(line.id))
      observed.add(line.id)
  }
  return {
    repository: plan.source.repository,
    run: start.run,
    errors: plan.error_codes,
    time: Number.isSafeInteger(end.t) ? new Date(end.t).toISOString() : null,
    findings: bySchema('taskalisk.finding'),
    observed,
  }
}

const query = `query($owner: String!, $name: String!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    nameWithOwner
    issues(states: OPEN, first: 100, after: $endCursor, orderBy: {field: CREATED_AT, direction: ASC}) {
      totalCount
      pageInfo { hasNextPage endCursor }
      nodes { number title state updatedAt milestone { title } }
    }
  }
}`

export function fetchIssues(repository) {
  const [owner, name] = repository.split('/')
  const result = spawnSync('gh', [
    'api', 'graphql', '--paginate', '--slurp', '-f', 'query=' + query,
    '-f', 'owner=' + owner, '-f', 'name=' + name,
  ], { encoding: 'utf8', maxBuffer: 128 * 1024 * 1024, timeout: 240000 })
  if (result.error) throw result.error
  check(result.status === 0, 'Could not read all open issues. Check gh access and retry.')
  return inventory(repository, JSON.parse(result.stdout))
}

export function inventory(repository, pages) {
  const totalCount = pages?.[0]?.data?.repository?.issues?.totalCount
  check(Array.isArray(pages) && pages.length && Number.isSafeInteger(totalCount),
    'Missing GitHub issue inventory.')
  const issues = []
  for (const [i, page] of pages.entries()) {
    const repo = page?.data?.repository
    const connection = repo?.issues
    check(!page?.errors?.length && repo?.nameWithOwner?.toLowerCase() === repository.toLowerCase() &&
      connection?.totalCount === totalCount && Array.isArray(connection.nodes) &&
      connection.pageInfo?.hasNextPage === (i < pages.length - 1),
    'Incomplete or changing GitHub issue inventory. Retry the plan.')
    issues.push(...connection.nodes)
  }
  check(issues.length === totalCount, 'GitHub issue count changed during pagination. Retry the plan.')
  return { repository, totalCount, issues }
}

// Use the compiler's codes. Older frontmatter.violation records supply only a
// message, so only split known diagnostics and keep all other violations generic.
const violations = new Map([
  ['.id is not the address of the issue that holds the document', 'identity'],
  ['.id is absent or is not a string', 'missingId'],
  ['a reference names an issue that was transferred; name its new address', 'transfer'],
  ['a reference names a repository outside the read scope; it was not read', 'scope'],
])
const kinds = new Map([
  ['issue.untrusted', 'untrusted'], ['issue.opaque', 'opaque'],
  ['issue.unmodeled', 'unmodeled'], ['container.excluded', 'container'],
  ['prerequisite.unknown', 'unknown'], ['frontmatter.warning', 'metadataWarning'],
  ['taskalisk.outcome-missing', 'outcome'], ['taskalisk.outcome-empty', 'outcome'],
  ['taskalisk.scope-missing', 'scopeSection'], ['taskalisk.acceptance-missing', 'acceptance'],
  ['taskalisk.title-joins', 'title'], ['taskalisk.estimate-missing', 'estimate'],
  ['graph.cycle', 'cycle'], ['graph.cyclic_node', 'cycle'],
])
const invalid = new Set(['identity', 'missingId', 'transfer', 'scope', 'invalid', 'unknown', 'cycle'])

function collect(findings) {
  const groups = new Map()
  for (const f of findings) {
    const kind = f.code === 'frontmatter.violation'
      ? violations.get(f.message) ?? 'invalid'
      : kinds.get(f.code)
    if (!kind || !reference(f.subject)) continue
    if (!groups.has(f.subject)) groups.set(f.subject, new Map())
    const found = groups.get(f.subject)
    if (!found.has(kind)) found.set(kind, new Set())
    const refs = kind === 'unknown' ? [f.detail?.unknown_prerequisite]
      : kind === 'opaque' ? f.detail?.referenced_by : []
    if (Array.isArray(refs)) {
      for (const ref of refs) if (reference(ref)) found.get(kind).add(ref)
    }
  }
  return groups
}

export function backlog(failure, capture) {
  const { repository, run, time, errors } = failure
  check(capture?.repository === repository && Array.isArray(capture.issues) &&
    capture.totalCount === capture.issues.length, 'Issue capture must cover the full plan repository.')
  const groups = collect(failure.findings)
  const seen = new Set()
  const issues = capture.issues.map((row) => {
    const id = repository + '#' + row?.number
    check(Number.isSafeInteger(row?.number) && row.number > 0 && row.state === 'OPEN' &&
      !seen.has(id), 'Expected unique open issues in the capture.')
    seen.add(id)
    check(failure.observed.has(id), 'Open issues differ from this plan. Refresh both captures.')
    const found = groups.get(id) ?? new Map()
    if (found.has('untrusted')) {
      return { id, state: 'untrusted', title: 'Untrusted issue', milestone: null,
        findings: [{ kind: 'untrusted', refs: [] }] }
    }
    check(typeof row.title === 'string' && row.title.trim(), 'Missing GitHub issue title.')
    if (time && row.updatedAt) {
      check(Date.parse(row.updatedAt) <= Date.parse(time),
        'An issue has changed since this plan. Refresh both captures.')
    }
    const findings = [...found].map(([kind, refs]) => ({ kind, refs: [...refs].sort() }))
    const state = found.has('opaque') ? 'opaque'
      : found.has('unmodeled') ? 'unmodeled'
      : findings.some((f) => invalid.has(f.kind)) ? 'invalid' : 'other'
    return { id, title: row.title, state, findings,
      milestone: typeof row.milestone?.title === 'string' ? row.milestone.title : null }
  })
  const external = new Set()
  for (const [id, found] of groups) {
    if (!id.startsWith(repository + '#')) {
      if ([...found.keys()].some((kind) => invalid.has(kind))) external.add(id)
    } else if (found.has('unmodeled') || found.has('opaque')) {
      check(seen.has(id), 'Open issues differ from this plan. Refresh both captures.')
    }
  }
  issues.sort((a, b) => Number(b.id.split('#')[1]) - Number(a.id.split('#')[1]))
  return { view: 'backlog', repository, run, time, errors, issues, externalCount: external.size }
}
