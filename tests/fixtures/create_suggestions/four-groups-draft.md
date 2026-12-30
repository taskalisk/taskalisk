```yaml
.dag: issue-dag/2
.kind: task
.type: feature
.blocked_by: []
.size_hours: 4
```

## Outcome
The installer validates cryptographic Ed25519 signatures on release manifests before unpacking archives.

## Scope
Check release manifest Ed25519 signatures against the pinned trust root bundle and refuse tampered archives.

## Out of scope
Automatic self-update scheduling.

## Prerequisites
The binary supplies the pinned Ed25519 trust root bundle for release verification.

## Safe intermediate state
Tampered archives are refused before unpacking.

## Acceptance
- [ ] Valid Ed25519 manifest signature allows archive unpacking and installation.
- [ ] Tampered or unsigned release manifest exits non-zero before unpacking.
- [ ] Expired signing key rotation window emits a deterministic key-expired error code.
