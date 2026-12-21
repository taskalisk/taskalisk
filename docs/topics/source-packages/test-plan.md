# Source package test plan

RFC 0021 TD06 requires an actual Cargo source package installation outside the workspace with generated inputs available and an independently observed refusal when the embedded contract index is missing.

| ID | Requirement | Fixture | Oracle | Status | Test |
| --- | --- | --- | --- | --- | --- |
| TD06-01 | Install exact packaged source closure | Cargo-created archives, independently transferred and verified registry inputs, fresh consumer outside workspace | `cargo install --locked --offline` exits 0, installed catalog exposes the behavioral vector | planned | `PublishedInputs.test_exact_packaged_inputs_install_and_refuse_missing_index` |
| TD06-02 | Missing embedded contract index prevents build | Independent extraction of the exact Taskalisk archive, omit index | Cargo install fails specifically because index is missing | planned | `PublishedInputs.test_exact_packaged_inputs_install_and_refuse_missing_index` |

_Table 1. The TD06 test exercises both the intact package and its controlled omission._

The test uses an explicitly provisioned private target and fresh evidence directory because the isolated consumer rebuilds the package closure.

Run the test offline with an explicitly provisioned Cargo cache, an isolated target, and a fresh output directory.

```sh
TASKALISK_PACKAGE_TEST_DIR="$SCRATCH/package-test" \
  CARGO_TARGET_DIR="$SCRATCH/target" CARGO_NET_OFFLINE=true \
  CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2 \
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0 \
  python3 tests/verify_source_packages.py
```

_Listing 1. Explicit TD06 integration test invocation._

The red checkpoint retains the observed unskipped Cargo failure and temporarily skips the integration test so the commit remains bisect-safe. The implementation must remove that skip.
