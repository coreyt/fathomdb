# Postgres + `pgvector` Exit and Multi-Database Combine Recipes

> [!NOTE]
> **Requires FathomDB 0.8.34+ (Schema 40)** and the streaming
> `fathomdb.logical-export/v2` directory format (`fathomdb export` / `fathomdb import`).

This runbook documents two operator workflows built on the streaming
`fathomdb.logical-export/v2` directory format (`fathomdb export` /
`fathomdb import`):

1. **Postgres + `pgvector` exit:** streaming canonical nodes, edges, JSONB
   properties, and uncentered `float32` vectors out of FathomDB into
   PostgreSQL without buffering whole tables into Python memory.
2. **Multi-database combine:** streaming two verified
   `fathomdb.logical-export/v2` directory archives into one unified Schema-40
   store with explicit conflict policies, global cursor and mutation
   re-indexing, `physical_erasure_policy` verification, and completed-closure
   erasure-resurrection blocking.

## 1. Prerequisites and archive layout

A `fathomdb.logical-export/v2` directory export uses flat filenames (no
subdirectories):

- `manifest.json` — format version, `physical_erasure_policy`,
  `dependency_generation`, `max_closure_sequence`, `vector_dimension`,
  `embedder_identity`, and per-file `sha256`, `byte_len`, and `row_count`.
- Core NDJSON tables: `canonical_nodes.ndjson`, `canonical_edges.ndjson`,
  `operational_collections.ndjson`, `operational_mutations.ndjson`,
  `operational_state.ndjson`, `artifact_revisions.ndjson`,
  `source_versions.ndjson`, `source_links.ndjson`,
  `source_dependencies.ndjson`, `projection_registry.ndjson`,
  `vector_kinds.ndjson`, `commit_timestamps.ndjson`,
  `non_canonical_terminal_cursors.ndjson`, `dependency_closures.ndjson`.
- Optional vector shards (when `--include-vectors` is passed):
  `vectors.f32.bin`, `vector_rows.ndjson`, `vector_spans.ndjson`,
  `embed_probe.ndjson`.

Always verify every file listed in `manifest.json` against its recorded
`sha256` and `byte_len` **before** loading or combining data.

## 2. Postgres + `pgvector` exit recipe

### 2.1 Export a quiesced FathomDB store with vectors

Close the application `Engine` so no process holds `<db>.lock`, then export
with `--include-vectors`:

```bash
fathomdb export --include-vectors --out ./export-v2 ./store.sqlite
```

### 2.2 Target PostgreSQL + `pgvector` DDL

```sql
CREATE EXTENSION IF NOT EXISTS vector;

CREATE TABLE IF NOT EXISTS fathom_nodes (
    write_cursor BIGINT PRIMARY KEY,
    scope        TEXT NOT NULL,
    logical_id   TEXT,
    source_id    TEXT,
    kind         TEXT NOT NULL,
    state        TEXT NOT NULL,
    body         TEXT NOT NULL,
    properties   JSONB,
    superseded_at BIGINT
);

CREATE TABLE IF NOT EXISTS fathom_edges (
    write_cursor  BIGINT PRIMARY KEY,
    scope         TEXT NOT NULL,
    logical_id    TEXT,
    source_id     TEXT,
    kind          TEXT NOT NULL,
    from_id       TEXT NOT NULL,
    to_id         TEXT NOT NULL,
    body          TEXT,
    properties    JSONB,
    superseded_at BIGINT
);

CREATE TABLE IF NOT EXISTS fathom_vectors (
    vector_rowid BIGINT PRIMARY KEY,
    write_cursor BIGINT NOT NULL,
    kind         TEXT NOT NULL,
    embedding    vector(384) NOT NULL
);
-- Note: `write_cursor` references `fathom_nodes.write_cursor` for node vectors
-- and `fathom_edges.write_cursor` for edge vectors (`edge_fact`), so do not
-- attach a single-table FK to `fathom_nodes` alone.
```

### 2.3 Streaming loader pattern (line-by-line NDJSON + chunked `vectors.f32.bin`)

Never call `json.load()` on an entire NDJSON table. Stream one line at a time
and read `vectors.f32.bin` in fixed `vector_dimension * 4`-byte little-endian
`float32` frames:

```python
import hashlib
import json
from pathlib import Path
import struct


def verify_manifest(export_dir: Path) -> dict:
    manifest = json.loads((export_dir / "manifest.json").read_text(encoding="utf-8"))
    if manifest.get("format") != "fathomdb.logical-export/v2":
        raise ValueError(f"unsupported archive format: {manifest.get('format')}")
    for entry in manifest["files"]:
        shard = export_dir / entry["path"]
        h = hashlib.sha256()
        total = 0
        with shard.open("rb") as fh:
            for chunk in iter(lambda: fh.read(65536), b""):
                h.update(chunk)
                total += len(chunk)
        if total != entry["byte_len"] or h.hexdigest() != entry["sha256"]:
            raise ValueError(f"checksum/length mismatch for {entry['path']}")
    return manifest


def normalize_properties(raw) -> str | None:
    """Normalize a v2 NDJSON properties field into canonical JSON text for JSONB
    without double-encoding already-serialized JSON object strings."""
    if raw is None:
        return None
    if isinstance(raw, str):
        return json.dumps(json.loads(raw))
    return json.dumps(raw)


def stream_nodes(export_dir: Path):
    with (export_dir / "canonical_nodes.ndjson").open("r", encoding="utf-8") as fh:
        for line in fh:
            if line.strip():
                row = json.loads(line)
                row["properties"] = normalize_properties(row.get("properties"))
                yield row


def stream_vectors(export_dir: Path, dim: int):
    frame_bytes = dim * 4
    fmt = f"<{dim}f"
    with (
        (export_dir / "vector_rows.ndjson").open("r", encoding="utf-8") as rows_fh,
        (export_dir / "vectors.f32.bin").open("rb") as bin_fh,
    ):
        for line in rows_fh:
            if not line.strip():
                continue
            meta = json.loads(line)
            raw = bin_fh.read(frame_bytes)
            if len(raw) != frame_bytes:
                raise ValueError("truncated vectors.f32.bin frame")
            vec = struct.unpack(fmt, raw)
            yield meta["rowid"], meta["write_cursor"], meta["kind"], vec
```

