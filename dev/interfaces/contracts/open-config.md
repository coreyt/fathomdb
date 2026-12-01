---
title: Open, Configuration & Runtime Admission Contract
date: 2026-12-01
target_release: 0.8.34
desc: Cross-language open boundary, EngineConfig, ScopePolicy, SyncMode, embedder/CUDA admission, OpenReport, and visibility state
blast_radius: fathomdb-engine; fathomdb-sdk; fathomdb-py; fathomdb-napi; fathomdb-mcp
status: locked
---

# Open, Configuration & Runtime Admission Contract

Cross-language contract for `engine.open`, `engine.close`, `EngineConfig`,
`ScopePolicy`, `SyncMode`, built-in embedder/CUDA admission, `OpenReport`,
`release_models`, and `read.visibility_state`. Language-specific spellings live
in [`rust.md`](../rust.md), [`rust-sdk.md`](../rust-sdk.md),
[`python.md`](../python.md), and [`typescript.md`](../typescript.md).

## 1. Fresh-database open boundary (Schema 40)

- Missing or zero-length paths bootstrap directly to **Schema `40`** with
  `PRAGMA auto_vacuum = INCREMENTAL` when `create_if_missing = true` (default),
  recording a `mode = 'bootstrap'` row in `_fathomdb_schema_migrations`.
- `create_if_missing = false` (`EP-07`, `OpenOptions.with_create_if_missing`)
  refuses a missing or zero-length path with `DatabaseNotFound` before embedder
  or CUDA initialization and without creating database or `.lock` files.
- Non-empty databases open by default **only** when effective committed
  `PRAGMA user_version == 40`. Older schemas (`<= 39`), future schemas (`>= 41`),
  or non-empty version-`0` files fail closed with `IncompatibleSchemaVersion`
  before product mutation (cleaning up any newly created `.lock`).
- **Opt-in migration (`HITL-1`, [`ADR-0.8.34 #104`](../../adr/ADR-0.8.34-standing-migration-and-day2-maintenance.md)):**
  Callers may opt in on `OpenOptions` / top-level `Engine.open` via
  `migrate = true` + an explicit `migrate_backup_dir` (never on `EngineConfig`;
  fails closed if `migrate_backup_dir` is omitted or collides with the live DB's
  parent directory). Offline CLI upgrades run via `fathomdb migrate`
  ([`cli.md`](../cli.md)). `fathomdb-mcp` stays strictly `CurrentOnly`.
- Open validates file header/schema/WAL integrity, acquires `<db>.lock`, verifies
  stored embedder compatibility, and starts readers (`8` dedicated workers) and
  projection workers. See [`engine.md`](../../design/engine.md) and
  [`migrations.md`](../../design/migrations.md).

## 2. `EngineConfig` & runtime knobs

All knobs resolve and validate before filesystem, lock, provider, SQLite, or
worker work. Out-of-range values or derived-capacity overflows fail with
`InvalidArgument` / `EngineOpenError::EngineConfiguration` (distinct from
process-wide SQLite `RuntimeConfiguration`). Exposed `engine.config` is an
immutable snapshot of requested open settings.

| Knob (`snake_case` / `camelCase`) | Accepted range; default | Effect |
| --- | --- | --- |
| `scheduler_runtime_threads` / `schedulerRuntimeThreads` | `1..=64`; `2` | Projection worker & connection count; active+queued rows and scan bounded by `64 * workers`. |
| `embedder_pool_size` / `embedderPoolSize` | `1..=64`; `5` | Provider worker count; waiting queue holds `4 * workers`. Absent without a provider. |
| `embedder_call_timeout_ms` / `embedderCallTimeoutMs` | `1..=u32::MAX`; `30_000` ms | Absolute queue+service deadline per call/batch across inference routes. |
| `provenance_row_cap` / `provenanceRowCap` | `0..=2^53-1`; `1_000_000` | Retained provenance cap after write/actuate commits (`0` disables retention). |
| `slow_threshold_ms` / `slowThresholdMs` | `0..=2^53-1`; `100` ms | Slow-operation/SQLite telemetry threshold (`>` threshold; `0` logs every positive duration). |
| `sync_mode` / `syncMode` | `Normal` \| `Full`; default `Normal` | Per-handle `PRAGMA synchronous = NORMAL` (`1`) or `FULL` (`2`, per-commit WAL `fsync`, [`ADR-0.8.32 #101`](../../adr/ADR-0.8.32-durability-sync-mode-and-power-loss-oracle.md)). Not persisted on disk. |
| `scope_policy` / `scopePolicy` | `Unscoped` \| `Scoped { read, write? }`; default `Unscoped` | Caller scope isolation (`S39-COMPOSITE`, [`ADR-0.8.32 #100`](../../adr/ADR-0.8.32-caller-scope-isolation.md)). |
| `physical_erasure_policy` / `physicalErasurePolicy` | `Autonomous` \| `ExplicitMaintenance`; default `Autonomous` on fresh DB | Persisted in store; omitted honors stored policy on reopen; explicit conflict refuses open. |
| `query_stop_words` / `queryStopWords` | optional `QueryStopWords` (`{ base: "fathomdb" \| "none", extra, keep }`) | Open-only exact pre-stemming stop-word configuration; effective hash reported in `OpenReport`/traces. |
| `cuda_pool` / `cuda_pool_max_size` / `cuda_pool_release_threshold` | `auto\|on\|off`, `>= 32 MiB`, `0\|max` | Process-wide Tegra CUDA private memory pool settings ([`ADR-0.8.28`](../../adr/ADR-0.8.28-tegra-private-cuda-pool.md)). One configuration holds per process. |

