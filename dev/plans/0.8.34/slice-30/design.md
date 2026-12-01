---
title: FathomDB 0.8.34 Slice 30 Design — Streaming Logical Export & Import (fathomdb.logical-export/v2)
status: DRAFT
target_release: 0.8.34
slice: 30
date: 2026-12-01
---

# Slice 30 Design — Streaming Logical Export & Import (`fathomdb.logical-export/v2`) (`DRAFT`)

## 1. Container Format (`fathomdb.logical-export/v2`)

Container mode is determined strictly by path: if `--out` (on `export`) ends with `.tar`, or `--in` (on `import`) is a regular file (or ends with `.tar`), use the zero-dependency streaming POSIX USTAR `.tar` codec; otherwise use a flat directory container. No nested subdirectories are permitted in either mode.

### 1.1 `manifest.json` (`#[serde(deny_unknown_fields)]`)

- `format`: `"fathomdb.logical-export/v2"` (exact match)
- `source_schema_version`: `u32` (must equal `SCHEMA_VERSION` `40` on `HEAD`)
- `fathomdb_version`: `String` (`env!("CARGO_PKG_VERSION")`)
- `embedder_identity`: `Option<EmbedderIdentity>` (`None` when source had no embedder profile)
- `vector_dimension`: `Option<u32>` (`<= LOGICAL_EXPORT_MAX_VECTOR_DIM` `4096`; required iff `include_vectors && vector_count > 0`)
- `physical_erasure_policy`: `PhysicalErasurePolicy` (`"autonomous" | "explicit_maintenance"`)
- `dependency_generation`: `u64`
- `max_closure_sequence`: `u64`
- `include_vectors`: `bool`
- `include_audit`: `bool`
- `files`: ordered `Vec<ManifestFileEntry>` (`#[serde(deny_unknown_fields)]`: `{ path, sha256, byte_len, row_count }`) covering **every** NDJSON and binary file in the container (no extra undeclared files allowed; every `sha256` is 64-char lowercase hex).

### 1.2 Explicit Table-to-File Mapping (Zero Ambiguity vs. `TABLE_MANIFEST`)

Every `DurableAuthority` table in `fathomdb_schema::TABLE_MANIFEST` has one dedicated flat NDJSON file (1 JSON object per line, `#[serde(deny_unknown_fields)]`, ordered deterministically by primary key / `write_cursor`):

| Export Group | Source Table / State | Archive File | Notes |
| --- | --- | --- | --- |
| Mandatory Authority (1) | `canonical_nodes` | `canonical_nodes.ndjson` | Ordered by `write_cursor ASC` |
| Mandatory Authority (2) | `canonical_edges` | `canonical_edges.ndjson` | Ordered by `write_cursor ASC` |
| Mandatory Authority (3) | `operational_collections` | `operational_collections.ndjson` | Ordered by `name ASC` |
| Mandatory Authority (4) | `operational_mutations` | `operational_mutations.ndjson` | Ordered by `id ASC`; **preserves exact `id`** |
| Mandatory Authority (5) | `operational_state` | `operational_state.ndjson` | Ordered by `(scope, collection_name, record_key)` |
| Mandatory Authority (6) | `_fathomdb_artifact_revisions` | `artifact_revisions.ndjson` | Ordered by `(scope, revision_id)` |
| Mandatory Authority (7) | `_fathomdb_source_versions` | `source_versions.ndjson` | Ordered by `(scope, source_id, source_version_id)` |
| Mandatory Authority (8) | `_fathomdb_source_links` | `source_links.ndjson` | Ordered by `(scope, artifact_revision_id)` |
| Mandatory Authority (9) | `_fathomdb_source_dependencies` | `source_dependencies.ndjson` | Ordered by `(scope, dependency_id)` |
| Mandatory Authority (10) | `_fathomdb_projection_registry` | `projection_registry.ndjson` | Ordered by `(entity_class, name)` |
| Mandatory Authority (11) | `_fathomdb_vector_kinds` | `vector_kinds.ndjson` | Ordered by `kind ASC` |
| Mandatory Authority (12) | `_fathomdb_commit_timestamps` | `commit_timestamps.ndjson` | Ordered by `write_cursor ASC` |
| Mandatory Runtime Cursor | `_fathomdb_projection_terminal` (`owner_kind = 'non_canonical'`) | `non_canonical_terminal_cursors.ndjson` | Prevents `advance_projection_cursor` stalls |
| Mandatory Closures | `_fathomdb_dependency_closures` (`phase = 'complete'`) | `dependency_closures.ndjson` | **Never** audit-gated; prevents row resurrection |
| Opt-In Audit (`--include-audit`) | `_fathomdb_actuation_receipts` | `actuation_receipts.ndjson` | Ordered by `(scope, operation_id)` |
| Opt-In Audit (`--include-audit`) | `_fathomdb_actuation_receipt_source_refs` | `actuation_receipt_source_refs.ndjson` | Ordered by `(scope, operation_id, ref_kind, ref_value)` |
| Opt-In Vectors (`--include-vectors`) | `vector_default` (uncentered `f32` only) | `vectors.f32.bin` | Packed little-endian `f32`; finite only; **never** `embedding_bin` or `mean_vec` |
| Opt-In Vectors (`--include-vectors`) | `_fathomdb_vector_rows` | `vector_rows.ndjson` | Ordered by `rowid ASC`; **preserves `vector_rowid`** |
| Opt-In Vectors (`--include-vectors`) | `_fathomdb_vector_spans` | `vector_spans.ndjson` | Ordered by `vector_rowid ASC` |
| Opt-In Vectors (`--include-vectors`) | `_fathomdb_embed_probe` | `embed_probe.ndjson` | 45 content-free probe rows for open-time `TC-68` equivalence |

