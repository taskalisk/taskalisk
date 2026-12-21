---
title: Contributing to Taskalisk
summary: How to pick frontier work, write tests first, format pull request changelog entries, cut releases, and pass the Taskalisk merge gate.
type: how-to
audience: contributors and maintainers opening or reviewing pull requests in taskalisk/taskalisk
visibility: public
authors: [James Ross, Gemini 4 Carbon]
created: 2026-11-01T00:00:00Z
updated: 2026-12-21T10:40:51Z
related: [AGENTS.md, GLOSSARY.md, docs/topics/output/README.md]
---

# Contributing

Taskalisk plans its own backlog, so human and agent contributions follow the same workflow rules. The [agent working instructions](AGENTS.md) give the full policy; this guide summarizes what every contributor needs to land a change cleanly.

## Before you start

Prepare a local release build and select an unblocked task from the compiled frontier before starting implementation:

1. Read the [planning and completion glossary](GLOSSARY.md) for how Taskalisk defines tasks, containers, milestones, workstreams, and completion evidence.
2. File any new issue from `.github/ISSUE_TEMPLATE/` so it carries `issue-dag/2` frontmatter, and set `.id` to `taskalisk/taskalisk#N` once GitHub assigns the issue number.
3. Build with `cargo build --release --locked -p taskalisk` and pick work from `target/release/taskalisk plan --repo . --human`. A live plan reads the default-branch `.taskalisk/scope.toml`, whose published list names `flyingrobots/baker-street`. `--trust-owner` or `--trust-repo` can widen one run.

Starting from the compiled frontier ensures prerequisites are satisfied before code is written.

## How a change lands

Every pull request moves from failing tests to verified implementation while keeping documentation, skill claims, and changelog metadata synchronized. Table 1 lists the requirements each pull request satisfies before merge.

| Requirement | What to do |
| --- | --- |
| Branch and pull request | Work on a branch and open a pull request stating `Closes taskalisk/taskalisk#N` (external contributors open it ready for review rather than as a draft). Never amend, rebase, or force-push a pushed branch, and never skip Git hooks. |
| Tests first | Write the tests first and observe them failing for the intended reason, then make them pass. Every compiler change requires a test, and a security control without a test is not implemented (`cargo test --workspace --locked` and `python3 -m unittest discover -s tests`). |
| Pull request changelog | Record user-visible changes in the pull request body's `## Changelog` section (`- Added: `, `- Changed: `, or `- Fixed: ` citing `taskalisk/taskalisk#N`, or `none`). Never edit `CHANGELOG.md` in an ordinary pull request. |
| Documentation and schemas | Update any documentation made untrue by the change in the same pull request (`skills/`, `docs/topics/`, and `skills/taskalisk/schemas/`). |
| Verified skill claims | Any sentence in a skill stating what the binary prints carries `<!-- claim: ID -->`, paired with a `skill_claim_ID` test (each `-` written `_`) under `crates/taskalisk/tests/`. A marked claim without that test fails the suite, which lists it as unverified. The suite does not detect an unmarked sentence, so a contributor marks every such claim by hand. |

_Table 1. Requirements for landing a pull request in `taskalisk/taskalisk`. Offline tests, CI workflows, or the merge gate enforce these rules. A contributor still marks every skill sentence that states what the binary prints, because the suite checks only the marked claims._

Keeping tests, skill claims, and documentation in the same pull request prevents contract drift on `main`.

## Changelog entries

Each pull request body carries a `## Changelog` section validated by CI on open and edit, while `CHANGELOG.md` stays untouched until release time so concurrent pull requests never conflict. Listing 1 shows a valid two-entry section, and Table 2 specifies the exact grammar shared by the CI check and the release generator.

```markdown
## Changelog

- Added: `taskalisk widgets` lists the widgets of a plan (taskalisk/taskalisk#290).
- Fixed: `taskalisk plan` keeps a title that contains a tab (taskalisk/taskalisk#291).
```

_Listing 1. Illustrative `## Changelog` section with two user-visible entries. Each line becomes one bullet under its tag in the next release section._

| Rule | Detail |
| --- | --- |
| Heading | A line `## Changelog`. Fenced code blocks and HTML comments (`<!-- -->`) are stripped first, so headings inside either do not count; two `## Changelog` sections are refused. |
| Extent | Runs from `## Changelog` to the next heading of any level or the end of the body; blank lines are ignored. |
| Entry | One line: `- `, an exact tag (`Added`, `Changed`, or `Fixed`), `: `, and the entry text. |
| Reference | Each entry cites at least one issue as `owner/repo#N` (for example `taskalisk/taskalisk#254`); a bare `#N` is refused. |
| `none` | Stands alone as the section's only line when a change has nothing user-visible to report. |

_Table 2. The `## Changelog` grammar enforced by `scripts/release_changelog.py check`. Any violation fails the check with a line-specific fix message._

Edit the pull request body directly whenever the Changelog check reports a grammar error; the check reruns automatically on body edits.

## Reproduce the portable CI checks

