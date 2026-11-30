---
title: FathomDB 0.8.30 Audit — Domains 4, 5, and 6 (Query, Scale, Day-2 Ops)
status: SNAPSHOT
date: 2026-11-28
target_version: 0.8.30
target_commit: 2d0132a1b
role: Retrieval, Scale & Day-2 Ops Auditor (read-only subagent)
---

# FathomDB Audit — Domains 4, 5, and 6 (Code-, Benchmark-, and Test-Verified)

---

## Domain 4: Query, Hybrid Retrieval & Graph Capabilities

### 4.1 Hybrid Search Implementation, Snapshot Consistency & Projection Readiness

- **Exact Retrieval Pipeline** (`src/rust/crates/fathomdb-engine/src/search.rs:2025-3474`, `search_api.rs:518-769`):
  1. **Query compilation**: `fathomdb_query::compile_text_query_with` (`fathomdb-query/src/lib.rs:92-105`) strips 63 built-in stopwords (`STOPWORDS`, `:37-43`, SHA-256 `ac9a8537...`, customizable via `QueryStopWords`), splits on non-alphanumeric (injection-safe literals), and emits a content-OR FTS5 `MATCH` expression (`"t1" OR "t2"`).
  2. **Query embedding**: Dispatched via `EmbedDispatcher` (`embed_dispatch/core.rs`, `pool_size` in `1..=64`, `queue_capacity = pool_size * 4`, default timeout `30_000 ms` at `embed_dispatch.rs:14`). For non-frozen searches, embedding + optional corpus-mean subtraction (`read_pinned_mean_vec` on `self.connection`) happen **before** the reader transaction starts (`search_api.rs:596-632`); for frozen searches, both execute **inside** the reader transaction (`search.rs:2131-2147`). If the embedder is absent/times out/is overloaded, vector arm degrades and records `ArmDegradation { arm: Vector, reason: EmbedderAbsent | EmbedderTimeout | EmbedderOverloaded }` (`search_types.rs:47-88`).
  3. **Vector arm (`vec0` two-phase KNN)** (`filter.rs:564-598`, `search.rs:2215-2430`):
     - Phase 1: Binary Hamming KNN over `vector_default.embedding_bin MATCH vec_quantize_binary(vec_f32(?1))` (mean-centered query vector when `bge-small-en-v1.5` has a pinned mean) with `LIMIT 192` (`TOP_K_BIT_CANDIDATES`, `search_types.rs:415`).
     - Phase 2: Exact `vec_distance_l2(v.embedding, vec_f32(?2))` rerank against the retained `f32` column (un-centered query), hydrated against `canonical_nodes` (and fallback `canonical_edges` for `edge_fact` rows) until `final_limit.max(VECTOR_FUSION_POOL)` (`VECTOR_FUSION_POOL = 10`, `search_types.rs:424`; `MAX_SEARCH_RESULT_LIMIT = 100`, `:448`).
  4. **Lexical FTS5 arms**:
     - Node FTS (`search_index`, `search.rs:2477-2961`): `LEFT JOIN canonical_nodes`, ranked by `bm25(search_index)` ASC, tie-broken by `write_cursor` ASC (`compare_text_rank`, `:1030-1032`). On direct text-only (`search_text_only`) without filter/edges, uses bounded FTS5 rank-stream (`AND rank MATCH 'bm25()' ORDER BY rank`) with boundary-tie completion (`collect_complete_fusion_rank_boundary`, `:1000-1028`). On hybrid search (unfiltered, no edges/rerank/graph), uses deferred thin-row hydration (`defer_full_hydration`, `:2706-2800`) to avoid hydrating losing bodies, **but still scans/sorts all FTS matches in Rust**.
     - Edge FTS (`search_index_edges`, `search.rs:2978-3064`): `JOIN canonical_edges` with temporal validity & eligibility, tagged `SoftFallbackBranch::TextEdge`, appended to `text_results`.
     - Standalone fielded BM25F (`bm25f_search_inner`, `search.rs:1249-1373`): recalls via `search_index_v2` and scores in-engine (tunable `weights`/`b`/`k1`), **engine-internal only** (`search_types.rs:376-377`, no Py/TS SDK surface) and does a full active-corpus pass per query (`:1267-1297`).
     - Projected property FTS (`read_projected_text_in_tx`, `search.rs:243-407`): queries `property_search_index` with rank-stream + optional cohort prefilter (`COHORT_PREFILTER_MAX_ROWS = 256`, `:588`).
  5. **Optional graph arm (`use_graph_arm = true`)** (`search.rs:1513-1989`, `3172-3235`): Seeds from top-10 (`SEED_FTS_N = 10`) `search_index_edges` endpoints + top-10 `search_index` entity nodes (`logical_id IS NOT NULL`), then runs BFS up to `max_depth = 3`, `cap = 50`, per-node edge fanout `LIMIT 64` (`:1863`), scoring `1/(1+hop)` (× `0.3` for `kind == "unknown"`).
  6. **RRF Fusion & Reweights** (`fusion.rs:11-48, 177-370`):
     - `RRF_K = 30.0`, `RRF_WEIGHT_VECTOR = 1.0`, `RRF_WEIGHT_TEXT = 3.0` (3:1 text-dominant), `RRF_WEIGHT_GRAPH = 1.0`. Deduplicates by snapshot-local `RecordKey::{CanonicalNode(cursor), CanonicalEdge(cursor), OwnerlessNodeFts(rowid)}` (`fusion.rs:77-81`), tie-breaks by `(score DESC, in_vector DESC, insertion_order ASC)` (`:226-232`).
     - Note: When `use_graph_arm = true`, two-arm RRF runs first, then `fuse_three_arms(two_arm_fused, vec![], graph_candidates)` runs a *second* RRF pass treating `two_arm_fused` as the vector arm (`search.rs:3182-3206`).
     - Optional off-by-default additive recency nudge (`RECENCY_WEIGHT = 0.002`, `fusion.rs:47, 251-274`) and multiplicative node `importance` × edge `confidence` reweight (`:292-370`).
  7. **Cross-encoder reranking** (`rerank.rs:53-85, 228-371`): Feature-gated (`default-reranker`, `cross-encoder/ms-marco-TinyBERT-L2-v2`). When `rerank_depth > 0`, batches top `pool_n` hits (chunks of `MAX_CE_BATCH = 32`), computes `blended = alpha * sigmoid(ce_logit) + (1 - alpha) * rrf_minmax_norm` (default `alpha = 0.3`), stably re-sorts top `pool_n`, appends remainder. Model-absent silently soft-falls-back to RRF order; forced CUDA policy / CUDA pool errors propagate as typed errors (`try_rerank_ranked`).
