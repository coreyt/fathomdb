---
title: FathomDB 0.8.34 Slice 50 Plan — Qualification Matrix, dm-flakey, Wheel Smoke & Exit/Combine Recipes
status: APPROVED
target_release: 0.8.34
slice: 50
date: 2026-12-02
---

# Slice 50 Plan — Qualification Matrix, `dm-flakey`, Wheel Smoke (`SM-AC-14`) & Exit/Combine Recipes

## 1. Goals & Non-Goals

### Goals

1. **Deliverable 1 — QEMU/KVM `dm-flakey` mid-`fathomdb migrate` power-loss cut-point (`SM-AC-05`, `PR-02`):**
   - Re-export `register_sqlite_vec_extension()` from `fathomdb-engine` under `#[cfg(feature = "operator")]` so `fathomdb-dmflakey-harness.rs` can query `SELECT count(*) FROM vector_default` on raw read-only `rusqlite::Connection` handles pre-`Engine::open` without `no such module: vec0`.
   - Extend `src/rust/crates/fathomdb-tc5-benchmark/src/bin/fathomdb-dmflakey-harness.rs` with `Scenario::MigrateCut` (`migrate_cut`) under `SyncMode::Full` (`PRAGMA synchronous = FULL`), placing both the pre-target golden fixture (`golden-0.8.32-schema39.sqlite` or `golden-0.8.30-schema37.sqlite`) and `--backup-dir` on `/mnt/flakey`, verifying real-data preconditions (`canonical_nodes > 0` on all fixtures; `vector_default > 0` on `v38`/`v39`, and `SELECT count(*) FROM vector_default` succeeding cleanly on `v37`), emitting deterministic oracle markers (`MIGRATE_START`, `READY_FOR_CUT migrate_start`, `INFLIGHT 1 migrate_step ...`, `ACK`/`ERR`), and implementing a dual-outcome pre-`Engine::open` post-reboot verifier:
     - *Outcome A (Rollback / partial chain):* `user_version < 40`, zero partial Schema-40 tables/triggers (`_fathomdb_schema_migrations` absent), `SELECT count(*) FROM vector_default` succeeds (and `count > 0` when source fixture had vectors), and re-running `migrate_to_current` completes cleanly to `40`.
     - *Outcome B (Atomic Commit):* `user_version == 40`, `_fathomdb_schema_migrations` ledger consistent.
     - Both outcomes (post-resume for A) verify: `PRAGMA foreign_key_check` empty, `_fathomdb_read_visibility_state` 64-char lower-hex `state_nonce` & `global_struct_nonce` (`coalescing = 0`), `audit_schema_39_sqlite_master`, all `BUILTIN_NON_VISIBILITY_TRIGGERS` present, `Engine::open` + `check_integrity(full: true)` clean, `inspect_data_plane_integrity` (`unbounded`) 0 findings, and `0` raw-byte occurrences of `CANARY_ERASED_PII` across `.sqlite`, `-wal`, and any verified backup.
   - Extend `scripts/run-dmflakey-campaign.sh` (`ALL_CASES`: 11 -> 13 cases adding `full_migrate_v39_poweroff` and `full_migrate_v37_drop_writes`; update `run_self_test` to assert 13 cases; stage golden fixtures into guest template with SHA-256 stamp; add dedicated `run_migrate_cut_case` plumbing `--source-fixture` and `--backup-dir`, and pass `--unbounded` in `verify_after_reboot`).
   - Add deterministic unit tests in `fathomdb-dmflakey-harness.rs` covering oracle parsing, Outcome A (rollback + resume), and Outcome B (atomic commit) against the real golden fixtures.
