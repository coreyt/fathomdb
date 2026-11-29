---
title: FathomDB 0.8.33 Slice 50 Plan — Hybrid Rust Integration Test Binary Grouping
status: DRAFT_FOR_REVIEW
target_release: 0.8.33
slice: 50
date: 2026-11-28
---

# Slice 50 Plan · `RUST-TEST-BINARY-GROUPING` (`0.8.33`)

> **Branch / Worktree:** `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33`.
> **Authorizing Rulings:** HITL Gate 1 ruling `G1-06` / `T-29` ([slice-9-triage.md](../prework/slice-9-triage.md)); scope `R33-07` in [plan.md](../plan.md) and [scope.md](../scope.md).
> **Dependency:** Executes after Slice 40 (`SCRIPTS-AND-VERIFY-OPTIMIZATION`) lands; planning-only draft in Phase C.

## Slice Prep Summary

This executable Phase C plan reduces `fathomdb-engine` integration test link targets from `323` (`456` workspace integration targets, `2,015` `#[test]` attributes in `fathomdb-engine/tests/*.rs`) to `46` binaries (`22` exempt standalone + `9` irreducible `(required-features, #![cfg(...)])` singletons + `15` grouped `tests/<group>/main.rs` crates) with zero dropped tests, zero gate drift, and cold/warm `./scripts/agent-verify.sh` both `< 15 min`.

## 1. Goals and Non-Goals

### Goals

1. **Eliminate Rust integration-test link bloat (`R33-07`):** Group `292` unreferenced `src/rust/crates/fathomdb-engine/tests/*.rs` binaries strictly by `(required-features, #![cfg(...)])` equivalence class into `15` thematic `tests/<group>/main.rs` crates (`323 -> 46` engine binaries, `-85.8%`; `456 -> 179` workspace targets, `-60.7%`).
2. **Preserve all external callers untouched:** Keep all `22` externally referenced or crate-root-coupled binaries intact at top-level `tests/<name>.rs` so `scripts/check-c1-conformance.sh`, `scripts/agent-security.sh`, `scripts/check-low-core-concurrency.sh`, `scripts/check-property-test-scaffolds.py`, `scripts/tests/test_sqlite_dependency_contract.sh`, `scripts/agent-test.sh`, `scripts/lib/feature_complete.py`, `.github/workflows/ci.yml`, `.github/workflows/perf-canonical.yml`, and `docs/contributing/index.md` require zero test-target changes.
3. **Maintain exact feature/platform semantics and 100% test bijection:** Prove 1-to-1 preservation of every `(feature_set, leaf_test_name)` via pre/post `cargo test --list --format terse` across every matrix and workspace feature combination, regenerate `scripts/test-feature-matrix.toml`, and update `scripts/test-skip-allowlist.toml` and `dev/design/current-owner-authority.json` atomically.
4. **Push cold and warm verify below 15 minutes:** Pair with Slice 40's parallel `--no-run` precompilation and script optimizations so both warm and cold/`fathomdb-engine`-edited full unconfined `./scripts/agent-verify.sh` complete in `< 15 min`.

### Non-Goals

- No engine, Schema `39`, public Rust API, feature-flag, `required-features`, or `#![cfg(...)]` relaxation.
- No disabling of `TC-74` serial execution (`--jobs 1 -- --test-threads=1` in `scripts/test-rust-workspace.sh --serial`) or `autotests = true` (required by `scripts/check-c1-conformance.sh`).
- No restructuring of other workspace crates (`fathomdb-mcp` `36`, `fathomdb-schema` `29`, `fathomdb-sdk` `22`, `fathomdb-embedder` `19`, `fathomdb-cli` `15`) or `tests/support/` (`11` files) and `tests/fixtures/` (`20` entries).

## 2. Draft Needs, Requirements, and Acceptance Criteria