Pass each yielded tuple to a parameterized `psycopg` / `COPY` batch into
`fathom_nodes`, `fathom_edges`, and `fathom_vectors` (formatting `vec` as
`"[" + ",".join(f"{x:.9g}" for x in vec) + "]"` for lossless IEEE-754
`float32` round-tripping into `pgvector`).

## 3. Multi-database combine recipe

To merge two quiesced FathomDB stores (`store-a.sqlite` and `store-b.sqlite`)
into one unified store, export both **without** vectors or opt-in audit
(`include_vectors: false` avoids 45-row `embed_probe.ndjson` collisions and
binary vector alignment conflicts, and `include_audit: false` avoids
cross-database actuation-receipt sequence conflicts; `fathomdb import` rebuilds
derived projections cleanly):

```bash
fathomdb export --out ./export-a ./store-a.sqlite
fathomdb export --out ./export-b ./store-b.sqlite
```

### 3.1 Mandatory safety invariants

A compliant combiner MUST enforce all six invariants before writing the merged
archive:

1. **Manifest SHA-256 verification:** Verify every file in both `export-a` and
   `export-b` against `manifest.json` (`byte_len` and `sha256`). Refuse on any
   mismatch.
2. **Matching `physical_erasure_policy`:** Refuse if `export-a` and `export-b`
   disagree on `physical_erasure_policy` (`autonomous` vs.
   `explicit_maintenance`).
3. **Erasure-resurrection blocking:** Scan `dependency_closures.ndjson` in both
   archives for completed erasure closures, keyed by `(scope, value)` so an
   erasure in one tenant scope does not falsely block an unrelated tenant
   (`cause == "source_erased"` with `root_kind == "source_bucket"` ->
   `(scope, source_id)`; `cause == "purged"` with
   `root_kind == "source_revision"` -> `(scope, source_revision_id)`), plus any
   operator-supplied denylist for zero-dependent erasures (which do not emit
   closure rows). Fail closed if the sibling archive contains any row carrying
   a blocked `(scope, source_id)` or `(scope, source_revision_id)`.
4. **Explicit conflict policy (active rows `superseded_at IS NULL`, skipping anonymous `logical_id IS NULL`):**
   - **Disjoint scopes (recommended):** Each source database uses a distinct
     `scope`, so `(scope, logical_id)` and `(scope, source_id)` never collide.
   - **`fail`:** Refuse immediately if archive B contains any active
     `(scope, logical_id)` or `(scope, source_id)` already present in archive A.
   - **`rename`:** Deterministically prefix colliding `logical_id` and
     `source_id` values in archive B (refusing if `<prefix><id>` would cause a
     secondary collision in A or B) and rewrite matching
     `canonical_edges.from_id` / `canonical_edges.to_id` and provenance/closure
     references within archive B so graph and provenance links stay consistent.
5. **Cross-table monotonic remappings:**
   - **Global `write_cursor` offset:** Shift every `write_cursor`,
     `superseded_at`, `admitted_write_boundary`, and
     `structural_proof_write_boundary` in archive B by `max_cursor_A` across
     `canonical_nodes`, `canonical_edges`, `operational_mutations`,
     `operational_state`, `artifact_revisions`, `commit_timestamps`,
     `non_canonical_terminal_cursors`, and `dependency_closures`.
   - **Global `operational_mutations.id` re-indexing:** Assign strictly
     increasing global primary keys `1..=N` across all merged rows in
     `operational_mutations.ndjson`.
   - **Closure sequence & dependency generation:** Shift archive B's
     `closure_sequence` by `manifest_A.max_closure_sequence`, update
     `max_closure_sequence` in the merged manifest, and set
     `dependency_generation = max(gen_A, gen_B)`.
   - **Catalog deduplication:** Deduplicate `operational_collections.ndjson`,
     `projection_registry.ndjson`, and `vector_kinds.ndjson` by primary key,
     ignoring DB-local `created_at` timestamps while failing closed if two
     archives define conflicting structural schemas for the same key.
   - **Provenance & operational state keys:** Enforce fail-closed collision
     checks on `operational_state` `(scope, collection_name, record_key)`,
     `source_versions` `(scope, source_revision_id)`, `source_links`
     `(scope, artifact_revision_id)`, and `source_dependencies`
     `(scope, dependency_id)` (remapping `revision_id` and `source_id`
     references consistently when `conflict_policy="rename"` is selected).
6. **Post-import verification:** Import the combined directory with
   `fathomdb import` and verify the resulting database before serving traffic:

```bash
fathomdb import --in ./combined-export-v2 ./combined.sqlite
fathomdb doctor check-integrity --full --json ./combined.sqlite
fathomdb doctor data-plane-integrity --unbounded --json ./combined.sqlite
```

For executable, CI-tested Python implementations of both recipes (including
negative tests for manifest tampering, policy mismatch, duplicate-ID refusal,
and completed-closure erasure-resurrection blocking), see
`src/python/tests/test_slice50_postgres_exit_and_combine.py` in the FathomDB
repository.
