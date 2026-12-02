---
title: Rust SDK Interface (fathomdb-sdk)
date: 2026-12-01
target_release: 0.8.34
desc: Public contract of fathomdb-sdk and its Rust-specific deltas over shared capability contracts for 0.8.34
blast_radius: src/rust/crates/fathomdb-sdk; src/conformance/governed-operation-parity.json; scripts/check-sdk-surface-parity.py
status: locked
---

# Rust SDK Interface (`fathomdb-sdk`)

Decision: [`ADR-0.8.27-rust-sdk-parity.md`](../adr/ADR-0.8.27-rust-sdk-parity.md).
`fathomdb-sdk` is the Rust peer of the Python ([`python.md`](python.md)) and
TypeScript ([`typescript.md`](typescript.md)) SDKs across all **`60` live
governed operations** ([`docs/generated/sdk-operation-map.md`](../../docs/generated/sdk-operation-map.md),
enforced by `scripts/check-sdk-surface-parity.py` and
`src/rust/crates/fathomdb-sdk/tests/surface.rs`).

Shared operation semantics, defaults, and error taxonomy live in
[`dev/interfaces/contracts/`](README.md):
[open-config](contracts/open-config.md) ·
[write-actuate](contracts/write-actuate.md) ·
[projections](contracts/projections.md) ·
[search-filter](contracts/search-filter.md) ·
[graph-evidence](contracts/graph-evidence.md) ·
[erasure-maintenance](contracts/erasure-maintenance.md) ·
[errors](contracts/errors.md).
The lower-level `fathomdb` facade keeps its separate contract in
[`rust.md`](rust.md).

## 1. Crate boundary & confinement

- Exports `Engine`, `EngineConfig`, `OpenOptions`, `SyncMode`, `ScopePolicy`,
  `ScopePolicyError`, `MAX_READ_SCOPES`, `MAX_SCOPE_TOKEN_BYTES`, option
  structs, `SearchFilterArg`, `Error`, `ErrorKind`, `Result`, standalone
  helpers (`rerank`, `embed_batch_cls`, `release_models`, `snippet_for`,
  `search_hints`, `pack_context`, `encode_round_body`, `decode_round_body`,
  `context_item_from_hit`), shared DTO re-exports, and the namespace modules
  `read`, `graph`, and `admin`.
- `Engine` owns its core `fathomdb_engine::Engine` privately — no `Deref`, no
  core accessor, no public fields, no trait impls beyond `Drop` and `Debug`, no
  glob or function re-exports from `fathomdb_engine`, and no extra public
  modules.
- Custom numerical embedder injection, operator/recovery seams (`recover`,
  `restore`, `repair`, `fix`, `rebuild`), raw SQL, `test-hooks`, and Rust-only
  search overloads are unreachable.

## 2. Translation rules (deltas vs. Python & TypeScript)

1. **Spelling:** `snake_case`, matching Python (`camelCase` in TypeScript).
2. **Synchronous `Result`:** Every fallible call returns
   `fathomdb_sdk::Result<T>` (`Result<T, fathomdb_sdk::Error>`).
3. **Options structs & `Default`:** Optional keyword parameters map to
   options structs implementing `Clone`, `Debug`, `PartialEq`, and `Default`
   (matching Python/TS defaults; query/mutation option structs carry
   `#[non_exhaustive]`, while `OpenOptions` also provides builder helpers such
   as `with_migrate`). Optional `view`/`context` arguments in
   namespace functions take `Option<&T>`. Core V1 request structs without a
   constructor require explicit field initialization.
4. **Filter union:** `SearchOptions.filter` uses
   `enum SearchFilterArg { Search(SearchFilter), Unified(Filter) }` with `From`
   impls (`Unified` lowers via `Filter::to_search_filter()`, refusing `Json`
   terms with `InvalidFilter`).
