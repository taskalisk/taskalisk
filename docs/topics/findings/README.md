# Finding codes

Reference for every code that `issue-dag-core` gives a finding: every code of
its public catalogue `CODES`. A finding is one violation or warning. It
carries a code, a severity, the issue that receives it as its subject, for
some codes the reference it concerns, and a fixed message that names keys and
rules but never a value or a line of the body. Five families of findings
and the plan warnings share the catalogue:

- **document findings** (function `findings`): the frontmatter document in an
  issue body, judged with the issue's address;
- **run findings** (function `plan`): the rules of the planning profile that
  discovery and the graph apply to a whole run;
- **body warnings** (function `body_warnings`): Taskalisk's own writing
  convention for a task body, not a rule of any specification.
- **shape warnings** (function `shape_warnings`): Taskalisk's own advisories
  on the shape of a plan's graph, from the skill's doctrine on graph health,
  not a rule of any specification.
- **plan warnings** (function `plan_warnings`): Taskalisk's own advisories on
  a plan as a whole, from the skill's doctrine on graph health. A plan warning
  is not a finding: it concerns no single issue, so it has no subject, and it
  carries a detail of what it measured.
- **trust warnings** (function `trust_findings`): each issue and pull request
  that the trust gate kept out of a run's graph, with the login and the rule
  of the [admission policy](../../../tests/fixtures/issue-dag/profiles/admission.md)
  that did not trust it. They are read from what a run's discovery read, an
  invalid run's included, and never carry a title or a line of a body.