- **Single-Snapshot Consistency**:
  - `read_search_in_tx` (`search.rs:2076`) opens ONE `BEGIN DEFERRED` transaction (`begin_attributed_reader_tx`, `reader_transaction.rs:8-22`) on a `query_only=ON` WAL reader worker. Vector KNN, node/edge FTS, graph arm, `projection_cursor`, filter attribute validation, `projection_generation::status_in_snapshot`, snippets, and `search_expand_frozen` all execute inside that single snapshot, with wall clock frozen once (`view.freeze()`, `search.rs:2066`).
  - **Observed Gap**: Non-frozen `Engine::search_expand` / `search_expand_with_limit` (`search_api.rs:1486-1541`) executes across **two separate reader transactions/snapshots** (Step 1 `search_inner`, Step 2 `ReaderRequest::search_expand`) and passes `filter = None` to Step 2 (`:1521`), so expanded neighbors are unfiltered and can race writes (stale search hits are dropped in `search_expand_on_snapshot`, `traversal.rs:494-502`). `search_expand_frozen` (`search_api.rs:379-407`) fixes both (single snapshot + filter applied).
- **Projection Staleness / Readiness Surfacing**:
  - `SearchResult` (`search_types.rs:192-214`) always returns `projection_cursor: u64` (read inside the same snapshot, `search.rs:2155`), `soft_fallback: Option<SoftFallback>`, and `degradations: Vec<ArmDegradation>`.
  - `SearchResult` does **not** carry `projection_readiness` on the default (`explain=false`) path. When `explain=true`, `PerHitExplain.structural` (`search_types.rs:266-285`, `search.rs:3303-3398`) surfaces `StructuralDegradationCodeV1::{SoftFallbackText, SoftFallbackTextEdge, ProjectionLegacyUnverified, ProjectionBlocked, ProjectionDeferred, GraphBoundReached}` (note: `ProjectionReadinessV1::Processing` and `Degraded` are **not** mapped into `StructuralDegradationCodeV1` at `search.rs:3366-3371`, unlike `GraphExpandResultV1` which maps all of `Processing | Blocked | Deferred | Degraded` at `graph_expand/types.rs:265-279`).
  - Separate point/status APIs exist: `Engine::read_projection_generation_status`, `read_mutation_projection_status`, `read_projection_status` (SDK: `read::projection_status`), and `read_embedding_readiness` (`projection_generation.rs:1581-1955`, `fathomdb-sdk/src/read.rs:132-133`).

### 4.2 Filtered Retrieval & Recall Integrity

