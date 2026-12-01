---
title: Schema Management and Data Migration Architecture
status: PROPOSED
date: 2026-11-29
target_release: 0.8.34
owner: dev/design/schema-management/design.md
desc: Engineering design note defining how FathomDB manages on-disk SQLite schemas, multi-version offline migrations, derived-index evolution, migration auditability, golden fixtures, and streaming logical export/import reshapes from Schema 37 into 1.0+ (remediated after gemini-4-carbon-medium adversarial review).
---

# Schema Management and Data Migration Architecture

**Status:** `PROPOSED` design specification for `0.8.34`, remediated against the `gemini-4-carbon-medium` adversarial review (`dev/notes/production-readiness/schema-management-review-carbon-medium.md`). Promotes to `ACTIVE` / `"class": "maintained"` in `dev/design/document-lifecycle.json` and `dev/design/current-owner-authority.json` once `0.8.34` Slice 0 ratifies the partial-supersession ADR (`supersedes_in_part: ADR-0.8.26`) and Slice 10 lands code witnesses, establishing an explicit ownership split with `dev/design/migrations.md` (historical `0.6.0` open-report/event contract) and `dev/design/recovery.md`.

**Traces To:** [Schema and Data Migration Requirements and Acceptance Criteria](requirements-and-acceptance.md) (`SM-REQ-01`..`SM-REQ-12`, `SM-AC-01`..`SM-AC-15`), `dev/design/migrations.md`, `dev/adr/ADR-0.8.31-cli-pypi-wheel-and-37-to-38-upgrade.md`, `dev/adr/ADR-0.8.32-durability-sync-mode-and-power-loss-oracle.md`, and `dev/plans/0.8.34/plan.md`.

---

## 1. Current Baseline & Concrete Gaps on `HEAD` (Schema `39`)

As of `0.8.32`/`0.8.33` (`SCHEMA_VERSION = 39`), FathomDB already ships:

- Exact-version fail-closed runtime open (`DatabaseAdmission::CurrentOnly` in `fathomdb-engine/src/open.rs`) refusing `< 39` and `> 39`.
- Single-source `fathomdb_schema::TABLE_MANIFEST` (`36` tables: `31` regular + `5` virtual) and `60` classified read-visibility triggers across `20` tables (`dev/design/migrations.md`).
- Offline operator root `fathomdb migrate --backup-dir <dir> <db>` implementing `migrate_37_to_38` and `migrate_38_to_39` in `fathomdb-engine/src/operator/migrate.rs` with committed golden fixtures (`dev/fixtures/golden-0.8.30-schema37.sqlite` [`620 KiB`] and `golden-0.8.31-schema38.sqlite` [`984 KiB`]).
- An internal single-JSON logical export seam in `fathomdb-engine/src/logical_export.rs` (`LOGICAL_EXPORT_FORMAT_V1 = "fathomdb.logical-export/v1"`, `#[serde(deny_unknown_fields)]`, covered by `AC32-BACKUP-REBUILD-01..04` and fuzz targets).
- An unpopulated legacy `_fathomdb_migrations(step_id, applied_at_ms)` table created in Step 2 (`fathomdb-schema/src/lib.rs`) that `apply_one` never writes to.

Seven verified gaps prevent the current `HEAD` implementation from scaling into FathomDB's permanent multi-release practice:

1. **Per-pair CLI hardcoding & redundant backups:** `fathomdb-cli/src/lib.rs` manually calls `migrate_38_to_39`, catches `UnsupportedVersion`, and chains `migrate_37_to_38` + `migrate_38_to_39` — creating two full backups and running WAL truncation and full `PRAGMA integrity_check` twice.
2. **Dead migration table & no audit lineage:** `_fathomdb_migrations` is empty; no record exists of which transitions ran, their DDL SHA-256 checksums, applying binary version, or pre-migration backup digest.
3. **`.lock` mutation on refusals & missing symlink/reparse hardening:** `open.rs` calls `pending_lock.cleanup_if_created()` only on `DatabaseNotFound` (leaking a 0-byte `.lock` on `IncompatibleSchemaVersion` when `.lock` was absent); `operator/migrate.rs` calls `pending_lock.initialize()` (truncating and writing PID into `.lock`) *before* read-only preflights; and shared `acquire_lock_without_metadata_mutation` / `inspect_data_plane_integrity` omit `O_NOFOLLOW | O_CLOEXEC` (Unix) and `FILE_ATTRIBUTE_REPARSE_POINT` checks (Windows).
4. **Preflight vs. Stage 7 divergence & missing connection hardening:** Live `count_edge_endpoint_preflight` ignores `n.state = 'active'` and `n.scope = ep.scope`, whereas Stage 7 `semantic_section` (`collect_operator_edge_endpoint_findings`) enforces both. Migration connections also omit `PRAGMA secure_delete = ON`, `PRAGMA synchronous = FULL`, and `PRAGMA foreign_keys = OFF` + Stage 6 `PRAGMA foreign_key_check`.
5. **Backup dir collision & non-atomic backup write:** `precheck_backup_dir` compares directory path to file path (failing to block `--backup-dir == canonical_db.parent()`) and writes `<backup>.sqlite` directly in place instead of `.part` -> verify -> `fsync` -> rename.
6. **Single-JSON RAM-bound export seam:** `logical_export.rs` (`v1`) buffers all canonical node bodies in RAM and has no streaming public `fathomdb export` / `fathomdb import` CLI container (`v2`) for Tier C structural reshapes.
7. **Stale `.sql` linter blind spot:** `scripts/agent-lint-migrations.py` scans 11 stale `migrations/001..013.sql` files rather than validating the live macro-expanded Rust `STEP_*_SQL` constants in `fathomdb-schema`.

