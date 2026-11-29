---
title: MCP Tools, Envelope & Field Census (fathomdb-mcp)
date: 2026-11-29
target_release: 0.8.32
desc: Common tool arguments, compact text grammar, serialized field census, hints vocabulary, and all 7 read + 2 opt-in write tool schemas for fathomdb-mcp
blast_radius: src/rust/crates/fathomdb-mcp/**; dev/interfaces/mcp.md; docs/reference/mcp.md
status: locked
---

# MCP Tools, Envelope & Field Census (`fathomdb-mcp`)

Tool-level companion to [`mcp.md`](mcp.md) (launch, JSON config,
`SC-01`–`SC-10`, continuations, errors, embedded `Adapter` API).

## 1. Common call arguments & result envelope

- Every tool except `list_stores` takes optional `store` (falls back to
  `use_store` or `default_store`). Every tool takes optional `hints: bool`
  (defaults to config `hints`; excluded from `response_id` / `continuation`
  hashes).
- Every tool success and typed error emits one text content block.
  `result_format: "text"` omits `structuredContent` / `outputSchema`;
  `"structured"` declares `anyOf[<result>, {error}]` and sets text to the exact
  compact JSON of `structuredContent`. Field order is deterministic; maps are
  sorted; `validity_instant` is the sole time-derived field (`MR-043`).
- Common store-bound envelope fields: `store`, `epoch`, `validity_instant`
  (resolved now if `as_of` omitted; reused across continuations), `state` (live
  `EP-01` `visibility_state`), `degradation` (`[{arm, reason}]`), and `budget`
  (`{max_tokens, used_tokens, cut}`).

### Compact text grammar & token accounting

Quoted metadata (`q`) is a JSON string; `j` is compact JSON; enum words/handles
are bare. Search/expand replace CR/LF with ASCII space; fetch bodies retain
exact UTF-8 bytes.

| Output | Compact representation |
| --- | --- |
| `list_stores` | `stores: N default=<JSON string or null>`, then `q open=<bool> readiness=<word>[ default]` rows + hints. |
| `use_store` | `default store: q`. |
| `orient` | `orient store=q epoch=N validity_instant=N tokens=U/M[ cut]`, projection/readiness rows, `not_in_this_release=j`, `coverage: j`. |
| `search` | `search store=q epoch=N validity_instant=N mode=<word> hits=N completeness=<word> [kind=q] [continuation=c] [continuation_exact=false] response_id=r tokens=U/M[ cut]`. |
| search hit | `q arm=<word> score=<x.xxx> [ce=<x.xxx>] [anchor=<word>] [cut] [kind=q] [src=q] [hl=a-b,…] [scored_bytes=N] \| <snippet>` (whole anchor omitted; empty highlights `hl=[]`). |
| explanations | Indented (2 spaces) `explain: j` after hit (per-hit JSON); `explanation: j` once for trace or unavailable status. |
| `fetch` | Header (`store/epoch/validity/items/[state=j]/tokens`), then `record q kind=q bytes=N[ cut][ rev=q]` + LF + exact `N` UTF-8 bytes + framing LF. |
| `fetch` item error | `error q <class>/<code> message=q remedy=q [candidates=j] [detail=q] [busy=j]`. |
| `expand` | Header + ordered `q kind=q hop=N edge=q[ cut] \| <body>` + degradation + hints. |
| `feedback` | Header (`store/epoch/validity/status/[reason]/tokens`) + degradation. |
| top-level error | `error <class>/<code> message=q remedy=q [candidates=j] [detail=q] [busy=j] [argument=q accepted=j] [refs_not_in_response=j] [refs_omitted=N]`. |

Token fit: compact `used_tokens = ceil(len_utf8(T(u))/4)`; structured fit
`ceil(2*len_utf8(S(u))/4) <= max_tokens` (converges within 4 renders;
`list_stores`/`use_store` unbudgeted). Search drops trailing whole hits (never
recutting snippets), retrying without hints if hints lose all hits; fetch cuts
UTF-8 prefixes without dropping items (refusing `bad_argument` if mandatory
items cannot fit); expand cuts longest bodies first then drops trailing targets
(`bound = "budget"`).

### Serialized field census (`field_census.rs`)

`src/rust/crates/fathomdb-mcp/tests/field_census.rs` verifies every exact leaf
path below in structured mode (`ref` = serde name of reference fields):

| Group | Exact fields | Compact classification |
| --- | --- | --- |
| Envelope | `store`, `epoch`, `validity_instant`; `state.{status,database_id,generation,nonce,canonical_write_boundary,projection_cursor,drift}`; `degradation[].{arm,reason}`; `budget.{max_tokens,used_tokens,cut}` | Header (`state=j`), degradation lines, tokens/cut |
| Unavailable | optional `verdict`; `orient` `kinds.status`/`counts.status`; `not_in_this_release[]` | `verdict` omitted; orient lists `["verdict","kinds","counts"]` |
| `list_stores` / `use_store` | `default_store`, `stores[].{name,open,readiness,default}`; `store` | Quoted rows / selected store |
| `orient` projections | `projections[].{entity_class,name,roles[],fts,vector}`; `projection_status.projections[].{entity_class,name,dense_readiness}` | Joined by `(entity_class, name)` |
| `orient` readiness | `embedding_readiness.{state,usable_embedder,pending_count,affected_kinds[]}`; `projection_status.{runtime_embedder_available,runtime_unavailability_reason,vector_unsupported_kinds[]}` | Explicit lines; JSON arrays |
| `orient` coverage | `vector_coverage.{status,population,profile.{key,name,revision,dimension},records,known_records,unknown_records,truncated_known_records,known_body_bytes,unrepresented_known_bytes,unattributed_heads,reason,truncated_known_share.{numerator,denominator},unrepresented_known_byte_share.{numerator,denominator}}` | Compact `coverage: j` line |
| `search` & hits | `mode`, `response_id`, `completeness`, `continuation`, `continuation_exact`, `frozen_context`; `results[].{ref,kind,snippet,snippet_cut,snippet_anchor,scored_bytes,highlights[][],source_id,score,arm,ce_score,evidence_ref,artifact_revision_id}` | Header + ordered hit rows |
| `explanation` | `explanation.trace.{query_chars,k,rerank_depth,pool_n,alpha,use_graph_arm,recency,embedder_id,ce_active,vector_hits,text_hits,graph_hits,dropped_edge_hits}`; `explanation.per_hit[].{ref,arm,vector_rank,text_rank,graph_rank,fused_score,ce_score,blended}`; `explanation.{status,reason}` | Compact JSON lines |
| `fetch` | `items[].{ref,record.{kind,body,body_cut,artifact_revision_id?,source_id?,source_version_id?,source_revision_id?,evidence_text?,canonical_source_hash?,artifact_class?,source_lifecycle_state?}}` or `items[].{ref,error}` | Framed UTF-8 body / error row |
| `expand` / `feedback` | `complete`, `bound`, `frozen_context`, `targets[].{ref,kind,hop_count,terminal_edge_kind,body,body_cut,artifact_revision_id,graph_evidence_ref,terminal_edge_artifact_revision_id,terminal_edge_evidence_ref}`; `status`, `reason` | Header + target rows / status |
| `actuate` / `put_latest_state` | `operation_id`, `request_sha256`, `outcome`, `affected_revision_ids[]`, `resulting_write_boundary`, `resulting_dependency_generation`, `pending_projection_write_cursors[]` | Compact actuation receipt |
| `Hint` / `Error` | `hints[].{action,reason,refs[],refs_omitted,mode,arm,cause,continuation,max_tokens,store}`; `error.{class,code,message,remedy,candidates[],detail,argument,accepted[],refs_not_in_response[],refs_omitted,observed_write_boundary,busy.{reason,in_flight,queued,abandoned,stuck}}` | Fixed-template hint/error lines |

### Hints vocabulary (`ADR-0.8.29-agent-hints-sidecar`, `MR-072`)

Advisory only; never contains record content; at most one hint per reason in
table order (`cut_by_budget` and `more_results` mutually exclusive; `refs`
capped at `50` items `<= 128 B`, overflow counted in `refs_omitted`):

| `reason` | `action` | Fields | Tools | Trigger |
| --- | --- | --- | --- | --- |
| `degraded` | `none` | `arm`, `cause` | `search`, `expand` | First canonical degradation entry |
| `no_results` | `search` | `mode?` | `search` | Zero hits (`mode: "hybrid"` only if text search on usable-embedder store) |
| `snippet_cut` | `fetch` | `refs`, `refs_omitted?` | `search` | Kept hits with `snippet_cut: true` |
| `body_cut` | `fetch` | `refs`, `refs_omitted?`, `max_tokens` | `fetch`, `expand` | Items/targets with `body_cut: true` (`max_tokens >= 256`) |
| `cut_by_budget` | `search` | `continuation`, `max_tokens` | `search` | Hits dropped for budget and continuation exists |
| `more_results` | `search` | `continuation` | `search` | Hit `limit` (`< 100`) and continuation exists |
| `default_store_set` | `search` | `store` | `list_stores` | Session has a default store |

Closed enums: `action` (`fetch | search | none`), `mode` (`text | hybrid`),
`arm` (`vector | text | text_edge | graph_arm | graph`), `cause`
(`soft_fallback | dense_disabled | embedder_unavailable | embedder_overloaded | embedder_absent | embedder_timeout | query_seed_text_fallback | projection_legacy_unverified | projection_processing | projection_blocked | projection_deferred | projection_degraded`).

## 2. Read-only tools (`7` tools, always exposed)

1. **`list_stores(hints?)`:** Returns `default_store` and `stores[]`
   (`{name, open, readiness, default}` sorted by name; never exposes filesystem
   paths). `readiness`: `closed | opening | reopening | ready | draining | failed`.
2. **`use_store(store)`:** Sets session default without forcing open.
3. **`orient(store?)`:** Returns `projections` and `projection_status` keyed by
   `(entity_class, name)`, `embedding_readiness`, top-level `vector_coverage`
   (`stored_mapped_spans`, exact unreduced rational shares or `unavailable` with
   `cache_cold | state_changed`), `not_in_this_release: ["verdict","kinds","counts"]`,
   and placeholder `kinds`/`counts` (`status: "unavailable"`).
4. **`search(...)`:** Args: `query` (required non-empty), `mode`
   (`text | hybrid`), `kind`, `source_type`, `status`, `created_after`,
   `attributes` (`{k: v}`), `as_of`, `include_superseded`, `include_inactive`,
   `limit` (`1..=100`, default `10`), `max_tokens` (`>= 256`), `explain`,
   `highlights`, `continuation`, plus frozen-evidence `freeze: bool` and
   `frozen_context: string` (rejected on continuation calls). Returns
   `response_id` (`r<epoch>-<16hex>`), `results[]` (`ref` in `l:`/`h:`/`p:`,
   EP-17 snippet/anchor/cut/highlights, optional `scored_bytes`, optional
   `evidence_ref`), `completeness` (`complete | limit_reached | cut_by_budget | empty | empty_not_ready | partial`),
   `degradation`, optional `continuation` (`c<epoch>-<hash>`), optional
   `frozen_context`, `explanation`, and `hints`. Unknown top-level args fail
   with `invalid_request/unknown_argument` (`argument`, sorted `accepted[]`).
5. **`fetch(refs, as_of?, include_superseded?, include_inactive?, max_tokens?, frozen_context?, evidence_refs?, graph_evidence_refs?)`:**
   Accepts `1..=50` `l:` refs (non-`l:` -> per-item `unsupported_ref`, missing ->
   `not_found`) and/or frozen `evidence_refs` / `graph_evidence_refs` resolved
   via `resolve_evidence_many` / `resolve_graph_evidence` returning exact UTF-8
   bytes, `artifact_revision_id`, provenance, and typed `state_drift` / `erased`
   / `truncated` / `unavailable` outcomes.
6. **`expand(refs, direction?, max_depth?, limit?, edge_kinds?, target_kinds?, as_of?, max_tokens?, frozen_context?, include_evidence_refs?)`:**
   `1..=10` `l:` seeds, `direction` (`out | in | both`), `max_depth` (`0..=3`,
   default `1`), `limit` (`1..=50`, default `20`), `max_work_units = 10,000`.
   Returns `targets[]` (`ref`, `kind`, `hop_count`, `terminal_edge_kind`,
   `body`, `body_cut`, optional `graph_evidence_ref`), `complete`, `bound`
   (`result_limit | budget | unspecified | null`), `degradation`, and `hints`.
7. **`feedback(response_id, used, unused?)`:** Records agent relevance labels
   for cached hybrid responses (`recorded` or `not_recorded` with reason
   `response_expired | store_reopened | telemetry_disabled | text_mode`).
   Foreign refs fail with `refs_not_in_response` (first `50` occurrences
   `<= 128 B` + `refs_omitted`); cross-store -> `wrong_store`; ambiguous
   multi-cursor refs fail atomically (`bad_argument`, zero labels). Takes an
   admission permit without queueing (`busy/admission`, `deadline`).

## 3. Opt-in governed write tools (`allow_writes: true` profiles only)

Exposed in `tools/list` (`9` tools total) only when at least one store enables
`allow_writes: true` with a writable `scope`; direct invocation against
read-only profiles/stores fails with `invalid_request/writes_disabled` and zero
mutation:

1. **`actuate(store?, operation_id, expected_write_boundary?, operations, hints?)`:**
   Strict-only bounded `ActuationBatchV1` supporting `PutCanonicalNode`,
   `PutDerivedNode`, `PutDerivedEdge`, `RegisterSourceDependency`,
   `TransitionLifecycle`, and `PutLatestState`. Enforces `allowed_*` metadata,
   per-canonical-path write serialization (`AC32-MCP-SAFETY-01`), idempotent
   `(store, scope, operation_id)` replay (`AC32-MCP-SAFETY-02`), atomic CAS
   `expected_write_boundary` (`AC32-MCP-SAFETY-03`), scope isolation
   (`AC32-MCP-SAFETY-04`), and atomic rollback (`AC32-MCP-SAFETY-05`).
2. **`put_latest_state(store?, operation_id, collection, record_key, payload_json, expected_write_boundary?, hints?)`:**
   Ergonomic `latest_state` checkpoint tool delegating atomically to
   `ActuationBatchV1` (`PutLatestState`) under identical safety and
   `allowed_collections` guarantees.

Change feeds (`EP-16`) remain deferred. Recovery, erasure, migration, bulk
non-strict writes, and raw SQL remain permanently forbidden
(`AC32-MCP-SAFETY-09`).
