---
title: Write, Actuation, Provenance & Dependencies Contract
date: 2026-11-29
target_release: 0.8.32
desc: Cross-language contract for write, write_with_options, actuate, put_latest_state, inline properties, validity windows, provenance, dependencies, closure, and BYO-LLM ingest/consolidate
blast_radius: fathomdb-engine; fathomdb-sdk; fathomdb-py; fathomdb-napi; fathomdb-mcp
status: locked
---

# Write, Actuation, Provenance & Dependencies Contract

Cross-language contract for all governed mutation paths (`engine.write`,
`engine.write_with_options`, `engine.actuate`, `engine.transition`,
`engine.register_source_dependency`, `engine.dependencies_for_source`,
`engine.dependency_for_derived`, `engine.read_dependency_closure`,
`engine.ingest_with_extractor`, `engine.consolidate_with_provider`, and
`admin.configure`). See [`engine.md`](../../design/engine.md),
[`actuation.md`](../../design/actuation.md), and
[`op-store.md`](../../design/op-store.md).

## 1. Governed batch writes (`engine.write`)

- `engine.write(batch)` validates the entire batch before commit-sensitive work
  and executes all items atomically inside one `BEGIN IMMEDIATE` SQLite
  transaction (`VisibilityCoalescingGuard` armed when no custom triggers exist).
- Each written row receives a consecutive monotonic `write_cursor`.
  `WriteReceipt` returns:
  - `row_cursors`: one-to-one with input batch order;
  - `cursor`: batch high-water cursor (last row cursor);
  - `dangling_edge_endpoints`: informational count of edge endpoints not
    resolving to an active node at commit time.
- **Canonical identity & supersession:** `logical_id` is nullable; active
  uniqueness is scoped on `(scope, logical_id)` separately for nodes and edges
  (`kind` is payload classification, not identity). Writing a new revision with
  an existing active `(scope, logical_id)` appends a new `write_cursor` and
  marks the prior active revision superseded in the same transaction.
- **String transport guard (`AC-068a`):** Embedded NUL bytes (`\0`) in caller
  strings are rejected with `WriteValidation` at the SDK boundary, except
  `source_id` which preserves raw `SourceId` bytes.

### Write variants (`PreparedWrite`)

| Variant | Key fields & invariants |
| --- | --- |
| `Node` | `kind`, `body` (UTF-8), mandatory `source_id` (`SourceId`), optional `logical_id`, `valid_from`, `valid_until`, `state`, `reason`, `properties` (inline flat typed map). |
| `Edge` | `kind`, `from`, `to`, mandatory `source_id` (`SourceId`), optional `body`, `logical_id`, `confidence`, `extractor_model_id`, `t_valid`, `t_invalid`, `temporal_fallback`, `properties`. |
| `ProvenancedNode` / `ProvenancedEdge` | Canonical node/edge variants carrying versioned source provenance (`source_id`, `source_version_id`, `source_revision_id`, `locator`, `content_hash`). |
| `OpStore` (`AppendOnlyLog` / `LatestState`) | `collection`, `record_key`, `body`, optional `schema_id`. Collection must be registered via `admin.configure` (`AdminSchema`); changing an existing collection's `kind` fails with `WriteValidation`. Fresh DBs seed `projection_failures`. |
| `AdminSchema` | Registers or updates an operational-store collection definition (`name`, `kind`, `schema_json`, `retention_json`). |

## 2. Opt-in bulk write mode (`engine.write_with_options`)

- `WriteOptions { endpoint_validation: EndpointValidationMode::Strict | EndpointValidationMode::BulkNonStrict }`
  (default `Strict`).
- `EndpointValidationMode::Strict` is identical to `engine.write`.
- `EndpointValidationMode::BulkNonStrict` optimizes high-throughput ingestion
  batches while preserving atomicity, schema invariants, scope isolation, and
  lexical/projection consistency. `BulkNonStrict` is never exposed on
  `fathomdb-mcp` (`AC32-MCP-SAFETY-09`).

## 3. Typed inline properties, validity windows & endpoint integrity

- **Inline `properties` (Schema 38+):** Flat map of `string -> Str | Int(i64) | Float(finite f64, -0.0 canonicalized to 0.0) | Bool`. `null`, nested objects/arrays, non-finite floats, empty keys, and keys/values containing `\0` or `\x1e` fail with `WriteValidation`. Persisted canonically as sorted-key JSON (`NULL` when empty/omitted) and indexed in `canonical_property_values` (`WITHOUT ROWID`).
- **Node & edge validity windows:** `valid_from` / `valid_until` are signed epoch
  seconds; `valid_until < valid_from` (unsatisfiable window) fails with
  `WriteValidation`. Edges also support temporal validity windows evaluated on
  read alongside endpoint active/expiry checks.
- **Strict endpoint integrity:** Active edges are validated against same-scope
  node endpoints (`dangling_edge_endpoints` reported on write; `fathomdb migrate`
  and `doctor data-plane-integrity` enforce endpoint and scope integrity).

## 4. Versioned provenance, source dependencies & lifecycle closure

- **Provenance:** Canonical nodes carry versioned source provenance (`source_id`,
  `source_version_id`, `source_revision_id`, `locator`, `content_hash`) up to
  `EngineConfig.provenance_row_cap`.
- **Source dependencies:** `register_source_dependency` binds a derived artifact
  to its upstream source revision. `dependencies_for_source` and
  `dependency_for_derived` query registered edges within the handle's
  `ScopePolicy`.
- **Lifecycle transitions (`engine.transition`):** Moves governed nodes across
  valid lifecycle states (`active`, `superseded`, `deleted`, etc.) with optional
  `reason`. There is no public restore operation.
- **Dependency closure (`engine.read_dependency_closure`):** Inspects bounded
  direct dependency-closure state recorded when upstream sources transition or
  erase, keyed by opaque closure ID.

## 5. Atomic actuation (`engine.actuate`) & `PutLatestState`

- `engine.actuate(ActuationBatchV1)` executes a bounded, strict-only atomic
  transaction with idempotent `(scope, operation_id)` replay and optional CAS
  `expected_write_boundary` precondition.
- Supported actuation operations:
  - `PutCanonicalNode`, `PutDerivedNode`, `PutDerivedEdge`
  - `RegisterSourceDependency`, `TransitionLifecycle`
  - `PutLatestState` (atomic `latest_state` operational checkpoint, also exposed
    as an ergonomic MCP tool on write-enabled stores).
- Reusing an `operation_id` with an identical canonical payload and scope
  replays the recorded `ActuationReceiptV1`; reusing it with a differing payload
  or scope fails with `ActuationError` (`operation_id_conflict`). Stale
  `expected_write_boundary` fails atomically with zero mutation.
- Actuation receipts never persist request bodies or source locators.

## 6. BYO-LLM extractor & consolidator subprocesses

- `engine.ingest_with_extractor(cmd, documents)` and
  `engine.consolidate_with_provider(cmd, axes)` invoke caller-supplied external
  subprocess protocols over structured JSON stdin/stdout and commit returned
  governed writes atomically inside the handle's `ScopePolicy`.
- Subprocess failures map to `ExtractorError` / `ConsolidatorError`; no network
  egress or LLM API call is initiated by FathomDB itself.