## 2. Zero-Dependency Streaming POSIX USTAR `.tar` Rules

Because `tar` is not in `Cargo.lock`, `logical_export_v2.rs` implements a minimal, strict POSIX USTAR reader/writer (`512`-byte headers + `64 KiB` streaming copy + `512`-byte zero padding + `1024`-byte EOF blocks):

- **Writer:** Streams all NDJSON/`.bin` files into a sibling temporary staging directory `<out>.stage.d/` (`64 KiB` `BufWriter` + streaming `Sha256`), writes `manifest.json` last, then streams each staged file into `<out>.part` (`open_regular_file_nofollow`), `fsync`s `<out>.part`, atomically renames `<out>.part -> <out>`, and removes `<out>.stage.d/`. On any error, cleans up both `<out>.part` and `<out>.stage.d/`.
- **Reader (fail-closed security):** Accepts **only** regular-file typeflags (`b'0'` or `b'\0'`) with flat ASCII basenames (no `/`, `\`, `..`, NUL, or leading `.`), rejects symlinks (`b'2'`), hardlinks (`b'1'`), directories (`b'5'`), FIFOs/devices, PAX/GNU long-name overrides, duplicate entry names, truncated headers/bodies, bad header checksums, and any file not declared in `manifest.json`. Streams in two passes (Pass 1: locate `manifest.json` and stream-verify SHA-256 + `byte_len` + exact declared set; Pass 2: stream entries directly into SQLite) with zero temp extraction.

## 3. Filesystem, Lock, Sidecar & Precondition State Machine (Slice 20 Lessons)

Every operation enforces an **Ordered Precondition Barrier** (zero disk writes, zero `.lock` PID initialization, and zero sidecar mutations until all preflight checks pass):

| Phase | `fathomdb export` | `fathomdb import` |
| --- | --- | --- |
| Path & symlink checks | Canonicalize `<DB_PATH>`; normalize parent via `.filter(\|p\| !p.as_os_str().is_empty()).unwrap_or(".")`; refuse `--out` if it exists (non-empty dir or file), is a symlink, or collides with canonical `<DB_PATH>` or `<DB_PATH>.parent()`. | Normalize `<NEW_DB_PATH>` parent; refuse if `<NEW_DB_PATH>` exists (regular file or symlink), or if any of `-wal`/`-shm`/`-journal` exists (`symlink_metadata`), or if `<NEW_DB_PATH>.lock` is a symlink/reparse point. |
| Lock & `-shm` policy | Acquire hardened `.lock` via `open_regular_file_nofollow` (`PendingDatabaseLock`, un-initialized); if `<DB_PATH>-wal` has `len() > 0`, capture `ShmSnapshot` and open `read_only_sqlite_uri`; if `-wal` is absent or `0` bytes, open `immutable_uri` (works in read-only dirs without creating `-shm`). On any error or completion, restore `ShmSnapshot` (if captured) and call `pending_lock.cleanup_if_created()`. | Acquire hardened `.lock` (`PendingDatabaseLock`) on `<NEW_DB_PATH>`. Do **not** initialize `.lock` until container verification passes. Stage the entire target DB into `<NEW_DB_PATH>.import.part` (same directory, `open_regular_file_nofollow`). On any error, remove `<NEW_DB_PATH>.import.part` + its `-wal`/`-shm` and call `pending_lock.cleanup_if_created()`. |
| Source / archive preflight | Refuse non-empty `-journal` or malformed `-wal`; verify `user_version == SCHEMA_VERSION` (`40`), `audit_schema_39_sqlite_master`, and **all 5 erasure gates** (4 in-progress + `phase = 'queued'`, `HITL-3`) inside one `BEGIN DEFERRED` read snapshot before writing any output byte. | Pass 1: parse `manifest.json` (`deny_unknown_fields`), reject unknown/missing/extra files, stream-verify every file's `64 KiB` SHA-256 and `byte_len`, reject `source_schema_version != 40`, reject `dim > 4096`, reject `include_vectors == false` when `--reuse-vectors` is requested. |
| Atomic commit & promotion | Directory mode: write all files into `<DIR>.part/`, write `manifest.json` last, `fsync` files + dir, atomic rename `<DIR>.part -> <DIR>`. `.tar` mode: atomic rename `<out>.part -> <out>`. | Bootstrap `<NEW_DB_PATH>.import.part` with `PRAGMA auto_vacuum = INCREMENTAL` (or `NONE` if `--auto-vacuum none`) **strictly before** `journal_mode = WAL` and Schema-40 bootstrap (`'bootstrap'` ledger row inside Step-40 tx), stream NDJSON + rebuild projections, run `PRAGMA wal_checkpoint(TRUNCATE)` + `PRAGMA foreign_key_check` + `PRAGMA integrity_check == "ok"` + `audit_schema_39_sqlite_master` + `BUILTIN_NON_VISIBILITY_TRIGGERS` + 64-hex visibility-state validation, close connection, unlink `.import.part-wal`/`.import.part-shm`, `fsync` `.import.part`, initialize `.lock`, and atomically rename `<NEW_DB_PATH>.import.part -> <NEW_DB_PATH>`. |

## 4. Streaming Memory Bound (`<= 16 MiB`) & Projection/Vector Import

- **Export:** Cursor-streams each table via `rusqlite::Statement::query` directly into a `64 KiB` `BufWriter` wrapped in a streaming `Sha256` writer. Never collects full tables into `Vec`.
- **Import:**
  1. Streams NDJSON lines directly into canonical, provenance, dependency, closure, and operational tables inside `<NEW_DB_PATH>.import.part` (preserving exact `write_cursor`, `operational_mutations.id`, `physical_erasure_policy`, `dependency_generation`, `max_closure_sequence`, and `non_canonical_terminal_cursors`).
  2. **No `node_bodies: BTreeMap`:** Derived FTS5 / attribute / property projections stream over `canonical_nodes` / `canonical_edges` via prepared SQLite queries (reading one row at a time).
  3. **Token invalidation:** Fresh bootstrap mints a new `_fathomdb_database_id` and `_fathomdb_read_context_key` and 64-char lower-hex `state_nonce` / `global_struct_nonce` (`coalescing = 0`), invalidating all prior `FrozenReadContextV1`, `PageCursor`, `fdbev1.`, and `fdbgev1.` tokens.
  4. **Vector handling:**
     - Default (no `--reuse-vectors`): leaves vector projection cursor behind (`projections_pending = true`) so the next `Engine::open` with an embedder cleanly re-embeds.
     - `--reuse-vectors`: requires `manifest.include_vectors == true` and non-empty `embedder_identity` + `vector_dimension`; streams `vectors.f32.bin` + `vector_rows.ndjson` + `vector_spans.ndjson` in bounded chunks (`<= 64 KiB`), rejects any non-finite `f32` (`NaN`/`Inf`) or length mismatch, computes online mean (`MeanAccumulator`), pins `mean_vec` iff `identity_requires_mean_centering && vector_count >= 256` (`NULL` below `256`, matching Inspector admission), writes 8-column `vector_default` + `vec_quantize_binary` `embedding_bin`, and inserts the 45 validated content-free `_fathomdb_embed_probe` rows so the next `Engine::open` enforces open-time `TC-68` 45-probe equivalence.

## 5. CLI Surface, JSON Schemas & Module Boundaries

```text
fathomdb export --out <DIR_OR_TAR> [--include-vectors] [--include-audit] [--json] <DB_PATH>
fathomdb import --in <DIR_OR_TAR> [--reuse-vectors] [--auto-vacuum incremental|none] [--json] <NEW_DB_PATH>
```

- **Exit codes:** `0` (OK), `66` (`EXPORT_FAILURE` — bad container, SHA-256/manifest mismatch, non-overwrite refusal, `--out` collision), `70` (`UNRECOVERABLE` — pending/queued erasure, wrong schema, corrupt DB/symlink `.lock`), `71` (`LOCK_HELD`).
- **`export --json` schema:** `{ verb: "export", status: "ok", db_path, out_path, container_kind: "dir"|"tar", format: "fathomdb.logical-export/v2", source_schema_version: 40, include_vectors, include_audit, file_count, total_bytes, manifest_sha256 }` (or `{ verb: "export", status: "error", code, message }`).
- **`import --json` schema:** `{ verb: "import", status: "ok", in_path, db_path, container_kind: "dir"|"tar", format: "fathomdb.logical-export/v2", target_schema_version: 40, auto_vacuum: "incremental"|"none", reused_vectors, vector_count, mean_vec_pinned, projections_pending, manifest_sha256 }` (or `{ verb: "import", status: "error", code, message }`).
- **Boundaries & connection owners:** Register `reported logical_export_v2` in `dev/tools/module-boundary-policy.txt` (zero new `configuration-feature`/`configuration-case`), register every `Connection::open_with_flags` site in `scripts/tests/slice65_managed_connection_owners.py`, keep `logical_export_v2` strictly behind `#[cfg(feature = "operator")]` on `fathomdb` facade, and keep `dev/interfaces/rust.md` operator counts exact.
