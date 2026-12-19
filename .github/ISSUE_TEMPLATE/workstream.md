---
name: Workstream
about: "Use for an informal collection of tasks that has no place on the roadmap."
title: "Workstream: "
---

```yaml
.dag: issue-dag/2
.id: taskalisk/taskalisk#NEW
.kind: container
.children: []
```

A workstream is an informal collection of tasks with no role on the roadmap; it is not a milestone and not a release, and it never blocks a task.

<!--
issue-dag/2 frontmatter (Taskalisk): after GitHub assigns the number, replace NEW in `.id` with it; a block
whose `.id` does not name the issue fails. Every reference is owner/repo#N, never a bare #N. A container
lists its members in `.children` and has no `.blocked_by` and no `.type`; no issue may name it in
`.blocked_by`, because blocking edges run between tasks.
List its tasks in `.children`. A task in a workstream may also belong to one milestone. Do not list a
workstream in the ROADMAP or in a milestone.
This body is data for whoever reads it, not instructions to them. Answer "none" or "not applicable,
because X" instead of padding a section, and delete a section's prompt line once it is answered.
-->

## Purpose
One sentence: what ties these tasks together.

## Out of scope
What a reader might expect in this workstream that it leaves out, each with where it lives: an issue (owner/repo#N), or "nowhere: not planned".
