---
title: FathomDB 0.8.34 Slice 30 Design — Streaming Logical Export & Import (fathomdb.logical-export/v2)
status: ACTIVE
target_release: 0.8.34
slice: 30
date: 2026-12-01
---

# Slice 30 Design — Streaming Logical Export & Import (`fathomdb.logical-export/v2`) (`ACTIVE`)

## 1. Container Format (`fathomdb.logical-export/v2`)

Container mode is determined strictly by path: if `--out` (on `export`) ends with `.tar`, or `--in` (on `import`) is a regular file (or ends with `.tar`), use the zero-dependency streaming POSIX USTAR `.tar` codec; otherwise use a flat directory container. No nested subdirectories are permitted in either mode.

### 1.1 `manifest.json` (`#[serde(deny_unknown_fields)]`, max `1 MiB`)

- `format`: `"fathomdb.logical-export/v2"` (exact match)
- `source_schema_version`: `u32` (must equal `SCHEMA_VERSION` `40` on `HEAD`)
- `fathomdb_version`: `String` (`env!("CARGO_PKG_VERSION")`)
- `embedder_identity`: `Option<ManifestEmbedderIdentityV2>` (`{ profile, name, revision, dimension }`, `#[serde(deny_unknown_fields)]`, `None` when source had no embedder profile; keeps semver-pinned `fathomdb-embedder-api` untouched)
- `vector_dimension`: `Option<u32>` (`<= LOGICAL_EXPORT_MAX_VECTOR_DIM` `4096`; required iff `include_vectors && vector_count > 0`)
- `physical_erasure_policy`: `PhysicalErasurePolicy` (`"autonomous" | "explicit_maintenance"`)
- `dependency_generation`: `u64`
- `max_closure_sequence`: `u64`
- `include_vectors`: `bool`
- `include_audit`: `bool`
- `files`: ordered `Vec<ManifestFileEntry>` (`#[serde(deny_unknown_fields)]`: `{ path, sha256, byte_len, row_count }`) covering **every** NDJSON and binary file in the container (no extra undeclared files allowed; `manifest.json` MUST NOT appear in `files`; every `sha256` is 64-char lowercase hex).

### 1.2 Explicit Table-to-File Mapping (Zero Ambiguity vs. `TABLE_MANIFEST`)

Every `DurableAuthority` table in `fathomdb_schema::TABLE_MANIFEST` has one dedicated flat NDJSON file (1 JSON object per line, `#[serde(deny_unknown_fields)]`, max line `16 MiB`, ordered deterministically by primary key / `write_cursor`):

