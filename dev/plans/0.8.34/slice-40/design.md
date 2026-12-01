---
title: FathomDB 0.8.34 Slice 40 Design — Hot Backup, Online Compaction & Resumable/Unbounded Integrity
status: DRAFT
target_release: 0.8.34
slice: 40
date: 2026-12-01
---

# Slice 40 Design — Hot Backup (`PR-03`A), Online Compaction (`PR-05`) & Integrity (`PR-04`) (`DRAFT`)

*Authoritative base decisions:* [hot-backup-and-disk-reclamation-decisions.md](../../../notes/production-readiness/hot-backup-and-disk-reclamation-decisions.md).

## 1. In-Process Hot Backup & Streaming Verify (`PR-03` Phase A)

- **`Engine::backup(out_path: &Path) -> Result<BackupReport, ...>` (un-gated governed SDK method):**
  - **Ordered precondition barrier:** Normalize `out_path` (resolving `.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(".")`), refuse if `symlink_metadata(out_path).is_ok()` (covers existing regular files, 0-byte files, directories, and symlinks) or if `out_path` (or `<out_path>.part` / `<out_path>.sha256`) collides with the live DB path or its sidecars.
  - Dispatches `VACUUM INTO ?1` targeting `<out_path>.part` through a dedicated method on `ReaderWorkerPool` inside `reader_pool.rs` (keeping `ReaderRequest` construction strictly inside `reader_pool` per `module-boundary-policy.txt:225-226`, coordinated with `PhysicalReaderAdmission::enter()`, never acquiring the writer mutex, and tagging telemetry so long snapshots do not falsely trip `slow_threshold_ms` query-latency alerts).
  - **Verify before swap:** Streams `<out_path>.part` through a `64 KiB` SHA-256 buffer, runs `PRAGMA integrity_check == "ok"` via `immutable_uri(&part_path)`, `fsync`s `.part`, atomically renames `<out_path>.part -> <out_path>`, writes `<out_path>.sha256.part` via `open_regular_file_nofollow(..., true, true)` -> `fsync` -> atomic rename to `<out_path>.sha256`, and `sync_all()`s parent dir. If `.sha256` write/rename fails, unlinks `<out_path>` so no un-receipted backup remains.
  - Returns `BackupReport { path, sha256, bytes, schema_version }`.
- **`Engine::safe_export` (`operator.rs:288-319`):**
  - Replace `std::fs::read(out)` (`302`) with the shared `64 KiB` streaming SHA-256 helper and atomic `.part` -> `fsync` -> rename manifest write (`open_regular_file_nofollow`).
- **`fathomdb doctor verify-export <PATH> [--json]`:**
  - Read-only CLI verb: rejects symlink/non-regular `<PATH>` (`exit 70`), streams `64 KiB` SHA-256 against `<PATH>.sha256` (or companion manifest), opens `<PATH>` via `immutable_uri(&path)` (never creates `-shm`, works in read-only directories), and validates `PRAGMA quick_check == "ok"` + `user_version > 0` (`exit 0` clean, `65` integrity/tamper finding, `70` invalid/missing).

## 2. Online Disk-Space Reclamation (`PR-05`)

- **Fresh-store `PRAGMA auto_vacuum = INCREMENTAL`:**
  - Already landed in Slice 20 (`open_locked` and `fathomdb_schema::migrate_with_options`, strictly before `PRAGMA journal_mode = WAL` and DDL).
  - Existing `auto_vacuum = NONE` stores report `auto_vacuum_mode: "none"` in `CompactReport` with `pages_reclaimed: 0` and point operators to Tier-C conversion (`VACUUM INTO` or `fathomdb export`/`import`) — never running live full in-place `VACUUM`.
- **`Engine::compact(max_pages: u32) -> Result<CompactReport, ...>` & `fathomdb doctor compact [--max-pages N] [--json] <DB>`:**
  - `Engine::compact`: acquires the writer turn (`physical_writer(true)`), reads `PRAGMA auto_vacuum`, `PRAGMA page_count`, and `PRAGMA freelist_count`, runs bounded `PRAGMA incremental_vacuum(N)` in small chunks (default chunk `<= 256` pages, capped by `max_pages`) while `PRAGMA secure_delete = ON` remains active so freed pages are zero-filled before truncation, and follows with non-blocking `PRAGMA wal_checkpoint(PASSIVE)` (never `TRUNCATE`, never stalling concurrent readers).
  - `fathomdb doctor compact`: acquires hardened `.lock` (`open_regular_file_nofollow`, exit `71` if held by live `Engine`, exit `70` on symlink `.lock`, cleaning up `.lock` on preflight refusal), runs the same bounded `incremental_vacuum` + `wal_checkpoint(PASSIVE)`.
  - Returns `CompactReport { auto_vacuum_mode, page_count_before, page_count_after, freelist_before, freelist_after, pages_reclaimed, wal_busy, wal_log, wal_checkpointed }`.

