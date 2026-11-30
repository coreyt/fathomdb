---
title: FathomDB 0.8.34 Slice 40 Design — Hot Backup, Online Compaction & Resumable/Unbounded Integrity
status: DRAFT
target_release: 0.8.34
slice: 40
date: 2026-11-30
---

# Slice 40 Design — Hot Backup (`PR-03`A), Online Compaction (`PR-05`) & Integrity (`PR-04`) (`DRAFT`)

*Authoritative base decisions:* [hot-backup-and-disk-reclamation-decisions.md](../../../notes/production-readiness/hot-backup-and-disk-reclamation-decisions.md).

## 1. In-Process Hot Backup & Streaming Verify (`PR-03` Phase A)

- **`Engine::backup(out_path: &Path) -> Result<BackupReport, ...>` (un-gated governed SDK method):**
  - Rejects existing non-empty `out_path` and paths colliding with the live DB path.
  - Dispatches `VACUUM INTO ?1` through a dedicated method on `ReaderWorkerPool` inside `reader_pool.rs` (keeping `ReaderRequest` construction strictly inside `reader_pool` per `module-boundary-policy.txt:225-226`, coordinated with `PhysicalReaderAdmission::enter()`, never acquiring the writer mutex, and tagging telemetry so long snapshots do not falsely trip `slow_threshold_ms` query-latency alerts).
  - Streams `<out_path>.part` through a `64 KiB` SHA-256 buffer (`fsync` `.part` -> atomic rename to `<out_path>` -> atomic `<out_path>.sha256` -> parent dir `sync_all()`).
  - Returns `BackupReport { path, sha256, bytes, schema_version }`.
- **`Engine::safe_export` (`operator.rs:288-319`):**
  - Replace `std::fs::read(out)` (`302`) with the shared `64 KiB` streaming SHA-256 helper and atomic `.part` -> `fsync` -> rename manifest write.
- **`fathomdb doctor verify-export <PATH> [--json]`:**
  - Read-only CLI verb verifying `<PATH>` against `<PATH>.sha256` / manifest digest and running `PRAGMA quick_check` / `user_version` check on the exported snapshot (exit `0` clean, `65` integrity/tamper finding, `70` invalid/missing).

## 2. Online Disk-Space Reclamation (`PR-05`)

- **Fresh-store `PRAGMA auto_vacuum = INCREMENTAL`:**
  - Executed strictly when `fresh_database` (`before == 0 && schema_empty`) **before `PRAGMA journal_mode = WAL`** and before any table DDL in both `open_locked` (`open.rs`) and `fathomdb_schema::migrate_with_event_sink`.
  - Existing `auto_vacuum = NONE` stores report `auto_vacuum_mode: "none"` in `CompactReport` and point operators to Tier-C conversion (`VACUUM INTO` or `fathomdb export`/`import`) — never running live full in-place `VACUUM`.
- **`Engine::compact(max_pages: u32) -> Result<CompactReport, ...>` & `fathomdb doctor compact [--max-pages N] [--json] <DB>`:**
  - Acquires the writer turn (`physical_writer(true)`), reads `PRAGMA auto_vacuum`, `PRAGMA page_count`, and `PRAGMA freelist_count`.
  - Runs bounded `PRAGMA incremental_vacuum(N)` in small chunks (default chunk `<= 256` pages, capped by `max_pages`) while `PRAGMA secure_delete = ON` remains active so freed pages are zero-filled before truncation.
  - Follows with non-blocking `PRAGMA wal_checkpoint(PASSIVE)` (never `TRUNCATE`, never stalling concurrent readers).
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
  - CLI `fathomdb doctor data-plane-integrity --unbounded <DB>` acquires the hardened `.lock` (confirming offline quiescence) and runs all subphases to completion (`complete: true`) in bounded streaming batches with no 10k work-unit cap.
- **`check-integrity` Cleanup:**
  - Remove dead `--quick` and `--round-trip` flags from `CheckIntegrityArgs` / `CheckIntegrityOpts` (keeping `--full` as the explicit deep mode).
  - Add deterministic real product-page corruption test (flipping bytes inside a live `canonical_nodes` / `vector_default` B-tree leaf page and verifying `doctor check-integrity --full` exits `65` with `E_CORRUPT_INTEGRITY_CHECK`).
  - Retire the 7 `#[ignore]` `unimplemented!()` placeholders in `fathomdb-cli/tests/recovery_cli.rs:552-601` by wiring real assertions or consolidating verified sibling tests.