| ID | Need / Requirement | Falsifiable Acceptance Criterion |
| --- | --- | --- |
| `S50-N1` | External gate and workflow callers keep exact `--test` and file-path contracts | All `22` exempt binaries compile and pass; `check-c1-conformance.sh`, `agent-security.sh`, `check-low-core-concurrency.sh`, `check-property-test-scaffolds.py`, `test_sqlite_dependency_contract.sh`, and `check-design-lifecycle.py` exit `0`. |
| `S50-N2` | Strict equivalence-class preservation across all feature and platform profiles | Every moved file preserves its exact effective `(required-features, cfg)` gate; `python3 scripts/check-test-target-coverage.py` exits `0` with zero drift after matrix/allowlist regeneration. |
| `S50-N3` | Zero-loss test preservation (`#[test]` and `#[ignore]` bijection) | Automated pre/post `cargo test --list --format terse` diff across all `fathomdb-engine` matrix `[[entry]]` + `[[extra]]` + workspace feature sets confirms 100% bijection on `(feature_set, leaf_test_name)` with zero missing or newly ignored tests. |
| `S50-N4` | Cold and warm verify wall-clock under `15 min` | Measured unconfined `./scripts/agent-verify.sh` completes in `< 15 min` both warm and after a cold `fathomdb-engine/src/` source edit. |

## 3. Architecture and Draft Design

### 3.1 Exact Exempt and Standalone Binary Inventory (22 Exempt + 9 Singletons)

Repo-wide `git grep` across `scripts/`, `.github/`, `src/`, `tests/`, and `docs/` plus static AST/path analysis verified `4` necessary exemptions beyond `plan.md`'s initial `~18` estimate (`property_template`, `slice50_fuzz_regressions`, `durability_open_path`, `slice90_embed_dispatch`), plus `9` irreducible non-exempt singleton equivalence classes (`31` standalone targets total):

- **C1 contract (`3`):** `slice15d_projection_registry`, `slice20_dense_readiness`, `slice25_registration_identity_inert` (`scripts/check-c1-conformance.sh`, `scripts/c1-conformance-pin.json`, `scripts/tests/test_check_c1_conformance.sh`).
- **Security & scaffold lint (`2`):** `fts5_injection_safety` (`scripts/agent-security.sh` `AC-038`), `property_template` (`scripts/check-property-test-scaffolds.py` and `scripts/tests/test_check_property_test_scaffolds.sh` in `agent-lint.sh`).
- **Concurrency & process/crate-root isolation (`4`):** `slice40_status_cache`, `slice41_frozen_read_stability` (`scripts/check-low-core-concurrency.sh`), `durability_open_path` (its `serial_guard` inspects process-wide `/proc/self/fd` and `/proc/self/task` for zero `fathomdb-reader-*` threads, which would race unrelated modules under CI `rust-workspace-race-report` `--parallel-report`), and `slice90_embed_dispatch` (injects crate-root `mod maintenance_admission { pub(crate) use crate::callback; }` required by `src/embed_dispatch/core.rs`).
- **CI workflows, perf & SQLite contract (`4`):** `eu5b_lockflip` (`.github/workflows/ci.yml`), `erasure_completeness` (`.github/workflows/ci.yml` Windows WAL jobs and `scripts/tests/test_windows_wal_*`), `perf_gates` (`.github/workflows/perf-canonical.yml`, `scripts/perf-experiments/*`, `scripts/tests/test_scale_ac013_matrix.sh`, calls `configure_runtime(Diagnostics)`), `tc76_vec0_long_metadata_delete` (`scripts/tests/test_sqlite_dependency_contract.sh`).
- **CUDA / feature-complete / public doc callers (`3`):** `eu7_real_corpus_ac`, `slice72_concurrent_gpu` (`scripts/lib/feature_complete.py` `SLICE72_TARGET`, `slice72_review_contract.rs`), `slice50_fuzz_regressions` (`docs/contributing/index.md` documented `--test` CLI invocation).
- **Slice 30 observer/diagnostic targets (`6`):** `slice30_g_observer`, `slice30_d_observer`, `slice30_d_state`, `slice30_d_commit`, `slice30_d_overlap`, `slice30_d_seed` (`scripts/agent-test.sh`).
- **Irreducible non-exempt singletons (`9`):** `durability_soak` (`unix`), `slice31_cuda_pool_x86` (`embed-cuda + x86_64 + linux`), `slice31_engine_close_cuda` (`embed-cuda + linux`, `platform-excluded` in `test-skip-allowlist.toml`), `slice50_fresh_open_cost` (`default-embedder + test-hooks`), `slice50_refusal_baseline` (`operator + test-hooks` cfg-only), `slice70_runtime_policy` (`["default-embedder"]`), `slice90_runtime_matrix` (`["test-hooks"]` + `linux`), `slice135_persistent_provider` (`["operator", "test-hooks"]` + `debug_assertions`), `tc5_vector_stage` (`["tc5-benchmark", "test-hooks"]`).

