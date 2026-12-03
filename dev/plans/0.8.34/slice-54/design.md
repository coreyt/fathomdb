---
title: FathomDB 0.8.34 Slice 54 Design — Inspector Whole-Database Backup & Logical Export v2
status: APPROVED
target_release: 0.8.34
slice: 54
date: 2026-12-03
---

# Slice 54 Design — Inspector Whole-Database Backup & Logical Export `v2` (`FIX-1`)

## 1. Architecture & Process Boundary

- **Narrow Cargo Feature (`src/rust/crates/fathomdb-engine/Cargo.toml`, `src/inspector/Cargo.toml`):**
  - Add narrow `logical-export-v2 = []` feature to `fathomdb-engine` (`operator = ["logical-export-v2"]`; gate `logical_export_v2` on `any(test, feature = "test-hooks", feature = "operator", feature = "logical-export-v2")` and import `crate::connection_runtime::register_sqlite_vec_extension` internally).
  - `src/inspector/Cargo.toml` enables only `features = ["logical-export-v2"]` on `fathomdb-engine`, keeping recovery/migration/compact operator code excluded from the shipping Inspector binary.
- **Authenticated HTTP Protocol & Timeouts (`src/inspector/src/server.rs`, `src/inspector/src/process.rs`):**
  - Keep Inspector's single authenticated `POST /api` endpoint (`Envelope`: `build`, `protocol: 1`, `launch`, `attachment`, `request`) and keep single-record `op: "export"` unchanged.
  - Allow `"database_backup"` and `"database_export"` in `server.rs` `execute()`.
  - Use `MAINTENANCE_TIMEOUT = Duration::from_secs(300)` for `database_backup` and `database_export` (both `Job.deadline` / HTTP `recv_timeout` and temporarily on `OwnedWorker.stream`, restoring `30s` afterward) so large DBs and `cached-cpu` engine resume do not hit the 30s read deadline.
  - Pass an epoch/stop cancel check into `OwnedWorker::database_export` and check between Phase 1->2 and Phase 2->3; cancel/detach/attach serialize cleanly behind an already-started `export_logical_archive_v2` call.
- **Session Lock Safety (`src/inspector/src/session.rs`):**
  - `Session::connection()` checks `if self.engine.is_none() { return Err("attachment_expired"); }` before opening a read connection, preventing reads on an unlocked DB.
  - `Session::release_engine(&mut self) -> Result<(), &'static str>` closes `self.engine.take()`, mapping any close error to `"attachment_expired"`.
  - `Session::resume_engine(&mut self) -> Result<(), &'static str>` verifies DB and `.lock` fingerprints before AND after `Engine::open_with_choice_and_config`, verifies `_fathomdb_database_id == self.database_id`, and restores `self.engine_scope` and `self.open_default_embedder`; any failure returns `"attachment_expired"`.
- **`D-01` & `HITL-3` Policy Rules (`src/inspector/src/storage.rs`):**
  - Both `database_backup` and `database_export` refuse (`"refused"`) if `session.policy.no_show_inactive` is true (whole-DB archives cannot filter out inactive rows).
  - Shared 4-gate erasure check `has_pending_erasure(c: &ReadConnection) -> Result<bool, &'static str>` queries:
    1. `_fathomdb_dependency_closures WHERE cause IN ('purged','source_erased') AND phase!='complete'`
    2. `_fathomdb_open_state` physical erasure root / active phase (`cleaning` | `finalizing`)
    3. `_fathomdb_erasure_requests WHERE phase NOT IN ('complete','withdrawn_before_removal')`
    4. `operational_mutations WHERE collection_name='erasure_pending_redaction'`
  - `database_backup`: if `!session.policy.show_erased` and `has_pending_erasure(&c)?`, refuse `"queued_erasure_pending"`.
  - `database_export`: if `include_audit && !session.policy.show_erased`, refuse `"refused"`; ALWAYS refuse `"queued_erasure_pending"` if `has_pending_erasure(&c)?` (`HITL-3`), and drop `ReadConnection` BEFORE closing `Engine`.
