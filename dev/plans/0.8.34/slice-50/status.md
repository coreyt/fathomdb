---
title: FathomDB 0.8.34 Slice 50 Status — Qualification Matrix, dm-flakey, Wheel Smoke & Exit/Combine Recipes
status: COMPLETE
target_release: 0.8.34
slice: 50
date: 2026-12-02
---

# Slice 50 Status — `QUALIFICATION-MATRIX` (`LANDED`)

- **Branch:** `dev/0.8.34`
- **Plan & Design Commit:** `1ebdf8196` (`APPROVE` on `FIX-1`, read-only `research` / `pro` reviewer)
- **Implementation Commit:** `f0547d5d2` (`APPROVE` on `FIX-1`, read-only `research` / `pro` reviewer); hardening follow-up `02f221d13`

## Deliverables Summary

1. **Deliverable 1 — QEMU/KVM `dm-flakey` mid-`fathomdb migrate` power-loss cut (`SM-AC-05`, `PR-02`):**
   - Extended `src/rust/crates/fathomdb-tc5-benchmark/src/bin/fathomdb-dmflakey-harness.rs` with `Scenario::MigrateCut`, deterministic mid-transaction `poweroff` cut via `arm_migrate_before_version_stamp_hook_for_test` (emitting `READY_FOR_CUT migrate_before_version_stamp` over a cloned oracle fd inside the uncommitted `BEGIN IMMEDIATE` migration transaction before `PRAGMA user_version = 40`), dual-outcome pre-`Engine::open` verifier (Outcome A hot-journal/WAL rollback + `vec0` health + verified-backup `fixture_sha256` match + clean resume; Outcome B atomic commit + `_fathomdb_schema_migrations` audit), fail-closed `SyncMode::Full` lost-ACK rejection, actual pre-recovery pending-erasure count query, `audit_schema_39_sqlite_master`, `BUILTIN_NON_VISIBILITY_TRIGGERS`, `PRAGMA foreign_key_check`, 64-hex visibility nonces, unbounded `data-plane-integrity`, and raw-byte `CANARY_ERASED_PII` scans across `.sqlite`, `-wal`, and verified backups (`backup_dir` + `resume/`).
   - Re-exported `register_sqlite_vec_extension()` from `fathomdb-engine` under `#[cfg(feature = "operator")]`.
   - Implemented a sound, cardinality-guarded Schema-37 pre-commit-timestamp `create_collection` `owner_kind = 'non_canonical'` backfill in `STEP_40_SQL` (`src/rust/crates/fathomdb-schema/src/schema/migrations.rs`, keeping historical `STEP_39_SQL` untouched), verified across empty `canonical_nodes`, `node-before-collection`, `37 -> 38 (writes) -> 39 -> 40`, and negative corruption-preservation tests (`slice50_step40_backfill_handles_all_schema37_shapes_and_preserves_corruption`).
   - Extended `scripts/run-dmflakey-campaign.sh` (`ALL_CASES`: 11 -> 13 with `full_migrate_v39_poweroff` and `full_migrate_v37_drop_writes`, `run_self_test` updated to 13, golden fixtures staged in guest template, `poweroff` guard asserting `SCENARIO_COMPLETE` was NOT reached prior to `QMP quit`).
   - **Live-verified:** `cargo test --offline -p fathomdb-tc5-benchmark --bin fathomdb-dmflakey-harness` (9/9 passed), `scripts/run-dmflakey-campaign.sh --self-test` (`SELF_TEST_OK cases=13`), and live QEMU/KVM campaign `scripts/run-dmflakey-campaign.sh --scenarios full_migrate_v39_poweroff,full_migrate_v37_drop_writes` (`passed=2/2 all_ok=True`; `full_migrate_v39_poweroff` `oracle.log` ends at `READY_FOR_CUT migrate_before_version_stamp` with zero `ACK` and zero `SCENARIO_COMPLETE`, proving true mid-transaction poweroff cut + clean hot-journal rollback + resume to Schema 40).

2. **Deliverable 2 — Packaged `fathomdb-cli` wheel golden-matrix smoke in CI & Release (`SM-AC-14`):**
   - Added `scripts/release/smoke/smoke-cli-wheel-migrate.sh`, `scripts/release/smoke/smoke-cli-wheel-migrate.ps1`, and shared `scripts/release/smoke/cli_wheel_migrate_smoke.py` covering `v37`/`v38`/`v39 -> 40`, `--plan`, `--backup-dir`, `--allow-current`, `--restore` (corrupt-with-valid-`.sha256` refusal + clean restore), `HITL-3` queued-erasure export refusal (exit `70` / `E_LOGICAL_EXPORT_PENDING_ERASURE`), `SCHEMA_VERSION + 1` (`41`) exit `70` + byte-identical + zero `.lock`, `migration-history`, `check-integrity --full`, multi-step `data-plane-integrity --max-work 1` (`--resume`) + `--unbounded`, `compact`, `safe-export`/`verify-export` (clean exit `0` + 1-byte tamper exit `65`), and `v2` `export`/`import` (dir + `.tar` + `<out>.part` preservation).
   - Wired into `.github/workflows/release.yml` (`build-python-cli`, all 5 native runners) and `.github/workflows/ci.yml` (`native-artifact-runtime-validation` + `paths-filter` `native_artifact_harness` for `src/python-cli/**`, `src/python-mcp/**`, `dev/fixtures/golden-*.sqlite`, and the smoke scripts), plus lockstep updates to `scripts/tests/test_ci_proportional_routing.py`, `scripts/check-release-contract-truth.py`, and `scripts/tests/test_smoke_scripts.sh`.
   - **Live-verified:** Built `fathomdb_cli` wheel via `maturin build --locked --offline` and passed `scripts/release/smoke/smoke-cli-wheel-migrate.sh` in a `PATH`-stripped venv; passed `actionlint`, `check-release-contract-truth.py`, `test_release_contract_truth.sh`, `test_ci_proportional_routing.py`, and `test_smoke_scripts.sh`.