5. **Errors (`49` shared classes):** Single `Error` enum + `Error::kind() -> ErrorKind`
   covering all `49` shared error classes (`1` base + `48` leaf, verified by
   `SHARED_ERROR_CLASSES: [&str; 49]` in `fathomdb-sdk/tests/surface.rs`). Where
   Python/TS raise host-language `TypeError`/`ValueError`/`RangeError`, Rust
   returns `ErrorKind::InvalidArgument`. Panics are not caught.
6. **Validation precedence:** Frozen-context validation runs first on frozen
   paths, followed by option range checks (`limit` `1..=100`, finite `alpha`),
   then the AC-068a string transport NUL guard (applied to all strings Python
   guards except `source_id` which preserves embedded NUL), then core execution.
   `search_with_evidence` checks `limit` before core `schema_version`; page
   functions check strings before core `PageError`.
7. **Python/TS tie-break rule:** Where Python and TypeScript differ,
   `fathomdb-sdk` follows TypeScript: `drain(timeout_ms: u64)` takes
   milliseconds; `graph::search_expand` takes `SearchFilter`;
   `search_expand_frozen` uses `search_limit`; `search_frozen` with no `pool_n`
   uses `rerank_depth`.
8. **Omitted single-SDK helpers:** Python's `Engine.path` and per-knob `open`
   kwargs, and TypeScript's `_native` / `map*` helpers are not reproduced.
9. **Explicit `Engine::compact(max_pages: u32)` parameter:** Unlike Python
   (`max_pages: int = 4096`) and TypeScript (`maxPages?: number`), Rust does
   not have default function arguments, so `Engine::compact` takes an explicit
   `max_pages: u32` parameter.

## 3. Open, namespaces & non-command members

- **`Engine::open(path: impl AsRef<Path>, options: OpenOptions) -> Result<Engine>`:**
  `OpenOptions::default()` sets default `EngineConfig` (`scope_policy: ScopePolicy::Unscoped`,
  `sync_mode: None` -> `SyncMode::Normal`), `use_default_embedder: false`, and
  `create_if_missing: true`, `migrate: false`, `migrate_backup_dir: None`. Fluent builders: `OpenOptions::{with_scope_policy, with_create_if_missing, with_sync_mode, with_migrate}`
  and `EngineConfig::{with_scope_policy, with_sync_mode}`.
- **Namespace modules:**
  - `read::*` (`get`, `get_many`, `list`, `collection`, `mutations`,
    `crossed_boundary_since`, `projections`, `projection_status`,
    `embedding_readiness`, `projection_generation_status`,
    `mutation_projection_status`, `canonical_page`, `operational_state`,
    `operational_state_page`, `operational_collections`,
    `operational_collection`, `visibility_state`).
  - `graph::*` (`expand`, `neighbors`, `search_expand`).
  - `admin::configure`.
- **Shared non-command members (outside the 60-op map):** `open_report`,
  `config`, `drain(timeout_ms)`, `enable_telemetry`, `last_telemetry_query_id`,
  `record_feedback`, `counters`, `set_profiling`, `set_slow_threshold_ms`,
  `attach_subscriber`.

## 4. Cargo features

| Feature | Effect |
| --- | --- |
| `default` | No built-in embedder or reranker weights compiled (`EmbedderChoice::None` opens succeed; `use_default_embedder: true` fails with `EmbedderNotConfigured`). |
| `default-embedder` | Enables CPU Candle BGE-small-en-v1.5 embedder (`fathomdb-engine/default-embedder`). |
| `default-reranker` | Enables CPU cross-encoder reranker (`fathomdb-engine/default-reranker`). |
| `embed-cuda`, `rerank-cuda` | Enables CUDA execution for embedder / reranker (implies `tegra-pool` on aarch64 Linux). |
| `embed-metal`, `rerank-metal` | Enables Apple Metal execution on macOS. |
| `slice30-observer` *(private, doc-hidden)* | Forwards only `fathomdb-engine/slice30-observer` for `Engine::begin_slice30_observation`; never enables `test-hooks`. |
| `slice50-measurement` *(private)* | Forwards only `fathomdb-engine/slice50-measurement`; adds no public operation or option. |