| Export Group | Source Table / State | Archive File | Notes |
| --- | --- | --- | --- |
| Mandatory Authority (1) | `canonical_nodes` | `canonical_nodes.ndjson` | Ordered by `write_cursor ASC` |
| Mandatory Authority (2) | `canonical_edges` | `canonical_edges.ndjson` | Ordered by `write_cursor ASC` |
| Mandatory Authority (3) | `operational_collections` | `operational_collections.ndjson` | Ordered by `name ASC`; imported via `INSERT OR REPLACE` (handles Step-4-seeded `projection_failures`) |
| Mandatory Authority (4) | `operational_mutations` | `operational_mutations.ndjson` | Ordered by `id ASC`; **preserves exact `id`** |
| Mandatory Authority (5) | `operational_state` | `operational_state.ndjson` | Ordered by `(scope, collection_name, record_key)` |
| Mandatory Authority (6) | `_fathomdb_artifact_revisions` | `artifact_revisions.ndjson` | Ordered by `(scope, revision_id)` |
| Mandatory Authority (7) | `_fathomdb_source_versions` | `source_versions.ndjson` | Ordered by `(scope, source_id, source_version_id)` |
| Mandatory Authority (8) | `_fathomdb_source_links` | `source_links.ndjson` | Ordered by `(scope, artifact_revision_id)` |
| Mandatory Authority (9) | `_fathomdb_source_dependencies` | `source_dependencies.ndjson` | Ordered by `(scope, dependency_id)` |
| Mandatory Authority (10) | `_fathomdb_projection_registry` | `projection_registry.ndjson` | Ordered by `(entity_class, name)` |
| Mandatory Authority (11) | `_fathomdb_vector_kinds` | `vector_kinds.ndjson` | Ordered by `kind ASC` |
| Mandatory Authority (12) | `_fathomdb_commit_timestamps` | `commit_timestamps.ndjson` | Ordered by `write_cursor ASC` |
| Mandatory Runtime Cursor | `_fathomdb_projection_terminal` (`owner_kind = 'non_canonical'`) | `non_canonical_terminal_cursors.ndjson` | `{"write_cursor": <i64>}` per line; prevents `advance_projection_cursor` stalls |
| Mandatory Closures | `_fathomdb_dependency_closures` (all rows; active physical closures already refused at preflight) | `dependency_closures.ndjson` | **Never** audit-gated; preserves completed physical and any non-physical closures |
| Opt-In Audit (`--include-audit`) | `_fathomdb_actuation_receipts` | `actuation_receipts.ndjson` | Ordered by `(scope, operation_id)` |
| Opt-In Audit (`--include-audit`) | `_fathomdb_actuation_receipt_source_refs` | `actuation_receipt_source_refs.ndjson` | Ordered by `(scope, operation_id, ref_kind, ref_value)` |
| Opt-In Vectors (`--include-vectors`) | `vector_default` (uncentered `f32` only) | `vectors.f32.bin` | Packed little-endian `f32`; finite only; **never** `embedding_bin` or `mean_vec` |
| Opt-In Vectors (`--include-vectors`) | `_fathomdb_vector_rows` (+ `vector_default.created_at`) | `vector_rows.ndjson` | `{ rowid, kind, write_cursor, created_at }`, ordered by `rowid ASC`; **preserves `vector_rowid` & `created_at`** |
| Opt-In Vectors (`--include-vectors`) | `_fathomdb_vector_spans` | `vector_spans.ndjson` | Ordered by `vector_rowid ASC` |
| Opt-In Vectors (`--include-vectors`) | `_fathomdb_embed_probe` | `embed_probe.ndjson` | `{ probe_ordinal, probe_text, reference_vec: Vec<f32>, embedder_name, embedder_revision, dim }`; 0 or 45 content-free rows for open-time `TC-68` equivalence |

Intentionally **not** exported (rebuilt or regenerated on fresh target DB): all 6 `DerivedProjection` tables (`canonical_attributes`, `canonical_property_values`, `search_index*`, `property_search_index`), `embedding_bin` and `mean_vec`, terminal `_fathomdb_erasure_requests` (`'complete'`/`'withdrawn_before_removal'`), `_fathomdb_scope_visibility_watermarks`, `_fathomdb_read_visibility_state`, `_fathomdb_projection_generations`/`_current`, `_fathomdb_projection_state`, `_fathomdb_schema_meta`, `_fathomdb_schema_migrations`, and `_fathomdb_open_state` (only explicit policy/generation/closure-sequence metadata carry over via `manifest.json`).

## 2. Zero-Dependency Streaming POSIX USTAR `.tar` Rules

Because `tar` is not in `Cargo.lock`, `logical_export_v2.rs` implements a minimal, strict POSIX USTAR reader/writer (`512`-byte headers + `64 KiB` streaming copy + `512`-byte zero padding + `1024`-byte EOF blocks):