3. **Deliverable 3 — Tested Postgres + `pgvector` exit & multi-DB combine recipes (`R34-04`):**
   - Authored `docs/operations/postgres-exit-and-combine.md` (wired into `mkdocs.yml` and `docs/operations/index.md` without modifying `0.8.32` doc-truth claims).
   - Added CI-runnable real-DB streaming Python test suite `src/python/tests/test_slice50_postgres_exit_and_combine.py` covering line-by-line NDJSON + chunked `vectors.f32.bin` streaming (lossless IEEE-754 `float32` `:.9g` + all 3 DDL tables + anonymous `logical_id = None`), `manifest.json` `sha256`/`byte_len` & `embedder_identity` verification, active-only `conflict_policy="fail"` vs. `"rename"` (with secondary rename collision refusal + edge endpoint, closure, and provenance remapping), global `operational_mutations.id` & `write_cursor` re-indexing, `physical_erasure_policy` mismatch refusal, scoped `(scope, value)` completed/purged-closure & denylist erasure-resurrection blocking, real `fathomdb-inspector` admission preflight, and `doctor check-integrity --full` + `data-plane-integrity --unbounded`.
   - **Live-verified:** `.venv/bin/python -m pytest -o pythonpath= -v src/python/tests/test_slice50_postgres_exit_and_combine.py` (6/6 passed), `agent-lint-docs.sh`, `mkdocs build --strict`, and `check-public-doc-truth.py`.

4. **Deliverable 4 — Slice 40 Carry-Forward Qualification Closures:**
   - **TypeScript full build & runtime gate:** Provisioned `src/ts/node_modules` via `npm ci --offline`, fixed 3 `freshDbPath()` call-site errors in `src/ts/tests/slice40-day2-ops.test.ts` and the relative `dev/fixtures` path in `src/ts/tests/slice20-opt-in-migrate.test.ts`, and verified `npm run typecheck`, `npm test` (697/697 passing after fixes, including `slice20-opt-in-migrate`, `slice40-day2-ops`, and `sdk-surface-parity`), and release `npm run build`.
   - **Scale Probes 5B & 6A:** Configured `[[test]] name = "slice40_day2_ops" required-features = ["operator", "test-hooks"]` in `src/rust/crates/fathomdb-engine/Cargo.toml` (verified with `check-test-target-coverage.py` and default-feature `cargo test --no-run --tests`). Added `Barrier`-synchronized `slice50_probe_5b_50k_compact_concurrent_readers_and_gdpr` (`50k` rows, `25k` erased across 25 source buckets, `freelist_before > 0`, `pages_reclaimed > 0`, byte shrinkage, `PRAGMA secure_delete = ON` verified on both engine and runtime handles, zero blocked readers, 0 raw GDPR canary bytes) and `slice50_probe_6a_hot_backup_concurrent_writes_vectors_erasure_and_verify` (deterministic offline `384`-d embedder, `vector_default >= 64` precondition on live and restored snapshots, concurrent writes + `drain` + `erase_source`, `.sha256` + `verify_export_file`, `check_integrity --full`, `data-plane-integrity --unbounded`) in `src/rust/crates/fathomdb-engine/tests/slice40_day2_ops.rs` (9/9 passed), plus `Barrier`-synchronized `slice50_probe_6a_hot_backup_with_vectors_and_concurrent_erasure_passes_inspector_preflight` in `src/inspector/tests/integration/admission.rs` (2/2 `probe_6a` tests passed).

## Verification & Fast Guards Summary

- `cargo fmt --all -- --check`: PASS
- `cargo clippy --offline -p fathomdb-schema -p fathomdb-engine -p fathomdb-tc5-benchmark -p fathomdb-inspector --all-targets -- -D warnings`: PASS
- `bash scripts/agent-lint-migrations.sh`: PASS
- `bash scripts/check-module-boundaries.sh`: PASS
- `python3 scripts/check-sdk-surface-parity.py`: PASS (`99` members / `60` canonical ops)
- `bash scripts/check-release-smoke-sdk-compile.sh`: PASS
- `bash scripts/check-low-core-concurrency.sh`: PASS (3 iterations, `cpus=0,1`)
- `bash scripts/agent-lint-shell.sh`: PASS
- `./scripts/agent-lint-md.sh` & `./scripts/agent-lint-docs.sh`: PASS
- `./scripts/check-release-state-views.sh`: PASS

## Open Items for Slice 60

- Public docs version flip (`0.8.32 -> 0.8.34`), full-workspace `./scripts/agent-verify.sh`, cross-OS CI verification on `main`, and separately HITL-authorized `v0.8.34` publication.
