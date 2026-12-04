---
title: FathomDB 0.8.34 Slice 56 Design — Tier A & Tier B CI Scaling, Deduplication & cargo-nextest Sharding
status: APPROVED
target_release: 0.8.34
slice: 56
date: 2026-12-04
---

# Slice 56 Design — `CI-SCALING-AND-EFFICIENCY` (Tier A & Tier B)

## 1. Architecture Overview & Target `ci.yml` Job Graph

Slice 56 reshapes `.github/workflows/ci.yml` from a monolithic, cache-thrashing
31-job fan-out with a ~51-minute serial `verify` bottleneck into a build-once,
sharded, cache-disciplined pipeline where **every existing test and gate still runs**
on every qualifying push/PR, while critical-path wall-clock drops below 20 minutes.

```mermaid
flowchart TD
    G1["governance-tree (unconditional, depth=1, 9 checks)"]
    G2["governance-history (unconditional, depth=0, 3 checks)"]
    CH["changes (path filter)"]

    CH --> MD["markdownlint (docs_only fast path)"]
    CH --> VF["verify-fast (lint, typecheck, security, fast suites, uv .venv + sccache)"]
    CH --> VRB["verify-rust-build (nextest archive + sccache)"]
    VRB --> VRS["verify-rust-shard (matrix 1/4..4/4, pure binary execution)"]
    CH --> VRD["verify-rust-doctests (doc-tests + 3 cargo tests + low-core, sccache)"]
    CH --> VPB["build-linux-test-artifacts (PyO3 wheel, CLI/inspector bins, debug N-API, sccache)"]
    VPB --> VP["verify-python (prebuilt wheel + CLI/inspector + npm ci + pytest -n auto + receipt)"]
    VPB --> VT["verify-ts (prebuilt N-API + test:prebuilt + hermetic check, sccache)"]
    VPB --> DE["default-embedder-tests (reuses debug N-API, shipped Py + sccache)"]
    CH --> VHS["verify-heavy-slices (uv .venv + sccache: 4x engine + 3x sdk + slice30-g)"]

    VRB --> VAGG["verify (aggregator, !cancelled(), truth table)"]
    VRS --> VAGG
    VRD --> VAGG
    VPB --> VAGG
    VP --> VAGG
    VT --> VAGG
    VHS --> VAGG

    CH --> SEC["security (ubuntu-22.04 live AC-037)"]
    CH --> INS["inspector-browser-smoke (incl. backup-export.mjs)"]
    CH --> WIN["windows-wal-attribution (merged diagnosis + attribution)"]
    CH --> NAR["native-artifact-runtime-validation (5 OS/arch + inline wheel-size gate)"]
    NAR --> CNR["collect-native-artifact-receipts"]
    CH --> DOC["docs (uv + mkdocs --strict)"]
```

### Runner & Job Count Delta (Full Rust + Python + TS Push)

| Area | Before Slice 56 | After Slice 56 | Delta |
| --- | ---: | ---: | ---: |
| Always-on governance & lint | 12 VMs (`gitleaks`, `shell-lint`, `board-currency`, `ledger-integrity`, `plan-anchors`, `governed-surface-pin`, `pinned-override-rot`, `c1-contract-conformance`, `transcript-hygiene`, `release-state-views`, `design-status`, `dev-hygiene`) | 2 VMs (`governance-tree`, `governance-history`); `markdownlint` remains `docs_only` | **-10 VMs** |
| `wheel-size-gate` (5 OS/arch) | 5 VMs (incl. 2 macOS) | 0 (folded inline into `native-artifact-runtime-validation`) | **-5 VMs (-2 macOS)** |
| `windows-wal-*` | 2 Windows VMs | 1 Windows VM (`windows-wal-attribution`) | **-1 Windows VM** |
| `verify` (heavy tier) | 1 serial 60m VM (`~51m` wall-clock) | Parallel `verify-rust-build` → 4 shards, `verify-rust-doctests`, `build-linux-test-artifacts` → `verify-python`/`verify-ts`, `verify-heavy-slices` → `verify` aggregator (`< 20m` wall-clock) | **-30m+ critical path** |
| `default-embedder-tests` | Cold compiles PyO3 + N-API + CLI + engine | Reuses debug N-API + `sccache` + `uv` (shipped Py parity preserved) | **-10–20 runner-min** |

