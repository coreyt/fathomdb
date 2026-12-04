---
title: FathomDB 0.8.34 Slice 56 Plan — Tier A & Tier B CI Scaling, Deduplication & cargo-nextest Sharding
status: APPROVED
target_release: 0.8.34
slice: 56
date: 2026-12-04
---

# Slice 56 Plan — `CI-SCALING-AND-EFFICIENCY` (Tier A & Tier B)

## 1. Problem Statement & Goals

On hosted GitHub Actions (`ubuntu-latest`, 4 vCPU), FathomDB's monolithic serial
`verify` job (`timeout-minutes: 60`) runs `test-rust` (`--jobs 1 -- --test-threads=1`)
followed serially by 9 trailing heavy suites (`~51m` wall-clock, close to the `60m`
ceiling). Simultaneously, every full Rust+Python+TS commit enqueues `~31` concurrent
jobs (hitting GitHub Free's `20`-job concurrency cap and `4/5` macOS concurrent
slots), rebuilds the exact same `--release` PyO3 wheel twice across all 5 platforms
(`wheel-size-gate` + `native-artifact-runtime-validation`), invokes
`Swatinem/rust-cache` `18×` per run (thrashing GitHub's `10 GB` LRU cache cap), and
duplicates Windows WAL builds and `default-embedder-tests` N-API compilations.

Slice 56 implements **Tier A** (CI deduplication, job consolidation, parallel `verify`
split, cache & `uv` hygiene) and **Tier B** (`cargo-nextest` per-process isolation +
build-once `archive` sharding, `sccache` Rust+C caching, and build-once Linux test
artifacts) inside `0.8.34` with **zero regression escape** (100% of existing tests,
security checks, and cross-OS gates continue to run on every qualifying push/PR).

### Non-Goals

- **Tier C (deferred to undefined release in `dev/ROADMAP.md` &
  `dev/plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md`):** GitHub Merge Queue (`merge_group`)
  3-tier cadence, moving `rust-workspace-race-report` or `AGENT_LONG=1` to nightly
  `cron`, and routing non-fork `main` builds onto larger/self-hosted runners are
  explicitly out of scope for Slice 56.
- **No product/API/schema changes:** Zero changes to public Rust/Python/TS SDKs, CLI,
  MCP, Inspector, or Schema 40 unless a genuine test-isolation bug is exposed during
  parallel `cargo-nextest` qualification.
- **No standalone-to-grouped test-file refactoring:** Consolidating remaining
  standalone `fathomdb-engine/tests/*.rs` files stays in `0.8.36`
  (`dev/plans/0.8.36/scope.md`).
- **No weakening of durability, WAL, security, receipt, or skip-allowlist invariants.**

---

## 2. Requirements

### Tier A — CI Deduplication, Parallelization & Cache Hygiene

- **`CI-REQ-01` (Fold `wheel-size-gate` into `native-artifact-runtime-validation`):**
  Eliminate the separate 5-platform `wheel-size-gate` job in `.github/workflows/ci.yml`
  by asserting the exact `baseline_bytes + 20 MB` wheel-size gate directly on the
  `--release --features pyo3/extension-module,default-embedder` wheel already built by
  `native-artifact-runtime-validation` on all 5 platforms (`ubuntu-latest`,
  `ubuntu-24.04-arm`, `macos-15-intel`, `macos-15`, `windows-latest`). Retain the
  informational `--no-default-features` wheel size report **only on the `linux-x64-gnu`
  leg** of `native-artifact-runtime-validation` (eliminating 5 redundant cross-OS
  runners and 9 redundant `--release` PyO3 wheel builds per push).
- **`CI-REQ-02` (Split monolithic `verify` into parallel jobs behind a `verify` aggregator):**
  Split `.github/workflows/ci.yml`'s monolithic `verify` job (`agent-verify.sh --tier=heavy`)
  into parallel jobs routed by `changes` (preserving all `rust`, `python`, `typescript`,
  `inspector`, `verify_harness`, and `rust_test_harness` triggers):
  - `verify-rust-build` (build-once `cargo nextest archive` with `sccache`);
  - `verify-rust-shard` (4 parallel Linux shards running `--partition hash:k/4`);
  - `verify-rust-doctests` (depends directly on `changes`, NOT `verify-rust-build`;
    runs `cargo test --locked --workspace --doc`, the 3 cargo-spawning workspace tests
    `compile_fail_provenance`, `slice55_explanation_hook_surface`, and
    `ac32_fuzz_01_shipping_crates_have_zero_fuzz_dependencies`, and
    `test-check-low-core-concurrency`);
  - `build-linux-test-artifacts` (builds candidate `--release` PyO3 `test-hooks` wheel,
    debug `fathomdb` CLI and `fathomdb-inspector` binaries, and debug `fathomdb-napi`
    addon + `index.d.ts` once under `$RUNNER_TEMP`);
  - `verify-python` (consumes prebuilt `test-hooks` wheel via explicit
    `FATHOMDB_TESTS_PREBUILT_WHEEL` and verified `fathomdb`/`fathomdb-inspector`
    binaries staged under `$RUNNER_TEMP/fathomdb-test-bin` + `$GITHUB_PATH`, installs
    root `npm ci` for `test_md_generator_hygiene.py`, runs `pytest -n auto` via
    `pytest-xdist` with controller-only binding/receipt setup in `pytest_configure`,
    and verifies `test-python-native-receipt` on a clean worktree);
  - `verify-ts` (consumes prebuilt debug `.node` + `index.d.ts`, runs `test:prebuilt`
    and `test-napi-build-hermetic-executable` without redundant debug rebuilds and with
    `cargo clean -p fathomdb-napi --release` gated on `FATHOMDB_NAPI_CLEAN=1`, explicitly
    set in `release.yml`);
  - `verify-heavy-slices` (provisions checkout-owned `.venv` required by
    `slice30_g_observer.rs` and `slice30_d_overlap.rs`, then runs
    `test-heavy-engine-slice-suites`, `test-heavy-sdk-slice-suites`,
    `test-slice30-g-cli`, and `test-tegra-node-early-cuinit`);
  - `verify` (lightweight aggregator job using `!cancelled() && ...` — never `always()` —
    with `needs` covering **both** upstream builders `verify-rust-build` and
    `build-linux-test-artifacts` plus all fan-out jobs, enforcing an explicit per-job
    truth table against `changes` so failed builders or skipped required jobs always
    fail closed).
  Every split `verify-*` job configures `AGENT_LOG_DIR` and uploads redacted spill logs
  on failure (`collect-agent-spill-logs.sh`). Local `./scripts/agent-verify.sh` and
  `scripts/agent-test.sh` remain the canonical single-command local verifier with exact
  fast/heavy tier totality (`scripts/check-agent-test-tier-totality.sh`).
- **`CI-REQ-03` (Cache hygiene, checkout-owned `.venv` via `uv`, and ARM64 Docker target cache):**
  Prevent `Swatinem/rust-cache` from thrashing GitHub's `10 GB` repo cache cap by
  setting `save-if: ${{ github.ref == 'refs/heads/main' }}` on PR runs and
  `cache-targets: false` on `sccache`-owned jobs and small single-target jobs
  (`security`, `inspector-browser-smoke`). Migrate CI Python/docs environment setup
  (`verify-fast`, `build-linux-test-artifacts`, `verify-python`, `verify-heavy-slices`,
  `default-embedder-tests`, `docs`) to pinned `astral-sh/setup-uv` with lockfile-keyed
  caching — strictly using checkout-owned `.venv` (`uv venv --seed .venv` with working
  `pip`) for all jobs invoking `agent-verify.sh`, `agent-test.sh`, or `.venv/bin/python`
  (using `--system` only for standalone `docs` `mkdocs build --strict`). Bind-mount and
  cache the `linux-arm64-gnu` Docker Cargo target directory in
  `native-artifact-runtime-validation` with matching `--user` ownership and a toolchain +
  platform cache key.
- **`CI-REQ-04` (Consolidate the 12 always-on governance/lint jobs while preserving `markdownlint` `docs_only` fast path):**
  Keep `markdownlint` as its own `docs_only`-gated job (preserving
  `scripts/check-design-lifecycle.py`, `scripts/tests/test_check_architecture_authority.sh`,
  and zero double-linting on code pushes). Consolidate the **12 truly always-on
  unconditional jobs** into 2 unconditional jobs (no `needs: changes`, no `if:`):
  - `governance-tree` (`fetch-depth: 1`): `gitleaks` (preserving step-level
    `continue-on-error: true` per `test_gitleaks_guards.sh`), `ledger-integrity`,
    `plan-anchors` (+ `test_lint_plan_anchors.sh`), `governed-surface-pin`,
    `pinned-override-rot` (+ `test_check_pinned_override_rot.sh`),
    `c1-contract-conformance` (+ `test_check_c1_conformance.sh`),
    `transcript-hygiene` (+ `test_check_transcript_hygiene.sh`),
    `design-status` (+ `test_design_status_frontmatter.sh`), and
    `dev-hygiene` (+ `test_check_dev_hygiene.sh`).
  - `governance-history` (`fetch-depth: 0`): `shell-lint` (`agent-lint-shell.sh` +
    `test_shell_lint_ci_job.sh`), `board-currency` (`--tip HEAD`), and
    `release-state-views` (with explicit
    `git fetch --no-tags origin '+refs/heads/release/*:refs/remotes/origin/release/*'`
    and `test_check_release_state_views.sh`).
  All 11 non-advisory checks fail their job loudly with distinct per-check step names;
  `gitleaks` retains its report-only step-level `continue-on-error: true`.
- **`CI-REQ-05` (Merge duplicate Windows WAL jobs):**
  Merge `windows-wal-checkpoint-diagnosis` into `windows-wal-attribution` on
  `windows-latest` so `fathomdb-engine --features operator` compiles once and
  `erasure_busy_cross_process_windows_yields_typed_diagnostic` runs once (preserving
  all attribution checks and artifact uploads). Run `local_canonical_path_*` and
  Windows `fathomdb migrate` CLI smoke (`migrate_cli`) **unconditionally** (outside
  the `slice65-source` gate) and validate the job timeout budget with `fathomdb-cli`
  compilation included.

### Tier B — `cargo-nextest` Sharding, `sccache` & Build-Once Native Artifacts

- **`CI-REQ-06` (`cargo-nextest` per-process isolation + build-once archive sharding):**
  Adopt pinned `cargo-nextest` in `scripts/bootstrap.sh` and `.github/workflows/ci.yml`:
  - Commit `.config/nextest.toml` defining `[test-groups] serial-contended = { max-threads = 1 }`
    for genuinely contended OS lock/process/timing tests (`slice100_interruption`,
    `low_core`, `tc29`, `tc72`, `rss_delta_bounded`, plus any test classified during
    the 10-run local qualification soak).
  - Preserve `scripts/test-rust-workspace.sh`'s **explicit-mode-only contract** (no
    silent default; missing/unknown mode exits `2` per `dev/design/release.md` and
    `test_rust_workspace_gate.sh`). Add explicit `--nextest`, `--archive <path>`, and
    `--run-archive <path> --partition <spec>` modes alongside existing `--serial` and
    `--parallel-report`. Local `scripts/agent-test.sh` retains `--serial` until the
    5-consecutive-CI-pass `TC-74` retirement bar on `main` is met; amend
    `dev/design/release.md` in Slice 56 to document the phased `TC-74` nextest
    transition (keeping `rust-workspace-race-report` active until 5 green sharded CI
    runs accumulate on `main`).
  - In CI `verify-rust-build`: compile workspace test binaries once via
    `scripts/test-rust-workspace.sh --archive "$RUNNER_TEMP/workspace-tests.tar.zst"`
    (never running `--doc` inside `--archive` or `--run-archive`).
  - In CI `verify-rust-shard` (`1/4..4/4`): run
    `scripts/test-rust-workspace.sh --run-archive ... --partition hash:${{ matrix.shard }}/4`
    filtering out the 3 cargo-spawning tests (`compile_fail_provenance`,
    `slice55_explanation_hook_surface`,
    `ac32_fuzz_01_shipping_crates_have_zero_fuzz_dependencies`), which run alongside
    `cargo test --locked --workspace --doc` and `test_check_low_core_concurrency.sh`
    inside `verify-rust-doctests`.
  - Preserve exact bijection over the `232` workspace-unified targets verified by
    `scripts/check-test-target-coverage.py` (with the `35` feature-complete-only
    targets remaining owned by `scripts/test-feature-complete.sh` / `test-heavy-*-slice-suites`)
    and zero silent skips outside `scripts/test-skip-allowlist.toml`.
