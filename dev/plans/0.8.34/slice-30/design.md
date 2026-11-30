---
title: FathomDB 0.8.34 Slice 30 Design — Streaming Logical Export & Import (fathomdb.logical-export/v2)
status: DRAFT
target_release: 0.8.34
slice: 30
date: 2026-11-30
---

# Slice 30 Design — Streaming Logical Export & Import (`fathomdb.logical-export/v2`) (`DRAFT`)

## 1. Container Format (`fathomdb.logical-export/v2`)

Directory (or uncompressed tar archive) layout:

- `manifest.json` (`#[serde(deny_unknown_fields)]`):
  - `format`: `"fathomdb.logical-export/v2"`
  - `source_schema_version`: `u32` (supports `>= 40` on `HEAD`)
  - `fathomdb_version`: `String`
  - `embedder_identity`: `EmbedderIdentity`
  - `physical_erasure_policy`: `PhysicalErasurePolicy`
  - `dependency_generation`: `u64`
  - `include_vectors`: `bool`, `include_audit`: `bool`
  - `files`: ordered map of `{ path, sha256, byte_len, row_count }` covering every NDJSON and binary file.
- **Mandatory Authority NDJSON streams** (1 JSON object per line, ordered by primary key / `write_cursor`):
  - `canonical_nodes.ndjson`, `canonical_edges.ndjson`, `node_provenance.ndjson`, `source_dependencies.ndjson`, `operational_collections.ndjson`, `operational_state.ndjson`, `operational_mutations.ndjson` (preserving exact `id`), `non_canonical_terminal_cursors.ndjson`, `vector_kinds.ndjson` (`_fathomdb_vector_kinds`), `projection_registry.ndjson`, `dependency_closures.ndjson` (completed `_fathomdb_dependency_closures` only — mandatory, not audit-gated), and remaining `DurableAuthority` tables.
- **Opt-in Audit NDJSON streams (`--include-audit`):**
  - `actuation_receipts.ndjson`, `actuation_receipt_source_refs.ndjson`.
- **Opt-in Vector streams (`--include-vectors`):**
  - `vectors.f32.bin` (packed little-endian uncentered `f32` vectors; strictly never `embedding_bin` or `mean_vec`).
  - `vector_spans.ndjson` (preserving `vector_rowid` ordinals).
  - `embed_probe.ndjson` (45 content-free `_fathomdb_embed_probe` rows).

## 2. Streaming Memory Bound (`<= 16 MiB` Working Overhead)

- **Export:** Opens source DB under hardened `.lock` (read-only snapshot after fail-closed pending-erasure check). Iterates each table with a `rusqlite::Statement` cursor, serializes each row directly into a `BufWriter` (`64 KiB` buffer) wrapped in a streaming `Sha256` writer, and writes `manifest.json` atomically last (`.part` -> `fsync` -> rename).
- **Import:**
  1. Refuses any existing non-empty `<NEW_DB_PATH>` and acquires hardened `.lock`.
  2. Verifies `manifest.json` and streams every declared file through `64 KiB` SHA-256 verification before committing.
  3. Initializes fresh target DB with `PRAGMA auto_vacuum = INCREMENTAL` (default, or `NONE` if `--auto-vacuum none`) **before** `journal_mode = WAL` and Schema-40 bootstrap (`_fathomdb_database_id` and `_fathomdb_read_context_key` freshly minted -> invalidates all prior `FrozenReadContextV1`/`PageCursor`/`fdbev1.`/`fdbgev1.` tokens).
  4. Streams NDJSON lines in bounded transactions / single `BEGIN IMMEDIATE` directly into canonical & operational tables (preserving `operational_mutations.id` and restoring `dependency_generation` + `max_closure_sequence`).
  5. **No `node_bodies: BTreeMap`:** Derived attribute/property projections query `(body, properties)` by `write_cursor` from the already-inserted `canonical_nodes` via a prepared SQLite statement.
  6. **Vector handling:** Default leaves `projections_pending = true` for clean re-embedding; `--reuse-vectors` verifies exact `EmbedderIdentity` + 45-probe equivalence against `embed_probe.ndjson`, streams `vectors.f32.bin` + `vector_spans.ndjson` in chunks, computes online mean across vectors, pins `mean_vec` iff `identity_requires_mean_centering && vector_count >= 256` (`NULL` below `256`), and writes quantized `embedding_bin`.

## 3. CLI & Error Mapping

- `fathomdb export --out <DIR_OR_TAR> [--include-vectors] [--include-audit] [--json] <DB_PATH>`
- `fathomdb import --in <DIR_OR_TAR> [--reuse-vectors] [--auto-vacuum incremental|none] [--json] <NEW_DB_PATH>`
- Exit codes: `0` (OK), `66` (`EXPORT_FAILURE`), `70` (`UNRECOVERABLE`), `71` (`LOCK_HELD`).
- `export` fails closed on any non-complete erasure request (including `phase = 'queued'`, preventing un-erased selector/intent leakage across portable archives).