---

## 2. Detailed Design by Requirement

### 2.1 Fold `wheel-size-gate` into `native-artifact-runtime-validation` (`CI-REQ-01`)

- **Problem:** Standalone `wheel-size-gate` and `native-artifact-runtime-validation`
  both trigger on `rust || python` and both build the identical
  `--release --features pyo3/extension-module,default-embedder` wheel across all 5
  OS/arch targets.
- **Design:**
  - Remove standalone `wheel-size-gate` from `.github/workflows/ci.yml`.
  - Immediately after `maturin build --release --features pyo3/extension-module,default-embedder`
    inside `native-artifact-runtime-validation`, run the exact wheel-size assertion
    (`actual_bytes <= baseline_bytes + 20_000_000`) for every matrix target
    (`linux-x64-gnu`, `linux-arm64-gnu`, `darwin-x64`, `darwin-arm64`,
    `win32-x64-msvc`) and emit the size summary line to `$GITHUB_STEP_SUMMARY`.
  - Retain the informational `--no-default-features` wheel size build **only on the
    `linux-x64-gnu` leg** (`if: matrix.label == 'linux-x64-gnu'`), eliminating 4
    redundant cross-OS no-feature builds.
  - Preserve `collect-native-artifact-receipts` unchanged.

### 2.2 Split Monolithic `verify` Behind `verify` Aggregator (`CI-REQ-02`)

- **Change-category routing (preserving 100% of `test_ci_proportional_routing.py` triggers):**
  All split jobs skip when `docs_only == 'true'` or `ci_mode == 'lite'` (unless
  `release_qualification == 'true'` or `ci_workflow == 'true'`), and route by change
  category. Because a custom `if:` in GitHub Actions overrides the default
  `success()` check on `needs:`, every downstream fan-out job MUST also check its
  upstream builder's result explicitly:
  - `verify-rust-build`, `verify-rust-doctests`:
    `!cancelled() && needs.changes.result == 'success' && ...` on
    `rust || inspector || verify_harness || rust_test_harness` (because `src/inspector`
    is a Rust workspace member).
  - `verify-rust-shard`:
    `!cancelled() && needs.changes.result == 'success' && needs.verify-rust-build.result == 'success' && ...`
    (skips cleanly instead of failing on missing archive if `verify-rust-build` fails).
  - `build-linux-test-artifacts`:
    `!cancelled() && needs.changes.result == 'success' && ...` on
    `rust || python || typescript || verify_harness`.
  - `verify-python`:
    `!cancelled() && needs.changes.result == 'success' && needs.build-linux-test-artifacts.result == 'success' && ...`
    on `rust || python || verify_harness`.
  - `verify-ts`:
    `!cancelled() && needs.changes.result == 'success' && needs.build-linux-test-artifacts.result == 'success' && ...`
    on `rust || typescript || verify_harness`.
  - `verify-heavy-slices`:
    `!cancelled() && needs.changes.result == 'success' && ...` on
    `rust || verify_harness || rust_test_harness`.
  - `verify-rust-doctests` depends directly on `changes` (NOT `verify-rust-build`),
    so doc-tests, the 3 cargo-spawning tests, and `test_check_low_core_concurrency.sh`
    overlap with `verify-rust-build`.
- **Aggregator job `verify` (`timeout-minutes: 5`):**
  - `needs: [changes, verify-rust-build, verify-rust-shard, verify-rust-doctests, build-linux-test-artifacts, verify-python, verify-ts, verify-heavy-slices]`.
  - `if: "!cancelled() && needs.changes.result == 'success' && ..."` (NEVER `always()`,
    preserving `cancel-in-progress` hygiene).
  - Explicit shell truth table verifying that for every upstream job that *should* have
    run given `needs.changes.outputs.*`, `needs.<job>.result == 'success'` (failing
    closed if a builder failed and caused downstream shards/consumers to become
    `skipped`).
- **Spill-log observability & local `agent-test.sh` totality:**
  - Every split `verify-*` job sets `AGENT_LOG_DIR="$RUNNER_TEMP/fathomdb-agent-logs"`
    and uploads redacted spill logs on failure via `scripts/collect-agent-spill-logs.sh`.
  - `scripts/agent-test.sh` adds an optional, mechanically-total
    `--group=rust|python|ts|heavy-slices` selector on `--tier=heavy` (defaulting to
    `all` when omitted; enforced by `scripts/check-agent-test-tier-totality.sh` so
    every heavy suite belongs to exactly one group).