---

## 2. Three-Tier Schema Change Taxonomy

Every schema or persistence change in FathomDB MUST be classified into one of three tiers before design review:

| Tier | Change Class | Permitted Mechanism | Examples | Forbidden Patterns |
| :--- | :--- | :--- | :--- | :--- |
| **Tier A** | **Canonical DDL (Expand-and-Contract)** | In-place transactional SQLite DDL inside `MigrationStep` (`BEGIN IMMEDIATE`). Additive columns carry safe `DEFAULT` or `NULL`. Table recreations follow SQLite's 12-step rule (`foreign_keys = OFF`, `DELETE FROM _tmp` before `DROP TABLE _tmp`, Stage 6 `foreign_key_check`). | `ALTER TABLE canonical_nodes ADD COLUMN ...`, new metadata/index tables, `_fathomdb_commit_timestamps`, `_fathomdb_schema_migrations` (`DROP TABLE _fathomdb_migrations`). | Unreviewed ad-hoc legacy table-copy shims; silent dropping of unmigrated columns. |
| **Tier B** | **Derived Indexes, Triggers & Projections** | Idempotent transactional drop/recreate for lightweight derived metadata/triggers (`visibility_coalescing_trigger_sql!`, EAV/property tables, non-destructive `vec0` metadata reshapes preserving f32 vectors); **or** generation-bump + explicit `projections_pending = true` flag for heavy vector/FTS repopulation. | Adding visibility triggers, backfilling `canonical_property_values` (bracketed by `MigrationVisibilityCoalesceGuard`), reshaping `vec0` columns (`38 -> 39`). | Mutating canonical rows to patch derived drift; silently leaving `vec0`/FTS out of sync with `projection_cursor`. |
| **Tier C** | **Structural / Breaking Store Reshapes** | Lossless streaming **`fathomdb export` -> `fathomdb import`** (`fathomdb.logical-export/v2`) into a fresh target store, OR verified offline snapshot rewrite (`VACUUM INTO`) when only page-level storage settings change. | Converting legacy `auto_vacuum = NONE` stores to `PRAGMA auto_vacuum = INCREMENTAL`, switching embedder model/dimension, migrating to a new vector index backend. | Running non-transactional `VACUUM` or partial multi-tx table rewrites inside an in-place `fathomdb migrate` step. |

**Critical SQLite `PRAGMA secure_delete = ON` Note:** SQLite's `secure_delete = ON` zeroes cells deleted by `DELETE` or `UPDATE`, **not** whole tables removed via `DROP TABLE`. Therefore, any migration step that creates a temporary staging table (`_tmp`) holding canonical or operational payloads MUST execute `DELETE FROM _tmp;` before `DROP TABLE _tmp;` under `PRAGMA secure_delete = ON` so temporary pages are zero-filled before entering the freelist.

---

## 3. Declarative Migration Architecture (Clean Crate Split)

### 3.1 Leaf-Crate `StepMetadata` in `fathomdb-schema`

`fathomdb-schema` remains a pure leaf crate with zero dependency on `fathomdb-engine`. After the `0.8.34` Slice 10 hotspot split (`schema/{mod,migrations,manifest,triggers}.rs`), every upgrade edge `V -> V+1` (`V >= 37`) declares pure static metadata in `fathomdb-schema`:

