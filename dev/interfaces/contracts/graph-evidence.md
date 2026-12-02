---
title: Graph Traversal, Frozen Reads & Evidence Contract
date: 2026-11-29
target_release: 0.8.34
desc: Cross-language contract for graph.{expand,neighbors,search_expand}, historical as_of graphs, freeze_read_context, partitioned additive stability, and ranked/graph evidence resolution
blast_radius: fathomdb-engine; fathomdb-sdk; fathomdb-py; fathomdb-napi; fathomdb-mcp
status: locked
---

# Graph Traversal, Frozen Reads & Evidence Contract

Cross-language contract for `graph.{expand,neighbors,search_expand}`,
`engine.freeze_read_context`, `engine.search_frozen`,
`engine.search_expand_frozen`, `engine.search_with_evidence`,
`engine.resolve_evidence`, `engine.resolve_evidence_many`,
`engine.resolve_graph_evidence`, and `engine.trace_dependency`. Design & ADR
authority: [`retrieval.md`](../../design/retrieval.md),
[`ADR-0.8.26-exact-graph-artifact-evidence.md`](../../adr/ADR-0.8.26-exact-graph-artifact-evidence.md),
and [`ADR-0.8.32 #103`](../../adr/ADR-0.8.32-frozen-read-additive-stability-and-evidence-eligibility.md).

## 1. Bounded graph traversal (`graph.*`)

- **`graph.neighbors(logical_id, depth, direction?, view?)`:** Bounded neighbor
  traversal (`depth` `1..=3`, default `direction = "both"`) respecting
  `ReadView` and `ScopePolicy`.
- **`graph.search_expand(query, options)`:** Ranked search (`search_limit`
  default `10`, valid `1..=100`) followed by bounded neighbor expansion (per-root
  graph-neighbor hard cap `50`).
- **`graph.expand(GraphExpandRequestV1)`:** Deterministic single-page traversal
  accepting closed query or explicit `l:` seeds, `direction` (`out | in | both`),
  `edge_kinds`, `target_kinds`, `max_depth` (`0..=3`), `result_limit`,
  `max_work_units` (`<= 10,000`), current or frozen context, and optional:
  - **Traversal predicates (0.8.31 Slice 30):** `edge_predicates` and
    `target_predicates` (each `<= 32` scalar inline-property predicates; invalid
    entries fail with `FDB_GRAPH_EXPANSION`).
  - **Opt-in fused seeding:** Query-seeded expansion and search `GraphArm` track
    seed provenance (`fused_top_k | edge_fts | entity_fts`) and `graph_hop_depth`.
  - **Historical bitemporal reconstruction (0.8.31 Slice 40):** Mutually
    exclusive knowledge-time bounds `as_of_write_cursor` (`u64`) or
    `as_of_epoch_ms` (`i64`) reconstructing historical graph edges/nodes.
    Supplying both fails with `FDB_GRAPH_EXPANSION` (`graph_context_invalid`).
    `include_superseded: true` / `include_inactive: true` remain refused on
    `graph.expand`.
  - **Exact graph artifact evidence:** `include_evidence: true` requires a
    frozen context (and refuses `include_out_of_window: true`), emitting opaque
    `fdbgev1.` references (`704` chars) resolved via `resolve_graph_evidence`.

## 2. Frozen read contexts & partitioned additive stability (`ADR-0.8.32 #103`)

- **`engine.freeze_read_context(ReadContextV1) -> FrozenReadContextV1`:** Mints
  an opaque, HMAC-authenticated, database-local token (`<= 1 KiB`; Schema 39/40
  tokens are `492 B` unscoped / `556 B` scoped with trailing `0x53 0x39`
  `SurfaceTags`). Binds database ID, canonicalized `ScopePolicy` SHA-256 digest,
  effective `valid_as_of`, `ReadContextV1.eligibility`, global structural epoch,
  and partitioned visibility watermarks. Not a held SQLite transaction or lease;
  every operation opens a fresh reader transaction and revalidates.
- **Selective `ReadSurface` validation (Schema 39/40):**
  - **Preserved (no drift):** Disjoint-`kind` additive writes/actuations,
    `AppendOnlyLog` (`operational_mutations`) appends, `LatestState` upserts
    (against canonical/search/evidence/graph surfaces), writes/transitions/
    purges/erasures in disjoint caller scopes, and background `projection_worker`
    commits for disjoint `(scope, kind)`.
  - **Fail-closed (`FDB_FROZEN_READ` / `FDB_EVIDENCE`):** Same-`(scope, kind)`
    writes, matching-`kind` edge writes, same-scope edge writes on graph
    surfaces, destructive or dependency/closure mutations in `scope`, global
    structural updates (`mean_vec`, projection registry/generation changes), and
    raw uncoalesced (`coalescing = 0`) SQL.
  - **FTS5 BM25 corpus statistics (`ADR #103` §1.7):** Eligibility, membership,
    order keys, and canonical evidence bytes stay strictly frozen; raw FTS5
    `bm25()` scores reflect live shared FTS5 corpus statistics.
- **`search_frozen` & `search_expand_frozen`:** Validate `FrozenReadContextV1`
  first (`search_expand_frozen` routes through `GraphOrEdge` when
  `expand_depth.is_some()`).

## 3. Ranked & graph evidence resolution

- **`engine.search_with_evidence(EvidenceSearchRequestV1)`:** Requires a
  `FrozenReadContextV1`; returns `SearchResult` plus positional opaque
  `fdbev1.` evidence references (`<= 2 KiB`, content-free, HMAC-authenticated).
  When `include_explanation = false`, lightweight evidence capture skips
  structural explain hydration and `vec_distance_cosine` SQL while producing
  bit-identical evidence tokens.
- **`engine.resolve_evidence` & `engine.resolve_evidence_many` (`1..=50` refs):**
  Resolve opaque references under the authenticated frozen envelope to
  `ResolvedEvidenceV1` (exact provenance, bytes, UTF-8 byte locator, SHA-256,
  lifecycle, projection origin, retrieval contribution, optional direct
  dependency). `resolve_evidence_many` preserves input order and duplicate
  arity; invalid, unauthorized, erased, superseded, or post-decode drifted
  `Edge`/`GraphArm` slots return per-slot `refused` (`evidence_unavailable`) so
  unaffected node-only slots still resolve.
- **Artifact-scoped `property_predicates` (`ADR-0.8.32 #103` §2.1):** Cleared on
  source authorization filters alongside `kind` and `source_type` across
  `search_with_evidence`, `resolve_evidence`, `resolve_evidence_many`,
  `graph.expand(include_evidence=true)`, and `resolve_graph_evidence`, while
  `attributes`, `created_after`, `status`, `ReadView`, dependency closures, and
  `ScopePolicy` remain strictly source-enforced.
- **`GraphArm` provenance (`ADR-0.8.32 #103` §2.2):** `SearchHit.source_id`
  preserves the traversed edge's legacy `source_id`, while
  `ResolvedEvidenceV1.source_id` resolves the returned node artifact's own
  canonical provenance source.
- **`engine.trace_dependency(DependencyTraceRequestV1)`:** Preserves symmetric
  endpoint visibility (`ADR-0.8.25 #49`): both root and counterpart endpoints
  must satisfy full `context.eligibility` including `property_predicates`.