2. **Deliverable 2 — Packaged `fathomdb-cli` wheel golden-matrix smoke in CI & Release (`SM-AC-14`):**
   - Add `scripts/release/smoke/smoke-cli-wheel-migrate.sh`, `scripts/release/smoke/smoke-cli-wheel-migrate.ps1`, and shared Python verifier `scripts/release/smoke/cli_wheel_migrate_smoke.py` following `test_smoke_scripts.sh` conventions (`pip install --no-deps --no-index`, `smoke_complete=0` sentinel + EXIT cleanup, explicit `$LASTEXITCODE` guards in `.ps1`, isolated venv with `cargo`/`rustc` stripped from `PATH` without breaking system utilities) and verify end-to-end:
     - `golden-0.8.30-schema37.sqlite`, `golden-0.8.31-schema38.sqlite`, and `golden-0.8.32-schema39.sqlite` (preconditions: `canonical_nodes > 0` on all 3; `vector_default > 0` on `v38` and `v39`):
       - `fathomdb migrate --plan --json` (`mode == "plan"`, `status == "plan"`, zero byte mutation);
       - `fathomdb migrate --backup-dir <separate_dir> --json` (`status == "ok"`, `to_version == 40`);
       - `fathomdb migrate --allow-current --json` (`status == "already_current"`);
       - `fathomdb doctor migration-history --json` (`verb == "migration-history"`, `entries` target versions `[38, 39, 40]` for v37, `[39, 40]` for v38, `[40]` for v39);
       - `fathomdb doctor check-integrity --full --json` (clean);
       - `fathomdb doctor data-plane-integrity --max-work 1 --json` (step 1 omits `--resume`, subsequent steps pass `--resume <payload["report"]["nextCursor"]>` until `payload["report"]["complete"] == True`, asserting > 1 step and 0 findings) + `--unbounded --json` (0 findings), paired with read-only SQLite scope verification (`''` on v37/v38/v39 and `'tenant-alpha'` on v39).
     - On upgraded `v39 -> 40`:
       - `fathomdb migrate --restore`: refuses corrupt backup with matching recomputed `.sha256` leaving live DB byte-identical, then restores real pre-upgrade backup cleanly (matching original golden SHA-256), then re-migrates to 40;
       - `fathomdb export` fails closed with exit `70` and `code == "E_LOGICAL_EXPORT_PENDING_ERASURE"` (proving `HITL-3` preserved `phase = 'queued'` erasure end-to-end);
       - `fathomdb doctor compact --max-pages 64 --json`;
       - `fathomdb doctor safe-export` -> `fathomdb doctor verify-export`: clean exit `0` + 1-byte tamper exit `65`.
     - On upgraded `v38 -> 40` (7 vector rows, 0 pending erasures):
       - `fathomdb export` -> `fathomdb import` (`v2`, both directory and `.tar` modes, plus pre-existing `<out>.part` preservation on export refusal).
     - Synthetic `SCHEMA_VERSION + 1` (`41`) copy: exits `70`, exact byte-identical `.sqlite`, and **zero** leaked `.lock` file (`PR-06`).
   - Wire into `.github/workflows/release.yml` (`build-python-cli`, all 5 native runners) and `.github/workflows/ci.yml` (`native-artifact-runtime-validation` with full `target`/`command`/`manylinux` Maturin inputs, NOT `verify`/`verify-fast`), and update `ci.yml` `paths-filter` (`native_artifact_harness`) to route `src/python-cli/**`, `src/python-mcp/**`, `dev/fixtures/golden-*.sqlite`, and the new smoke scripts. Update `scripts/tests/test_ci_proportional_routing.py` and `scripts/check-release-contract-truth.py` in lockstep.
3. **Deliverable 3 — Tested Postgres + `pgvector` exit & multi-DB combine recipes (`R34-04`):**
   - Author `docs/operations/postgres-exit-and-combine.md` (wired into `mkdocs.yml` and `docs/operations/index.md` without altering `0.8.32` doc-truth claims) documenting:
     - Postgres + `pgvector` exit from `fathomdb export --include-vectors` using flat `v2` archive filenames (`canonical_nodes.ndjson`, `canonical_edges.ndjson`, `vectors.f32.bin`) with line-by-line NDJSON streaming + `manifest.json` SHA-256 verification into PostgreSQL DDL (`JSONB` properties, `vector(384)`).
     - Multi-DB combine streaming two verified `fathomdb.logical-export/v2` (`include_vectors: false`) archives line-by-line with:
       - `manifest.json` SHA-256 verification and fail-closed `physical_erasure_policy` mismatch refusal;
       - strict erasure-resurrection blocking via `dependency_closures.ndjson` (`cause == "source_erased"` / `root_kind == "source_bucket"`, `cause == "purged"` / `root_kind == "source_revision"`, plus optional operator denylist for 0-dependent erasures);
       - explicit conflict policies (`scope` isolation, `fail` vs deterministic `rename` on `logical_id`/`source_id` collisions, updating `canonical_edges.{from_id, to_id}` on `rename`);
       - global monotonic `operational_mutations.id` re-indexing, `write_cursor` offsetting across all cursor-bearing tables + `_fathomdb_commit_timestamps`, `closure_sequence` offsetting + `dependency_generation = max(gen_A, gen_B)`, and catalog deduplication (`projection_registry.ndjson`, `vector_kinds.ndjson`);
       - `fathomdb doctor check-integrity --full` + `data-plane-integrity --unbounded` + `fathomdb-inspector` admission on the combined store.
   - Add CI-runnable real-DB Python test suite `src/python/tests/test_slice50_postgres_exit_and_combine.py` exercising both recipes (positive + negative cases, ensuring the erased source in the resurrection negative test has a derived dependency so a completed closure row exists in `dependency_closures.ndjson`).