- **Python `pytest-xdist` + controller-only receipt (`src/python/tests/conftest.py` & `_test_hooks_gate.py`):**
  - Add `pytest-xdist` to `[dev]` / `[test]` extras in `src/python/pyproject.toml` and
    `scripts/setup-python-owned.sh`.
  - Refactor `conftest.py` so `_ensure_test_hooks_binding()` runs in
    `pytest_configure(config)` **only on the controller** (`not hasattr(config, "workerinput")`
    and `not os.environ.get("PYTEST_XDIST_WORKER")`), preventing concurrent `xdist`
    worker races on `maturin` builds, extension replacement, and receipt writes.
  - Add explicit `FATHOMDB_TESTS_PREBUILT_WHEEL=<abs-path-in-RUNNER_TEMP>` support in
    `_test_hooks_gate.py`: when set on the controller, `scripts/agent-test.sh` omits
    `FATHOMDB_TESTS_ALLOW_REBUILD=1` (avoiding contradictory flags), `conftest.py`
    verifies the wheel's SHA-256 against the artifact manifest, installs `_fathomdb*.so`
    into `src/python/fathomdb/` via `replace_native_module_from_wheel`, and writes
    `FATHOMDB_TESTS_RECEIPT` with `FATHOMDB_TESTS_RECEIPT_NONCE` — keeping
    `verify_python_test_hook_receipt.py` 100% green (`module.parent == ROOT/src/python/fathomdb`
    and `git status --porcelain --untracked-files=all == ""` because the wheel archive
    lives strictly under `$RUNNER_TEMP`). Under `xdist`, worker processes initialize
    `_TEST_HOOKS_DECISION` via a read-only symbol probe (never building or writing
    receipts) so `pytest_collection_modifyitems` behaves identically across workers.
- **TypeScript N-API (`verify-ts` & `test_napi_build_hermetic.py`):**
  - Add `"test:prebuilt": "tsc -p tsconfig.json && node --test dist/tests/*.test.js"`
    to `src/ts/package.json` so `verify-ts` tests the staged
    `src/ts/fathomdb.linux-x64-gnu.node` and `src/ts/index.d.ts` (both already in
    `.gitignore`) without running `build:native:debug` a second time.
  - Gate `cargo clean -p fathomdb-napi --release` in `src/ts/scripts/build-native.mjs`
    behind `process.env.FATHOMDB_NAPI_CLEAN === "1"` (and set `FATHOMDB_NAPI_CLEAN: "1"`
    explicitly in `.github/workflows/release.yml`).
  - Keep `index.d.ts` debug-hook verification intact in `test_napi_build_hermetic.py --execute`
    and gate skipping `npm run build:native:debug` behind an explicit
    `FATHOMDB_NAPI_PREBUILT_DEBUG=1` env var (set by `verify-ts` after `manifest.json`
    verification) so standalone local `test_napi_build_hermetic.py --execute` still
    validates `build:native:debug` -> `index.d.ts` -> `build:native`.

### 2.3 Cache Hygiene (`sccache`, `rust-cache`, `setup-uv`, `.venv`, ARM64 Docker) (`CI-REQ-03`, `CI-REQ-07`)

- **`sccache` (pinned `mozilla-actions/sccache-action` SHA + `version: "v0.20.1"`):**
  - Enabled on `verify-fast`, `verify-rust-build`, `verify-rust-doctests`,
    `build-linux-test-artifacts`, `verify-ts`, `verify-heavy-slices`, `security`,
    and `default-embedder-tests` (`RUSTC_WRAPPER: sccache`, `CARGO_INCREMENTAL: "0"`,
    `SCCACHE_GHA_ENABLED: "true"`).
  - Fails open gracefully on fork PRs where Actions cache tokens are absent/read-only.
  - Emits `sccache --show-stats` (`if: always()`).
  - `security` also uses pinned `taiki-e/install-action` (`nextest@0.9.152`) and
    an `ubuntu-22.04`-scoped `~/.cargo/bin/lychee` cache so `scripts/bootstrap.sh`
    never cold-compiles `cargo-nextest` or `lychee`.
