# TypeScript API

Package: `fathomdb`. Authoritative spec:
[`dev/interfaces/typescript.md`](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/dev/interfaces/typescript.md).

> **Release 0.8.34, pre-1.0 beta (publication pending; newest published release: `0.8.32`).**

The TypeScript, Python, and Rust SDKs share the governed operation surface
and error categories. Language calling conventions differ. See
[SDK parity](../positions/sdk-parity.md).

Governed Engine operations are Promise-returning. Process-start runtime
configuration and instrumentation snapshots/setters are synchronous. The TS↔Python parity
matrix is in [`dev/notes/12-TX-parity-matrix.md`](https://github.com/fathomadb/fathomdb/blob/main/dev/notes/12-TX-parity-matrix.md).

## Representative top-level imports

The package exports the core symbols below plus the versioned 0.8.25 carrier
families summarized in [0.8.25 data-plane additions](#0825-data-plane-additions).

```ts
import {
  Engine,
  MigrationError,
  ScopePolicy,
  ScopeViolationError,
  admin,
  graph,
  read,
  type BackupReport,
  type CompactReport,
  type EngineConfig,
  type EngineOpenOptions,
  type EndpointValidationMode,
  type WriteOptions,
  type WriteReceipt,
  type EraseReport,
  type IdSpace,
  type SearchHit,
  type SearchResult,
  type SearchFilter,
  type Filter,
  type SoftFallback,
  type SoftFallbackBranch,
  type CounterSnapshot,
  type DenseReadiness,
  type ProjectionSpec,
  type ProjectionDelta,
  type ProjectionRole,
  type ProjectionRuntimeStatus,
  type ProjectionRuntimeStatusEntry,
  type ProjectionRuntimeUnavailabilityReason,
  type ProjectionStatusDenseReadiness,
  type SubscriberCallback,
  type AdminConfigureOptions,
  FathomDbError,
  // ...typed classes below the root, see errors reference
} from "fathomdb";
```

## `releaseModels(): Promise<void>`

`import { releaseModels } from "fathomdb"` releases the process module-level CLS
embedder and cross-encoder caches. Await its Promise to observe completed native
teardown. Empty and repeated calls succeed without loading weights or starting
CUDA. Loading, cache waits, inference, or another release rejects immediately
with `OverloadedError`; neither cache changes on refusal. Healthy later calls
reload on demand. Engine-owned Mean providers remain open; terminal CUDA
generation loss still requires process restart. See
[model lifetime and examples](../embedder.md#release-module-models).

## `Engine`

### `Engine.open(path, options?) -> Promise<Engine>`

Open or create a FathomDB database at `path`.

- `path` (`string`).
- `options` (`EngineOpenOptions`):
  - `useDefaultEmbedder` (`boolean`, default `false`) — `true` enables the
    pinned `fathomdb-bge-small-en-v1.5` embedder. First use can download
    weights into `~/.cache/fathomdb/embedders/`. Without an embedder, vector
    writes and `engine.embed` reject with `EmbedderNotConfiguredError`.
    See the [embedder guide](../embedder.md) for runtime policy.
  - `createIfMissing` (`boolean`, default `true`) — `true` creates a fresh
    database when `path` is absent or zero-length; `false` rejects missing or
    zero-length paths with `DatabaseNotFoundError` without creating a file.
  - `migrate` (`boolean`, default `false`) — opt into standing offline
    migration (`37 -> 38 -> 39 -> 40`) before opening an existing non-empty
    Schema 37–39 database (`false` enforces strict `CurrentOnly` Schema 40
    admission).
  - `migrateBackupDir` (`string`) — required explicit backup directory when
    `migrate: true` (must not equal the live database parent directory;
    omitting or passing an empty path rejects before touching the store).
  - `engineConfig` (`EngineConfig`) — engine knobs in camelCase, including
    optional `scopePolicy?: ScopePolicy` (defaults to `ScopePolicy.unscoped()`
    for single-scope/single-agent databases) and optional
    `syncMode?: "normal" | "full"` (defaults to `"normal"` / `PRAGMA
    synchronous = NORMAL` checkpoint-bounded atomic prefix recovery; opt-in
    `"full"` sets `PRAGMA synchronous = FULL` per-commit WAL `fsync` on both
    writer and projection/runtime connections; invalid values reject with
    `TypeError` before touching any database or lock file). See
    [config](config.md).
  - `scopePolicy` (`ScopePolicy`) — top-level shorthand for
    `engineConfig.scopePolicy` (mutually exclusive with `engineConfig.scopePolicy`;
    passing both throws `TypeError`).

Rejects with a `FathomDbError` subclass on failure:
`DatabaseLockedError`, `DatabaseNotFoundError`, `CorruptionError`,
`IncompatibleSchemaVersionError`, `MigrationError`,
`EmbedderIdentityMismatchError`, `EmbedderDimensionMismatchError`.
See [errors](errors.md).

The structured open report is available after open via
`engine.openReport()` (below).

### `engine.openReport() -> OpenReport`

The structured open report defined in `dev/design/engine.md`:
`schemaVersionBefore`, `schemaVersionAfter`, `migrationSteps`,
embedder identity confirmation, open-stage data, `stopWordsSha256`,
capability booleans (`rerankerCompiled`, `cudaCompiled`, `rerankAvailable`),
and the embedder telemetry fields (`embedderDownloadMs`, `embedderEvents`,
`embedderMeanCenteringRequired`, `embedderMeanVecPinned`).

Numerical mismatch or inability to verify fails open without an Engine; there
is no dense-disabled report mode. See [compatibility errors](errors.md) and
[provider verification](../embedder.md#cross-backend-discipline).

### `engine.write(batch?) -> Promise<WriteReceipt>`

Enqueue a batch of canonical rows.

- `batch` (`unknown[]`) — non-empty array of caller-shaped canonical or
  operational rows. Passing `undefined` or an empty array (`[]`) rejects with
  `WriteValidationError`.

Every **node** item accepts these keys:

| Key | Type | Required | Meaning |
| --- | ---- | -------- | ------- |
| `kind` | `string` | **yes** | record kind |
| `body` | `string` | **yes** | record body |
| `sourceId` / `source_id` | `string` | **yes** | provenance — see below |
| `logicalId` | `string` | no | governed cross-re-ingestion identity |
| `state` | `string` | no | create-time existence state: `"active"` (default) or `"pending"` |
| `reason` | `string` | no | advisory cause for `state`; stored verbatim, never interpreted |
| `validFrom` / `valid_from` | `number` | no | world-time window, INCLUSIVE lower bound, epoch **seconds** UTC |
| `validUntil` / `valid_until` | `number` | no | world-time window, EXCLUSIVE upper bound, epoch **seconds** UTC |
| `properties` | `Record<string, unknown>` | no | optional inline JSON object of structured properties outside `body` |

An **edge** item takes `kind`, `from`, `to`, the same mandatory
`sourceId`, an optional `logicalId`, optional inline `properties`
(`Record<string, unknown> | null`), and the temporal pair
`tValid` / `tInvalid` (`number | null`, epoch **seconds** UTC; `null`
means "still valid"). Both camelCase and snake_case spellings are
accepted for every dual-spelled key (camelCase is consulted first).

**`sourceId` is MANDATORY (0.8.20).** `eraseSource` addresses rows *by*
`sourceId`, so a row written without one is reachable by no erasure
call. A missing, empty, whitespace-only or **reserved** (`_`-prefixed)
value rejects with `WriteValidationError`. Treat it as a public
identifier: use an opaque document or tenant id, never personal data —
see [Erasure](../operations/erasure.md).

**`logicalId`** — supplying it makes the write a transaction-time
**supersession** of the prior active version of that `logicalId` (the
prior version is tombstoned and the new one becomes active —
invalidate-not-delete). Active-row identity is scoped to `logicalId`
alone, so re-ingesting the same `logicalId` with a different `kind`
supersedes (it does not create a second active row). Omitting it is a
plain insert with a NULL `logicalId` that never collides with other
NULLs.

**Validity window** — half-open `[validFrom, validUntil)`. Omitting both
binds NULL/NULL (unbounded, the pre-0.8.20 default). Both bounds present
with `validFrom >= validUntil` is unsatisfiable and rejects with
`WriteValidationError`; validation runs before any insert, so the whole
batch is rejected. A one-sided window is never refused. A non-integral
bound rejects with `WriteValidationError` and is never truncated.

```ts
const receipt = await engine.write([
  { kind: "note", body: "hello", sourceId: "doc-42" },
  { kind: "note", body: "governed", sourceId: "doc-42", logicalId: "note:hello" },
  { kind: "entity", body: "Acme Corp", sourceId: "doc-42", logicalId: "acme" },
  { kind: "mentions", from: "note:hello", to: "acme", sourceId: "doc-42",
    tValid: 1_546_300_800, tInvalid: null },
]);
```

- Atomicity and endpoint integrity: a batch executes in a single SQLite
  transaction even when items carry distinct `sourceId` values. Every edge in
  the batch (including edges superseded later in the same batch) must reference
  active, non-superseded endpoint nodes (`state === "active"` and
  `superseded_at IS NULL`); same-batch forward references and active self-loops
  are valid. Missing, superseded-only, `pending`, or `deleted` endpoints reject
  with `WriteValidationError` and roll back the entire batch atomically.
- Returns: `WriteReceipt { cursor, rowCursors, danglingEdgeEndpoints }` —
  `cursor` is the batch high-water `write_cursor`; `rowCursors` are the
  per-row `write_cursor`s, 1:1 with the input batch order;
  `danglingEdgeEndpoints` is `0` on every committed strict batch — see
  [`WriteReceipt`](#writereceipt).

### `engine.writeWithOptions(batch?, options?) -> Promise<WriteReceipt>`

Write a batch under explicit `WriteOptions` (`0.8.32`):

- `options` (`WriteOptions`, optional) — omitted `options` or
  `{ endpointValidation: "strict" }` enforces strict active-endpoint validation
  identical to `engine.write`. Non-object `options` or invalid/non-string
  `endpointValidation` values reject with `TypeError`.
- Opting into `{ endpointValidation: "bulk_non_strict" }` admits out-of-order
  same-scope edges and reports the exact unresolved endpoint count across
  surviving active edges written by the batch in
  `WriteReceipt.danglingEdgeEndpoints` (`0`, `1`, or `2` per edge; `0` for
  node-only batches). Subsequent same-scope batches supplying the missing nodes
  resolve traversal automatically without rewriting edges.
- Cross-scope active endpoints and read-only `ScopePolicy` handles still roll
  back atomically with `ScopeViolationError` (`code = "FDB_SCOPE_VIOLATION"`),
  and all other batch invariants remain strict. Verify post-import completeness
  read-only with `fathomdb doctor data-plane-integrity --check edge_endpoint_integrity`
  or `fathomdb doctor check-integrity`.

### `engine.search(query, filter?, rerankDepth?, useGraphArm?, alpha?, poolN?, explain?, options?) -> Promise<SearchResult>`

Run hybrid retrieval, ranked by **G9 RRF fusion**, with optional
cross-encoder reranking (0.8.1 R1) and optional graph-BFS third arm (0.8.1 R3).

- `query` (`string`).
- `filter` ([`SearchFilter`](#searchfilter) | `Filter`, optional) — closed
  metadata filter. `Filter` accepts the unified metadata terms and lowers to
  `SearchFilter`; a `json` term throws `InvalidFilterError` because search must
  not apply a JSON predicate after vector candidate selection. Omitted (or
  all-`undefined`) is the unfiltered path.
- `rerankDepth` (`number`, optional, default `undefined`/`0`) — 0.8.1 R1 opt-in.
  `0` or omitted uses the identity / soft-fallback path: byte-identical to the
  pre-0.8.1 fused order. `N > 0` applies a cross-encoder (TinyBERT-L-2,
  ≈4 MB; latency depends on the selected CPU/CUDA runtime and workload) over
  the top-N fused hits with score-blend
  (α=0.3 × CE + 0.7 × RRF-norm). Must be a non-negative integer; negative
  values throw `RangeError`, non-integer values throw `TypeError`. In the
  default build (no `default-reranker` feature), depth > 0 returns the identity
  order (model absent → soft-fallback).
- `useGraphArm` (`boolean`, optional, default `undefined`/`false`) — opt-in
  graph-BFS third RRF arm (`RRF_WEIGHT_GRAPH = 1.0`, depth ≤ 3, cap 50) over
  active, temporally valid canonical edges. Depth-0 seed selection is controlled
  by `options.graphSeed` (`"graph_fts"` default, `"fused_top_k"`, or `"both"`).
  Omitted or `false` produces byte-identical two-arm results with zero added
  graph SQL. Non-boolean values throw `TypeError`.
- `alpha` (`number`, optional, default `undefined`/`0.3`) — 0.8.5 (EXP-0)
  CE-blend weight, clamped to `[0, 1]` in the engine. Omitted ⇒ `0.3`, the
  **C6 factoid-guard** default. Non-finite values throw `RangeError`. Effective
  only when `rerankDepth > 0` and the CE model is loaded.
- `poolN` (`number`, optional, default `undefined`/`rerankDepth`) — 0.8.5 (EXP-0)
  reranked-pool size, clamped to the hit count. Omitted ⇒ `rerankDepth`. Note
  `rerankDepth === 0` is still the identity gate, so `rerankDepth: 0, poolN: 10`
  does **not** rerank. Must be a non-negative integer (`RangeError` otherwise).
- `options` (`SearchOptions`, optional) — carries `ReadView` fields,
  `limit` (`1..=100`, default `10`), `snippet`, opt-in `hints` (`boolean`,
  default `false`; populates `SearchResult.hints` without altering rankings),
  and opt-in graph-arm seeding controls `graphSeed` (`"graph_fts"` default |
  `"fused_top_k"` | `"both"`), `graphSeedK` (`1..=100`, default `10`),
  `graphEdgeKinds` (`readonly string[]`), and `graphEdgePredicates`
  (`readonly PropertyPredicate[]`, at most `32`, implicit `AND`). The same
  graph-arm fields and `hints` are accepted on `FrozenSearchOptions` and
  `EvidenceSearchRequestV1`, and are excluded from `TextSearchOptions`
  (`searchTextOnly`). When explanation or evidence is
  requested, `PerHitExplain` reports `graphSeedSource`, `graphHopDepth`, and
  `vectorCosine` (`number | null` in `[-1.0, 1.0]` when `vectorRank !== null`,
  `null` otherwise or for zero-norm vectors), and
  `EvidenceGraphOriginV1` reports `seedSource`. Validity, dependency and
  mandatory edge-expiry restrictions remain; incomplete historical dense
  coverage uses lexical fallback.
- Resolves to a `SearchResult` whose `results` is a `SearchHit[]`; each
  [`SearchHit`](#searchhit) carries the matched record's `id`, `kind`, `body`,
  optional inline `properties`, the **RRF-fused** `score`, the `branch` that
  produced it (`"graph_arm"` for nodes surfaced only via graph traversal), and
  `ceScore` (the per-candidate CE score for in-pool reranked hits, `null`
  otherwise). When `options.hints` is `true`, `SearchResult.hints` carries
  `Hint[]`.

> **Ranking is RRF (behavior-compat event).** Results are ordered by Reciprocal
> Rank Fusion (`Σ w/(30 + rank)`, text weight 3, vector weight 1) of the vector and text branches — the
> deliberate, documented 0.8.0 ranking change; pre-0.8.0 union-dedup ordering is
> not retained. See [hybrid search guide](../guides/hybrid-search-filtering.md).

### `engine.searchTextOnly(query, options?): Promise<SearchResult>`

Run direct FTS retrieval without embedding, vector retrieval, CE reranking, or
graph expansion. Matching node- and edge-body candidates are deterministically
body-deduplicated and ranked before `options.limit` is applied. The node
candidate input is fixed at 100, so for the same immutable selection, query, filter,
and effective validity time, a smaller accepted limit returns the ordered prefix
of a larger one. Compare `validAsOf` calls only at the same explicit instant;
an omitted `validAsOf` resolves per call. This guarantee does not extend to
hybrid `engine.search`.

`options` is `TextSearchOptions`: it combines ReadView fields, `limit` and
`filter?: SearchFilter`. Existing view/limit calls remain valid. Predicates apply to snapshot-local node/edge body
FTS before candidate caps, deduplication, ranking and limit. Attributes are
node-scoped ordered AND equality over declared filterable projections. Kind/
source type and available attributes work without a provider. Status/time require
existing vector metadata: projected status is the empty-string sentinel and
`created_after` / `createdAfter` is inclusive projection time. Missing metadata
does not match. This is body FTS, with no vector, reranker or graph work. See
[filter guide](../guides/hybrid-search-filtering.md).

### `engine.searchProjectedText(query, name, filter?, options?): Promise<SearchResult>`

Search exactly one declared `SEARCHABLE` property-FTS projection. The final
`SearchOptions` accepts `limit` with the same default and validation as
`engine.search`; metadata and validity filters are applied before retained hits
consume that result budget.

### `engine.embed(text) -> Promise<number[]>`

Embed `text` with the engine's pinned default embedder
(`fathomdb-bge-small-en-v1.5`) and return the raw vector. Read-path
primitive for callers that need vectors under the engine's **own**
embedder identity (e.g. coverage-index clustering) rather than a
parallel, possibly-divergent embedder. Rejects with
`EmbedderNotConfiguredError` if the engine was opened without an
embedder (`useDefaultEmbedder: false`). Mirror of the Python
`engine.embed(text)` (0.8.6 Slice 10 brought it to Py↔TS parity).

### `engine.transition(logicalId, toState, reason?) -> Promise<void>`

**0.8.19.** Move a **governed** node between existence states, per the
engine-enforced legal-transition table. `toState` is a
`LifecycleState` (`"pending" | "active" | "deleted" | "purged"`):

| From | To | Effect |
| ---- | -- | ------ |
| `pending` | `active` | promote (clears `reason`) |
| `pending` | `deleted` | **rejected** |
| `active` | `deleted` | soft-delete (sets `reason`) |
| `deleted` | `active` | undelete (clears `reason`) |

`reason` is advisory and never interpreted by the engine. Keys on the
bare `logicalId` — the `logical` (`l:`) id space only; a `content`
(`h:`) or `passage` (`p:`) id throws `NotLifecycleAddressableError`. An
illegal move throws `IllegalTransitionError` carrying `fromState`,
`toState` and `legal`.

### `engine.purge(logicalId: string) -> Promise<void>`

**0.8.19.** Irreversibly hard-erase a governed node across every
row-owned target — all versions, its FTS/vector shadows, and its
touching edges (cascade-removed).

**Deleted-first:** legal only from `"deleted"`, otherwise
`IllegalTransitionError`. **Idempotent:** purging an absent or
already-purged id is a no-op success. A non-`l:` id throws
`NotLifecycleAddressableError`.

`purge` addresses one **governed** node. Under `0.8.32` (`WP-41A`), single-node
`purge` narrows actuation receipt redaction strictly to the purged entity's
revision references so surviving sibling entities sharing the same `sourceId`
bucket retain their idempotent actuation receipts. For anonymous content — rows
written with no `logicalId` — use `eraseSource` below.

### `engine.eraseSource(sourceId: string) -> Promise<EraseReport>`

**0.8.20.** Erase every canonical row carrying `sourceId`, together with its
row-owned projections (FTS5, `vec0`, `search_index_v2`), then finish the erasure
at rest — redact the erased ids from the telemetry sink and truncate the WAL.

The **companion to `purge`, not a duplicate of it.** `purge` addresses a
*governed* node by `logicalId`; `eraseSource` addresses *anonymous* content —
rows written with no `logicalId`, which `purge` cannot reach at all. Together
they make every canonical row erasable from the SDK alone, with no CLI on
`PATH`.

Idempotent: erasing an absent or already-erased source is a zero-count success,
so an interrupted erasure obligation can be retried without a pre-check.

Rejects with `WriteValidationError` for an empty, whitespace-only, or
**reserved** (`_`-prefixed) `sourceId`. The engine's reserved namespace
(`_engine:*` substrate and the `_legacy:pre-0.8.20` migration cohort) is
reachable only through `fathomdb recover --excise-source`. Rejects with
`ErasureIncompleteError` (carrying `stage` and `detail`) rather than reporting
success if the erasure could not be completed at rest.
The same source identity accepted by a write can be erased, including one with
an embedded NUL; the call matches the full identity exactly.

Resolves to an `EraseReport` with `sourceRef`, `nodesExcised`, `edgesExcised`,
`projectionsInvalidated`, and `completedPendingErasure: boolean`. Mirror of the
Python `engine.erase_source(source_id)` (Py↔TS parity).

See [Erasure](../operations/erasure.md) for what this does and does **not**
guarantee, and for the non-PII `sourceId` rule.

### `engine.close() -> Promise<void>`

Release SQLite handles, join the writer thread, drain the scheduler.
Idempotent.

### `engine.drain(timeoutMs) -> Promise<void>`

Block until in-flight writes drain or `timeoutMs` elapses. Argument
unit is **milliseconds** (Python counterpart uses seconds).

### `engine.counters() -> CounterSnapshot`

Synchronous snapshot. See [`CounterSnapshot`](#countersnapshot).

### `engine.setProfiling(enabled: boolean) -> void`

Toggle per-operation profiling.

### `engine.setSlowThresholdMs(value: number) -> void`

Set the slow-query threshold for profiling event emission.

### `engine.attachSubscriber(callback) -> void`

Bind diagnostics to a callback on the JavaScript thread. The callback receives
a tagged `SubscriberEvent`: `event`, `profile`, `slowStatement`, or
`stressFailure`. Diagnostic integer fields and `droppedRecordsTotal` are
decimal strings. Delivery is best-effort with a bounded 4096-record queue;
the cumulative drop count on later records reports overload. Attaching again
replaces the listener; closing the engine detaches it. Synchronous listener
exceptions do not change the engine operation result. An async listener must
handle its own rejected Promise. The binding does not generate heartbeats or
operation IDs.

### Properties

- `engine.config` (`EngineConfig`) — readonly requested configuration captured
  at open; omitted fields remain omitted even when the engine uses defaults.

## 0.8.25 data-plane additions

The additions below are available in the published 0.8.25 npm package. Request
and response objects use `schemaVersion: 1`; new counters, cursors,
generations, and boundaries use canonical unsigned decimal strings rather than
JavaScript numbers.

Set `explain: true` on `searchFrozen`, or `includeExplanation: true` on
`searchWithEvidence`, to receive a validated nonempty correlation identity.
See [Frozen evidence](../guides/frozen-evidence.md) for the grounded retrieval
workflow and retry rules.

### Versioned provenance

A node or edge write may include a closed `provenance` object. TypeScript uses
camel-case fields: `artifactRevisionId`, `sourceVersionId`,
`sourceRevisionId`, `sourceLocator`, and `canonicalSourceHash`.
`sourceLocator` is either whole-body or an exact UTF-8 byte span. Malformed or
unknown fields throw `ProvenanceError` with stable `reason` and `fieldPath`.
Existing writes without the versioned object remain valid.

The exported carrier family is `CanonicalHash`, `WholeBodySourceLocator`,
`Utf8BytesSourceLocator`, `SourceLocator`, `CanonicalWriteProvenanceV1`,
`DerivedWriteProvenanceV1`, and `WriteProvenanceV1`.

### Dependencies, actuation, and closure

| Method | Result | Contract |
| ------ | ------ | -------- |
| `engine.registerSourceDependency(request)` | `Promise<SourceDependencyV1>` | Register or exactly replay one immutable source-to-derived relation. |
| `engine.dependenciesForSource(request)` | `Promise<DependencyListV1>` | Return at most 100 dependencies in stable order. |
| `engine.dependencyForDerived(request)` | `Promise<SourceDependencyV1 \| null>` | Resolve the single source dependency for a derived revision. |
| `engine.actuate(request)` | `Promise<ActuationReceiptV1>` | Atomically apply 1–128 caller-decided operations with idempotent replay. |
| `engine.readDependencyClosure(request)` | `Promise<ClosureStatusV1 \| null>` | Read one Engine-minted closure operation; there is no public list or resume verb. |

Dependency requests use `SourceDependencyRegistrationV1`,
`DependencySourceLookupV1`, and `DependencyDerivedLookupV1`. Actuation uses
`ActuationBatchV1` / `ActuationOperationV1`; its operation set is canonical
node put, derived node put, derived edge put, dependency registration,
lifecycle transition, and (`0.8.32`) `PutLatestState` (`put_latest_state`
checkpoint upsert into a `latest_state` operational collection). Derived edges
require both endpoints in the final active state of the complete batch, even
when their node puts occur later.
Domain refusals are terminal receipts while malformed requests throw
`ActuationError`. Closure reads use `ClosureLookupV1`, `ClosureStatusV1`, and
`ClosureProofV1`.

### Frozen reads, pages, evidence, and trace

| Method | Result | Contract |
| ------ | ------ | -------- |
| `engine.freezeReadContext(context)` | `Promise<FrozenReadContextV1>` | Authenticate a resolved `ReadContextV1` for this database. |
| `engine.searchFrozen(query, context, options?)` | `Promise<SearchResult>` | Search without weakening the frozen validity or eligibility policy. |
| `engine.searchExpandFrozen(query, context, depth, options?)` | `Promise<SearchExpandResult>` | Search and graph-expand in one frozen read context. |
| `engine.searchWithEvidence(request)` | `Promise<EvidenceSearchResultV1>` | Return normal hits plus one positional evidence reference per hit. |
| `engine.resolveEvidence(request)` | `Promise<ResolvedEvidenceV1>` | Resolve exact canonical bytes and the selected UTF-8 span. |
| `engine.resolveGraphEvidence(request)` | `Promise<ResolvedGraphEvidenceV1>` | Resolve an exact target or terminal edge disclosed by frozen graph expansion. |
| `engine.traceDependency(request)` | `Promise<DependencyTraceResultV1>` | Perform a bounded reciprocal dependency trace under a frozen context. |
| `read.canonicalPage(engine, kind, context, page)` | `Promise<PageV1<NodeRecord>>` | Read a stable page of canonical logical nodes. |
| `read.operationalState(engine, collection, recordKey, context?)` | `Promise<OperationalStateRecordV1 \| null>` | Point-read a registered `latest_state` collection. |
| `read.operationalStatePage(engine, collection, context, page)` | `Promise<PageV1<OperationalStateRecordV1>>` | Read a stable operational-state page. |

`PageRequestV1` limits are 1 through 250 and continuations are opaque
`PageCursor` values. Frozen-context failures throw `FrozenReadError`; page,
evidence, and trace failures throw `PageError`, `EvidenceError`, and
`DependencyTraceError`, each with stable `reason` and `fieldPath`.

### Projection generation and constrained graph expansion

- `read.projectionGenerationStatus(engine):
  Promise<ProjectionGenerationStatusV1>` reports the serving projection
  generation and exact readiness without scheduling work.
- `read.mutationProjectionStatus(engine, request):
  Promise<MutationProjectionStatusV1>` reads completion for one pending cursor
  already named by an actuation receipt.
- `graph.expand(engine, request): Promise<GraphExpandResultV1>` accepts query or
  explicit seeds plus current or frozen read-context carriers. It returns
  deterministic ordered seeds and targets, complete work accounting,
  degradation codes, an optional compact explanation, and—when
  `includeEvidence` is true under frozen authority—a positional exact-evidence
  sidecar.

The principal graph carriers are `GraphExpandRequestV1` (including optional
`edgePredicates` and `targetPredicates`, each at most `32` `PropertyPredicate`
entries evaluated strictly against inline `properties`, bitemporal
`[tValid, tInvalid)` edge gating, and optional mutually exclusive
knowledge-time bounds `asOfWriteCursor?: string` — canonical unsigned decimal
`u64` string — and `asOfEpochMs?: number` — safe integer epoch milliseconds),
`GraphExpandResultV1`, `GraphQuerySeedV1`, `GraphExplicitSeedV1`,
`GraphReadContextV1`, `GraphTargetV1` (with `properties` and
`origin.terminalEdgeProperties`), and `GraphExpansionExplanationV1`. Historical
`asOf` expansion composes orthogonally with `ReadView.validAsOf` (`ReadView`
remains world-time-only), resolves `asOfEpochMs` against
`_fathomdb_commit_timestamps_ms_idx` (cursor `"0"` returns empty query seeds
and `GraphExpansionError("graph_seed_unavailable")` for explicit seeds),
evaluates declared `filterable` keys inline on superseded revisions, respects
current-state `Engine.transition` and physical erasure / closure barriers, and
supports historical frozen evidence (`artifactLifecycle.superseded === true`
when later superseded). Invalid graph requests throw `GraphExpansionError`
(including reasons `"graph_context_invalid"`, `"graph_edge_predicates_invalid"`,
and `"graph_target_predicates_invalid"`, including explicit `null`, mutual
exclusion, or non-safe integer `asOfEpochMs`); invalid projection-generation
reads throw `ProjectionGenerationError`.

## `admin.configure`

```ts
import { admin } from "fathomdb";

const receipt = await admin.configure(engine, { name: "my-schema", body: schemaJson });
```

`admin.configure(engine: Engine, options: AdminConfigureOptions):
Promise<WriteReceipt>` where `AdminConfigureOptions = { name:
string; body: string }`.

### `admin.configureRuntime(options) -> RuntimeConfiguration`

Select process-wide SQLite startup behavior before the first Engine opens:

```ts
import { admin } from "fathomdb";

const runtime = admin.configureRuntime({ sqliteMode: "performance" });
console.assert(runtime.sqliteMode === "performance");
```

`RuntimeSqliteMode` is `"performance" | "diagnostics"`. With no explicit
call, the first Engine open selects performance. Repeating the effective mode
is idempotent even after Engine open. A conflicting choice or a first request
after SQLite was initialized elsewhere throws `RuntimeConfigurationError`;
changing mode requires a process restart. This synchronous startup control is
not a database permission or a governed application command.

## `read.*` — governed read verbs (including 0.8.22 Slice 22)

```ts
import { read } from "fathomdb";
```

The retrieval verbs below use the engine's **ReaderWorkerPool DEFERRED-tx
snapshot path**, preserving single-writer isolation. `read.projections` and
`read.projectionStatus` are different: they are pure introspection queries
through the ordinarily opened engine and may briefly take its connection lock.
They do not configure, write, or schedule work, but do not promise a separately
opened read-only SQLite mode. Verb names are camelCase in TS but the governed
allowlist names stay dotted snake_case (`read.get_many`).

### `read.get(engine, logicalId: string, view?: ReadView): Promise<NodeRecord | null>`

Point lookup by `logicalId`. By default (`view` omitted), lookups are
active-only (`superseded_at IS NULL`, `state === "active"`), and a missing or
superseded id resolves to `null` — a **normal absence, not a thrown error**.
Pass `{ includeSuperseded: true }` (or other `ReadView` relaxations) to inspect
superseded/historical revisions via indexed `SEARCH`-only SQL lookup (`0.8.32`).

### `read.getMany(engine, logicalIds: string[], view?: ReadView): Promise<(NodeRecord | null)[]>`

Batched point lookup with the same default active-only / optional `view`
semantics (`{ includeSuperseded: true }` uses indexed `SEARCH`-only lookup).
Returns one slot per requested id, **in request order**; a missing/ineligible
id is `null` in its slot (partial, never all-or-nothing). `read.get` delegates
to `read.getMany`.

### `read.collection(engine, collection, options): Promise<OpStoreRow[]>`

Paginated op-store read-back over `operational_mutations` for `collection`,
**`ORDER BY id`**, where `options: ReadCollectionOptions = { afterId?: number;
limit: number }`. `limit` is **mandatory** (the engine clamps it to a ~1M cap,
so no call yields an unbounded read); `afterId` is the exclusive cursor.

### `read.mutations(engine, collection, options): Promise<OpStoreRow[]>`

Mutation-log-oriented alias surface over the **same** op-store read-back as
`read.collection` (identical args + semantics).

### `read.operationalCollections(engine): Promise<OperationalCollectionInfo[]>`

List all declared operational collections and their metadata (name, kind,
retention/policy details) in stable order.

### `read.operationalCollection(engine, name: string): Promise<OperationalCollectionInfo | null>`

Inspect one declared operational collection by `name`; resolves to `null` when
no collection with that name is registered. Conflicting `kind` re-registration
on write/configuration rejects with `WriteValidationError`.

### `read.visibilityState(engine): Promise<VisibilityStateV1>`

Return the database's content-free visibility snapshot (`schemaVersion`,
`databaseId`, `generation`, `nonce`, `canonicalWriteBoundary`,
`projectionCursor`) on one deferred reader transaction without acquiring the
writer lock. Rejects with `ClosingError` after close.

### `read.list(engine, kind, predicates?, limit?): Promise<NodeRecord[]>`

*(G4 / Slice 35)* List **active** `canonical_nodes` of the given `kind`
(`superseded_at IS NULL`), optionally filtered by a `Predicate[]` array
(AND-combined), up to `limit` rows (default 100).

```ts
interface Predicate {
  type: "eq" | "gt" | "gte" | "lt" | "lte";
  path: string;     // must be from the allowlist: $.status, $.priority, $.tags, $.kind, $.created_at
  value: string | number | boolean;
}
```

`path` must be from the engine allowlist: `$.status`, `$.priority`,
`$.tags`, `$.kind`, `$.created_at`. A non-allowlisted path throws
`InvalidFilterError` (never a panic). Values are **always bound as
parameterized SQL** — never interpolated (injection-safe per ADR D-F4).
An empty or omitted `predicates` is the unfiltered path.

```ts
import { Engine, read } from "fathomdb";
import { InvalidFilterError } from "fathomdb";

const engine = await Engine.open("my.db");
// All active task nodes:
const tasks = await read.list(engine, "task");
// Filtered: open tasks with priority > 5:
const openHigh = await read.list(engine, "task", [
  { type: "eq",  path: "$.status",   value: "open" },
  { type: "gt",  path: "$.priority", value: 5 },
]);
```

### Projection registry and derived readiness

`engine.configureProjections(specs, drop?)` declares the durable projection
registry keyed by `(entityClass, name)`. It is idempotent: omitting a live
declaration does not delete it, while an explicit destructive change or removal
requires a strictly typed `ProjectionTarget` (`{ name, entityClass? }`) in
`drop` (bare strings reject with `TypeError`). `ProjectionDelta.built`,
`.dropped`, and `.deferred` return `ProjectionTarget[]`.
`ProjectionSpec` supports `entityClass` (`"node"` default or `"edge"`
projection targeting) and `vectorKinds` (opt-in custom node kinds enrolled in
`_fathomdb_vector_kinds` alongside the 7 built-in defaults; reserved
`"edge_fact"` is rejected). `read.projections(engine): Promise<ProjectionSpec[]>`
returns those durable declarations in `(name, entityClass)` order.

For an effective vector declaration, the returned
`ProjectionSpec.vectorDenseReadiness: DenseReadiness | null` is engine-set
read metadata, never part of configuration. Supplying a valid readiness value
with `vector: true` to `configureProjections` is accepted but inert, so a result
from `read.projections` can be configured again as a no-op when its provider
selectors are still valid for production admission. Historical caller selector
strings are readable but refused on new configuration. An invalid spelling
or a readiness with `vector: false` is rejected. With no usable dense runtime
the engine reports `"unavailable"`; numerical verification refusal returns no
Engine and is not an attached readiness state.
With a usable runtime it reports `"embedding"` while eligible shared work is
outstanding; after `await engine.drain(...)` completes and no further work is
issued, it reports `"ready"`. `DenseReadiness` is exactly `"unavailable" |
"embedding" | "ready"`.

### `read.projectionStatus(engine): Promise<ProjectionRuntimeStatus>`

Read current projection-runtime status without configuring projections or
changing the registry, storage, scheduler, or work queue. It is a status facade,
not a decorated `ProjectionSpec` and not a per-projection completion report.
It may briefly take the ordinarily opened engine connection lock; it is not a
ReaderWorkerPool request and does not promise a separate read-only SQLite
connection.

```ts
interface ProjectionRuntimeStatus {
  runtimeEmbedderAvailable: boolean;
  runtimeUnavailabilityReason: "none" | "no_runtime";
  projections: ProjectionRuntimeStatusEntry[];
  vectorUnsupportedKinds: string[];
  vectorCoverage: StoredHeadCoverageV1;
}
interface ProjectionRuntimeStatusEntry {
  name: string;
  entityClass: "node" | "edge";
  denseReadiness: "not_declared" | "unavailable" | "embedding" | "ready";
}
```

`"none"` is returned exactly when `runtimeEmbedderAvailable` is true. Entries
are sorted by name. `"not_declared"` means the declaration has no effective
vector arm (it needs both `searchable` and a vector sub-object), so a legacy
non-searchable vector sub-object remains `"not_declared"`. The other readiness
values are corpus-wide shared-pipeline facts and can repeat across effective
vector declarations. `vectorUnsupportedKinds` is sorted and deduplicated; it is
`[]` when no effective vector arm exists.

## Data shapes

### `WriteReceipt`

```ts
interface WriteReceipt {
  cursor: number; // batch high-water write_cursor
  rowCursors: number[]; // G0 — per-row write_cursor, 1:1 with the batch
  danglingEdgeEndpoints: number; // 0 under strict mode; truthful count under bulk_non_strict
}
```

`rowCursors` is the `write_cursor`-as-row-id identity carrier (G0 /
Slice 15): for an N-row batch it is `[cursor - N + 1, …, cursor]`.

`danglingEdgeEndpoints` reports the count of unresolved edge endpoints across
surviving active edges (`superseded_at IS NULL`) written by the batch:

- Under `"strict"` mode (`engine.write` and default `engine.writeWithOptions`),
  missing, superseded-only, `pending`, `deleted`, or cross-scope endpoints
  reject with `WriteValidationError` and roll back the batch atomically, so
  committed receipts always report `0`.
- Under opt-in `"bulk_non_strict"` mode (`engine.writeWithOptions(batch, {
  endpointValidation: "bulk_non_strict" })`), `from` and `to` are probed
  independently against active same-scope canonical nodes, so each surviving
  active edge contributes `0`, `1`, or `2` (and node-only batches report `0`).
  Cross-scope active endpoints still reject atomically with
  `ScopeViolationError`.

### `WriteOptions` and `EndpointValidationMode`

```ts
type EndpointValidationMode = "strict" | "bulk_non_strict";

interface WriteOptions {
  readonly endpointValidation?: EndpointValidationMode;
}
```

### `NodeRecord`

```ts
interface NodeRecord {
  logicalId: string;
  kind: string;
  body: string;
  writeCursor: number; // engine-internal positional cursor — NOT SearchHit.id
  properties?: Record<string, unknown> | null;
}
```

Returned by `read.get` / `read.getMany` for an **active** canonical node
(`superseded_at IS NULL`). Mirrors the Python `NodeRecord`.

`logicalId` is the caller-facing identity here; `writeCursor` is the engine's
positional book-keeping value, reassigned on re-projection and **not** the same
carrier as [`SearchHit.id`](#searchhit) (which is a typed `IdSpace`).

### `OpStoreRow`

```ts
interface OpStoreRow {
  id: number; // operational_mutations PK + the afterId cursor key
  collection: string;
  recordKey: string;
  opKind: string; // always "append"
  payload: string; // the stored payload_json
  schemaId: string | null;
  writeCursor: number;
}
```

Returned by `read.collection` / `read.mutations`. Mirrors the Python `OpStoreRow`.

### `SearchResult`

```ts
interface SearchResult {
  projectionCursor: number;
  softFallback: SoftFallback | null;
  results: SearchHit[];
  hints?: Hint[];
}
```

### `SearchHit`

```ts
interface IdSpace {
  space: string; // "logical" | "content" | "passage"
  value: string; // the BARE id (id-space prefix stripped)
}

interface SearchHit {
  id: IdSpace; // typed, non-null, id-space-total hit identity
  kind: string;
  body: string;
  score: number; // G9 RRF-fused relevance (Σ w/(30+rank), text w=3, vector w=1); higher = better
  branch: SoftFallbackBranch; // "vector" | "text" | "text_edge" | "graph_arm"
  sourceId: string | null; // provenance (`eraseSource` arg); set on EVERY hit (TC-31)
  ceScore: number | null; // 0.8.5 CE score (sigmoid logit) for in-pool reranked hits
  properties?: Record<string, unknown> | null; // optional inline JSON properties
}
```

> **BREAKING since 0.8.9.** `SearchHit.id` was a `number` row cursor. It is now
> the typed `IdSpace` above — the **permanent** caller-facing identity, not an
> interim carrier. `space` is `"logical"` for governed rows (prefix `l:`),
> `"content"` for doc-seeded rows (`h:`), `"passage"` for synthetic passages
> (`p:`); `value` is the bare id with that prefix stripped, and
> `` `${prefix}${value}` `` reproduces the pre-0.8.19 `stableId` byte-for-byte.
> It is stable across sessions and re-ingest, and never participates in ranking.
> The engine's positional `write_cursor` is internal book-keeping and is **not
> surfaced by the bindings**. Only `logical`-space ids are lifecycle-addressable
> by `transition` / `purge`.

`score` is the **G9 RRF-fused** relevance (higher = more relevant), optionally
recency-reweighted. Raw `vec_distance_l2` (vector) and `bm25()` (text) are fused
on **rank**, never compared raw (they are not comparable). `branch` tags which
branch produced the representative hit (vector-first when both surface a body).
`ceScore` (0.8.5 / EXP-0) is the per-candidate cross-encoder score
(`sigmoid(ce_logit)`) for hits inside the reranked pool, `null` otherwise.

`sourceId` carries the hit's source-document provenance — the identifier
`engine.eraseSource` consumes. **TC-31 (0.8.20): it is populated on
every hit path**, not just the graph arm, so a caller can always resolve a hit
back to the document it came from. Node hits (text/vector) carry the node's own
`sourceId`; edge hits (edge-FTS, vector edge-fact) carry the edge's own;
graph-arm hits carry the traversed edge's. It is `null` only when the stored row
genuinely has NULL provenance — written before 0.8.20, or a governed row spared
by the step-21 backfill. `sourceId` never participates in ranking.

### `SearchFilter`

```ts
interface SearchFilter {
  sourceType?: string;
  kind?: string;
  createdAfter?: number; // created_at >= bound (unix seconds)
  status?: string;
  attributes?: [string, string][];
  propertyPredicates?: PropertyPredicate[];
}
```

G10 — a **closed** metadata filter (not an open DSL) for `engine.search`. Each
present field constrains the vector branch in a single phase-1 KNN statement and
constrains the text branch by the same metadata; omitted/all-`undefined` is the
unfiltered path (byte-identical to the pre-filter query). `status` filters the
vec0 `status` column, which ships an **empty-string sentinel only** (no real
population source yet — vec0 TEXT metadata is not NULL-able), so a
`status: "open"`-style filter prunes every row until a population slice lands.
`attributes` is ordered AND equality over declared `filterable` projections;
its values are canonical text, so projected string `"1"` and number `1` both
match `"1"`. `propertyPredicates` adds closed typed predicates (`eq`, `ne`,
`lt`, `lte`, `gt`, `gte`) over materialized properties. In frozen evidence
resolution (`searchWithEvidence`, `resolveEvidence`, `resolveEvidenceMany`,
`graph.expand(..., { includeEvidence: true })`, `resolveGraphEvidence`),
`propertyPredicates` is artifact-scoped (like `kind` and `sourceType`) while
`attributes`, lifecycle, dependency closures, and `ScopePolicy` remain
source-enforced; `traceDependency` retains symmetric endpoint enforcement over
the full `ReadContextV1.eligibility`. On `branch === "graph_arm"` hits,
`SearchHit.sourceId` carries the traversed edge's `sourceId` while
`ResolvedEvidenceV1.sourceId` resolves the returned node artifact's canonical
provenance source.

### `SoftFallback`

```ts
interface SoftFallback {
  branch: SoftFallbackBranch; // "vector" | "text" | "text_edge" | "graph_arm"
}
```

### `CounterSnapshot`

```ts
interface CounterSnapshot {
  queries: number;
  writes: number;
  writeRows: number;
  adminOps: number;
  cacheHit: number;
  cacheMiss: number;
}
```

## `graph.*` — graph traversal (Slice 20 / G5 + G6)

```ts
import { graph } from "fathomdb";
```

The `graph.*` namespace exposes bounded BFS traversal and hybrid
search-plus-expansion. Its reads ride the same **ReaderWorkerPool DEFERRED-tx
snapshot path** as the retrieval verbs in `read.*`; projection introspection
uses the ordinarily opened engine connection instead.

### `graph.neighbors(engine, logicalId, depth, direction?): Promise<NodeRecord[]>`

G5 — bounded BFS from `logicalId` over `canonical_edges`.

- `logicalId` (`string`) — the root node's stable identity.
- `depth` (`number`) — hop limit; **must be 1, 2, or 3**.
  Depth > 3 raises `InvalidArgumentError`.
- `direction` (`"outgoing" | "incoming" | "both"`, default `"both"`) — edge
  direction to follow.

Returns up to **50** `NodeRecord`s reachable within `depth` hops
(root excluded). Edges with `t_invalid` in the past are silently skipped
(valid-time filter). Returns `[]` when the root has no reachable neighbors.

### `graph.searchExpand(engine, query, depth, filter?, options?): Promise<SearchExpandResult>`

G6 — FTS/vector search (G1) followed by bounded BFS expansion.

- `query` (`string`) — free-text or embedding query.
- `depth` (`number`) — BFS hop limit; 0 skips expansion. Depth > 3 raises
  `InvalidArgumentError`.
- `filter` (`SearchFilter | undefined`) — optional metadata filter (same as
  `engine.search`).
- `options.searchLimit` (`number`, default `10`) — maximum initial ranked
  `searchHits`, in `1..=100`; it does not change the 50-per-root expansion cap.
- `options.view` (`ReadView | undefined`) — optional validity/lifecycle
  `ReadView` applied to both search and expansion (`engine.searchExpandFrozen`
  accepts `{ searchLimit }` only and uses the view bound in
  `FrozenReadContextV1`).

Returns a `SearchExpandResult`. Nodes appearing in both the search hit set and
the traversal reach appear **only** in `searchHits` (deduplication: search score
takes priority).

### `ExpandedNode`

```ts
interface ExpandedNode {
  node: NodeRecord; // the reachable node
  hopCount: number; // BFS distance from the nearest search-hit root
}
```

### `SearchExpandResult`

```ts
interface SearchExpandResult {
  searchHits: SearchHit[];     // original RRF-scored search results
  expanded: ExpandedNode[];    // nodes reachable by traversal, not in searchHits
  allLogicalIds: string[];     // deduplicated union of both sets
}
```

## Errors

`fathomdb` exports `FathomDbError` (the catch-all base) plus **48**
concrete leaf classes below it (`49` shared error classes total), including
`ScopeViolationError` (`code = "FDB_SCOPE_VIOLATION"`) and
`DatabaseNotFoundError` (`code = "FDB_DATABASE_NOT_FOUND"`). See
[errors reference](errors.md).

The lifecycle / erasure verbs reject with `IllegalTransitionError`,
`NotLifecycleAddressableError`, `ErasureIncompleteError` and
`WriteValidationError`; `configureProjections` rejects with
`ProjectionDestructiveError` and `WriteValidationError`.

Panics in the Rust runtime surface as `FathomDbPanicError` (not a
`FathomDbError` subclass — panic carriers are deliberately outside
the catch-all root).

## Embedder device (GPU)

There is **no TypeScript API** for selecting the embedder device — it is chosen
by artifact capability plus the `FATHOMDB_EMBED_DEVICE` environment variable
(`auto` · `cpu` · `cuda:N`), resolved when the engine opens. Unset is `auto` only on a CUDA-capable artifact; a CPU-only artifact reports
`cuda_not_compiled`. `auto` records a typed CPU result when CUDA is
unavailable; forced `cuda:N` fails rather than falling back. End users of a CUDA-capable package do not rebuild to switch between CPU and GPU. See
[Default Embedder → GPU acceleration](../embedder.md#gpu-acceleration-opt-in).

`FATHOMDB_RERANK_DEVICE` independently selects TinyBERT CE with the same
`auto` · `cpu` · `cuda:N` grammar. Both model paths may select the same GPU;
this does not make SQLite retrieval, FTS, fusion, graph, or storage GPU work,
and FathomDB provides no GPU reservation or hard memory cap.

## Explicit erasure maintenance

The persisted policy and owned maintenance window are available in all three SDKs.
Python uses `begin_erasure_maintenance`, `queue_physical_erasure`,
`physical_erasure_status`, `withdraw_queued_erasure` and
`complete_physical_erasure`; TypeScript uses camelCase counterparts. Queueing
leaves existing logical visibility unchanged. A window excludes ordinary work;
activated incomplete debt retains durable write fences and original-sink/WAL
requirements. Acquisition wait is not a cleanup timeout. Handle close does not
forgive debt. See [the complete maintenance example](../operations/erasure.md#schedule-an-explicit-maintenance-window)
for typed outcomes, original-sink reattachment and retry rules.

## Stored-head reporting

Projection runtime status includes required stored mapped-head coverage in
`vectorCoverage`. Available
values report exact known/unknown/truncated heads, known/unrepresented bytes,
unattributed heads and exact unreduced known-only shares; unavailable values
name cache_cold or state_changed without numeric facts. The population includes
retained mapped history, independently of current eligibility or physical health.
Only already-required committed full validation seeds the cache; ordinary status
reads do not force a scan or refresh. Counts are exact Python ints in Python and
canonical decimal strings in TypeScript; profile dimension remains numeric.

An opt-in search snippet's scored_bytes (Python) / scoredBytes (TypeScript)
is the exact stored head endpoint of that returned record's actual original
vector participation. Known zero stays zero; unknown/nonparticipant makes no
extent claim. Standalone snippet selection and text-only search have no extent
lookup. This does not change ranking, snippet anchors, frozen eligibility or
body-byte coordinates, including role tags.

## Batch evidence resolution, search hints, and OpenReport capabilities

- **`engine.resolveEvidenceMany(request: EvidenceResolveManyRequestV1): Promise<EvidenceResolveManyItemV1[]>`:**
  Resolves `1..=50` (`EVIDENCE_RESOLVE_MANY_MAX = 50`) opaque evidence
  references under one `FrozenReadContextV1` inside one snapshot. Rejects
  unknown keys and `schemaVersion !== 1` (`EvidenceError`), non-array or
  non-string elements (`TypeError`), embedded NUL / lone UTF-16 surrogates
  (`WriteValidationError`), and raw length `0` or `> 50`
  (`InvalidArgumentError`). Preserves duplicate order and arity; returns
  per-slot `{ status: "resolved", resolved }` or
  `{ status: "refused", reason: "evidence_unavailable", fieldPath: "/evidenceRefs/{i}" }`,
  collapsing whole-context frozen drift into whole-call
  `EvidenceError("evidence_unavailable")` (under Schema 39 partitioned frozen
  reads, post-decode `Edge`/`GraphArm` slots whose edge partition drifted
  instead return per-slot `status: "refused"` while unaffected node-only slots
  resolve).
- **Opt-in search hints (`hints?: boolean`):** Accepted on `SearchOptions`
  (`SearchCallOptions`), `FrozenSearchOptions`, and `EvidenceSearchRequestV1`
  (non-boolean non-`undefined` values reject with `TypeError`). When omitted or
  `false`, `SearchResult.hints` is omitted; when `true`, `SearchResult.hints`
  contains `Hint[]` (`HintAction`, `HintReason`, `HintMode`).
- **`OpenReport` capability booleans:** `engine.openReport()` exposes
  `rerankerCompiled: boolean`, `cudaCompiled: boolean`, and
  `rerankAvailable: boolean` with zero network I/O and zero GPU allocation
  during `Engine.open`.

## Caller scope isolation (0.8.32, Schema 39)

By default a FathomDB database is **single-scope / single-agent** (`scope = ""`,
`ScopePolicy.unscoped()`). Multi-agent or shared-store deployments opt into
engine-enforced isolation via `ScopePolicy`:

- `ScopePolicy.unscoped()` — `{ mode: "unscoped" }`, single-scope default.
- `ScopePolicy.single(scope: string)` — read and write one scope token.
- `ScopePolicy.readOnly(readScopes: readonly string[])` — read-only across
  `1..=32` scopes (any write, mutation, or admin verb rejects with
  `ScopeViolationError`, `code = "FDB_SCOPE_VIOLATION"`).
- `ScopePolicy.readWrite(readScopes: readonly string[], writeScope: string)` —
  read `readScopes`, write `writeScope` (must appear in `readScopes`).

Pass via `EngineOpenOptions.engineConfig.scopePolicy` or top-level
`EngineOpenOptions.scopePolicy` (never both). `FrozenReadContextV1` binds the
handle's policy digest (cross-policy reuse rejects with `FrozenReadError`) and
Schema 39 partitioned visibility watermarks (disjoint-`kind` additive writes,
`append_only_log` appends, `latest_state` upserts against non-operational-state
surfaces, disjoint-scope writes/lifecycle/erasure across reopen, and
disjoint-`(scope, kind)` background vector commits produce zero drift; in
`resolveEvidenceMany`, drifted `Edge`/`GraphArm` slots return per-slot
`refused` while unaffected node-only slots resolve; raw FTS5 `bm25()` scores
are not frozen across concurrent additive writes). Cross-scope edge endpoints
reject with `WriteValidationError` and cross-scope evidence tokens reject with
`EvidenceError` (`"evidence_unavailable"`) per D-01 nondisclosure.

## Day-2 maintenance and opt-in open-time migration (0.8.34, Schema 40)

- **Hot backup (`engine.backup(outPath): Promise<BackupReport>`):** Executes
  SQLite `VACUUM INTO` on a pooled reader connection without acquiring the
  writer mutex (under the open `.lock`), checks `PRAGMA integrity_check`,
  writes `<outPath>.sha256`, refuses existing/symlink/colliding targets, and
  returns a typed `BackupReport` (`path`, `bytes`, `schemaVersion`, `sha256`).
  Restore remains CLI-only (`fathomdb doctor verify-export` verifies snapshots
  read-only).
- **Online incremental compaction (`engine.compact(maxPages?: number): Promise<CompactReport>`):**
  Reclaims up to `maxPages` (`0..=4294967295`, defaulting to `4096` when
  omitted) via chunked `PRAGMA incremental_vacuum` on `auto_vacuum =
  INCREMENTAL` stores followed by `PRAGMA wal_checkpoint(PASSIVE)`, returning
  a typed `CompactReport` (`pagesReclaimed`, `freelistBefore`, `freelistAfter`,
  `pageCountBefore`, `pageCountAfter`, `autoVacuumMode`, `walBusy`, `walLog`,
  `walCheckpointed`). Legacy Schema 37–39 stores upgraded in place retain
  `auto_vacuum = NONE`, so `compact` skips vacuum (`autoVacuumMode === "none"`,
  `pagesReclaimed === 0`) while still checkpointing WAL passively until rebuilt
  via `fathomdb export` and `fathomdb import`.
- **Opt-in open-time migration (`Engine.open(path, { migrate: true, migrateBackupDir })`):**
  Default `Engine.open` remains strictly `CurrentOnly` (Schema 40). Passing
  `migrate: true` requires an explicit `migrateBackupDir` distinct from the
  database parent directory (fail-closed if omitted) and upgrades committed
  Schema 37–39 stores atomically with a SHA-256-verified backup while
  preserving `phase='queued'` erasure requests. Failures reject with
  `MigrationError` carrying typed `schemaVersionBefore`,
  `schemaVersionCurrent`, and `stepId` properties.

## See also

- [Quickstart](../getting-started/quickstart.md)
- [Config knobs](config.md)
- [Errors](errors.md)
- [Erasure](../operations/erasure.md)
- Locked spec: [`dev/interfaces/typescript.md`](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/dev/interfaces/typescript.md)
- TS↔Python parity matrix: [`dev/notes/12-TX-parity-matrix.md`](https://github.com/fathomadb/fathomdb/blob/main/dev/notes/12-TX-parity-matrix.md)