4. **Deliverable 4 — Slice 40 Carry-Forward Qualification Closures (TS Runtime + Scale Probes):**
   - **TypeScript full build & runtime gate:** Provision `src/ts/node_modules` and run `npm run typecheck`, `npm test` (`slice40-day2-ops.test.ts` + `sdk-surface-parity.test.ts`), and `npm run build` (final clean release build).
   - **Scale Probe 5B (`50k` rows):** Add `slice50_probe_5b_50k_compact_concurrent_readers_and_gdpr` in `src/rust/crates/fathomdb-engine/tests/slice40_day2_ops.rs` asserting `50k` seeded rows, `25k` erased rows, non-zero freelist precondition, `pages_reclaimed > 0`, measurable `.sqlite` file-size shrinkage (after `reader.join()` + `compact(0)` WAL flush), `PRAGMA secure_delete = ON`, zero blocked concurrent readers, and `0` raw GDPR canary bytes.
   - **Scale Probe 6A (concurrent writes + vectors + erasure + Inspector/verify-export):** Add `slice50_probe_6a_hot_backup_concurrent_writes_vectors_erasure_and_verify` in `src/rust/crates/fathomdb-engine/tests/slice40_day2_ops.rs` using a deterministic offline `Embedder` + `configure_vector_kind_for_test` + concurrent writer thread + `erase_source` + `drain`, asserting `vector_default` row count > 0 in the live store and clean snapshot verification (`check_integrity`, `data-plane-integrity`, SHA-256 / `verify_export_file` under `operator` or CLI `verify-export`), plus a matching hot-backup `fathomdb-inspector` preflight test in `src/inspector/tests/integration/admission.rs`.
   - **Real-data precondition discipline:** Every qualification/smoke/recipe test fails loudly on empty preconditions rather than allowing vacuous zero-row passes.
5. **Personal-agent kits (`HITL-2`):** Explicitly decoupled out of `0.8.34` per owner ruling `HITL-2`.

### Non-Goals

- Public docs version flip (`0.8.32 -> 0.8.34`) and final release publication (Slice 60).
- Live PostgreSQL server installation on CI runners (Postgres exit recipe is tested via real FathomDB export + streaming loader + DDL/parameterized-load verification).

## 2. Dependencies & Sequencing

- **Depends on:** Slices 30 (`fathomdb export`/`import` `v2`) and 40 (Day-2 Ops).
- **Unblocks:** Slice 60 (final qualification & publication).

## 3. TDD Implementation & Proportional Verification Plan

1. **Plan & Design Review Gate:** Read-only adversarial review by `research` (`Model: "pro"`), fix findings in ≤ 1 cycle, commit approved plan & design before coding.
2. **TDD Implementation (`RED -> GREEN -> Refactor`):**
   - Deliverable 1: Write failing unit tests for `Scenario::MigrateCut` in `fathomdb-dmflakey-harness.rs` -> re-export `register_sqlite_vec_extension` under `operator` -> implement `MigrateCut` + dual-outcome verifier + `scripts/run-dmflakey-campaign.sh` updates -> run `cargo test -p fathomdb-tc5-benchmark --bin fathomdb-dmflakey-harness`, `scripts/run-dmflakey-campaign.sh --self-test`, and live KVM `full_migrate_v39_poweroff,full_migrate_v37_drop_writes` (recording exact output or any host blocker honestly).
   - Deliverable 2: Write `smoke-cli-wheel-migrate.{sh,ps1}` + `cli_wheel_migrate_smoke.py` + update `ci.yml`, `release.yml`, `test_ci_proportional_routing.py`, `check-release-contract-truth.py` -> build `src/python-cli` wheel with `maturin build --release --locked` and run `smoke-cli-wheel-migrate.sh` locally -> run `actionlint`, `check-release-contract-truth.py`, `scripts/tests/test_release_contract_truth.sh`, `scripts/tests/test_smoke_scripts.sh`, and `test_ci_proportional_routing.py`.
   - Deliverable 3: Write `test_slice50_postgres_exit_and_combine.py` (failing first) -> author `docs/operations/postgres-exit-and-combine.md` + wire `mkdocs.yml` and `docs/operations/index.md` -> run `pytest src/python/tests/test_slice50_postgres_exit_and_combine.py`.
   - Deliverable 4: Provision `src/ts/node_modules` and run `npm run typecheck`, `npm test`, `npm run build`; add and run Probe 5B (`50k` rows) and Probe 6A (concurrent vector projection worker + `verify-export` + `fathomdb-inspector` preflight).
3. **Adversarial Code Review & Per-Slice Fast Guards:**
   - Independent read-only adversarial code review (`research`, `Model: "pro"`).
   - `cargo fmt --all -- --check`, `cargo clippy --offline` on touched crates, `check-module-boundaries.sh`, `check-sdk-surface-parity.py`, `check-release-smoke-sdk-compile.sh`, `check-low-core-concurrency.sh`, `agent-lint-md.sh`, `agent-lint-docs.sh`, `check-release-state-views.sh`.
4. **Status Record & Release State Update:**
   - Write `dev/plans/0.8.34/slice-50/status.md`, update `dev/plans/release-state-0.8.34.json` (`50 -> LANDED`, `next_slice -> 60`), regenerate views, verify clean `git status`, and commit on `dev/0.8.34`.