- **`Swatinem/rust-cache@v2.9.1`:**
  - `save-if: ${{ github.ref == 'refs/heads/main' }}` on PR runs across `ci.yml`.
  - `cache-targets: false` on all `sccache`-owned jobs (caching only `~/.cargo/registry`
    and `~/.cargo/git`) and tiny single-target jobs (`security`,
    `inspector-browser-smoke`).
- **Checkout-owned `.venv` via `astral-sh/setup-uv` (pinned SHA):**
  - `verify-fast`, `build-linux-test-artifacts`, `verify-python`, `verify-heavy-slices`
    (needed by `slice30_g_observer.rs` and `slice30_d_overlap.rs` which spawn
    `.venv/bin/python`), and `default-embedder-tests` provision checkout-owned `.venv`
    via `uv venv --seed .venv` (ensuring working `pip` for `verify_preflight()` in
    `scripts/agent-verify.sh` and `scripts/setup-python-owned.sh`).
  - Only `docs` (which runs standalone `mkdocs build --strict` without `.venv`) uses
    `uv pip install --system`.
- **ARM64 manylinux Docker target cache (`native-artifact-runtime-validation`):**
  - Cache `$RUNNER_TEMP/fathomdb-arm64-target` via `actions/cache` keyed on
    `arm64-napi-${{ env.RUST_TOOLCHAIN }}-${{ matrix.label }}-${{ hashFiles('Cargo.lock') }}`
    with `save-if` on `main`.
  - Bind-mount `-v "$RUNNER_TEMP/fathomdb-arm64-target:/tmp/fathomdb-cargo-target"`
    with `--user "$(id -u):$(id -g)"` and `-e CARGO_TARGET_DIR=/tmp/fathomdb-cargo-target`.

### 2.4 Consolidate Governance & Windows WAL Jobs (`CI-REQ-04`, `CI-REQ-05`)

- **`markdownlint` (kept separate, `docs_only` fast path):**
  Unchanged as a `docs_only`-gated job running `scripts/check-design-lifecycle.py`,
  `scripts/check-architecture-authority.py`, and `agent-lint-md.sh` (zero double-linting
  on code pushes; preserves `check-design-lifecycle.py`).
- **`governance-tree` (`ubuntu-latest`, `timeout-minutes: 10`, `fetch-depth: 1`, unconditional):**
  Consolidates 9 always-on tree checks as separate named steps:
  1. `gitleaks` (step-level `continue-on-error: true`, preserving `test_gitleaks_guards.sh`),
  2. `ledger-integrity`,
  3. `plan-anchors` + `scripts/tests/test_lint_plan_anchors.sh`,
  4. `governed-surface-pin`,
  5. `pinned-override-rot` + `scripts/tests/test_check_pinned_override_rot.sh`,
  6. `c1-contract-conformance` + `scripts/tests/test_check_c1_conformance.sh`,
  7. `transcript-hygiene` + `scripts/tests/test_check_transcript_hygiene.sh`,
  8. `design-status` + `scripts/tests/test_design_status_frontmatter.sh`,
  9. `dev-hygiene` + `scripts/tests/test_check_dev_hygiene.sh`.
- **`governance-history` (`ubuntu-latest`, `timeout-minutes: 10`, `fetch-depth: 0`, unconditional):**
  Consolidates 3 always-on git-history checks as separate named steps:
  1. `shell-lint` (`bash scripts/agent-lint-shell.sh` + `bash scripts/tests/test_shell_lint_ci_job.sh` with `shellcheck`),
  2. `board-currency` (`bash scripts/check-board-currency.sh --tip HEAD`),
  3. `release-state-views` (with `git fetch --no-tags origin '+refs/heads/release/*:refs/remotes/origin/release/*'`,
     `bash scripts/check-release-state-views.sh`, and `scripts/tests/test_check_release_state_views.sh`).
- **`windows-wal-attribution` (`windows-latest`, `timeout-minutes: 35`):**
  Absorbs `windows-wal-checkpoint-diagnosis`:
  - Runs `local_canonical_path_*` lib tests and Windows `fathomdb migrate` CLI smoke
    (`migrate_cli`) **unconditionally** (outside `slice65-source` gating).
  - Runs `erasure_busy_cross_process_windows_yields_typed_diagnostic` **once** (with
    `FATHOMDB_WAL_ATTRIBUTION=1` and log capture) plus installed-wheel attribution
    controls and diagnostic artifact upload.
  - Deletes standalone `windows-wal-checkpoint-diagnosis`.