Run the [TP06 controls](docs/rfc/0022-portable-builds.md#tp06--exercise-required-checks) from a clean checkout with Git 2.23 or later and Python 3.9 or 3.13. The fixtures use local files and the repository’s pinned Parley validator. They need no package downloads or forge credentials.

Keep the pinned Parley validator’s LF line endings. Git can convert them to CRLF even in a clean checkout, which changes the digest and stops validation. For a fresh copy, run `git clone -c core.autocrlf=false --branch BRANCH REPOSITORY DIRECTORY` with the branch under test, its repository URL or local path and a new destination. Run Listing 2 from the new checkout root. This setting applies only to that clone.

The hosted Linux and Windows artifact jobs stage the pinned files directly from the index with conversion disabled. They do not depend on the working tree’s line endings.

```bash
git rev-parse HEAD
python3 -B -m unittest discover -s tests -p 'test_portable_*.py' -v
```

_Listing 2. Runnable offline checks. Expect 14 tests, no skips and exit status 0. Keep the revision and verbose results together for review._

The [source tests](tests/test_portable_source.py) create a clean Git checkout with two branches. Only the candidate changes the manifest. The diff must start at their common ancestor and contain only that manifest. Missing Git, missing or unrelated history, a shallow checkout or the wrong head must stop review.

The [artifact tests](tests/test_portable_artifact.py) select [vendor-v1.schema.json](tests/fixtures/portable/vendor-v1.schema.json) explicitly. They reject a missing review reference, an extra field, a missing schema and a validator that fails its pin. A second schema rejects even the valid manifest to check that selection takes effect.

The [artifact job](.github/workflows/test.yml) stages only the fixtures, test harness and validator with its pin. It starts Python by absolute path with an empty tools directory on `PATH`. The tests expose a native executable under each forbidden name in turn. If a test fails, check the selected schema and validator bytes, restore complete history in the test repository or remove development tools from the isolated search path. Leave your normal development environment intact.

## Releases

A maintainer cuts a release by dispatching `.github/workflows/release.yml` with the version `X.Y.Z`. The workflow inspects first-parent merges on `main` since the latest `v*` tag, fetches each pull request body once over the GitHub REST API, and formats a new `## X.Y.Z - DATE` section in merge order (newest first, crediting non-collaborator authors with `Contributed by @login.` and dropping any pull request paired with a `Reverts owner/repo#N` revert in the same range, including pre-transfer `Reverts flyingrobots/taskalisk#N` markers). It commits the updated `CHANGELOG.md` to `release/vX.Y.Z` and opens a release pull request without pushing to `main`; because `GITHUB_TOKEN` opens that pull request, a maintainer with write access approves the `pull_request` workflow runs in the merge box before the normal merge gate runs (if `main` advances first, close the pull request, delete `release/vX.Y.Z`, and rerun the workflow). The release pull request merges through the merge gate, and a maintainer tags that merge commit `vX.Y.Z`. The next release reads first-parent merges since the latest `v*` tag, so an untagged release would be listed again.

If a merged pull request lacks a valid `## Changelog` section, the workflow stops and names the pull request so a maintainer can fix its body post-merge and rerun; pull requests merged before `flyingrobots/taskalisk#254` introduced the check are listed by number and title alongside the hand-written `## Unreleased` entries from that period, and `python3 scripts/release_changelog.py release --version X.Y.Z` previews the section without writing anything.

## Contribute from a fork

Contributors working from a fork run through the same checks with four platform behaviors to keep in mind. Table 3 summarizes how fork pull requests are handled.

| Topic | Behavior on fork pull requests |
| --- | --- |
| Workflow approval | GitHub Actions waits for a maintainer to approve workflow runs on a first-time contributor's pull request before checks appear. |
| Signed commits on `main` | `main` requires signed commits; if a branch's commits are unsigned, a maintainer squash-merges the pull request so GitHub signs the resulting commit. |
| Changelog check isolation | `.github/workflows/changelog.yml` reads only the pull request body from the event payload using `scripts/release_changelog.py` from `main`, requiring no secrets. |
| Planning trust gate | Taskalisk ignores fork pull requests when computing in-flight plan claims under the threat model; this affects backlog planning only, never contribution review. |

_Table 3. Platform and trust rules affecting pull requests opened from external forks. None require repository secrets on the fork._

Maintainers handle workflow approval, review receipts, and signed squash merges during review.

## The merge gate

A pull request merges only with a Baker Street `READY` review, zero unresolved review threads or open review requests, and green CI. Maintainers run the fresh-context review and post the reviewer's verbatim decision on the pull request as a `taskalisk.review_receipt` comment for the exact head SHA (defined in the [review receipts output reference](docs/topics/output/README.md#review-receipts)); a prose-only verdict never satisfies the gate. `taskalisk gate` and `taskalisk admit` report all three checks at the candidate head, and the merge records them.

## License

By contributing to Taskalisk, you agree that your contribution is licensed under the [Apache License 2.0 text](LICENSE).