```rust
pub enum MigrationTier { TierA, TierB }

pub struct StepMetadata {
    pub from_version: u32,
    pub to_version: u32,                       // invariant: to_version == from_version + 1
    pub id: &'static str,                      // e.g. "S38-PROP-GRAPH", "S39-COMPOSITE", "S40-LEDGER"
    pub tier: MigrationTier,
    pub sql: &'static str,                     // executed automatically by runner before apply_pre_stamp
    pub rust_apply_version_tag: &'static str,  // explicit tag for Rust logic; required if sql is empty
    pub step_checksum_sha256: &'static str,    // pinned SHA-256 over (id || sql || rust_apply_version_tag)
    pub needs_projection_rebuild: bool,
}
```

### 3.2 Engine Handler Registry & `MigrationChainRunner` in `fathomdb-engine`

`fathomdb-engine::operator::migrate` binds engine-specific handlers to each `StepMetadata` entry:

```rust
pub struct EngineMigrationStep {
    pub meta: &'static fathomdb_schema::StepMetadata,
    /// Schema-version-aware read-only preflight safe to run in Stage 2 / `--plan`
    /// against an unmigrated store at `seen_version <= meta.from_version`.
    pub chain_preflight: fn(&Connection, seen_version: u32) -> Result<StepPreflightReport, MigrateError>,
    /// Immediate pre-step invariant check on the RW connection right before hop `k -> k+1`
    /// when `PRAGMA user_version == meta.from_version`.
    pub pre_apply_check: fn(&Connection) -> Result<(), MigrateError>,
    /// Runs inside `BEGIN IMMEDIATE` AFTER `meta.sql` executes and BEFORE `PRAGMA user_version = to_version`.
    pub apply_pre_stamp: fn(&Connection, &mut MigrationContext) -> Result<(), String>,
    /// Runs inside the SAME `BEGIN IMMEDIATE` AFTER `PRAGMA user_version = to_version` is stamped
    /// (e.g., `rehash_serving_declaration_for_schema_38`, which reads `user_version >= 38`).
    pub apply_post_stamp: fn(&Connection, &mut MigrationContext) -> Result<(), String>,
    /// Post-chain verification when `meta.to_version == SCHEMA_VERSION`.
    pub verify_post: fn(&Connection) -> Result<(), String>,
}
```

**Registry Invariants (enforced by Rust tests in `fathomdb-schema` and `fathomdb-engine`):**

1. **Strict contiguity & exhaustiveness:** Adjacent entries satisfy `steps[i].to_version == steps[i+1].from_version`, `steps.last().to_version == SCHEMA_VERSION`, and a unit test asserts 1:1 bijection between `fathomdb_schema::UPGRADE_STEPS` and `fathomdb_engine::operator::migrate::ENGINE_STEPS`.
2. **Non-vacuous checksums:** `step_checksum_sha256` hashes `id + "\0" + sql + "\0" + rust_apply_version_tag`, so Rust-only or hybrid steps can never produce a vacuous empty-string hash.
3. **Bootstrap equivalence:** Running fresh bootstrap (`0 -> SCHEMA_VERSION`) configured with identical `_fathomdb_projection_registry` + `EmbedderIdentity` and running `0 -> 37 -> ... -> SCHEMA_VERSION` MUST yield identical normalized `sqlite_schema` DDL, `TABLE_MANIFEST` coverage, and trigger counts.
4. **Immutability of shipped steps:** Once a release containing `from_version -> to_version` publishes, its `step_checksum_sha256` and upgrade semantics are frozen.
5. **`MigrationVisibilityCoalesceGuard`:** `MigrationContext` provides a guard setting `_fathomdb_read_visibility_state.coalescing = 1` around bulk in-transaction derived backfills (such as `backfill_canonical_property_values_for_schema_38`), resetting `coalescing = 0` and bumping visibility generation/nonces once before commit — avoiding `M` per-row trigger firings on large stores.

### 3.3 Append-Only Audit Ledger (`_fathomdb_schema_migrations`)

Schema `40` retires the unpopulated Step-2 `_fathomdb_migrations` table (`DROP TABLE IF EXISTS _fathomdb_migrations;`, giving the accretion guard a concrete table removal) and introduces `_fathomdb_schema_migrations`:

```sql
DROP TABLE IF EXISTS _fathomdb_migrations;

CREATE TABLE _fathomdb_schema_migrations (
    to_version           INTEGER PRIMARY KEY CHECK (to_version > from_version),
    from_version         INTEGER NOT NULL CHECK (from_version >= 0),
    step_id              TEXT    NOT NULL CHECK (length(step_id) > 0),
    step_checksum_sha256 TEXT    NOT NULL CHECK (length(step_checksum_sha256) = 64 AND step_checksum_sha256 = lower(step_checksum_sha256)),
    applied_at_ms        INTEGER NOT NULL CHECK (applied_at_ms >= 0),
    fathomdb_version     TEXT    NOT NULL CHECK (length(fathomdb_version) > 0),
    backup_sha256        TEXT    CHECK (
        (mode = 'bootstrap' AND backup_sha256 IS NULL) OR
        (mode = 'offline_migrate' AND backup_sha256 IS NOT NULL AND length(backup_sha256) = 64 AND backup_sha256 = lower(backup_sha256))
    ),
    duration_ms          INTEGER NOT NULL CHECK (duration_ms >= 0),
    mode                 TEXT    NOT NULL CHECK (mode IN ('bootstrap', 'offline_migrate'))
) WITHOUT ROWID;
```