### 2.5 `cargo-nextest` Isolation & 4-Way Archive Sharding (`CI-REQ-06`)

- **`.config/nextest.toml`:**

  ```toml
  [profile.default]
  retries = 0
  slow-timeout = { period = "60s", terminate-after = 3 }
  fail-fast = false

  [test-groups]
  # Tests that contend on shared OS resources, timing budgets, or external processes.
  serial-contended = { max-threads = 1 }

  [[profile.default.overrides]]
  filter = 'binary(slice100_interruption) | test(low_core) | test(tc29) | test(tc72) | test(rss_delta_bounded)'
  test-group = 'serial-contended'

  [profile.ci]
  retries = 0
  fail-fast = false
  status-level = "pass"
  final-status-level = "flaky"
  ```

- **Explicit-mode wrapper (`scripts/test-rust-workspace.sh`):**
  - Preserves **no silent default** (missing/unknown mode exits `2`, per
    `dev/design/release.md` and `test_rust_workspace_gate.sh`).
  - Supported explicit modes:
    - `--serial` (existing `--jobs 1 -- --test-threads=1`; kept by local
      `scripts/agent-test.sh` until `>= 5` green sharded CI runs accumulate on `main`);
    - `--nextest` (local parallel `cargo nextest run --locked --workspace` +
      `cargo test --locked --workspace --doc`);
    - `--archive <path>` (build-only `cargo nextest archive --locked --workspace --archive-file <path>`; does **not** run `--doc`);
    - `--run-archive <path> --partition <spec>` (shard execution
      `cargo nextest run --profile ci --archive-file <path> --workspace-remap "${{ github.workspace }}" --partition <spec> -E 'not (binary(compile_fail_provenance) | test(slice55_explanation_hook_surface) | test(ac32_fuzz_01_shipping_crates_have_zero_fuzz_dependencies))'`; does **not** run `--doc`);
    - `--parallel-report` (existing advisory diagnostic kept until `TC-74` retirement bar completes).
- **Zero-cargo shards & doc-tests (`verify-rust-build` → `verify-rust-shard` + `verify-rust-doctests`):**
  - `verify-rust-build` (`timeout-minutes: 25`, `sccache`): produces
    `$RUNNER_TEMP/workspace-tests.tar.zst` and uploads it (`retention-days: 1`).
  - `verify-rust-shard` (`matrix.shard: [1, 2, 3, 4]`, `timeout-minutes: 20`): runs on
    the identical `ubuntu-latest` checkout path (no `--workspace-remap` mismatch),
    executing pure compiled binaries with zero Cargo invocations.
  - `verify-rust-doctests` (`timeout-minutes: 25`, `sccache`, depends directly on
    `changes`): runs `cargo test --locked --workspace --doc`, the 3 cargo-spawning
    tests (`cargo test --locked -p fathomdb --test compile_fail_provenance`,
    `cargo test --locked -p fathomdb-engine --test default_slices slice55_explanation_hook_surface`, and
    `cargo test --locked -p fathomdb-engine --test slice50_fuzz_regressions --features operator,test-hooks ac32_fuzz_01_shipping_crates_have_zero_fuzz_dependencies -- --exact`),
    and `bash scripts/tests/test_check_low_core_concurrency.sh`.
- **`TC-74` phased amendment (`dev/design/release.md`):**
  Amend `dev/design/release.md` in Slice 56 to record that CI `verify-rust` adopts
  `cargo-nextest` archive sharding + `serial-contended` after 10 consecutive local
  passes, while retaining `--serial` locally and `rust-workspace-race-report` until
  5 consecutive green sharded CI runs on `main` complete retirement.

### 2.6 Build-Once Linux Test Artifacts (`CI-REQ-08`)

- **`build-linux-test-artifacts` (`ubuntu-latest`, `timeout-minutes: 25`, `sccache`, `uv`):**
  Writes strictly under `$RUNNER_TEMP/fathomdb-test-artifacts/` (never inside the git
  worktree):
  1. Candidate `--release` PyO3 wheel (`--features test-hooks,default-embedder,default-reranker`)
     plus `fathomdb` CLI and `fathomdb-inspector` binaries for `verify-python`;
  2. Debug `fathomdb-napi` addon (`fathomdb.linux-x64-gnu.node` + `index.d.ts`) for
     `verify-ts` and `default-embedder-tests`;
  3. `manifest.json` containing `candidate_sha` and SHA-256 digests of each file.
