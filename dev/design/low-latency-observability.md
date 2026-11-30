---
title: Low-Latency Observability Design Note
status: PROPOSED
date: 2026-11-29
target_release: TBD (dedicated D8/D9 focus release; needs discussion before planning)
owner: dev/design/low-latency-observability.md
desc: Architecture, zero-overhead hot-path guardrails, Rust/SQLite instrumentation primitives, and FathomDB-specific high-signal metrics for a dedicated low-latency observability, error ergonomics, and SDK polish release.
---

# Low-Latency Observability Design Note

**Status:** `PROPOSED` — durable design note placed on the roadmap under **Needs discussion before planning** for a dedicated focused release covering Observability, Error Ergonomics, and SDK Polish (Domains 8 and 9 of the production readiness rubric).

**Relationship to Existing Authority:** Extends the `0.6.0` observability boundaries in `dev/design/lifecycle.md` (response-cycle phases, structured host-routed diagnostics, and pull/opt-in telemetry) without altering locked `REQ-001..REQ-007` or `AC-001..AC-009` contracts. Incorporates the Python non-blocking logger delivery model from `dev/adr/ADR-0.8.27-python-subscriber-delivery.md` and the deferred `QueryTrace` stage timings (`Q3`) noted in `fathomdb-engine/src/search_types.rs`.

---

## 1. Design Goal & Core Constraint

Embedded databases share the host application's process, CPU cache, allocator, and tail-latency budget. Heavyweight telemetry (unconditional `Instant::now()` calls, per-query string formatting, synchronous log callbacks, global mutexes, or mandatory OTel exporters) turns observability into a p99 latency regression.

**Prime Invariant:** Observability in FathomDB MUST be **structurally zero-overhead when disabled** and **strictly bounded when enabled**, verified by matched before/after latency gates (`AC-072`, `AC-076`, `SCALE-02`) before any release candidate is accepted.

---

## 2. Ecosystem Primitives vs. "Plugins"

There is no SQLite "observability plugin" suited for an embedded Rust retrieval engine. The right stack combines native Rust primitives, existing SQLite C hooks, and optional host-integrated exporters:

| Layer | Recommended Primitive | Hot-Path Cost When Off | Role in FathomDB |
| :--- | :--- | :--- | :--- |
| **Always-on counters** | `std::sync::atomic::AtomicU64` (`Ordering::Relaxed`) | ~1 ns (cache-line local) | Core counts (`queries`, `writes`, `errors_by_code`, degradations, fallbacks, rejections, checkpoint busy counts). |
| **Bounded latency histograms** | Lock-free fixed power-of-2 microsecond bucket array (or opt-in `hdrhistogram`) | 0 ns when disabled; ~5–15 ns when sampled/enabled | Compact p50/p95/p99 distributions for write commits, embedder queue wait, and reader pool wait without unbounded memory. |
| **Structured spans & logs** | Rust `tracing` crate (already used in `fathomdb-mcp`) with static callsite interest caching | ~1–2 ns branch when no subscriber attached | Optional structured spans inside `fathomdb-engine` / `fathomdb-sdk` / `fathomdb-cli`; host apps bridge to `tracing-opentelemetry` or `tracing-subscriber` out-of-band. |
| **Metrics export bridge** | Optional Cargo feature bridging pull snapshots to `metrics` facade / Prometheus / OTel | 0 bytes / 0 cycles unless feature enabled | Keeps core `fathomdb-engine` free of network/exporter dependencies (`AC-037` zero-egress invariant preserved). |
| **SQLite statement profiling** | `sqlite3_trace_v2` / `Subscriber::on_profile` & `on_slow_statement` (already wired) | 0 ns (callback unregistered until `set_profiling(true)`) | Deep per-statement SQL diagnostics on demand only; never registered by default. |
| **Push event delivery** | Bounded non-blocking `mpsc::sync_channel` (`try_send` drop-on-full + `dropped_events` counter) | 0 ns when no subscriber attached | Extends the 4,096-slot non-blocking adapter proven in `fathomdb-py/src/logging_subscriber.rs` across Rust, Python, and TypeScript so slow sinks can never back-pressure readers or the single writer. |

