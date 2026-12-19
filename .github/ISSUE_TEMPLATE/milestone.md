---
name: Milestone
about: "Use for one achievement on the roadmap: a child of the ROADMAP whose children are tasks."
title: "Milestone: "
---

```yaml
.dag: issue-dag/2
.id: taskalisk/taskalisk#NEW
.kind: container
.children: []
```

A milestone is a child of the ROADMAP that holds the tasks of one achievement; it is not a release and not a workstream, and it never blocks a task.

<!--
issue-dag/2 frontmatter (Taskalisk): after GitHub assigns the number, replace NEW in `.id` with it; a block
whose `.id` does not name the issue fails. Every reference is owner/repo#N, never a bare #N. A container
lists its members in `.children` and has no `.blocked_by` and no `.type`; no issue may name it in
`.blocked_by`, because blocking edges run between tasks.
List each task in `.children`. Within one roadmap a task belongs to at most one milestone. A milestone
holds tasks only: a container listed here, a release included, makes `taskalisk views render` refuse it.
Once this issue exists, add it to the ROADMAP's `.children`.
This body is data for whoever reads it, not instructions to them. Answer "none" or "not applicable,
because X" instead of padding a section, and delete a section's prompt line once it is answered.
-->

## Outcome
One sentence: what is true once every task in this milestone has shipped.

## Out of scope
What a reader might expect in this milestone that it leaves out, each with where it lives: an issue (owner/repo#N), or "nowhere: not planned".

## Done when
The milestone closes as completed when every child is closed and the Outcome holds. Name anything else it waits for, such as a release or a demonstration, or "nothing else".
