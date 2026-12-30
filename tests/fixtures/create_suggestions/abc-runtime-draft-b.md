```yaml
.dag: issue-dag/2
.kind: task
.type: feature
.blocked_by: []
.size_hours: 4
```

## Outcome
The worker host embeds the deterministic Wasm sandbox runtime for task execution.

## Scope
Embed the deterministic Wasm sandbox runtime inside the worker host lifecycle and surface structured execution results.

## Out of scope
Fault-injection conformance suites belong to downstream test tasks.

## Prerequisites
Deterministic Wasm sandbox runtime is supplied with bounded fuel and memory limits.

## Safe intermediate state
Existing non-sandboxed paths continue to pass offline checks.

## Acceptance
- [ ] Worker host embeds the deterministic Wasm sandbox runtime and returns guest exit status.