### Caller `ScopePolicy` grammar (`ADR-0.8.32 #100`)

- `ScopePolicy::Unscoped` binds the default single-scope/single-agent store
  (`scope = ""`).
- `ScopePolicy::read_only(read)` / `ScopePolicy::read_write(read, write)` bind
  scoped handles (`1..=MAX_READ_SCOPES` (`32`) unique non-empty tokens, each
  `<= MAX_SCOPE_TOKEN_BYTES` (`128`) UTF-8 bytes, no NUL/ASCII control bytes,
  wildcard `"*"` rejected). For `read_write`, `write` must belong to `read`.
- Attempting a mutation on a read-only scoped handle fails with
  `ScopeViolation` (`ScopeViolationError` / `FDB_SCOPE_VIOLATION`).

## 3. Built-in embedder, CUDA & vector verification admission

- **Production provider posture:** Built-in pinned BGE (`BAAI/bge-small-en-v1.5`,
  384-dim, CLS/Mean) or explicit `None` (`use_default_embedder = false`).
  Arbitrary custom numerical providers are not admitted on production SDKs
  ([`ADR-0.8.28-vector-compatibility-open-policy.md`](../../adr/ADR-0.8.28-vector-compatibility-open-policy.md));
  semantic extractor/consolidator subprocesses are separate.
- **Runtime device policy (Slice 70):** `FATHOMDB_EMBED_DEVICE` (and
  `FATHOMDB_RERANK_DEVICE`) accepts unset/`auto` (automatic CUDA with fallback
  to CPU on unavailable/incompatible evidence), `cpu` (strictly no CUDA calls),
  or forced `cuda:N` (strictly fails open with `EmbedDevicePolicy` /
  `RerankerDevicePolicy`, never silently falling back to CPU).
- **CUDA library check & compute floor:** Driver/cuBLAS/cuRAND major-version
  validation and minimum compute capability (`7.5` x86_64, `8.7` Jetson) run
  before device use; refused libraries fail with typed CUDA/open diagnostics.
- **Vector verification open errors:** Numerical mismatch against stored vectors
  refuses open with `VectorEquivalenceMismatch` (no attached engine). Inability
  to verify fails with `VectorVerification` carrying `probe_ordinal`
  (zero-based), `cause_code`, `cause_message`, `provider_kind`, and optional
  `provider_error`. Persisted TC-68 markers allow cached acceptance across
  restarts (not a fresh process re-check). Explicit subsequent `None`-provider
  open permits text-only access on admissible stores.
- **TC-5 benchmark-only boundary:** Benchmark-only controls are excluded from
  shipped SDKs; `test-hooks` never ships in published wheels or packages.

## 4. `OpenReport`, `visibility_state` & `release_models`

- **`OpenReport`:** Returned alongside `Engine` (and accessible via
  `engine.open_report`). Carries schema version before/after, migration step
  records (fresh bootstrap steps or empty on reopen), embedder warmup timing,
  startup events, stop-word hash, visible CUDA device inventory, and declared
  capability flags (including `capabilities` metadata).
- **`read.visibility_state` (`EP-01`):** Pure read returning current
  `VisibilityState { database_id, generation, nonce, canonical_write_boundary, projection_cursor }`
  from `_fathomdb_read_visibility_state` without scanning canonical tables.
- **`release_models()` (package-level):** Explicitly drops process-cached
  embedder and cross-encoder model weights so host processes can reclaim RAM or
  VRAM when idle; subsequent opens reload models normally.
- **`engine.close()`:** Explicit, idempotent two-phase teardown (cancel queued
  embed calls -> stop/join projection runtime -> drain/join reader pool ->
  uninstall profile callbacks & release primary connection -> release `.lock` ->
  bounded 30 s drain of embed-only workers). Incomplete embed-only drain returns
  `SchedulerError`; a subsequent `close()` succeeds once workers exit.
