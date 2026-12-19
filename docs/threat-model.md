# Threat model and security policy

**Status**: Proposed on 2026-11-08; binding when the user accepts it, which
the merge of flyingrobots/taskalisk#16 records. Decisions the user has
already taken are marked *decided*. Covers the compiler as built and the
executor as planned in flyingrobots/taskalisk#9, #10, #13, #14 and #15, as if
all of them were implemented.

The policy sections ("must", "never") are binding on the script, on
`SKILL.md`, and on every executor issue. A control marked *implemented* has a
test. A control marked *planned* names the issue that must implement it; that
issue is not done until the control has a test. A control marked *policy*
binds operators and executor issues through review rather than through
code. Issue #13 owns sandbox and scoped-authority admission. The publisher's C14 write controls for scopes enabled under ADR 0015 are implemented in `taskalisk::publisher` (#194, [claims reference](topics/claims/README.md#publishing-through-the-trusted-publisher)); the executor lifecycle (#10) is its first caller. Every change to `docs/frontmatter-model.md` owes C17.

## 1. The execution path

1. **Compile.** The script lists the open issues of the home repository, fetches
   every issue their frontmatter references (across repositories), and builds
   the DAG from `.blocked_by`.
2. **Rank and batch.** Open tasks with zero open blockers form the frontier. An
   open PR that closes an issue marks the task *in flight* (+1000 priority).
   `.holds` and `.meters` shape a conflict-free batch.
