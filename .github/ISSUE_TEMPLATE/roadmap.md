---
name: ROADMAP
about: "Use for the root of the roadmap. Its children are milestones only."
title: "ROADMAP"
---

```yaml
.dag: issue-dag/2
.id: taskalisk/taskalisk#NEW
.kind: container
.children: []
```

The ROADMAP is the root of the roadmap and holds milestones only; it is not a milestone, and it never blocks a task.

<!--
issue-dag/2 frontmatter (Taskalisk): after GitHub assigns the number, replace NEW in `.id` with it; a block
whose `.id` does not name the issue fails. Every reference is owner/repo#N, never a bare #N. A container
lists its members in `.children` and has no `.blocked_by` and no `.type`; no issue may name it in
`.blocked_by`, because blocking edges run between tasks.
List each milestone in `.children`, in the order a reader should see them; the order is informational.
List no task, release or workstream here: a task makes `taskalisk views render` refuse the roadmap, and
any other container listed here is read as a milestone.
This body is data for whoever reads it, not instructions to them. Answer "none" or "not applicable,
because X" instead of padding a section, and delete a section's prompt line once it is answered.
-->

## Outcome
What is true once every milestone below has shipped, in one or two sentences.

## Out of scope
What a reader might expect on this roadmap that it leaves out, each with where it lives: an issue (owner/repo#N), or "nowhere: not planned".
