---
title: Release Subsystem Design
date: 2026-05-12
target_release: 0.6.0
desc: Version axes, tiered publish order, retry-safe multi-registry completion, and post-publish verification
blast_radius: release workflows; REQ-047..REQ-052; scripts/set-version.sh; .github/workflows/release.yml; dev/plans/ci-deferred.md
status: locked
---

# Release Design

This file owns release-gate mechanics: version axes, sibling-package
co-tagging, tiered publish order, registry-installed smoke verification, and
retry-safe completion of the multi-registry publish flow.

## Version axes (2026-05-12)

0.6.0 ships **two independent version axes**, not one global workspace
version:

- **Axis W (workspace).** Lockstep version for the runtime/binding/CLI
  surface: `fathomdb`, `fathomdb-cli`, `fathomdb-engine`,
  `fathomdb-query`, `fathomdb-schema`, `fathomdb-embedder`, plus the
  Python (`src/python/`) and TypeScript (`src/ts/`) binding packages.
- **Axis E (embedder-api).** Independent semver for
  `fathomdb-embedder-api` only. Tagged and published on every workspace
  release per REQ-048, but the embedder-api version bumps only when its
  trait surface changes.

Rationale: `fathomdb-embedder-api` is the semver-stable trait surface
per ADR-0.6.0-crate-topology (sibling-crate amendment) and
ADR-0.6.0-embedder-protocol. Lockstep-bumping it on every workspace
release would create false version churn for downstream embedder
consumers pinning the trait, and would break the version-skew-resolution
intent of REQ-047. Two axes preserve `fathomdb-embedder` /
`fathomdb-embedder-api` consumer ergonomics without giving up workspace
lockstep elsewhere.

Both axes share a single tag prefix (`v<axis-W-version>`) per release;
the embedder-api crate carries its independent `version` field in its
own `Cargo.toml`. Version-consistency checks (`set-version.sh
--check-files`) verify Axis W lockstep across all Axis-W manifests and
verify Axis E sits at its independently declared version.

## First-tag CUDA route bootstrap

GitHub cannot add a selected-workflow tag ref before that tag exists. For the
authorized first `v0.8.28`, `v0.8.29`, or `v0.8.30` push, explicitly set
`FATHOMDB_RELEASE_TAG_BOOTSTRAP` to that exact tag on the normal `git push`
command. Slice 20 qualifies the `v0.8.30` source guard. Slice 80 owns
production routing and separately authorized publication.
The unchanged pre-push hook runs the guard: bootstrap requires a confirmed
remote HTTP404 for that exact tag, the restricted selected GPU group allowing
`release.yml@refs/heads/main`, the exact environment tag policy and nonempty
required reviewers. It reports bootstrap readiness with GPU approval held.
After pushing, run `scripts/release/configure-tag-cuda-route.sh <tag>` (which
fresh-reads group 3 and its `selected_repositories`, patches the selected
workflow ref, restores `selected_repository_ids` via `PUT .../repositories`,
verifies repository attachment, and runs the normal marker-free tag guard)
**before** approving the required GPU environment. Before pushing any `v*` tag:

- Wait for cross-OS `ci.yml` on `main` to finish and run
  `bash scripts/check-low-core-concurrency.sh` locally so 2-core preemption
  races are caught before tagging.
- Confirm every newly introduced package passes the new-package pre-flight:
  crates.io crates must already exist (reserve `0.0.0-reserve` + yank if new)
  with OIDC Trusted Publishing bound to `release.yml`; PyPI projects need a
  Pending Publisher (`fathomadb/fathomdb`, workflow `release.yml`, environment
  `pypi`); any new cross-OS `upload-artifact-retry` paths must stage under
  workspace-relative forward-slash paths.
