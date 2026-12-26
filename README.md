---
title: Taskalisk
summary: Compile GitHub issue frontmatter into a reduced precedence DAG, rank the open frontier, edit prerequisite edges, and install packaged Taskalisk skills.
type: reference
audience: engineers and coding agents planning and delivering work from GitHub issues
visibility: public
authors: [James Ross, Gemini 4 Carbon]
created: 2026-11-01T00:00:00Z
updated: 2026-12-19T12:11:00Z
related: [docs/frontmatter-model.md, docs/threat-model.md, docs/topics/output/README.md]
---

# Taskalisk

Taskalisk compiles GitHub issues into a transitively reduced precedence directed acyclic graph (DAG) from their `issue-dag/2` frontmatter ([frontmatter model reference](docs/frontmatter-model.md)), ranks the open frontier across repositories, and edits prerequisite edges in frontmatter. The planning skill lives in `skills/taskalisk/`, the frontier execution specification lives in `skills/taskalisk-execute/`, and the offline graph explorer lives in `skills/taskalisk-explorer/`. Install the skills packaged in a verified release archive rather than linking a working checkout. Release `v2.1.2` packages only `taskalisk/`. Because public repositories accept issues and fork pull requests from anyone, the compiler enforces the [threat model and binding security policy](docs/threat-model.md) on every run.

First-time readers can start with the [FAQ](docs/FAQ.md), which includes a typical first session and answers common setup, trust and scheduling questions.

## Build from source

Build the `taskalisk` binary from an approved source revision before running live planning commands (`gh` and `git` are required for live GitHub reads). Listing 1 compiles the release binary and prints the ranked frontier of this repository.

```sh
cargo build --release --locked -p taskalisk
target/release/taskalisk plan --repo . --human
```

_Listing 1. Compile the release binary and plan the `taskalisk/taskalisk` backlog. A live plan reads `.taskalisk/scope.toml` from GitHub at this repository's default-branch commit. This repository's published list names `flyingrobots/baker-street`. The working-tree copy is never authority. A missing published file keeps the home owner, and `--trust-owner` or `--trust-repo` can widen one run._

Run `cargo install --path crates/taskalisk --locked` from the source checkout to place `taskalisk` on `PATH` for the installed skill.

## Core commands

