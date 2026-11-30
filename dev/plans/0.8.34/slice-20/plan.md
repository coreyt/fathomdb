---
title: FathomDB 0.8.34 Slice 20 Plan — Schema 40, auto_vacuum Bootstrap, .lock Hardening, Un-gated MigrationChainRunner & SDK Opt-In
status: ACTIVE
target_release: 0.8.34
slice: 20
date: 2026-11-30
---

# Slice 20 Plan — Schema 40, `auto_vacuum` Bootstrap, `.lock` Hardening, Un-gated `MigrationChainRunner` & SDK Opt-In

## 1. Goals & Non-Goals

### Goals

1. **Schema 40, `_fathomdb_schema_migrations` ledger & fresh `auto_vacuum = INCREMENTAL` bootstrap (`SM-REQ-08`, `SM-AC-07`, `PR-05` bootstrap):**
   - Bump `SCHEMA_VERSION` `39 -> 40` (literal in `fathomdb-schema/src/lib.rs`), `DROP TABLE IF EXISTS _fathomdb_migrations;`, create `_fathomdb_schema_migrations` with strict `CHECK` constraints, update `TABLE_MANIFEST` + `src/inspector/src/admission.rs` + Inspector tests (`scope.rs`, `admission.rs`) + `v1` fuzz fixtures (`"schema_version": 40`) in lockstep.
   - Set `PRAGMA auto_vacuum = INCREMENTAL` on fresh Schema-40 databases (`before == 0 && schema_empty`) strictly before `PRAGMA journal_mode = WAL` and table DDL in both `open_locked` (`open.rs`) and `fathomdb_schema::migrate_with_event_sink` (unblocking both Slice 30 `fathomdb import` and Slice 40 `Engine::compact`).
2. **`.lock` symlink/reparse hardening & refusal cleanup (`PR-06`, `SM-REQ-01`, `SM-REQ-05`, `SM-AC-01`, `SM-AC-03`):**
   - Wire `[target.'cfg(unix)'.dependencies] libc = "0.2"` (removing `"dep:libc"` from `test-hooks`!) and `[target.'cfg(windows)'.dependencies] windows-sys = "0.61.2"` (matching existing `Cargo.lock` entry to avoid a 4th version) in `fathomdb-engine/Cargo.toml`.
   - Centralize `O_NOFOLLOW | O_CLOEXEC` / `FILE_ATTRIBUTE_REPARSE_POINT` lock helpers across `open.rs`, `operator/data_plane.rs`, `migration_runner`, and `src/inspector/src/admission.rs`; fix `open_with_migrations` to call `pending_lock.cleanup_if_created()` on all admission & policy refusals.
3. **Un-gated `MigrationChainRunner` & `StepMetadata` (`PR-02`, `HITL-1`, `HITL-3`, `SM-REQ-02..10`, `SM-AC-02..11`):**
   - Implement leaf-crate `StepMetadata` + `UPGRADE_STEPS` (`37->38`, `38->39`, `39->40`) in `fathomdb-schema`.
   - Move core `MigrationChainRunner`, pre-chain streaming backup/SHA-256 helper, and post-migration verification helpers out of `#[cfg(feature = "operator")]` into un-gated `pub(crate)` internal module(s) (`migration_runner`), leaving only CLI report wrappers & legacy `migrate_37_to_38`/`migrate_38_to_39` exports behind `operator`, registered in `dev/tools/module-boundary-policy.txt` with zero new `configuration-feature`/`configuration-case` (`16/16` ceiling) and zero `open <-> migration_runner` cycles across all 128 `ConfigSpace` points.
   - Implement Stages 1–8 (`--plan`/`--dry-run`, `--allow-current`, `--restore`, `phase = 'queued'` preservation, Stage-2/Stage-7 edge-endpoint parity, `--backup-dir != canonical_db.parent()`, post-truncate free space, single atomic `.part` `64 KiB` streaming backup, `secure_delete=ON`/`synchronous=FULL`/`foreign_keys=OFF`, `DELETE FROM _tmp` before `DROP TABLE _tmp`, `MigrationVisibilityCoalesceGuard`, per-step fault hook, rollback + close, `PRAGMA foreign_key_check`, exit `65` backup preservation, `fathomdb doctor migration-history`).
