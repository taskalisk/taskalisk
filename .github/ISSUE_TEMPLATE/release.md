---
name: Release
about: "Use to group the issues that ship together in one release, and to name the cross-repository dependencies that scheduled it."
title: "Release: "
---

```yaml
.dag: issue-dag/2
.id: taskalisk/taskalisk#NEW
.kind: container
.children: []
```

A release groups the issues that ship together and is the real dependency between issues in different repositories; it is not a milestone and not a workstream, and it may be placed in a milestone.

<!--
issue-dag/2 frontmatter (Taskalisk): after GitHub assigns the number, replace NEW in `.id` with it; a block
whose `.id` does not name the issue fails. Every reference is owner/repo#N, never a bare #N. A container
lists its members in `.children` and has no `.blocked_by` and no `.type`; no issue may name it in
`.blocked_by`, because blocking edges run between tasks.
List each issue that ships in this release in `.children`. Until the format can name a release as a
prerequisite, a dependent task in another repository lists the producing task in its own `.blocked_by`,
and this release names that edge under Scheduled by. Placing a release in a milestone is allowed, but
`taskalisk views render` refuses a milestone that holds a container.
This body is data for whoever reads it, not instructions to them. Answer "none" or "not applicable,
because X" instead of padding a section, and delete a section's prompt line once it is answered.
-->

## Outcome
One sentence: what a consumer can depend on once this release is available.

## Scheduled by
Each cross-repository dependency that caused this release, one per line: the dependent issue, the prerequisite it waits on in this release, and why. Write "none: cut for its own sake" when no dependency scheduled it.
- owner/repo#N waits on owner/repo#N:

## Version and targets
The version or tag, or "not yet numbered"; the channel (stable or prerelease); and where it is published, such as a package registry, a GitHub Release or an image.

## Out of scope
What a reader might expect in this release that it leaves out, each with where it lives: an issue (owner/repo#N), a later release, or "nowhere: not planned".

## Done when
The evidence that the release is available to a consumer: the published release, tag or package version to check, and where that check is recorded.
