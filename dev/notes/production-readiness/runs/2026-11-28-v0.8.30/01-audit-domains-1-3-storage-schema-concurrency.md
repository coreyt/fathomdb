---
title: FathomDB 0.8.30 Audit — Domains 1, 2, and 3 (Storage, Migrations, Concurrency)
status: SNAPSHOT
date: 2026-11-28
target_version: 0.8.30
target_commit: 2d0132a1b
role: Storage, Migrations & Concurrency Auditor (read-only subagent)
---

# FathomDB Production Readiness Audit — Domains 1, 2, and 3

All findings below were verified directly from source code and tests in `fathomdb` (workspace version `0.8.30`, `rust-version = "1.95"`, commit `2d0132a1b`).

---

## Domain 1: Core Storage, ACID Transactions & Crash Safety

### 1. SQLite Version & PRAGMA Configuration on Open

- **SQLite / Extension Versions** (`Cargo.lock:1989-1990,2964-2965,3303-3304`, `src/rust/crates/fathomdb-engine/Cargo.toml:19,26`, `src/rust/crates/fathomdb-engine/tests/slice42_sqlite_bump.rs:1-15`):
  - `rusqlite = 0.41.1` (`features = ["bundled", "fallible_uint"]`)
  - `libsqlite3-sys = 0.39.1` (bundles **SQLite 3.54.1**)
  - `sqlite-vec = "=0.1.9"` (registered via `sqlite3_auto_extension` in `connection_runtime.rs:225-235`).
- **Process-wide SQLite config** (`runtime_configuration.rs:108-130`): sets `sqlite3_config(SQLITE_CONFIG_MEMSTATUS, 0)` in default `Performance` mode (`1` in `Diagnostics`) and calls `sqlite3_initialize()` before first connection; fails with `RuntimeConfigurationError::TooLate` if SQLite was already initialized in-process.
- **Writer connection PRAGMAs** (`open.rs:1243-1251`):
  - `PRAGMA secure_delete = ON` (`open.rs:1244`)
  - `PRAGMA journal_mode = WAL` (`open.rs:1247`)
  - `PRAGMA synchronous = NORMAL` (`open.rs:1250`)
  - Optional env hook `FATHOMDB_PERF_EXPERIMENTS` + `FATHOMDB_PERF_WRITER_PRAGMAS` applied pre-migration (`open.rs:1229`, `connection_runtime.rs:327-362`).
- **Reader pool connections (8 workers)** (`open.rs:1581-1604`):
  - `sqlite3_db_config(SQLITE_DBCONFIG_LOOKASIDE, NULL, 1200, 500)` before any PRAGMA (`open.rs:1581`, `connection_runtime.rs:12-18,403-422`)
  - `PRAGMA journal_mode = WAL` (`open.rs:1589`)
  - `PRAGMA secure_delete = ON` (`open.rs:1599`)
  - `PRAGMA query_only = ON` (`open.rs:1602`)
  - Prepared statement cache capacity set to 10 (`reader_pool.rs:631`); optional `FATHOMDB_PERF_READER_PRAGMAS` (`open.rs:1604`).
- **Projection / runtime connections** (`connection_runtime.rs:204-223`, used by projection dispatcher & workers):
  - `PRAGMA journal_mode = WAL` (`connection_runtime.rs:216`)
  - `PRAGMA secure_delete = ON` (`connection_runtime.rs:221`)
  - **Observed asymmetry**: `synchronous` is NOT explicitly set to `NORMAL` on `open_runtime_connection`, so projection workers inherit SQLite's default `synchronous = FULL` (2) while the main writer uses `NORMAL` (1).
- **PRAGMAs left at SQLite / rusqlite defaults (never set on persistent DB opens)**:
  - `foreign_keys`: **OFF** (never enabled on production connections; only used in unit tests at `physical_erasure.rs:715,810`).
  - `temp_store`: default (`FILE`) on persistent DBs (`PRAGMA temp_store=MEMORY` is only used on an ephemeral in-memory FTS5 scratch DB in `search.rs:409-416`).
  - `wal_autocheckpoint`: default (`1000` pages).
  - `cache_size`: default (`-2000` KiB = 2 MiB per connection; explicitly noted in `tests/perf_gates.rs:1593-1598`).
  - `mmap_size`: default (`0`).
  - `busy_timeout`: inherits rusqlite's `5000 ms` default (`wal_runtime.rs:772`, `write_commit.rs:520`), temporarily overridden to `0` during erasure checkpoints (`wal_runtime.rs:795`, `physical_maintenance.rs:185`, `operator/data_plane.rs:165`).

### 2. Transaction Boundaries & Cross-Subsystem Consistency