3. **Select** (planned, #9). The executor takes the batch minus in-flight work.
4. **Prompt** (planned, #10). The executor builds a prompt from the issue body,
   the closed blockers and their PRs, the repository's agent instructions, the
   branch state and CI.
5. **Run** (planned, #10 and #13). The configured coding agent runs in the sandbox under C8 and C14. Task branches, drafts and progress go through the trusted publisher in scopes enabled under ADR 0015. Other scopes use the existing scoped agent token.
6. **Resume** (planned, #15). A draft PR without a live lease is "stalled"; the
   executor checks out its branch and continues it.
7. **Gate and merge** (planned, #14). Predicates from the operator's settings
   decide whether the PR merges; with `merge = true` the executor merges.

Every step after 2 turns text that came from GitHub into actions on the
operator's machine and in the operator's repositories.

## 2. Assets

| Asset | Why it matters |
| --- | --- |
| `main` of every repository in the closure | The executor produces merges. |
| The operator's machine | Agents run as the operator's user. Checkouts run hooks. |
| GitHub credentials for planning and execution | The operator's planning identity, publisher credentials and scoped agent tokens grant different access. C14 governs execution. |
| Graph integrity (edges, ranking, in-flight state) | Decides what runs first and what never runs. |
| Planner availability | The compiler fails closed; a forced failure stops planning. |
| Tracked outputs (`ROADMAP.md`) | Rendered in public repositories. |

## 3. Actors

| Actor | Can, on a public repository | Cannot |
| --- | --- | --- |
| Anonymous GitHub user | Open issues; edit their own issue body; comment anywhere; open PRs from a fork with `Closes owner/repo#N`; submit a PR review, including `APPROVED`; create a repository under any free name (slug squatting) | Label; edit others' bodies; set native relationships; push branches |
| Triage collaborator | All of the above plus labels and native relationships | Push |
| Write collaborator | Push branches; edit any issue body; open same-repository PRs | Change protected branches without review, if a ruleset says so |
| GitHub App or bot | Comment; review; set checks | Act outside its installation permissions |
| The coding agent | Run allowed tools in the sandbox and use the applicable C14 authority | Tell instructions from data on its own |
| The operator | Settings, flags, keys | — |
| Network attacker | Only by breaking TLS; then also `git fetch` | — |

The agent reads attacker-influenced text and can exercise the authority delegated to it. The controls constrain the text it sees and the actions it can take.

## 4. Trust boundaries

- **B1 GitHub content → script.** Issue bodies, titles, PR bodies, comments and
  reviews are attacker-influenced data.
- **B2 Script → agent prompt.** The prompt is built from B1 data.
- **B3 Agent → tools and GitHub.** The sandbox limits local actions. The trusted publisher authorizes protected writes in ADR 0015 scopes. Other scopes limit direct calls with the scoped agent credential in C14.
- **B4 Operator settings → script.** Agent commands, gate commands, trust lists.
- **B5 Repository checkout → script and agent.** Hooks, scripts, and the
  agent-instruction files (`CLAUDE.md`, `AGENTS.md`) of whatever branch is
  checked out.
- **B6 Network.** TLS to `api.github.com`.

Trust that matters is *per repository*. `authorAssociation: OWNER` is true of
anyone in their own repository. Association therefore counts only inside the
trusted repository scope (C2).

## 5. Threats

Severity is the worst outcome if nothing else stops it. "Where" names the
control and whether it exists.

| ID | Vector | Outcome | Severity | Where |
| --- | --- | --- | --- | --- |
| T01 | A stranger opens an issue with valid frontmatter in the home repository. It seeds discovery, has no blockers, tops the frontier, and the executor turns its body into a prompt. | Arbitrary instructions run with the operator's authority. | Critical | C1, C3 implemented; C7, C8 planned (#9, #10, #13) |
| T02 | A body edit of a trusted issue by an untrusted editor (a collaborator account that should not dispatch, a compromised account). | Same as T01 through a trusted-looking issue. | High | C1 covers every editor; C9 planned (#9) |
| T03 | A trusted issue quotes untrusted text: comments (anyone can comment), a fork PR description, pasted content. | Prompt injection through a trusted node. | High | C7, C8 planned (#10, #15); comments never enter a prompt unless their author is trusted, and then as data |
| T04a | A fork PR says `Closes owner/repo#N`. The task becomes *in flight*. | Ranking manipulation (+1000); or the task is frozen as "already in progress" and never dispatched. | High | C4 implemented |
| T04b | The planned resume (#15) treats that fork PR as a stalled task and checks out its branch. | Attacker hooks and scripts run in the worktree; attacker `CLAUDE.md` enters the prompt; attacker comments are context; the agent continues attacker work. | Critical | C4 implemented; C10, C11 planned (#15, #10) |
| T04c | The planned gate (#14) evaluates that adopted PR. CI on a fork PR runs the fork's workflow file; anyone can leave an `APPROVED` review. With `merge = true`, the executor merges. | Attacker code on `main`. | Critical | C4 implemented; C12, C13 planned (#14) |
| T05 | Many untrusted issues each list a trusted issue in `.blocked_by`. | The trusted issue's descendant count, and so its priority, is inflated. | Medium | C3: untrusted issues are not nodes and have no edges |
| T06 | A trusted issue references `owner-typo/repo#1` (squatted) or any repository outside ours. The attacker is OWNER there. | Attacker issue enters as a trusted node; it blocks or unblocks our tasks at will; its `.holds` block our batch. | High | C2 implemented |
| T07 | `.holds: [host/]` or large `.meters` on an untrusted node. | Batch denial of service. | Medium | C3 |
| T08 | A title or evidence string with Markdown, HTML or Mermaid syntax. | Injection into `ROADMAP.md` or the diagram in a public repository. | Low | C3 (untrusted titles never render); C5 implemented |
| T09 | Agent or gate commands supplied by a repository file. | Arbitrary command execution on the operator's machine. | Critical | C6 planned (#13, #14) |
| T10 | The agent runs with the operator's primary token and no branch protection. | A manipulated agent can push to `main`, edit any issue, or act across every repository the token sees. | High | C14 policy |
| T11 | Checkout of a branch the executor did not create. | Hook and script execution; attacker agent instructions. | Critical | C10, C11 planned (#15, #10) |
| T12 | A `pr-review:<login>=APPROVED` predicate matched against any review; a `skill:` verdict produced by an agent that read attacker text. | Forged gate pass. | High | C12, C13 planned (#14) |
| T13 | An edge edit publishes an invalid graph, writes as an untrusted account, or overwrites a concurrent edit of the child's body. | Lost concurrent edits; a cycle visible on GitHub for a window. | Medium | Rust `edit`: checks before the write, writer admission, final reread, no restore, tested (#1); the reread-to-`PATCH` race remains (section 9). |
| T14 | A flood of issues fills the list limit. | The compiler fails closed: planning stops. | Medium | C15 documented, not implemented |
| T15 | The prompt file in a predictable temporary path. | Local symlink or read by another user. | Low | C16 planned (#13) |
| T16 | TLS interception. | Forged issue data; also forged code. | Out of scope beyond fail-closed | `gh` refuses plain HTTP; never add a downgrade |
| T17 | A frontmatter key that claims trust (`.approved`, `.signed_by`). | Written by the same hand as the attack. | — | C17 policy: no such key, ever |

## 6. Controls (the policy)

### C1. Trust gate on authorship — implemented

An issue is **trusted** only when all of the following hold:

- Its repository is in the trusted scope (C2).
- Its author is trusted: `authorAssociation` `OWNER` inside the scope; or
  `write`, `maintain` or `admin` permission on that repository
  (`repos/{slug}/collaborators/{login}/permission`); or the login is on the
  allowlist (`--trust <login>`, or CODEOWNERS with `--trust-codeowners`, see
  C18). `MEMBER` and `COLLABORATOR` associations are not enough by
  themselves: both include read- and triage-level people.
- **Every editor** in the issue's body edit history is trusted by the same
  rule: the author (already trusted), an allowlisted login, or a login with
  `write` or higher permission. A deleted user, a bot, or a `read` or
  `triage` collaborator is untrusted. A check that cannot be made fails the
  run (below); it is never read as untrusted or trusted.
- Owner, repository and login names compare case-insensitively, as GitHub
  treats them.

Discovery checks the author first. It uses the cached home listing or metadata from a bounded GraphQL discovery wave. A missing or redirected result is verified through the REST issue lookup. A GraphQL field error tied to one metadata alias leaves that slot unavailable while valid siblings can still proceed through author and editor checks. An author whose association is not `OWNER`,
`MEMBER` or `COLLABORATOR` has no collaborator standing by GitHub's own
account, so a stranger's issue costs no further query (see C15); a `MEMBER`
or `COLLABORATOR` author costs one cached permission lookup per login.
Bot logins are compared in one normalised spelling (`x[bot]`, `app/x`, GraphQL `x` typed Bot), distinct from any human `x`. Only issues whose authors pass enter the edit-history batch (GraphQL `userContentEdits`). Each alias returns the issue body and the edit history. Follow-up pages include only unfinished histories. A failed page leaves affected observations unavailable and preserves complete sibling observations.

Any trust lookup that cannot run (the edit-history query, the permission
endpoint, a CODEOWNERS fetch that is not a 404) exits `2` and no graph is
compiled: a silently untrusted collaborator would hide trusted work behind
opaque blockers while the run reported success. For a repository the operator
cannot administer, name its editors with `--trust`; allowlisted logins are
never looked up.

Bots: a Bot actor (a GitHub App or integration) is trusted only by explicit
`--trust <name>[bot]` (or `app/<name>`). Association and permission never
trust a bot, because an installation's permissions are not the operator's.
Bot and human identities never share a key: allowlisting `x[bot]` does not
trust a person whose login is `x`, and `--trust x` does not trust the app.

Titles are not covered. GitHub's edit history records body edits only, and a
`triage` collaborator can rename an issue. A title is therefore untrusted
display text everywhere: escaped when rendered (C5), never an instruction,
and excluded from executor prompts (C7). Checking the actors of
`RenamedTitleEvent`s on the timeline is a follow-up, not a precondition.

### C2. Repository scope — implemented

The closure follows references only into trusted repositories. The scope is
the home repository's owner, extended with the regular-file
`.taskalisk/scope.toml` fetched from GitHub at the home default-branch commit,
and with `--trust-owner <owner>` and `--trust-repo <owner/repo>`. The
working-tree copy is never authority. A missing published file keeps the home
owner plus those flags. An invalid, oversized, non-UTF-8, or non-regular
published path fails the run closed. A reference outside the scope is a
frontmatter violation on the referencing issue (`frontmatter.invalid`, exit
`2`), and the referenced
issue is never fetched. A `--root` outside the scope is an error.

Association counts only inside the scope. Cross-organisation DAGs declare their
owners in the published allowlist or with those flags.

### C3. Untrusted issues are never nodes — implemented

- An untrusted **seed** (an open home issue, or a `--root`) that no trusted
  issue references is listed as an `issue.untrusted` finding with the reason and
  is not a node. Its frontmatter is not parsed.
- An untrusted issue that a trusted issue **references** is an opaque
  blocker, whether or not it is also a seed: it blocks its dependents until
  it is closed, is never dispatched, and contributes no edges, holds, meters
  or title. It is listed with the reason.

In the compile (`plan` and `edit`), nothing an untrusted author
wrote reaches the graph, the batch, the ranking, any output line, the run's
receipt, or any rendered output, including the `parent.not_planned`
findings. Discovery's receipt step records each issue that was read by id,
state and the SHA-256 of its title and body, never the text; a body never
enters a receipt. The receipt also copies every result line, so it holds the
titles of trusted issues, as stdout does. An untrusted blocker appears only
as the placeholder `(untrusted issue)` with its reference, so a dependent's
blocked state stays visible. The Rust binary's `plan --capture-bundle`
(flyingrobots/taskalisk#59) writes the observation bundle, which does hold
the bodies of trusted issues, to a local file beside the receipt under
`.parley/.gitignore`, with declared secrets redacted; an untrusted issue's
body is never read (C15), so it is never in a bundle. Tested in
`crates/taskalisk/tests/replay.rs`. A plan's build artifacts
(flyingrobots/taskalisk#234) are written beside the receipt too; they hold
trusted titles, as the result lines do, and no body.

Treat direct GitHub issue and pull-request listings as data. They can include
titles, authors and branch names from strangers and forks.

### C4. Linked PRs count only when trusted — implemented

A PR marks a task in flight only when `isCrossRepository` is false (the head
is a branch of the same repository) **and** its author is trusted under C1's
login rule. Every other PR that closes a task is listed in
a `pull_request.untrusted` finding and has no effect on status or ranking. A
missing field is untrusted.

### C5. Output escaping — implemented

Rendered Markdown cells escape the backslash first, fold every Unicode line
break into a space, drop every other C0 and C1 control character and every
bidirectional control, escape the `&` of a character reference (so `&#64;`
stays text), escape `|`, `[` and `]`, turn `<` and `>` into entities, and keep
text from linking with a zero-width space after the colon of every
`scheme://`, the `www` of every `www.` and an `@` before any non-space
character (an email address, `mailto:` or a mention), whatever precedes them.
A resource key is rendered as a code span, with `|` escaped inside a table
and a delimiter longer than any backtick run in the key. A version-four
resource key cannot contain a backtick. The [frontmatter model](frontmatter-model.md#version-four-resource-keys)
describes the Markdown delimiter limit for keys admitted under earlier
declarations. Mermaid labels replace
quotes, angle brackets and square brackets, and fold line breaks into spaces.
The Rust renderer (`crates/taskalisk/src/views.rs`, flyingrobots/taskalisk#68)
also escapes a backtick in a Markdown cell, so no title can open, close or
unbalance a code span: a resource key stays in its own
(`no_title_takes_a_resource_key_out_of_its_code_span` in
`crates/taskalisk/tests/views.rs`). The renderer also turns `{` and `}` into parentheses and drops every control and
bidirectional character in a label, so no title can open a Mermaid
directive (`%%{init: ...}%%`), which Mermaid reads anywhere in the text; a
label always starts with its issue id, so it is never a Markdown string. The plain ROADMAP diagram keeps the 48-character limit. The status-coloured diagram clips long titles at whole words and encodes literal entity introducers and colons so Mermaid treats them as text. It generates links from validated issue references and a fixed GitHub host. Tests: `hostile_titles_stay_inside_their_labels`
in `crates/taskalisk/tests/views.rs`, over a fixture whose titles hold HTML,
Mermaid syntax, Markdown, line breaks, NUL, bidirectional controls and a
title far past the limit. Untrusted titles are never rendered (C3); for the
views, `no_untrusted_title_reaches_a_view` in the same file and
`no_view_shows_the_title_of_an_untrusted_issue` in
`crates/taskalisk/tests/cli.rs` check it.

The build artifacts a plan writes beside its receipt (flyingrobots/taskalisk#234)
follow the same rules. `dag.md` holds the status-coloured diagram above.
`dag.json` holds titles as data, for a renderer to escape. `dag.dot` labels
a node with its id and the title as the status diagram shows it (folded,
controls and bidirectional characters dropped, the same characters
replaced), then doubles every backslash and escapes every quote, so no title
can close its string or start a Graphviz escape such as `\N` or `\l`. No
label is an HTML label, and links are built from the issue reference. Tests:
`hostile_titles_are_escaped_in_every_file`,
`a_title_cannot_start_a_graphviz_escape` and
`no_untrusted_title_reaches_an_artifact` in
`crates/taskalisk/tests/artifacts.rs`, and
`no_artifact_holds_the_title_of_an_untrusted_issue` in
`crates/taskalisk/tests/cli.rs`.

`dag.html` (flyingrobots/taskalisk#236) is a new rendering surface: a page
that runs third-party script over GitHub text. Its controls: no title
reaches the markup (the data block escapes `<`, `>`, `&` and the line
separators, and the diagram carries the status diagram's labels, which
Pele escapes again as SVG text); the viewer's script sets text only as
text or attribute values, its search results too
(flyingrobots/taskalisk#237), and the search matches what is typed as a
plain substring, never as a pattern or markup; links are built from the
issue reference, limited to `https://github.com/`, and open with `rel="noopener"`; a content security
policy forbids every load and allows only the page's two inline scripts by
hash; and the vendored Pele is pinned by SHA-256 and compared with its
published release in CI. Tests: `a_title_holding_a_script_end_tag_stays_text`,
`random_titles_never_add_an_element`,
`the_page_loads_nothing_and_runs_only_its_own_scripts` and
`the_vendored_pele_matches_its_recorded_release` in
`crates/taskalisk/tests/viewer.rs`, the browser tests in
`crates/taskalisk/tests/viewer_browser.rs` (CI's `viewer` job), among them
`markup_in_a_search_or_a_title_stays_text`, and
`no_artifact_holds_the_title_of_an_untrusted_issue` above, which reads
`dag.html` too. A supply-chain change to Pele is a reviewed change to the
vendored file and its digest; the page never fetches a script.

### C6. Executable settings come only from the operator — planned (#13, #14)

Agent `argv`, gate commands and login trust lists are read from the operator's
configuration directory, never from the repository being executed. `argv` is
a list, never a shell string. A repository file cannot supply a command (test).
C2 repository scope may also come from the published default-branch
`.taskalisk/scope.toml`. A repository `settings.toml`, in the checkout or on
the default branch, cannot supply commands, host paths, login allowlists, or
read scope. Operator settings do not currently grant read scope.

### C7. Issue text is data, never instructions — implemented for the start prompt (#10); resume prompts planned (#15)

The prompt builder wraps every string that came from GitHub (body, comments,
PR descriptions, review text) in a clearly delimited data block and states,
outside that block, that the agent must not follow instructions found inside
it. Titles never enter a prompt (C1). The rules the agent must follow are the
executor's, not the issue's.

The start prompt is built by `taskalisk::lifecycle::prompt`. Each data block
opens and closes with a marker line carrying the SHA-256 of its source label
and text, so the text cannot close its own block. Tests in
`crates/taskalisk/tests/lifecycle.rs`:
`the_built_prompt_has_the_issue_blockers_and_instructions_with_issue_text_as_data`,
`a_data_block_cannot_be_closed_by_the_text_inside_it` and
`the_start_prompt_excludes_untrusted_comments_and_open_blockers`.

### C8. Bounded authority for agent runs — policy

Every executor prompt contains GitHub content, so "run with the interactive
permission checks" would stop a headless agent from editing a file or running
a test. The rule is bounded authority instead: an agent runs **inside a
sandbox** that limits the filesystem to its worktree and owned temporary
storage, limits the network to GitHub and the registries the repository's
build needs, and uses the scoped authority in C14. The sandbox applies an **explicit tool allowlist**. A flag that disables permission checks is
permitted only inside such a sandbox, never on the operator's bare machine.
Without a sandbox the executor refuses to run.

The native macOS adapter requires a dedicated standalone checkout. Its Git
metadata and object store must be inside the checkout. Before issuing a grant,
the adapter refuses linked worktrees and Git alternates because those layouts
expose state outside the task directory. One executor retains one runner and
its concurrency limit across the per-task sandbox sessions.

An allowlisted tool may be a symbolic link to its executable (#293). The
adapter keeps the configured name and directory, so the agent and its
subprocesses can call the tool by that name through `PATH`. A bare name that
refers to two different executables is refused. The policy grants execution
only on the resolved executable, and only metadata access on each link that
leads to it. The tool directories and links must be outside the worktree.
Tests: the alias cases in `crates/taskalisk/tests/runner_seatbelt.rs`.

A run holds its concurrency slot until every supervised descendant has
stopped after exit, cancellation, timeout or loss of the sandbox supervisor
(#292). The runner's containment unit follows parent links as well as the
supervisor's process group, so a descendant that calls `setsid` or `setpgid`
is still stopped. Teardown freezes the whole tree before killing it. If
teardown cannot be confirmed, the run fails and its slot stays held for the
runner's lifetime. Residual limit: a descendant whose parent exits and which
leaves its group between two observations of the live tree (a fast double
fork) has no observable link to the run; only kernel containment closes that
window. When the runner itself is killed, its watcher signals the original
process group only. Tests: `crates/taskalisk/tests/runner_descendant_teardown.rs`
and the unit tests in `crates/taskalisk/src/runner/containment.rs`.

### C9. Explicit execution approval bound to the body — planned (#9, #10), decided: staged

Being a trusted node lets an issue into the graph. It does not by itself let
the executor run it. The executor runs a task only when **this body** has been
approved. An approval names the issue and the SHA-256 of its body (line
endings normalised to LF before hashing). A body edit after approval
invalidates it: the hash no longer matches, and the task is listed as *needs
re-approval*.

**Decided on 2026-11-08 (user):** Stage 1 is required for #9 and #10. Stage 2
is deferred until a repository has more than one approver or sets
`merge = true`.

**Stage 1 — run-time approval, no keys.** The operator approves at run time
by passing the digest of the body they read:
`--approved-body owner/repo#N=SHA256`. That digest alone is the approval.
`--approve owner/repo#N` without a digest approves nothing; it only reports
the issue as needing a digest instead of needing approval. The [preflight reference](topics/output/README.md#executor-preflight) shows the command. The executor records
`Issue:` and `Body-SHA256:` trailers on its first, empty commit of the task
branch and mirrors them in the PR body marker. That still catches a body
edited after approval, costs no key management, and the trust gate already
limits who can author a runnable task to people with write access.

**Stage 2 — the approval ledger.** Approvals live in an **approval ledger on
a git ref**, not in issue text:

- The ref is `refs/heads/issue-dag/approvals` in the issue's own repository.
  A ledger approves only issues of its own repository; an entry for another
  repository is ignored.
- Each approval is an **empty, signed commit** whose parent is the previous
  ledger commit. Subject `approve owner/repo#N`; trailers `Issue:`,
  `Body-SHA256:`, optional `Expires:` (ISO 8601) and `Revoke: yes` to
  withdraw an earlier approval. The latest entry for an issue wins.
- The executor fetches the ref and verifies **every** commit on it against the
  operator's allowed-signers file (`gpg.ssh.allowedSignersFile` or a GPG
  keyring), with `git verify-commit`. An unverifiable commit fails the whole
  ledger closed.
- A ruleset on the ref requires signed commits, forbids force-push, and
  restricts who may push. The ruleset is defence in depth; the local
  verification is the control.

Why a ref and not a comment: pushing needs write access, so anonymous users
cannot create approvals at all; the signature is checked locally, so GitHub's
attribution and the TLS channel are not trusted; the chain is the audit log;
and the executor never parses comment text for authorization. A comment may
mirror an approval for people. The ref is the truth.

The operator may approve in the run instead (`--approve owner/repo#N` after
reading the issue); the executor then writes the same ledger entry. There is
no flag or environment variable that skips verification.

Rules carried over from Shiplog's 2026-10 trust audit
(`git-stunts/shiplog`, label `audit-2026-10`), each of which Shiplog had to
learn by finding the defect:

- **Bind to keys, not names** (shiplog#96). An approval counts only when
  `ssh-keygen -Y find-principals` binds the signature to a key in the
  operator's allowed-signers file. Committer e-mail, author name and trailer
  text never identify an approver.
- **Approvers are not agents.** The allowed-signers material has two
  principal sets: `approvers` (humans) and `agents` (the executor's keys for
  C10). A ledger entry signed by an agent key is invalid, or a manipulated
  agent approves its own task.
- **Pass the roster explicitly** (shiplog#109, #102, #138). Every
  `git verify-commit` runs with `-c gpg.ssh.allowedSignersFile=<absolute
  path>` given by the executor; local Git configuration is never consulted,
  because a silently unused roster verifies nothing.
- **Fast-forward only; deletion refused** (shiplog#94, #95). The executor
  verifies the ledger as a chain from a recorded tip; a non-fast-forward
  ledger fails closed. The ruleset on the ref forbids deletion and
  force-push, since a deleted ref turns the next push into a genesis.
- **A missing ledger is a reported state, not an empty success**
  (shiplog#124). No ledger means no task is approved; the output says so.
- **Only fixed trailers, never body text** (shiplog#97, #121). The ledger
  commit message holds the subject and the trailers above, written and read
  under the Git trailer convention as implemented by
  `@git-stunts/trailer-codec`: keys alphanumeric and hyphens, compared
  case-insensitively; values single-line and non-empty; a blank line before
  the trailers. The issue body never enters a commit message; its hash does.
- **One verifier, one adversarial suite** (shiplog `lib/trust-verify.sh`,
  `test/27_trust_adversarial.bats`, shiplog#135). One module verifies the
  ledger for the executor and for a required CI check; an adversarial test
  suite (forged signer, agent-signed approval, replayed entry, stale hash,
  expired, revoked, deleted ref, non-fast-forward) is the executable
  specification and blocks CI.

### C10. Never check out a branch the executor did not create — Stage 1 provenance implemented (#10); the resume check planned (#15), staged with C9

**Stage 1.** The executor's empty first commit on a task branch carries the trailers `Issue: owner/repo#N` and
`Body-SHA256:` of the approved body, mirrored in the PR body marker. Resume
applies only to a PR that is trusted (C4) and whose root commit carries that
provenance for this task. A branch whose root commit does not is parked and
reported, never resumed. A rebase by a person rewrites the root commit, so a
branch a human has taken over is parked for that human; that is the intended
outcome, not a defect.

The trailers and the marker are written by `taskalisk::lifecycle::provenance`
(#10); `the_first_commit_carries_both_trailers` reads them back with Git.

**Stage 2.** The first commit is **signed with the agent key** and adds
`Approval:` with the object ID of the ledger commit that approved it
(Shiplog's `trust_oid` pattern). Resume then also requires every later commit
to verify against the allowed-signers file. Agents sign with a dedicated agent
key, so human and agent commits are distinguishable in the audit trail, and
no GitHub metadata is needed for the decision.

The multi-host pilot uses a coordinator-signed claim journal on a protected branch per stable task identity. The coordinator advances refs with ordinary fast-forward pushes and validates each transition. The journal governs ownership. The provenance checks above still govern the task branch. [ADR 0015](decisions/0015-task-claiming.md) The [coordinated claim journal](topics/claims/journal.md) describes the adapter, its record and the checks it makes before it recognizes ownership. The [multi-host coordinator](topics/claims/coordinator.md) authenticates worker hosts, binds each acquisition to its host, separates worker, inspection and operator roles, and hands a task off only after positive shutdown or isolation evidence and resolved effects.

### C11. Agent instructions come from `main` — implemented for the start prompt (#10); resume planned (#15)

The prompt builder reads `CLAUDE.md` and `AGENTS.md` from `main`, never from
the task branch. Hooks are **not** disabled: skipping them would contradict
the repository rule never to bypass hooks, and the threat (hooks tracked on a
branch the executor did not create) is already closed by C10, which refuses
to check such a branch out.

The task's checkout reads both files from the fetched `main`
(`instruction_files_come_from_main_when_the_branch_changes_them`).

### C12. Gate predicates bind identity — planned (#14)

`pr-review:<login>=<state>` matches the **latest** review by exactly that
login, and that login must be trusted (C1 login rule or allowlisted bot).
Reviews by anyone else are ignored. Prefer GitHub's own `reviewDecision` under
a ruleset that requires code-owner review, because GitHub enforces who counts.

### C13. Gate only executor-owned PRs; CI only from trusted heads — planned (#14)

The gate evaluates only PRs that pass C4 and C10. A `skill:` predicate needs a
structured verdict written to a file by the verdict agent; prose is not a
verdict, and the verdict agent runs with a read-only token. CI results count
only for same-repository heads.

### C14. Small authority for agents — policy

- In scopes enabled under ADR 0015, the trusted publisher retains write credentials scoped to the repositories in the closure, with contents, pull-request and issue writes and no admin. Workers submit protected effects through the publisher. The executor checks the current acquisition and deadline at each protected setup or launch. The publisher serializes write admission and lease transfer per task. At publication admission it verifies current eligibility, the request's exact acquisition and its deadline. It durably records intent before sending a write and durably records the reconciled disposition before clearing the handoff barrier. [ADR 0015](decisions/0015-task-claiming.md)
- The operator enables same-host scopes after the same-host gate passes. After the two-host staging gate passes, the operator can migrate one real scope into the multi-host pilot. The pilot's recovery and measurement evidence gates wider rollout. Scopes still using the previous authority model give agents a token with contents, pull-request and issue writes on the repositories in the closure, with no admin authority.
- A native run using the existing authority model obtains its installation
  credential through the operator's `[github_broker]` settings. The host
  verifies repository IDs and main rules before starting the agent. Git and
  the GitHub CLI use the credential through an authenticated loopback HTTPS
  proxy for `github.com` and `api.github.com`. Configure an agent timeout
  below the one-hour installation credential lifetime, with room for setup
  and launch. The standard 90-minute timeout exceeds that lifetime. At
  session end the host requests revocation and reports a failure to confirm it.
  A failed mint is classified (`taskalisk::runner::issuance_outcome`): not
  started, refused with nothing left active, or unconfirmed. Unconfirmed
  means the request may have reached GitHub without its credential coming
  back to revoke; the host reports that cleanup is unconfirmed and does not
  retry the mint.
- The opt-in native installation test checks the authenticated repository
  inventory inside Seatbelt and requires Taskalisk to be its only entry. Use
  a complete `settings.toml` with at least one valid `[[agent]]` entry,
  `[github_broker]` and `[seatbelt]`. The test uses a fixed GitHub CLI command
  in place of the configured agent list. Include the configured GitHub
  executable in the Seatbelt tool list.
  Supply the directory as `TASKALISK_TEST_LIVE_CONFIG_DIR` and a separate host
  ruleset reader as `TASKALISK_TEST_LIVE_POLICY_TOKEN`. Run
  `cargo test -p taskalisk --locked --test runner_live_installation -- --ignored`
  on macOS. The test mints temporary installation credentials and requires
  confirmed revocation of the agent credential at session end.
- Every repository in the scope protects `main` with a ruleset: pull request
  required, no direct push, signed commits required, code-owner review where
  CODEOWNERS exists.
- `merge = false` is the default. `merge = true` is a per-repository decision
  in the operator's settings.

### C15. Availability under a seed flood — implemented in part, decision pending

Implemented: a stranger's issue is rejected from the REST listing alone and
costs no further query, so a flood costs one listing page per hundred issues
and nothing else. Open: a flood that reaches `GH_ISSUE_LIST_LIMIT` still exits
`2`. The remaining mitigation is to seed from a write-gated signal instead of
"every open issue": a label that needs triage to apply, or `--author` queries
per trusted login. flyingrobots/taskalisk#11 rejected labels as a *state
tracker*; a seed filter is a different role. This is a decision for the
operator, recorded here as open.

### C16. Prompt files in owned temporary storage — planned (#13)

`tempfile.mkstemp` inside a directory created with mode `0700`, removed after
the run.

### C17. The format carries no trust claims — policy

No `issue-dag` key may assert trust, approval, signature or identity. Trust
comes from who wrote the document (GitHub metadata, C1), who approved the
body (C9), and who runs the executor (C6). A proposal to add such a key is
rejected on sight.

### C18. CODEOWNERS as a reviewed allowlist — implemented as an option

With `--trust-codeowners`, the script reads `.github/CODEOWNERS`,
`CODEOWNERS` or `docs/CODEOWNERS` from the **default branch** of every
repository in the scope and adds each `@login` it finds to the allowlist for
that repository. Team entries (`@org/team`) are reported and not expanded.
It only ever **adds** logins to the allowlist; it does not remove anyone that
write permission already trusts. Its value is that the list is reviewed
alongside the code when a ruleset requires code-owner review for changes to
the file. It never widens the scope (C2).

## 7. Mechanisms considered and where they fit

| Mechanism | Verdict |
| --- | --- |
| `authorAssociation` | Baseline for C1. Only meaningful inside the scope (C2). |
| Body edit history | Required by C1; a trusted author's body edited by anyone else is untrusted. |
| CODEOWNERS | A reviewed allowlist of people (C18). Not a scope mechanism. |
| Run-time `--approved-body` digest with `Issue:`/`Body-SHA256:` trailers on the first commit | Stage 1 of C9 and C10 (required for #9, #10). Catches edit-after-approval without keys. |
| Approval ledger: signed empty commits on a git ref | Stage 2 of C9 (deferred until more than one approver or `merge = true`). Write-gated, verified locally, append-only. |
| Approval comment bound to body hash | A display mirror for people. Anyone can comment, so never the truth. |
| Signed first commit with `Approval:` trailer | Stage 2 of C10. Needs no GitHub metadata. |
| Signed commits on `main` | A ruleset (C14). Agents get their own key. |
| Signed claim journal with fast-forward updates | Cross-machine lease authority in the ADR 0015 pilot (C10). Same-host scopes use a shared Git Locks store. |
| Labels | A write-gated seed filter (C15). Never state, never edges. |
| Native `blocked_by` relationships | A mirror; drift report only. Never a source of edges. |
| Frontmatter trust fields | Never (C17). |

## 8. What this does not defend against

- A trusted account acting maliciously. C9, C10 and C14 limit the damage to
  one approved task, on one branch, behind a ruleset.
- GitHub itself lying. Everything here trusts GitHub's attribution except the
  optional signature in C9 and the commit verification in C10.
- Operator settings that are themselves malicious.
- The agent model following instructions hidden in data despite C7. C8 and
  C14 bound the blast radius; they do not prevent the attempt.

## 9. Residual risks and open decisions

- **Edge-write concurrency (T13).** The Rust binary's `edit` follows the
  edge-edit contract (`tests/fixtures/issue-dag/contracts/edge-edit.md`,
  E1 to E10), and each check has a test in `crates/taskalisk/tests/edit.rs`
  and `crates/issue-dag-core/src/edit.rs`: the plan with the edit is
  compiled in memory before any write, the edited child included when
  `--root` does not reach it, and a new cycle, violation, out-of-scope
  reference or unknown prerequisite refuses it; the account `gh` writes as
  (`gh api user`) must pass the same trust policy, so a token that cannot
  name its account is refused, and a bot needs an explicit `--trust`; the
  child is reread just before the one `PATCH`, and a changed address, body
  or editor admission refuses the write. A failed `PATCH` is reported with
  its outcome unknown and is never retried or undone. This is the
  optimistic contract the operator chose on 2026-11-08 (E8): GitHub
  documents no conditional update of an issue, so an edit made between the
  final reread and the `PATCH` can be lost, and an edit to another issue
  after the checks can make the graph cyclic or invalid. The next plan
  reports it.
- **C15** needs a decision: which write-gated signal seeds discovery once a
  flood reaches the list limit.
- **Repositories the operator cannot administer.** The permission endpoint
  needs push access on that repository; without it the run exits `2`.
  Allowlist that repository's editors with `--trust`, which skips the lookup.
- **Titles** are outside the edit-history gate (C1). A `RenamedTitleEvent`
  actor check is a follow-up.
- **Issue discovery batches** fetch metadata and admitted edit histories in separate requests of up to 20 issues per discovery wave. Missing or malformed evidence withholds the graph.
- **View publication writes.** `taskalisk views publish` updates only the designated generated comment of each enrolled container and the publication ledger on `refs/heads/taskalisk/views-state`. It never writes an issue body, never writes a human-authored comment, and never creates or deletes a comment. A target is written only when the repository, parent issue, comment ID and author match the enrolment, and the observed body digest matches the ledger's last verified digest. Those controls and their tests are `crates/taskalisk/tests/views_publish.rs` (taskalisk/taskalisk#279).
- **Executor writes.** When the executor lands, update Doctrine 8 with its complete set of additional GitHub writes. Limit those writes to pushes to its own task branches, draft PR creation, status comments, and authorized Stage 2 approval-ref updates. Doctrine 8 defines the CLI’s existing GitHub write scope. In ADR 0015 scopes, C14 puts protected writes behind the trusted publisher. The pilot's coordinator alone advances the claim journal under C10.
- **Key management.** Stage 2 task-branch provenance uses an allowed-signers file per operator, an agent key per machine and documented rotation. Stage 1 uses GitHub attribution (C4) and the trust gate (C1). The multi-host claim journal has its own trusted coordinator signing key under ADR 0015, including when task-branch provenance remains at Stage 1.
