---
title: TypeScript SDK Interface (fathomdb)
date: 2026-12-01
target_release: 0.8.34
desc: Public contract of the TypeScript/Node fathomdb package and its TypeScript-specific deltas over shared capability contracts for 0.8.34
blast_radius: src/rust/crates/fathomdb-napi/**; src/ts/src/**; src/ts/tests/**
status: locked
---

# TypeScript SDK Interface (`fathomdb`)

Authoritative contract for the TypeScript / Node.js `fathomdb` package
(`src/ts/src/` + napi-rs native addon `src/rust/crates/fathomdb-napi`) covering
all **`60` live governed operations**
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

- **Built-in embedder compiled in:** Released Node.js platform packages
  (`fathomdb-<platform>`) are compiled with `default-embedder` (and
  `default-reranker`), so `Engine.open(path, { useDefaultEmbedder: true })`
  works without rebuilding; `useDefaultEmbedder: false` (default) opens
  provider-free.
- **No `test-hooks` in shipped packages:** Dev-only `test-hooks` never ship in
  published npm tarballs and do not exist in installed packages.
- **Platform package resolution:** Main package `fathomdb` resolves the matching
  optional platform package (`fathomdb-linux-x64-gnu`, `fathomdb-linux-arm64-gnu`,
  `fathomdb-darwin-x64`, `fathomdb-darwin-arm64`, `fathomdb-win32-x64-msvc`);
  unsupported hosts throw `UnsupportedPlatformError`.
- **Parity pins:** `src/ts/tests/sdk-surface-parity.test.ts` (`60/60` governed
  ops, `ENGINE_NON_COMMAND`, `PACKAGE_NON_COMMAND`), `src/ts/tests/surface.test.ts`,
  and `scripts/check-sdk-surface-parity.py` enforce exact contract parity.

## 2. TypeScript runtime & typing conventions

- **Async Promise API:** I/O and engine operations return `Promise<T>`, running
  Rust/SQLite/embedder work off the Node.js event loop via napi-rs async tasks.
- **`camelCase` spelling:** All methods, option keys, and DTO fields use
  `camelCase` (for example `writeWithOptions`, `freezeReadContext`,
  `searchTextOnly`, `searchProjectedText`, `searchWithEvidence`,
  `resolveEvidenceMany`, `resolveGraphEvidence`, `scopePolicy`, `syncMode`,
  `createIfMissing`, `completedPendingErasure`).
- **Immutable config & readonly shapes:** `Engine.open` clones and deeply
  freezes the supplied `EngineConfig` so caller alias mutation cannot alter
  `engine.config`.
- **64-bit integer safety (`bigint` & canonical decimal strings):**
  - Inline typed `properties` integers outside IEEE-754 safe integer range
    (`±(2^53 - 1)`) parse losslessly into `bigint`.
  - V1 wire `u64` fields (`maxWorkUnits`, `workUnits`, `writeCursor`,
    `asOfWriteCursor`) use canonical unsigned base-10 decimal strings;
    `asOfEpochMs` validates `Number.isSafeInteger`.
  - Day-2 maintenance report counters (`BackupReport.bytes`,
    `CompactReport.{pageCountBefore, pageCountAfter, freelistBefore, freelistAfter, pagesReclaimed}`)
    are IEEE-754 `number` values (exact up to `Number.MAX_SAFE_INTEGER = 2^53 - 1`).
- **Open & CUDA diagnostics:**
  - `OpenReport` exposes `` `visibleCudaDevices: readonly CudaVisibleDevice[]` ``.
  - Forced CUDA is an open rejection, never a CPU report.
  - `Engine.open(path, options?)` accepts `{ useDefaultEmbedder?, createIfMissing?, migrate?, migrateBackupDir?, engineConfig?, scopePolicy? }` (`syncMode: "normal" | "full"`, default `"normal"`).
- **Namespaces & non-command members:**
  - `engine.read.*`, `engine.graph.*`, `engine.admin.configure(...)` expose the
    `camelCase` governed operations.
  - Non-command helpers: `drain(timeoutMs?)`, `enableTelemetry`,
    `lastTelemetryQueryId`, `recordFeedback`, `counters`, `setProfiling`,
    `setSlowThresholdMs`, `attachSubscriber` (plus internal `_native` / `map*`
    helpers excluded from Rust SDK).
  - Package-level helpers: `rerank`, `packContext`, `encodeRoundBody`,
    `decodeRoundBody`, `contextItemFromHit`, `releaseModels`.

## 3. TypeScript error hierarchy (`49` shared classes + panic)

- Rooted at `FathomDbError extends Error` in `src/ts/src/errors.ts` and
  re-exported from `src/ts/src/index.ts`.
- Exposes all **`49` shared error classes** (`1` base `FathomDbError` + `48`
  concrete leaf subclasses, matching [`contracts/errors.md`](contracts/errors.md)
  and [`dev/design/errors.md`](../design/errors.md)).
- Every instance carries a stable `code: string` (`FDB_*` or `CODE_*`) and
  typed `camelCase` attributes (for example `EmbedderRequiredError.documentationUrl`,
  `ScopeViolationError` / `FDB_SCOPE_VIOLATION`, `FrozenReadError.reason` /
  `fieldPath`, `CorruptionError.detail`).
- Host type/range errors before FFI may reject/throw `TypeError` or
  `RangeError`; embedded NUL (`\0`) or lone UTF-16 surrogates in caller strings
  (except `sourceId`) reject with `WriteValidationError`. Native panics reject
  with `FathomDbPanicError`.

## 4. Non-presence

- No `recover`, `restore`, `repair`, `fix`, or `rebuild` symbols anywhere in
  the exported TypeScript surface (`recovery_denylist`).
- No raw SQL execution, no custom JS numerical embedder callback injection, no
  automatic schema migration on default `Engine.open` (opt-in only via
  `migrate: true` + explicit `migrateBackupDir`, § 2), and no `test-hooks` symbols.
