```yaml
.dag: issue-dag/2
.kind: task
.type: feature
.blocked_by: []
.size_hours: 4
```

## Outcome
The worker encodes `lease-frame-v2` handshake messages when opening a broker session.

## Scope
Serialize `lease-frame-v2` sequence counters and capability flags on the worker socket.

## Out of scope
TLS certificate rotation.

## Prerequisites
none

## Safe intermediate state
Legacy v1 sessions continue to negotiate cleanly.

## Acceptance
- [ ] Worker and broker agree on `lease-frame-v2` sequence counters and capability flags.

## Contracts touched
Shared `lease-frame-v2` wire handshake envelope coordinated with broker session framing.
