---
title: Python SDK Interface (fathomdb)
date: 2026-12-01
target_release: 0.8.34
desc: Public contract of the Python fathomdb package and its Python-specific deltas over shared capability contracts for 0.8.34
blast_radius: src/rust/crates/fathomdb-py/**; src/python/fathomdb/**; src/python/tests/**
status: locked
---

# Python SDK Interface (`fathomdb`)

Authoritative contract for the Python `fathomdb` package (`src/python/fathomdb`
and the PyO3 native extension `fathomdb._fathomdb` from `src/rust/crates/fathomdb-py`)
covering all **`58` live governed operations**
([`docs/generated/sdk-operation-map.md`](../../docs/generated/sdk-operation-map.md)).

Shared operation semantics, defaults, validation rules, and error categories are
owned by [`dev/interfaces/contracts/`](README.md):
[open-config](contracts/open-config.md) ·
[write-actuate](contracts/write-actuate.md) ·
[projections](contracts/projections.md) ·
[search-filter](contracts/search-filter.md) ·
[graph-evidence](contracts/graph-evidence.md) ·
[erasure-maintenance](contracts/erasure-maintenance.md) ·
[errors](contracts/errors.md).

## 1. Packaging, default embedder & build-boundary posture

- **Built-in embedder compiled in:** Released Python wheels (`fathomdb`) are
  compiled with `default-embedder` (and `default-reranker`), so
  `Engine.open(path, use_default_embedder=True)` works out of the box without
  rebuilding; `use_default_embedder=False` (default) opens provider-free for
  lexical/graph/operational workloads.
- **No `test-hooks` in shipped wheels:** Dev-only `test-hooks` never ship in
  published `fathomdb` wheels and do not exist in consumer installations.
- **CLI & MCP optional extras:** Standalone binary wheels `fathomdb-cli` and
  `fathomdb-mcp` ship in lockstep; base `fathomdb` exposes optional extras
  `fathomdb[cli]` and `fathomdb[mcp]` while keeping zero `[project.scripts]` on
  base `fathomdb` (`AC-041`).
- **Stub & surface parity pins:** Public types are declared in
  `src/python/fathomdb/_fathomdb.pyi` (SHA-256 pinned in
  `src/python/tests/python_surface_additions.json`), enforced alongside
  `test_slice130_package_boundary.py`, `test_sdk_surface_parity_oracle.py`,
  `test_surface.py`, and `scripts/check-sdk-surface-parity.py`.

## 2. Python runtime & typing conventions

- **Synchronous blocking API & GIL release:** Methods are synchronous and
  release the Python GIL during Rust/SQLite/embedder/reranker work so
  multi-threaded Python callers make concurrent progress against the 8-worker
  reader pool.
- **Context manager & close:** `Engine` supports `with Engine.open(...) as db:`
  (`__enter__` / `__exit__` calls idempotent `close()`). `Engine.path` exposes
  the opened database path string.
- **Data shapes:** Options and requests accept `TypedDict` / `@dataclass` or
  plain dicts matching `snake_case` field names; results return frozen
  `@dataclass` / typed objects or immutable tuples. Keyword-only `limit: int = 10`
  and `search_limit: int = 10` enforce `1..=100` (raising `ValueError` /
  `TypeError` or `InvalidArgumentError` on invalid bounds, never silently
  clamping).
- **Integer & cursor precision:** Python `int` has arbitrary precision; `u64`
  cursors and `i64` inline property integers cross natively as Python `int`
  (while JSON V1 wire objects carry canonical unsigned-decimal strings per
  [`wire.md`](wire.md)).
- **Open & CUDA diagnostics:**
  - `OpenReport` exposes `` `visible_cuda_devices: tuple[CudaVisibleDevice, ...]` ``
    (immutable tuple of process-visible CUDA devices).
  - Forced CUDA is an open error, never a CPU report.
  - `Engine.open(path, *, use_default_embedder=False, create_if_missing=True, migrate=False, migrate_backup_dir=None, config=None, ...)`
    accepts either an `EngineConfig` (with `scope_policy`, `sync_mode`,
    `physical_erasure_policy`, `query_stop_words`, pool/executor settings) or
    per-knob keyword arguments; passing conflicting values fails before open.
- **Namespaces & non-command members:**
  - `engine.read.*`, `engine.graph.*`, `engine.admin.configure(...)` expose the
    canonical `snake_case` governed operations.
  - Non-command helpers: `drain(timeout_s=...)` (seconds float in Python, vs.
    `timeout_ms` in Rust SDK/TS), `enable_telemetry`, `last_telemetry_query_id`,
    `record_feedback`, `counters`, `set_profiling`, `set_slow_threshold_ms`,
    `attach_logging_handler` (binding-owned delivery worker detached before
    native close; see [`bindings.md`](../design/bindings.md)).
  - Package-level helpers: `rerank`, `pack_context`, `encode_round_body`,
    `decode_round_body`, `context_item_from_hit`, `release_models`.

## 3. Python error hierarchy (`49` shared classes + panic)

- Rooted at `EngineError(Exception)` in `src/python/fathomdb/errors.py`. All
  **`49` shared error classes** (`1` base `EngineError` + `48` concrete leaf
  subclasses, matching [`contracts/errors.md`](contracts/errors.md) and
  [`dev/design/errors.md`](../design/errors.md)) live in `fathomdb.errors`;
  package root `src/python/fathomdb/__init__.py` re-exports the `errors`
  submodule plus eight top-level error classes (`DatabaseNotFoundError`,
  `DependencyTraceError`, `EvidenceError`, `FrozenReadError`,
  `GraphExpansionError`, `MaintenanceError`, `PageError`,
  `ScopeViolationError`).
- Typed attributes use `snake_case` (for example `CorruptionError.detail`,
  `EmbedderRequiredError.documentation_url`, `ScopeViolationError` /
  `FDB_SCOPE_VIOLATION`, `FrozenReadError.reason` / `field_path`,
  `VectorVerificationError.probe_ordinal` / `cause_code` / `provider_kind` /
  `provider_error`).
- Host type/value errors before FFI may raise `TypeError` or `ValueError`;
  embedded NUL bytes (`\0`) in caller strings (except `source_id`) raise
  `WriteValidationError`. Unexpected Rust FFI panics surface as PyO3
  `PanicException`.

## 4. Non-presence

- No `recover`, `restore`, `repair`, `fix`, or `rebuild` symbols anywhere in
  `fathomdb` (`recovery_denylist`).
- No raw SQL execution, no custom Python numerical embedder callback injection,
  no automatic schema migration on default `Engine.open` (opt-in only via
  `migrate=True` + explicit `migrate_backup_dir`, § 2), and no `test-hooks` symbols.
