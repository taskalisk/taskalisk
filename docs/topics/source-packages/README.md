---
title: Verify Cargo source packages
summary: Build the private Taskalisk crate closure and verify installation from the packaged inputs offline.
type: how-to
audience: release maintainers and contributors
visibility: public
authors: [Codex]
created: 2026-12-21T00:00:00Z
updated: 2026-12-21T00:00:00Z
related: [../../rfc/0021-skill-contracts.md, test-plan.md]
---

# Verify Cargo source packages

Use the source package verification procedure for RFC 0021 TD06 to demonstrate that the exact Cargo archives contain every required generated input and install outside the workspace. The scripts run entirely offline with a provisioned crates.io cache. Python 3.11 or later and Git are authoring prerequisites for the verification scripts. The isolated installation itself uses Cargo, Rust, platform build tools, and the declared package closure. It does not invoke Wesley or Python.

## Build and install the exact closure

Start at the root of an approved checkout with the required Wesley outputs committed. Set `SCRATCH` to a fresh directory outside the checkout and reserve space for two Cargo builds. Provision the pinned toolchain and the Cargo cache from the workspace lock before going offline.

The consumer uses a fresh home directory. Rustup proxies lose access to the original home’s toolchain settings there. Listing 1 selects the concrete Cargo and rustc executables while the checkout’s toolchain selection still applies. If both commands already point directly to installed executables, omit the Rustup block.

```bash
set -euo pipefail
: "${SCRATCH:?Set SCRATCH to a fresh directory outside the checkout}"

# Rustup block
export RUSTUP_AUTO_INSTALL=0
cargo_bin=$(rustup which cargo)
rustc_bin=$(rustup which rustc)
export PATH="${cargo_bin%/*}:${rustc_bin%/*}:$PATH"
test "$(command -v cargo)" = "$cargo_bin"
test "$(command -v rustc)" = "$rustc_bin"

TASKALISK_PACKAGE_TEST_DIR="$SCRATCH/package-test" \
  CARGO_TARGET_DIR="$SCRATCH/target" CARGO_NET_OFFLINE=true \
  CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2 \
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0 \
  python3 tests/verify_source_packages.py
```

_Listing 1. Build the archive closure, transfer it, install Taskalisk, execute the embedded replay fixture and exercise the contract index refusal controls._

The producer stages the exact tracked source and generated resource bytes, retaining Taskalisk's existing relative paths inside its package. The staging manifests give Cargo exact version requirements for the four local libraries and set `publish = true` solely in the isolated packaging workspace so Cargo can package and verify the closure. All five repository manifests retain `publish = false`. The staging workspace is used exclusively by `cargo package --workspace --locked --offline`; publication requires a separate release decision. No package is uploaded.

The verifier reconstructs a local Cargo registry using the four library archives and the crates.io archives and sparse index entries identified by the workspace lock. It verifies registry identity, archive SHA-256 and packaged lockfiles before invoking `cargo install --debug --locked --offline` for the exact extracted executable crate. The isolated Cargo home and fresh target are separate from the producer's target. The debug installation verifies source-package completeness with a smaller build budget. A registry-only install from public crates.io remains unestablished because the four first-party library packages are private; this procedure verifies the complete supplied archive closure instead.

## Inspect the evidence

The producer records the actual archive inventory and compares each packaged member with the staged source bytes. The `contract-index.json` inside Taskalisk's archive is a JSON array of two-string pairs containing the package-relative resource path and its lowercase SHA-256 digest. The staged build script enumerates five fixed contract resource roots and checks the exact path set and digest of each member, including generated schemas and Rust types, source SDL, fixtures, skill schemas and templates. The index records the bytes of existing Wesley outputs without regenerating them. A malformed index or any missing, duplicate, unexpected or changed input stops compilation.

| Evidence | Location within `package-test/` |
| --- | --- |
| Package archives and locked workspace dependency input | `archives/` |
| Checksums of those inputs | `archives/SHA256SUMS` |
| Actual Cargo package listings | `package-listing.json` |
| Positive install transcript | `consumer/installed.log` |
| Installed capability catalog and replay | `consumer/catalog.jsonl`, `consumer/replay.jsonl` |
| Negative install transcripts | `consumer/missing-index.log` and the other index control logs |

_Table 1. Evidence retained by the isolated verifier. Checksums establish byte consistency with the source closure supplied to the procedure. Candidate identity and release authorization belong to the release controller._

The command fails if any package or index control fails. See the [test plan](test-plan.md) for the expected results and the [RFC](../../rfc/0021-skill-contracts.md) for the distribution contract. Retain the evidence directory with the candidate revision. This is development and release-verification tooling, independent of the installed executable's runtime prerequisites.