- **Canonical + Synchronous Projections (same SQLite `BEGIN IMMEDIATE` transaction)** (`write_commit.rs:496-592,635-800`, `index_projector.rs:353-506`):
  - `commit_batch_transaction` acquires a write lock immediately (`TransactionBehavior::Immediate`, `write_commit.rs:546`) to avoid SQLite's unretryable read-to-write promotion `SQLITE_BUSY` deadlock avoidance.
  - Inside that single transaction:
    - Canonical tables (`canonical_nodes`, `canonical_edges`, `operational_mutations`, `operational_state`, `operational_collections`) + provenance tables (`_fathomdb_artifact_revisions`, `_fathomdb_source_versions`, `_fathomdb_source_links`, `write_commit.rs:161-352`) + supersession updates.
    - **FTS5 tables are synchronous**: `search_index`, `search_index_v2` (for nodes, `index_projector.rs:363-394`) and `search_index_edges` (for body-carrying edges, `index_projector.rs:471-480`).
    - **EAV / Property-FTS are synchronous** for active nodes: `canonical_attributes` and `property_search_index` via `project_node_attributes` (`index_projector.rs:414-416`), with stale attribute/property-FTS rows purged on supersession (`write_commit.rs:724-728`).
    - **Vector work is ONLY enqueued durably** in `_fathomdb_projection_state` (for vector-indexed kinds / body-carrying edges) OR terminated up-front as `'up_to_date'` in `_fathomdb_projection_terminal` if not vector-indexed (`index_projector.rs:423-438,481-504`).
- **Asynchronous Vector Projections (`vec0`)** (`projection_runtime.rs`, `projection_worker.rs`, `projection_commit.rs`):
  - After `commit_batch` commits, `write_inner` advances `next_cursor` and calls `projection_runtime.notify_new_work()` (`write.rs:509-512`).
  - `projection_dispatcher_loop` scans SQLite for unprojected rows (`_fathomdb_projection_terminal.write_cursor IS NULL`) and enqueues `ProjectionJob`s tagged with `ProjectionGenerationId` (`projection_worker.rs:299-345`).
  - `projection_worker_loop` embeds outside any SQLite lock, then `commit_projection_outcomes` (`projection_commit.rs:145-600`) serializes under `commit_gate: Mutex<()>` (`projection_commit.rs:194`), opens `BEGIN IMMEDIATE` (`projection_commit.rs:216`), checks `current_generation_id == job.generation_id`, and atomically writes `_fathomdb_vector_rows`, `_fathomdb_vector_spans`, `vector_default`, `_fathomdb_projection_terminal('up_to_date')` (or `'failed'` + `operational_mutations` audit row), optionally pins `mean_vec` + re-quantizes at 256 docs (`projection_commit.rs:451-481`), and advances `_fathomdb_open_state['projection_cursor']` (`projection_commit.rs:572`).
- **Crash / SIGKILL between canonical commit and projection completion**:
  - Canonical rows + FTS5 + attributes are already durable. Unprojected vector rows have no row in `_fathomdb_projection_terminal` (`write_cursor IS NULL`), so `projection_cursor` stays below `write_cursor`.
  - On reopen, `open.rs:1148-1160` checks `database_has_pending_projection_work` and wakes `projection_runtime.notify_new_work()`, which re-scans SQLite from durable state (nothing relies on an in-memory retry queue).
  - Open also runs crash-retryable, marker-gated boot reconciliations inside `BEGIN IMMEDIATE` transactions before readers/workers start: tokenizer reproject (`open.rs:1318-1332`), orphan edge-vector prune (`open.rs:1424-1433`), projection registry re-derive (`open.rs:1444-1450`), inert vector enrolment cleanup (`open.rs:1468-1474`), vec0 attr column reconcile (`open.rs:1485-1499`), and mean-vec recovery pin if `COUNT(*) >= 256` with `mean_vec IS NULL` (`open.rs:1508-1523`).

### 3. Durability & Clean Close

