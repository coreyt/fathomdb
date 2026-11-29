---
title: Projections, Readiness & Projected Text Contract
date: 2026-11-29
target_release: 0.8.32
desc: Cross-language contract for ProjectionSpec, nested-source projections, configure_projections, DenseReadiness, generation/mutation status, and search_projected_text
blast_radius: fathomdb-engine; fathomdb-sdk; fathomdb-py; fathomdb-napi; fathomdb-mcp
status: locked
---

# Projections, Readiness & Projected Text Contract

Cross-language contract for `engine.configure_projections`, `read.projections`,
`read.projection_status`, `read.embedding_readiness`,
`read.projection_generation_status`, `read.mutation_projection_status`, and
`engine.search_projected_text`. Design authority:
[`projections.md`](../../design/projections.md),
[`recovery-0.8.25.md`](../../design/recovery-0.8.25.md), and
[`ADR-0.6.0-projection-model.md`](../../adr/ADR-0.6.0-projection-model.md).

## 1. `ProjectionSpec` & nested-source declarations

- A `ProjectionSpec` declares a named derived projection keyed by
  `(entity_class, name)` (`entity_class` in `{'node', 'edge'}`, allowing node
  and edge projections to share a name without colliding on Schema `39`).
- **Roles (`ProjectionRole`):** `Filterable`, `Searchable` (property FTS),
  and/or `Vector` enrollment (`vector_kinds` / explicit vector enrollment).
- **Source path (`source`):**
  - Omitted `source` reads the top-level JSON body member matching `name`.
  - A path sequence (`Option<Vec<String>>` / `tuple[str, ...]` / `string[]`)
    specifies an ordered list of **literal** JSON object-member names (not
    JSONPath; dots/brackets/wildcards have no special meaning). Every segment is
    non-empty and forbids `"`, `\`, and ASCII control characters.
- **Scalar extraction & type-collapsed equality:** Each declared source extracts
  at most one terminal JSON scalar in canonical text (verbatim string, SQLite
  `CAST AS TEXT` decimal, or `"true"`/`"false"`). Missing path or `null` emits
  no row and matches no equality predicate. Terminal objects or arrays fail with
  `WriteValidation` and roll back the write or `configure_projections`
  transaction. String `"1"` and number `1` compare equal by design (HITL
  2026-08-04).
- **Vector identity:** Vector configurations never carry embedder identity
  strings (`ADR-0.6.0-vector-identity-embedder-owned.md`).

## 2. `engine.configure_projections(specs, drop)`

- Idempotently reconciles the projection registry and returns `ProjectionDelta`
  (`built`, `dropped`, `deferred`, `unchanged`, `vector_unsupported_kinds`).
- **Destructive-change guard:** Changing an existing projection's `source`,
  incompatible roles, or structure requires listing it explicitly in `drop`
  (`ProjectionTarget`); omission never silently drops an existing projection.
- **Transactional backfill:** Newly accepted declarations backfill from existing
  canonical rows inside the configuration transaction using the same evaluator
  as governed writes (never `INSERT...SELECT` across legacy tables).
- Structural changes advance `_fathomdb_read_visibility_state.(global_struct_gen, global_struct_nonce)`
  and transition the immutable projection generation (`pgen1:<32-lower-hex>`).

## 3. Readiness, generation & mutation status reads

All status reads are pure reads: they report corruption or unavailability and
never mutate or repair database state.

- **`read.projections`:** Lists registered declarations ordered by
  `(name, entity_class)` with roles, FTS/vector flags, and `DenseReadiness`
  (`Unavailable`, `Embedding`, `Ready`). For a no-usable-runtime session,
  `read.projections` reports `Unavailable`.
- **`read.projection_status`:** Per-`(entity_class, name)` dense readiness,
  `runtime_embedder_available`, `runtime_unavailability_reason`, and
  `vector_unsupported_kinds`.
- **`read.embedding_readiness`:** Aggregate session embedding state
  (`usable_embedder`, `pending_count`, `affected_kinds`). When a store requires
  a configured runtime embedder, blocked payloads carry ordered remediations
  `["configure_default_embedder", "submit_non_embedding_input"]`.
- **`read.projection_generation_status`:** Returns
  `ProjectionGenerationStatusV1` (`schemaVersion: 1`, `generation_id`,
  `declaration_sha256` / `declarationSha256`, `readiness`
  (`ProjectionReadinessV1`: `ready | processing | blocked | degraded`),
  `runtime_state` (`ProjectionRuntimeStateV1`: `absent | usable`), `origin` in
  `fresh | legacy_unverified | configuration | rebuild`). Reuses the
  scope-partitioned `CachedProjectionGenerationStatus` cache invalidated by
  `PRAGMA data_version` (+ `total_changes` on writer).
- **`read.mutation_projection_status`:** Takes
  `MutationProjectionStatusRequestV1 { schemaVersion: 1, operationId, writeCursor, expectedGenerationId }`
  (closed request; unknown keys fail closed with `FDB_PROJECTION_GENERATION`)
  and returns `MutationProjectionStatusV1` (`readiness`:
  `ready | processing | blocked | degraded`, `runtime_state`: `absent | usable`,
  `pending_count`, `failed_count`) bound to the generation current at commit
  time.
- **Explicit vector enrollment:** Custom node kinds opt into dense indexing via
  `_fathomdb_vector_kinds`; unenrolled kinds stay lexical-only without
  consuming embedder work.

## 4. `engine.search_projected_text(query, name, options)`

- Lexical FTS5 search over exactly one `name` declared `Searchable` with
  property full-text enabled; unknown or non-searchable names fail with
  `InvalidFilter` / `WriteValidation` (never falling back to body scan).
- Applies standard `SearchFilter` (`kind`, `source_type`, `status`,
  `created_after`, `attributes`, `property_predicates`), `ReadView`, and
  `ScopePolicy` **before** result truncation (`limit` default `10`, valid
  `1..=100`, never silently clamped).
- Orders hits by FTS5 `bm25` ascending (exposed score = `-bm25`, higher is
  better), then `write_cursor` ascending.
- Returns a standard `SearchResult` with `branch = Text`, `soft_fallback = None`,
  and `projection_cursor` as snapshot marker (no page continuation).
