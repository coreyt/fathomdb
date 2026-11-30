---
title: FathomDB 0.8.34 Slice 20 Design — Schema 40, auto_vacuum Bootstrap, Hardened .lock, Un-gated MigrationChainRunner & SDK Opt-In
status: DRAFT
target_release: 0.8.34
slice: 20
date: 2026-11-30
---

# Slice 20 Design — Schema 40, `auto_vacuum` Bootstrap, Hardened `.lock`, Un-gated `MigrationChainRunner` & SDK Opt-In (`DRAFT` — FIX-1)

*Authoritative base specification:* [dev/design/schema-management/design.md](../../../design/schema-management/design.md) (`SM-REQ-01..10`, `SM-REQ-12`).

## 1. Hardened `.lock` & Refusal Cleanup (`PR-06`)

- **Cargo deps (`fathomdb-engine/Cargo.toml`):** Move `libc = "0.2"` to `[target.'cfg(unix)'.dependencies]` and remove `"dep:libc"` from `test-hooks`; add `[target.'cfg(windows)'.dependencies] windows-sys = "0.61.2"` (already in `Cargo.lock`). Use strictly `#[cfg(unix)]` / `#[cfg(windows)]` for `module-boundary-gate` compatibility.
- **Shared lock helper (`open.rs`, reused by `operator/data_plane.rs`, `migration_runner`, and mirrored in `src/inspector/src/admission.rs`):**
  - Unix: `OpenOptionsExt::custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)` on create/open + `file.metadata()?.file_type().is_file()`; harden `read_holder_pid` identically.
  - Windows: `FILE_FLAG_OPEN_REPARSE_POINT` + reject `FILE_ATTRIBUTE_REPARSE_POINT` / non-regular files fail-closed.
  - Refusal cleanup (`open_with_migrations`): call `pending_lock.cleanup_if_created()` on every error from `admit_current_database_with_create` and `erasure_maintenance::validate_policy_before_open` (never on `TryLockError::WouldBlock`).

## 2. Schema 40, `_fathomdb_schema_migrations` & Fresh `auto_vacuum = INCREMENTAL` Bootstrap

- **`SCHEMA_VERSION = 40`** (literal in `fathomdb-schema/src/lib.rs`).
- **`PRAGMA auto_vacuum = INCREMENTAL`:** Executed strictly when `fresh_database` (`before == 0 && schema_empty`) **before `PRAGMA journal_mode = WAL`** and before table DDL in both `open_locked` (`open.rs`) and `fathomdb_schema::migrate_with_event_sink` (with explicit opt-out hook for `fathomdb import --auto-vacuum none` in Slice 30).
- **`STEP_40_SQL` (`id: "S40-LEDGER"`, `MigrationTier::TierA`):** `DROP TABLE IF EXISTS _fathomdb_migrations;` + `CREATE TABLE _fathomdb_schema_migrations (...) WITHOUT ROWID;` (all 9 columns + `CHECK` constraints).
- **Lockstep metadata:** Sync `TABLE_MANIFEST` (`36` tables), `src/inspector/src/admission.rs:156` (`"_fathomdb_schema_migrations"`), Inspector integration tests (`scope.rs`, `admission.rs`), and `v1` fuzz fixtures (`"schema_version": 40`). Record one `mode = 'bootstrap'` row when `before == 0 && after >= 40`.

## 3. Un-Gated `MigrationChainRunner` & Opt-In SDK `OpenOptions` (`HITL-1`)

- **Feature-gate decoupling (critical for SDK builds without `operator`):**
  - `fathomdb`, `fathomdb-sdk`, `fathomdb-py`, `fathomdb-napi`, and `fathomdb-mcp` compile `fathomdb-engine` **without** `#[cfg(feature = "operator")]` (`check-sdk-surface-parity.py:529-530` forbids forwarding `operator`).
  - Extract core `MigrationChainRunner`, pre-chain streaming `64 KiB` backup/SHA-256 helper, and post-migration schema/integrity verification helpers into un-gated `pub(crate)` internal module(s) (`fathomdb-engine/src/migration_runner.rs` or `migration_runner/`), leaving only CLI-facing operator report types and legacy `migrate_37_to_38`/`migrate_38_to_39` exports behind `#[cfg(feature = "operator")]`.
  - Register `migration_runner` in `dev/tools/module-boundary-policy.txt` with zero new `configuration-feature`/`configuration-case` (`16/16` cap) and zero cycles (`open` -> `migration_runner` one-way; shared lock/PRAGMA helpers live in leaf `connection_runtime` / `lock_file`).
- **8-Stage Execution Protocol:** Implements Stages 1–8 (`--plan`/`--dry-run`, `--allow-current`, `--restore`, `phase = 'queued'` preservation, Stage-2/Stage-7 edge-endpoint `state='active'` + `scope` parity, `canon_backup_dir != canonical_db.parent()`, post-truncate free-space check, single `.part` streaming backup + `.sha256`, `secure_delete=ON`/`synchronous=FULL`/`foreign_keys=OFF`, `DELETE FROM _tmp` before `DROP TABLE _tmp`, `MigrationVisibilityCoalesceGuard`, per-step fault hook, rollback + WAL truncate + close connection, Stage-6 `foreign_key_check`, exit `65` backup preservation, `fathomdb doctor migration-history`).
- **Consistent SDK Surface (`OpenOptions` / top-level `Engine.open` — NOT `EngineConfig`):**
  - Rust: `fathomdb_sdk::OpenOptions { ..., migrate: bool, migrate_backup_dir: Option<PathBuf> }` (`fathomdb-sdk/src/options.rs`), wired to an internal `fathomdb_engine::Engine::open_with_*` helper (avoiding an ambiguous `fathomdb_engine::OpenOptions` re-export and keeping `fathomdb/tests/governed_surface.rs` exact).
  - Python: `Engine.open(path, ..., migrate: bool = False, migrate_backup_dir: str | Path | None = None)`.
  - TypeScript: `EngineOpenOptions { ..., migrate?: boolean, migrateBackupDir?: string }`.
  - **Fail-closed contract:** Default `migrate = false` keeps `Engine::open` strictly `CurrentOnly`. When `migrate = true`, `migrate_backup_dir` **must** be explicitly provided (fail-closed `InvalidInput` if omitted — no implicit hidden directory creation) and must not collide with `canonical_db.parent()`. Delegates to `migration_runner`, populates `OpenReport.{schema_version_before, schema_version_after, migration_steps}`, and maps `MigrateError -> EngineOpenError` across all 7 SDK error layers. `fathomdb-mcp` never exposes or sets `migrate = true` (remains fail-closed `CurrentOnly`).

## 4. Rust-Backed Migration Linter (`SM-AC-15`)

- Delete 11 stale `src/rust/crates/fathomdb-schema/migrations/*.sql` files and `scripts/agent-lint-migrations.py`.
- Implement `fathomdb_schema::lint_migrations(migrations, upgrade_steps)` tested in `tests/migration_lint.rs`; refactor `ac_049_*` to call `lint_migrations` directly (no recursive `cargo` deadlock); update `scripts/agent-lint-migrations.sh` to invoke `cargo test --locked -p fathomdb-schema --test migration_lint` plus the `fathomdb-engine` `ENGINE_STEPS` bijection test.