### 3.2 Equivalence-Class Partitioning of Remaining 292 Binaries (15 Grouped Crates)

Cargo `required-features` enforces feature presence at target selection. Normalizing only redundant `#![cfg(...)]` predicates already logically implied by a target's `required-features` (e.g., `#![cfg(feature = "test-hooks")]` or `#![cfg(any(debug_assertions, feature = "test-hooks"))]` inside `required-features = ["test-hooks"]`, and `#![cfg(all(feature = "operator", feature = "test-hooks"))]` inside `["operator", "test-hooks"]`) collapses `16` multi-file + `1` redundant-cfg singleton (`slice75_schema26_upgrade`) into `12` strict classes split cleanly into `15` `tests/<group>/main.rs` crates (`292` moved modules):

| Grouped Crate (`tests/<group>/main.rs`) | `required-features` | Hoisted `#![cfg(...)]` | Modules | Theme / Scope |
| --- | --- | --- | ---: | --- |
| `test_hooks_core` | `["test-hooks"]` | None | 46 | Core engine, cursors, providers, lifecycles, slices `5–38` |
| `test_hooks_search_eval` | `["test-hooks"]` | None | 46 | FTS, BM25F, ranking, vectors, corpus/IR eval, `vec1bench` |
| `test_hooks_projections` | `["test-hooks"]` | None | 45 | Projections, graph expand, `slice40–135`, `tc31–tc91` |
| `default_core` | `[]` | None | 38 | Compatibility, `error_taxonomy`, `op_store`, `pr_*`, `runtime_configuration` |
| `default_slices` | `[]` | None | 38 | Default `slice10–95` & `tc33` contract/parity suites |
| `op_hooks_suite` | `["operator", "test-hooks"]` | None | 38 | Physical erasure, `slice55–100`, `verify_embedder`, `slice60_fix3/4` |
| `test_hooks_debug` | `["test-hooks"]` | `debug_assertions` | 9 | `reader_{dispatch,pool}`, `slice{21c,35,40,70,135}`, `tc91_projection_commit_hardening` |
| `cfg_only_test_hooks` | `[]` | `feature = "test-hooks"` | 7 | `exp_ac013_page_cache`, `slice{45,50,60_fix5_rss,80,135}` |
| `operator_only` | `["operator"]` | None | 6 | `check_integrity`, `dump_{row_counts,schema}`, `safe_export`, `trace_source_ref`, `truncate_wal` |
| `test_hooks_default_embedder` | `["test-hooks"]` | `feature = "default-embedder"` | 5 | `eu8_ir_validation`, `gen_cross_backend_mean_fixture`, `ir_c_*`, `pr9_concurrent_embed` |
| `default_reranker_suite` | `["default-reranker"]` | None | 4 | `pr_e2_rerank_passages`, `pr_g10_reranker_ce`, `slice71_{open_report,rerank_policy}` |
| `migration_hooks_suite` | `["migration-test-hooks"]` | None | 3 | `pr_g1_tokenizer_{crash_recovery,recall}`, `slice19_measurement` |
| `migration_op_hooks` | `["migration-test-hooks", "operator", "test-hooks"]` | None | 3 | `slice20_migrate_38_to_39`, `slice50_migrate_37_to_38`, `slice75_schema26_upgrade` |
| `cfg_only_default_embedder` | `[]` | `feature = "default-embedder"` | 2 | `nomic_smoke`, `pr9_embed_microbench` |
| `slice72_contracts` | `["default-embedder", "default-reranker", "slice72-test-hooks", "test-hooks"]` | None | 2 | `slice72_review_contract`, `slice72_telemetry_contract` |