Every subcommand defaults to versioned [Parley](https://github.com/flyingrobots/parley) JSON Lines output and writes receipts under `.parley/receipts/`. Pass `--human` for prose output, and consult the [output contract reference](docs/topics/output/README.md) for schemas, flags, and exit statuses. Table 1 summarizes the primary entry points.

| Subcommand | Purpose | Offline replay or check |
| --- | --- | --- |
| `plan` | Compile and rank the backlog, propose a resource-aware batch, and optionally render a roadmap or Mermaid diagram | Pass `--capture-bundle` to save observations and the evaluation record, then replay with `plan --offline --from-bundle FILE` or `--from-record FILE` |
| `doctor` | Group validation and trust findings by issue (`--strict` promotes warnings to failures) | Pass `doctor --bundle FILE` to validate a captured observation bundle with network and Git reads disabled |
| `edit` | Validate and apply one prerequisite edit to a child issue's `.blocked_by`, then replan | Refuses cycles, untrusted targets, and concurrent body drift before writing |

_Table 1. Primary `taskalisk` subcommands and their offline verification modes. Every live run gates untrusted authors and body editors before admission._

Use `<subcommand> --help` to list the exact JSON Schemas and options declared by each command.

## Install a release

Release archives from `taskalisk/taskalisk` package `taskalisk/`. Archives published after `v2.1.2` also package `taskalisk-execute/`. Later archives also package `taskalisk-explorer/`. Each packaged folder includes its own `LICENSE`, `NOTICE`, and per-file `SHA256SUMS` (build and install the Rust binary from the same source tag so `taskalisk` is on `PATH`). Run the checksum verification in an empty staging directory as Listing 2 shows.

```sh
(
  set -eu
  VERSION="${VERSION:?set VERSION to the release tag, for example v2.1.2}"
  gh release download "$VERSION" --repo taskalisk/taskalisk --pattern "taskalisk-${VERSION}.zip" --pattern SHA256SUMS
  shasum -a 256 -c SHA256SUMS
  unzip "taskalisk-${VERSION}.zip" -d verified-skills
  (cd verified-skills/taskalisk && shasum -a 256 -c SHA256SUMS)
  if [ -d verified-skills/taskalisk-execute ]; then
    (cd verified-skills/taskalisk-execute && shasum -a 256 -c SHA256SUMS)
  fi
  if [ -d verified-skills/taskalisk-explorer ]; then
    (cd verified-skills/taskalisk-explorer && shasum -a 256 -c SHA256SUMS)
  fi
)
```

_Listing 2. Download and verify a release archive before installing. Replace `VERSION` with the release tag, including its leading `v`; the published archive is `taskalisk-` plus that tag. Archives through `v2.1.2` contain only `taskalisk/`, so the executor and explorer checksums run only when those directories are present._

After verification passes, move any existing copies aside and place each verified folder that the archive contains into your agent host's skills directory (or pass each directory to `sync-agents --skill`, adding `--force-skill` after saving local edits). For `v2.1.2`, install `verified-skills/taskalisk` and do not look for `taskalisk-execute` or `taskalisk-explorer`.

## Build a release archive

Maintainers can build and verify a deterministic skill release archive locally from any committed revision that tracks `SKILL.md`, `LICENSE`, and `NOTICE` in each packaged skill directory (revisions through `v2.1.2` package only `taskalisk/` and require the builder from their own tag). Listing 3 builds a local verification archive from `HEAD`.

```sh
python3 scripts/build_skill_release.py --version 0.0.0-local --out .runs/release-local
```

_Listing 3. Package tracked skill files at `HEAD` into a deterministic release archive under `.runs/release-local`._

For a new published release, pass its version without the leading `v` and use `--ref` to select its source commit or tag. The builder writes `taskalisk-v` followed by that version. To reproduce an existing release, use the builder from that release's tag.

The builder resolves symlinks under `skills/taskalisk/references/` and skill-level `LICENSE`/`NOTICE` links to their tracked repository targets, refuses links that leave the repository or point to untracked files, never overwrites an existing output directory, and produces identical archive bytes on checkouts with or without symlink support.

### Verify a local release candidate

Use the [candidate tool](scripts/release_candidate.py) with Python 3.11 or newer for the RFC 0021 TD07 packaging rehearsal. Keep the existing release workflow and download checks unchanged. This tool has no publishing step.

1. Freeze the target list independently of the binaries on hand. Supply one `--platform TARGET` and one `--binary TARGET=FILE` per target. Set `BIN` to a native Taskalisk executable and `SOURCES` to the verified `archives` directory from the [Cargo source package checks](docs/topics/source-packages/README.md). Use a fresh destination. This example covers one macOS target.
2. Build from a clean checkout with all inputs at the selected commit. Record the printed SHA-256 of the top-level `SHA256SUMS` separately from the candidate. The producer records the bytes supplied under each platform label. Run the corresponding consumer tests to check platform behavior and keep the build provenance.

```sh
python3 scripts/release_candidate.py build --version 0.1.0 --ref HEAD --platform aarch64-apple-darwin --binary "aarch64-apple-darwin=$BIN" --source-packages "$SOURCES" --out "$CANDIDATE"
```

3. Transfer the entire directory to a fresh private location. Keep it unchanged throughout verification and use. Set `RECEIVED` to that directory and `IDENTITY` to the digest obtained through the trusted separate channel. A co-shipped digest alone cannot establish identity.

```sh
python3 scripts/release_candidate.py verify "$RECEIVED" --sha256 "$IDENTITY"
```

4. Require exit 0 and compare the returned inventory with the intended revision, version and targets before extracting or running anything. It lists the combined archive, one ZIP per skill, executables under `bin/TARGET/` and the Cargo closure under `source/`. Top-level checksums cover each file including `inventory.json`, except the checksum file itself. They cover bytes only. Preserve executable permissions during transfer.

Run `python3 tests/verify_release_candidate.py aarch64-apple-darwin "$BIN" "$SOURCES"` to repeat the local rehearsal. It compares two builds, runs each transferred skill twice, then checks refusal after changing one member and after rewriting the transferred checksums.

## Test the workspace

The default verification suite runs completely offline against the pinned `issue-dag` conformance corpus, compatibility fixtures, `git` 2.36+, `jq`, and `python3` (`tests/fake_gh.py` and the vendored Parley validator).

### Offline formatting, lint, and test suites

Run the four commands in Listing 4 before opening or updating a pull request.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 -m unittest discover -s tests
```

_Listing 4. Offline formatting, lint, Rust integration, and Python tooling suites. Every check runs without network access._

The Mermaid CI job additionally parses every committed `.mmd` file in `tests/fixtures/render/views/` with the pinned Mermaid CLI and browser from the [test workflow](.github/workflows/test.yml) via `python3 scripts/check_mermaid.py --mmdc /path/to/mmdc` (see [ADR 0014 on parsing golden Mermaid diagrams in CI](docs/decisions/0014-parse-golden-mermaid-diagrams-in-ci.md)).

### Opt-in live and performance checks

An ignored read-only test compiles a live GitHub backlog with an authenticated `gh`, and separate release-profile tests enforce wall-clock bounds on large graphs in their own CI job so a loaded machine does not flake the default suite. Listing 5 runs the live backlog check against this checkout, and Listing 6 runs the release-mode performance bounds check.

```sh
TASKALISK_LIVE_CHECKOUT="$PWD" TASKALISK_LIVE_TRUST_OWNERS=flyingrobots cargo test --locked -p taskalisk --test live -- --ignored
```

_Listing 5. Compile the live `taskalisk/taskalisk` backlog and verify zero `issue.untrusted` findings. The published default-branch list already admits `flyingrobots/baker-street`. `TASKALISK_LIVE_TRUST_OWNERS` widens that run further._

```sh
cargo test --workspace --locked --release -- --list perf_ > perf-listed.log 2>&1
cargo test --workspace --locked --release -- --ignored perf_ 2>&1 | tee perf.log
python3 scripts/check_perf_tests.py perf-listed.log perf.log
```

_Listing 6. Execute every `perf_` wall-clock bound in release mode and verify none were skipped or failed._

The offline suite fails if any `perf_` test name and its `#[ignore = "wall-clock bound; ..."]` attribute disagree, ensuring every bound stays accounted for in CI.

## License

Taskalisk is licensed under Apache-2.0; see the [Apache License 2.0 text](LICENSE) and [repository attribution notice](NOTICE). The test-only Parley validator at `tests/vendor/parley/parley_emit.py` is also licensed under Apache-2.0 with its companion `parley_emit.LICENSE` and `parley_emit.NOTICE` files beside it.