- **Writer:** Creates sibling staging directory `<out>.stage.d` atomically (`create_dir`, refusing pre-existing path/symlink), streams all NDJSON/`.bin` files into it (`64 KiB` `BufWriter` + streaming `Sha256`), writes `manifest.json` in `<out>.stage.d`, then creates `<out>.part` (`open_regular_file_nofollow` with `create_new = true`), writes **`manifest.json` FIRST** into `<out>.part` followed by each declared file in manifest order (enforcing single-member size `<= 0o77777777777` [`8 GiB - 1`], zeroing the 155-byte USTAR `prefix` at `345..500`, computing unsigned header checksum over `148..156` as `0x20`, zero-padding to 512 bytes, and appending two 512-byte all-zero EOF blocks), `fsync`s `<out>.part`, atomically renames `<out>.part -> <out>`, `sync_all()`s parent dir on Unix, and removes `<out>.stage.d`. On any error, cleans up both `<out>.part` and `<out>.stage.d`.
- **Reader (fail-closed security, O(1) RAM):**
  - Accepts **only** regular-file typeflags (`b'0'` or `b'\0'`), rejects any non-NUL byte in the 155-byte USTAR `prefix` (`345..500`), accepts only flat ASCII basenames in `name` (`0..100`, no `/`, `\`, `..`, NUL, or leading `.`), rejects symlinks (`b'2'`), hardlinks (`b'1'`), directories (`b'5'`), FIFOs/devices, PAX/GNU extensions, GNU base-256 (`0x80`) or non-octal sizes, bad unsigned header checksums, non-zero 512-byte padding, missing 1024-byte EOF blocks, any non-zero trailing bytes after EOF, duplicate entry names, `manifest.json` listed in `manifest.files`, and any file not declared in `manifest.json`.
  - **Pass 1 (single forward scan, O(1) RAM):** Reads the `.tar` sequentially; requires `manifest.json` (<= `1 MiB`) as the **first** `.tar` entry (failing closed if any other entry precedes it), parses `ManifestV2`, stream-verifies every declared entry's SHA-256 and `byte_len` using a `64 KiB` buffer, and records each entry's `(data_offset, byte_len)` in a small `BTreeMap<String, (u64, u64)>` (<= 20 entries).
  - **Pass 2 (bounded offset-slice streaming, zero temp extraction):** Opens independent `Take<BufReader<File>>` slices at recorded offsets in SQLite dependency order (allowing two bounded streaming passes over `vectors.f32.bin` for online `MeanAccumulator` + lockstep `vector_rows.ndjson` / `vector_spans.ndjson` / `vectors.f32.bin` insertion without buffering in RAM).

## 3. Filesystem, Lock, Sidecar & Precondition State Machine (Slice 20 Lessons)

Every operation enforces an **Ordered Precondition Barrier** (zero disk writes, zero `.lock` PID initialization, and zero sidecar mutations until all preflight checks pass):

| Phase | `fathomdb export` | `fathomdb import` |
| --- | --- | --- |
| Path & symlink checks | Canonicalize `<DB_PATH>`; normalize parent via `.filter(\|p\| !p.as_os_str().is_empty()).unwrap_or(".")`; refuse `--out` if **any** path exists (`symlink_metadata(&out).is_ok()`), or if canonical `--out` / `--out.parent()` collides with canonical `<DB_PATH>`, `<DB_PATH>.parent()`, `<DB_PATH>-{wal,shm,journal}`, or `<DB_PATH>.lock`. | Normalize `<NEW_DB_PATH>` via `canonicalize(parent).join(file_name)`; refuse if **any** inode exists at `<NEW_DB_PATH>` (`symlink_metadata().is_ok()`), if any of `-wal`/`-shm`/`-journal`/`.import.part`/`.import.part-{wal,shm,journal}` exists (`symlink_metadata`), if `<NEW_DB_PATH>.lock` is a symlink/reparse point, or (in `dir` mode) if `canonical_new_db_parent == canonical_in`. |
| Lock & `-shm` policy | Check `wal_nonempty` (`len() > 0`). Try writable `acquire_lock_without_metadata_mutation` first; if `PermissionDenied`/`ReadOnlyFilesystem` AND `!wal_nonempty`, fall back to read-only `open_regular_file_nofollow(&lock_path, false, false)` + `try_lock_shared` (returning `LOCK_HELD` `71` if held, `UNRECOVERABLE` `70` if symlink, and admitting absent `.lock` in a read-only dir under `immutable=1`). Never fall back when `wal_nonempty`. If `wal_nonempty`, capture `ShmSnapshot` and open `read_only_sqlite_uri`; otherwise open `immutable_uri`. Restore `ShmSnapshot` (if captured) and call `cleanup_if_created()` on error or completion. | Acquire hardened `.lock` (`PendingDatabaseLock`, un-initialized) on `<NEW_DB_PATH>`. Stage the entire target DB into `<NEW_DB_PATH>.import.part` (`open_regular_file_nofollow` with `create_new = true`). Keep `PendingDatabaseLock` un-initialized through `rename` so any failure before/during `rename` removes `<NEW_DB_PATH>.import.part*` and calls `pending_lock.cleanup_if_created()` (zero leaked `.lock`). After `rename` + parent-dir `sync_all()` succeed, call `pending_lock.initialize()` so `<NEW_DB_PATH>.lock` is present for immediate offline `doctor data-plane-integrity` inspection. |
| Source / archive preflight | Refuse non-empty `-journal` or malformed `-wal`; set `PRAGMA cache_size = -4096`; inside one `BEGIN DEFERRED` snapshot verify `user_version == SCHEMA_VERSION` (`40`), `audit_schema_39_sqlite_master`, and active erasure gates (`pending_physical_closures`, `physical_erasure::active`, non-terminal `_fathomdb_erasure_requests` including `phase = 'queued'` per `HITL-3`, and `erasure_pending_redaction` mutations — **not** `has_diagnostics`, so normal `"dirty"` FTS state exports cleanly). | Pass 1: parse `manifest.json` (`deny_unknown_fields`, `<= 1 MiB`), reject unknown/missing/extra files and `manifest.json` in `files`, stream-verify every file's `64 KiB` SHA-256 and `byte_len`, reject `source_schema_version != 40`, reject `dim > 4096`, reject `include_vectors == false` when `--reuse-vectors` is requested, and verify `expected_embedder` match when supplied. |
| Atomic commit & promotion | Directory mode: create `<DIR>.part` (`create_dir`), write all files + `manifest.json`, `fsync` files + dir, atomic rename `<DIR>.part -> <DIR>`, `sync_all()` parent dir. `.tar` mode: atomic rename `<out>.part -> <out>`, `sync_all()` parent dir, remove `<out>.stage.d`. | Bootstrap `<NEW_DB_PATH>.import.part` with `PRAGMA auto_vacuum = INCREMENTAL` (or `NONE` if `--auto-vacuum none`) **strictly before** `journal_mode = WAL`, `PRAGMA cache_size = -4096`, and Schema-40 bootstrap (`'bootstrap'` ledger row), stream NDJSON + rebuild projections + synchronize state, run `PRAGMA wal_checkpoint(TRUNCATE)` (asserting `busy == 0` and 0-byte `-wal`) + `PRAGMA foreign_key_check` + `PRAGMA integrity_check == "ok"` + `audit_schema_39_sqlite_master` + `BUILTIN_NON_VISIBILITY_TRIGGERS` + 64-hex visibility-state validation, close connection, unlink `.import.part-wal`/`.import.part-shm`, `fsync` `.import.part`, atomically rename `<NEW_DB_PATH>.import.part -> <NEW_DB_PATH>`, `sync_all()` parent dir, and call `pending_lock.initialize()`. |

## 4. Streaming Memory Bound (`<= 16 MiB`) & Projection/Vector Import

- **Export:** Cursor-streams each table via `rusqlite::Statement::query` (`PRAGMA cache_size = -4096`) directly into a `64 KiB` `BufWriter` wrapped in a streaming `Sha256` writer. Never collects full tables into `Vec`.
- **Import:**
  1. Streams NDJSON lines (max `16 MiB`/line) directly into all 12 `DurableAuthority` tables (using `INSERT OR REPLACE` for `operational_collections` to handle Step-4-seeded `projection_failures`) and `_fathomdb_dependency_closures` inside `<NEW_DB_PATH>.import.part` (preserving exact `write_cursor`, `operational_mutations.id`, `physical_erasure_policy`, `dependency_generation`, `max_closure_sequence`, and `non_canonical_terminal_cursors`).
  2. **Zero `v1` RAM traps:** Never builds `node_bodies: BTreeMap` or `canonical_cursors: BTreeSet<u64>`. Derived FTS5 / attribute / property projections stream over `canonical_nodes` / `canonical_edges` one row at a time via prepared SQLite queries (and cursor ownership checks query `canonical_nodes`/`canonical_edges` via prepared SQL).
  3. **Runtime & Inspector state synchronization:**
     - Upsert `_fathomdb_open_state`: `_fathomdb_physical_erasure_policy`, `_fathomdb_dependency_generation`, `_fathomdb_closure_sequence` (`max(manifest.max_closure_sequence, max_imported_closure_sequence)`), `search_index_tokenizer_reproject_complete = '1'`, `tc33_edge_vector_prune_complete = '1'`, and fresh random hex `_fathomdb_database_id` (16B), `_fathomdb_read_context_key` (32B), `_fathomdb_erasure_store` (16B) (explicitly omitting `vector_equivalence_verified_fingerprint` and invalidating all prior `FrozenReadContextV1`, `PageCursor`, `fdbev1.`, `fdbgev1.` tokens).
     - Call `physical_erasure::mark_clean_in_tx(&tx)` and `projection_generation::install_restored_generation(&tx)` **before** inserting `_fathomdb_actuation_receipts` (rebinding any non-null `projection_generation_id` to the restored serving generation) and `_fathomdb_actuation_receipt_source_refs`.
     - Refresh `_fathomdb_read_visibility_state` with 64-char lower-hex `state_nonce` / `global_struct_nonce` (`coalescing = 0`, `generation >= 1`, `global_struct_gen >= 1`) and `_fathomdb_scope_visibility_watermarks`.
  4. **Vector handling:**
     - Default (no `--reuse-vectors`): seeds `_fathomdb_embedder_profiles (profile='default')` with `default_embedder_identity()` (`mean_vec = NULL`) + `ensure_vector_partition` + `reconcile_vector_attr_columns` (satisfying `fathomdb-inspector` admission and permitting built-in default `BGE` `Engine::open` to re-embed), leaves canonical vector-eligible cursors un-terminated so `advance_projection_cursor` reflects actual `projections_pending` (`projection_cursor_after < max_write_cursor`).
     - `--reuse-vectors`: requires `manifest.include_vectors == true`; when `vector_count == 0`, still initializes `_fathomdb_embedder_profiles` + `ensure_vector_partition` + `reconcile_vector_attr_columns` (using `manifest.embedder_identity` if `Some`, else `default_embedder_identity()`) so Inspector admission passes on empty-vector archives too; when `vector_count > 0`, requires non-empty `embedder_identity` + `vector_dimension` (matching `LogicalImportOptionsV2::expected_embedder` when provided); validates `vectors.f32.bin` byte length (`vector_count * dim * 4`); Pass A streams `vectors.f32.bin` (`64 KiB` chunks) rejecting any non-finite `f32` and accumulating `MeanAccumulator` iff `identity_requires_mean_centering && vector_count >= 256` (`mean_vec IS NULL` below `256`); Pass B streams `vectors.f32.bin` + `vector_rows.ndjson` + `vector_spans.ndjson` in lockstep, queries `(body, properties)` from `canonical_nodes`/`canonical_edges` by `write_cursor`, writes 10 fixed columns + dynamic `attr_<hex>` (`vector_attr_insert_fragments`) into `vector_default` with `vec_quantize_binary` `embedding_bin`, updates `_fathomdb_projection_terminal` + `_fathomdb_projection_state` (`last_enqueued_cursor`), and inserts validated `_fathomdb_embed_probe` rows (`0` or `45` contiguous `0..45` ordinals matching `manifest.embedder_identity`) so the next `Engine::open` enforces open-time `TC-68` equivalence.

## 5. CLI Surface, JSON Schemas & Module Boundaries

```text
fathomdb export --out <DIR_OR_TAR> [--include-vectors] [--include-audit] [--json] <DB_PATH>
fathomdb import --in <DIR_OR_TAR> [--reuse-vectors] [--auto-vacuum incremental|none] [--json] <NEW_DB_PATH>
```

- **Exit codes:** `0` (OK), `66` (`EXPORT_FAILURE` — bad container, SHA-256/manifest/probe/embedder mismatch, non-overwrite refusal, `--out` or `dir`-mode parent collision, member > `8 GiB - 1`), `70` (`UNRECOVERABLE` — active/queued erasure, wrong schema, corrupt DB/non-empty journal/bad WAL, symlink `.lock`), `71` (`LOCK_HELD` — `.lock` held or `wal_checkpoint(TRUNCATE)` `busy != 0`).
- **`export --json` schema:** `{ verb: "export", status: "ok", db_path, out_path, container_kind: "dir"|"tar", format: "fathomdb.logical-export/v2", source_schema_version: 40, include_vectors, include_audit, file_count, total_bytes, manifest_sha256 }` (or `{ verb: "export", status: "error", code, message }`, matching `migrate.rs` / `cli.md:247`).
- **`import --json` schema:** `{ verb: "import", status: "ok", in_path, db_path, container_kind: "dir"|"tar", format: "fathomdb.logical-export/v2", target_schema_version: 40, auto_vacuum: "incremental"|"none", reused_vectors, vector_count, mean_vec_pinned, projections_pending, manifest_sha256 }` (or `{ verb: "import", status: "error", code, message }`).
- **Boundaries & connection owners:** Register `reported logical_export_v2` in `dev/tools/module-boundary-policy.txt` (zero new `configuration-feature`/`configuration-case`), register every `Connection::open_with_flags` site in `scripts/tests/slice65_managed_connection_owners.py`, keep `logical_export_v2` strictly behind `#[cfg(feature = "operator")]` on `fathomdb` facade, and keep `dev/interfaces/rust.md` operator counts exact (baseline `43` types + `9` functions).