- **`CI-REQ-07` (`sccache` for Rust + C/C++ compilation reuse):**
  Wire pinned `mozilla-actions/sccache-action` (`version: "v0.20.1"`) with
  `RUSTC_WRAPPER=sccache`, `CARGO_INCREMENTAL=0`, and `SCCACHE_GHA_ENABLED=true`
  across all multi-feature Rust+C (`rusqlite` + `sqlite-vec`) jobs in `ci.yml`:
  `verify-fast`, `verify-rust-build`, `verify-rust-doctests`,
  `build-linux-test-artifacts`, `verify-ts`, `verify-heavy-slices`, `security`, and
  `default-embedder-tests` (with prebuilt `nextest` and cached `lychee` on `security`).
  Fail open gracefully on fork PRs where the Actions cache is read-only, and log
  `sccache --show-stats` (`if: always()`).
- **`CI-REQ-08` (Build-once Linux test artifacts preserving `default-embedder-tests` shipped parity):**
  In `build-linux-test-artifacts`, build under `$RUNNER_TEMP/fathomdb-test-artifacts/`:
  1. the candidate `--release` PyO3 wheel (`--features test-hooks,default-embedder,default-reranker`)
     plus `fathomdb` CLI and `fathomdb-inspector` binaries for `verify-python`, and
  2. the debug `fathomdb-napi` addon (`fathomdb.linux-x64-gnu.node` + `index.d.ts`)
     for `verify-ts` and `default-embedder-tests`,
  with a SHA-256 + candidate-SHA manifest verified fail-closed by consumers.
  Keep `default-embedder-tests`'s Python surface at **shipped parity (no `test-hooks`)**
  via `uv` + `sccache` (preserving `test_default_embedder_ci_contract.sh` and
  `test_use_default_embedder.py`'s `@pytest.mark.requires_test_hooks` skip), reuse the
  prebuilt debug N-API addon + `sccache` for its Rust steps, and run the 7 pure
  BGE-cache Node test files with bounded `-P 2` while keeping `release-surface.test.js`
  (which runs `cargo build --release`) isolated sequentially after them to avoid
  `target/release` lock contention.

---

## 3. Acceptance Criteria

- **`CI-AC-01` (Zero test/check loss — exact bijection):**
  Every Rust `#[test]` + doc-test, Python `pytest` test, TypeScript Node test,
  5-platform wheel-size gate (`baseline + 20 MB`), 5-platform native runtime smoke,
  Windows WAL/path/migrate check, security check, `markdownlint` (`docs_only`), and
  all 12 always-on governance/lint checks (including all 8 inline recurrence guards)
  continue to execute and gate merges after Slice 56. `scripts/check-test-target-coverage.py`
  and `scripts/check-agent-test-tier-totality.sh` pass with `0` unreached tests.
- **`CI-AC-02` (Workflow schema, branch-protection audit & lockstep contract guards green):**
  - `actionlint -config-file .github/actionlint.yaml .github/workflows/*.yml` exits `0`.
  - Read-only branch-protection check (`gh api repos/fathomadb/fathomdb/branches/main/protection`
    or rulesets) confirms no retired job name (`wheel-size-gate`,
    `windows-wal-checkpoint-diagnosis`, or individual consolidated governance jobs) is
    hard-pinned as a required status check without being updated in lockstep.
  - Every lockstep contract test enumerated in `design.md` §3 (across `scripts/tests/`,
    `scripts/check-design-lifecycle.py`, and `src/python/tests/test_workflow_yaml.py`)
    is updated in lockstep and passes.
- **`CI-AC-03` (`cargo-nextest` reliability & `TC-74` qualification):**
  - `cargo nextest list --locked --workspace` matches the `232` workspace-unified
    targets verified by `scripts/check-test-target-coverage.py` (excluding doc-tests,
    which run in `verify-rust-doctests`, and the `35` `test-feature-complete.sh`
    targets owned by dedicated feature suites) with `0` unexpected skips outside
    `scripts/test-skip-allowlist.toml`.
  - `scripts/test-rust-workspace.sh` rejects missing/unknown modes with exit `2`.
  - Local `cargo nextest run` passes **10 consecutive runs** with `0` flakes and `0`
    durability/lock failures; `dev/design/release.md` records the phased `TC-74`
    transition (keeping `rust-workspace-race-report` and local `--serial` until `>= 5`
    green sharded CI runs on `main`).
  - Local `cargo nextest archive` + 4-shard `--partition hash:1/4..4/4` (with the 3
    cargo-spawning tests filtered to `verify-rust-doctests`) executes with `0` failures
    and exact union of tests.
- **`CI-AC-04` (Python `pytest-xdist` receipt & TS N-API hermetic parity):**
  - `pytest -n auto -q src/python/tests` passes `100%` locally with `0` flakes, runs
    `_ensure_test_hooks_binding()` once on the controller (verified under both
    `FATHOMDB_TESTS_ALLOW_REBUILD=1` and `FATHOMDB_TESTS_PREBUILT_WHEEL=<wheel>`),
    keeps the git worktree clean (`git status --porcelain --untracked-files=all == ""`),
    and passes `scripts/tests/verify_python_test_hook_receipt.py`.
  - `verify-ts` runs `test:prebuilt` cleanly against staged `src/ts/*.node` +
    `index.d.ts`, `test_napi_build_hermetic.py --execute` preserves `index.d.ts` debug
    hook verification without redundant debug rebuilds, and `release.yml` sets
    `FATHOMDB_NAPI_CLEAN=1`.
- **`CI-AC-05` (Peak concurrency & runner-count reduction):**
  Static workflow inspection (verified by `test_ci_proportional_routing.py`) confirms
  on a full Rust+Python+TS push:
  - Standalone `wheel-size-gate` removed (`-5` cross-OS runners, `-2` macOS slots);
  - `windows-wal-checkpoint-diagnosis` merged into `windows-wal-attribution` (`-1`
    Windows runner);
  - 12 always-on governance/lint jobs consolidated into `governance-tree` +
    `governance-history` (`-10` VM boots; `markdownlint` remains `docs_only`);
  - Total initial wave jobs (before downstream fan-out) `<= 16` and peak concurrent
    jobs `<= 22` (down from `~31`).
- **`CI-AC-06` (Wall-clock headroom under `60m`):**
  Every split Linux `verify-*` job has explicit `timeout-minutes <= 35`
  (`verify-rust-shard <= 20`, `verify-rust-build <= 25`, `verify-rust-doctests <= 25`,
  `build-linux-test-artifacts <= 25`, `verify-python <= 25`, `verify-ts <= 20`,
  `verify-heavy-slices <= 35`, `verify` aggregator `<= 5`), targeting `< 20m` hosted CI
  critical path for `verify` (down from `~51m`), enforced by
  `scripts/tests/test_verify_ci_timeout_budget.sh`.
- **`CI-AC-07` (`sccache`, `uv`, and `rust-cache` correctness + fork fail-open):**
  - `Swatinem/rust-cache` uses `save-if: ${{ github.ref == 'refs/heads/main' }}` on PRs
    and `cache-targets: false` on `sccache`-owned and tiny jobs.
  - Local falsifiable fail-open test confirms `RUSTC_WRAPPER=sccache` with
    `SCCACHE_GHA_ENABLED=true` and unset `ACTIONS_CACHE_URL`/`ACTIONS_RUNTIME_TOKEN`
    falls back cleanly and compiles without error.
  - All Python CI jobs requiring `.venv` provision checkout-owned `.venv` via `uv`
    (verified by `verify_preflight()`), while `docs` uses `uv` for `mkdocs build --strict`.
- **`CI-AC-08` (Build-once artifact integrity & shipped parity):**
  `verify-python`, `verify-ts`, and `default-embedder-tests` download artifacts into
  `$RUNNER_TEMP`, verify SHA-256 + candidate SHA manifests (failing closed on tamper or
  mismatch), preserve shipped no-`test-hooks` Python parity in `default-embedder-tests`,
  and run `default-embedder-tests` Node suites cleanly with `release-surface.test.js`
  isolated from the `-P 2` BGE-cache pool.
- **`CI-AC-09` (Local verifier parity & zero regressions):**
  Full local `NPM_CONFIG_CACHE=/tmp/fathomdb-npm-cache ./scripts/agent-verify.sh`
  passes `100%` (`0` failed, `0` skipped, `0` excluded) on the committed Slice 56 tree.

---

## 4. Dependencies & Sequencing

- **Depends on:** Slices 50, 54, and 55 (`LANDED`).
- **Unblocks:** Slice 60 final refresh, merge `dev/0.8.34` → `main`, cross-OS `ci.yml`
  qualification, and HITL-gated `v0.8.34` publication.

## 5. Verification Plan

1. **Branch-protection audit + TDD lockstep contract tests:** Inspect `main` branch
   protection check names via `gh api`, update all lockstep CI contract tests in
   `design.md` §3 (`CI-AC-01..08`), and verify red → green.
2. **Local `nextest` 10× soak + 4-shard archive verification:** Run
   `scripts/test-rust-workspace.sh --archive`, 4-way `--run-archive --partition hash:1/4..4/4`,
   10 consecutive `cargo nextest run` passes, `cargo test --locked --workspace --doc`,
   and `scripts/check-test-target-coverage.py`.
3. **Local `pytest -n auto` + prebuilt wheel receipt + TS N-API + `sccache` fail-open + `actionlint`:**
   Verify controller-only `conftest.py` receipt under `xdist`, clean worktree under
   `$RUNNER_TEMP` staging, `test_napi_build_hermetic.py --execute`, `sccache` fail-open
   without Actions cache tokens, and `actionlint`.
4. **Full local gate:** `NPM_CONFIG_CACHE=/tmp/fathomdb-npm-cache ./scripts/agent-verify.sh`
   (`100%` green) + independent read-only adversarial diff review (`APPROVE`).