4. **Opt-in SDK `Engine.open(..., migrate=True, migrate_backup_dir=...)` (`HITL-1`):**
   - Place `migrate: bool` (default `false`) and `migrate_backup_dir: Option<PathBuf>` consistently on **`OpenOptions` / top-level `Engine.open`** across Rust (`fathomdb-engine::OpenOptions` / `fathomdb-sdk::OpenOptions`), Python (`Engine.open(..., migrate=False, migrate_backup_dir=None)`), and TypeScript (`EngineOpenOptions { migrate?, migrateBackupDir? }`) — **never** on `EngineConfig` (preserving persisted/runtime config purity).
   - Default `Engine::open` stays `CurrentOnly` fail-closed. When `migrate = true`, `migrate_backup_dir` MUST be explicitly provided (fail-closed if omitted — no implicit hidden directories). Populate `OpenReport.{schema_version_before, schema_version_after, migration_steps}`, map `MigrateError -> EngineOpenError` across all 7 SDK layers, and verify `fathomdb-mcp` stays strictly fail-closed `CurrentOnly`.
5. **Rust-backed migration linter (`SM-REQ-12`, `SM-AC-15`):**
   - Delete 11 stale `src/rust/crates/fathomdb-schema/migrations/*.sql` files and `scripts/agent-lint-migrations.py`; implement `fathomdb_schema::lint_migrations` tested in `tests/migration_lint.rs`; update `scripts/agent-lint-migrations.sh` and refactor `ac_049_*` to call the Rust API directly (no recursive `cargo` deadlock).
6. **Governance & interface doc updates:**
   - Update `AGENTS.md` § 10, `dev/interfaces/{cli,wire,rust,rust-sdk,python,typescript}.md`, `dev/interfaces/contracts/open-config.md`, `dev/design/migrations.md` (keeping `LEGACY_BUDGET` ratchet in `scripts/lint-design-status.sh` exact if status changes), and `fathomdb-sdk/tests/surface.rs`. *(Note: `dev/design/schema-management/*` flips `status: PROPOSED -> ACTIVE` in Slice 30 once both `migrate` and `export`/`import` witnesses exist.)*

### Non-Goals

- Streaming `fathomdb export`/`import` `v2` (Slice 30).
- `Engine::backup`, `Engine::compact`, `fathomdb doctor compact`, and `data_plane_integrity` `--resume`/`--unbounded` (Slice 40).
- `dm-flakey` mid-migrate cut-point and CI/release wheel smoke wiring (Slice 50).

## 2. Dependencies & Sequencing

- **Depends on:** Slice 10 (ratified `ADR-0.8.34 #104`, split `fathomdb-{schema,cli,engine}`, `golden-0.8.32-schema39.sqlite`).
- **Unblocks:** Slices 30 and 40 (both rely on Schema 40, fresh `auto_vacuum = INCREMENTAL` bootstrap, and hardened `.lock`).

## 3. TDD Implementation & Proportional Verification Plan

1. **RED tests first:**
   - `.lock` symlink refusal + absent-`.lock` cleanup on `IncompatibleSchemaVersion` / policy refusal (`SM-AC-01`, `SM-AC-03`, `PR-06`).
   - Fresh Schema-40 `PRAGMA auto_vacuum == 2` (`INCREMENTAL`) test in `open.rs` and `fathomdb-schema`.
   - `MigrationChainRunner` tests on `golden-0.8.30-schema37.sqlite`, `golden-0.8.31-schema38.sqlite`, and `golden-0.8.32-schema39.sqlite` (`--plan`, parent collision, single backup `37->40`, `phase='queued'` preservation, `CANARY_ERASED_PII` `0` raw bytes, edge-endpoint parity, per-step rollback + `vector_default` reopen + resume, `--allow-current`, `--restore`, `_fathomdb_schema_migrations`, Stage-7 exit `65`).
   - Opt-in SDK `Engine.open(..., migrate=True, migrate_backup_dir=...)` tests in Rust (`fathomdb-sdk`), Python (`pytest`), and TypeScript (plus fail-closed refusal when `migrate=True` omits `migrate_backup_dir`, `OpenReport` population, and `fathomdb-mcp` `CurrentOnly` refusal test).
   - Rust migration linter unit/integration tests (`SM-AC-15`).
2. **GREEN + proportional verification:**
   - `cargo check --workspace --all-targets` (plus `--features operator,default-embedder,default-reranker,test-hooks,migration-test-hooks` on Linux)
   - `bash scripts/agent-lint-migrations.sh`
   - `bash scripts/check-module-boundaries.sh`
   - `python3 scripts/check-sdk-surface-parity.py && bash scripts/check-governed-surface-pin.sh`
   - `bash scripts/check-release-smoke-sdk-compile.sh`
   - `cargo test -p fathomdb-schema -p fathomdb-inspector -p fathomdb-sdk -p fathomdb-mcp`
   - `cargo test -p fathomdb-engine --test slice50_migrate_37_to_38 --test slice20_migrate_38_to_39 --test compatibility --test slice50_fuzz_regressions`
   - `cargo test -p fathomdb-cli --test migrate_cli --test parser`
   - Rebuild owned `.venv` wheel + run Python `pytest` migration/open tests; run `src/ts` TypeScript migration/open tests.