- **Shared Destination Validation (`src/inspector/src/storage.rs`):**
  - `validate_maintenance_destination(&self, raw: &str, companions: &[&str], refuse_db_parent: bool) -> Result<PathBuf, &'static str>`:
    - Rejects empty, NUL, trailing `/` or `\`, non-absolute, `..` (`Component::ParentDir`), or missing `file_name()` (e.g. `/dir/.`).
    - Checks `symlink_metadata(raw_path)`: symlink -> `"invalid_destination"`, other existing -> `"destination_unavailable"`.
    - Canonicalizes parent, checks `parent.is_dir()`, joins `file_name`.
    - Checks canonical target + every companion suffix (`.part`, `.sha256`, `.sha256.part`, `.stage.d`): symlink -> `"invalid_destination"`, other existing -> `"destination_unavailable"`.
    - Refuses collisions with live DB, DB sidecars (`.lock`, `-wal`, `-shm`, `-journal`), DB parent dir (when `refuse_db_parent`), `huggingface`, `fathomdb/embedders`, `private_root`, `source_cache`, `source_cache_hint`.
- **`op: "database_backup"`:**
  - Request: `{ "op": "database_backup", "destination": "<abs-path>" }` (`deny_unknown_fields`).
  - Unconfined (`!session.cached_cpu`): runs shared validation + `D-01` check, then calls `session.engine()?.backup(&destination)`.
  - Confined (`session.cached_cpu`): 2-phase `prepare_database_backup` — worker validates + checks `D-01`, runs `Engine::backup(&work_stage_dir.join(file_name))` (exact target filename so `.sha256` matches), returns `parent_device`/`parent_inode` + staged paths + report metadata; supervisor opens `parent` (`O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`), verifies `dev`/`ino`, creates `<file_name>` and `<file_name>.sha256` via `openat(O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)`, streams + `sync_all()`, unlinks partial outputs on failure, and removes `work/<nonce>/` via RAII guard.
  - Response: `{ "status": "complete", "path", "sha256_path", "sha256", "bytes", "schema_version" }`.
- **`op: "database_export"`:**
  - Request: `{ "op": "database_export", "destination": "<abs-path>", "format": "dir" | "tar", "include_vectors": bool (default false), "include_audit": bool (default false) }` (`deny_unknown_fields`).
  - Validates `format == "tar"` iff `destination.extension() == Some("tar")`.
  - 3-phase supervisor-executed flow in `OwnedWorker::database_export`:
    1. `prepare_database_export` (worker): validates destination/companions/format, enforces `D-01` & 4-gate `HITL-3`, drops `ReadConnection`, calls `session.release_engine()`, returns `db_path`, `db_fingerprint`, `lock_fingerprint`, `destination`, `format`, `include_vectors`, `include_audit`.
    2. Supervisor checks cancel closure & verifies DB/lock fingerprints match Phase 1, then calls `fathomdb_engine::export_logical_archive_v2(&db_path, &destination, LogicalExportV2Options { include_vectors, include_audit })`.
    3. Unless cancelled, supervisor ALWAYS sends `resume_engine` to worker. If `resume_engine` fails, returns `Failure::read("attachment_expired")` regardless of Phase 2 outcome.
  - Reads `manifest.json` with a `1 MiB` byte cap (`O_NOFOLLOW | O_CLOEXEC` for `dir`; first 512-byte USTAR header validated for `"ustar"` magic, header checksum, `name == "manifest.json"`, `typeflag` `b'0' | 0`, and `size <= 1 MiB` for `.tar`), decodes with `decode_manifest_v2`:
    - `total_rows`: sum of `row_count` across all `.ndjson` entries in `manifest.files` (excluding `vectors.f32.bin` to avoid double-counting `vector_rows.ndjson`).
    - `vectors_exported`: `row_count` of `vector_rows.ndjson` when `include_vectors` is true, else `0`.
  - Maps `LogicalExportV2ErrorCode`: `TargetExists` -> `"destination_unavailable"`, `PathCollision` -> `"invalid_destination"`, `PendingErasure` -> `"queued_erasure_pending"`, `LockHeld` -> `"locked"`, `UnsupportedSchemaVersion` -> `"unsupported_schema"`, others -> `"export_failed"`.
  - Response: `{ "status": "complete", "out_path", "format", "archive_format", "manifest_sha256", "total_rows", "file_count", "total_bytes", "include_vectors", "include_audit", "vectors_exported" }`.
- **Closed Failure Codes (`src/inspector/src/failure.rs`):**
  - Add `"queued_erasure_pending"` (`status: "refused"`), `"backup_failed"` (`status: "error"`), and `"export_failed"` (`status: "error"`) to both `Failure::read` and `Failure::decode::CODES`.

## 2. UI Controls (`src/inspector/assets/{app.js,style.css}`)

- In `renderInventory()`, add `<section class="database-actions" aria-label="Database actions">` with:
  - **Backup DB** form (`aria-label="Backup database"`): destination input, `Backup DB` submit button with in-flight disabled/progress text, and `role="status"` (`aria-label="Backup result"`) panel showing `path`, `sha256_path`, `sha256`, `bytes`, `schema_version` + guarded `Copy SHA-256` button or typed error message.
  - **Export Archive (v2)** form (`aria-label="Export logical archive"`): destination input, format select (`dir` / `tar`), `Include vectors` checkbox, `Include audit` checkbox (disabled with `"Requires --show-erased launch policy"` note when `!pair.policy.show_erased`), `Export Archive (v2)` submit button with in-flight progress text, and `role="status"` (`aria-label="Export result"`) panel showing `out_path`, `format`, `manifest_sha256`, `total_rows`, `include_vectors`, `vectors_exported` + guarded `Copy manifest SHA-256` button or typed error message.
- All DOM rendering uses `.textContent` only.
- `api()` resets `aria-busy="false"` in `finally`, keeps `forget(); selector()` on `cancelled` / `attachment === null` and `invalidate()` on `expired`, and skips `invalidate()` on non-retained (`retain = false`) `refused`/`unavailable`/`error` outcomes so form state and observations stay intact.
- Persist form inputs and last result/error in module state cleared on `forget()` so inventory re-renders preserve them.
- `style.css`: add `input[type="checkbox"] { width: auto; }` and responsive wrapping (`overflow-wrap: anywhere; min-width: 0`) for zero horizontal overflow at `640px` and `1042px`.