### 3.3 Rust Module-Grouping Mechanics and Safety Rules

1. **Shared `tests/support/` & `tests/fixtures/` preservation:** Keep `tests/support/*.rs` (`11` files) and `tests/fixtures/` (`20` entries) in place (`fathomdb-cli` and Python EARP parity tests depend on them). In moved crates, hoist shared support modules once in `tests/<group>/main.rs` (`#[allow(dead_code)] #[path = "../support/<mod>.rs"] pub(crate) mod <mod>;`) so `crate::live::require_live_or_skip` resolves automatically in all `6` eval/embedder submodules and each helper compiles once per crate:

      ```rust
      // Example tests/test_hooks_default_embedder/main.rs
      #![cfg(feature = "default-embedder")]

      #[allow(dead_code)]
      #[path = "../support/live.rs"]
      pub(crate) mod live;
      #[allow(dead_code)]
      #[path = "../support/corpus_subset.rs"]
      pub(crate) mod corpus_subset;

      mod eu8_ir_validation;
      mod gen_cross_backend_mean_fixture;
      mod ir_c_fusion_experiment;
      mod ir_c_recall_run;
      mod pr9_concurrent_embed;
      ```

2. **Relative `include_str!` / `include_bytes!` adjustment (`20` moved files):** Moving `tests/foo.rs` -> `tests/<group>/foo.rs` adds one directory hop (`CARGO_MANIFEST_DIR` paths are unaffected):
   - `fixtures/...` -> `../fixtures/...` (`compatibility`, `slice55_data_plane_integrity`, `slice55_explanation`, `slice55_wire`)
   - `../src/...` -> `../../src/...` (`slice35_virtual_mutation_manifest`, `slice60_fix1_wire`, `vec1bench_corpora`)
   - `../../../../conformance/...` -> `../../../../../conformance/...` (`slice41_context_pack`, `slice41_full_ids`, `slice41_query_stop_words`, `slice55_composed_integrity`)
   - `../../../../../{dev/fixtures,dev/vector-bench-corpora,README.md,docs}/...` -> `../../../../../../...` (`slice25_actuation`, `slice60_fix{1,2,3}_wire`, `slice60_fix4_projection`, `slice60_fix5_{provenance,rss}`, `slice60_wire`, `slice72_telemetry_contract`, `vec1bench_corpora`)
   - `slice72_review_contract`: `slice72_concurrent_gpu.rs` -> `../slice72_concurrent_gpu.rs` and `support/slice72_gpu_telemetry.rs` -> `../support/slice72_gpu_telemetry.rs`.
3. **Inner attributes (`#![...]`):** Hoist `#![cfg(...)]` into `tests/<group>/main.rs` and strip redundant `#![cfg(...)]` from moved files. Move `perf_gates_devloop.rs`'s `#![allow(dead_code)]` to an outer `#[allow(dead_code)]` on `mod perf_gates_devloop;` in `main.rs`.
4. **Child self-re-exec (`current_exe()` `--exact` in `16` moved files):** Inside `tests/<group>/main.rs` with `mod foo;`, libtest registers `fn bar` as `foo::bar`, while `module_path!()` evaluates to `<group>::foo`. Add `child_exact_name(module_path!(), "<fn>")` in `tests/support/` stripping `<group>::` and update `Command::new(current_exe()).args(["--exact", ...])` in all `16` moved files (`lifecycle_{observability,reliability}`, `projection_runtime`, `runtime_configuration`, `slice100_interruption`, `slice135_robustness_first`, `slice31_cuda_pool_settings`, `slice40_fresh_database_cutover`, `slice55_composed_integrity`, `slice60_store_format`, `slice82_recovery`, `slice83_availability`, `slice85_{callbacks,crash}`, `slice90_{foreground,projection}_dispatch`), asserting child stdout contains `"running 1 test"` so filter mismatches fail loudly:

      ```rust
      pub(crate) fn child_exact_name(module_path: &str, test_fn: &str) -> String {
          match module_path.split_once("::") {
              Some((_, submod)) => format!("{submod}::{test_fn}"),
              None => test_fn.to_owned(),
          }
      }
      ```