- **Fresh bootstrap (`before == 0 && after >= 40`):** `fathomdb_schema::migrate_with_event_sink` inserts one `mode = 'bootstrap'` row `(from_version = 0, to_version = SCHEMA_VERSION, backup_sha256 = NULL)` inside the bootstrap transaction.
- **Chained offline migration across `< 40 -> >= 40`:** `MigrationContext` buffers transition records for hops `< 40` (`37 -> 38`, `38 -> 39`) applied during the current `MigrationChainRunner` run; once Step `40` creates `_fathomdb_schema_migrations`, Step `40` flushes those buffered rows alongside Step `40`'s own row inside Step `40`'s transaction. Stores already upgraded to `39` by an older `0.8.32` binary record rows starting from `39 -> 40`.
- **Lockstep metadata sync:** Update `fathomdb_schema::TABLE_MANIFEST` and `src/inspector/src/admission.rs` (`manifest_columns`) in the same commit that adds Schema `40`, and expose lineage readout via `fathomdb doctor migration-history [--json] <db-path>` (and `dump-schema`).

---

## 4. Exact 8-Stage Execution Protocol (`fathomdb migrate`)

**CLI Signature & Exit Codes:**

```text
fathomdb migrate --backup-dir <DIR> [--allow-current] [--json] <DB_PATH>
fathomdb migrate --plan [--json] <DB_PATH>            # alias: --dry-run (--backup-dir not required)
fathomdb migrate --restore <BACKUP_SQLITE> [--json] <DB_PATH>   # verified rollback helper
```

- Exit codes align strictly with `dev/interfaces/cli.md`: `0` (success / `--plan` ok / `--allow-current` already current), `65` (`DOCTOR_FOUND_ISSUES` — Stage 7 integrity findings, preserving `backup_path` + `backup_sha256` in JSON), `70` (`UNRECOVERABLE` — `AlreadyCurrent` by default, `UnsupportedVersion`, `PendingErasure`, `DanglingEdges`, `BackupDirInvalid`, `DatabaseInvalid`, `RollbackFailedOrDdlAborted`), `71` (`LOCK_HELD`).

### Pipeline Stages

1. **Stage 1 — Path Canonicalization & Non-Mutating Hardened Lock (`PendingDatabaseLock`):**
   - Canonicalize `<db-path>` (reject dangling symlinks) and validate non-empty regular DB file.
   - Acquire `PendingDatabaseLock` via shared `acquire_lock_without_metadata_mutation` hardened with `O_NOFOLLOW | O_CLOEXEC` (POSIX) and `FILE_ATTRIBUTE_REPARSE_POINT` refusal (Windows) — also protecting `open.rs` and `inspect_data_plane_integrity`. Lock held -> exit `71` (`E_MIGRATE_LOCK_HELD`); symlink/non-regular `.lock` -> exit `70` (`E_MIGRATE_DATABASE_INVALID`).
   - **Do NOT call `pending_lock.initialize()` in Stage 1–2.** On any Stage 1–2 refusal or `--plan` exit, call `pending_lock.cleanup_if_created()` so `.lock` existence and bytes remain untouched. (Fix `open.rs` identically so `Engine::open` calls `cleanup_if_created()` on all admission refusals, not just `DatabaseNotFound`.)
   - Re-validate target file after lock acquisition and reject non-empty `-journal` or malformed `-wal` header.
