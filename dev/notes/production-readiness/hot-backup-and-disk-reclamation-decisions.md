---
title: Hot Backup, Litestream Navigation, and Online Disk Space Reclamation Decisions
status: ACTIVE
date: 2026-11-29
scope: Items 1 and 2 from 2026-11-29 owner review
---

# Hot Backup, Litestream Navigation, and Online Disk Space Reclamation

Durable engineering record of adopted policies and open exploration paths for live backups (`PR-03`, `PR-08`) and hot disk-space reclamation (`PR-05`).

---

## 1. Hot Backup Policy (`VACUUM INTO 'path'`)

**Adopted Approach:** FathomDB uses native SQLite `VACUUM INTO 'path'` as its primary hot-backup primitive. It requires dedicated concurrent-load and crash/restore verification testing (`PR-03`).

### Why `VACUUM INTO` Fits FathomDB

- Executes inside a normal WAL read transaction — **non-blocking** for concurrent readers and writers (writers continue appending to `-wal` while `VACUUM INTO` materializes a consistent point-in-time snapshot).
- Produces a **compacted, self-contained `.sqlite` file** with all WAL commits baked in (no `-wal`/`-shm` sidecars needed) and zero freelist bloat.
- Preserves `PRAGMA secure_delete = ON` guarantees: previously erased records are absent from the snapshot output.

### In-Process vs. Out-of-Process CLI Interactions

| Route | Mechanism | Interaction with `PR-08` (Cross-Process Read-Only Coexistence) | Operational Behavior & Testing Requirements |
| :--- | :--- | :--- | :--- |
| **In-Process Backup (`Engine::backup(out)`)** | Executes `VACUUM INTO ?1` on a dedicated `query_only=ON` WAL reader connection inside the live `Engine`, followed by streaming SHA-256 hashing (`64 KiB` buffer, never `std::fs::read`). | **Independent of `PR-08`.** Can ship in Tier 2 immediately because the live `Engine` already owns the `.lock` and pooled WAL readers. | Must test under sustained concurrent writes + projection worker commits + erasure maintenance admission (verify no deadlocks, snapshot consistency, bounded WAL growth while backup holds its read tx, and verified restore + hybrid search). |
| **Out-of-Process CLI (`fathomdb doctor safe-export` while live)** | Separate `fathomdb` CLI process opens the store read-only and executes `VACUUM INTO ?1` + streaming SHA-256 manifest. | **Directly coupled to `PR-08`.** Today `doctor safe-export` fails with exit `71` (`LOCK_HELD`) solely because of FathomDB's exclusive `.lock` sidecar. Adding a shared reader-lock mode in `PR-08` unblocks live CLI `safe-export` without stopping the app. | Must test concurrent app writer + CLI `safe-export` + restore + `check-integrity --full` + `data-plane-integrity`, ensuring live CLI backup never breaks `.lock` exclusivity between two writers. |

### Navigating Litestream Compatibility

Litestream does **not** interact with FathomDB's `.lock` sidecar file; instead, Litestream opens the SQLite database directly and holds a **long-lived read transaction** so SQLite cannot reset or truncate `-wal` before Litestream ships new WAL frames to remote object storage.

That mechanism creates **three specific interactions** with FathomDB that must be navigated explicitly if Litestream support is added:

1. **Direct conflict with `PRAGMA wal_checkpoint(TRUNCATE)` in GDPR physical erasure (`erasure.rs`, `physical_maintenance.rs`):**
   - Because Litestream holds a long-lived read transaction, SQLite's `TRUNCATE` checkpoint cannot reset the WAL (`busy != 0`), causing FathomDB erasure to fail closed with `EngineError::ErasureIncomplete { stage: "wal_checkpoint" }`.
   - Deeper semantic tension: even if local `TRUNCATE` were skipped, **Litestream replicates raw WAL frames containing pre-erasure plaintext into remote LTX/WAL archives**, which breaks strict GDPR physical erasure unless remote replicas are also compacted/rotated or key-shredded.
2. **Writer auto-checkpointing race (`wal_autocheckpoint`):**
   - Litestream expects the application to disable aggressive checkpointing (`PRAGMA wal_autocheckpoint = 0` or passive-only) so Litestream controls checkpoint cadence safely without losing unshipped WAL frames.
3. **Exclusive `.lock` vs. external SQLite readers & offline quiescence checks:**
   - `.lock` only coordinates FathomDB processes (app, CLI, MCP); it does not block Litestream at the OS level. However, FathomDB's `Engine::close()` and offline `doctor data-plane-integrity` expect `-wal` to drain/empty on close, whereas a live Litestream daemon keeps `-wal`/`-shm` open.

**Navigation Options to Evaluate in `PR-03` / `PR-21`:**

- **Path A (Opt-in `ExternalWalReplication` / Litestream-compatible mode):** Set `PRAGMA wal_autocheckpoint = 0` on writer open; require `PhysicalErasurePolicy::ExplicitMaintenance` (never running background `wal_checkpoint(TRUNCATE)` autonomously while Litestream is attached); document a maintenance handoff (pause Litestream -> run erasure maintenance + `TRUNCATE` -> trigger fresh Litestream snapshot & prune pre-erasure remote LTX segments); test `Engine::open`/`write`/`close` alongside an external long-lived read transaction.
- **Path B (GDPR-strict snapshot shipping via `VACUUM INTO`):** For deployments where strict zero-residue GDPR erasure outweighs continuous sub-second RPO, run periodic live `Engine::backup(out)` (`VACUUM INTO`) and upload the compacted, post-erasure snapshots instead of raw WAL frames.

---

## 2. Safe, Hot / Non-Blocking Disk Space Reclamation (`PR-05`)

**Adopted Approach:** FathomDB's online disk-space reclamation mechanism is **`PRAGMA auto_vacuum = INCREMENTAL`** paired with bounded **`PRAGMA incremental_vacuum(N)`** batches.

### Design Contract

1. **New stores (`SCHEMA_VERSION` bootstrap & `fathomdb import`):** Execute `PRAGMA auto_vacuum = INCREMENTAL;` **before creating the first table** so SQLite maintains pointer-map pages from day zero.
2. **Existing `auto_vacuum = NONE` stores:** Convert cleanly via offline `VACUUM INTO` snapshot swap or `fathomdb export` -> `fathomdb import` (Tier C reshape — never via live full in-place `VACUUM`).
3. **Online non-blocking reclamation (`Engine::compact(max_pages)` / background maintenance):**
   - Run `PRAGMA incremental_vacuum(N)` in small bounded chunks (e.g., `N = 64..256` pages per step) using the writer turn between ordinary writes.
   - Follow with non-blocking `PRAGMA wal_checkpoint(PASSIVE)` (flushes unpinned frames without stalling readers or writers).
   - Expose freelist page count (`PRAGMA freelist_count`) and total page count (`PRAGMA page_count`) via lightweight stats so callers/operators can trigger compaction based on measurable fragmentation.
4. **Hard Operational Rule — NEVER run full in-place `VACUUM` on a live hot database:**
   - Full in-place `VACUUM` takes an exclusive write lock, rewrites the entire database file, and requires ~2× disk space.
   - Use **`incremental_vacuum(N)`** for live/online reclamation and **`VACUUM INTO`** for offline/snapshot compaction.
5. **GDPR Physical Erasure Preservation (`PRAGMA secure_delete = ON`):**
   - `incremental_vacuum` is fully compatible with `PRAGMA secure_delete = ON`: freed pages are zeroed before file truncation, preserving zero-residue physical erasure invariants. Must be verified by a raw-byte scan + churn reclamation test in `PR-05`.