## 3. Resumable & Unbounded Data-Plane Integrity (`PR-04`)

- **Algorithmic Decomposition of `active_projection_findings` (`data_plane_integrity.rs:1679-2426`):**
  - Replace the 6 full-DB in-memory `BTreeMap` set-diffs with deterministic, ordered subphases:
    1. *Canonical -> Physical verification:* Page canonical rows by `write_cursor > last_key` (`LIMIT batch`), probing expected FTS5 (`search_index`, `search_index_v2`, `search_index_edges`, `property_search_index`), `vector_default`, `canonical_attributes`, and `canonical_property_values` rows via indexed SQLite lookups.
    2. *Physical -> Canonical orphan scan:* Page each physical projection table by `rowid > last_rowid` (`LIMIT batch`), probing canonical existence/active-state via indexed `EXISTS` queries.
    - Eliminates per-property full-table `canonical_nodes` rescans in `expected_attribute_members` and removes OOM risk under `--unbounded`.
- **Opaque Resume Cursor (`DataPlaneIntegrityCursorV1`):**
  - Encodes `{ version, database_id, checks_mask, read_boundary: (observed_write_boundary, dependency_generation, projection_generation_id), check_index, subphase_index, last_key, checked_so_far, findings_so_far }` with canonical encoding + integrity MAC (matching `pagination.rs` / `frozen_read.rs`).
  - When `work_units` reaches `max_work_units` (default `10_000`), returns `Ok(DataPlaneIntegrityResultV1 { complete: false, next_cursor: Some(token), ... })` instead of `Err(IntegrityBoundExceeded)`.
  - Fails closed with `CursorMalformed` / `SnapshotDrifted` if truncated, bit-flipped, or resumed against a mutated DB (`read_boundary` changed) or mismatched `checks`.
- **Offline `--unbounded` Mode:**
  - CLI `fathomdb doctor data-plane-integrity --unbounded <DB>` acquires hardened `.lock` (`open_regular_file_nofollow`, `PendingDatabaseLock`, exit `71` on live writer, `cleanup_if_created()` on exit), captures/restores `ShmSnapshot` only when `-wal` has `len() > 0` (using `immutable_uri` when `-wal` is absent or 0 bytes), and runs all subphases to completion (`complete: true`) in bounded streaming batches with no 10k work-unit cap.
- **`check-integrity` Cleanup:**
  - Remove dead `--quick` and `--round-trip` flags from `CheckIntegrityArgs` / `CheckIntegrityOpts` (keeping `--full` as the explicit deep mode).
  - Add deterministic real product-page corruption test (flipping bytes inside a live `canonical_nodes` / `vector_default` B-tree leaf page and verifying `doctor check-integrity --full` exits `65` with `E_CORRUPT_INTEGRITY_CHECK`).
  - Retire the 7 `#[ignore]` `unimplemented!()` placeholders in `fathomdb-cli/tests/recovery_cli.rs:552-601` by wiring real assertions or consolidating verified sibling tests.

## 4. Lockstep Surface, Stub, & CLI Schema Governance (Slice 20 Lessons)

- **SDK parity (`58 -> 60` ops, `97 -> 99` allowlist):** Update `fathomdb`, `fathomdb-sdk`, `fathomdb-py`, `src/python/fathomdb/{engine.py,_fathomdb.pyi}`, `src/python/tests/python_surface_additions.json` (`native_stub_sha256`), `fathomdb-napi`, `src/ts/src/`, `governed-operation-parity.json`, `governed-surface-allowlist.json`, `scripts/governed-surface-pin.json`, and `docs/generated/sdk-operation-map.md` in the same commit.
- **Connection owners & boundaries:** Register every new `Connection::open_with_flags` site (e.g., `verify-export`, `compact`, `backup` integrity probe) in `scripts/tests/slice65_managed_connection_owners.py`, and keep `check-module-boundaries.sh` and `check-low-core-concurrency.sh` green.
- **CLI JSON schemas (`dev/interfaces/cli.md`):** Document exact JSON keys for `doctor verify-export`, `doctor compact`, and `doctor data-plane-integrity --resume` / `--unbounded`, update doctor verb count (`18 -> 20`), and assert every documented JSON key in CLI integration tests.