- Gate `jetson-tegra-cuda-evidence.yml` `publish_to_pages=true` on green
  `ci.yml` and `release.yml` `all-builds-passed` (use `publish_to_pages=false`
  if running Jetson early), and run
  `scripts/release/check-tegra-pages-route.sh <version> fathomadb/fathomdb <sha>`
  to prevent GitHub Pages `pages_build_version` same-SHA deduplication.

Default routing and hook checks stay active.

## Tiered publish order

The publish order is a strict topological sort of the workspace crate
dependency graph plus the two binding packages. Bounded exact-version polling
gates registry dependencies between tiers.

| Tier | Targets                                                      | Why                                                                                                                                                                 |
| ---- | ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| T1   | `fathomdb-embedder-api`                                      | Leaf. Axis E. Must publish first so every later crate can resolve it on crates.io.                                                                                  |
| T2   | `fathomdb-schema`                                            | Leaf (no in-workspace deps beyond external crates).                                                                                                                 |
| T3   | `fathomdb-query`                                             | Depends on `fathomdb-schema` (per ADR-0.6.0-crate-topology consequences) and `fathomdb-embedder-api` indirectly via retrieval glue.                                 |
| T4   | `fathomdb-embedder`                                          | Depends on `fathomdb-embedder-api` (T1). Publishes **before** `fathomdb-engine` because engine has a normal dependency on it. (Order corrected 0.7.2 PR-4: engine→embedder edge was added in the 0.7.1 embedder-undefer work; the old T4-engine/T5-embedder order made engine's publish fail to resolve `fathomdb-embedder`.) |
| T5   | `fathomdb-engine`                                            | Depends on T1+T2+T3+T4 (`fathomdb-embedder-api`, `fathomdb-schema`, `fathomdb-query`, `fathomdb-embedder`). Largest crate; publishes only after all its deps are resolvable on crates.io.                                                                      |
| T6   | `fathomdb`, `fathomdb-sdk`                                   | Facade and Rust application SDK. Both depend on `fathomdb-engine` (T5) and publish in the T6 job, facade first, using their configured trusted publishers. |
| T7   | `fathomdb-cli`                                               | Depends on `fathomdb` facade (T6) per ADR-0.6.0-crate-topology amendment 2026-05-11.                                                                                |
| T8   | Python wheel (`src/python/`); TypeScript package (`src/ts/`) | Both wrap `fathomdb-engine` directly (PyO3 / napi-rs); they can publish in parallel after T5 (engine) resolves on crates.io. PyPI / npm publishing is independent of T6..T7. |

Cross-ecosystem gate: every tier must succeed before the next tier
starts. `all-builds-passed` gates Tier T1 from starting until every
matrix build for the release has produced an artifact (no "publish T1
while the napi-rs prebuild is still red"). Cross-registry completion is covered
by the post-publish smoke step below: already-present immutable artifacts may
be validated and skipped, but no release is complete until every required
target has its public installed-package proof.

After each relevant publish tier, the workflow uses
`scripts/release/wait-for-crate-version.sh` to wait for the exact registry
version before dependent publication. Fixed sleeps are not registry proof.

## RC1 bootstrap publish (2026-05-18)

`cargo publish --dry-run` resolves every in-workspace sibling dep against
crates.io (path stripping happens before resolution), so the dry-run
gate cannot succeed for T2-T7 until the registry holds the prior tier's
crate at the matching version. Pre-0.6.0 the registry was empty for
all seven crates, so the first dry-run cascade had nowhere to resolve
from.

The 0.6.0 RC slot is split: `0.6.0-rc.1` is a one-time, operator-run
bootstrap publish that seeds crates.io with registry presence for
every axis-W crate plus axis-E `fathomdb-embedder-api`. The first
"real" RC tag is `0.6.0-rc.2`; rc.1 is consumed by the bootstrap.

- Bootstrap script: `scripts/release/publish-rc1-bootstrap.sh`
  (sequential `cargo publish` of T1-T7 at `0.6.0-rc.1` with 60s
  inter-tier sleeps; idempotent — skips crates already on the
  registry at that version).
- After bootstrap, every axis-W dispatch (`0.6.0-rc.2`, `…`, GA) uses
  `cargo publish --dry-run -p <crate>` as the dry-run gate; sibling
  resolution succeeds against the rc.1 state on crates.io.
- Axis-E (`fathomdb-embedder-api`) is held on axis-W lockstep through
  the RC1 bootstrap so a single sentinel-publish establishes
  registry presence for all eight crates at once. Axis-E
  independence resumes at/after 0.6.0 GA — embedder-api may then
  bump on its own cadence when the trait surface changes.

## Pre-tag procedure (2026-05-25)

`scripts/verify-release-gates.sh:74` enforces strict equality between
the tag's bare version and `Cargo.toml [workspace.package].version`.
Every release tag (RC or GA) requires a preceding **workspace-version
bump** on `main`. The canonical sequence for either kind of tag:

1. `bash scripts/set-version.sh --workspace <target>` — bumps
   `[workspace.package].version`, every Axis-W entry in
   `[workspace.dependencies]`, `pyproject.toml`, and `package.json`
   in lockstep. Skips Axis-E (`fathomdb-embedder-api/Cargo.toml`).
   Targets: `0.6.1-rc.1`, `0.6.1-rc.2`, …, `0.6.1` (GA).
2. `cargo update --workspace` — refresh `Cargo.lock` so the in-
   workspace path-dep entries pin to the new versions. The build
   step in `release.yml` does not pass `--locked` (L179), so a
   stale lockfile would silently regenerate during CI; refreshing
   here keeps the diff atomic with the bump commit.
3. `CHANGELOG.md` — add or rename the section heading to match the
   new workspace version (e.g. `## 0.6.1-rc.1 - 2026-05-25` or
   `## 0.6.1 - 2026-05-NN`). `verify-release-gates.sh:123` matches
   on this heading.
4. `bash scripts/release/local-dry-run.sh` — runs the validatable
   subset of `release.yml` on the developer host: gates preflight,
   Axis-E published-API drift guard, workspace build, leaf-crate
   package + dry-run publish. This is the primary debug loop; CI
   dry-run dispatch becomes a final confirmation.
5. Single commit on `main`: `chore(release): bump to <version>`.
6. Annotated tag at the bump commit: `git tag -a v<version>` and
   `git push origin v<version>`.

### Registry consumption check for `tegra-pool` (0.8.28 Slice 31)

Before a release that changes the fork pins (`cudarc-fathomdb`, the Candle
fork crates) or the `tegra-pool` wiring, run
`scripts/check-tegra-pool-registry-build.sh`. It builds a scratch downstream
consumer of a copy of `fathomdb-embedder` with `tegra-pool` and **no
`[patch]` table**, so every crate comes from crates.io
(`dev/adr/ADR-0.8.28-tegra-private-cuda-pool.md`, amendment of 2026-10-13).
Step (a), on any host with crates.io access, checks that `cudarc-fathomdb`
0.20.0, the three Candle fork crates 0.12.0 and `candle-kernels` 0.10.2
resolve from the registry and that no upstream `cudarc` 0.19.x or 0.20.x
does (ug-cuda's `cudarc` 0.17.8 is allowed; `--resolve-only` runs only this).
On the Jetson it then (b) builds and links the consumer, with `LIBRARY_PATH` naming the CUDA library directory
(registry `candle-kernels` links `libcudart` dynamically), and (c) runs the
copied `tegra_fragmented_va_cuda` test. crates.io consumers get a dynamic
`libcudart`; REQ-068's CPU-loadable guarantee covers only FathomDB-built
artifacts, which patch `candle-kernels` to the Candle fork. It is not part
of `scripts/agent-verify.sh`.

### Historical new-crate bootstrap

The application SDK's initial registry creation used a one-time API token.
The missing SDK trusted publisher caused the 0.8.28 API-token recovery. It is
now configured for `fathomadb/fathomdb`, workflow `release.yml`, owner ID
`315419477`, with no environment requirement, matching the release job. Live
OIDC-only run42750034084 verified that identity and a fresh token exchange;
all build and publication jobs were skipped. Subsequent SDK releases use OIDC.
A future new crate still needs registry creation before trusted publishing can
issue its first token. It must publish after its dependencies are available.

### Dependent-crate dry-run limitation (WF-FIX-2, 2026-05-25)

`cargo publish --dry-run --no-verify` for dependent crates
(`fathomdb-engine`, `fathomdb-embedder`, `fathomdb`, `fathomdb-sdk`, `fathomdb-cli`)
cannot succeed in either CI or local rehearsal. `--no-verify` skips
the verify (compile) step, **not** the package step. `cargo package`
rewrites path dependencies to versioned dependencies and resolves
them against the registry; the just-"published" sibling versions
aren't actually on crates.io during a dry-run, so the resolve fails
with `failed to select a version for the requirement
fathomdb-query = "^X.Y.Z"`.

This is the same limitation the `build-rust` job acknowledges by
packaging only leaf crates. `scripts/release/cargo-publish-if-new.sh`
short-circuits dependent crates in `--dry-run` mode with an "skipped"
diagnostic + exit 0; the real publish path is exercised by the actual
tag push. Manifest correctness for dependent crates is enforced at
real publish time inside `cargo publish`.

### Axis-E published-API drift guard (prevents the v0.8.9 partial publish)

`--no-verify` leaves one class of bug undetected until the real
publish: a mismatch against an **already-published, version-unchanged**
dependency. The `Embedder` trait
(`src/rust/crates/fathomdb-embedder-api`, Axis E) gained a defaulted
`embed_batch` method that `fathomdb-engine` started calling, but Axis E
was not bumped. The published `fathomdb-embedder-api@0.6.0` therefore
lacked the method, so the real `v0.8.9` publish failed at the engine
tier's verify-compile (`error[E0599]: no method named embed_batch`)
**after** schema/query/embedder had already uploaded immutably — a
partial publish. Recovery was an Axis-E bump `0.6.0 -> 0.6.1`.

`scripts/release/verify-embedder-api-no-drift.sh` closes this gap
without needing the unpublished workspace siblings: if the local
Axis-E version is already on crates.io, the local embedder-api source
surface must match the published crate at that version; otherwise it
fails pre-tag and tells the author to run `scripts/set-version.sh
--embedder-api <next>`. A not-yet-published Axis-E version passes (it
is verify-compiled for real at the T1 leaf publish). The guard runs in
the `verify-release` preflight job and as step 2 of
`scripts/release/local-dry-run.sh`; it is fail-closed (a missing tool
or registry error is a hard failure, never a silent skip). Offline
coverage: `scripts/tests/test_verify_embedder_api_no_drift.sh`.

### Idempotency contract (WF-FIX-1, 2026-05-25)

`scripts/release/cargo-publish-if-new.sh` queries crates.io before
each tier's `cargo publish` and exits 0 if the target version is
already on the registry. This covers two scenarios:

- **Axis-W-only patch releases** (e.g. `0.6.1` while Axis-E
  `fathomdb-embedder-api` stays at `0.6.0`): T1
  short-circuits because `fathomdb-embedder-api@0.6.0` is already
  on the registry from the prior GA train.
- **Partial-republish retries**: if RC1 published T1-T3 cleanly but
  failed at T4, a follow-up RC2 with the same tags would re-attempt
  T1-T3 and now no-op cleanly.

The helper reads the local crate version from
`src/rust/crates/<crate>/Cargo.toml` (resolving `version.workspace =
true` to the root `[workspace.package]`), so it stays correct across
both axis-W bumps and axis-E independent bumps.

## Sibling-package co-tagging

Per REQ-048, `fathomdb-embedder-api` and `fathomdb-embedder` carry the
same git tag as the workspace release even though `fathomdb-embedder-api`
runs on its own version axis. The tag prefix is workspace (Axis W);
`fathomdb-embedder-api` records its independent version inside the tag
commit via its `Cargo.toml`.

## Post-publish smoke

The [active release selector](../../scripts/release-current.py) identifies the
plan that owns integrated candidate qualification. Candidate packages and
source-based consumers provide pre-publication evidence. Publication and the
following fresh registry installs require separate authorization.

The Rust SDK, PyPI wheel and npm smokes install exact versions in fresh
consumers. Each writes and reads an exact body, checks the missing-record
result, closes and exits, and then reopens the same database in a second
process to repeat the reads. The npm smoke binds the main and optional package
versions to the loaded platform binary. Linux smokes check the matching native
artifact against its glibc floor. On npm install or resolution failure, the
smoke logs sanitized npm output, both package versions, and the expected and
observed native paths before cleanup. The exact crates.io CLI install also
runs the legacy and immutable integrity checks.

The release jobs wait for exact registry versions before installing packages.
After all required smokes and co-tagging pass, the normal publication workflow
uses the same [promotion helper](../../scripts/release/promote-npm-latest.py)
as the recovery workflow. The hosted jobs install npm 11.21.0 on Node 25.9.0
and present their own workflow identities. Only the main exact
`fathomdb@VERSION` moves to `latest`. The optional platform packages stay
on `next` and resolve by version. A monotonic 60-second readback budget allows
up to six observations and reports the expected and actual value before the
GitHub Release job can finalize. Verify that both trusted-publisher identities
have the dist-tag action in npm before authorizing production. [npm trusted
publishing](https://docs.npmjs.com/trusted-publishers/)

The maintained recovery workflow also has an opt-in
`recover_0830_public_smokes` mode for production run `44929252460`, attempt 1,
immutable source `e3d31f5cdc0df3e32dab9bad151c5ab5c321222c`. It checks the
original annotated tag, successful publishers/co-tagging and unaffected
consumers, including the Intel macOS npm step. Its original Intel Python
step is unqualified despite a success conclusion: Bash 3 aborted before the
consumer and its EXIT cleanup masked the failure. Fresh corrected Linux and
both macOS Python smokes, plus macOS ARM npm, must all succeed from the trusted
control source before promotion. Registry installs still use the unchanged
public `.30` bytes. The default route continues requiring all original smokes for unaffected
versions; `.30` requires corrected recovery even after an apparent green rerun;
normal publication, build and publisher jobs are unchanged. Original failures
remain evidence (see historical 0.8.30 slice-20 repair plan in Git history).

## Sources

- `dev/plans/ci-deferred.md` enumerates the pre-0.6.0 workflows being
  restored.
- `ADR-0.6.0-crate-topology` (incl. 2026-04-27 sibling amendment + 2026-05-11
  CLI-via-facade amendment) owns the crate set.
- `ADR-0.6.0-embedder-protocol` owns the `fathomdb-embedder-api` trait
  stability posture.
- REQ-047, REQ-048, REQ-049, REQ-050, REQ-052.

## Nonpublishing qualification while Pages is held

A main push can deploy public documentation. For an authorized nonpublishing
integration, a reviewed final candidate may carry literal `[skip ci]` in its
commit message, with normal hooks. GitHub suppresses push/PR workflows for that
marker; manual dispatch still runs. Qualify that exact release-ref SHA through
full manual CI before main integration. Recheck the remote-main ancestry and
current protection/required-check policy; stop if a non-force fast-forward is
not permitted. Push the qualified SHA explicitly, preserving any dirty local
main checkout, and verify that no push-triggered Pages run was created.

The separate release workflow rehearsal is manually dispatched from main with
`dry_run=true`, explicit release version and that candidate SHA. Preserve trusted
workflow/runner checks and every existing environment-approval rule. Honor the
owner's execution-location conditions; do not infer approval for hosted jobs or
missing platforms. Publisher jobs skipped by the candidate route are not proof
that their bodies ran; local leaf packaging and actual CUDA package rehearsals
have distinct evidence. No tag, registry/Pages publication or post-publish smoke
is part of this route. Records-only follow-ups retain input-equivalence proof
and are not relabeled as the earlier CI-qualified SHA.

GitHub documents the marker's event scope in
[Skipping workflow runs](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/skip-workflow-runs).

## Temporary serial Rust-workspace release gate

Under HITL ruling TC-74 (formerly
`temporary-serial-rust-workspace-release-gate.md`), `scripts/test-rust-workspace.sh`
is the sole owner of the workspace Rust test invocation across local
`agent-verify.sh` and Linux CI:

- **Explicit modes (no silent default; missing/unknown exits `2`):**
  - `--serial` (local release-gating mode in `scripts/agent-test.sh` until
    CI qualification completes): runs
    `cargo test --workspace --quiet --no-run` followed by
    `cargo test --workspace --quiet --no-fail-fast --jobs 1 -- --test-threads=1`
    so neither Cargo nor the Rust test harness schedules tests concurrently.
  - `--nextest` (local parallel OS-process-isolated qualification mode): runs
    `cargo nextest run --no-pager --locked --workspace` (honoring
    `.config/nextest.toml`, including `[test-groups] serial-contended` with
    `max-threads = 1` for OS lock/timing/process-contended tests) followed by
    `cargo test --locked --workspace --doc`.
  - `--archive <path>` (CI build-once producer in `verify-rust-build`): runs
    `cargo nextest archive --no-pager --locked --workspace --archive-file <path>`
    without running `--doc`.
  - `--run-archive <path> --partition <spec> [--workspace-remap <dir>]` (CI
    shard runner in `verify-rust-shard` `1/4..4/4`): runs
    `cargo nextest run --no-pager --profile ci --archive-file <path> --workspace-remap <dir> --partition <spec> -E 'not (binary(compile_fail_provenance) | test(slice55_explanation_hook_surface) | test(ac32_fuzz_01_shipping_crates_have_zero_fuzz_dependencies))'`
    without running `--doc` (`--doc` and the three cargo-spawning tests run in
    parallel job `verify-rust-doctests`).
  - `--parallel-report` (diagnostic only, executed by CI job
    `rust-workspace-race-report`): runs without serialization flags, captures
    combined stdout/stderr into `$RUNNER_TEMP`, records the immediate `rc=$?` to
    `$GITHUB_STEP_SUMMARY` (emitting an Actions warning on non-zero before
    exiting `0`), and uploads the full log under `if: always()` with pinned
    `actions/upload-artifact`.
- **Phased transition & removal criteria:** Verified by
  `scripts/tests/test_rust_workspace_gate.sh`, `test_agent_test_collect_all.sh`,
  and `scripts/tests/test_ci_rust_workspace_gate.sh`. In phase 1 (0.8.34
  Slice 56), Linux CI gating transitions from serial `verify` to build-once
  `cargo-nextest` archive sharding (`verify-rust-build` + 4 `verify-rust-shard`
  runners + `verify-rust-doctests`) after demonstrating >= 10 consecutive local
  `cargo nextest run` passes with `0` flakes (`CI-AC-03`), while retaining
  local `--serial` in `scripts/agent-test.sh` and diagnostic
  `rust-workspace-race-report` on CI until >= 5 consecutive green sharded CI
  runs accumulate on `main`. Final retirement removes `--serial` as default
  and retires `rust-workspace-race-report` via an explicit follow-up decision
  once that 5-run `main` bar is met and remaining workspace races (`TC-29`,
  `TC-72`, concurrent-drop) are closed or verified isolated under `serial-contended`.