---

## 3. Six Hot-Path Latency Guardrails

Every observability change in the dedicated release MUST satisfy all six engineering guardrails:

1. **No unconditional clock reads on ordinary queries:** Never invoke `Instant::now()` on the search/read hot path unless `explain = true`, `profiling_enabled.load(Relaxed)` is `true`, or deterministic sampling (`query_seq % sample_rate == 0`) triggers.
2. **Zero hot-path heap allocations or string formatting:** Never construct `String`, `format!(...)`, `Vec`, or `HashMap` entries on normal execution paths. Index counters by fixed enum discriminants (`ErrorKind`, `ArmKind`, `DegradationCode`) backed by fixed-size `[AtomicU64; N]` arrays; materialize maps/names only when a caller pulls a snapshot.
3. **Pull-first snapshot architecture:** `Engine::metrics_snapshot()` (and existing `Engine::counters()`) reads `Relaxed` atomics plus cheap on-demand SQLite PRAGMAs (`page_count`, `freelist_count`, WAL file stat) strictly when the operator polls — costing **0 ns** during application queries and guaranteeing identical structure across Rust, Python, and TypeScript.
4. **Drop-on-full push channels (never block engine threads):** Slow-statement alerts, stress-failure callbacks, and subscriber events MUST use bounded non-blocking queues (`try_send`) with an explicit `dropped_events` counter and re-entry refusal (preventing subscriber callbacks from deadlocking by re-entering the `Engine`).
5. **Compile-time / opt-in exporter isolation:** Zero OTel/Prometheus/HTTP SDK dependencies in default builds; any exporter integration lives behind an opt-in Cargo feature or host-side adapter so FathomDB's no-listen (`AC-036`) and no-egress (`AC-037`) security invariants remain intact.
6. **Matched latency regression gate:** Qualification requires paired before/after benchmarks on `AC-072`, `AC-076`, and `SCALE-02`:
   - Observability **off** (default): **0% measurable p50/p99 regression** (within noise floor).
   - Observability **on** (counters + sampling/subscriber active): **< 2% p99 overhead ceiling** on interactive queries.

---

## 4. Most Meaningful Observability Signals for FathomDB

Metrics are prioritized around FathomDB's actual operational failure modes and latency drivers rather than generic SQL boilerplate:

### 4.1 Hybrid Retrieval Stage Breakdown (Opt-in via `explain = true` or Slow-Query Sample)

Populate the deferred `timings_ms` leaf in `QueryTrace` (`fathomdb-engine/src/search_types.rs`) and surface `GraphFrontierStats` on `Explanation`:

- `embed_wait_ms` & `embed_compute_ms` — separates embedder queue contention from inference time.
- `fts_node_ms` & `fts_edge_ms` — exposes lexical rank-stream vs. full-sort fallback regressions.
- `vec_phase1_bit_ms` & `vec_phase2_f32_ms` — tracks `vec0` O(N) linear-scan scaling as corpus grows.
- `graph_arm_ms` / `graph_expand_ms` + `GraphFrontierStats` (seeds, hops reached, edges visited, work units consumed, cap hit).
- `fusion_ms` & `rerank_ms` — isolates RRF and cross-encoder TinyBERT cost.
- `total_tx_ms` & `snapshot_wait_ms` — measures reader-pool handoff and SQLite snapshot duration.

### 4.2 Retrieval Quality & Silent Degradation Counters (Always-On `Relaxed` Atomics)

- `degradations_by_reason` (`EmbedderAbsent`, `EmbedderTimeout`, `EmbedderOverloaded`, `VectorEligibilityDegraded`) — catches silent degradation from hybrid to text-only before users notice recall drops.
- `soft_fallback_count` & `rerank_fallback_count` — tracks fallback frequency in production.
- `frozen_read_state_drifted_count` — quantifies write contention invalidating frozen read/pagination tokens.

### 4.3 Async Projection Lag & Dispatch Backpressure (Always-On Atomics + Pull Gauge)