5. **Process-global env, SQLite latch, and fault-hook isolation:**
   - Wrap `std::env::set_var` / `remove_var` in `5` unguarded moved files (`slice135_edge_explanation_row_error`, `slice15_byo_llm_ingest`, `slice38_query_plans`, `slice40_reader_page_cache`, `slice75_feature_interactions`) in an RAII `Drop` guard so assertion panics restore env vars.
   - Confirm no moved test opens a raw `rusqlite::Connection::open*` before `Engine::open` / `configure_runtime(Performance)` (explicitly guarding `slice6_tokenizer_experiment` and `ir_c_gold_diagnostics` when opted in).
   - Ensure global fault hooks (`slice55_explanation`, `slice60_graph_expand`, `slice82_*`, `slice85_*`) reset on drop/panic.
6. **Lockstep Cargo, allowlist, matrix, and authority updates:**
   - `src/rust/crates/fathomdb-engine/Cargo.toml`: replace moved `[[test]]` stanzas with grouped `[[test]]` stanzas (`name = "<group>"`, `required-features = [...]`; Cargo and `scripts/lib/test_targets.py` auto-resolve `tests/<group>/main.rs` while retaining `autotests = true`, `22` exempt targets, and `9` singleton targets).
   - `scripts/test-skip-allowlist.toml`: rewrite all `10` moved entries to `<group>::<mod>::<test_path>`:
     - `eu8_ir_validation`, `ir_c_fusion_experiment`, `ir_c_recall_run`, `pr9_concurrent_embed`, `gen_cross_backend_mean_fixture` -> `test_hooks_default_embedder::<mod>::<test>`
     - `pr9_embed_microbench` -> `cfg_only_default_embedder::pr9_embed_microbench::pr9_microbench_watchdog_overhead`
     - `slice19_measurement` -> `migration_hooks_suite::slice19_measurement::write_cursor_join_index_measurement`
     - `corpus_harness`, `ir_c_pooling_floor_gate` -> `test_hooks_search_eval::<mod>::<test>`
     - `ir_c_cdf_run::cdf_runner_impl::ir_c_recall_cdf` -> `test_hooks_search_eval::ir_c_cdf_run::cdf_runner_impl::ir_c_recall_cdf`
   - `dev/design/current-owner-authority.json`: update moved `implementation_witness` paths (`slice25_actuation.rs`, `error_taxonomy.rs`, `slice85_physical.rs`, `lifecycle_observability.rs`, `op_store.rs`, `projection_runtime.rs`, `vector_contracts.rs`, plus any retained witnesses) to `src/rust/crates/fathomdb-engine/tests/<group>/<name>.rs`.

## 4. Prerequisites Discovered

1. **Exact matrix generator command (`--write-matrix`):** `scripts/check-test-target-coverage.py` is check-only and accepts no `--write-matrix` flag; the actual matrix writers are `python3 scripts/lib/test_targets.py --write-matrix` (`[[entry]]`) and `scripts/test-feature-complete.sh --write-matrix` (`[[extra]]` on RTX 3090 CUDA hosts).
2. **`4` extra standalone binaries required beyond `plan.md`'s `~18` estimate:** `property_template`, `slice50_fuzz_regressions`, `durability_open_path`, and `slice90_embed_dispatch`, plus `9` irreducible non-exempt singletons (`46` total engine binaries vs `plan.md`'s pre-audit `~30`).
3. **`dev/design/current-owner-authority.json` lockstep coupling:** `scripts/check-design-lifecycle.py` hard-fails on missing `implementation_witness` file paths during `agent-lint-md.sh` and CI.
4. **Slice 40 prerequisite:** Wait for Slice 40 to retire historical `scripts/tests/test_slice90_*.py`, `test_slice85_final_gate.py`, and `check-runtime-checkpoints.py` before moving those tests.

## 5. TDD Implementation and Verification Plan

### Step 50.1 — RED Baseline Bijection Snapshot