These are the Rust crate's codes. The Python compiler reports frontmatter
problems as `frontmatter.violation` and `frontmatter.warning` lines; their
codes are in the [output reference](../output/README.md#finding-codes).
The Rust binary's `taskalisk doctor` prints these finding families grouped by
issue. It reads from GitHub by default and uses recorded observations with
`--bundle FILE`. Live lookup failures are reported as operational errors. A test checks that the schema lists every code in `CODES`.
[Doctor output reference](../output/README.md#doctor)

## How to read a code

A code is `<document>.<label>`. The label is the rule's label, as format rule
V12 assigns it; the prefix names the specification that states the rule:

| Prefix | Specification |
| --- | --- |
| `format.` | the format [`issue-dag/2`](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md): carrier rules C, value rules L, validity rules V |
| `version.` | the [version policy](../../../tests/fixtures/issue-dag/versions.md) |
| `profile.` | the planning profile [`issue-dag-planning/2`](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md) |
| `taskalisk.` | Taskalisk's convention, [Writing a task](../../../skills/taskalisk/WRITING-TASKS.md) for a body warning, its doctrine, [Core Doctrine](../../../skills/taskalisk/SKILL.md#core-doctrine), for a shape or plan warning, or the [admission policy](../../../tests/fixtures/issue-dag/profiles/admission.md) for a trust warning; the suffix is a name, not a label |

The links go to the copy of the specification vendored in this repository
under `tests/fixtures/issue-dag/`. A code never changes meaning; a rule that
is added gets a new code. Each code has one severity, which the crate defines
once, in the catalogue:

- **error**: a violation. The document is invalid, or for a run finding the
  run is.
- **warning**: the V10 advisory, a body warning, a shape warning, a plan
  warning or a trust warning. The document stays valid, and a shape or plan warning never makes a
  run invalid. A V10 warning is reported only for a document with no
  violations, body warnings only for a valid task document, and shape and plan
  warnings only for the graph of a run.

A body with no frontmatter block (rules C1 to C3) is not a document and has
no findings. A document gets one finding per rule it breaks, however many of
its values break that rule. Three cases stop judging, so the document gets
one finding only: a line break under C4, a repeated `.dag` (C7), and a `.dag`
that names another format version (P3).

Each example of a document finding is the frontmatter block of a case in the
vendored conformance corpus (`tests/fixtures/issue-dag/corpus/cases/document/`),
judged with the address `o/r#1`; the crate's corpus test runs every case. A
run finding's example names a case under `corpus/cases/graph/`, whose issues
are `o/r#1`, `o/r#2` and so on.

## A reference that cannot be read

A run reports why a reference does not resolve to an issue it can read when
the observations say why. Three causes have a finding of their own:

| Cause | Code | Receives it |
| --- | --- | --- |
| outside the read scope | `profile.D3` | each document that writes it, concerning the reference |
| a pull request | `profile.D4` | the pull request; each open task that writes it in `.blocked_by` also receives `profile.X3` concerning it |
| transferred | `profile.D5` | each document that writes it, concerning the old reference |

A reference in the read scope that resolves to no issue the planner can see
has no finding: rule
[D10](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#3-discovery)
makes the run incomplete, and the run reports the reason recorded for it.
Beside that free-text reason, the bundle may record which part of the
reference the lookup did not find
([OB17](../../../tests/fixtures/issue-dag/corpus/bundle.md#2-observations)).
The run then reports that cause too, with a code of its own, as
`Outcome::Incomplete`'s `cause` (a `Cause`: the `not_found` part and the
`reference` whose lookup recorded it):

| Cause | `not_found` | Code |
| --- | --- | --- |
| owner not found | `owner` | `profile.D11` |
| repository not found | `repository` | `profile.D12` |
| issue number not found | `number` | `profile.D13` |

A cause is not a finding: no issue receives it, however many documents name
the reference, and the run stays incomplete
([F2](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#2-outcome)).
GitHub answers a repository or an issue the token cannot see as it answers
one that does not exist, so a cause says what the lookup did not find, not
what does not exist: a private repository looks the same as a missing one.
A slot that records no cause gives no cause, and the crate never reads one
out of the reason. When several lookups fail, the run reports the least
reason, and of the slots with that reason the least cause, a slot with no
cause first ([OB16](../../../tests/fixtures/issue-dag/corpus/bundle.md#3-what-a-run-reports)),
and of those with that cause the least reference.
The `gh` adapter records the cause (flyingrobots/taskalisk#51): after an issue
lookup answers HTTP 404, and only then, it looks up the owner
(`users/<owner>`), then the repository (`repos/<owner>/<repo>`), once each per
run. A follow-up lookup that fails other than with 404 records no cause and a
`gh.` failure. The test `crates/issue-dag-core/tests/unreadable_references.rs`
pins every case in the core, and `crates/issue-dag-gh/tests/forge.rs` the
adapter's lookups.

## Entries

The entries are in the catalogue's order (`CODES`): the document codes in the
order of the labels' text, so `V10` comes before `V2`; then the planning
profile's codes; then the causes of a reference not found, which are not
findings but the cause an incomplete run reports; then the body warnings; then the shape warnings; then the
plan warnings; then the trust warnings. The test
`crates/issue-dag-core/tests/finding_reference.rs` fails when a code has no
entry here, an entry names no code, or a link or anchor here does not
resolve.

### `format.C4`

**Severity:** error. **Rule:** [C4](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#2-carrier), line breaks.

The block holds a line break the carrier does not allow: a CR not followed by
LF, or one of U+000B, U+000C, U+001C, U+001D, U+001E, U+0085, U+2028 or
U+2029. The lines cannot be told apart reliably, so no other rule is applied
and this is the document's only finding. CRLF line ends are allowed.

Occurs, for example, when a value pasted from elsewhere carries a U+2028 line
separator (case `c4-line-separator`), or a line ends in a lone CR (case
`c4-lone-cr`).

To fix: retype the affected line, or replace the character with a plain line
break (LF) or a space.

### `format.C6`

**Severity:** error. **Rule:** [C6](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#2-carrier), entry lines.

A line of the block is not an entry line (`key: value`, the key in the first
column), not a comment (`#` as its first non-blank character) and not blank.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by:
  - o/r#2
```

The YAML block list is not part of the format: `  - o/r#2` is not an entry
line, and `.blocked_by:` has an empty string as its value, which is not a
list, so this block also gets `format.V5` (case `c6-block-list`). An indented
entry is also not an entry line (case `c6-indented-entry`).

To fix: write one `key: value` per line from the first column, and a list on
one line: `.blocked_by: [o/r#2]`.

### `format.C7`

**Severity:** error. **Rule:** [C7](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#2-carrier), duplicate keys.

Two entry lines have the same key. This applies to free keys as well as `.`
keys.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: []
area: a
area: b
```

(case `c7-duplicate-free-key`). When the repeated key is `.dag`, the version
is unknown, so no other rule is applied and this is the only finding.

To fix: keep one line per key; join the values of a repeated list key into
one list.

### `format.C8`

**Severity:** error. **Rule:** [C8](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#2-carrier), values.

A value that begins with `[` does not end with `]`.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: [o/r#2
```

The key of such a line has no value, so a required key written this way is
also absent: this block gets `format.V5` as well (case
`c8-unterminated-key-is-absent`).

To fix: close the list with `]` on the same line.

### `format.L1`

**Severity:** error. **Rule:** [L1](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#4-values-of-format-keys), references.

A value that must be a reference is not of the form `owner/repo#N`, with `N`
from 1 to 2147483647 and no leading zero. This covers `.id` when it is a
string, and the items of `.blocked_by` and `.children`.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: [#2]
```

A bare `#2` (case `l1-bare-number`) or an issue URL (case
`l1-url-is-not-a-reference`) is not a reference.

To fix: write the reference in full, `owner/repo#N`, even for an issue in the
same repository.

### `format.L2`

**Severity:** error. **Rule:** [L2](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#4-values-of-format-keys), resource keys.

An item of `.holds` is empty.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: []
.holds: [a,,b]
```

(case `c8-empty-item`). A repeated resource key is allowed (rule V9).

To fix: remove the empty item, or the stray comma.

### `format.L3`

**Severity:** error. **Rule:** [L3](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#4-values-of-format-keys), meter claims.

An item of `.meters` is not a meter claim: `name` or `name*N`, where `name`
uses only ASCII letters, digits, `_`, `.`, `/` and `-`, and `N` is a number
from 1 to 2147483647.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: []
.meters: [gpu:2]
```

(case `l3-bad-name`). `gpu*0` also fails: zero slots is not a number under L1
(case `l3-zero-slots`).

To fix: write the claim as `name*N`, such as `gpu*2`, or `gpu` for one slot.

### `format.L4`

**Severity:** error. **Rule:** [L4](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#4-values-of-format-keys), integers.

`.size_hours` is an integer below 1 or above 2147483647.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: []
.size_hours: 0
```

(case `l4-size-zero`; case `l4-size-too-large` has 2147483648).

To fix: give the estimate in whole hours, at least 1. A task above 8 hours
gets the warning `format.V10`.

### `format.L5`

**Severity:** error. **Rule:** [L5](../../../tests/fixtures/issue-dag/formats/issue-dag-4.md#declaration-and-binding), version-four resource keys.

An item of `.holds` contains a backtick (U+0060). Replace the key and any other declarations that refer to the same resource or subtree.

### `version.P3`

**Severity:** error. **Rule:** [P3](../../../tests/fixtures/issue-dag/versions.md#2-version-policy), of the version policy.

`.dag` names a format version that the selected planning profile does not admit. A format name is `issue-dag/` followed by a number. The version policy makes this the document’s only finding. `issue-dag/1` is retired. Version-three and version-four declarations require a compatible reader and planning profile.

```yaml
.id: o/r#1
.kind: task
.type: feature
.blocked_by: []
.dag: issue-dag/1
```

(case `p3-retired-version`; the version-two case `p3-unknown-version` has `issue-dag/3`).

To fix a retired version (`issue-dag/1`): migrate the document to
`issue-dag/2`. Write every reference as `owner/repo#N` and set
`.dag: issue-dag/2`. The other rules then apply, and may give further
findings.

To fix an unknown version, use a reader and profile that admit it. For `issue-dag/3`, use a Taskalisk release that supports it and explicitly select `--profile issue-dag-planning/3`. Follow the [migration instructions](../../frontmatter-model.md#version-three-deferrals) before changing live issue declarations. Correct `.dag` when the declaration itself has a typo.

### `format.V1`

**Severity:** error. **Rule:** [V1](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#5-validity), version.

`.dag` is absent, is not a string, or does not match the syntax of an issue-dag format name. A well-formed name outside the planner’s supported versions is `version.P3`.

```yaml
.id: o/r#1
.kind: task
.type: feature
.blocked_by: []
```

(case `v1-version-missing`). `.dag: foo` (case
`v1-version-not-a-format-name`) and `.dag: [issue-dag/2]` (case
`v1-version-as-list`) also give it.

Add a `.dag` line that names the document format, such as `.dag: issue-dag/2`.

### `format.V10`

**Severity:** warning. **Rule:** [V10](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#5-validity), advisory.

`.size_hours` is above 8: the task is probably not atomic. The document is
valid. The warning is reported only when the document has no violations.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: []
.size_hours: 9
```

(case `v10-size-above-eight`; 8 gives no warning, case `v10-size-eight`).

To fix: split the task into tasks of 8 hours or less, or leave it if the
estimate is right and the work cannot be split.

### `format.V13`

**Severity:** error. **Rule:** [V13](../../frontmatter-model.md#version-three-deferrals), version-three deferral reasons.

A version-three document declares `.deferred` with a blank value or a value other than a string. Provide a short text reason or remove the key.

### `format.V2`

**Severity:** error. **Rule:** [V2](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#5-validity), unknown keys.

A key that begins with `.` is outside the declared format. Version two defines `.dag`, `.id`, `.kind`, `.type`, `.blocked_by`, `.children`, `.size_hours`, `.holds`, `.meters` and `.status`. Version three also defines `.deferred`.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: []
.blockedby: [o/r#2]
```

(case `v2-unknown-format-key`).

To fix: correct the spelling of the key, or drop the leading `.` to make it a
free note, which the format ignores.

### `format.V3`

**Severity:** error. **Rule:** [V3](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#5-validity), identity.

`.id` is absent, or its value is not a string (an integer or a list). A
string that is not a reference is `format.L1` instead.

```yaml
.dag: issue-dag/2
.kind: task
.type: feature
.blocked_by: []
```

(case `v3-id-missing`; `.id: 1` is an integer, case `v3-id-not-a-string`).

To fix: add `.id` with the address of the issue that holds the document,
such as `.id: owner/repo#N`.

### `format.V4`

**Severity:** error. **Rule:** [V4](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#5-validity), kind.

`.kind` is absent, or is not the string `task` or `container`. Without a
valid kind, the keys the kind governs (`.type`, `.blocked_by`, `.children`)
are not judged.

```yaml
.dag: issue-dag/2
.id: o/r#1
.type: feature
.blocked_by: []
.kind: epic
```

(case `v4-kind-other`).

To fix: set `.kind: task` for a unit of work, or `.kind: container` for an
issue that groups others.

### `format.V5`

**Severity:** error. **Rule:** [V5](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#5-validity), task.

A task's keys are wrong: `.type` is absent or not one of `feature`, `bug`,
`decision`, `research`, `investigation`, `spike` or `task`; `.blocked_by` is
absent or not a list; or `.children` is present.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.blocked_by: []
```

(case `v5-type-missing`). `.blocked_by: o/r#2`, a scalar, also gives it (case
`v5-blocked-by-scalar`), as does `.children: []` on a task (case
`v5-task-with-children`).

To fix: give the task a `.type` from the list and a `.blocked_by` list, `[]`
when it has no prerequisite, and remove `.children`.

### `format.V6`

**Severity:** error. **Rule:** [V6](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#5-validity), container.

A container's keys are wrong: `.children` is absent or not a list;
`.blocked_by` is present in any form, `[]` included; or `.type` is present
with a value outside the task types.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: container
.children: [o/r#2]
.blocked_by: []
```

(case `v6-container-blocked-by-empty`; case `v6-container-children-missing`
has no `.children`).

To fix: list the grouped issues in `.children` and remove `.blocked_by`. A
container is not a node (profile rule D9), so put a prerequisite on its child
tasks.

### `format.V7`

**Severity:** error. **Rule:** [V7](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#5-validity), self reference.

An item of `.blocked_by` or `.children` equals `.id`. References compare
without regard to the case of owner and repository.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: [o/r#1]
```

(case `v7-self-blocked-by`).

To fix: remove the item.

### `format.V8`

**Severity:** error. **Rule:** [V8](../../../tests/fixtures/issue-dag/formats/issue-dag-2.md#5-validity), optional keys.

An optional key has a value of the wrong kind: `.size_hours` is not an
integer, `.holds` or `.meters` is not a list, or `.status` is not `active`,
`parked` or `blocked`. An item of `.holds` or `.meters`, or a `.size_hours`
out of bounds, is `format.L2`, `format.L3` or `format.L4` instead.

```yaml
.dag: issue-dag/2
.id: o/r#1
.kind: task
.type: feature
.blocked_by: []
.status: done
```

(case `v8-status-other`; `.holds: docs`, a scalar, is case
`v8-holds-scalar`).

To fix: correct the value, or remove the key.

### `profile.X1`

**Severity:** error. **Rule:** [X1](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#4-cross-document-rules), own address, of the planning profile.

`.id` is a reference, but not the address of the issue that holds the
document: the body was copied from another issue, or the issue was
transferred. References compare without regard to the case of owner and
repository. A missing or malformed `.id` is `format.V3` or `format.L1`
instead, and gets no `profile.X1`.

```yaml
.dag: issue-dag/2
.kind: task
.type: feature
.blocked_by: []
.id: o/r#2
```

(case `x1-id-is-not-the-address`, held by `o/r#1`).

To fix: set `.id` to the issue's own address. If the body was copied, check
its other keys too.

### `profile.D3`

**Severity:** error. **Rule:** [D3](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#3-discovery), out of scope, of the planning profile.

A document names a reference in a repository outside the run's read scope.
The planner never reads it, so it is not a node. Each document that names it
receives this finding, open or closed, and the finding concerns the
reference. A plan finding names that unread reference and the grant that
would admit it: `.taskalisk/scope.toml` on the default branch, or
`--trust-repo` or `--trust-owner`. A doctor finding names the unread
reference and `.taskalisk/scope.toml`. A root reference outside the scope
rejects the run instead (rule I2), with no findings.

In case `d3-outside-the-scope`, the read scope is the owner `o`, and `o/r#1`
names `x/y#1` in `.blocked_by`: `o/r#1` receives `profile.D3` concerning
`x/y#1`. The prerequisite is then unknown too, so `o/r#1` also receives
`profile.X3` (case `d3-closed-document-naming-it` shows that a closed
document receives only D3).

To fix: publish or update `.taskalisk/scope.toml` on the default branch, or
remove the reference from the document. A plan may also pass `--trust-repo`
or `--trust-owner` for that run. Live doctor rejects those flags.

### `profile.D4`

**Severity:** error. **Rule:** [D4](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#3-discovery), pull request, of the planning profile.

A reference resolves to a pull request, not an issue. The pull request is not
a node, and receives the finding itself; it concerns no other reference.

In case `d4-pull-request`, `o/r#1` names `o/r#5` in `.blocked_by`, and `o/r#5`
is a pull request: `o/r#5` receives `profile.D4`, and `o/r#1` receives
`profile.X3` concerning `o/r#5`.

To fix: name the issue the pull request closes instead, since a pull request
is not a unit of planned work.

### `profile.D5`

**Severity:** error. **Rule:** [D5](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#3-discovery), transferred, of the planning profile.

A reference names an issue that was transferred and now has another address.
It is not a node. Each document that names it receives this finding, which
concerns the old reference; a root reference that no document names receives
it itself.

In case `d5-transferred`, `o/r#1` names `o/r#6`, which was transferred:
`o/r#1` receives `profile.D5` concerning `o/r#6`, and `profile.X3` too. In case
`d5-transferred-root`, the root `o/r#6` receives it.

To fix: replace the old reference with the issue's new address, in every
document that names it and in the run's roots.

### `profile.X2`

**Severity:** error. **Rule:** [X2](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#4-cross-document-rules), no container prerequisite, of the planning profile.

An item of the `.blocked_by` of an open task names an issue whose document is
a container. A container groups work and is never complete, so it cannot be a
prerequisite: the item makes no edge, and the task receives this finding
concerning the container. A closed task is not checked (case
`x2-closed-task-naming-a-container`).

In case `x2-container-prerequisite`, the open task `o/r#1` names `o/r#9`,
whose `.kind` is `container`: `o/r#1` receives `profile.X2` concerning
`o/r#9`.

To fix: name the container's children that the task actually waits for,
rather than the container.

### `profile.X3`

**Severity:** error. **Rule:** [X3](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#4-cross-document-rules), unknown prerequisite, of the planning profile.

An item of the `.blocked_by` of an open task names an issue that is neither a
node nor a container: one outside the read scope (D3), a pull request (D4), or
a transferred issue (D5). The task receives this finding concerning that
reference, and the run is invalid. It usually comes with the finding that says
why the reference is not a node.

In case `d4-pull-request`, `o/r#1` names the pull request `o/r#5`: `o/r#1`
receives `profile.X3` concerning `o/r#5`. A task that names the same unknown
prerequisite twice receives one finding for it
([F5](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#2-outcome)),
as in case `x3-unknown-prerequisite-named-twice`; the Python compiler reports
one per occurrence (difference 27).

To fix: fix the finding that comes with it (see `profile.D3`, `profile.D4` and
`profile.D5`), or remove the prerequisite.

### `profile.G4`

**Severity:** error. **Rule:** [G4](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#5-the-graph), cycles, of the planning profile.

The `.blocked_by` edges between open nodes form a cycle, so the run is
invalid: no order completes every node. Each node on a cycle, and each node
downstream of one, receives this finding; it concerns no reference. A node
upstream of a cycle does not.

In case `g4-cycle`, `o/r#1` is blocked by `o/r#2` and `o/r#2` by `o/r#1`: both
receive `profile.G4`. In case `g4-downstream-of-a-cycle`, a node that waits on
the cycle receives it too.

To fix: find the cycle among the reported nodes and remove the edge that is
wrong, usually one that points the wrong way. The nodes downstream recover
once the cycle is gone.

### `profile.D13`

**Severity:** error. **Rule:** [D13](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#3-discovery), issue number not found, of the planning profile.

Not a finding: the cause an incomplete run reports with its reason, when the
slot it reports records `not_found: number`
([OB17](../../../tests/fixtures/issue-dag/corpus/bundle.md#2-observations)).
The owner and the repository were found, and no issue or pull request the
planner can see has the reference's number. No issue receives it, and the run
has no graph.

In case `d13-issue-number-not-found`, `o/r#1` names `o/r#2`, which the lookup
did not find: the run is incomplete, with the reason `HTTP 404` and the cause
`profile.D13`. In case `d13-cause-is-not-read-from-the-reason`, the reason
says the owner was not found and the slot records `number`: the cause is
`profile.D13`.

To fix: check the number in every `.blocked_by` and `.children` that names
the reference; or, if the issue exists, give the planner's token access to
it, since GitHub answers an issue it cannot see as one that does not exist.

### `profile.D11`

**Severity:** error. **Rule:** [D11](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#3-discovery), owner not found, of the planning profile.

Not a finding: the cause an incomplete run reports with its reason, when the
slot it reports records `not_found: owner`
([OB17](../../../tests/fixtures/issue-dag/corpus/bundle.md#2-observations)):
no account has the reference's owner as its login. No issue receives it, and
the run has no graph.

In case `d11-owner-not-found`, `o/r#1` names `gone/r#2`, and the lookup found
no account `gone`: the run is incomplete, with the reason `HTTP 404` and the
cause `profile.D11`.

To fix: check the spelling of the owner in every reference to it, or the
read scope that admits it; an account that was renamed needs its new login.

### `profile.D12`

**Severity:** error. **Rule:** [D12](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#3-discovery), repository not found, of the planning profile.

Not a finding: the cause an incomplete run reports with its reason, when the
slot it reports records `not_found: repository`
([OB17](../../../tests/fixtures/issue-dag/corpus/bundle.md#2-observations)):
the owner was found, and it has no repository of that name that the planner
can see. A private repository the token cannot read looks the same as a
missing one. No issue receives it, however many documents name the reference.

In case `d12-repository-not-found`, `o/r#1` names `o/gone#2`: the run is
incomplete, with the reason `HTTP 404` and the cause `profile.D12`. In case
`d12-not-found-named-by-two-documents`, two tasks name it, and the run still
reports one cause and no finding.

To fix: check the repository name in every reference to it; if it was
renamed or transferred, name its new address; if it is private, give the
planner's token read access to it.

### `taskalisk.acceptance-missing`

**Severity:** warning. **Rule:** [Body sections](../../../skills/taskalisk/WRITING-TASKS.md#body-sections), of Taskalisk's convention.

A valid task document's body has no `## Acceptance` heading: a level-2
heading, ATX or setext, whose text is exactly `Acceptance`. The match is
case-sensitive and the heading must be plain text, so `## acceptance`,
`### Acceptance` and `## **Acceptance**` do not count, nor does a heading in a
code block, a block quote or a list.

To fix: add the section from the task's canonical template, with exact and
observable results as a checklist.

### `taskalisk.outcome-empty`

**Severity:** warning. **Rule:** [The one-outcome test](../../../skills/taskalisk/WRITING-TASKS.md#the-one-outcome-test), of Taskalisk's convention.

The Outcome section, from its first `## Outcome` heading to the next heading
of level 1 or 2, has no letter or digit outside code and HTML. That covers a
heading followed directly by the next heading, whitespace, punctuation, an
empty list item, and a section that holds only a code block, a code span or an
HTML comment. A task with no `## Outcome` heading draws
`taskalisk.outcome-missing` instead. In `plan` output the finding uses schema
`taskalisk.finding` 1.4.0; in `doctor` output its issue's line uses
`taskalisk.doctor.issue` 1.4.0 or later.

To fix: state the outcome as one sentence under the heading.

### `taskalisk.outcome-items`

**Severity:** warning. **Rule:** [The one-outcome test](../../../skills/taskalisk/WRITING-TASKS.md#the-one-outcome-test), of Taskalisk's convention.

The Outcome section, from its first `## Outcome` heading to the next heading
of level 1 or 2, holds more than one list item, counted at any depth. A task
delivers one outcome; two items usually mean two tasks.

To fix: state the outcome as one sentence. If it needs two, split the task
and give each piece its own issue.

### `taskalisk.outcome-missing`

**Severity:** warning. **Rule:** [Body sections](../../../skills/taskalisk/WRITING-TASKS.md#body-sections), of Taskalisk's convention.

A valid task document's body has no `## Outcome` heading, matched as for
`taskalisk.acceptance-missing`. Without it the outcome checks are skipped.

To fix: add the section from the task's canonical template, with the task's
one outcome as one sentence.

### `taskalisk.outcome-sentences`

**Severity:** warning. **Rule:** [The one-outcome test](../../../skills/taskalisk/WRITING-TASKS.md#the-one-outcome-test), of Taskalisk's convention.

The Outcome section holds more than one sentence, over its prose paragraphs
or within one list item. A sentence ends at `.`, `!` or `?` followed by
whitespace and an uppercase letter, so `e.g. a block` and `v1.2` do not end
one; two paragraphs are two sentences. Code and HTML add no text.

To fix: state the outcome as one sentence with one subject and one verb. Move
detail to Scope, or split the task if the second sentence is a second
outcome.

### `taskalisk.scope-missing`

**Severity:** warning. **Rule:** [Body sections](../../../skills/taskalisk/WRITING-TASKS.md#body-sections), of Taskalisk's convention.

A valid task document's body has no `## Scope` heading, matched as for
`taskalisk.acceptance-missing`. `## Out of scope` is a different section and
does not count.

To fix: add the section from the task's canonical template, listing what the
pull request contains.

### `taskalisk.title-joins`

**Severity:** warning. **Rule:** [Signs of a bundle](../../../skills/taskalisk/WRITING-TASKS.md#signs-of-a-bundle), of Taskalisk's convention.

The issue's title, read as inline Markdown outside code spans, holds a `;`,
the word `and` in any ASCII case between two other words, or a standalone `&`
or `+` between two words that each hold a letter or digit: it probably joins
two outcomes. A symbol is standalone when the title as it renders has
whitespace on both sides of it. A symbol inside a word (`R&D`, `C++`, `a+b`),
touching a code span or the text of inline markup (`**A**& B`), first or last
in the title, or beside another symbol does not join. `&amp;` renders as `&`,
so it joins. The check runs only when the caller passes the title; the
observation bundle records none.

In `plan` output the finding uses schema `taskalisk.finding` 1.3.0 and names
the first joiner in `detail`: `joiner` is `and`, `;`, `&` or `+`, and `offset`
is where it starts in the title, in Unicode scalar values from 0. An entity
such as `&amp;` starts at its `&`, and an escape such as `\&` at its
backslash. The title `Add A & B` gives `{"joiner": "&", "offset": 6}`, and
`Add A \& B` gives the same. The detail never copies title text, so a title
of `A AND B` gives the joiner `and`.

To fix: if the title names two outcomes, split the task. If `and`, `&` or `+`
is part of one name, rephrase the title or put the name in a code span.

### `taskalisk.estimate-missing`

**Severity:** warning. **Rule:** [Frontmatter at a glance](../../../skills/taskalisk/SKILL.md#frontmatter-at-a-glance), `.size_hours`, of the skill; see [Report the plan at its true size](../../../skills/taskalisk/WRITING-TASKS.md#report-the-plan-at-its-true-size).

An open task of the plan's graph has no `.size_hours`, so the plan's total
of estimates leaves it out. Only a task with a document is checked: an
opaque node has no frontmatter to hold the key, and a closed task or a
container draws no warning. A `.size_hours` that is not a valid size (rule
`format.L4`) counts as absent, as the graph records no size for it.

In a plan where `o/r#2` is open and its frontmatter has no `.size_hours`,
`o/r#2` receives `taskalisk.estimate-missing`.

To fix: estimate the task after splitting it ([Size](../../../skills/taskalisk/WRITING-TASKS.md#size))
and add `.size_hours`, a whole number of hours.

### `taskalisk.isolated-task`

**Severity:** warning. **Rule:** [Isolated nodes](../../../skills/taskalisk/SKILL.md#core-doctrine), Core Doctrine 4 of the skill.

An open node of the plan's graph has no edge in or out: no open task is
blocked by it, and it is blocked by no open node. Edges are those between
open nodes, so a task whose prerequisites have all closed counts as isolated,
as the Python compiler's `isolated_open_nodes` metric counts it. A plan with
fewer than two open nodes draws no warning: a single task has nothing to be
joined to.

In a plan where `o/r#2` is blocked by `o/r#1` and `o/r#3` names no
prerequisite and is named by none, `o/r#3` receives `taskalisk.isolated-task`.

To fix: read the task's body, review follow-ups and unmerged branches for a
real prerequisite or dependent, and propose the edge. Many isolated tasks
mean the dependencies have not been recorded yet, not that the work is
independent. A task that is truly independent can keep the warning.

### `taskalisk.redundant-edge`

**Severity:** warning. **Rule:** [Transitive reduction](../../../skills/taskalisk/SKILL.md#core-doctrine), Core Doctrine 4 of the skill.

An edge of the plan's graph is redundant: the transitive reduction (profile
rule [G5](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#5-the-graph))
removes it, because a longer path of `.blocked_by` edges between open nodes
already orders the two issues. The warning's subject is the dependent, whose
`.blocked_by` declares the edge; it concerns the prerequisite. Its detail is
the node the edge is implied via: the first child of the prerequisite, in the
text order of references (so `o/r#10` comes before `o/r#2`), other than the
dependent, from which the dependent is reachable. The Python compiler reports
the same edge as `edge.redundant`, with the same `implied_via`.

In a plan where `o/r#2` is blocked by `o/r#1` and `o/r#3` by both, `o/r#3`
receives `taskalisk.redundant-edge` concerning `o/r#1`, implied via `o/r#2`.

To fix: nothing is required; the plan already ignores the edge. Keep it as
evidence, or remove `o/r#1` from `o/r#3`'s `.blocked_by` if it adds nothing.

### `taskalisk.small-container`

**Severity:** warning. **Rule:** [Containers](../../../skills/taskalisk/SKILL.md#core-doctrine), Core Doctrine 2 of the skill.

An open container's `.children` names fewer than two distinct issues: none, or
one.
A container exists to group the tasks a split produced, so with one child or
none it groups nothing. A reference to the container itself is not counted,
and a child named twice counts once. A closed container, read because an
open document names it, draws no warning: its grouping is finished.

In a plan where `o/r#9` is a container with `.children: [o/r#1]`, `o/r#9`
receives `taskalisk.small-container`.

To fix: add the missing children to `.children`, or, if the container groups
only one task, drop the container and keep the task.

### `taskalisk.edge-density`

**Severity:** warning. **Rule:** [Edge density](../../../skills/taskalisk/SKILL.md#core-doctrine), Core Doctrine 4 of the skill.

A plan warning, not a finding: it concerns the plan as a whole and has no
subject. The plan's edge density is outside the band the skill states,
`0.01` to `0.50`, both ends included. The density is the number of edges of
the reduced graph (its edges less those the reduction removes, profile rule
[G5](../../../tests/fixtures/issue-dag/profiles/issue-dag-planning-2.md#5-the-graph))
over the number of pairs of open nodes, `n(n-1)/2`, rounded to four decimal
places on its exact decimal value, ties to even, as the Python compiler
computes `edge_density`: 63 edges over 64 open nodes, exactly `0.03125`, is
`0.0312`. The renderer's `edge_density` metric is the same function. A plan with one open
node or none has no pairs and draws no warning. The warning's detail gives
the reduced edges, the open nodes, the density and the band.

Fifteen open tasks with no edges have density `0`, below the band. A chain
of three tasks has two edges over three pairs, `0.6667`, above it. Four tasks
with one edge, `0.1667`, are inside.

To fix: below the band, look for prerequisites that are real but
unrecorded, and propose the edges; many isolated tasks mean the dependencies
have not been recorded, not that the work is independent. Above it, the plan
is close to a single chain: check whether some edges are not true
prerequisites. A small plan can be outside the band for good reason.

### `taskalisk.untrusted-author`

**Severity:** warning. **Rule:** [AD8](../../../tests/fixtures/issue-dag/profiles/admission.md#4-decisions), step 1, of the admission policy `taskalisk/threat-model`.

A trust warning: the issue's author is not trusted in its repository, so the
trust gate did not admit the issue (threat model C1). The issue is no node: a
trusted issue that names it waits on it as an opaque blocker, and nothing of
its body is read. The finding names the issue, the author's login as recorded
(none for a deleted account), and the step of
[AD5](../../../tests/fixtures/issue-dag/profiles/admission.md#3-judging-one-actor)
that did not trust it: `AD5.1` a deleted account, `AD5.3` a bot not on the
allowlist, `AD5.6` an author association other than `OWNER`, `MEMBER` or
`COLLABORATOR`, `AD5.7` a permission below `write` or none. Its message is
fixed text; it never carries the title or the body.

In case `d6-not-admitted-prerequisite`, `mallory` (association `NONE`) wrote
`o/r#2`, which `o/r#1` waits on: `o/r#2` receives
`taskalisk.untrusted-author`, login `mallory`, rule `AD5.6`.

To fix: if the author should plan work here, give them `write` on the
repository, or name them with `--trust <login>`; otherwise leave the issue
out, and have a trusted person file the work.

### `taskalisk.untrusted-editor`

**Severity:** warning. **Rule:** [AD8](../../../tests/fixtures/issue-dag/profiles/admission.md#4-decisions), step 3, of the admission policy `taskalisk/threat-model`.

A trust warning: the issue's author is trusted, but someone else who edited
its body is not, so the trust gate did not admit the issue (threat model C1,
T02). Each distinct editor who is not trusted gets one finding, in the order
of the edit history, with the editor's login and the step of
[AD5](../../../tests/fixtures/issue-dag/profiles/admission.md#3-judging-one-actor)
that did not trust them. An editor who is the author, or who edited before,
is not judged again. The issue is no node, as for an untrusted author.

In case `trust-untrusted-editor`, `mallory`, no collaborator, edited the
owner's `flyingrobots/geordi#1`: it receives `taskalisk.untrusted-editor`,
login `mallory`, rule `AD5.7`.

To fix: read the edit history. Editing the body again does not help: every
editor in the history is judged, so the untrusted edit still keeps the issue
out. If the content is sound, have a trusted person file it again as a fresh
issue, close this one with a pointer to it, and move any edges that named
it. If the editor should be trusted, grant `write` or name them with
`--trust`.

### `taskalisk.untrusted-pull-request`

**Severity:** warning. **Rule:** [AD9](../../../tests/fixtures/issue-dag/profiles/admission.md#4-decisions) of the admission policy `taskalisk/threat-model`.

A trust warning: an open pull request of the home repository closes an issue
but is not admitted, so it has no effect on the status of what it closes
(threat model C4). Its subject is the pull request's own address. Its rule is
`AD9` when its head is not a branch of the home repository (a fork, or not
observed), in which case its author is not judged; otherwise the step of
[AD5](../../../tests/fixtures/issue-dag/profiles/admission.md#3-judging-one-actor)
that did not trust its author. The login is its author's either way.

In case `trust-fork-pull-request`, `mallory`'s pull request 7 from a fork
closes `flyingrobots/geordi#2`: `flyingrobots/geordi#7` receives
`taskalisk.untrusted-pull-request`, login `mallory`, rule `AD9`.

To fix: nothing, if the pull request is not ours to count. Otherwise have a
trusted person open it from a branch of the home repository.

### `taskalisk.relationship-drift`

**Severity:** warning. **Rule:** [Native GitHub relationships](../output/README.md#native-github-relationships).

An opt-in `doctor --relationships` finding for a link that appears only in
validated frontmatter or only in the visible GitHub list. The subject owns the
link and `concerns` names the other issue. `detail.kind` is `blocked_by` or
`sub_issues`, and `detail.side` names the side where the link exists.

For example, if `o/r#10` declares `.blocked_by: [o/r#11]` and GitHub lists only
`o/r#12`, doctor reports two warnings for `o/r#10`. One names `o/r#11` on the
`frontmatter` side and one names `o/r#12` on the `github` side.

To fix: check the intended dependency or membership. Propose and approve
any tracker edit before applying it. Planning continues to use frontmatter.

### `taskalisk.parked-without-work`

**Severity:** warning. **Rule:** [Deliberately held tasks](../output/README.md#deliberately-held-tasks).

A `taskalisk parked` warning for an open task that declares `.status: parked`
but shows no started work. The format defines parked as started and
stopped, yet the command found no branch of the home checkout, local or
remote-tracking, whose name contains the issue number with no digit on either
side, and no admitted pull request that closes it. A parked task
scores +500 in the default ranking, so an idea parked without ever being
started can outrank real work. The warning applies only to a task in the
home repository, because branch discovery reads that checkout alone.

For example, `o/r#2` declares `.status: parked`, the only branch is
`task-228`, which does not count for issue 2, and no pull request closes it: `taskalisk parked` lists `o/r#2`
and reports `taskalisk.parked-without-work` with subject `o/r#2`.

To fix: if the work was never started, propose removing `.status: parked`
or replacing it with a version-three `.deferred` reason. If it was started,
push or restore its branch, or link its draft pull request.

### `taskalisk.estimate-too-large`

**Severity:** warning. **Rule:** [Size](../../../skills/taskalisk/WRITING-TASKS.md#size) with a [project estimate limit](../output/README.md#project-estimate-limits).

An open task's `.size_hours` meets or exceeds the exclusive limit supplied to `doctor --require-size-below HOURS`. For example, eight hours triggers this warning at a limit of eight. The `taskalisk.doctor.issue` line uses schema 1.5.0 and reports the estimate in `detail.size_hours` and the limit in `detail.exclusive_limit_hours`.

Check the estimate and scope. If the estimate is accurate, split the work into independently deliverable tasks that each fit below the limit.
