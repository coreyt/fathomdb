---
title: FathomDB 0.8.33 Slice 50 Plan — Hybrid Rust Integration Test Binary Grouping
status: COMPLETE
target_release: 0.8.33
slice: 50
date: 2026-11-29
---

# Slice 50 Plan · `RUST-TEST-BINARY-GROUPING` (`0.8.33`)

> **Branch / Worktree:** `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33`.
> **Authorizing Rulings:** HITL Gate 1 ruling `G1-06` / `T-29` ([slice-9-triage.md](../prework/slice-9-triage.md)); scope `R33-07` in [plan.md](../plan.md) and [scope.md](../scope.md).
> **Prerequisite:** Slice 40 landed at `209ad5080`.

## Slice Prep Summary

This executable plan reduces `fathomdb-engine` integration test link targets from `323` (`456` workspace integration targets) to **`93`** binaries (`79` standalone + `14` grouped `tests/<group>/main.rs` crates covering `244` moved modules; `-71.2%` engine targets, `-50.4%` workspace targets) while guaranteeing zero cross-module process-global races (`std::env`, `configure_runtime`, `PR_SET_CHILD_SUBREAPER`, `/proc/self/{fd,task}`, `VmRSS`/`process_current_rss_bytes()`, unfiltered `current_exe()` RSS measurement, close-reopen `flock` vs sibling `Command::spawn()`, process-global test counters/traces, `explanation_finalization_hooks`), zero dropped tests, and zero gate drift.

## 1. Goals and Non-Goals

### Goals

1. **Eliminate Rust integration-test link bloat (`R33-07`):** Group `244` pure, race-free `src/rust/crates/fathomdb-engine/tests/*.rs` binaries strictly by `(required-features, #![cfg(...)])` equivalence class into `14` thematic `tests/<group>/main.rs` crates (`323 -> 93` engine binaries, `-71.2%`; `456 -> 226` workspace targets, `-50.4%`).
2. **Preserve all external callers and process-global isolation untouched:** Keep all `79` standalone targets at top-level `tests/<name>.rs` (`35` externally referenced / crate-root / process-isolation exempt + `9` irreducible singletons + `19` process-env mutators + `16` `configure_runtime` callers) so every external caller (`check-c1-conformance.sh`, `agent-security.sh`, `check-low-core-concurrency.sh`, `check-property-test-scaffolds.py`, `test_sqlite_dependency_contract.sh`, `scripts/perf-experiments/run-slice80-*.sh`, `tests/slice100-checkpoint/operator.py`, `experiments/scale_02_slice40.py`, `agent-test.sh`, `feature_complete.py`, `.github/workflows/{ci,perf-canonical}.yml`, `docs/contributing/index.md`) stays untouched and zero grouped crate mutates process-global `std::env`, calls `configure_runtime(...)`, asserts on process-global `VmRSS`, races on close-reopen `flock` vs sibling `Command::spawn()`, or races on process-global counters/traces (`clock_reads_for_test`, `GRAPH_EXPAND_SQL_STATEMENTS`, `slice71_search_statement_trace`, unfiltered `current_exe()` RSS re-exec).
3. **Eliminate shared test-hook races & guarantee 100% test bijection:** Convert `explanation_finalization_hooks` in `src/rust/crates/fathomdb-engine/src/test_hooks.rs` (test-only `#[cfg(feature = "test-hooks")]`) from single-slot `Mutex<Option<(ThreadId, Hook)>>` to `thread_local!` with a unit test; prove 1-to-1 preservation of every `(feature_set, original_stem::test_path)` across all `--tests` integration targets; regenerate `scripts/test-feature-matrix.toml`; and update `scripts/test-skip-allowlist.toml`, `dev/design/current-owner-authority.json`, `dev/design/{cross-cutting-change-checklist,perf-gates}.md`, and `scripts/tests/fixtures/test-seam-inventory.json` atomically.
4. **Drive cold and warm `./scripts/agent-verify.sh` toward `< 15 min`:** Pair with Slice 40's parallel `--no-run` precompilation and script optimizations; measure and record exact warm and cold/`fathomdb-engine`-edited full unconfined `./scripts/agent-verify.sh` timings (and if cold library rebuilds across multiple feature/profile legs remain the dominant bottleneck after link-target reduction, document the measured breakdown cleanly in `status.md`).

