---
title: Search, Filtering, Read Namespace & Context Contract
date: 2026-11-29
target_release: 0.8.32
desc: Cross-language contract for search, search_text_only, Filter/Predicate, read.*, ReadView, limits, snippets, stop words, pack_context, stored-head coverage, and hints
blast_radius: fathomdb-query; fathomdb-engine; fathomdb-sdk; fathomdb-py; fathomdb-napi; fathomdb-mcp
status: locked
---

# Search, Filtering, Read Namespace & Context Contract

Cross-language contract for `engine.search`, `engine.search_text_only`,
`engine.embed`, `read.{get,get_many,list,collection,mutations,canonical_page,operational_state,operational_state_page,operational_collections,operational_collection,crossed_boundary_since}`,
and stateless helpers (`rerank`, `pack_context`, `encode_round_body`,
`decode_round_body`, `context_item_from_hit`, `snippet_for`, `search_hints`).
Design authority: [`retrieval.md`](../../design/retrieval.md) and
[`vector.md`](../../design/vector.md).

## 1. Ranked search & result limits

- **Result cardinality:** Every ranked search (`search`, `search_text_only`,
  `search_projected_text`, and `graph.search_expand.search_limit`) defaults to
  **`10`** and accepts **`1..=100`**. `0`, negative values, and `> 100` fail with
  `InvalidArgument` (never silently clamped).
- **Eligibility-before-truncation:** Lifecycle, `ReadView` valid-time,
  `ScopePolicy`, `SearchFilter` (`kind`, `source_type`, `status`,
  `created_after`, `attributes`, `property_predicates`), and dependency-closure
  eligibility apply **before** candidate caps, deduplication, ranking, and
  truncation.
- **Hybrid `search`:** Fuses lexical (`Text` / `TextEdge`), dense (`Vector` via
  2-phase binary shortlist + exact f32 rerank), and optional `GraphArm` via
  weighted RRF (deterministic vector-first tiebreak + cursor order; no public
  `fusion_mode` knob). Optional bounded cross-encoder reranking (`rerank_depth`,
  `alpha`, `pool_n`), recency, and importance/confidence reweights are
  default-off.
- **Direct `search_text_only`:** Runs pure FTS5 over node and edge bodies (zero
  embedder/vector/CE/graph work). Collects up to 100 post-filter node-body
  candidates plus edge-body candidates; preserves **ordered-prefix stability**
  as `limit` increases for identical selection, query, filter, and explicit
  `valid_as_of`. Row decode failures propagate `StorageError` (never partial
  results).
- **Query compilation & stop words:** Caller text compiles through
  `fathomdb-query` safe grammar (never raw SQL/FTS5). Open-time
  `query_stop_words` match exact tokens before stemming.

## 2. `SearchFilter`, unified `Filter` & `ReadView`

- **`SearchFilter`:** Closed fields `kind`, `source_type`, `status`,
  `created_after` (inclusive epoch seconds against stored projection creation
  time), `attributes: [(ProjectionName, CanonicalText)]` (AND of existential
  equality predicates on `Filterable` node projections; non-empty `attributes`
  excludes edge hits), and `property_predicates` (flat typed inline-property
  comparisons `eq | ne | lt | lte | gt | gte`).
- **Unified `Filter` / `Predicate`:** Lowered via `Filter::to_search_filter()`
  when passed to search; converting a `SearchFilter` carrying `attributes` to
  `Filter` or lowering an unsupported `Json` term fails with `InvalidFilter`.
- **`ReadView`:** Carries `valid_as_of` (optional epoch seconds; default now),
  `include_superseded` (default `false`), `include_inactive` (default `false`),
  and `include_out_of_window` (default `false`). Independent flags widen only
  their own predicate and never bypass mandatory edge expiry or source-closure
  barriers. Default `ReadView` is strict active/valid/current.

## 3. `SearchResult`, explanations, degradations & hints

- **`SearchHit`:** Carries `id` (public `IdSpace`: `l:<logical_id>`, `h:<hash>`,
  `p:<n>` — distinct from internal `write_cursor`), `kind`, `body`, `score`,
  `branch` (`SoftFallbackBranch`: `Vector | Text | TextEdge | GraphArm`),
  optional `source_id`, `ce_score`, and `properties`. (Match-centred `SnippetV1`
  output is computed via `snippet_for` / MCP `search` rather than stored as
  fields on SDK `SearchHit`.)
- **Soft fallback & degradations:** `soft_fallback` reports non-essential
  `Vector` or `Text` branch omission. `degradations: Vec<ArmDegradation>`
  reports closed `DegradationReason` values (`embedder_absent`,
  `embedder_timeout`, `embedder_overloaded`).
- **Opt-in `Explanation`:** Finalized once with non-empty `correlation_id`,
  `QueryTrace`, and `PerHitExplain` (including additive `vector_cosine: Option<f64>`
  clamped to `[-1.0, 1.0]` when `vector_rank.is_some()`, `None` otherwise; never
  evaluated when `explain = false`; preserves L2 ordering).
- **Match-centred snippets (`EP-17`):** Opt-in snippet selection (`max_bytes`,
  single window, head prefix, `snippet_anchor` in `whole | match | start`,
  `snippet_cut`, UTF-8 byte `highlights`, optional `scored_bytes`).
- **Search hints (`SearchHints` / `ADR-0.8.29`):** Closed-enum advisory hints
  (`action: search | none`, `reason: degraded | no_results | more_results`,
  optional `mode`, `limit`, `arm`, `cause`), never carrying record content.

## 4. `read.*` namespace & stored-head coverage

- **Point & list reads:** `read.get`, `read.get_many` (zero-schema-change
  `UNION ALL` when `include_superseded = true`), `read.list`,
  `read.crossed_boundary_since`. All enforce `ReadView` and `ScopePolicy`.
- **Operational reads:** `read.collection`, `read.mutations`,
  `read.operational_state`, `read.operational_collections`,
  `read.operational_collection` (introspecting registered collections).
- **Frozen pagination:** `read.canonical_page` and `read.operational_state_page`
  take `PageRequestV1 { schemaVersion: 1, limit, cursor? }` and return
  `PageV1<T>` with opaque HMAC-authenticated cursors (`<= 2 KiB`, `FDB_PAGE`).
- **Stored mapped-head coverage (`0.8.29`):** Reports exact stored UTF-8 head
  coverage across mapped vector rows (`records`, `known_records`,
  `unknown_records`, `truncated_known_records`, `known_body_bytes`,
  `unrepresented_known_bytes`, `unattributed_heads`, exact unreduced rational
  shares) using commit-only conservative cache reuse; `NULL` endpoints remain
  unknown.

## 5. Stateless package helpers

- **`rerank(query, passages, options)`:** Standalone cross-encoder reranking
  over caller passages (no SQLite access; same bounded device/policy rules).
- **`pack_context`, `context_item_from_hit`, `encode_round_body`, `decode_round_body`:**
  Stateless SDK context-pack renderer and round-body codec (`full_ids` overrides
  automatic tiers; scalar item budgets exclude rendering overhead; zero model
  calls or stored-body mutation).
- **`engine.embed(text)`:** Direct 384-dim L2-normalized embedding via the
  handle's configured runtime embedder (`Overloaded` on full queue,
  `EmbedderNotConfigured` when no embedder is enabled).
