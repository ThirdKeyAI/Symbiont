# Symbiont Release Runbook

Last updated: 2026-12-21

## Pre-Release Checklist

### 1. Determine Version Scope

All crates in this workspace that had **source code changes** (not just Cargo.toml dependency bumps) since their last published version need a version bump.

Run `python3 scripts/publish-crates.py` to validate and list all publishable
workspace crates in dependency order. It includes optional dependencies and both
sandbox crates. `tests/e2e` remains unpublished. All local version references must
match the corresponding package version.

The 3.0.0 release updates `symbi`, `symbi-dsl`, `symbi-runtime`, `repl-core`,
`repl-cli`, `repl-lsp` and `symbi-shell`. The major version accounts for public
Rust API changes described in [migration guidance](outbound-capabilities.md#coverage-and-migration).
Unchanged helpers retain their published versions: `repl-proto`, `symbi-session`,
`symbi-sandbox-guest` and `symbi-sandbox-supervisor` at 2.0.1,
`symbi-channel-adapter` at 0.1.6, `symbi-approval-relay` at 0.1.1 and
`symbi-invis-strip` at 0.3.0. Previous tags and published packages remain immutable.

The 3.0.1 release updates the same seven crates to 3.0.1. It also publishes
`symbi-channel-adapter` 0.1.7 and `symbi-approval-relay` 0.1.2, because their
manifests moved to `axum` 0.8 and `jsonwebtoken` 12 after the versions on
crates.io were published. The other helpers keep their versions.

The 3.0.2 release updates the same seven crates to 3.0.2. Every helper keeps
its 3.0.1 version.

### 2. Check Published Versions vs Source

```bash
# Crates.io — check what's already published
cargo search symbi --limit 10
cargo search repl-core --limit 1
cargo search repl-proto --limit 1
cargo search repl-cli --limit 1
cargo search repl-lsp --limit 1

# npm (JS SDK is a separate repo)
npm view symbiont-sdk-js versions --json

# PyPI (Python SDK is a separate repo)
pip index versions symbiont-sdk

# AgentPin (separate repo)
cargo search agentpin --limit 3
npm view agentpin versions --json
pip index versions agentpin
```

### 3. Identify Changed Crates Since Last Tag

```bash
# List all files changed since last release
git diff v<LAST_TAG>..HEAD --name-only | sort

# Count changes per crate
for crate in dsl runtime channel-adapter repl-core repl-cli repl-lsp repl-proto; do
  echo "=== $crate ===" && git diff v<LAST_TAG>..HEAD --name-only -- crates/$crate/ | wc -l
done
echo "=== workspace root ===" && git diff v<LAST_TAG>..HEAD --name-only -- src/ Cargo.toml Dockerfile | wc -l
```

**Important**: A crate may already have been bumped during the development cycle (e.g., `symbi-runtime` was bumped to 1.0.1 mid-cycle and published). Check whether the *published* version on crates.io already includes the latest changes. If the source version matches crates.io but there are unpublished source changes, bump again.

## Bumping Versions

### 4. Update Cargo.toml Files

When bumping a crate, you must also update **all cross-crate references** to it:

| If you bump... | Also update references in... |
|----------------|------------------------------|
| `symbi-dsl` | `Cargo.toml` (root), `crates/runtime/Cargo.toml` |
| `symbi-runtime` | `Cargo.toml` (root), `crates/repl-core/Cargo.toml` |
| `repl-core` | `crates/repl-cli/Cargo.toml`, `crates/repl-lsp/Cargo.toml` |
| `repl-proto` | `crates/repl-cli/Cargo.toml` |

Find all references with:
```bash
grep -r 'CRATE_NAME.*version = "' crates/*/Cargo.toml Cargo.toml
```

### 5. Update Cargo.lock and Validate

```bash
cargo update --workspace
cargo clippy --workspace   # must pass with zero warnings
cargo test --workspace     # must pass
```

## Publishing

### 6. Commit, Push, Sync to GitHub

```bash
git add Cargo.lock Cargo.toml crates/*/Cargo.toml
git commit -m "Bump workspace crates to v<VERSION>"
git push origin main

# Sync to GitHub (triggers CI)
bash scripts/sync_oss_to_github.sh
```

### 7. Wait for CI

```bash
# Watch both workflows
gh run list --repo ThirdKeyAI/Symbiont --limit 4

# Or watch specific runs
gh run watch <RUN_ID> --repo ThirdKeyAI/Symbiont --exit-status
```

If a documentation or tooling-only commit does not trigger the Docker path
filter, dispatch `docker-build.yml` on `main`; manual container publication is
restricted to canonical main and still requires the exact-commit Test gate.

Record the intended full commit SHA on GitHub `main`. **Test** (including the
Windows CLI check), **Build and Push Docker Image** and **Documentation** must
pass for that commit. Then dispatch **Linux Landlock
release qualification** on `main`, verify that its `head_sha` is the recorded SHA,
and wait for success before tagging. If `main` moves, do not reuse evidence for a
different commit. The Linux job exercises the shipping binary on a disposable
host and retains public reports; missing host prerequisites fail the job.

Qualification includes the 19 broker cases, 11 lifecycle cases and five external
HTTP-effect cases, their independent evidence verifiers, and artifact-tampering
checks. Missing cases, an incorrect binary hash, or a failed verifier block the
release. The synthetic order receiver uses `198.18.0.1` on the disposable runner's
loopback interface; it never contacts a real business service.

```bash
gh workflow run landlock-release.yml --repo ThirdKeyAI/Symbiont --ref main
# Check the run's head SHA and final result, then validate both workflow results:
python3 scripts/require-release-checks.py --repository ThirdKeyAI/Symbiont --sha <FULL_SHA>
```

The gate requires `GH_TOKEN` or `GITHUB_TOKEN` with read access to Actions. Tag
publication, release assets, and release containers use a reusable gate and check
out that qualified SHA. A failed, cancelled, or unfinished latest run blocks
publication even when an earlier run passed. Main container builds require Test;
they do not trigger the manual Linux qualification on every commit.

Before publishing a new version, run all four release builds without creating a
tag or uploading release assets. After Test and Linux qualification pass for the
intended main commit:

```bash
gh workflow run release-binaries.yml --repo ThirdKeyAI/Symbiont --ref main \
  -f tag=v<VERSION> -f verify_only=true
```

Verify the run's source SHA and every matrix job's result. This mode uses the
planned tag only for archive names; it builds qualified main and skips signing,
release upload and Homebrew publication. Normal release publication still requires
an existing reviewed tag. A successful Linux build cannot substitute for the
Windows or macOS build result.

The Linux x86-64 publication job reruns these three evidence suites against the
exact binary it packages. Its evidence archive is named
`symbi-v<VERSION>-x86_64-unknown-linux-gnu-containment.tar.gz`; checksums and signing
cover it alongside the binaries. Packaging independently re-verifies the suite
inventories, signed journals and reconciliation receipts. A missing or failing
evidence artifact prevents the combined release upload. Other architectures are
built but are not qualified by this Linux x86-64 execution result.

That x86-64 binary is built on the pinned Ubuntu 22.04 runner and the workflow
rejects any artifact whose highest required glibc version exceeds 2.35. Keep the
runner pin and ABI ceiling aligned. A separate Ubuntu 24.04 job downloads the
publication archive and qualifies the extracted binary without rebuilding it.
This provides the required Landlock ABI and Python version; the Ubuntu 22.04
builder cannot run that qualification. A moving builder alias can create a binary
that passes containment on the build host but fails in the loader on a qualified
distribution before Symbiont starts.

The evidence-only publication directory contains public test artifacts. The full
qualification directory also contains private signing fixtures under
`private-actions/`; never publish that directory. Use
`scripts/package-containment-evidence.py` on an evidence-only result to select
the public archive. Do not substitute a previous binary's qualification or treat
a local lab run as proof that the hosted release workflow has passed.

### 8. Create GitHub Release

Gitea and GitHub have different histories because GitHub receives only the OSS
export. Create the public tag at the qualified **GitHub** commit; never push the
private source tag object to the public mirror. Check for an existing tag first
and verify its target instead of replacing it. Creating the public tag explicitly
also triggers versioned container publication.

```bash
gh api repos/ThirdKeyAI/Symbiont/git/refs \
  -f ref=refs/tags/v<VERSION> -f sha=<FULL_SHA>
gh release create v<VERSION> --repo ThirdKeyAI/Symbiont \
  --verify-tag \
  --title "Symbiont v<VERSION>" \
  --notes-file /path/to/release-notes.md
```

Prepare the notes file with the release overview, migration link, opt-in features
and changelog before this step. Published releases trigger crates.io and binary
publication automatically. Keep the tag fixed once publication begins.

### 9. Publish to crates.io (if needed)

The publish workflow derives the dependency order from Cargo metadata, including
`symbi-sandbox-guest` and `symbi-sandbox-supervisor` before `symbi-runtime`.

```bash
# Validation only: no registry requests or uploads.
python3 scripts/publish-crates.py
python3 scripts/test-release-tools.py

# Only as part of an authorized release, with CARGO_REGISTRY_TOKEN configured:
python3 scripts/publish-crates.py --publish
```

Registry checks use the exact package version, not search ranking or the newest
published version. A nonzero Cargo exit fails unless the registry confirms that
exact version now exists. Upload progress text cannot turn a failed upload green.

### 10. Verify publication and documentation

Wait for **Publish to crates.io**, **Release Binaries** (including the Homebrew
update), and the tag's **Build and Push Docker Image** run to succeed. Check their
source SHA, not just the workflow name. Publication is not complete merely because
the GitHub release page exists.

Use [release verification](release-verification.md) to check all four archive
checksums and signatures, the signed source record, and both container identities.
Check each crate's exact registry version, checksum and source provenance. The
Homebrew formula's three archive hashes must match the release manifest. Exercise
the downloaded native binary and the documented installer in a temporary home.

Update the English installation, migration and validation pages first, then their
translations. Build all six documentation sites and verify separate search indexes
as in `.github/workflows/docs.yml`. Update the release notes after asset upload if
needed. Documentation or installer fixes on main must not silently move an already
published tag or replace a published crate version.


## Lessons Learned

### Docker Build Cache Invalidation
The Dockerfile uses a dependency caching strategy with stub source files. The cleanup glob **must** include:
- `target/release/deps/symbi*` — direct matches
- `target/release/deps/libsymbi*` — Rust prefixes library artifacts with `lib`
- `target/release/.fingerprint/symbi*` — build fingerprints
- `target/release/symbi*` — built binaries

Missing any of these causes stale artifacts that fail the real build.

### Version Drift Between Published and Source
A crate version in `Cargo.toml` may match crates.io, but if there are source changes after the publish, the version must be bumped again. Always compare:
- The *published* version on crates.io
- The *source* version in Cargo.toml
- Whether there are *unpublished source changes* since the version was last set

### Cross-Crate Version References
Cargo workspace path dependencies with `version = "x.y.z"` are used for crates.io compatibility. When bumping any crate, grep for all references and update them too, or `cargo publish` will fail.

### OSS Sync Script
Validate the actual filtered working tree locally before a public sync:

```bash
bash scripts/sync_oss_to_github.sh --export-dir /absolute/new/oss-export
```

This mode has no network, Git commit, signing or push step. It exports only tracked
files and explicit public tooling. Stage new public files before validating them.
Private source trees, untracked artifacts, linked files and sensitive key names
are refused or excluded. The same filter runs in CI and in the actual sync.
A nonzero exit is a failure; cleanup no longer changes a successful status.

The Gitea `github-sync` environment must provide `GITHUB_SSH_KEY` and
`OSS_GPG_PRIVATE_KEY`, the unattended signing key for `7B0BF546C173D14B`.
The workflow imports it into a temporary private keyring and removes that keyring
afterward. Public crates publishing separately needs `CARGO_REGISTRY_TOKEN`.
Offline checks do not prove that these external credentials are configured.

### CI Must Pass Before Tagging
Wait for Test, Docker Build and the manual Linux Landlock release qualification
to succeed for the intended commit before creating its tag/release. A failed
workflow after tagging requires extra cleanup.
