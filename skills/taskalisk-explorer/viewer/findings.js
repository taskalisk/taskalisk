// The planner decides which findings apply. These labels only explain them.
export const categories = {
  invalid: ['Invalid', 'Invalid metadata or references'],
  unmodeled: ['Unmodeled', 'Missing Taskalisk front matter'],
  opaque: ['Opaque', 'Referenced issue without front matter'],
  untrusted: ['Untrusted', 'Excluded by the trust check'],
  other: ['Other', 'Other open issues'],
}
export const findings = {
  identity: ['ID mismatch', 'The declared .id differs from the address of this GitHub issue.'],
  missingId: ['Missing ID', 'The .id field is absent or is not a string.'],
  transfer: ['Transferred reference', 'A reference still names a transferred issue. Check the destination and update the reference.'],
  unknown: ['Unknown prerequisite', 'Taskalisk could not resolve the listed prerequisites. Check each repository and issue number.'],
  scope: ['Outside read scope', 'A reference names a repository outside the scope of this run. Taskalisk could not read it.'],
  invalid: ['Invalid front matter', 'Taskalisk rejected the issue metadata. Inspect the full plan diagnostics for the rule.'],
  unmodeled: ['Missing front matter', 'This issue has no Taskalisk block. It stays outside the graph until it is modeled.'],
  opaque: ['Opaque dependency', 'This issue has no Taskalisk block. Taskalisk cannot dispatch it. The issues below reference it.'],
  untrusted: ['Untrusted issue', 'Taskalisk withheld the content after its trust check. Review the issue on GitHub.'],
  container: ['Container', 'A container groups work. Only its tasks can appear as scheduled nodes.'],
  outcome: ['Outcome section', 'The Outcome section is missing or empty.'],
  scopeSection: ['Scope section', 'The issue is missing a Scope section.'],
  acceptance: ['Acceptance section', 'The issue is missing an Acceptance section.'],
  title: ['Title joins outcomes', 'The title may describe more than one outcome. Check whether the work is independently testable.'],
  estimate: ['Missing estimate', 'Taskalisk did not find a size estimate.'],
  metadataWarning: ['Metadata warning', 'Check the front matter warning in the captured Taskalisk run.'],
  cycle: ['Cycle', 'Taskalisk reported a dependency cycle. Review the declared prerequisites.'],
}
export const errors = {
  'frontmatter.invalid': 'Invalid front matter',
  'graph.unresolved_prerequisites': 'Unresolved prerequisites',
  'graph.cycle': 'Dependency cycle',
}

export function findingOptions(issues) {
  const counts = new Map()
  for (const issue of issues) {
    for (const { kind } of issue.findings) counts.set(kind, (counts.get(kind) ?? 0) + 1)
  }
  return [
    ['all', 'All findings'],
    ...Object.keys(findings).filter((k) => counts.has(k))
      .map((k) => [k, findings[k][0] + ' · ' + counts.get(k)]),
  ]
}

export function inventoryLayout(issues, config, size) {
  const { filter, scope, grouping, finding } = config
  const groups = new Map()
  if (grouping === 'diagnosis') {
    for (const [, title] of Object.values(categories)) groups.set(title, [])
  }
  for (const issue of issues) {
    if (filter && issue.state !== filter) continue
    if (finding && !issue.findings.some((item) => item.kind === finding)) continue
    const name = grouping === 'diagnosis' ? categories[issue.state][1]
      : issue.milestone || 'No milestone'
    if (!groups.has(name)) groups.set(name, [])
    groups.get(name).push(issue)
  }
  const width = Math.max(294, size || 1000)
  const cols = Math.max(1, Math.floor((width - 36) / 223))
  const stride = (width - 36) / cols
  const lanes = []
  let y = 8
  for (const [name, list] of groups) {
    if (!list.length || (scope && name !== scope)) continue
    const points = list.map((n, i) => ({
      n, x: 26 + (i % cols) * stride, y: y + 56 + Math.floor(i / cols) * 134,
    }))
    const height = 56 + Math.ceil(list.length / cols) * 134
    lanes.push({ name, list, points, y, height })
    y += height + 12
  }
  const points = lanes.flatMap((lane) => lane.points)
  return { lanes, points, width, height: y + 20, count: points.length, cardWidth: stride - 16, cardHeight: 118 }
}
