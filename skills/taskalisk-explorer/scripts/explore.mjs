import { parseArgs } from 'node:util'
import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { readFileSync, writeFileSync, existsSync, statSync } from 'node:fs'
import { resolve } from 'node:path'
import { check, readPlan, reference, snapshot } from './graph.mjs'

import { impact } from './neighborhood.mjs'
import { backlog, failedPlan, fetchIssues } from './backlog.mjs'
const help =
  'node explore.mjs (--repo OWNER/REPO [--root OWNER/REPO#N] [--weighted] | --bundle bundle.json | --dag dag.json [--plan plan.jsonl] | --issues issues.json --plan failed.jsonl) --out NEW.html [--guide guide.json] [--what-if] [--human | --humanize]. --repo runs taskalisk plan and falls back to an issue backlog for structural errors in a full plan. --bundle replays a saved plan. --dag and --issues render offline. --what-if asks Taskalisk neighborhood about individual completions. --plan accepts a matching stdout capture. Use --schema for the output contract.'
const _schema = { id: 'taskalisk_explorer.result', version: '1.1.0' }
const args = process.argv.slice(2)
const human = args.includes('--human') || args.includes('--humanize')
const hash = (bytes) => createHash('sha256').update(bytes).digest('hex')
const read = (path) => readFileSync(path, 'utf8')
function emit(kind, message, fields = {}) {
  const out = kind === 'error' ? process.stderr : process.stdout
  const event = { _schema, kind, message, ...fields }
  out.write(
    (human
      ? kind === 'schema'
        ? JSON.stringify(fields.schema, null, 2)
        : message
      : JSON.stringify(event)) + '\n',
  )
}
function localCheckout(repo) {
  try {
    return statSync(resolve(repo)).isDirectory()
  } catch {
    return false
  }
}
function compile({ repo, root = [], weighted, bundle }) {
  check(
    bundle || (repo && !repo.startsWith('-') && root.every(reference)),
    'Pass a repository and fully qualified roots.',
  )
  const input = bundle
    ? ['--from-bundle', resolve(bundle)]
    : ['--repo', repo, ...root.flatMap((id) => ['--root', id])]
  if (weighted) input.push('--profile', 'taskalisk/weighted-critical-path/1')
  const proc = spawnSync('taskalisk', ['plan', ...input], {
    encoding: 'utf8',
    maxBuffer: 128 * 1024 * 1024,
    timeout: 300000,
  })
  if (proc.error) throw proc.error
  if (proc.status !== 0) {
    if (repo && !root.length && !proc.signal) {
      let failure
      try {
        failure = failedPlan(proc.stdout, proc.status)
      } catch {
        // Report the original compiler error for nonstructural or partial failures.
      }
      if (failure) {
        check(localCheckout(repo) ||
          repo.toLowerCase() === failure.repository.toLowerCase(), 'Plan repository mismatch.')
        return { failure }
      }
    }
    const codes = new Set()
    for (const line of (proc.stdout + '\n' + proc.stderr).split('\n')) {
      if (!line.trim()) continue
      try {
        const event = JSON.parse(line)
        for (const code of [
          event?.code,
          ...(Array.isArray(event?.error_codes) ? event.error_codes : []),
        ]) {
          if (typeof code === 'string' && /^[\w.-]+$/.test(code)) codes.add(code)
        }
      } catch {
        /* Native failures can occur before the JSON stream starts. */
      }
    }
    throw new Error(
      'Taskalisk plan failed (' +
        (proc.signal ?? proc.status) +
        '). ' +
        [...codes].join(', ') +
        ' Check taskalisk plan directly for details.',
    )
  }
  return readPlan(proc.stdout)
}
function render(data) {
  const template = read(new URL('../assets/viewer.html', import.meta.url))
  const slot = '__TASKALISK_GRAPH_JSON__'
  check(template.split(slot).length === 2, 'Invalid explorer template.')
  const escaped = JSON.stringify(data).replace(
    /[<>&\u2028\u2029]/g,
    (c) => '\\u' + c.charCodeAt(0).toString(16).padStart(4, '0'),
  )
  return template.replace(slot, () => escaped)
}
function main() {
  const string = { type: 'string' },
    bool = { type: 'boolean' }
  const { values: v } = parseArgs({
    args,
    options: {
      repo: string,
      bundle: string,
      weighted: bool,
      'what-if': bool,
      root: { ...string, multiple: true },
      dag: string,
      issues: string,
      plan: string,
      guide: string,
      out: string,
      help: bool,
      schema: bool,
      human: bool,
      humanize: bool,
    },
  })
  if (v.help || v.schema) {
    if (v.help) emit('help', help)
    emit('schema', 'Explorer result schema.', {
      schema: JSON.parse(read(new URL('../schemas/explorer.json', import.meta.url))),
    })
    return
  }
  check(
    [v.repo, v.bundle, v.dag, v.issues].filter(Boolean).length === 1 &&
      (!v.weighted || v.repo) &&
      (!v.plan || v.dag || v.issues) &&
      (!v.issues || (v.plan && !v.guide && !v['what-if'])) &&
      (!v.root || v.repo) &&
      v.out &&
      /\.html$/i.test(v.out),
    help,
  )
  const output = resolve(v.out)
  check(!existsSync(output), 'Output already exists. Choose a new HTML path.')
  const observed = v.issues ? { failure: failedPlan(read(v.plan)) }
    : v.repo || v.bundle ? compile(v) : v.plan ? readPlan(read(v.plan)) : undefined
  if (observed?.failure) {
    const failure = observed.failure
    const capture = v.issues ? JSON.parse(read(v.issues)) : fetchIssues(failure.repository)
    const data = backlog(failure, capture)
    const page = render(data)
    writeFileSync(output, page, { flag: 'wx', mode: 0o600 })
    emit('backlog', 'Plan failed. Saved ' + data.issues.length +
      ' open issues to ' + output + ' without scheduling, advice or completion previews.', {
      path: output, repository: data.repository, issues: data.issues.length,
      errors: data.errors, sha256: hash(page),
    })
    return
  }
  const graph = resolve(v.dag ?? observed.file.path)
  const bytes = readFileSync(graph)
  if (observed)
    check(
      bytes.length === observed.file.bytes && hash(bytes) === observed.file.sha256,
      'Graph bytes differ from the plan artifact.',
    )
  const data = snapshot(
    JSON.parse(bytes.toString('utf8')),
    observed,
    v.guide ? JSON.parse(read(v.guide)) : undefined,
  )
  if (v['what-if']) data.impact = impact(data, bytes)
  const page = render(data)
  writeFileSync(output, page, { flag: 'wx', mode: 0o600 })
  emit('written', 'Saved ' + data.nodes.length + ' nodes to ' + output, {
    path: output,
    graph,
    nodes: data.nodes.length,
    artifact_hash: data.artifact_hash,
    sha256: hash(page),
  })
}
try {
  main()
} catch (err) {
  const message =
    err instanceof SyntaxError
      ? 'Invalid JSON input. Use dag.json and a complete plan stdout capture.'
      : err.message
  emit('error', message || 'Could not build explorer.')
  process.exitCode = 2
}
