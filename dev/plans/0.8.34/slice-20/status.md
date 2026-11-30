<!-- status: COMPLETE -->
<!-- release: 0.8.34 -->
<!-- slice: 20 -->
<!-- slug: SCHEMA40-MIGRATE -->

# Slice 20 (`SCHEMA40-MIGRATE`) Status

**Status:** COMPLETE — `TIER_DEEP` adversarial code review `APPROVE` (0 BLOCKER, 0 MAJOR).

## Deliverables Landed

1. **Schema 40 & `auto_vacuum = INCREMENTAL` Bootstrap (`SM-REQ-08`, `SM-AC-07`, `PR-05`):**
   - Bumped `SCHEMA_VERSION` literal `39 -> 40` in `fathomdb-schema/src/lib.rs`, replaced `_fathomdb_migrations` with `_fathomdb_schema_migrations` (`36` tables in `TABLE_MANIFEST` and `src/inspector/src/admission.rs`), and added `StepMetadata`, `MigrationTier`, `compute_step_checksum_sha256`, `UPGRADE_STEPS` (`S38-PROP-GRAPH`, `S39-COMPOSITE`, `S40-LEDGER`), and `STEP_40_SQL`.
   - Set `PRAGMA auto_vacuum = INCREMENTAL` on fresh Schema-40 databases strictly before `PRAGMA journal_mode = WAL` and table DDL in both `fathomdb-engine/src/open.rs` and `fathomdb-schema/src/schema/migrations.rs` (`mode = 'bootstrap'` ledger row).
   - Regenerated `dev/fixtures/golden-0.8.32-schema39.sqlite` (`974,848 B`, SHA-256 `8f2a4cb11bc670e7a245f733436a180bb6287d761296efbfaaf1be795121e680`) with `dangling_edges == 0`.
2. **`PR-06` `.lock` Symlink/Reparse Hardening & Refusal Cleanup:**
   - Wired `libc = "0.2"` under `[target.'cfg(unix)'.dependencies]` and `windows-sys = { version = "0.61.2", features = ["Win32_Storage_FileSystem"] }` under `[target.'cfg(windows)'.dependencies]` in `fathomdb-engine/Cargo.toml`.
   - Centralized `open_regular_file_nofollow` (`O_NOFOLLOW | O_CLOEXEC` / `FILE_FLAG_OPEN_REPARSE_POINT` + `is_file()`) across `open.rs`, `operator/data_plane.rs`, `migration_runner.rs`, and `src/inspector/src/admission.rs`, and ensured `pending_lock.cleanup_if_created()` runs on all admission and policy refusals.
3. **Un-gated `MigrationChainRunner`, CLI `migrate`, and `doctor migration-history` (`PR-02`, `HITL-3`, `SM-REQ-02..10`):**
   - Added un-gated `pub(crate) mod migration_runner` (`fathomdb-engine/src/migration_runner.rs`), registered in `dev/tools/module-boundary-policy.txt` with zero `open <-> migration_runner` cycles across all 128 `ConfigSpace` points.
   - Implemented Stages 1–8 (`--plan`/`--dry-run`, `--allow-current`, `--restore`, `phase = 'queued'` preservation, Stage-7-exact edge-endpoint parity, `--backup-dir != canonical_db.parent()`, fail-closed post-truncate free-space check via `statvfs` / `GetDiskFreeSpaceExW`, single atomic `64 KiB` streaming `.part` backup + `.sha256`, `secure_delete=ON`/`synchronous=FULL`/`foreign_keys=OFF`, `DELETE FROM _fathomdb_vector_reshape_stage` before `DROP TABLE`, 64-hex `MigrationVisibilityCoalesceGuard`, per-step rollback + close, `PRAGMA foreign_key_check`, and `fathomdb doctor migration-history`).
4. **Opt-in SDK `Engine.open(..., migrate=True, migrate_backup_dir=...)` (`HITL-1`):**
   - Added `migrate` (default `false`) and `migrate_backup_dir` on `OpenOptions` / top-level `Engine.open` across Rust (`fathomdb-sdk`), Python (`fathomdb-py` + `src/python/`), and TypeScript (`fathomdb-napi` + `src/ts/`), populating `OpenReport.{schema_version_before, schema_version_after, migration_steps}`. Default `Engine::open` and `fathomdb-mcp` remain strictly fail-closed `CurrentOnly`.
5. **Rust-Backed Migration Linter (`SM-REQ-12`, `SM-AC-15`):**
   - Implemented `fathomdb_schema::lint_migrations` + `fathomdb-schema/tests/migration_lint.rs`, updated `scripts/agent-lint-migrations.sh`, and retired the 11 stale `migrations/*.sql` files + `scripts/agent-lint-migrations.py`.
6. **Interface & Governance Docs:**
   - Updated `dev/interfaces/{cli,wire,rust-sdk,python,typescript}.md`, `dev/interfaces/contracts/open-config.md`, `dev/design/cross-cutting-change-checklist.md`, and `scripts/tests/slice65_managed_connection_owners.py`.

## Verification Evidence

- `cargo check --offline --workspace --all-targets`: PASS
- `cargo clippy -p fathomdb-schema -p fathomdb-engine -p fathomdb-sdk -p fathomdb -p fathomdb-cli --all-targets -- -D warnings`: PASS (0 warnings)
- `bash scripts/agent-lint-migrations.sh`: PASS
- `bash scripts/check-module-boundaries.sh`: PASS (`156 modules, 31 governed, 128 reviewed configurations`)
- `python3 scripts/check-sdk-surface-parity.py && bash scripts/check-governed-surface-pin.sh`: PASS (`97 / 58`)
- `python3 scripts/tests/slice65_managed_connection_owners.py src/rust/crates/fathomdb-engine/src`: PASS
- `python3 -m unittest src/inspector/tests/tools/test_local_release.py`: PASS (9/9)
- `cargo test -p fathomdb-schema`: PASS (all 16 test binaries)
- `cargo test -p fathomdb-sdk`: PASS (including `opt_in_migrate`: 3/3 covering refusal, `39 -> 40`, and `37 -> 40` multi-hop)
- `cargo test -p fathomdb-engine --features "operator migration-test-hooks test-hooks"` (`slice40_fresh_database_cutover`, `slice95_visibility_coalescing`, `slice41_frozen_read_stability`, `slice20_migrate_38_to_39`, `slice50_migrate_37_to_38`, `slice50_fuzz_regressions`), `--lib runtime_path_and_reader_tests`, `--test default_slices slice40_reopen_cursor_and_projection_ns`: ALL PASS
- `cargo test -p fathomdb-cli --test parser --test migrate_cli`: PASS (18/18, 8/8)
- `cargo test -p fathomdb-mcp --lib` (31/31) & `cargo test -p fathomdb --doc` (8/8): PASS
- Python owned `.venv` wheel build + `pytest src/python/tests/test_slice20_opt_in_migrate.py` (3/3 covering refusal, `39 -> 40`, `37 -> 40`) + `ruff` + `pyright`: PASS (0 errors)
- `./scripts/agent-lint-md.sh`: PASS
- Independent `TIER_DEEP` adversarial code review: `APPROVE` (0 BLOCKER, 0 MAJOR).
