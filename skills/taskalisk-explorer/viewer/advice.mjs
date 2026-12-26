export const issueLink = (id) => 'https://github.com/' + id.replace('#', '/issues/')

// The renderer has already validated the guide against this exact graph.
// Describe only recorded relationships. A dependent may still have other blockers.
export function badgeDetails({ proposal, steps, repository, nodes, edges, batch }, id) {
  if (!proposal) return null
  const index = steps.findIndex((step) => step.id === id)
  if (id && index < 0) return null
  const lookup = new Map(nodes.map((node) => [node.id, node]))
  const short = (ref) => ref.startsWith(repository + '#') ? ref.slice(repository.length) : ref
  function record(ref, role) {
    const node = lookup.get(ref)
    const label = role + ' · ' + short(ref)
    if (node.opaque || node.untrusted) return { id: ref, label: label + ' · Limited information' }
    return { id: ref, label: label + ' · ' + node.title, href: issueLink(ref) }
  }
  const provenance = proposal.author + ' · ' + repository + ' · ' + proposal.artifact_hash.slice(0, 10)
  if (!id) {
    return {
      subject: 'Proposed task order',
      provenance,
      explanation: proposal.objective,
      evidence: steps.map((step, i) => record(step.id, 'Step ' + (i + 1))),
      nextAction: batch
        ? 'Compare this order with Plan batch. Check live status and approval before starting.'
        : 'Compare this order with Ranked frontier. Check live status and approval before starting.',
    }
  }
  const evidence = [record(id, batch?.includes(id) ? 'In plan batch' : 'Task')]
  for (const { from, to } of edges.declared) {
    if (to === id) {
      const completed = lookup.get(from).state === 'done'
      evidence.push(record(from, completed ? 'Completed prerequisite' : 'Prerequisite'))
    }
    if (from === id) evidence.push(record(to, 'Dependent'))
  }
  return {
    subject: 'Step ' + (index + 1) + ' · ' + short(id),
    provenance,
    explanation: steps[index].why,
    evidence,
    nextAction: 'Check ' + short(id) + ' and its prerequisites on GitHub before acting on this snapshot.',
  }
}