Before moving any file, run a read-only listing sweep over every `(crate = "fathomdb-engine", features)` `[[entry]]` and `[[extra]]` set in `scripts/test-feature-matrix.toml` plus workspace unified features (`operator,test-hooks`) and store `/tmp/slice50-baseline.json`:

```bash
python3 - <<'PY' > /tmp/slice50-baseline.json
import json, subprocess, tomllib
from pathlib import Path

matrix = tomllib.loads(Path("scripts/test-feature-matrix.toml").read_text())
sets = sorted({tuple(e["features"]) for t in ("entry", "extra") for e in matrix.get(t, []) if e["crate"] == "fathomdb-engine"} | {("operator", "test-hooks")})
out = {}
for fs in sets:
    cmd = ["cargo", "test", "--locked", "-p", "fathomdb-engine", "--no-default-features"]
    if fs:
        cmd += ["--features", ",".join(fs)]
    run_normal = subprocess.run(cmd + ["--", "--list", "--format", "terse"], check=True, capture_output=True, text=True).stdout
    run_ignored = subprocess.run(cmd + ["--", "--ignored", "--list", "--format", "terse"], check=True, capture_output=True, text=True).stdout
    out[",".join(fs)] = {
        "tests": sorted(l[:-6] for l in run_normal.splitlines() if l.endswith(": test")),
        "ignored": sorted(l[:-6] for l in run_ignored.splitlines() if l.endswith(": test")),
    }
print(json.dumps(out, indent=2))
PY
```

### Step 50.2 — GREEN Grouping Migration

1. Add `child_exact_name` helper and RAII `Drop` env guards; update `16` moved `current_exe()` files and `5` unguarded env-mutating files.
2. Create the `15` `tests/<group>/main.rs` crates, `git mv` the `292` files into their equivalence-class directories, adjust the `20` `include_str!`/`include_bytes!` relative paths, hoist `support/*` and `#![cfg(...)]`, and convert `perf_gates_devloop`'s `#![allow(dead_code)]`.
3. Update `Cargo.toml`, `scripts/test-skip-allowlist.toml`, and `dev/design/current-owner-authority.json`; regenerate `scripts/test-feature-matrix.toml` via `python3 scripts/lib/test_targets.py --write-matrix` (plus `scripts/test-feature-complete.sh --write-matrix` when on a CUDA host).

### Step 50.3 — Independent Verification (`ROLE_VERIFIER`)

1. **Zero-loss bijection proof:** Re-run the Step 50.1 listing sweep into `/tmp/slice50-post.json`, strip `<mod>::` from tests inside the `15` grouped crates, and assert **100% set equality** against `/tmp/slice50-baseline.json` for every `(feature_set, leaf_test_name)` and `ignored` set.
2. **Targeted & cross-cutting suite checks:**
   - `python3 scripts/check-test-target-coverage.py`
   - `python3 scripts/tests/test_test_targets.py`
   - `bash scripts/check-c1-conformance.sh`
   - `bash scripts/check-low-core-concurrency.sh`
   - `bash scripts/tests/test_sqlite_dependency_contract.sh`
   - `python3 scripts/check-property-test-scaffolds.py --root .`
   - `python3 scripts/check-design-lifecycle.py`
   - `STRICT=1 AC037_LIVE_OPTIONAL=1 bash scripts/agent-security.sh`
   - `bash scripts/agent-lint-md.sh`
   - `bash scripts/test-rust-workspace.sh --serial` and `--parallel-report`
3. **Cold + warm `< 15 min` verify gate proof (unconfined host):** Touch `src/rust/crates/fathomdb-engine/src/lib.rs` (or `cargo clean -p fathomdb-engine`) and run timed `./scripts/agent-verify.sh` (cold/engine-edited), then immediately run timed warm `./scripts/agent-verify.sh`; confirm `< 15 min` on both and record exact before/after binary counts (`323 -> 46`, workspace `456 -> 179`) and timings in `dev/plans/0.8.33/slice-50/status.md`.
4. **Adversarial review (`ROLE_REVIEWER`, `TIER_DEEP`):** Review complete diff and `status.md` receipt before committing on `dev/0.8.33`.