- **Consumers:**
  - `verify-python`: installs root `npm ci` (so `node_modules/.bin/markdownlint-cli2`
    is present for `test_md_generator_hygiene.py`), downloads to
    `$RUNNER_TEMP/fathomdb-test-artifacts/`, verifies `manifest.json` (fail-closed)
    for the wheel plus `fathomdb` and `fathomdb-inspector` binaries (staging both
    binaries into `$RUNNER_TEMP/fathomdb-test-bin` + `$GITHUB_PATH`), passes
    `FATHOMDB_TESTS_PREBUILT_WHEEL` to `agent-test.sh --tier=heavy --group=python`,
    and verifies `test-python-native-receipt`.
  - `verify-ts`: downloads to `$RUNNER_TEMP/fathomdb-test-artifacts/`, verifies
    `manifest.json`, stages `fathomdb.linux-x64-gnu.node` + `index.d.ts` into `src/ts/`,
    and runs `agent-test.sh --tier=heavy --group=ts`.
  - `default-embedder-tests` (`if:` explicitly requires
    `needs.build-linux-test-artifacts.result == 'success'`): downloads debug N-API
    addon + `index.d.ts` (verifying `manifest.json`), keeps Python at **shipped parity
    (no `test-hooks`)** via `uv pip install --python .venv/bin/python -e 'src/python[dev]'`
    backed by warm `sccache`, runs the 7 BGE-cache Node test files with bounded `-P 2`,
    and runs `release-surface.test.js` sequentially afterwards so `cargo build --release`
    never contends with concurrent Node tests.

---

## 3. Complete Lockstep CI Contract Test Inventory

Every script/test below inspects `.github/workflows/ci.yml`, `scripts/agent-test.sh`,
or `scripts/test-rust-workspace.sh` and MUST be updated in lockstep (or verified green)
in Slice 56 without weakening any safety invariant:

| Script / Test | Lockstep Contract Update / Verification |
| --- | --- |
| `scripts/check-design-lifecycle.py` & `scripts/tests/test_check_design_lifecycle.sh` | Preserved unchanged by keeping `markdownlint` as a `docs_only`-gated job. |
| `scripts/tests/test_check_architecture_authority.sh` | Preserved unchanged by keeping `check-architecture-authority.py` in `markdownlint`. |
| `scripts/tests/test_agent_test_tiers.sh` | Extend totality check to verify `--tier=heavy --group=...` forms an exact partition of all heavy suites. |
| `scripts/tests/test_agent_test_collect_all.sh` | Keep `run_tier_suite heavy test-rust bash scripts/test-rust-workspace.sh --serial` intact in `agent-test.sh`. |
| `scripts/tests/test_python_artifact_gate_contract.py` | Preserve exact skip-reason variables in `agent-test.sh` and cover `FATHOMDB_TESTS_PREBUILT_WHEEL` controller-only receipt path. |
| `scripts/tests/test_ci_rust_workspace_gate.sh` | Recognize `verify-rust-build` (`--archive`) + `verify-rust-shard` (`--run-archive --partition hash:k/4`) + `verify-rust-doctests` + `verify` aggregator. |
| `scripts/tests/test_rust_workspace_gate.sh` | Assert explicit-mode-only exit `2` + cover `--nextest`, `--serial`, `--archive`, `--run-archive`, and `--parallel-report`. |
| `scripts/tests/test_verify_ci_timeout_budget.sh` | Assert per-job timeout budgets across `verify-fast`, `verify-rust-*`, `build-linux-test-artifacts`, `verify-python`, `verify-ts`, `verify-heavy-slices`, and `verify` aggregator. |
| `scripts/tests/test_ci_verify_observability.sh` | Update to verify spill-log collection (`collect-agent-spill-logs.sh`) across all split `verify-*` jobs. |
| `scripts/tests/test_bootstrap_heavy.sh` | Update assertion from monolithic `verify` to the split `verify-*` jobs provisioning `.venv` / heavy deps. |
| `scripts/tests/test_ci_proportional_routing.py` | Update job table for `governance-tree`, `governance-history`, folded `wheel-size-gate`, merged `windows-wal-attribution`, split `verify-*` (incl. `inspector`/`verify_harness`/`rust_test_harness`), and `!cancelled()` on `verify`. |
| `scripts/tests/test_ci_long_job_efficiency.sh` | Update for split `verify-*`, `sccache`, `save-if` on `rust-cache`, and `-P 2` BGE Node tests + isolated `release-surface.test.js`. |
| `scripts/tests/test_linux_first_platform_scope.sh` | Update assertion that 5-platform wheel-size gate runs inline in `native-artifact-runtime-validation`. |
| `scripts/tests/test_native_artifact_runtime_validation.sh` | Assert inline wheel-size gate (`baseline + 20 MB`), `linux-x64-gnu` no-feature report, and ARM64 Docker target cache. |
| `src/python/tests/test_workflow_yaml.py` | Update standalone `wheel-size-gate` assertion to inline check in `native-artifact-runtime-validation`, and update `default-embedder-tests` Node runner assertions for prebuilt N-API + bounded `-P 2` + isolated `release-surface.test.js`. |
| `scripts/tests/test_actionlint_fixture.sh` | Update `EXPECTED_CI_SETUP_NODE_COUNT` and `EXPECTED_SETUP_NODE_TOTAL` to match the consolidated job count. |
| `scripts/tests/test_gitleaks_guards.sh` | Update top-level `gitleaks` job check to verify unconditional `governance-tree` step with `continue-on-error: true`. |
| `scripts/tests/test_shell_lint_ci_job.sh` | Update to verify `shell-lint` runs unconditionally in `governance-history` with `fetch-depth: 0`. |
| `scripts/tests/test_check_release_state_views.sh` | Update to verify `release-state-views` runs unconditionally in `governance-history` (`fetch-depth: 0`, `refs/heads/release/*`, recurrence guard). |
| `scripts/tests/test_check_transcript_hygiene.sh`, `test_check_governed_surface_pin.sh`, `test_check_c1_conformance.sh`, `test_check_ledgers.sh` | Update job-name assertions from individual jobs to unconditional `governance-tree` (preserving no-`if:` / no-`needs:` and inline recurrence guards). |
| `scripts/tests/test_windows_wal_diagnosis_ci_job.sh`, `test_windows_wal_attribution_ci_job.sh`, `scripts/tests/windows_wal_attribution_ci_job.py` | Update merged single-job Windows WAL + unconditional path/migrate checks, and replace `sed_delete_range(..., r"^  wheel-size-gate:")` boundary with the actual following job (`native-artifact-runtime-validation`). |
| `scripts/tests/test_slice73_windows_napi_ci.py` | Verify section slice boundary (`# Docs-only fast-path`) remains intact. |
| `scripts/tests/test_default_embedder_ci_contract.sh` & `scripts/tests/test_ts_cache_coverage_split.sh` | Verify shipped no-`test-hooks` Python parity, prebuilt debug N-API manifest check, and bounded `-P 2` BGE Node execution with isolated `release-surface.test.js`. |
| `scripts/tests/test_ci_skip_message_warning.sh`, `test_slice50_hook_inventory.py`, `test_native_artifact_receipts.py`, `test_runtime_release_alignment.sh` | Regression-verified green with zero regressions. |

---

## 4. Risks & Mitigations

1. **Hidden test-isolation races under `cargo-nextest`:**
   - *Mitigation:* Per-test OS process isolation eliminates in-process static/env
     races; `serial-contended` (`max-threads = 1`) serializes OS-level lock/timing
     tests; 10-run local soak (`CI-AC-03`) catches flakes before landing; `--serial`
     remains intact as instant fallback.
2. **`pytest-xdist` worker race on `conftest.py` native wheel receipt:**
   - *Mitigation:* Controller-only `pytest_configure` guard + `$RUNNER_TEMP` artifact
     staging keeps worktree clean and receipt emission single-writer.
3. **`sccache` GHA backend transient 429 / fork read-only errors:**
   - *Mitigation:* `sccache` fails open on cache misses and read-only fork tokens,
     verified by a falsifiable local fail-open test (`CI-AC-07`).
4. **Branch-protection required check names:**
   - *Mitigation:* Explicit pre-implementation `gh api` audit (`CI-AC-02`) before
     retiring any top-level job name, while keeping the `verify` aggregator check name
     identical.