- **Vector arm (`vec0`) pre-filtering** (`vector_storage.rs:77-97`, `filter.rs:492-598`):
  - `vector_default` DDL has `source_type TEXT partition key`, 6 plain metadata columns (`kind TEXT`, `created_at INTEGER`, `status TEXT`, `lifecycle INTEGER`, `valid_from INTEGER`, `valid_until INTEGER`), plus dynamically reshaped plain `TEXT` columns `attr_<hex>` for declared `filterable` projections (sharing sqlite-vec's 16-column metadata budget → max 10 custom filterable attributes; `vector_storage.rs:74-76, 113-119, 318-407`).
  - `build_vector_phase1_sql` (`filter.rs:564-598`) pushes ALL `SearchFilter` fields (`source_type`, `kind`, `created_at >= ?`, `status`, `attr_<hex> = ?`) AND `lifecycle` AND `valid_from <= ? AND valid_until >= ?` directly into `WHERE embedding_bin MATCH ... ORDER BY distance LIMIT 192` **before** the `LIMIT 192` cap. Because `sqlite-vec` evaluates plain metadata predicates during chunk scan prior to top-K insertion, **1% selectivity over supported predicates does NOT cause post-filter recall collapse**.
  - Verified by tests: `pr_g10_filtered_knn.rs::unfiltered_phase1_sql_applies_native_eligibility_before_cap`, `filter_prunes_vector_candidates_by_kind`; `slice15b_search_validity_recall.rs::expired_vector_state_keeps_native_arm_and_valid_hits`; `slice15e_prekn_filterable.rs::filterable_predicate_compiles_into_prekn_match_clause`, `hybrid_fts_arm_applies_attribute_filter`, `empty_string_attribute_value_vs_absent_both_arms_fused`, `undeclared_after_concurrent_drop_is_typed_invalidfilter_not_storage_race`.
- **FTS5 & Graph arm filtering**:
  - Node FTS (`filter.rs:601-685, 747-763`) compiles `source_type`, `kind`, `created_after`, `status`, `attributes` (via `canonical_attributes` EAV or `json_extract` for historical views), lifecycle, temporal validity, and dependency-closure eligibility into SQL `WHERE` **before** `ORDER BY` / `LIMIT`. Projected text adds cohort prefiltering (`p.write_cursor IN (...)`) when smallest attribute cohort <= 256 (`search.rs:588-703`; tested in `slice40_cohort_prefilter.rs::cohort_prefilter_results_equal_rank_stream_and_full_sort` & `prop_cohort_prefilter_matches_the_full_sort`).
  - Edge FTS (`filter.rs:688-735, 770-780`) applies `source_type='edge_fact'`, relation `kind`, `created_after`/`status`, and attribute checks before ranking. Attribute filters are node-scoped and intentionally exclude all edge hits (`filter.rs:959-976`, tested by `slice15e_prekn_filterable.rs::attribute_filter_excludes_edge_hits_on_both_arms`).
  - Graph arm (`search.rs:1592-1895`) applies `append_node_eligibility_sql_view` + temporal validity + dependency eligibility in SQL at seeding, neighbor-edge expansion, and node hydration.
- **Observed Filter Gaps / Limitations**:
  1. **No arbitrary JSON-path/range/OR/IN filters on hybrid/vector search**: `FilterTerm::Json(Predicate)` is typed-rejected on `search_filtered` (`filter.rs:334-341`, ADR-0.8.11 D3). Custom `SearchFilter.attributes` support **equality-only** (`attr_<hex> = ?`) on declared `filterable` projections, bounded by vec0's 16 metadata-column cap (10 custom slots).
  2. **`SearchFilter.status` has no non-empty population source**: `vector_default.status` is written as `''` sentinel (`mean.rs:204`, `docs/compatibility/index.md:212-215`, test `pr_g10_filtered_knn.rs::status_filter_prunes_all_because_population_is_null_only`).
  3. **`created_after` / `status` on FTS require a `vector_default` row**: `append_node_eligibility_sql` (`filter.rs:627-640`) checks `EXISTS(SELECT 1 FROM vector_default vm ...)`, so un-embedded/text-only nodes fail these predicates.
  4. **Dependency-closure vector fallback**: When active source-dependency closures exist (or historical dense coverage is incomplete), `vector_eligibility_degraded` (`search.rs:2189-2214`) **disables the entire vector arm** (`soft_fallback = Vector`) rather than filtering post-KNN.

### 4.3 Graph Data Model, Traversal & Missing Graph DB Capabilities

- **Data model**: Binary directed property-graph substrate (`canonical_nodes` + `canonical_edges` with `from_id`, `to_id`, `kind`, `logical_id`, `body`, `source_id`, `t_valid`, `t_invalid`, `superseded_at`, `confidence`, `temporal_fallback`). Indexed by `canonical_edges_from_id_idx` / `canonical_edges_to_id_idx` (`ADR-0.8.0-graph-traversal-scope.md:124-141`).
- **Primitives implemented**:
  1. `graph_neighbors` (`graph_expand/traversal.rs:105-167, 296-339`): `WITH RECURSIVE` BFS supporting `TraversalDirection::{Outgoing, Incoming, Both}`, cycle guard via `instr(t.visited, char(30) || next || char(30)) = 0` (`:158`), SDK depth ceiling `<= 3`, CTE path cap `cap*cap = 2500`, distinct-node hard cap `GRAPH_NEIGHBORS_HARD_CAP = 50` (`:76, 114, 159, 165`), active + edge temporal validity filtering.
  2. `graph_expand` (`graph_expand/types.rs:96-184`, `graph_expand/execution.rs:346-436, 709-1112`): Bounded constrained BFS from explicit logical IDs (1..=25) or FTS query seeds (1..=25), supporting `direction`, `edge_kinds` (<=32), `target_kinds` (<=32), `ReadContextV1` / `FrozenReadContextV1`, `max_depth <= 3`, `result_limit` in `1..=50`, `max_work_units` in `1..=10_000` (hard refusal `GraphExpansionBoundExceeded` if exceeded, `:838-843`), per-seed visited set cycle guard (`:801-802, 888-892`), deterministic lexicographic origin tie-breaking (`:844-866, 931-956`), optional `GraphExpansionExplanationV1` and cryptographic `GraphEvidenceSidecarV1`. Tested in `slice60_graph_expand.rs`.
  3. `search_expand` / `search_expand_frozen` (`traversal.rs:345-520`, `search_api.rs:379-407, 1475-1541`): Hybrid search followed by `Both`-direction BFS (`depth <= 3`, cap `50` per root) reporting min hop count.
  4. Hybrid graph arm (`use_graph_arm`, `search.rs:1513-1989`): BFS depth <= 3, cap 50, per-node edge fanout `LIMIT 64`, fused into RRF.
  5. `trace_dependency` (`dependency_trace.rs:23-250`): **1-hop only** provenance dependency trace (`ToSource` / `ToDependents`) under `FrozenReadContextV1`, capped at `max_relations <= 100`, `max_work_units <= 101` (tested in `slice55_dependency_trace.rs`).
- **Missing compared to Cypher / Datalog graph DBs**:
  - No declarative query language / arbitrary subgraph pattern matching (triangles, multi-hop typed path patterns, variable-length path predicates, joins across edge properties).
  - No shortest-path / Dijkstra / weighted-path algorithms (only unweighted BFS `MIN(depth)` up to 3 hops).
  - No graph aggregations or analytics (GROUP BY, COUNT/SUM over subgraphs, PageRank/PPR, community detection, centrality — PPR is only a 0.8.31 experimental checkpoint in `dev/ROADMAP.md:265-268`).
  - No traversal > 3 hops (hard-rejected at SDK/API boundary) and no edge-property filtering (only `edge_kinds` equality list and temporal validity; `graph_neighbors` lacks even edge-kind filtering — listed as unscheduled backlog in `dev/ROADMAP.md:310`).
  - No multi-page continuation for `graph_expand` (one-page only, `result_limit <= 50`; continuation deferred to D28-03, `dev/ROADMAP.md:147`).

### 4.4 Pagination, Frozen Contexts & Determinism

- **Frozen Read Contexts (`FrozenReadContextV1`)** (`frozen_read.rs:34-54, 143-337`):
  - `freeze_read_context` pins `effective_valid_at` once and mints an HMAC-SHA256-authenticated token (`fdbfr1.<hex_payload>.<hex_mac>`, max 1024 B, using DB-local 32-byte secret `_fathomdb_read_context_key`) binding: `database_id`, `effective_valid_at`, `canonical_write_boundary`, `read_visibility_generation` (incremented via SQLite triggers across **19 tables**, `:34-54`), `dependency_generation`, `projection_cursor`, `registry_digest`, `serving_digest`, and `context_digest`.
  - **Stability under concurrent writes**: Consuming a frozen context does **NOT** hold a long-lived SQLite MVCC snapshot; instead, each consuming read opens a new `BEGIN DEFERRED` transaction and calls `frozen_read::validate_snapshot` (`:326-337`). **Any visibility-affecting concurrent write causes strict fail-closed `FrozenReadErrorReason::StateDrifted`** (tested in `slice35_frozen_read.rs`, `slice35_frozen_read_races.rs`).
- **Keyset Pagination (`PageRequestV1` / `PageV1`)** (`pagination.rs:7-220`, `read.rs:277-515`):
  - Supported for `CanonicalNode` (`WHERE n.kind=?1 AND n.write_cursor>?2 ... ORDER BY n.write_cursor ASC LIMIT ?`) and `OperationalState` (`WHERE collection_name=?1 AND write_cursor>?2 ORDER BY write_cursor ASC LIMIT ?`) with `limit` in `1..=250` (`PAGE_LIMIT_MAX`, `pagination.rs:8`) and `limit + 1` lookahead (`has_more`).
  - Continuation token `PageCursor` (`fdbpg1.<payload>.<mac>`, max 2048 B) is HMAC-SHA256 authenticated and bound to `database_id`, `operation`, `selector_digest`, `context_digest` (the `FrozenReadContextV1`), `ordering_version = 1`, `limit`, and `last_write_cursor`.
  - Deterministic tie-breaking: strictly ordered by unique monotonic `write_cursor ASC`. Changing `limit`, selector, or frozen context returns `PageErrorReason::CursorMismatch`; concurrent writes trigger `FrozenReadErrorReason::StateDrifted` (preventing duplicates/omissions rather than serving drifted pages). Tested in `slice45_pagination.rs`, `slice45_pagination_performance.rs`, plus proptests in `pagination.rs:296-350`.
  - **Observed Gaps**: No keyset/cursor pagination for hybrid `search()` (hard-capped at `MAX_SEARCH_RESULT_LIMIT = 100`) or `graph_expand()` (hard-capped at `result_limit = 50`). Op-store `read_collection` / `read_mutations` (`read.rs:148-189`) uses raw `after_id: Option<i64>` (`ORDER BY id LIMIT min(limit, 1_000_000)`) without frozen-context drift protection.

---

## Domain 5: Scalability, Indexing & Resource Management

### 5.1 Vector & Lexical Indexing Architecture

- **Vector index**: `sqlite-vec` `=0.1.9` (`fathomdb-engine/Cargo.toml:26`), bundled SQLite 3.54.1 via `rusqlite 0.41` (`:19`).
- **Exact brute-force scan — NO ANN index**: Confirmed in DDL (`vector_storage.rs:87-96`), query (`filter.rs:580`), and public docs (`docs/compatibility/index.md:195-197`, `dev/design/ann-index-vec0.md:11-28`, `dev/ROADMAP.md:67, 414-416`). `vector_default` uses `USING vec0(..., chunk_size=64)` — a linear O(N) scan over 64-row chunks. HNSW/IVF/DiskANN are explicitly deferred to **post-1.0, pre-2.1** (unstarted).
- **Quantization**: Only **f32 + 1-bit binary sign quantization** (`embedding float[dim]`, `embedding_bin bit[dim]` via `vec_quantize_binary`, with optional corpus mean-centering pinned at 256 docs, `mean.rs:26`). **No `int8`/scalar quantization or PQ** is implemented.
- **Lexical index**: SQLite FTS5 virtual tables (`search_index`, `search_index_v2`, `search_index_edges`, `property_search_index`).
- **Long-record truncation gap**: Vector arm embeds only the first **512 tokens** (`candle_bge` / `ort_bge::MAX_SEQUENCE_TOKENS = 512`, `ort_bge.rs:60`); text beyond 512 tokens is invisible to dense search (chunked embedding is unscheduled/parked, `dev/ROADMAP.md:371-394`).

### 5.2 Empirical Scale, Latency & Recall Measurements in Repo

- **Original 0.6.0 ADRs vs. Revised Tiered Reality**:
  - `ADR-0.6.0-retrieval-latency-gates.md:23-28` originally targeted **p50 <= 50 ms, p99 <= 200 ms @ 1,000,000 vectors (768-d)**.
  - `ADR-0.6.0-write-throughput-sli.md:22-23`: single-writer SLI **>= 1,000 commits/sec @ 1 KB**, **>= 100 commits/sec @ 100 KB** (`synchronous=NORMAL`, no projection load).
  - Because `vec0` is O(N), `ADR-0.7.0-text-query-latency-gates-revised.md` + `dev/acceptance.md:1133-1174` superseded the 1M gates: **only the 10k tier is a binding release gate for 0.x/1.x** (`AC-072`: 80 ms p50 / 300 ms p99 @ 10k; `AC-076`: 20 ms / 150 ms @ 10k). **100k and 1M tiers are tracked-only / NOT MET.**
- **Measured Vector Scale Ceilings**:
  - `10,000` vectors (384-d): **36 ms p50** (real BGE, 0.8.26 AC-073 p50 **36 ms / p99 47 ms**, `RESULTS-0.8.26.md:122`; synthetic AC-013 `15.0 ms p50 / 17.0 ms p99`, `dev/perf-history/AC-013-c893d8b0-10000.json`; AC-072 0.8.26 p50/p99 `69–70 / 75–78 ms`, `RESULTS-0.8.26.md:117`).
  - `~50,000` rows: documented crossover where the 80 ms p50 vector budget breaks (`dev/design/ann-index-vec0.md:29`, `1-2M-chunk-scaling-DECISION-BRIEF.md:29`).
  - `100,000` vectors (384-d): **~147 ms p50** (`ann-index-vec0.md:26`, `dev/acceptance.md:1141` — exceeds 80 ms budget).
  - `1,000,000` vectors: **2,048 ms p50 / 2,327 ms p99** on f32 brute-force 768-d (`ADR-0.7.0-vector-binary-quant.md:37-38`), and **~1.5 s p50** with 1-bit binary quant + f32 rerank (`ann-index-vec0.md:27`, `1-2M-chunk-scaling-DECISION-BRIEF.md:29-30` — only 1.37× speedup because vec0 is per-row overhead-bound, ~5× over 300 ms budget).
  - `2,000,000` vectors: **~10× over** 300 ms (~3 s extrapolated; `slice60_vec0_scale.rs` benchmark exists for 10k–2M chunk_size 64/128/256 sweeps, but no committed 1M/2M JSON output is checked in).
- **Measured Vector Fidelity Recall@10** (`RESULTS-0.8.26.md:32-33`):
  - `AC-075` (TC-5 real BGE vector-stage vs exact-f32 ground truth, 17,272 docs): **0.954** (CI 0.936–0.971; gate >= 0.90).
  - `AC-073` (vector-stage fidelity): **0.772** (CI 0.743–0.798).
- **Measured FTS / Direct-Text Scale & Throughput**:
  - `AC-012` at `1,000,000` rows (hybrid FTS path, `dev/perf-history/AC-012-603a4bc0-1000000.json`): **140.95 ms p50 / 458.0 ms p99** (RED vs 20/150 ms budget — 7×/3× over).
  - `SCALE-02` (FTS-only A0, `RESULTS-0.8.26.md:126-135`, after `stream_default` landing):
    - `10,000` docs: **3.629 ms p50 / 15.792 ms p99**, ingest **6,953 docs/s**
    - `17,272` docs: **5.916 ms p50 / 26.314 ms p99**, ingest **6,723 docs/s**
    - `25,000` docs: **8.033 ms p50 / 36.314 ms p99**, ingest **5,962 docs/s**
    - `40,000` docs: **9.959 ms p50 / 24.519 ms p99**, ingest **5,773 docs/s**
    - `50,000` docs: **12.180 ms p50 / 27.856 ms p99**, ingest **5,732 docs/s**
  - Prior to `stream_default` (`2026-08-22-scale-02-scale-extension-result.md:29-33`), 50k hit 109.49 ms p50 / 326.36 ms p99 due to full-sort fallbacks; `stream_default` resolved the 50k FTS bottleneck.
  - `COMP-02a` (0.8.27 FTS vs SurrealDB 3.3.0, `2026-10-15-comp-02a-ingest-ready-scale-result.md:48-60`): 10k **4.13 ms p50 / 16.8 ms p99** (74.6 MiB disk, 163 MiB RSS); 17,272 **6.92 ms p50 / 27.3 ms p99** (129.6 MiB disk, 275 MiB RSS).
  - `GRAPH-RETRIEVAL-01` (`RESULTS-0.8.26.md:83-105, 139-148`): native depth-1 **2.749 ms p50 / 21.587 ms p99**, depth-2 **3.682 ms p50 / 41.417 ms p99** (note: on MuSiQue historical-300, graph expansion was a 0.000 recall-delta no-op).

### 5.3 Memory, Compute & Embedded ML Model Lifecycle

- **Models & Provenance (SHA-256 Pinned)**:
  - Default embedder: `BAAI/bge-small-en-v1.5` (384-d, Candle fork `candle-core-fathomdb =0.13.0`), pinned revision `5c38ec7c405ec4b44b94cc5a9bb96e735b38267a`, all 3 files (`config.json`, `tokenizer.json`, `model.safetensors`) hard-pinned by SHA-256 in Rust (`fathomdb-embedder/src/loader.rs:51-79`).
  - Default cross-encoder reranker: `cross-encoder/ms-marco-TinyBERT-L2-v2` (~17 MB, feature `default-reranker`), pinned revision `81d1926f67cb8eee2c2be17ca9f793c7c3bd20cc`, SHA-256 pinned (`candle_reranker.rs:11-27`).
  - Optional ONNX backend (`OrtBgeEmbedder`, `ort =2.0.0-rc.10`, non-default feature `onnx-embedder`, `ort_bge.rs:1-46`): CPU-only supported (`fathomdb-embedder/Cargo.toml:101-103`), distinct identity `fathomdb-bge-small-en-v1.5-onnx`, offline/eval caller-supplied only (SDK does not allow caller-supplied engine embedders pre-1.x, `docs/compatibility/index.md:210-211`).
- **Caching & Offline Mode**:
  - Downloads via `ureq` (10 s connect / 60 s read, 3 attempts, Range resume, `.partial` → fsync → SHA-256 verify → atomic rename, exclusive `fs2` `.lock` with 120 s timeout) into `<cache_dir>/fathomdb/embedders/<sha12>/` and `<cache_dir>/fathomdb/reranker/<sha12>/` (`ENV_RERANKER_CACHE = FATHOMDB_RERANKER_CACHE`).
  - Probes `$HF_HOME/hub/...` (or `~/.cache/huggingface`) read-only before hitting the network (`loader.rs:607, 749-756`). **No explicit `FATHOMDB_OFFLINE=1` kill-switch env var exists** in `loader.rs` — offline operation relies on pre-warming via `fathomdb doctor warm-cache` (or pre-populating `$HF_HOME` / cache dir) so cache hits skip network entirely; on cold offline failure, `EmbedderLoadError::NetworkUnavailable` is returned (and reranker falls back to RRF / memoizes `Unavailable`, `module_models.rs:211-212`).
- **RAM / VRAM Bounding & `release_models()`**:
  - Engine-owned embedder is dropped on `Engine::close()`.
  - Module-level statics (`CLS` embedder + `RERANKER`, ~17–143 MiB combined, `dev/ROADMAP.md:195-201`) are managed via clearable `Cell`s gated by `Gate` (`module_models.rs:15-156`) and explicitly releasable via `fathomdb_sdk::release_models()` / `fathomdb_embedder::module_models::release_models()` (`standalone.rs:102-105`). If inference/loading/release is active, returns `ModelBusy` (`Overloaded`) without clearing.
  - **Batch bounds**: CE reranker caps per-forward batch at `MAX_CE_BATCH = 32` (`candle_reranker.rs:390, 659`) to bound quadratic attention memory (`batch * heads * L_max^2`). Async projection worker commits in batches of `PROJECTION_COMMIT_BATCH = 64` (`projection_runtime.rs:149`). **Gap**: `CandleBgeEmbedder::embed_batch` (`candle_bge.rs:821-875`) does **not** chunk `inputs` internally (a single large `embed_batch_cls` call allocates `(batch, max_len)` tensors in one forward pass).
  - **Tegra private CUDA memory pool** (`cuda_pool_policy.rs:64-95`): On `aarch64-linux` with `tegra-pool` (Jetson AGX Orin `sm_87`, >=48 GiB), creates a private stream-ordered CUDA pool capped at `clamp(device_mem / 20, 2 GiB, 3 GiB)` (`POOL_SIZE_FLOOR = 2 GiB`, `POOL_SIZE_CEILING = 3 GiB`, `release_threshold = 0`, min override `32 MiB`, configurable via `FATHOMDB_POOL_MODE`, `FATHOMDB_POOL_MAXSIZE`, `FATHOMDB_POOL_RELEASE_THRESHOLD` or CLI flags). On discrete GPUs, uses default CUDA allocator; if `cuInit` did not run early on Tegra, falls back to synchronous `cuMemAlloc`/`cuMemFree`.
- **CPU/CUDA Switching, OOM & Missing GPU**:
  - Controlled separately by `FATHOMDB_EMBED_DEVICE` (`device_policy.rs:13-52`) and `FATHOMDB_RERANK_DEVICE` (`reranker_device_policy.rs:15-48`): exact grammar `auto | cpu | cuda:N` (malformed values fail with `InvalidPolicy`).
  - `auto`: probes `cuda:0` and falls back to CPU if no compatible GPU/driver/libs. `cpu`: never initializes CUDA. `cuda:N`: strict — fails with `ForcedCudaUnavailable` / `CudaNotCompiled` / `CudaLibraryUnavailable` (never silently falls back to CPU).
  - **OOM / Context Loss**: Private pool exhaustion (`CUDA_ERROR_OUT_OF_MEMORY`) surfaces typed `CudaPoolExhausted` (device stays usable for subsequent smaller calls; NOT memoized as permanent failure in `module_models.rs:263-275`). Co-resident CUDA context reset (`CUDA_ERROR_CONTEXT_IS_DESTROYED` / `INVALID_CONTEXT`) emits one diagnostic stderr line (`fathomdb-cuda-context-lost ...`), surfaces typed `CudaContextLost`, and **remains unsupported for survival** (`dev/ROADMAP.md:174-177, 259-263` — `CudaSlice` drop inside `Engine::close` can crash after external context reset; survival fix deferred to 0.8.29).

### 5.4 Compaction, Vacuum & Disk Space Reclamation

- **No `VACUUM`, `auto_vacuum`, or `incremental_vacuum`**:
  - `PRAGMA auto_vacuum` is **never set** anywhere in `fathomdb-engine` or `fathomdb-schema` (defaults to SQLite `0 = NONE`).
  - `PRAGMA incremental_vacuum` is **never invoked**.
  - Standalone `VACUUM` is **not exposed** in SDK or CLI. The only `VACUUM` in the codebase is `Engine::safe_export` (`operator.rs:287`), which runs `VACUUM INTO ?1` to write a compacted copy to a separate file.
- **How space & bytes are handled after deletes/erasure**:
  - Every connection (writer, readers, projection workers, offline erasure recovery) sets `PRAGMA secure_delete = ON` (`open.rs:1244, 1599`, `connection_runtime.rs:221`, `operator/data_plane.rs:231`). Deleted/erased pages are **zeroed in place** and placed on SQLite's internal freelist for reuse by future writes — **main `.sqlite` file size never shrinks on disk**.
  - **WAL reclamation**: `Engine::truncate_wal` (`wal_runtime.rs:750-805`), physical erasure cleanup (`physical_maintenance.rs:186`, `erasure.rs:1248`), and CLI `recover --accept-data-loss --truncate-wal` (`operator/data_plane.rs:52`) run `PRAGMA wal_checkpoint(TRUNCATE)` to shrink `-wal` back to 0 bytes (tested in `tests/truncate_wal.rs`).
  - **No automated background compaction** exists; `fathomdb-physical-cleanup` (`physical_maintenance.rs:51-180`) only services owed physical erasure sanitation + `wal_checkpoint(TRUNCATE)` under `PhysicalErasurePolicy::Autonomous` (or is disabled under `ExplicitMaintenance`, `erasure_maintenance.rs:11-17`).

---

## Domain 6: Day-2 Operations: Backup, Restore, Integrity Inspection, Recovery & Sync

### 6.1 Complete CLI Inventory (`src/rust/crates/fathomdb-cli/`)

The crate builds two binaries:

1. **`fathomdb`** (`src/main.rs:1-8`, `src/lib.rs:86-483`) — operator-only CLI (deliberately no application `search`/`get`/`list`). Stable exit codes (`lib.rs:66-84`): `0` OK, `64` RECOVERY_ACCEPTED_LOSS, `65` DOCTOR_FOUND_ISSUES, `66` EXPORT_FAILURE, `70` UNRECOVERABLE, `71` LOCK_HELD.
   - **Root 1: `fathomdb doctor <subcommand>`** (17 subcommands total):
     1. `gpu [--json] [--cuda-pool auto|on|off] [--cuda-pool-max-size <bytes|nG|nM>] [--cuda-pool-release-threshold 0|max]` — DB-free embedder CUDA provider & probe check.
     2. `platform [--json]` — DB-free Tegra / ARM64 SBSA / generic AArch64 classifier.
     3. `reranker-gpu [--json] [--cuda-pool*]` — DB-free cross-encoder CUDA provider check.
     4. `cuda-allocator [--json] [--cuda-pool*]` — DB-free CUDA memory-pool policy report.
     5. `cuda-libraries [--json]` — DB-free driver/cuBLAS/cuRAND library check.
     6. `warm-cache [--json]` — DB-free fetch + SHA-256 verify of pinned default embedder weights.
     7. `check-integrity [--quick] [--full] [--round-trip] [--pretty] [--json] <db_path>` — 3-section integrity + pending erasures (`--quick` and `--round-trip` are accepted no-ops treated as default, `operator.rs:157-166`).
     8. `data-plane-integrity [--check <name>...] [--max-work <1..=10000, default 10000>] [--max-findings <1..=100, default 100>] [--json] <db_path>` — immutable read-only bounded check over 4 data-plane authority checks.
     9. `safe-export <out> [--manifest <path>] [--json] <db_path>` — runs `VACUUM INTO <out>` + writes SHA-256 JSON manifest.
     10. `verify-embedder --identity <s> --dimension <n> [--json] <db_path>` — checks stored `_fathomdb_embedder_profiles` match.
     11. `trace --source-ref <s> [--json] <db_path>` — traces source reference chain.
     12. `dump-schema [--json] <db_path>` — dumps `user_version`, non-`sqlite_*` tables (canonical first), and indexes.
     13. `dump-row-counts [--json] <db_path>` — row counts for `CANONICAL_TABLES` only.
     14. `dump-profile [--json] <db_path>` — dumps embedder identity/dimension + `_fathomdb_vector_kinds`.
     15. `dump-mutations <collection> [--after-id <n>] [--limit <n, default 1000, max 1M>] [--json] <db_path>` — pages `operational_mutations`.
     16. `orphan-provenance [--json] <db_path>` — per-`source_id` census; exits `65` if `unerasable_rows > 0`.
     17. `recompute-mean [--json] <db_path>` — synchronously recomputes corpus mean and re-quantizes all `vector_default` rows.
   - **Root 2: `fathomdb recover --accept-data-loss <action-flag> [--json] <db_path>`** (refuses with exit `70` `E_RECOVER_REQUIRES_ACCEPT_DATA_LOSS` if `--accept-data-loss` omitted; 6 action flags at `lib.rs:118-160, 577-642`):
     1. `--complete-erasures` — offline completion of owed physical erasures (revalidates zero proofs, sanitizes FTS, `wal_checkpoint(TRUNCATE)`, finalizes closures; refuses if telemetry redactions owed).
     2. `--rebuild-projections` — freezes/drains scheduler, truncates all row-owned FTS5 + `vec0` + attribute + readiness projections, replays canonical nodes/edges, transitions projection generation.
     3. `--rebuild-vec0` — vec0 + readiness-only rebuild (preserves FTS5).
     4. `--excise-source <source_id>` — operator-only source erasure (can reach reserved `_`-prefixed namespaces).
     5. `--excise-collection <col> --excise-record-key <key>` — erases all `operational_mutations` + `operational_state` rows for a key (no SDK peer).
     6. `--truncate-wal` — offline `PRAGMA wal_checkpoint(TRUNCATE)` (can discard a malformed WAL header after validating immutable main file).
2. **`perf-regression-check`** (`src/bin/perf-regression-check.rs:1-565`) — read-only CI/dev regression detector over `dev/perf-history/*.json` (rolling 10-run median, 15% latency / 0.03 recall thresholds).

### 6.2 Online Hot Backup & Verified Restore

- **No `backup` or `restore` CLI verb or SDK API exists**:
  - `fathomdb-sdk` (`src/rust/crates/fathomdb-sdk/src/{engine,admin,maintenance,read,standalone}.rs`) exposes **no** backup, snapshot, `VACUUM INTO`, SQLite online backup API (`rusqlite::backup::Backup`), or restore method. (`docs/compatibility/index.md:216-217` also confirms no logical `restore_logical_id` verb.)
  - The closest primitive is operator-only `fathomdb doctor safe-export <out> [--manifest <path>] <db_path>` (`operator.rs:276-307`), which runs `VACUUM INTO ?1` and writes `{export_path, sha256, byte_count}` to a manifest JSON.
  - **NOT an online hot backup**: `doctor safe-export` opens a full `Engine` (which acquires the exclusive product `.lock` sidecar and fails with exit `71` `LOCK_HELD` if the application `Engine` is open!). `docs/operations/index.md:26-33` explicitly instructs operators: *"Quiesce and close the application Engine before running `doctor safe-export` for a logical snapshot... Do not treat a copied main file alone as a complete WAL-mode backup."*
  - **No automated restore or manifest-verification command**: Restoring from a `safe-export` artifact is purely manual (verify SHA-256 externally, copy `.sqlite` file back, remove stale sidecars). Note also `operator.rs:290` reads the entire exported DB into a `Vec<u8>` in RAM (`std::fs::read(out)`) to compute SHA-256 — an O(db-size) memory hazard on large databases.

### 6.3 Integrity Inspection & Repair Capabilities

- **Two distinct, non-repairing inspection surfaces** (`docs/operations/index.md:30-33`):
  1. **`doctor check-integrity`** (`operator.rs:214-226, 504-613`, CLI `lib.rs:651-662`):
     - Opens a normal `Engine` (acquires `.lock`, replays WAL, may bootstrap a missing path).
     - **Physical section**: `PRAGMA page_count`; if `--full`, runs SQLite `PRAGMA integrity_check` (`:594`).
     - **Logical section**: `PRAGMA schema_version` and `PRAGMA user_version != 0` only (minimal — does not check table/index structure beyond open probes).
     - **Semantic section**: verifies `_fathomdb_embedder_profiles` default row exists only.
     - Also appends `pending_erasures()` (owed physical closures, root debt, retained-term FTS debt, pending telemetry redactions, `operator.rs:235-269`).
     - Note: `--quick` and `--round-trip` flags are accepted on CLI but **unimplemented no-ops** (`operator.rs:157-166`).
  2. **`doctor data-plane-integrity`** (`data_plane_integrity.rs:1-590`, `docs/operations/integrity-inspection.md`):
     - Strictly offline/quiescent: acquires existing `.lock` without mutating it, refuses non-empty `-wal` or `-journal` (`inspection_not_quiescent`), opens SQLite with `immutable=1`, `SQLITE_OPEN_READ_ONLY`, `query_only=ON`.
     - Bounded (`max_work_units <= 10_000`, `max_findings <= 100` — **refuses with `IntegrityBoundExceeded` and returns no partial report on DBs exceeding 10k authority rows**).
     - Runs 4 cross-index / authority checks (`DataPlaneIntegrityCheckV1`, `:376-475`, 27 finding codes):
       - `dependency_chain`: validates `_fathomdb_source_dependencies`, `_fathomdb_source_links`, `_fathomdb_artifact_revisions`, source versions, self-links, and dependency generation.
       - `active_searchable_orphans`: cross-checks `canonical_nodes`/`canonical_edges` against `search_index`, `search_index_v2`, `search_index_edges`, `canonical_attributes`, `property_search_index`, `_fathomdb_projection_terminal`, `_fathomdb_vector_rows`, `_fathomdb_vector_spans`, and `vector_default` (missing projections, ownerless rows, identity mismatches, partial dense rows).
       - `projection_generation`: validates `_fathomdb_projection_generation_current`, `_fathomdb_projection_generations`, and member consistency.
       - `mutation_readiness`: validates `_fathomdb_actuation_receipts` format and pending projection cursor readiness.
     - Tested in `fathomdb-cli/tests/slice55_data_plane_integrity_cli.rs` and `slice30_operator_integrity_cli.rs`.
  3. **`doctor orphan-provenance`** (`operator.rs:395-475`, tested in `doctor_orphan_provenance.rs`): checks for canonical nodes/edges unreachable by any erasure verb (`unerasable_rows`).
- **Repair Capabilities (`recover` & `doctor recompute-mean`)**:
  - `recover --accept-data-loss --rebuild-projections` / `--rebuild-vec0` (`projection_rebuild.rs:43-177`): drains scheduler, truncates shadow tables, replays canonical tables into FTS5/attributes/readiness and re-enqueues async vector work (`run_rebuild` sets `frozen = false` and returns without waiting for re-embedding — verified at `projection_rebuild.rs:70-73, 173-176`).
  - `recover --accept-data-loss --truncate-wal` (`operator/data_plane.rs:47-65`): checkpoints WAL or discards malformed WAL header after validating immutable main file.
  - `recover --accept-data-loss --complete-erasures` (`operator/data_plane.rs:181-263`): finishes interrupted physical erasures (FTS sanitation + `wal_checkpoint(TRUNCATE)` + closure finalization). Tested in `owed_erasure_recovery.rs`, `slice55_composed_recovery.rs`.
  - `doctor recompute-mean` (`mean.rs:298-353, 427-472`): holds `commit_gate`, loads **all** `vector_default` `(rowid, embedding)` BLOBs into memory in one `Vec` (`:308-320`), computes full-corpus mean in `f64`, updates `_fathomdb_embedder_profiles.mean_vec`, and atomically `DELETE`+`INSERT` re-quantizes every `vector_default` row in a single `IMMEDIATE` transaction (preserving `attr_<hex>` and eligibility columns). Always allowed; crash-atomic via SQLite rollback.
  - **Repair gaps**: No automated repair planner (parked/0.8.33 checkpoint, `dev/ROADMAP.md:273-276, 430`), no B-tree salvage/dump-reload repair for corrupt canonical pages, and `data-plane-integrity`'s hard `10_000` work-unit cap prevents full cross-index auditing of databases with >10k rows.

### 6.4 Export/Import, Portability & Sync/Replication

- **Logical export/import**: **None.** No JSONL, Parquet, Arrow, or SQL dump export/import verb exists in CLI or SDK. Only:
  - Binary SQLite snapshot via `doctor safe-export` (`VACUUM INTO`),
  - `doctor dump-mutations` (JSON pagination of a single `append_only_log` op-store collection, `fathomdb-cli/src/lib.rs:776-815`),
  - Opt-in search telemetry JSONL sink (`fathomdb-sdk/src/engine.rs:425`).
- **Schema portability gap**: Schema opens are **strictly pinned to exact `SCHEMA_VERSION` (37)** — older non-empty databases are hard-rejected with no public automatic migration or compatibility reader (`docs/compatibility/index.md:144-149, 181-183`: *"create a fresh schema-37 database and re-ingest through the public write surface"*).
- **CDC / Changefeed / WAL Shipping / Replication / Sync**: **None.**
  - Zero CDC, changefeed, replication, or multi-node sync code exists anywhere in the repo.
  - **Litestream / external WAL-shipping compatibility**: Explicitly **undocumented and structurally hazardous** — FathomDB enforces a single-writer `.lock` sidecar, aggressively runs `PRAGMA wal_checkpoint(TRUNCATE)` during erasure/maintenance (`erasure.rs:1248`, `physical_maintenance.rs:186`), warns that external SQLite processes do not participate in its lock protocol (`docs/operations/integrity-inspection.md:14-15`), and warns that opening another SQLite connection in-process is unsafe (`dev/ROADMAP.md:361-365`). Only an old 0.7.0 ADR (`ADR-0.7.0-ac020-architectural-lever.md:129`) briefly mentions preserving standard SQLite WAL invariants; no Litestream integration or test exists.