- `projection_lag_rows` (`write_cursor - projection_cursor`) — direct measure of vector freshness lag.
- `projection_queue_depth` & `projection_commit_failures` — detects projection worker stalls or `SQLITE_BUSY` retries.
- `embed_dispatch_queue_depth`, `embed_dispatch_wait_ms` (bucketed histogram), and `overloaded_rejections` — detects embedder pool saturation.

### 4.4 Storage, WAL & Disk Reclamation Health (On-Demand Pull Gauge)

- `db_bytes`, `wal_bytes`, `page_count`, `freelist_count`, and derived `fragmentation_ratio` — early warning for WAL checkpoint starvation and churn bloat.
- `wal_checkpoint_busy_count` — detects reader pinning blocking checkpoints or erasures.
- `incremental_vacuum_pages_reclaimed` — verifies online compaction effectiveness (`PR-05`).

### 4.5 Write, Concurrency & Error Semantics (Always-On Atomics + SDK Parity)

- `write_commit_ms` (bucketed histogram) & `writer_lock_wait_ms` — surfaces single-writer saturation.
- `reader_pool_busy_count` — detects exhaustion of the 8-worker reader pool.
- **`errors_by_code` full 3-SDK parity:** Restore `errors_by_code` in Python (`fathomdb-py`) and TypeScript (`fathomdb-napi`) `CounterSnapshot` bindings so all three SDKs match Rust.
- **Error ergonomics companion items (bundled in the same D8/D9 release):**
  - Programmatic `Error::is_retryable()` / `Error::category()` (`Transient`, `Caller`, `Capacity`, `Fatal`) across Rust SDK, Python, and TypeScript.
  - Structured field/constraint diagnostics on `WriteValidationError` (replacing the current message-less unit variant while respecting foreign-cause sanitization).

### 4.6 Embedded Model & GPU Lifecycle (State Gauges + Counters)

- Active runtime device per model (`mean`, `cls`, `reranker`: `cpu` | `cuda:N` | `unloaded`).
- `models_loaded` bitmap and `release_models_calls` / `release_models_busy_rejections`.
- `tegra_pool_used_bytes` / `tegra_pool_reserved_bytes`, `cuda_pool_exhausted_count`, and `cuda_context_lost_count` — critical for Jetson Orin and shared-GPU hosts.

### 4.7 Physical Erasure & Governance Hygiene (Counters + Pull Gauge)

- `owed_physical_erasures_count` (closures, root debt, FTS sanitation debt, pending telemetry redactions).
- `erasure_incomplete_count` (broken down by stage: `wal_checkpoint` vs. `telemetry_redaction`).
- `actuation_idempotent_replay_count` — tracks retry/idempotency behavior under caller restarts.

---

## 5. Open Questions to Resolve Before Planning the Dedicated Release

1. **Release placement:** Target a dedicated post-benchmark micro release (e.g., `0.8.38`) or bundle as the final pre-`1.0` polish release (`0.9.0`) alongside `QW-01..QW-05` SDK ergonomics (`py.typed`, Python `Engine` context manager, TypeScript `Symbol.asyncDispose`)?
2. **Histogram representation:** Ship a zero-dependency fixed power-of-2 microsecond bucket array (e.g., 24 buckets covering `< 50 us` to `> 60 s`) in `fathomdb-engine`, or depend on `hdrhistogram`? *(Recommendation: fixed 24-bucket `[AtomicU64; 24]` array — zero extra dependencies, lock-free, ~192 bytes per metric, trivially serializable across Rust/Python/TypeScript.)*
3. **Public `tracing` feature flag:** Enable `tracing` instrumentation in `fathomdb-engine` by default (relying on `tracing`'s static no-subscriber fast path) or gate behind an opt-in Cargo feature (`tracing-spans`)? *(Recommendation: measure both under `AC-072`/`SCALE-02`; default-on only if proven `0%` regression when unsubscribed.)*
4. **`WriteValidationError` wire compatibility:** Confirm whether adding optional `field: Option<&'static str>` / `reason: &'static str` (static strings only, zero user-data echo) satisfies both sanitization (`dev/design/errors.md`) and cross-SDK error contract rules.
