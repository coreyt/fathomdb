---
title: Rust Facade Interface (fathomdb)
date: 2026-12-01
target_release: 0.8.34
desc: Public contract of the lower-level fathomdb Rust facade crate (governed allowlist, operator feature gate, and Rust-specific deltas)
blast_radius: src/rust/crates/fathomdb/**; dev/design/bindings.md; dev/design/lifecycle.md; dev/design/retrieval.md
status: locked
---

# Rust Facade Interface (`fathomdb`)

Authoritative contract for the lower-level `fathomdb` Rust facade crate
(`src/rust/crates/fathomdb`). Cross-language operation semantics, request/response
shapes, and error categories are owned by [`dev/interfaces/contracts/`](README.md):

- [Open & config](contracts/open-config.md) ·
  [Write & actuate](contracts/write-actuate.md) ·
  [Projections](contracts/projections.md) ·
  [Search & filter](contracts/search-filter.md) ·
  [Graph & evidence](contracts/graph-evidence.md) ·
  [Erasure & maintenance](contracts/erasure-maintenance.md) ·
  [Errors](contracts/errors.md)

For the high-level application SDK crate (`fathomdb-sdk`, peer of Python and
TypeScript across all `60` governed operations), see [`rust-sdk.md`](rust-sdk.md).

## 1. Governed-surface contract (`AC-074`)

`fathomdb` exposes the curated governed Rust application surface rather than the
Python/TypeScript verb set. Three load-bearing properties hold (enforced by
`src/rust/crates/fathomdb/tests/governed_surface.rs`, `tests/reexports.rs`, and
byte-frozen `tests/no_recovery_surface.rs`):

1. **Positive allowlist (`GOVERNED_SURFACE_ALLOWLIST`, `47` types):** The facade
   re-exports the 47 compile-time-pinned governed types (`Engine`,
   `OpenedEngine`, `OpenReport`, `BackupReport`, `CompactReport`,
   `WriteReceipt`, `SearchResult`, `PreparedWrite`,
   `EngineError`, `EngineOpenError`, `CorruptionDetail`, `CorruptionKind`,
   `CorruptionLocator`, `OpenStage`, `RecoveryHint`, `SoftFallback`,
   `SoftFallbackBranch`, `CounterSnapshot`, `Subscription`, `ReadView`,
   `BoundaryCrossing`, `TraversalDirection`, `NodeRecord`, `SearchExpandResult`,
   `SearchFilter`, `Predicate`, `ScalarValue`, `ComparisonOp`,
   `ExtractDocument`, `IngestWithExtractorReceipt`, `Explanation`, `QueryTrace`,
   `PerHitExplain`, `SourceId`, `ExciseReport`, `ProjectionRuntimeStatus`,
   `ProjectionRuntimeStatusEntry`, `ProjectionRuntimeUnavailabilityReason`,
   `ProjectionStatusDenseReadiness`, `ArmDegradation`, `DegradationReason`,
   `SearchHit`, `IdSpace`, `IdSpaceKind`, `SnippetOptions`, `SnippetAnchor`,
   `SnippetV1`), alongside explicitly documented additive facade re-exports
   (`EngineConfig`, `OpenOptions`, `SyncMode`, `ScopePolicy`, `WriteOptions`,
   `EndpointValidationMode`, `ProjectionSpec`, `ProjectionRole`,
   `ProjectionDelta`, `DenseReadiness`, and V1 request/response structs).
2. **Recovery-denylist absence (`recovery_denylist`):** No default governed type
   or `Engine` method has a name in `{recover, restore, repair, fix, rebuild}`
   (exact, case-insensitive) and no raw-SQL method is exposed. Enforced at the
   method level by `compile_fail` doctests in `fathomdb/src/lib.rs`
   (`governed_surface_method_absence_proof` and
   `release_surface_raw_sql_absence_proof`).
3. **`operator` feature gate (CLI-only operator seam):** Enabling
   `features = ["operator"]` (used by `fathomdb-cli`) un-gates the operator and
   recovery methods (`rebuild_projections`, `rebuild_vec0`, `excise_source`,
   `excise_collection_record`, `dump_*`, `trace_source_ref`, `truncate_wal`,
   `verify_embedder`, `check_integrity`, `pending_erasures`, `safe_export`,
   `recompute_mean`, `export_logical_archive_v2`, `import_logical_archive_v2`) and the operator-only report types/functions in
   `src/rust/crates/fathomdb/src/lib.rs` (originally 20 report types; currently
   53 types + 13 functions under `#[cfg(feature = "operator")]`). Engine behavior
   is byte-identical with `operator` enabled.

## 2. Rust-specific types, traits & stability

- **`#[non_exhaustive]`:** Public structs and enums such as `OpenReport`,
  `PerHitExplain`, `EngineError`, and `EngineOpenError` carry
  `#[non_exhaustive]` so additive fields/variants do not break downstream
  exhaustiveness checks.
- **Companion embedder trait (`fathomdb-embedder-api`):** Runs on independent
  version **Axis E** (`0.8.0`). Production opens accept built-in BGE/Mean or
  explicit `EmbedderChoice::None` ([`contracts/open-config.md`](contracts/open-config.md));
  `fathomdb-embedder-api` trait signatures remain semver-guarded by
  `scripts/release/verify-embedder-api-no-drift.sh`.
- **Rust open & CUDA diagnostics:**
  - `OpenReport` exposes `` `visible_cuda_devices: Vec<CudaVisibleDevice>` ``
    containing process-visible CUDA UUIDs and `CUDA_VISIBLE_DEVICES`-relative
    ordinals.
  - A forced-CUDA failure remains `EngineOpenError::EmbedDevicePolicy` (never
    silently degrading to CPU or returning a live `Engine`).
  - `EngineOpenError::VectorEquivalenceMismatch` and
    `EngineOpenError::VectorVerification` carry zero-based `probe_ordinal`,
    `cause_code`, `cause_message`, `provider_kind`, and typed CUDA/provider
    payloads; cached TC-68 markers survive restart without certifying
    same-identity backend/driver drift.
  - Tegra private CUDA memory pool (`tegra-pool` with `embed-cuda` or
    `rerank-cuda` on aarch64 Linux) configures once per process via
    `EngineConfig` or `FATHOMDB_POOL_*` env vars; Rust reaches the pool through
    its device probe's `cuInit` (`module_load_init: not_at_load`).
  - CUDA library check (`driver`, `cublas`, `cublasLt`, `curand`, `nvrtc`) and
    compute-capability floor (`7.5` x86_64, `8.7` Jetson) run before device use.

## 3. Instrumentation, private qualification & non-presence

- **Engine-attached instrumentation/control:** `drain(timeout)`,
  `enable_telemetry(sink_path)`, `last_telemetry_query_id()`,
  `record_feedback(...)`, `counters()`, `set_profiling(bool)`,
  `set_slow_threshold_ms(u64)`, `attach_subscriber(Arc<dyn Subscriber>)`.
- **Facade Cargo features (`src/rust/crates/fathomdb/Cargo.toml`):** `default = []`,
  `operator`, `default-embedder`, `embed-cuda`, `tegra-pool`,
  `default-reranker`, `rerank-cuda`. Non-default private qualification/test
  seams (`slice30-observer`, `slice50-measurement`, `cuda-pool-observer`,
  `test-hooks`) live on `fathomdb-engine` / `fathomdb-sdk`, never on `fathomdb`
  default builds or published packages.
- **Stored mapped-head coverage (`0.8.29`):** Computed strictly over retained
  mapped heads in `_fathomdb_vector_spans` / `_fathomdb_vector_rows` using
  `i64::MAX` count bounds, `u128` byte/fraction arithmetic, and commit-only
  conservative cache reuse; `NULL` endpoints remain unknown.
- **Non-presence:** No raw SQL execution on default features, no custom
  numerical embedder admission on production opens, no automatic schema
  migration on `Engine::open`, no `restore` operation, and no global `fusion_mode`
  switch.