2. **Stage 2 — Read-Only Chain Discovery & Version-Aware Preflights:**
   - Capture `ShmSnapshot` (restored on any Stage 2 refusal or `--plan` exit).
   - Open strictly read-only (`SQLITE_OPEN_READ_ONLY`, `mode=ro`, `query_only=ON`) and read effective `PRAGMA user_version` (`seen`).
   - If `seen == SCHEMA_VERSION`: restore `-shm`, cleanup `.lock` if created, return `AlreadyCurrent` (exit `70` by default; exit `0` with `status: "already_current"` if `--allow-current`).
   - If `seen < 37` or `seen > SCHEMA_VERSION`: restore `-shm`, cleanup `.lock` if created, fail closed `E_MIGRATE_UNSUPPORTED_VERSION`.
   - Resolve `chain = ENGINE_STEPS[seen .. SCHEMA_VERSION]`.
   - Run **global fail-closed preflights** on the read-only connection:
     - **Erasure debt check:** Refuse (`E_MIGRATE_PENDING_ERASURE`) any unclosed `_fathomdb_dependency_closures` (`phase != 'complete'`), active `_fathomdb_erasure_requests` in `'executing' | 'sanitizing' | 'finalizing'`, root/FTS sanitation debt, or pending telemetry redaction debt — emitting accurate remediation: complete physical debt using the **source release's** `fathomdb recover --accept-data-loss --complete-erasures` (since current-schema `recover` refuses `< SCHEMA_VERSION`), or attach the original telemetry sink on the source `Engine` for telemetry debt. Unadmitted `phase = 'queued'` explicit-maintenance requests (`logical_state == 'unchanged_by_this_request'`) are **preserved intact** across migration (matching `dev/plans/0.8.34/plan.md` `R34-02` and `STEP_39_SQL`).
     - **Edge-endpoint parity preflight:** Match Stage 7 `collect_operator_edge_endpoint_findings` exactly — require same-scope (`scope = ''` on `v37`, `n.scope = e.scope` on `>= v38`) AND `n.state = 'active'` (current or superseded-only active); fail closed `E_MIGRATE_DANGLING_EDGES` before backup or mutation.
     - Execute each `step.chain_preflight(ro_conn, seen)` across `chain` (queries written safely against `seen`'s actual schema).
   - **If `--plan` / `--dry-run` is set:** restore `-shm`, cleanup `.lock` if created, emit JSON/text plan (`seen -> target`, ordered steps, tiers, preflight report, `projections_pending`, estimated backup bytes), and exit `0`.
3. **Stage 3 — Lock Initialization, Backup Dir Check, Connection Hardening & Quiescent WAL Truncation:**
   - Validate `--backup-dir` exists, is writable, and **`canon_backup_dir != canonical_db.parent()`** (refuse parent-dir collision with `E_MIGRATE_BACKUP_DIR`).
   - Now call `pending_lock.initialize()` (writing PID into `.lock` only once mutation is authorized).
   - Open read-write connection configured with:
     - `PRAGMA busy_timeout = 0`
     - `PRAGMA secure_delete = ON`
     - `PRAGMA synchronous = FULL`
     - `PRAGMA foreign_keys = OFF`
   - Run `PRAGMA wal_checkpoint(TRUNCATE)` (`busy == 0`, `log == 0`, `checkpointed == 0`).
   - Run **post-truncate free-space check** (hard refusal `E_MIGRATE_BACKUP_DIR`): inspect `statvfs`/mount `dev_id` for `<db-path>` and `--backup-dir`; require `>= 2.2 * db_bytes` when both share one filesystem, or `>= 1.2 * db_bytes` on each filesystem when separate.
4. **Stage 4 — Single Atomic Streaming Pre-Chain Backup & SHA-256 Receipt:**
   - Stream-copy `<db-path>` once into `<backup-dir>/<stem>.schema<seen>.<utc>-<pid>.sqlite.part` using a fixed `64 KiB` buffer while hashing source bytes, `fsync` `.part`, re-read `.part` via streaming `64 KiB` SHA-256 and assert exact match against source digest, atomically rename `.part -> .sqlite`, write `.sha256.part` -> `fsync` -> rename `.sha256`, and `sync_all()` parent directory on Unix.
   - **Exactly one backup per `fathomdb migrate` invocation** (even across `37 -> 38 -> 39 -> 40`).
5. **Stage 5 — Per-Step Atomic Execution Loop (Correct Version-Stamp Ordering):**
   - For each `step` in `chain`:
     - Run `step.pre_apply_check(conn)` (at exact `user_version == step.meta.from_version`).
     - `BEGIN IMMEDIATE`
     - Execute `step.meta.sql` (when non-empty), then `step.apply_pre_stamp(conn, &mut ctx)` (with `DELETE FROM _tmp;` before any `DROP TABLE _tmp;` and `MigrationVisibilityCoalesceGuard` around bulk derived backfills).
     - Test-only fault hook: `fire_migrate_before_version_stamp_hook(path, step.meta.to_version)`.
     - Stamp `PRAGMA user_version = <step.meta.to_version>`.
     - Execute `step.apply_post_stamp(conn, &mut ctx)` (e.g., `rehash_serving_declaration_for_schema_38`, which reads `user_version >= 38`).
     - Record transition telemetry in `ctx`; if `step.meta.to_version >= 40`, flush any buffered `< 40` rows + current step row into `_fathomdb_schema_migrations` referencing Stage-4 `backup_sha256`.
     - `COMMIT`.
   - **Failure / rollback discipline:** On any error in step `k -> k+1`, immediately run `ROLLBACK` + `PRAGMA wal_checkpoint(TRUNCATE)`, **drop and close `conn`** (never reusing rolled-back `vec0` vtab state), and return `MigrateError::RollbackFailedOrDdlAborted` carrying `seen_version = k`, `completed_steps`, `failed_step`, `backup_path`, and `backup_sha256`. Operators can either fix the fault and re-run `fathomdb migrate` (resuming cleanly from `k`) or run `fathomdb migrate --restore <backup.sqlite> <db-path>`.
6. **Stage 6 — Post-Chain WAL Truncation & Full Schema Invariant Verification:**
   - Run `PRAGMA wal_checkpoint(TRUNCATE)`.
   - Run `PRAGMA foreign_key_check` (must return 0 rows).
   - Run complete post-schema checks: `audit_schema_sqlite_master` (`TABLE_MANIFEST` completeness), `BUILTIN_NON_VISIBILITY_TRIGGERS`, visibility triggers, `projection_generation::current_generation`, final `step.verify_post(conn)`, and `admit_current_database` admission check.
7. **Stage 7 — Full Integrity & Erasure Verification:**
   - Run 3-section integrity (`PRAGMA integrity_check`, logical, semantic) and `collect_pending_erasures(conn)` (confirming zero in-progress erasures; unadmitted `queued` requests reported transparently).
   - If `integrity_clean()` is false, return exit `65` (`DOCTOR_FOUND_ISSUES`) with `backup_path` + `backup_sha256` preserved in output.
8. **Stage 8 — Clean Offline Shutdown & Report Emission:**
   - `fathomdb migrate` stays strictly offline and model-free (zero network downloads, zero CUDA init, `-wal` remains `0` bytes).
   - Drop connection, release `.lock`, and emit structured JSON/text `MigrateReport` including `projections_pending: bool`, `completed_steps`, `backup_path`, `backup_sha256`, and integrity summary.

### Verified Rollback Helper (`fathomdb migrate --restore <BACKUP_SQLITE> <DB_PATH>`)

Manual backup restoration is the #1 SQLite operator footgun because leaving stale `<db>.sqlite-wal` or `<db>.sqlite-shm` files next to a restored `.sqlite` file corrupts state on reopen. `fathomdb migrate --restore` acquires the hardened `.lock`, verifies `<backup>.sqlite` against `<backup>.sqlite.sha256`, unlinks stale `-wal`/`-shm`/`-journal` sidecars, streams `<backup>.sqlite` to `<db>.sqlite.restore.part` -> `fsync` -> atomic rename over `<db>.sqlite`, `fsync`s the parent directory, and runs read-only integrity verification.

---

## 5. Tier C Escape Hatch: `fathomdb.logical-export/v2`

**Relationship to Shipped `v1`:** `src/rust/crates/fathomdb-engine/src/logical_export.rs` already ships `LOGICAL_EXPORT_FORMAT_V1 = "fathomdb.logical-export/v1"` as a single-JSON `#[serde(deny_unknown_fields)]` internal seam (`AC32-BACKUP-REBUILD-01..04`, fuzzed by `fuzz_wire_codecs` and `fuzz_export_and_open_recovery`). To avoid breaking shipped `v1` or its fuzz corpora, the public streaming container introduced in `0.8.34` uses **`LOGICAL_EXPORT_FORMAT_V2 = "fathomdb.logical-export/v2"`**.

**CLI Surface & Exit Codes:**

```text
fathomdb export --out <DIR_OR_TAR> [--include-vectors] [--include-audit] [--json] <DB_PATH>
fathomdb import --in <DIR_OR_TAR> [--reuse-vectors] [--auto-vacuum incremental|none] [--json] <NEW_DB_PATH>
```

- Exit codes match `dev/interfaces/cli.md`: `0` (OK), `66` (`EXPORT_FAILURE`), `70` (`UNRECOVERABLE`), `71` (`LOCK_HELD`).
- **Target safety & memory bound:** `fathomdb import` refuses any existing non-empty `<NEW_DB_PATH>` (non-overwrite) and acquires hardened `.lock` before writing; streaming export/import bounds working RSS overhead to **`<= 16 MiB`** (never loading all `canonical_nodes` bodies into RAM).
- **Complete Authority Scope:** Exports `manifest.json` (format `"fathomdb.logical-export/v2"`, source `SCHEMA_VERSION`, `EmbedderIdentity`, `physical_erasure_policy`, `dependency_generation`, record counts, per-file SHA-256 checksums) + streaming NDJSON files covering **all 12 `DurableAuthority` tables + `non_canonical_terminal_cursors` (preventing `advance_projection_cursor` stalls) + `_fathomdb_vector_kinds` + completed `_fathomdb_dependency_closures` (preventing closure-ineligible row resurrection) + opt-in/default `OptInAudit` tables (`_fathomdb_actuation_receipts`, `_fathomdb_actuation_receipt_source_refs`)** + optional packed uncentered `vectors.f32.bin` + `vector_spans.ndjson` + content-free `_fathomdb_embed_probe` (45 fixed public probe rows).
- **Derived-state & rowid hygiene:**
  - **NEVER export** `embedding_bin`, `mean_vec`, FTS5 shadow tables, or unkeyed implicit SQLite B-tree rowids on `WITHOUT ROWID` / `write_cursor`-keyed tables — **while explicitly preserving** `operational_mutations.id` (public `--after-id` cursor) and `vector_rowid` span ordinals.
  - **Fail closed** on any in-progress physical erasure obligation.
  - **Vector import rules:** Defaults to re-embedding; `--reuse-vectors` requires exact `EmbedderIdentity` match, pins `mean_vec` **iff `identity_requires_mean_centering && vector_count >= 256`** (`NULL` below `256`, matching Inspector admission), recomputes `embedding_bin`, and verifies open-time 45-probe equivalence against exported `_fathomdb_embed_probe` rows.
  - **Token invalidation contract:** Importing into a fresh DB mints a new `_fathomdb_database_id` and `_fathomdb_read_context_key`, intentionally invalidating all prior `FrozenReadContextV1`, `PageCursor`, `fdbev1.`, and `fdbgev1.` tokens.
  - **Target storage settings:** Fresh DBs created by `fathomdb import` default to `PRAGMA auto_vacuum = INCREMENTAL` once adopted, providing the clean Tier C conversion path for legacy `NONE` stores.

---

## 6. Compatibility Window & Governance Policy

| Policy Dimension | Pre-1.0 (`0.8.34` – `0.9.x`) | Post-1.0 (`1.0.0+`) |
| :--- | :--- | :--- |
| **Supported Upgrade Floor** | Standing forward chain from **`SCHEMA_VERSION = 37` (`0.8.30`)** to current `SCHEMA_VERSION`. Prototype stores `< 37` remain unsupported. | Standing **`N-2` published schema formats** via offline `fathomdb migrate`, plus unbounded longevity via `fathomdb.logical-export/v2`. |
| **Downgrade Policy** | Forward-only. Downgrading restores the verified pre-migration backup via `fathomdb migrate --restore`. | Forward-only. Verified pre-chain backup is mandatory. |
| **Runtime Open Admission** | Default `Engine::open` stays `CurrentOnly`. Any opt-in SDK `Engine.open(..., migrate=True)` remains gated on `0.8.34` Open HITL Decision #1. | Same default (`CurrentOnly`). |
| **ADR Scope** | `supersedes_in_part: ADR-0.8.26` (lifts only the no-migration clause for offline `fathomdb migrate`; keeps `CurrentOnly` default open and no-parallel-V1/V2 API governance). | Full `1.0` SemVer & format-compatibility ADR. |

---

## 7. Verification, Golden Fixtures & Rust-Backed Linter Governance

### 7.1 Golden Historical Fixture Matrix (CI & Release Enforced)

Use the existing committed SHA-256-pinned fixtures under `dev/fixtures/`:

- `dev/fixtures/golden-0.8.30-schema37.sqlite` (`620 KiB`, published `0.8.30`, retains `src-erase-1` absence check)
- `dev/fixtures/golden-0.8.31-schema38.sqlite` (`984 KiB`, published `0.8.31`, retains `src-erase-1` absence check)
- `dev/fixtures/golden-0.8.32-schema39.sqlite` (`<= 1.5 MiB` budget, published `0.8.32`, includes completed physical erasure of `CANARY_ERASED_PII` plus one unadmitted `phase = 'queued'` erasure request)
- Plus one newly frozen golden fixture (`<= 1.5 MiB`) added at every future `SCHEMA_VERSION` release.

**Required CI & Qualification Gates:**

1. Full-chain upgrade + semantic oracle (`v37 -> current`, `v38 -> current`, `v39 -> current`).
2. Bootstrap-vs-migrated normalized schema equality (matching `_fathomdb_projection_registry` + `EmbedderIdentity`).
3. Per-step fault injection (`arm_migrate_before_version_stamp_hook_for_test` on every step in `chain`, asserting exact rollback, `SELECT count(*) FROM vector_default` health on reopen, and clean resume).
4. QEMU/KVM `dm-flakey` power-loss cut-point test mid-`fathomdb migrate` under `synchronous = FULL` (extending `0.8.32`'s `AC32-DMFLAKEY` harness).
5. `SCHEMA_VERSION + 1` and `< 37` refusal with exact `.sqlite`/`-wal`/`-shm`/`.lock` byte/existence preservation.
6. Actual packaged wheel smoke in `.github/workflows/ci.yml` and `.github/workflows/release.yml` (`build-python-cli`): build `fathomdb-cli` wheel via `maturin build`, install into a `PATH`-stripped venv (zero `cargo`), and execute `fathomdb migrate` against the golden fixture matrix.

### 7.2 Rust-Backed Migration Linter (Replacing Brittle Python `.sql` Scanning)

Rather than duplicating SQL lexing in Python over macro-heavy Rust files (`concat!(..., visibility_coalescing_trigger_sql!())`):

1. Retire the 11 stale `src/rust/crates/fathomdb-schema/migrations/001..013.sql` duplicate files.
2. Have `scripts/agent-lint-migrations.sh` invoke a fast deterministic Rust lint binary/test in `fathomdb-schema` over the **actual expanded `MIGRATIONS` & `UPGRADE_STEPS` strings**, enforcing:
   - `TC-11` `check_migration_logical_id_pin`,
   - `check_migration_accretion` (`CREATE TABLE` / `ADD COLUMN` offset by `DROP TABLE` / `DROP COLUMN` or `-- MIGRATION-ACCRETION-EXEMPTION:`),
   - Step contiguity and non-vacuous `step_checksum_sha256` verification,
   - Tier-A/Tier-B `INSERT INTO ... SELECT FROM` / `REPLACE INTO ... SELECT FROM` allowlisting (explicitly grandfathering Steps `<= 39`, including `STEP_39_SQL`'s `_s39_*_tmp` copies, and requiring `-- MIGRATION-INSERT-SELECT-ALLOW: <reason>` per statement on `> 39`), and
   - Exhaustiveness against `fathomdb-engine`'s `ENGINE_STEPS` registry.

---

## 8. Implementation Mapping (`0.8.34`) & Lifecycle Promotion

1. **Slice 10 (ADR `#104`, Release State, Hotspot Splits & Golden `v39` Fixture):** Ratify `ADR-0.8.34-standing-migration-and-day2-maintenance.md` (`#104`); freeze `dev/fixtures/golden-0.8.32-schema39.sqlite`; split `fathomdb-schema`, `fathomdb-cli`, and `fathomdb-engine` root hotspots with lockstep conformance & boundary-gate updates.
2. **Slice 20 (Schema `40`, `auto_vacuum` Bootstrap, `.lock` Hardening, Un-gated `MigrationChainRunner`, SDK Opt-In & Rust Linter):**
   - Ship `StepMetadata` + Schema `40` (`DROP TABLE _fathomdb_migrations`, `CREATE TABLE _fathomdb_schema_migrations`, `TABLE_MANIFEST` + Inspector `admission.rs` sync) + fresh-store `PRAGMA auto_vacuum = INCREMENTAL` bootstrap.
   - Ship un-gated `pub(crate)` `MigrationChainRunner` (Stages 1–8 + `--plan`/`--dry-run` + `--allow-current` + `--restore` + `MigrationVisibilityCoalesceGuard`) + opt-in SDK `OpenOptions` / `Engine.open(..., migrate=True, migrate_backup_dir=...)` (`HITL-1`, explicit backup dir required), fix `open.rs` `.lock` cleanup & `O_NOFOLLOW | O_CLOEXEC` / Windows reparse-point hardening across `open.rs`, `operator/data_plane.rs`, `migration_runner`, and `inspector/admission.rs`, fix `count_edge_endpoint_preflight` parity, and ship Rust-backed `scripts/agent-lint-migrations.sh`.
3. **Slice 30 (Streaming `fathomdb export` / `fathomdb import` `v2` & Lifecycle Promotion):**
   - Ship streaming `fathomdb.logical-export/v2` (`<= 16 MiB` RSS, mandatory completed `_fathomdb_dependency_closures`, failing closed on `phase = 'queued'` erasure obligations while `migrate` preserves them per `HITL-3`), and flip both `dev/design/schema-management/*.md` docs to `status: ACTIVE` / `"class": "maintained"` in `dev/design/document-lifecycle.json` and `dev/design/current-owner-authority.json`.
4. **Slice 50 (Fault Injection, `dm-flakey`, Wheel Smoke & Parity Qualification):** Prove `SM-AC-01`..`SM-AC-15` end-to-end including per-step rollback + `vec0` reopen health, `dm-flakey` mid-migrate cut-point, zero erasure resurrection, and CI/release `fathomdb-cli` wheel upgrade proofs.
