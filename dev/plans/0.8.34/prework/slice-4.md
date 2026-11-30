---
title: FathomDB 0.8.34 Prework Slice 4 — Architecture Review & Code Alignment
status: DRAFT
target_release: 0.8.34
date: 2026-11-30
---

# Prework Slice 4 — Architecture Review & Code Alignment (`0.8.34`)

Read-only audit of `/mnt/data/worktrees/fathomdb-0.8.34` against `dev/design/schema-management/design.md`, `dev/notes/production-readiness/hot-backup-and-disk-reclamation-decisions.md`, and `PR-01..PR-06` (`dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md`).

---

## Executive Summary

The codebase matches the baseline assumptions in `design.md` and `hot-backup-and-disk-reclamation-decisions.md`, with **seven critical hidden couplings / live-code drifts** that will break CI, leak locks, violate `PR-04`/`PR-05`/`PR-06`, or block hotspot splits if not resolved up front in Slice 0 / early Slice 10:

1. **`.lock` leak & missing OS hardening (`PR-06`):** `open_with_migrations` only cleans up newly created `.lock` files on `DatabaseNotFound`, leaking `.lock` on `IncompatibleSchemaVersion`/`Corruption`/`Io` and on `erasure_maintenance::validate_policy_before_open`; `O_NOFOLLOW | O_CLOEXEC` and Windows `FILE_ATTRIBUTE_REPARSE_POINT` hardening are absent across `open.rs`, `operator/data_plane.rs`, and `src/inspector/src/admission.rs`, and `libc` is currently optional (gated on `test-hooks`!) with no `windows-sys` dep in `fathomdb-engine/Cargo.toml`.
2. **`module-boundary-gate` saturation & `lib.rs` CI pins:** `dev/tools/module-boundary-policy.txt` is at **`16 / 16`** config points (`(1 << 3) + 8 = 16`, hitting `config.rs:90`'s hard cap of 128 points), `.github/workflows/ci.yml:954-1060` + `windows_wal_attribution_ci_job.py` grep `fathomdb-engine/src/lib.rs` directly for `fn wal_attribution_*`, and `scripts/check-c1-conformance.sh`, `scripts/check-public-doc-truth.py`, and `src/inspector/{build.rs,tools/local-release.py}` read `fathomdb-schema/src/lib.rs` directly on disk.
3. **`data_plane_integrity.rs` (`PR-04`) non-resumable algorithm:** `active_projection_findings` builds whole-DB in-memory `BTreeMap` diffs and `expected_attribute_members` scans all `canonical_nodes` once per property; `--resume` (with `nextCursor`) and large-DB `--unbounded` cannot simply thread a single `write_cursor` without decomposing those 6 `BTreeMap` passes.
4. **Live `migrate.rs` & `logical_export.rs` drift:** `migrate.rs` still refuses `phase = 'queued'` erasures (`check_no_unfinished_erasures`), mis-checks `edge` endpoints (`count_edge_endpoint_preflight`), writes backups non-atomically, omits `secure_delete`/`synchronous=FULL`/`foreign_keys=OFF` and `statvfs` checks, and `logical_export.rs` buffers all `canonical_nodes.body` in a `BTreeMap` while gating `_fathomdb_dependency_closures` on `--include-audit`.
5. **Missing `0.8.32` fixture & hardcoded Schema-39 pins:** `dev/fixtures/golden-0.8.32-schema39.sqlite` does not exist yet; Inspector (`admission.rs`, `scope.rs`) and `slice50_fuzz_regressions.rs` pin `SCHEMA_VERSION == 39` and `_fathomdb_migrations`.

---

## 1. Open, Lock Cleanup & OS Hardening (`open.rs`, `PR-05`, `PR-06`)

- **`.lock` leak on admission & policy refusals (`src/rust/crates/fathomdb-engine/src/open.rs:1031-1046`):**
  - `open_with_migrations` calls `admit_current_database_with_create(&canonical_path, create_if_missing)` (`1033`) and only invokes `pending_lock.cleanup_if_created()` when `matches!(error, EngineOpenError::DatabaseNotFound { .. })` (`1035-1037`). Newly created 0-byte `.lock` files leak on `IncompatibleSchemaVersion`, `Corruption`, and `Io` refusals.
  - Immediately below (`1040-1044`), `erasure_maintenance::validate_policy_before_open(&canonical_path, config.physical_erasure_policy).map_err(&report_preopen_error)?;` ALSO returns without `pending_lock.cleanup_if_created()`, leaking `.lock` on persisted-policy mismatch.
  - Note: in `acquire_lock_without_metadata_mutation` (`532-539`), `TryLockError::WouldBlock` must **not** call `cleanup_if_created()` (if `create_new` won the race or lost before `try_lock`, another process now holds the lock), whereas admission/policy refusals after holding an exclusive lock on a newly created file must clean up.
- **Symlink / Reparse-Point / FD-Inherit Hardening (`open.rs:414-551`, `connection_runtime.rs:169-201`):**
  - `acquire_lock_without_metadata_mutation` (`506-541`) opens `create_options` (`510-513`) and `existing_options` (`517-519`) with plain `OpenOptions::new()` — missing Unix `custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)` and missing Windows `FILE_FLAG_OPEN_REPARSE_POINT` / `FILE_ATTRIBUTE_REPARSE_POINT` + regular-file verification.
  - `read_holder_pid` (`549-551`) calls `std::fs::read_to_string(path)`, which follows symlinks/reparse points.
  - `canonical_database_path` (`414-462`) only calls `ensure_sqlite_local_verbatim_path_safe` (`connection_runtime.rs:169-201`, trailing dot/space & UNC check) — neither checks `FILE_ATTRIBUTE_REPARSE_POINT` on `<db>` or `.lock`.
  - **Dependency prerequisite (`src/rust/crates/fathomdb-engine/Cargo.toml:24, 29-31, 44`):** `libc = { version = "0.2", optional = true }` is currently enabled **only** by `test-hooks` (`test-hooks = [..., "dep:libc"]`), and Windows deps only list `dunce = "=1.0.5"`. `windows-sys` (`0.48.0`, `0.52.0`, `0.61.2`) is already in `Cargo.lock:4148-4166` (so zero new external crates need locking), but both `[target.'cfg(unix)'.dependencies] libc` and `[target.'cfg(windows)'.dependencies] windows-sys` must be wired in `fathomdb-engine/Cargo.toml` for default/release builds.
  - **Gate predicate constraint (`dev/tools/module-boundary-gate/src/config.rs:232-242`):** Only `unix`, `windows`, `target_os="linux"`, `target_os="windows"`, `test`, `debug_assertions`, and `feature="..."` are recognized by `evaluate_compact`. Using `#[cfg(target_family = "unix")]` or OS-specific variants like `target_os = "macos"` will fail `agent-lint.sh`. Stick to `#[cfg(unix)]` / `#[cfg(windows)]`.
- **`PRAGMA auto_vacuum = INCREMENTAL` Bootstrap Window (`open.rs:1407-1488`, `fathomdb-schema/src/lib.rs:2830-2899`):**
  - `open_locked` computes `fresh_database` (`1410-1417`) and sets writer `cache_size` (`1445`), `apply_perf_experiment_writer_pragmas` (`1452`), `secure_delete = ON` (`1467`), `journal_mode = WAL` (`1470`), `synchronous` (`1473`), and then runs `migrate_with_event_sink` (`1479`).
  - For `PR-05`, `PRAGMA auto_vacuum = INCREMENTAL` must execute when `fresh_database` (only) **before `PRAGMA journal_mode = WAL` (`1469`) and before any DDL**. Because tests, Inspector fixtures, and `fathomdb import` also bootstrap fresh `Connection`s directly via `fathomdb_schema::migrate_with_event_sink`, setting `auto_vacuum = INCREMENTAL` in `open_locked` (when `fresh_database`) **and** in `migrate_with_event_sink` when `before == 0 && schema_empty` (unless caller opts into `none` via `fathomdb import --auto-vacuum none`) prevents drift across paths.
  - **Inspector build coupling (`src/inspector/build.rs:70-80`):** Parses `DEFAULT_EMBEDDER_NAME`, `DEFAULT_EMBEDDER_REVISION`, `DEFAULT_EMBEDDER_DIMENSION`, and `BGE_SMALL_EMBEDDER_NAME` directly from `src/rust/crates/fathomdb-engine/src/open.rs`. Do not relocate those constants without updating `src/inspector/build.rs`.

---

## 2. Migration Runner, Hot Backup (`PR-03`), & Online Compaction (`PR-05`)

### `operator/migrate.rs` (`1083` lines) vs `design.md` 8-Stage Protocol

- **Stage 1–3 ordering & `.lock` timing (`migrate.rs:200-242, 503-527`):** `prepare_migration_environment` checks `precheck_backup_dir` **before** acquiring `.lock` (`200`), initializes `.lock` PID via `pending_lock.initialize()` (`204-206`) **before** rollback-journal checks (`211-226`) and preflights (`242`), and `precheck_backup_dir` compares `canon_dir == canonical_db` (`518`, dir-vs-file bug!) rather than `canonical_db.parent()`. There is **no** post-truncate disk free-space check (`2.2x` same-mount / `1.2x` split-mount).
- **Pairwise chaining & missing PRAGMAs (`migrate.rs:365-501`, `fathomdb-cli/src/lib.rs:680-696`):** `run_migrate` hardcodes `migrate_38_to_39` fallback to `migrate_37_to_38` -> `migrate_38_to_39`, overwriting `r39.backup_path`/`backup_sha256` with `r37`'s while stranding an orphaned schema-38 backup file (`cli/src/lib.rs:687-692`). Both helpers open RW SQLite with `busy_timeout = 0` only, omitting `secure_delete = ON`, `synchronous = FULL`, and `foreign_keys = OFF`.
- **Live Drift #1 — `phase = 'queued'` refusal (`migrate.rs:692-704`):** `check_no_unfinished_erasures` queries `WHERE phase IN ('queued', 'executing', 'sanitizing', 'finalizing')`, rejecting unadmitted `queued` requests that `design.md:161` / `SM-REQ-05` explicitly require preserving across migration.
- **Live Drift #2 — Edge-endpoint preflight parity (`migrate.rs:772-809`):** `count_edge_endpoint_preflight` checks only `EXISTS (SELECT 1 FROM canonical_nodes n WHERE n.logical_id = ep.endpoint_id)`, omitting both `n.state = 'active'` and `n.scope = ep.scope` (on `>= 38`), diverging from Stage 7's `collect_operator_edge_endpoint_findings`.
- **Non-atomic backup writes (`migrate.rs:883-970`):** `write_verified_backup` writes directly to `.sqlite` (`898-913`) and `.sha256` (`945-963`) via `create_new(true)` instead of `.part` -> `fsync` -> streaming SHA-256 verify -> atomic rename -> dir sync.
- **Facade re-export coupling (`src/rust/crates/fathomdb/src/lib.rs:244`):** `fathomdb` re-exports `migrate_37_to_38, migrate_38_to_39` under `#[cfg(feature = "operator")]`. Replacing them with `MigrationChainRunner` / generalized `migrate` entry points requires updating `fathomdb/src/lib.rs` (and `dev/interfaces/rust.md` §2b).

### `safe_export`, `Engine::backup(out)` (`PR-03`) & `Engine::compact` (`PR-05`)

- **`safe_export` OOM & writer stall (`src/rust/crates/fathomdb-engine/src/operator.rs:288-319`):**
  - Locks writer mutex `self.connection.lock()` (`295`) to execute `VACUUM INTO ?1` (`299`), blocking all concurrent writes during the entire snapshot copy.
  - Buffers the whole snapshot in memory via `let bytes = std::fs::read(out)` (`302`) before computing `Sha256::digest(&bytes)` (`303`), and writes the manifest non-atomically via `std::fs::write(manifest, &manifest_bytes)` (`313`).
- **`ReaderWorkerPool` availability (`src/rust/crates/fathomdb-engine/src/reader_pool.rs`, `open.rs:1792-1834`):**
  - `ReaderWorkerPool` maintains `READER_POOL_SIZE` (`8`) dedicated worker connections configured with `secure_delete = ON` (`open.rs:1827`) and `query_only = ON` (`1830`), coordinated via `PhysicalReaderAdmission` (`physical_admission.enter()` / `finish_reader_request`).
  - Executing `VACUUM INTO ?1` on a pooled reader worker (for `Engine::backup`, and migrating `safe_export` off the writer lock if open-engine) integrates cleanly with `wal_attribution` and `PhysicalReaderAdmission` (draining cleanly before physical erasure/close). **Two caveats to verify in implementation:**
    1. Long `VACUUM INTO` consumes 1 of 8 reader workers and holds an active snapshot, blocking `physical_maintenance` `readers.pause()`/`wal_checkpoint(TRUNCATE)` until finished (already anticipated by `hot-backup-and-disk-reclamation-decisions.md:28`: test bounded WAL growth + erasure contention), and could trigger `slow_threshold_ms` profiling/telemetry callbacks (`connection_runtime.rs`) if not classified appropriately.
    2. Verify linked SQLite (`rusqlite` `0.41` bundled) permits `VACUUM INTO ?1` under `PRAGMA query_only = ON` (if SQLite's `query_only` pragma rejects `VACUUM INTO` at prepare/step time on a reader connection, either toggle or confirm whether SQLite treats `VACUUM INTO` target writes as non-attached-DB; test early in Slice 10).
- **`Engine::compact` & `PR-05` (`wal_runtime.rs:816-882`):**
  - `Engine::truncate_wal` (`816`) acquires `self.physical_writer(true)` (`845`) and executes `PRAGMA wal_checkpoint(TRUNCATE)` (`861`).
  - Per `hot-backup-and-disk-reclamation-decisions.md:60-63`, `Engine::compact(max_pages)` must acquire the writer turn (`physical_writer(true)` or `self.connection.lock()`) for bounded `PRAGMA incremental_vacuum(N)` batches followed by non-blocking `PRAGMA wal_checkpoint(PASSIVE)` (never `TRUNCATE`, never full `VACUUM`), and query `PRAGMA freelist_count` + `PRAGMA page_count`.
- **CRITICAL Governed Surface Gate (`PR-03` / `PR-05`):**
  - `fathomdb::Engine` is a direct `pub use fathomdb_engine::Engine` (`fathomdb/src/lib.rs:174`), AND `scripts/check-governed-surface-pin.sh` hashes the **raw bytes** of `src/conformance/governed-surface-allowlist.json`, while `scripts/check-sdk-surface-parity.py` enforces `allowlist` parity across Rust (`fathomdb-sdk`), Python (`fathomdb`), and TypeScript (`src/ts`).
  - Therefore: if `Engine::backup` and `Engine::compact` are exposed as **governed** SDK methods (callable without `operator` feature and across `fathomdb-sdk`/Py/TS), Slice 0/10 **must** obtain HITL sign-off to update `governed-surface-allowlist.json` + `scripts/governed-surface-pin.json` + `governed-operation-parity.json` + bindings; conversely, if `backup` / `compact` are `#[cfg(feature = "operator")]` Rust/CLI-only in `0.8.34` (note `safe_export` is `#[cfg(feature = "operator")]` today at `operator.rs:287`), then adding them behind `operator` avoids tripping the governed-surface pin (matching `fathomdb/tests/governed_surface.rs:242-286`) — **confirm intended visibility in Slice 0 HITL decisions**.

---

## 3. Logical Export `v1` Seam vs `v2` Streaming (`logical_export.rs`, `PR-01`)

`src/rust/crates/fathomdb-engine/src/logical_export.rs` (`2319` lines) + `export_manifest.rs` (`81` lines):

- **`v1` contract constraints:** `LOGICAL_EXPORT_FORMAT_V1 = "fathomdb.logical-export/v1"` (`58`), `#[serde(deny_unknown_fields)]` (`149`), `LOGICAL_EXPORT_MAX_BYTES = 256 * 1024 * 1024` (`61`), compiles directly against `fathomdb_schema::SCHEMA_VERSION` (`23, 706, 789`). Keep `v1` intact in `logical_export.rs` (adding `logical_export_v2.rs` or streaming sibling submodule) so `fuzz_wire_codecs.rs:89` and `fuzz_export_and_open_recovery.rs:68` do not break.
- **Hidden test/fuzz pin on Schema bump (`39 -> 40`):** `fuzz/corpus/fuzz_wire_codecs/logical_export_min.json:1` and `src/rust/crates/fathomdb-engine/tests/slice50_fuzz_regressions.rs:757, 765` hardcode `"schema_version": 39`. Bumping `SCHEMA_VERSION` to `40` will break `v1` restore/decode equality checks (`user_version != SCHEMA_VERSION` at `789`) unless updated alongside Schema 40.
- **RAM OOM hotspots that `v2` must eliminate (`<= 16 MiB` overhead target):**
  - Export (`730-768`) materializes full `Vec`s of all 12 authority + 3 audit tables + all `f32` vectors in `LogicalExportV1` before `serde_json::to_vec`.
  - Restore (`843-901`, `1171-1191`) collects all `canonical_nodes` / `canonical_edges` AND builds **`node_bodies: BTreeMap<u64, (String, Option<PropertyMap>)>` (`1171`)**, holding every node body in memory just to extract `attr_<hex>` projection fragments (`1221`). `v2` import must stream NDJSON -> SQLite directly and fetch `(body, properties)` by `write_cursor` via prepared SQL lookup while streaming `vectors.f32.bin` / `vector_spans.ndjson`.
- **Three `v1 -> v2` Scope & Authority Drifts:**
  1. **Completed `_fathomdb_dependency_closures` visibility (`830-836`):** In `v1`, `dependency_closures` sits under `archive.audit` (`Option`), so exporting with `include_audit = false` omits closures and resets `max_closure_sequence = 0`. Per `design.md:219` / `SM-REQ-11`, `v2` must export completed `_fathomdb_dependency_closures` **unconditionally** (leaving only `_fathomdb_actuation_receipts` and `_fathomdb_actuation_receipt_source_refs` behind `--include-audit`) and restore `dependency_generation` + `max_closure_sequence` from them.
  2. **`_fathomdb_embed_probe` (`1091-1094`):** `v1` restore runs `DELETE FROM _fathomdb_embed_probe`, whereas `v2` (`design.md:219, 223`, `SM-AC-13`) must export the 45 content-free probe rows and validate equivalence under `--reuse-vectors`.
  3. **`phase = 'queued'` erasure refusal mismatch (`652-655` vs `migrate.rs:694-695`):** `check_no_pending_physical_erasures_in_snapshot` refuses `WHERE phase NOT IN ('complete', 'withdrawn_before_removal')`, which rejects `phase = 'queued'`. Note `erasure_queue.rs:204-245` stores full `selector`, `scope` (`cursors`/`sources`/`identities`), and `originals` digests inside `queued` rows — keep `export` failing closed on `queued` too (safest against un-erased intent leakage across archives, matching `SM-REQ-11` "refusing in-progress erasure obligations fail-closed"), or explicitly document why `migrate` preserves `queued` while `export` refuses `queued` unless withdrawn.
  4. `export_manifest.rs:18-43`: `classify_schema_39_table` / `audit_schema_39_sqlite_master` dynamically read `fathomdb_schema::TABLE_MANIFEST`, so replacing `_fathomdb_migrations` with `_fathomdb_schema_migrations` (`InternalRuntime`) propagates automatically, though the functions should be renamed/aliased (`audit_schema_sqlite_master`).

---

## 4. Data-Plane Integrity & Recovery Checks (`data_plane_integrity.rs`, `data_plane.rs`, `PR-04`)

- **Hard `10,000` work-unit failure model (`data_plane_integrity.rs:22-23, 711-745, 841-847, 3136-3248`):**
  - `MAX_WORK_UNITS = 10_000` (`22`), `MAX_FINDINGS = 100` (`23`).
  - `validate_request` (`3136`) hard-rejects `!(1..=MAX_WORK_UNITS).contains(&max_work_units)`.
  - `execute` (`3154-3248`) runs all requested checks inside one transaction (`3160`) with a shared `checked_count` (`3175`) and `take_work` (`841-847`) returns `Err(IntegrityBoundExceeded at /maxWorkUnits)` — discarding all partial check counts/findings and hardcoding `complete: true` (`3246`).
- **Why `--resume` & `--unbounded` (`PR-04`) require algorithmic refactoring of `active_projection_findings` (`1679-2426`):**
  - `dependency_findings`, `projection_generation_findings`, `mutation_readiness_findings`, and `edge_endpoint_findings` scan ordered tables and are straightforward to cursor-paginate.
  - **`active_projection_findings` (`1679-2426`) is NOT cursor-pageable today:** it executes 6 whole-table in-memory `BTreeMap` set-diffs (`expected` vs `physical`) over `search_index`, `search_index_v2`, `search_index_edges`, `vector_default`, `canonical_attributes`, `property_search_index`, and `canonical_property_values`; its physical scans page FTS/vec0 tables by SQLite `rowid` (not `write_cursor`), and `expected_attribute_members` (`242-304`) loops over ALL `canonical_nodes` *once per registered property*.
  - Therefore:
    - **`--resume` (`nextCursor` + `complete: false`):** needs a structured opaque cursor token encoding `(check, subphase, last_key_or_rowid)` and deterministic chunked range queries (e.g., canonical-vs-physical and physical-vs-canonical bounded `EXISTS`/index-probe passes rather than materializing full-DB `BTreeMap`s in one shot), plus returning `Ok(DataPlaneIntegrityResultV1 { complete: false, next_cursor: Some(...), ... })` cleanly on budget exhaustion instead of `Err(IntegrityBoundExceeded)`.
    - **`--unbounded` (offline >10k stores):** even if `max_work_units` is lifted to `u32::MAX` (with `validate_request` allowing an explicit unbounded mode), keeping two full-DB `BTreeMap`s + `Vec<String>` in RAM will OOM on large stores unless physical-orphan checks stream per-batch with SQLite `EXISTS` / indexed lookups rather than holding the full canonical projection set in memory.
- **Unprotected `.lock` read (`operator/data_plane.rs:410-422`):** `inspect_data_plane_integrity` uses `if !inspection_lock_path.is_file()` (`410`) and bare `OpenOptions::new().read(true).open(&inspection_lock_path)` (`417`) — must adopt the same shared `O_NOFOLLOW | O_CLOEXEC` / Windows `FILE_ATTRIBUTE_REPARSE_POINT` open helper as `open.rs` (`PR-06`).
- **`check-integrity` CLI gaps (`operator.rs:173-178, 223-237`; `fathomdb-cli/tests/recovery_cli.rs:588-601`):** `CheckIntegrityOpts::{quick, round_trip}` are documented no-ops; `t_039b_safe_export_tampered_artifact_detected` (AC-039b tamper verifier, `PR-03`) and `t_043c_check_integrity_full_findings_carry_stable_report_fields` (AC-043c `--full` corruption findings, `PR-04`) remain `#[ignore]`.

---

## 5. Hotspot Line Counts, Split Seams & Hidden Couplings

| Crate / File | Exact Lines | Internal Structure (`line` spans) | Proposed Split & Mandatory Coupling Fixes |
| --- | --- | --- | --- |
| `src/rust/crates/fathomdb-schema/src/lib.rs` | `3851` | Constants, `TABLE_MANIFEST` (`1-673`); `Migration`, `STEP_38_SQL`, `STEP_39_SQL`, `MIGRATIONS`, `migrate*` (`674-2910`; `MIGRATIONS` array alone `1599-2807`); linters (`2911-3427`); unit tests (`3429-3851`). | **`SCHEMA_VERSION` MUST stay literal `pub const SCHEMA_VERSION: u32 = <N>;` in `lib.rs`** (`scripts/check-public-doc-truth.py:213-226`, `src/inspector/build.rs:87-88`, `src/inspector/tools/local-release.py:34,45`). **Moving `MIGRATIONS` into `schema/migrations.rs` WILL BREAK `scripts/check-c1-conformance.sh`** (`SCH = "src/rust/crates/fathomdb-schema/src/lib.rs"` at `:409, 769, 796-802, 1043, 1069-1070`) unless `check-c1-conformance.sh` is updated to search `SCH_TREE` or the new submodule in the same PR. Also `scripts/agent-lint-migrations.py:12` currently inspects stale `migrations/*.sql` instead of expanded Rust `MIGRATIONS`/`UPGRADE_STEPS`. |
| `src/rust/crates/fathomdb-cli/src/lib.rs` | `4054` | `exit_code`/clap structs (`69-503`); routing + `run_migrate`/`run_recover`/`run_doctor` (`508-983`); GPU/CUDA/platform doctor (`985-2029`, **1045 lines**); JSON formatters (`2030-2657`); `#[cfg(test)] mod tests` (`2659-4054`, **1396 lines**). | `scope.md`'s 6-file split leaves `doctor.rs` at ~1300 lines unless GPU/CUDA/platform diagnostics (`985-2029`) move to `cli/doctor_gpu.rs` (or `cli/device.rs`) and serializers (`2030-2657`) split into `cli/output.rs`. Update `dev/design/cross-cutting-change-checklist.md:66, 114` paths when split. |
| `src/rust/crates/fathomdb-engine/src/lib.rs` | `4123` | `mod` / `pub use` (`1-562`); `pub struct Engine` (`566-682`); `impl Engine` (`726-913`); **`#[cfg(test)] mod tests` (`918-4123`, 3205 lines = 78% of file)**! | Production code is already only `917` lines! **`pub struct Engine` MUST stay in `lib.rs`** (`dev/tools/module-boundary-gate/src/main.rs:490-503` pins `root.analysis.engine_fields` to `field <name> <owner>`). **CRITICAL CI TRAP:** `.github/workflows/ci.yml:954-1060` + `scripts/tests/windows_wal_attribution_ci_job.py` scan `src/rust/crates/fathomdb-engine/src/lib.rs` directly for `fn wal_attribution_*` and run `--lib tests::wal_attribution_*`! Keep `wal_attribution_*` in `lib.rs` `mod tests` (or update `ci.yml` + `windows_wal_attribution_ci_job.py` in lockstep), and update `module-boundary-policy.txt:280` (`unparsed-macro root::tests <module> proptest 63b596e64e50b5bf`) if moving `proptest!` tests out of `lib.rs`. |
| `dev/tools/module-boundary-gate/src/config.rs` | `417` | `ConfigSpace::from_policy` (`70-97`); `evaluate_compact` (`208-243`). | **ZERO CONFIG HEADROOM (`16 / 16`):** `config.rs:90` enforces `axes.len() <= 4` and `(1usize << axes.len()) + cases.len() <= 16` (`128` points in `u128`), and `module-boundary-policy.txt:14-24` already uses `3` `configuration-feature` axes (`2^3 = 8`) + `8` `configuration-case` entries = `16`. Adding even 1 new feature axis or test case (without removing/merging one or widening `config.rs` beyond `u128`) fails the gate! Also every new submodule (`export_v2`, `migrate/*`, `tests/*`, `compact`) must be listed as `reported` or `governed` in `module-boundary-policy.txt`. |

---

## 6. Inspector Lockstep & Schema-40 Sync (`src/inspector/`)

- **`src/inspector/src/admission.rs` (`232` lines):**
  - `manifest_columns` (`150-167`): explicitly names `"_fathomdb_migrations" => "step_id,applied_at_ms"` (`156`) with silent `_ => "1"` fallback (`166`). Replacing `_fathomdb_migrations` with `_fathomdb_schema_migrations` in Schema 40 requires updating `manifest_columns` in lockstep (all 9 columns) so `validate_layout` (`169-175`) checks the real schema.
  - Lock check (`106-109`): opens `<db>.lock` via bare `OpenOptions::new().read(true).write(true).open(lock_path)` without `O_NOFOLLOW | O_CLOEXEC` or reparse-point refusal (`PR-06`).
  - `validate_layout` (`215-226`): enforces `mean_vec IS NOT NULL` when `name == INSPECTOR_MEAN_NAME && count >= MEAN_VEC_PIN_THRESHOLD (256)` — matches `design.md:223` / `SM-REQ-11` `--reuse-vectors` contract.
- **Inspector tests & build couplings (`scope.rs`, `admission.rs`, `build.rs`):**
  - `src/inspector/tests/integration/scope.rs:22-23, 36`: asserts `SCHEMA_VERSION == 39`, `TABLE_MANIFEST.len() == 36`, and specifically tests dropping `"_fathomdb_migrations"`. Note: 1:1 replacement of `_fathomdb_migrations` with `_fathomdb_schema_migrations` keeps `TABLE_MANIFEST.len() == 36`, while `"_fathomdb_migrations"` -> `"_fathomdb_schema_migrations"` and `39 -> 40` must update together.
  - `src/inspector/tests/integration/admission.rs:53`: hardcodes `assert_eq!(fathomdb_schema::SCHEMA_VERSION, 39);`.
  - `src/inspector/build.rs:87-88` & `src/inspector/tools/local-release.py:45`: parse `SCHEMA_VERSION` from `fathomdb-schema/src/lib.rs` (`build.rs:70-80` also parses `open.rs`).
- **Missing Fixture (`dev/fixtures/`):** Only `golden-0.8.30-schema37.sqlite` and `golden-0.8.31-schema38.sqlite` exist in `dev/fixtures/`. `dev/fixtures/golden-0.8.32-schema39.sqlite` must be generated from published `0.8.32` (with erased `CANARY_ERASED_PII` + 1 `phase = 'queued'` request) in Slice 0.

---

## 7. Numbered Proposals (`S4-P*`)

- **`S4-P1` — Lock & OS Symlink/Reparse Hardening Package (`PR-06`, `open.rs`, `data_plane.rs`, `inspector/admission.rs`)**
  - *Action:* Promote `libc` (`cfg(unix)`) and add workspace `windows-sys` (`cfg(windows)`) in `fathomdb-engine/Cargo.toml` (already locked in `Cargo.lock`); centralize hardened `PendingDatabaseLock` / read-lock opening (`O_NOFOLLOW | O_CLOEXEC`, `FILE_ATTRIBUTE_REPARSE_POINT` + regular-file verification, hardened `read_holder_pid`) shared across `open.rs`, `operator/data_plane.rs`, `operator/migrate.rs`, and `src/inspector/src/admission.rs`; fix `open_with_migrations:1035-1044` to call `cleanup_if_created()` on **all** admission and policy refusals; keep `#[cfg(unix)]`/`#[cfg(windows)]` cfg syntax strictly compliant with `module-boundary-gate`.
  - *Understood:* **H** | *Risk:* **M** (cross-OS Windows runner validation needed) | *Effort:* **M** | *Recommendation:* **`include`** (Slice 10 prerequisite).

- **`S4-P2` — Lockstep Coupling Updates Before Hotspot Splits (`fathomdb-schema`, `fathomdb-engine`, `fathomdb-cli`)**
  - *Action:* (a) Keep literal `pub const SCHEMA_VERSION: u32` in `fathomdb-schema/src/lib.rs` (or update `check-public-doc-truth.py`, `src/inspector/build.rs`, `local-release.py`, `test_public_doc_truth.sh` in the same PR); (b) update `scripts/check-c1-conformance.sh` (`SCH`) before moving `MIGRATIONS`/`STEP_39_SQL` out of `fathomdb-schema/src/lib.rs`; (c) split `fathomdb-cli` with an extra `cli/doctor_gpu.rs` (`985-2029`) so `doctor.rs` stays manageable; (d) keep `struct Engine` and `wal_attribution_*` unit tests in `fathomdb-engine/src/lib.rs` (unless `ci.yml` + `windows_wal_attribution_ci_job.py` move together), update `module-boundary-policy.txt` (`reported` entries & `root::tests` proptest hash), and **leave `config.rs` 16-case budget untouched by splitting cleanly without adding new Cargo features/cfg cases**.
  - *Understood:* **H** | *Risk:* **M** | *Effort:* **S** | *Recommendation:* **`include`** (mandatory Slice 10 hygiene).

- **`S4-P3` — Resolve `Engine::backup` / `Engine::compact` Feature Gate vs Governed Surface in Slice 0**
  - *Action:* Decide explicitly in Slice 0 HITL whether `Engine::backup(out)` (`PR-03` Phase A) and `Engine::compact(max_pages)` (`PR-05`) launch on the default governed `fathomdb` / `fathomdb-sdk` (Py/TS/Rust) surface (requiring HITL re-pin of `governed-surface-allowlist.json`, parity entries, and Py/TS wrappers) or behind `#[cfg(feature = "operator")]` alongside `safe_export`/`truncate_wal` + `fathomdb doctor` CLI verbs first (zero allowlist churn). Validate whether bundled SQLite `PRAGMA query_only = ON` permits `VACUUM INTO ?1` on pooled reader workers.
  - *Understood:* **H** | *Risk:* **H** (silent governed-surface pin/CI HALT if unreviewed) | *Effort:* **S** | *Recommendation:* **`include`** (Slice 0 HITL gate + early Slice 10 spike).

- **`S4-P4` — Stream `safe_export` & Move Live Backup to Pooled WAL Reader (`PR-03`)**
  - *Action:* Replace `std::fs::read(out)` + `Sha256::digest` in `operator.rs:302-304` with `64 KiB` chunked file hashing and atomic `.part` -> `fsync` -> rename manifest writes (`313`); implement `VACUUM INTO` over `ReaderWorkerPool` (`query_only = ON`) so `Engine::backup` never acquires the writer mutex (`295`); wire `t_039b_safe_export_tampered_artifact_detected` (`recovery_cli.rs:588-592`) and a `verify-export` / restore CLI path.
  - *Understood:* **H** | *Risk:* **M** (reader-pool starvation / WAL hold interaction with erasure `readers.pause()`) | *Effort:* **M** | *Recommendation:* **`include`** (Slice 10 + 20).

- **`S4-P5` — Dual-Hook `PRAGMA auto_vacuum = INCREMENTAL` + `compact` (`PR-05`)**
  - *Action:* Set `PRAGMA auto_vacuum = INCREMENTAL` on fresh databases (`schema_version_before == 0`) in **both** `open_locked` (`open.rs`, strictly before `journal_mode = WAL` at `1469`) and `fathomdb_schema::migrate_with_event_sink` (plus opt-in flag in `fathomdb import`), paired with bounded `Engine::compact(max_pages)` (`incremental_vacuum(N)` + `wal_checkpoint(PASSIVE)` + `freelist_count`/`page_count`) and GDPR `secure_delete = ON` zero-residue raw-byte verification.
  - *Understood:* **H** | *Risk:* **M** (ordering before `journal_mode = WAL` / table DDL) | *Effort:* **S–M** | *Recommendation:* **`include`** (Slice 10 + 20).

- **`S4-P6` — Unify `migrate.rs` Preflights & Atomic Staging Before `MigrationChainRunner` (`PR-02` / `design.md`)**
  - *Action:* Fix the 5 verified `migrate.rs` drifts inside `MigrationChainRunner`: (1) delay `pending_lock.initialize()` until Stage 3; (2) fix `precheck_backup_dir` parent check (`canonical_db.parent()`); (3) add post-truncate `statvfs`/`GetDiskFreeSpaceExW` free-space check; (4) allow `phase = 'queued'` in `check_no_unfinished_erasures` (aligning with `SM-REQ-05`); (5) align `count_edge_endpoint_preflight` (`state = 'active'` + `scope` parity); add `secure_delete=ON`/`synchronous=FULL`/`foreign_keys=OFF` and `.part` atomic backup staging. Sync `fathomdb/src/lib.rs:244` operator re-exports.
  - *Understood:* **H** | *Risk:* **M** | *Effort:* **M** | *Recommendation:* **`include`** (Slice 10 core).

- **`S4-P7` — Streaming `fathomdb.logical-export/v2` Without `node_bodies` RAM Cache (`PR-01`)**
  - *Action:* Implement `v2` container alongside `v1` without altering `v1`'s `#[serde(deny_unknown_fields)]` wire format (updating only `SCHEMA_VERSION` test/fuzz vectors when moving `39 -> 40`); replace `restore_logical_archive_v1`'s `node_bodies: BTreeMap` (`logical_export.rs:1171`) with streaming `write_cursor`-indexed SQLite lookup; export completed `_fathomdb_dependency_closures` unconditionally and include `_fathomdb_embed_probe` (`45` rows) + `--reuse-vectors` `mean_vec` (`>= 256` pin); rename/generalize `audit_schema_39_sqlite_master` in `export_manifest.rs`.
  - *Understood:* **H** | *Risk:* **M** (`<= 16 MiB` RSS bound under vector extraction) | *Effort:* **L** | *Recommendation:* **`include`** (Slice 10 + 20).

- **`S4-P8` — Redesign `active_projection_findings` for Cursor-Resumable & Bounded-RAM Unbounded `data-plane-integrity` (`PR-04`)**
  - *Action:* Decompose `data_plane_integrity::active_projection_findings` (`1679-2426`) from 6 full-DB `BTreeMap` in-memory set diffs into deterministic, subphase-keyed paged scans + bounded SQLite `EXISTS`/index probes so both `--resume` (returning `complete: false` + `nextCursor` cleanly instead of `Err(IntegrityBoundExceeded)`) and `--unbounded` work on `>10k`-row migrated DBs without OOM; wire `check-integrity` / `t_043c` (`recovery_cli.rs:595-601`).
  - *Understood:* **H** | *Risk:* **H** (highest algorithmic/memory complexity among `PR-04` items; keep `DataPlaneIntegrityCheckV1` coverage parity strict) | *Effort:* **L** | *Recommendation:* **`include`** (Slice 10/20; isolate into dedicated `data_plane_integrity` subtask).

- **`S4-P9` — Schema 40 Lockstep Sync Across Inspector, Golden `0.8.32` Fixture & Rust Migration Linter**
  - *Action:* Generate `dev/fixtures/golden-0.8.32-schema39.sqlite` in Slice 0; update `src/inspector/src/admission.rs:156` (`_fathomdb_schema_migrations`), `src/inspector/tests/integration/{scope.rs:22-36, admission.rs:53}` (`40`), and `slice50_fuzz_regressions.rs:757, 765` in the exact Schema 40 commit; retire `fathomdb-schema/migrations/001..013.sql` and switch `scripts/agent-lint-migrations.sh` to the Rust linter over expanded `MIGRATIONS` + `UPGRADE_STEPS`.
  - *Understood:* **H** | *Risk:* **L–M** | *Effort:* **M** | *Recommendation:* **`include`** (Slice 0 fixture + Slice 10 schema cut).

- **`S4-P10` — Document Minor Spec Alignments in `design.md` / `requirements-and-acceptance.md` Before Freeze**
  - *Action:* Clarify three small doc details when flipping `dev/design/schema-management/*` to `ACTIVE`: (a) `design.md:279` `O_NOFOLLOW` applies to `open.rs` + `operator/data_plane.rs` + `inspector/admission.rs` (not just `data_plane.rs`); (b) clarify `SM-REQ-11` phrasing that completed `_fathomdb_dependency_closures` are mandatory in `v2` (not `OptInAudit`), and confirm explicitly whether `fathomdb export` refuses `phase = 'queued'` erasure requests (preventing erasure-intent leakage in portable archives) while `fathomdb migrate` preserves them.
  - *Understood:* **H** | *Risk:* **L** | *Effort:* **S** | *Recommendation:* **`include`** (Slice 0/10 doc sync).