### Non-Goals

- No engine runtime behavior, Schema `39`, public Rust API, feature-flag, `required-features`, or `#![cfg(...)]` relaxation. (Only `src/rust/crates/fathomdb-engine/src/test_hooks.rs`'s `#[cfg(feature = "test-hooks")]` `explanation_finalization_hooks` is converted to `thread_local!`.)
- No disabling of `TC-74` serial execution (`--jobs 1 -- --test-threads=1` in `scripts/test-rust-workspace.sh --serial`) or `autotests = true` (required by `scripts/check-c1-conformance.sh`).
- No restructuring of other workspace crates (`fathomdb-mcp`, `fathomdb-schema`, `fathomdb-sdk`, `fathomdb-embedder`, `fathomdb-cli`) or `tests/support/` (`11` files) and `tests/fixtures/` (`20` entries).

## 2. Needs, Requirements, and Acceptance Criteria

| ID | Need / Requirement | Falsifiable Acceptance Criterion |
| --- | --- | --- |
| `S50-N1` | External gate, workflow, and process-global isolation contracts stay intact | All `79` standalone binaries compile and pass; `check-c1-conformance.sh`, `agent-security.sh`, `check-low-core-concurrency.sh`, `check-property-test-scaffolds.py`, `test_sqlite_dependency_contract.sh`, `test-slice100-checkpoint-operator`, `test_slice80_*`, and `check-design-lifecycle.py` exit `0`. |
| `S50-N2` | Strict equivalence-class preservation and zero cross-module process-global races | Every moved file preserves its exact effective `(required-features, cfg)` gate; `0` moved files call `std::env::{set_var,remove_var}` or `configure_runtime(`; `explanation_finalization_hooks` uses `thread_local!` with a concurrency unit test; `python3 scripts/check-test-target-coverage.py` exits `0` with zero drift after matrix/allowlist regeneration. |
| `S50-N3` | Zero-loss test preservation (`#[test]` and `#[ignore]` 1-to-1 bijection) | Automated pre/post per-target `--tests` listing across all `fathomdb-engine` matrix `[[entry]]` + `[[extra]]` + workspace feature sets confirms 100% 1-to-1 bijection keyed by `(feature_set, original_stem::test_path)` (preserving duplicate leaf names like `consolidate_provider::footprint_no_network_egress` vs `slice15_byo_llm_ingest::footprint_no_network_egress`) with zero missing, duplicate, or newly ignored tests. |
| `S50-N4` | Measured cold and warm verify performance | Measured unconfined `./scripts/agent-verify.sh` passes `64/64` suites (`0` failed, `0` skipped, `0` excluded) warm (`< 15 min` target) and after a `fathomdb-engine/src/lib.rs` touch (recording exact per-step cold + warm breakdown in `status.md`), plus `test-rust-workspace.sh --serial` and `--parallel-report` both pass. |

## 3. Architecture and Design

### 3.1 Exact Standalone Binary Inventory (`79` Standalone Targets)

All `79` standalone binaries stay untouched at top-level `src/rust/crates/fathomdb-engine/tests/<name>.rs`:

1. **Externally referenced & process/crate-root isolation exemptions (`35`):**
   - **C1 contract (`3`):** `slice15d_projection_registry`, `slice20_dense_readiness`, `slice25_registration_identity_inert` (`scripts/check-c1-conformance.sh`, `scripts/c1-conformance-pin.json`, `scripts/tests/test_check_c1_conformance.sh`).
   - **Security & scaffold lint (`2`):** `fts5_injection_safety` (`scripts/agent-security.sh` `AC-038`), `property_template` (`scripts/check-property-test-scaffolds.py` and `scripts/tests/test_check_property_test_scaffolds.sh`).
   - **Concurrency, `/proc/self`, `VmRSS`, `flock`, subreaper, process-global counter/trace & crate-root isolation (`15`):** `slice40_status_cache`, `slice41_frozen_read_stability` (`scripts/check-low-core-concurrency.sh`), `durability_open_path` (`/proc/self/{fd,task}` assertions), `slice50_logical_export_and_rebuild` (`/proc/self/{fd,task}` leak assertions), `slice60_fix2_runtime`, `slice60_fix3_runtime`, `slice60_fix4_rss` (process-global `VmRSS` / `process_current_rss_bytes()` assertions), `slice60_fix5_rss` (`src/graph_api.rs:187` unfiltered `current_exe()` isolated-process peak-RSS re-exec), `tc68_probe_fingerprint_cache` (immediate close-reopen `flock` vs sibling `Command::spawn()` FD inheritance), `slice15b_search_validity_recall` (process-global `CLOCK_READS`), `slice20_graph_evidence` (process-global `GRAPH_EXPAND_SQL_STATEMENTS`), `snippet_cost_receipt`, `snippet_search` (process-global `slice71_search_statement_trace`), `slice100_interruption` (`tests/slice100-checkpoint/operator.py` GDB/target contract + `PR_SET_CHILD_SUBREAPER`), `slice90_embed_dispatch` (injects crate-root `mod maintenance_admission` required by `src/embed_dispatch/core.rs`).
   - **CI workflows, perf & SQLite contract (`6`):** `eu5b_lockflip` (`.github/workflows/ci.yml`), `erasure_completeness` (`.github/workflows/ci.yml` Windows WAL jobs & `scripts/tests/test_windows_wal_*`), `perf_gates` (`.github/workflows/perf-canonical.yml`, `scripts/perf-experiments/*`, `scripts/tests/test_scale_ac013_matrix.sh`), `reader_pool` (`scripts/perf-experiments/run-slice80-{ac072,ac081}-cell.sh`, `run_gauntlet.py`, `test_slice80_*`), `slice40_status_performance` (`experiments/scale_02_slice40.py`), `tc76_vec0_long_metadata_delete` (`scripts/tests/test_sqlite_dependency_contract.sh`).
   - **CUDA / feature-complete / public doc callers (`3`):** `eu7_real_corpus_ac`, `slice72_concurrent_gpu` (`scripts/lib/feature_complete.py` `SLICE72_TARGET`), `slice50_fuzz_regressions` (`docs/contributing/index.md` documented `--test` CLI invocation).
   - **Slice 30 observer/diagnostic targets (`6`):** `slice30_g_observer`, `slice30_d_observer`, `slice30_d_state`, `slice30_d_commit`, `slice30_d_overlap`, `slice30_d_seed` (`scripts/agent-test.sh`).
2. **Irreducible non-exempt `(required-features, cfg)` singletons (`9`):**
   `durability_soak` (`unix`), `slice31_cuda_pool_x86` (`embed-cuda + x86_64 + linux`), `slice31_engine_close_cuda` (`embed-cuda + linux`), `slice50_fresh_open_cost` (`default-embedder + test-hooks`), `slice50_refusal_baseline` (`operator + test-hooks` cfg-only), `slice70_runtime_policy` (`["default-embedder"]`), `slice90_runtime_matrix` (`["test-hooks"]` + `linux`), `slice135_persistent_provider` (`["operator", "test-hooks"]` + `debug_assertions`), `tc5_vector_stage` (`["tc5-benchmark", "test-hooks"]`).
3. **Process-global `std::env::{set_var,remove_var}` mutators (`19` non-overlapping beyond `slice70_runtime_policy`):**
   Kept standalone to mathematically eliminate cross-module `setenv`/`getenv` UB and parallel env-var races: `gen_cross_backend_mean_fixture`, `lifecycle_observability`, `slice135_edge_explanation_row_error`, `slice15_byo_llm_ingest`, `slice20_fts_rank_stream`, `slice38_query_plans`, `slice40_cohort_prefilter`, `slice40_projected_fts_stream`, `slice40_reader_page_cache`, `slice41_query_scale`, `slice50_lightweight_controls`, `slice50_lightweight_hydration`, `slice50_open_report_capabilities`, `slice50_sync_mode`, `slice71_open_report`, `slice71_rerank_policy`, `slice71_search_statement_trace`, `slice75_feature_interactions`, `slice806_gpu_allocation_witness_report`.
4. **Process-global `configure_runtime(...)` callers (`16` non-overlapping beyond `perf_gates`):**
   Kept standalone to mathematically eliminate `RuntimeConfigurationError::TooLate` races with sibling raw `rusqlite::Connection::open*` fixture tests: `compatibility`, `pr_g0_identity`, `pr_g1_tokenizer_recall`, `pr_g3_read_collection`, `pr_g8_dangling_edges`, `provenance_mandatory`, `runtime_configuration`, `slice20_migrate_38_to_39`, `slice40_fresh_database_cutover`, `slice40_projection_generation`, `slice50_migrate_37_to_38`, `slice60_store_format`, `slice75_schema26_upgrade`, `slice95_visibility_coalescing`, `tc57_governed_write_race`, `truncate_wal`.

### 3.2 Equivalence-Class Partitioning of Remaining `244` Binaries (`14` Grouped Crates)

Cargo `required-features` enforces feature presence at target selection. Normalizing only redundant `#![cfg(...)]` predicates logically implied by `required-features` (`feature = "test-hooks"` and `any(debug_assertions, feature = "test-hooks")` inside `["test-hooks"]`; `all(debug_assertions, feature = "test-hooks")` / `all(feature = "test-hooks", debug_assertions)` -> `debug_assertions` inside `["test-hooks"]`; `all(feature = "operator", feature = "test-hooks")` / `all(feature = "test-hooks", feature = "operator")` / `feature = "test-hooks"` / `feature = "operator"` inside `["operator", "test-hooks"]`) yields `11` strict equivalence classes partitioned cleanly into `14` `tests/<group>/main.rs` crates (`244` moved modules; `79 + 244 = 323`; `79 + 14 = 93` binaries):

| Grouped Crate (`tests/<group>/main.rs`) | `required-features` | Hoisted `#![cfg(...)]` | Modules | Theme / Scope |
| --- | --- | --- | ---: | --- |
| `test_hooks_core` | `["test-hooks"]` | None | 39 | Core engine, cursors, providers, lifecycles, slices `5–38` |
| `test_hooks_search_eval` | `["test-hooks"]` | None | 39 | FTS, BM25F, ranking, vectors, corpus/IR eval, `vec1bench` |
| `test_hooks_projections` | `["test-hooks"]` | None | 37 | Projections, graph expand, `slice40–135`, `tc31–tc91` |
| `default_core` | `[]` | None | 33 | `error_taxonomy`, `op_store`, `pr_*`, schema/telemetry/contracts |
| `default_slices` | `[]` | None | 33 | Default `slice10–95` & `tc33` contract/parity suites |
| `op_hooks_suite` | `["operator", "test-hooks"]` | None | 33 | Physical erasure, `slice55–90`, `verify_embedder`, `slice60_fix4` |
| `test_hooks_debug` | `["test-hooks"]` | `debug_assertions` | 8 | `reader_dispatch`, `slice{21c,35,40,70,135}`, `tc91_projection_commit_hardening` |
| `cfg_only_test_hooks` | `[]` | `feature = "test-hooks"` | 5 | `exp_ac013_page_cache`, `slice{45,50,80}` |
| `operator_only` | `["operator"]` | None | 5 | `check_integrity`, `dump_{row_counts,schema}`, `safe_export`, `trace_source_ref` |
| `test_hooks_default_embedder` | `["test-hooks"]` | `feature = "default-embedder"` | 4 | `eu8_ir_validation`, `ir_c_fusion_experiment`, `ir_c_recall_run`, `pr9_concurrent_embed` |
| `cfg_only_default_embedder` | `[]` | `feature = "default-embedder"` | 2 | `nomic_smoke`, `pr9_embed_microbench` |
| `slice72_contracts` | `["default-embedder", "default-reranker", "slice72-test-hooks", "test-hooks"]` | None | 2 | `slice72_review_contract`, `slice72_telemetry_contract` |
| `default_reranker_suite` | `["default-reranker"]` | None | 2 | `pr_e2_rerank_passages`, `pr_g10_reranker_ce` |
| `migration_hooks_suite` | `["migration-test-hooks"]` | None | 2 | `pr_g1_tokenizer_crash_recovery`, `slice19_measurement` |

### 3.3 Rust Module-Grouping Mechanics and Safety Rules

1. **Shared `tests/support/` & `tests/fixtures/` preservation:** Keep `tests/support/*.rs` (`11` files) and `tests/fixtures/` (`20` entries) in place. In grouped crates, hoist each referenced support module once in `tests/<group>/main.rs` (`#[allow(dead_code)] #[path = "../support/<mod>.rs"] pub(crate) mod <mod>;`) and remove duplicate `#[path = "support/<mod>.rs"] mod <mod>;` declarations in moved submodules (replacing them with `use crate::<mod>;` where needed).
2. **Relative `include_str!` / `include_bytes!` adjustment (`18` moved files):** Moving `tests/foo.rs` -> `tests/<group>/foo.rs` adds one directory hop (`CARGO_MANIFEST_DIR` paths are unaffected):
   - `fixtures/...` -> `../fixtures/...` (`slice55_data_plane_integrity`, `slice55_explanation`, `slice55_wire`)
   - `../src/...` -> `../../src/...` (`slice35_virtual_mutation_manifest`, `slice60_fix1_wire`, `vec1bench_corpora`)
   - `../../../../conformance/...` -> `../../../../../conformance/...` (`slice41_context_pack`, `slice41_full_ids`, `slice41_query_stop_words`, `slice55_composed_integrity`)
   - `../../../../../{dev/fixtures,dev/vector-bench-corpora,README.md,docs}/...` -> `../../../../../../...` (`slice25_actuation`, `slice60_fix{1,2,3}_wire`, `slice60_fix4_projection`, `slice60_fix5_provenance`, `slice60_wire`, `slice72_telemetry_contract`, `vec1bench_corpora`)
   - `slice72_review_contract`: `slice72_concurrent_gpu.rs` -> `../slice72_concurrent_gpu.rs` and `support/slice72_gpu_telemetry.rs` -> `../support/slice72_gpu_telemetry.rs`.
3. **Inner attributes (`#![...]`):** Hoist `#![cfg(...)]` into `tests/<group>/main.rs` and strip redundant `#![cfg(...)]` from moved files. Move `perf_gates_devloop.rs`'s `#![allow(dead_code)]` to an outer `#[allow(dead_code)]` on `mod perf_gates_devloop;` in `main.rs`.
4. **Child self-re-exec (`current_exe()` `--exact` in `11` moved files):**
   - Add `child_exact_name(module_path!(), "<fn>")` in `tests/support/child_test.rs` stripping `<group>::` and update `Command::new(current_exe()).args(["--exact", ...])` in all `11` moved files (`lifecycle_reliability`, `projection_runtime`, `slice135_robustness_first`, `slice31_cuda_pool_settings`, `slice55_composed_integrity`, `slice82_recovery`, `slice83_availability`, `slice85_callbacks`, `slice85_crash`, `slice90_foreground_dispatch`, `slice90_projection_dispatch`).
   - **Stdout capture & crash-child leak safety (`feature_complete.py::scan_output`):** Never let a crash-child (`slice82_recovery`, `slice83_availability`, `slice85_crash`) inherit parent stdout (leaking `running 1 test` without `test result:` breaks `feature_complete.py`'s parser for subsequent tests in `op_hooks_suite`), and never use blocking `.stdout(Stdio::piped())` with `try_wait()` polling (`slice55_composed_integrity`). Use `.output()` (piped & drained) for synchronous child calls and a temp-file stdout/stderr sink (as in `slice90_foreground_dispatch.rs`) for `try_wait()`/crash-child spawns, asserting the captured child stdout contains `"running 1 test"` so filter mismatches fail loudly.
5. **Thread-local `explanation_finalization_hooks` (`src/rust/crates/fathomdb-engine/src/test_hooks.rs`):**
   - Convert `explanation_finalization_hooks::{BEFORE_TELEMETRY_LOCK, AFTER_TELEMETRY_LOCK}` from process-global single-slot `Mutex<Option<(ThreadId, Hook)>>` to `thread_local!` `RefCell<Option<Box<dyn Fn() + Send>>>` (matching `physical_erasure_hooks` in the same file) and add a unit test proving two concurrent threads arming `BEFORE_TELEMETRY_LOCK` simultaneously both fire without overwriting each other.
6. **Lockstep Cargo, allowlist, matrix, authority, and docs updates:**
   - `src/rust/crates/fathomdb-engine/Cargo.toml`: replace moved `[[test]]` stanzas with `14` grouped `[[test]]` stanzas (`name = "<group>"`, `required-features = [...]`; Cargo and `scripts/lib/test_targets.py` auto-resolve `tests/<group>/main.rs` while retaining `autotests = true` and all `79` standalone targets).
   - `scripts/test-skip-allowlist.toml`: rewrite all `9` moved entries keeping the full `fathomdb-engine::` prefix (`fathomdb-engine::<group>::<mod>::<test_path>`):
     - `eu8_ir_validation`, `ir_c_fusion_experiment`, `ir_c_recall_run`, `pr9_concurrent_embed` -> `fathomdb-engine::test_hooks_default_embedder::<mod>::<test>`
     - `pr9_embed_microbench` -> `fathomdb-engine::cfg_only_default_embedder::pr9_embed_microbench::pr9_microbench_watchdog_overhead`
     - `slice19_measurement` -> `fathomdb-engine::migration_hooks_suite::slice19_measurement::write_cursor_join_index_measurement`
     - `corpus_harness`, `ir_c_pooling_floor_gate` -> `fathomdb-engine::test_hooks_search_eval::<mod>::<test>`
     - `ir_c_cdf_run::cdf_runner_impl::ir_c_recall_cdf` -> `fathomdb-engine::test_hooks_search_eval::ir_c_cdf_run::cdf_runner_impl::ir_c_recall_cdf`
     - (`5` standalone entries `eu7_real_corpus_ac`, `gen_cross_backend_mean_fixture`, `slice31_engine_close_cuda`, `slice50_fresh_open_cost`, `slice72_concurrent_gpu` remain untouched.)
   - `dev/design/current-owner-authority.json`: update all `9` moved `implementation_witness` paths (`error_taxonomy.rs`, `op_store.rs`, `projection_runtime.rs`, `rebuild_projections.rs`, `slice18_retrieval_result_limits.rs`, `slice25_actuation.rs`, `slice45_nested_source_projections.rs`, `slice85_physical.rs`, `vector_contracts.rs`; leaving standalone `lifecycle_observability.rs` and `perf_gates.rs` untouched).
   - `dev/design/cross-cutting-change-checklist.md` (`slice38_erasure_and_audit.rs` at `L52`, `error_taxonomy.rs` at `L110`), `dev/design/perf-gates.md` (`perf_gates_devloop.rs`), and `scripts/tests/fixtures/test-seam-inventory.json`: update moved file paths in lockstep.
   - Regenerate `scripts/test-feature-matrix.toml` via `python3 scripts/lib/test_targets.py --write-matrix` (preserves `[[extra]]`, which covers `--lib` items).

## 4. TDD Implementation and Verification Plan

### Step 50.1 — RED Baseline Bijection Snapshot & Hook Concurrency Unit Test

1. Write a failing concurrency unit test in `src/rust/crates/fathomdb-engine/src/test_hooks.rs` proving two threads arming `explanation_finalization_hooks::BEFORE_TELEMETRY_LOCK` simultaneously both fire (RED on single-slot `Mutex`, GREEN after `thread_local!`).
2. Before moving any file, capture a per-integration-target baseline snapshot (`/tmp/slice50-baseline.json`) across every `fathomdb-engine` feature set in `scripts/test-feature-matrix.toml` (`[[entry]]` + `[[extra]]`) plus workspace unified `("operator", "test-hooks")` using `cargo test --locked -p fathomdb-engine --no-default-features [--features ...] --tests -- --list --format terse`, parsing `Running tests/<target>.rs` headers so every test is keyed by `(feature_set, original_stem::test_path)` (normal + `--ignored` separately, excluding `--lib` and `--examples`).

### Step 50.2 — GREEN Grouping Migration

1. Convert `explanation_finalization_hooks` to `thread_local!` and verify the new concurrency unit test turns GREEN.
2. Add `tests/support/child_test.rs` (`child_exact_name` + temp-file stdout helper) and update the `11` moved `current_exe()` files with piped/temp-file stdout capture and `"running 1 test"` assertions.
3. Create the `14` `tests/<group>/main.rs` crates, `git mv` the `244` files into their equivalence-class directories, adjust the `18` `include_str!`/`include_bytes!` relative paths, hoist `support/*` and `#![cfg(...)]`, and convert `perf_gates_devloop`'s `#![allow(dead_code)]`.
4. Update `Cargo.toml`, `scripts/test-skip-allowlist.toml`, `dev/design/current-owner-authority.json`, `dev/design/{cross-cutting-change-checklist,perf-gates}.md`, and `scripts/tests/fixtures/test-seam-inventory.json`; regenerate `scripts/test-feature-matrix.toml` via `python3 scripts/lib/test_targets.py --write-matrix`.

### Step 50.3 — Verification & Independent Adversarial Review

1. **Exact 1-to-1 bijection proof (`S50-N3`):** Re-run the Step 50.1 per-target `--tests` listing sweep into `/tmp/slice50-post.json`; for grouped targets `tests/<group>/main.rs`, map each listed `<mod>::<rest>` to `<mod>::<rest>` and for standalone targets `tests/<stem>.rs`, map `<test>` to `<stem>::<test>`. Assert **100% exact equality** against `/tmp/slice50-baseline.json` (both normal and ignored lists, zero missing, zero extra, duplicate leaf names preserved distinctly).
2. **Targeted & cross-cutting suite checks:**
   - `cargo test -p fathomdb-engine --features test-hooks --lib explanation_finalization_hooks`
   - `python3 scripts/check-test-target-coverage.py`
   - `python3 scripts/tests/test_test_targets.py`
   - `bash scripts/check-c1-conformance.sh`
   - `bash scripts/check-low-core-concurrency.sh`
   - `bash scripts/tests/test_sqlite_dependency_contract.sh`
   - `python3 scripts/check-property-test-scaffolds.py --root .`
   - `python3 scripts/check-design-lifecycle.py`
   - `python3 -m unittest discover -s tests/slice100-checkpoint -p 'test_*.py'`
   - `STRICT=1 AC037_LIVE_OPTIONAL=1 bash scripts/agent-security.sh`
   - `bash scripts/agent-lint-md.sh`
   - `bash scripts/test-rust-workspace.sh --serial` and `bash scripts/test-rust-workspace.sh --parallel-report`
3. **Cold + warm verify gate proof (unconfined host):** Commit or verify clean tree, run timed unconfined `AGENT_VERBOSE=1 bash scripts/agent-verify.sh` after touching `src/rust/crates/fathomdb-engine/src/lib.rs` (cold engine-edit rebuild) and again warm; record exact before/after binary counts (`323 -> 93`, workspace `456 -> 226`) and timings in `dev/plans/0.8.33/slice-50/status.md`.
4. **Independent `ROLE_REVIEWER` (`TIER_DEEP`, `Model: pro`) diff review:** Pass `VERDICT: APPROVE` before committing Slice 50 on `dev/0.8.33`.
