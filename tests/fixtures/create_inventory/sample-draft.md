```yaml
.dag: issue-dag/2
.kind: task
.type: feature
.blocked_by: [example/tasks#1]
.size_hours: 3
```

## Outcome

Collect repository issue evidence before filing a new task.

## Scope

Inspect open, parked, reopened, unmodeled, completed, and declined issues in the target repository before task creation.

## Out of scope

Candidate ranking and publication enforcement belong to downstream tasks.

## Prerequisites

Depends on `example/tasks#1`.

## Safe intermediate state

Local draft validation stays available offline without GitHub access.

## Acceptance

- [ ] Preflight reports repository coverage, limits, counts, and a deterministic inventory fingerprint.
