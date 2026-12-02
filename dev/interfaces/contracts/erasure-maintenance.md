---
title: Erasure, Purge & Maintenance Contract
date: 2026-12-01
target_release: 0.8.34
desc: Cross-language contract for purge, erase_source, explicit physical-erasure maintenance, Day-2 backup/compact, and recovery-denylist exclusion
blast_radius: fathomdb-engine; fathomdb-sdk; fathomdb-py; fathomdb-napi; fathomdb-cli
status: locked
---

# Erasure, Purge & Maintenance Contract

Cross-language contract for `engine.purge`, `engine.erase_source`,
`engine.physical_erasure_policy`, `engine.queue_physical_erasure`,
`engine.physical_erasure_status`, `engine.withdraw_queued_erasure`, and
`engine.begin_erasure_maintenance`. Design & ADR authority:
[`explicit-maintenance-erasure/contract.md`](../../design/explicit-maintenance-erasure/contract.md),
[`explicit-maintenance-erasure/production-design.md`](../../design/explicit-maintenance-erasure/production-design.md),
[`lifecycle.md`](../../design/lifecycle.md), and
[`ADR-0.8.28-explicit-erasure-maintenance.md`](../../adr/ADR-0.8.28-explicit-erasure-maintenance.md).

## 1. Recovery-denylist boundary

- Public SDKs (`fathomdb`, `fathomdb-sdk`, Python, TypeScript) and `fathomdb-mcp`
  **never** expose any verb in `recovery_denylist`:
  `{recover, restore, repair, fix, rebuild}` (`src/conformance/governed-surface-allowlist.json`).
- Offline recovery, reserved `_`-prefixed provenance excision
  (`--excise-source _legacy:pre-0.8.20`), op-store record excision
  (`--excise-collection` / `--excise-record-key`), WAL truncation, and offline
  schema migration remain strictly CLI-only (`fathomdb recover` / `migrate`;
  [`cli.md`](../cli.md)).

## 2. Governed deletion (`purge` & `erase_source`)

- **`engine.purge(logical_id)`:** Deletes one governed node (and its derived
  projections/properties/FTS/vector rows) within the handle's writable
  `ScopePolicy`. Redacts **only** actuation receipts referencing the purged
  entity/revision IDs (`WP-41A` / `#268`), preserving surviving sibling receipts
  that share the same `source_id` bucket.
- **`engine.erase_source(source_id) -> EraseReport`:** Erases every canonical
  and derived row attributed to `source_id` within the handle's writable scope,
  redacting matching actuation receipts to opaque operation-ID tombstones.
  `SourceId::new` refuses reserved `_`-prefixed namespaces (`_engine:*`,
  `_legacy:*`) on governed SDK calls, while preserving embedded NUL tolerance
  per `AC-068a`.
- `EraseReport` (`ExciseReport` in Rust facade) includes
  `completed_pending_erasure` (`completedPendingErasure` in TS) reporting
  whether pending post-commit physical cleanup completed during the call.
- Both operations require a writable `ScopePolicy` (read-only scoped handles
  fail with `ScopeViolation`) and advance same-scope destructive visibility
  watermarks.

## 3. Explicit physical-erasure maintenance (`ExplicitMaintenance` policy)

Stores opened under `PhysicalErasurePolicy::Autonomous` (default on fresh
databases) discharge physical deletion debt inline/autonomously and automatically
resume pending native debt on reopen (`ADR-0.8.28-resumable-physical-cleanup.md`).

Stores configured at creation with `PhysicalErasurePolicy::ExplicitMaintenance`
separate logical/queued erasure intent from exclusive physical sanitization:

- **`engine.physical_erasure_policy()`:** Pure read returning the persisted
  policy (`Autonomous` or `ExplicitMaintenance`).
- **`engine.queue_physical_erasure(request)`:** Enqueues an exact selector/cut
  erasure request (`_fathomdb_erasure_requests`) returning a durable ticket ID.
  Queueing alone is not structural-zero proof and does not mutate active rows
  until activated.
- **`engine.physical_erasure_status(ticket_id?)`:** Pure read reporting queued,
  activated, completed, or pending-debt status without side effects.
- **`engine.withdraw_queued_erasure(ticket_id)`:** Cancels a not-yet-activated
  queued request cleanly; fails with `MaintenanceError` once activated or
  terminal.
- **`engine.begin_erasure_maintenance()`:** Acquires an exclusive maintenance
  handle that fences out ordinary readers, writers, admin, and projection work
  while executing atomic activation, identity-free sanitization, registered-copy
  proof, original-sink discharge, and `PRAGMA wal_checkpoint(TRUNCATE)`
  finalization. Closing the handle releases exclusive ownership without
  forgiving activated debt.
- Calling `ExplicitMaintenance`-only verbs on an `Autonomous` store, or
  attempting conflicting maintenance operations, fails with `MaintenanceError`.

## 4. Day-2 hot backup & online incremental compaction (`0.8.34`, `HITL-5`)

Decision: [`ADR-0.8.34-standing-migration-and-day2-maintenance.md`](../../adr/ADR-0.8.34-standing-migration-and-day2-maintenance.md).
Both verbs are exposed across all governed SDKs (`fathomdb`, `fathomdb-sdk`,
Python, TypeScript) and are excluded from `fathomdb-mcp` (`ADR-0.6.0-mcp-scope`).

- **`engine.backup(out_path) -> BackupReport`:** Creates a transactionally
  consistent hot snapshot via SQLite `VACUUM INTO` on the read-only
  `ReaderWorkerPool` (never holding the writer mutex). Refuses existing
  `out_path`, `.part`, `.sha256`, or `.sha256.part` targets and symlinks via
  `symlink_metadata` preflight; verifies `PRAGMA integrity_check == "ok"` via
  `immutable=1` URI before atomically renaming `.part` -> `out_path` and writing
  the streaming `64 KiB` SHA-256 sidecar (`<out_path>.sha256`).
  `BackupReport` carries `path` (canonicalized target path), `sha256`, `bytes`,
  and `schema_version` (`schemaVersion` in TS).
- **`engine.compact(max_pages?) -> CompactReport`:** Reclaims up to `max_pages`
  freelist pages (default `4096`) via bounded `PRAGMA incremental_vacuum(N)` in
  `<= 256`-page chunks followed by `PRAGMA wal_checkpoint(PASSIVE)` (never full
  live `VACUUM`), preserving `PRAGMA secure_delete = ON`. Legacy `auto_vacuum =
  NONE` stores report `auto_vacuum_mode = "none"` and `pages_reclaimed = 0`.
  `CompactReport` carries `auto_vacuum_mode`, `page_count_before`,
  `page_count_after`, `freelist_before`, `freelist_after`, `pages_reclaimed`
  (total pages reclaimed across `incremental_vacuum` chunks; may differ from
  `page_count_before - page_count_after` under concurrent writes),
  `wal_busy`, `wal_log`, and `wal_checkpointed` (`camelCase` in TS).
