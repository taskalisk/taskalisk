# Development dependency sources

`scripts/check_dependency_sources.py` produces a JSON resolution report for a Cargo workspace and explicitly selected npm lock roots. It observes development inputs for review. It has no release, publication or vendor-approval authority.

## Run the report

Use Python 3.9 or later and a provisioned Cargo toolchain. The Cargo cache must contain the locked dependencies for every target. Run these commands from the repository root. The Rust workspace job provisions the locked Cargo cache and selects the directory of each tracked `package.json`. It prints counts by class, warns about rejected sources and fails on incomplete classification. Run the report locally to see individual entries. Existing license and release controls remain in force.

```bash
cargo fetch --locked
python3 scripts/check_dependency_sources.py --npm-project ui --npm-project ui/web --npm-project ui/proof
```

_Listing 1. Resolve the current workspace and inspect its three npm projects. Cache provisioning can use the network. The report itself invokes Cargo with `--locked --offline` and reads npm manifests and locks without installing packages._

Use `--root` to select another Cargo workspace and repeat `--npm-project` for its lock roots, relative to the workspace. Use `--filter-platform` with a target triple for a narrower Cargo observation. The report records the selected target. The default Cargo query covers all target conditions and enables all features.

Run the isolated positive and negative fixtures with `python3 -m unittest discover -s tests -p test_dependency_sources.py`. These fixtures require Cargo but need no registry cache or network access.

## Read the result

The report contains `report_version`, `cargo_resolution`, `cargo_platform`, `npm_projects`, `entries`, `incomplete` and `status`. Each source entry identifies its input, package or locked path, classification and location. Cargo edges also identify the declaring package, dependency kind and target expression. Locations for contained paths are relative to the actual workspace root after resolving links. Remote source URLs outside the public registries are omitted from the report.

| Classification | Observation |
| --- | --- |
| `workspace-path` | Local dependency whose real path is contained in the workspace. |
| `external-path` | Local input outside the workspace, including a resolved symlink escape. |
| `public-registry` | Cargo reports crates.io or an npm lock names the public npm registry. |
| `registry-selector` | npm declares a version, range, tag or alias that needs its corresponding lock resolution. |
| `bundled` | npm locks a bundled package whose containing tarball is identified as public-registry input. |
| `non-public-registry`, `git-source`, `remote-source` | A source outside the public registry classes. |
| `unverified` | The source could not be established, for example a missing path or symlink loop. |

_Table 1. Report classes describe observable source origins and containment._

Exit `0` means all inspected inputs fell into known development classes. Exit `1` identifies a rejected source, even if another observation is incomplete. Exit `2` means the selected observation is incomplete. The `incomplete` array records failed metadata queries, unsupported manifest or lock conditions, and missing direct npm resolutions. An incomplete Cargo metadata query can still produce declaration evidence. Rerun the recorded Cargo command separately to read Cargo's diagnostics.

## Coverage and limits

The Cargo queries cover workspace membership, inherited dependencies, resolved packages and dependency edges, including normal, development, build and target-specific edges. An effective external patch appears in the resolved graph even if its declaring dependency names crates.io. For local packages, the report checks the resolved manifest and every target entry point Cargo lists in `targets[].src_path`. A missing entry point leaves coverage incomplete. An entry point linked outside the workspace produces an external-path finding. The full query requires a locked graph and fails when cached inputs are missing.

When both locks exist, npm selects `npm-shrinkwrap.json` ahead of `package-lock.json`. The report inspects the selected file. If a required file points outside the workspace, the report rejects the path and marks the inspection incomplete without reading the file.

A local link can name a sibling with `../`. Resolve that path from the declaring project and compare its real location with the workspace root. A selected child without its own lock needs a matching package entry, matching dependency tables and a locked record for each required direct dependency. A child can use a dependency locked under its own directory or an ancestor package recorded in the same lock. A sibling’s `node_modules` directory and an ancestor directory without a package record cannot supply that dependency. A child with its own lock receives a separate inspection. An independent manifest without a lock leaves coverage incomplete.

For each selected npm lock root, the report checks matching root dependency tables and the presence of direct locked entries, classifies version 3 `packages` records and inspects dependency selectors. Explicitly optional peers need no locked entry. npm workspaces and overrides yield incomplete evidence. An npm lock inspection cannot prove its installation graph or validate all transitive selector resolutions. Installed `node_modules` and package contents are outside this check.

The report does not establish unused Cargo patches, registry source replacement, registry configuration or cache byte provenance, arbitrary paths read by build scripts, normalized published manifests, npm configuration, vendored input provenance, or license compliance. Those require separate evidence. No source classification changes the distribution policy or grants an exception.