- **No in-memory write buffers**: `Engine::write()` commits synchronously via `commit_batch` before returning `WriteReceipt` (`write.rs:481-519`).
- **Fsync policy**: Writer runs `journal_mode=WAL` + `synchronous=NORMAL` (`open.rs:1247-1251`). In SQLite WAL+NORMAL, process crashes (`SIGKILL`) do not lose committed transactions (they live in the OS page cache / WAL file), **but a true power-loss / OS crash can lose recent uncheckpointed WAL commits** up to the last checkpoint fsync (acknowledged in `durability_soak.rs:42`, where AC-034b allows up to 100 ms lost-commit window and AC-034c OS-crash test is unimplemented/`#[ignore]`).
- **`close()` vs `Drop` vs `SIGKILL`**:
  - `Drop` delegates directly to `let _ = self.close()` (`runtime_lifecycle.rs:4-8`).
  - `Engine::close()` (`runtime_lifecycle.rs:15-58`) stops admission, waits for active operation quiescence, stops `physical_maintenance` and `projection_runtime` (joins threads), shuts down `reader_pool` (joins all 8 reader threads before closing writer so SQLite's last-handle auto-checkpointer runs on the writer connection), uninstalls profile callbacks, drops writer connection, releases `.lock` file, then joins `embed_dispatch` with a 30s deadline (`EngineError::Scheduler` if a provider worker remains).
  - Note: `close()` does **not** issue an explicit `PRAGMA wal_checkpoint(TRUNCATE)` — it relies on SQLite's normal last-connection WAL close.
  - On `SIGKILL`: kernel releases the `.lock` advisory flock immediately; SQLite recovers WAL on next open; pending async vector projections resume on reopen.

### 4. Corruption Resistance (Fail-Closed Behavior)

- Open executes a strict, fail-closed probe chain before mutating state (`open.rs:330-374,1214-1223,1718-1865`, `errors.rs:798-838`):
  1. `probe_wal_sidecar` / `classify_wal_sidecar` (`open.rs:1749-1813`): bounded 32-byte read of `<db>-wal` checking WAL magic (`0x377F0682 & 0xFFFFFFFE`) and power-of-two `page_size in 512..=65536` **before** SQLite opens WAL (prevents SQLite from silently discarding a corrupt WAL). Malformed WAL → `EngineOpenError::Corruption(WalReplayFailure)`. Note: `< 32`-byte WAL is treated as `AbsentOrShort` (`open.rs:1774-1777`), and individual WAL frame checksums are delegated to SQLite's WAL recovery.
  2. `probe_database_header` (`PRAGMA application_id`, `open.rs:1729-1734`) → `CorruptionKind::HeaderMalformed`.
  3. `probe_open_integrity` (`SELECT COUNT(*) FROM sqlite_schema`, `open.rs:1718-1727`) → forces b-tree traversal of `sqlite_schema` → `CorruptionKind::SchemaInconsistent`.
  4. `reject_legacy_shape` (`open.rs:1815-1826`), `validate_dependency_generation_on_open` (`open.rs:1828-1865`), `frozen_read::validate_on_open` (verifies all 57 visibility triggers + coalescing layout + pagination indexes, `frozen_read.rs:391-503`), `dependency_closure::validate_closure_state_on_open`, `physical_erasure::validate_state`, `check_embedder_profile` (`open.rs:2243-2381`, `EmbedderIdentityDrift`), and `projection_generation::bootstrap` (`open.rs:1386-1407`, `ProjectionGenerationDrift`).
  5. `ShmSnapshot::capture`/`restore` (`open.rs:291-328,362-373`): restores/removes `-shm` on open refusal so rejected opens do not leave sidecar mutations.
- **Observed gap**: Open does NOT run `PRAGMA quick_check` / `PRAGMA integrity_check` over data/index pages (only `sqlite_schema` traversal); interior data-page corruption is only caught on read/query or via `fathomdb doctor check-integrity --full` (`operator.rs:515-526,593-613`).

### 5. Automated Tests (Domain 1)

- **SIGKILL / process crash**:
  - `tests/durability_soak.rs`: `ac_034a_and_b_power_cut_zero_corruption_and_p99_lost_commit` (100 trials of `libc::kill(pid, SIGKILL)`, **gated behind `AGENT_LONG=1`**, skipped by default `agent-verify`); `ac_034c_os_crash_zero_committed_tx_loss` (**`#[ignore]` + panics — VM/sysrq substrate missing**, `durability_soak.rs:311-329`).
  - `tests/slice135_robustness_first.rs`: `slice135_process_kill_before_and_after_acknowledged_write` (gated `#![cfg(debug_assertions)]`).
  - `tests/slice85_crash.rs`: `actual_process_exits_preserve_atomic_intent_removal_redaction_and_receipt`.
  - `tests/slice83_availability.rs`: `process_crash_reopen_resumes_without_target_or_followup_engine_calls`.
  - `tests/slice100_interruption.rs`: `g2_case`, `g2_composed_existing_faults` (uses `libc::killpg`/`SIGKILL`).
  - `tests/pr_g1_tokenizer_crash_recovery.rs`: `ac_fts_tokenizer_reproject_recovers_after_crash`.
  - `tests/slice15d_projection_registry.rs`: `boot_rederive_converges_after_simulated_crash`.
- **ENOSPC / `SQLITE_FULL` & Fault Injection**:
  - `tests/slice135_robustness_first.rs`: `slice135_bounded_sqlite_full_write_rolls_back_and_reopens`, `slice135_persistent_sqlite_full_preserves_state_until_cap_lifts` (simulates `SQLITE_FULL` via `PRAGMA max_page_count=page_count+1` — **no real filesystem/tmpfs `ENOSPC` test exists**); `slice135_injected_pretransaction_refusal_preserves_reopened_state`.
  - `tests/write_boundary_atomicity.rs`: `structural_validation_refusal_leaves_full_state_unchanged`, `late_provenance_refusal_rolls_back_pending_enrolment`, `visibility_exhaustion_refusal_leaves_full_state_unchanged`, `trigger_suppressed_commit_refusal_leaves_full_state_unchanged`, `row_trigger_commit_refusal_leaves_full_state_unchanged`, `consolidate_out_of_cluster_verdict_rolls_back_applied_invalidate`, `validation_precedes_mutation_for_generated_batches` (proptest).
  - `tests/tc91_projection_commit_hardening.rs`: `tc91_projection_commit_busy_is_reported_and_redispatched`, `tc91_projection_commit_storage_error_is_reported_and_redispatched`, `tc91_projection_commit_failure_at_mean_pin_is_rollback_safe`, `tc91_projection_commit_failure_survives_stop_and_reopen`.
  - `tests/pr2b_mean_recompute.rs`: `recompute_fault_rolls_back_fully`.
- **Corruption on Open & Recovery**:
  - `tests/durability_open_path.rs`: `ac_035a_{wal_replay,header,schema,embedder_identity}_corruption_refuses_open`, `ac_035b_{wal_replay,header,schema,embedder_identity}_shape`, `slice40_projection_generation_corruption_shape`, `ac_035b_code_is_bit_stable_across_runs`, `ac_035c_lock_released_after_corruption_{header,schema}`, `probe_wal_sidecar_bounded_read`.
  - `tests/truncate_wal.rs`: `malformed_wal_recovery_is_reachable_without_weakening_public_open`, `corrupt_main_database_is_refused_without_mutation`, `counterfeit_current_schema_with_malformed_wal_refuses_without_mutation`.
  - `tests/check_integrity.rs`: `ac_043a_three_section_report_on_healthy_db`, `ac_043b_full_run_keeps_three_sections`, `ac_043c_full_findings_include_integrity_check_code`.
  - `tests/provider_admission.rs`: `none_rejects_malformed_profile_{name,revision,dimension}_as_corruption`.
  - `fathomdb-cli/tests/recovery_cli.rs`: `malformed_wal_recovery_is_reachable_after_accept_data_loss`, `malformed_wal_without_acceptance_is_byte_unchanged`, `t_026_safe_export_covers_wal_only_commits`.

---

## Domain 2: Schema & Store-Format Evolution

### 1. Store Format / Schema Version Header

- Defined in `src/rust/crates/fathomdb-schema/src/lib.rs:24,30`:
  - `pub const SCHEMA_VERSION: u32 = 37;`
  - `pub const PRAGMA_USER_VERSION: &str = "user_version";` (stored in SQLite's `PRAGMA user_version` header field).

### 2. Opening Older (`< 37`) or Newer (`> 37`) Stores

- All production open paths set `admission: DatabaseAdmission::CurrentOnly` (`open.rs:796`).
- Before acquiring/mutating lock metadata or opening a read-write SQLite connection (`open.rs:853-868`):
  1. `acquire_lock_without_metadata_mutation` locks `<db>.sqlite.lock` without writing PID bytes (`open.rs:447-481`).
  2. `admit_current_database` (`open.rs:349-374`) checks `metadata`:
     - Missing file or `len() == 0` → returns `Ok(())` (fresh bootstrap allowed).
     - Non-empty file → snapshots `-shm` (`ShmSnapshot::capture`), opens a **read-only** SQLite connection (`mode=ro`, `SQLITE_OPEN_READ_ONLY`, `query_only=ON`, `open.rs:330-347`), reads effective `PRAGMA user_version` (including any valid WAL), and requires **exact equality** `seen == SCHEMA_VERSION` (`open.rs:364`).
     - For **both** `seen < 37` and `seen > 37`: restores/deletes `-shm` (`shm.restore()`) and fails closed with `EngineOpenError::IncompatibleSchemaVersion { seen, supported: 37 }` (`open.rs:365-368`) without mutating `.sqlite`, `-wal`, `-shm`, or `.lock` bytes.
- Verified by `tests/slice95_visibility_coalescing.rs:152` (`format36_refusal_preserves_database_wal_shm_and_lock_bytes`), `tests/slice60_store_format.rs:41` (`format34_is_refused_without_mutating_database`), `tests/compatibility.rs:53,74` (`ac_047_rejects_05_shaped_database_before_use`, `future_schema_version_is_also_rejected`), and `tests/truncate_wal.rs:201,235`.

### 3. Migration Machinery

- **In-code status**: `fathomdb-schema/src/lib.rs` still contains the full 37-step `MIGRATIONS` array (steps `1..=37`) and transactional `migrate_with_event_sink` / `apply_one` (`BEGIN IMMEDIATE`, execute SQL, update `PRAGMA user_version`, `COMMIT` or `ROLLBACK`, `fathomdb-schema/src/lib.rs:1427-1497`), plus static guards (`check_migration_accretion`, TC-11 `logical_id` pin).
- **Production reality — Fresh-database-only, ZERO automatic or CLI upgrades**:
  - Because `admit_current_database` rejects every non-empty DB where `user_version != 37`, `migrate_with_event_sink` in production (`open.rs:1256`) **only ever runs 0 → 37 on fresh/empty databases**.
  - Upgrading an existing store (e.g. 35 → 36 → 37) is **not supported in production**; `DatabaseAdmission::TestMigrations` and `Engine::open_with_migrations_for_test` are compiled ONLY under `#[cfg(feature = "migration-test-hooks")]` (`open.rs:281-282,694-714`).
  - `fathomdb-cli` has **only two root commands**: `recover` and `doctor` (`fathomdb-cli/src/lib.rs:99-104`); there is **no `migrate` or `upgrade` CLI command**.
  - **Gap for production**: Any store-format bump requires offline export/re-ingest into a fresh DB; there is no supported in-place upgrade path.

### 4. Embedder / Vector / Index Evolution

- **Identity binding**:
  - `_fathomdb_embedder_profiles` stores `(profile='default', name, revision, dimension, mean_vec)` (`open.rs:2251,2282`).
  - Production `EmbedderChoice` is closed to `Default` (pinned `fathomdb-bge-small-en-v1.5`, rev `5c38ec7c405ec4b44b94cc5a9bb96e735b38267a`, dim `384`, `open.rs:1879-1881,2190-2195`) or `None`; caller-supplied embedders are `#[cfg(any(test, feature = "test-hooks", feature = "tc5-benchmark"))]` only (`open.rs:2201-2205`).
  - On open with a provider attached, `check_embedder_profile` (`open.rs:2243-2381`) fails closed on any mismatch with `EmbedderIdentityMismatch` or `EmbedderDimensionMismatch` (also validates `mean_vec.len() == 4 * dimension`).
  - `ensure_vector_partition` (`vector_storage.rs:41-72`) enforces exact `vec0` DDL match (`float[dim]`, `bit[dim]`, metadata columns, `chunk_size=64`).
  - `run_vector_equivalence_probe` (`vector_equivalence.rs:107-220`) runs 45 deterministic probes against `_fathomdb_embed_probe` (cached via fingerprint in `_fathomdb_open_state`), refusing open with `VectorEquivalenceMismatch` if L2 drift > `1e-5` or any Phase-1 sign flip > `0` (`vector_equivalence.rs:16,21`).
  - Opening with `EmbedderChoice::None` reads the stored profile for metadata/lexical access (`open.rs:1335-1365`) without inference.
- **Re-embed / Rebuild Capabilities & Limitations**:
  - **`doctor recompute-mean`** (`Engine::recompute_mean`, `mean.rs:427-472`, CLI `fathomdb-cli/src/lib.rs:203,772`):
    - Re-derives `mean_vec` from existing `vector_default.embedding` f32 BLOBs and re-quantizes `embedding_bin` via `DELETE+INSERT` (working around sqlite-vec's `xUpdate` subtype bug, `mean.rs:135-142`) inside a **single `BEGIN IMMEDIATE` transaction** serialized under `commit_gate` + writer `connection` mutex (`mean.rs:436-461`).
    - Safe/atomic against concurrent readers (WAL snapshot isolation) and crash-atomic (proven by `pr2b_mean_recompute.rs::recompute_fault_rolls_back_fully`).
    - **Limitations**: (1) Rejected with `EmbedderNotConfigured` for non-`bge-small` identities (`mean.rs:430-432`); (2) loads **all** `(rowid, embedding)` BLOBs into RAM at once (`mean.rs:308-320`) and holds both `commit_gate` and the writer lock for the entire O(N) rewrite; (3) requires exclusive `.lock` (cannot run from CLI while an app process holds the DB open).
  - **`recover --accept-data-loss --rebuild-vec0` / `--rebuild-projections`** (`projection_rebuild.rs:43-177`):
    - Freezes scheduler, drains up to 30s (`REBUILD_DRAIN_TIMEOUT_MS`), truncates shadow tables, resets `projection_cursor = 0`, replays canonical rows, bumps `ProjectionGenerationId`, and lets workers re-embed asynchronously (`projection_rebuild.rs:63-176`).
    - **Limitation**: Cannot change embedder identity or vector dimension (`_fathomdb_embedder_profiles` is never updated for model/dim changes; `vector_default` DDL is never reshaped to a new dimension). Switching embedding models or dimensions requires creating a new database and re-ingesting.

---

## Domain 3: Concurrency, Isolation & Multi-Process / Multi-Thread Behavior

### 1. Thread Safety & Runtime Topology

- **`fathomdb-engine::Engine`** (`lib.rs:519-626`): `Send + Sync`.
  - **Single writer connection** behind `connection: Arc<Mutex<Option<Connection>>>` (`lib.rs:555`), coordinated with `physical_maintenance.writer_turn()` (`write.rs:437`, `physical_maintenance.rs:33-49`) and `maintenance_admission: Arc<Admission>` (`maintenance_admission.rs:26-92`).
  - **8 thread-affine read-only workers** (`READER_POOL_SIZE = 8`, `reader_pool.rs:106,121-128`): each thread owns one `query_only=ON` SQLite `Connection`; idle-first dispatch over zero-capacity rendezvous `SyncSender` channels (`reader_pool.rs:115-120,616`).
  - **Projection subsystem** (`projection_runtime.rs:496-599`, `runtime_configuration.rs:254-261`): 1 dispatcher thread (`fathomdb-projection-dispatcher-0`) + `scheduler_runtime_threads` worker threads (default `2`, configurable `1..=64`), each owning its own `open_runtime_connection`; parallel embedding via `EmbedDispatcher` (`embedder_pool_size` default `5`, range `1..=64`); commits serialized by `commit_gate: Mutex<()>` (`projection_runtime.rs:240`).
  - **Physical cleanup worker**: 1 background thread (`fathomdb-physical-cleanup`) when `PhysicalErasurePolicy::Autonomous` (`open.rs:1161-1167`, `physical_maintenance.rs:60-61`).
- **`fathomdb-sdk::Engine`** (`fathomdb-sdk/src/engine.rs:29-36`): `Send + Sync` wrapper holding `Arc<CoreEngine>` and `Mutex<SubscriberSlot>`.
- **`fathomdb-py`** (`fathomdb-py/src/engine.rs:181-227`, `fathomdb-py/src/ffi.rs:70-81`): `PyEngine` holds `Arc<RustEngine>`. Blocking engine calls release the Python GIL via `py.detach(|| catch_unwind(...))` (`ffi.rs:76`, `engine.rs:202`) and reject re-entrant calls from Python logging callbacks (`logging_subscriber::reject_reentry`).
- **`fathomdb-napi`** (`fathomdb-napi/src/engine.rs:5-58`, `fathomdb-napi/src/execution.rs:9-38`): `Engine` holds `Arc<RustEngine>`. All async methods offload blocking SQLite/engine work to Tokio's blocking pool via `tokio::task::spawn_blocking` + `catch_unwind` (`execution.rs:14`, `engine.rs:30`), keeping the libuv main loop unblocked; non-blocking accessors use `call_engine_sync`.

### 2. Multi-Process Access & Locking

- **Sidecar lock implementation** (`open.rs:447-491`, `fathomdb-schema/src/lib.rs:38-43`):
  - Canonicalizes path first (`canonical_database_path`, resolving symlinks and rejecting dangling symlinks so symlink aliases share one lock namespace, `open.rs:376-424`).
  - Opens `<canonical_db_path>.lock` (mode `0o600` on Unix) and acquires an **exclusive, non-blocking** OS advisory lock via `std::fs::File::try_lock()` (`open.rs:472`; `flock` on Unix / `LockFileEx` on Windows).
  - Writes current PID into `.lock` only after schema admission succeeds (`open.rs:431-444,868`).
- **Contention behavior**:
  - **Immediate typed error, NO `busy_timeout` retry**: `TryLockError::WouldBlock` immediately returns `EngineOpenError::DatabaseLocked { holder_pid }` (`open.rs:474-476`), which CLI maps to exit code `71` (`LOCK_HELD`, `fathomdb-cli/tests/operator_cli.rs:377,437`).
- **Two processes opening simultaneously**:
  - **Strictly forbidden (single-process exclusive)**. App + CLI `doctor`, App + MCP server (`fathomdb-mcp/src/registry.rs:1031`), or two app instances all contend on the exclusive `.lock` and the second opener fails immediately with `DatabaseLocked`.
  - **No cross-process concurrent read-only mode**: There is no `try_lock_shared` or read-only `Engine::open`. Even the strictly read-only `inspect_data_plane_integrity` (`operator/data_plane.rs:394-441`) requires acquiring an **exclusive** `try_lock()` on `.lock` and refuses with `InspectionNotQuiescent` if the lock is held OR if `-wal`/`-journal` is non-empty.
- **NFS / Network Filesystem detection**:
  - **Absent**: Zero `statfs`/`statvfs`/filesystem-type checks or NFS/CIFS/SMB warnings exist anywhere in `src/rust/crates/`. (Windows local verbatim path `\\?\C:\` UNC-lock hazard is checked in `connection_runtime.rs:149-188`.)

### 3. Isolation, Frozen Reads & WAL Hygiene

- **Frozen Reads / Snapshot Isolation** (`frozen_read.rs:56-337`, `reader_transaction.rs:8-22`):
  - Individual reads run inside short-lived `BEGIN DEFERRED` transactions on pooled `query_only=ON` reader connections (`reader_transaction.rs:13`).
  - `FrozenReadContextV1` is **NOT a long-lived SQLite transaction**. `mint_inner` (`frozen_read.rs:208-273`) opens a short deferred tx, captures `(database_id, effective_valid_at, canonical_write_boundary, read_visibility_generation, dependency_generation, projection_cursor, registry_digest, serving_digest, context_digest)`, HMAC-SHA256 authenticates it into a stateless token (`fdbfr1.<hex>.<mac>`), and immediately commits the tx (`frozen_read.rs:261`).
  - Subsequent frozen reads open a fresh short-lived reader tx, authenticate the token, and call `validate_snapshot` (`frozen_read.rs:326-337`), failing closed with `FrozenReadErrorReason::StateDrifted` if any visible table changed. Drift detection is O(1) via 57 `AFTER INSERT/UPDATE/DELETE` triggers across 19 tables advancing `_fathomdb_read_visibility_state.(generation, state_nonce)` (coalesced to one bump per batch via `VisibilityCoalescingGuard`, `write_commit.rs:357-425,554-579`).
- **WAL Checkpoint Management & Starvation**:
  - Because `FrozenReadContextV1` holds **zero** SQLite locks or transactions between calls, long-lived frozen contexts **cannot starve WAL checkpoints**.
  - **Ordinary writes / steady state**: relies exclusively on SQLite's default `wal_autocheckpoint = 1000` pages. No periodic background WAL checkpointer exists for non-erasure traffic, and normal `Engine::close()` relies on SQLite's automatic last-handle checkpoint after readers join before the writer closes (`runtime_lifecycle.rs:25-37`).
  - **Explicit `PRAGMA wal_checkpoint(TRUNCATE)` paths**:
    1. Foreground erasure (`erasure.rs:1234-1291`, `wal_runtime.rs:778-807`): runs `wal_checkpoint_truncate_once(false)` (sets `busy_timeout = 0` to fail fast) with bounded retry; if a concurrent reader pins WAL across all retries, fails closed with `EngineError::ErasureIncomplete { stage: "wal_checkpoint" }`.
    2. Background `physical_maintenance` worker (`physical_maintenance.rs:134-145,182-195`): gates new readers via `PhysicalReaderAdmission::pause()` (`physical_reader_admission.rs:22-38`, 100ms drain timeout) before issuing `PRAGMA wal_checkpoint(TRUNCATE)` with `busy_timeout = 0`.
    3. Operator CLI `recover --accept-data-loss --truncate-wal` / `--complete-erasures` (`operator/data_plane.rs:47-65,239-252`, `wal_runtime.rs:755-761`).

### 4. Automated Concurrency Tests (Domain 3)

- **Multi-thread read/write & DDL**:
  - `tests/lifecycle_reliability.rs:197`: `ac_021_zero_sqlite_schema_warnings_under_concurrent_reads_and_ddl` (8 reader threads + concurrent DDL/rebuilds; 5s smoke by default, 60s under `AGENT_LONG=1`).
  - `tests/slice135_robustness_first.rs:92`: `slice135_concurrent_read_write_reopens_exact_state` (2 writers + 2 readers).
  - `tests/slice75_feature_interactions.rs:232`: `concurrent_writes_projection_and_search_never_duplicate_or_expose_deleted_rows`.
  - `tests/perf_gates.rs:1492,1657`: `ac_020_concurrent_only`, `ac_a3_counters_concurrent`.
  - `src/slice90_concurrent_close_tests.rs:61,96`: `close_waits_for_active_primary_sqlite_operation_before_releasing_lock`, `concurrent_close_waits_for_active_reader_before_releasing_database_owners`.
  - `src/python/tests/test_slice100_logging_subscriber.py:303`: `test_concurrent_attach_close_finishes_and_cannot_resurrect_logger`.
- **Writer vs Projection Worker / SQLite Lock Promotion Races**:
  - `tests/tc57_governed_write_race.rs`: `tc57_repro_governed_write_loop_races_projection_worker`, `tc57_mechanism_held_write_lock_upgrade_is_unretryable_busy_5`, `tc57_mechanism_stale_snapshot_upgrade_is_busy_snapshot_517`, `tc57_mechanism_control_write_first_is_retryable`.
  - `tests/tc90_transition_write_race.rs`: `tc90_repro_transition_loop_races_projection_worker`, `tc90_stress_transition_loop_under_saturating_burst_load`, `tc90_mechanism_engine_transition_under_held_write_lock_survives`.
  - `tests/slice40_projection_generation_races.rs`: `stale_worker_result_cannot_publish_into_a_new_generation`, `worker_computing_across_generation_transition_discards_stale_result`, `worker_at_write_lock_boundary_discards_after_transition`, `publication_holding_write_lock_linearizes_before_transition`.
  - `tests/slice85_owner_races.rs`: `releasing_owner_keeps_new_acquisition_excluded_until_projection_thaw`, `already_admitted_projection_scan_is_drained_before_handle_grant`.
- **Cursor-Race Tests**:
  - `tests/cursors.rs`: `ac_059a_projection_cursor_is_monotonic_non_decreasing`, `ac_059b_write_cursor_is_satisfied_by_projection_cursor_and_queryable`, `failed_commit_does_not_publish_projection_cursor`, `concurrent_search_does_not_observe_speculative_failed_cursor`.
  - `tests/cursor_read_after_write.rs:75`: `projection_cursor_bounds_observed_row_count` (~1000-iteration race fixture, **gated behind `AGENT_LONG=1`**).
- **Multi-process & Lock Contention**:
  - `tests/compatibility.rs:178,202,221`: `second_live_open_is_locked_and_close_releases_lock`, `live_open_uses_one_lock_namespace_across_database_symlink_aliases`, `dangling_database_symlink_is_not_bootstrapped_as_a_fresh_path`.
  - `tests/lifecycle_reliability.rs:48,70,101`: `ac_022a_close_releases_lock_for_sibling_process`, `ac_022b_close_does_not_leak_file_descriptors`, `ac_022c_process_exits_within_five_seconds_after_close_returns`.
  - `fathomdb-cli/tests/operator_cli.rs:377,437,795`: `t_pr2b_recompute_mean_lock_held_exits_71`, `t_045_lock_held_outcome_maps_to_exit_71`, `t_s34_dump_mutations_lock_held_exits_71`.
  - `fathomdb-cli/tests/slice30_operator_integrity_cli.rs:98,136,158,200,214`: `existing_database_without_product_lock_refuses_without_creation`, `symlink_alias_uses_the_resolved_target_product_lock`, `alias_held_engine_blocks_operator_inspection_through_both_spellings`, `held_product_lock_refuses_with_private_v1_error`, `nonempty_wal_and_journal_refuse_without_alteration`.
  - `src/python/tests/test_typed_errors.py:35`: `test_database_locked_engine_triggered`.
- **WAL Checkpoint / Reader Pinning**:
  - `tests/erasure_completeness.rs`, `tests/slice82_physical_erasure.rs`, `tests/slice80_property_lifecycle.rs`, `tests/slice83_availability.rs`, `tests/truncate_wal.rs:346` (`valid_wal_busy_does_not_claim_recovery`), `fathomdb-cli/tests/recovery_cli.rs:467` (`busy_truncate_wal_is_retryable_not_accepted_loss`), `src/reader_pool.rs:8,61` (`gated_data_and_full_queue_cannot_strand_diagnostic_inventory`, `delayed_real_reader_handoff_keeps_complete_autocommit_inventory`).

---

## Key Observed Gaps Summary

1. **Durability / Power-loss**: Writer uses `synchronous=NORMAL` (risk of recent WAL commit loss on true OS crash/power cut); OS-crash test `ac_034c_os_crash_zero_committed_tx_loss` is `#[ignore]`/unimplemented; `ac_034a_and_b` SIGKILL soak and `cursor_read_after_write` race are skipped unless `AGENT_LONG=1`; `SQLITE_FULL` is only tested via `PRAGMA max_page_count` (no true filesystem `ENOSPC`).
2. **PRAGMA Hygiene**: `PRAGMA foreign_keys=ON` is never enabled; `cache_size` stays at 2 MiB default; `open_runtime_connection` omits `synchronous=NORMAL` (asymmetric with writer).
3. **Schema & Embedder Evolution**: Zero in-place store-format upgrades in production (non-empty `< 37` refused; fresh-DB-only); zero in-place embedder model/dimension migration (pinned single `bge-small` model; `recompute-mean` is O(N) RAM + full writer-lock hold).
4. **Multi-Process / Operational Concurrency**: Strictly single-process exclusive (`.lock` `try_lock`); no cross-process read-only mode (cannot run `doctor` diagnostics or MCP server alongside a live app); zero NFS/network-FS detection or warning; no periodic WAL checkpointer outside erasure workloads.
