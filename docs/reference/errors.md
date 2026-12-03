# Errors

Single-rooted exception hierarchy. Python root is `EngineError`; TS root is
`FathomDbError`. Both bindings expose matching typed error categories
in idiomatic spelling: Python payload fields use snake_case and
TypeScript uses camelCase. Panic carriers are deliberately outside the
catch-all root.

Category parents such as `VectorError` and `EmbedderError` also catch their
specialized children.

Authoritative spec: [`dev/design/errors.md`](https://github.com/fathomadb/fathomdb/blob/main/dev/design/errors.md).

## Catch-all base

| Binding    | Class            | Module                |
| ---------- | ---------------- | --------------------- |
| Python     | `EngineError`    | `fathomdb.errors`     |
| TypeScript | `FathomDbError`  | `fathomdb` (top-level)|

Catch-all examples:

```python
from fathomdb.errors import EngineError
try:
    engine.write([...])
except EngineError as e:
    log.exception("fathomdb call failed", exc_info=e)
```

```ts
import { FathomDbError } from "fathomdb";
try {
  await engine.write([...]);
} catch (e) {
  if (e instanceof FathomDbError) { /* ... */ }
  throw e;
}
```

## Class matrix

| Class                              | Trigger                                                                       | Typed payload (Py / TS)                                                  | Recovery hint           |
| ---------------------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------ | ----------------------- |
| `StorageError`                     | SQLite-layer fault on a non-corruption path                                   | —                                                                        | retry; if persistent, run `doctor check-integrity` |
| `ProjectionError`                  | Projection apply fault                                                        | —                                                                        | run `doctor check-integrity --full`; recover with `--rebuild-projections` |
| `ProjectionGenerationError`        | Projection-generation or receipt-keyed readiness request is invalid, unavailable, or inconsistent | `reason`, `field_path` / `fieldPath` | correct the request or inspect current generation status |
| `ProvenanceError`                  | Versioned write provenance or source locator is malformed                     | `reason`, `field_path` / `fieldPath` | correct the closed provenance object |
| `DependencyError`                  | Source-dependency registration or lookup is malformed or conflicts            | `reason`, `field_path` / `fieldPath` | correct the request or dependency identity |
| `DependencyClosureError`           | A keyed dependency-closure status request is malformed                        | `reason`, `field_path` / `fieldPath` | correct the closure operation identifier |
| `ActuationError`                   | An actuation envelope is malformed, conflicts, or reuses an erased operation ID | `reason`, `field_path` / `fieldPath` | correct the batch; domain refusals are receipts, not exceptions |
| `VectorError`                      | `sqlite-vec` fault                                                            | —                                                                        | run `doctor check-integrity`; recover with `--rebuild-vec0` |
| `EmbedderError`                    | A started provider call failed or timed out on a direct embed path            | —                                                                        | check the provider and `embedder_call_timeout_ms` |
| `EmbedderNotConfiguredError`       | Vector op attempted with no embedder configured                               | —                                                                        | configure an embedder via `admin.configure` |
| `EmbedDevicePolicyError`           | Requested embedder device is invalid, unavailable, or incompatible            | `kind`, `ordinal`                                                        | use `cpu`, `auto`, or an available compatible CUDA device |
| `RerankerDevicePolicyError`        | Requested cross-encoder device is invalid, unavailable, or incompatible       | `kind`, `ordinal`                                                        | use `cpu`, `auto`, or an available compatible CUDA device |
| `CudaPoolExhaustedError`           | The private CUDA memory pool reached its cap during embedding or reranking (any device policy) | `ordinal`, `max_size_bytes` / `maxSizeBytes`, `message` | retry; the next request runs normally once memory is free |
| `CudaContextLostError`             | The recorded CUDA context is gone or was replaced                             | `recorded_context_id`, `current_context_id`, `driver_error`, `operation` / camelCase (TS ids are strings) | restart the process; CUDA cannot be used again in it |
| `CudaPrivateBuildRefusedError`     | Another private-pool CUDA context could not be built                          | `ordinal`, `message`                                                     | restart the process, or turn the private pool off |
| `EmbedderRequiredError`            | An operation requires an embedder but the runtime cannot provide one          | `code`, `operation`, `state`, `remediations`, `documentation_url` / camelCase | follow a listed remediation or use a text-only route |
| `KindNotVectorIndexedError`        | Vector op attempted on a kind that has no vector projection                   | —                                                                        | add vector projection in schema |
| `SchedulerError`                   | Projection scheduler fault or incomplete provider-only drain at close        | —                                                                        | inspect pending work or wait for the provider to return, then close again |
| `OpStoreError`                     | Op-store (write log) fault                                                    | —                                                                        | run `doctor check-integrity --full` |
| `WriteValidationError`             | A caller-supplied **shape** or strict write invariant failed validation: a missing/empty/reserved `source_id`, an edge referencing a missing/superseded/inactive endpoint node, an unsatisfiable `valid_from >= valid_until` window, a non-integer temporal bound, invalid inline `properties`, a conflicting operational-collection `kind` re-registration, or a projection spec carrying `fts`/`vector` without the `searchable` role | — (message-less; see below) | fix the batch or spec before calling |
| `SchemaValidationError`            | Admin schema configuration failed validation                                  | —                                                                        | fix the schema |
| `OverloadedError`                  | Direct embed queue full/expired before start, or module model work overlaps explicit release     | —                                                                        | slow producers; for module release, wait for admitted calls and retry |
| `ClosingError`                     | Operation issued while engine is closing                                      | —                                                                        | do not reuse a closed engine |
| `DatabaseLockedError`              | On-disk lock held by another process                                          | `holder_pid` / `holderPid`                                               | wait for holder to release, or kill it |
| `DatabaseNotFoundError`            | `create_if_missing=False` / `createIfMissing: false` refused a missing or zero-length database path | `path`                                                                   | check the database path or enable creation |
| `CorruptionError`                  | Open-time integrity failure                                                   | `kind`, `stage`, `recovery_hint_code` / camelCase + `doc_anchor`         | follow `recovery_hint_code`; see `doctor` + `recover` |
| `RuntimeConfigurationError`        | SQLite startup mode is late, conflicts, or SQLite rejected configuration      | `reason`, `requested_mode`, `effective_mode`, `sqlite_code` / camelCase | configure once before the first Engine open; restart to change mode |
| `IncompatibleSchemaVersionError`   | DB on-disk schema not compatible with this build                              | —                                                                        | for committed Schema 37, 38, or 39 stores, run offline `fathomdb migrate --backup-dir <dir> <db_path>` (or opt-in SDK `Engine.open(..., migrate=True, migrate_backup_dir=...)`); for stores older than 37 or downgrades, export with the matching old product and re-ingest into a fresh current store |
| `MigrationError`                   | Migration step failed (or opt-in migration preflight refused)                 | `schema_version_before`, `schema_version_current`, `step_id` / `schemaVersionBefore`, `schemaVersionCurrent`, `stepId` | inspect typed attributes + backup receipt; see `doctor check-integrity` or `fathomdb migrate --restore` |
| `EmbedderIdentityMismatchError`    | Configured embedder identity differs from stored                              | `stored_name`, `stored_revision`, `supplied_name`, `supplied_revision`   | restore prior embedder OR re-embed with new identity |
| `EmbedderDimensionMismatchError`   | Configured embedder dimension differs from stored                             | `stored`, `supplied`                                                     | restore prior dimension OR re-embed |
| `ExtractorError`                   | BYO-LLM extraction harness protocol error (`ingest_with_extractor`)          | —                                                                        | check extractor command + stderr |
| `ConsolidatorError`                | BYO-LLM consolidation provider protocol error (`consolidate_with_provider`)  | —                                                                        | check provider command + advertised tasks |
| `InvalidArgumentError`             | Invalid argument, including native per-engine configuration range/capacity; also `depth > 3` in `graph.neighbors`, a ranked-search limit outside `1..=100`, or an unrecognised enum spelling | — | fix the call argument |
| `InvalidFilterError`               | Invalid filter predicate — e.g. non-allowlisted `json_path` in `read.list`   | —                                                                        | use an allowlisted path (`$.status`, `$.priority`, `$.tags`, `$.kind`, `$.created_at`, `$.action_kind`) |
| `VectorEquivalenceMismatchError`   | Open-time numerical divergence; no Engine is returned | `reason`                                     | inspect backend provenance; explicitly reopen without a provider for canonical/text access, not certified dense repair |
| `VectorVerificationError` | Open could not establish numerical verification; no Engine is returned | `probe_ordinal`, `cause_code`, `cause_message`, `provider_kind`, `provider_error` / camelCase | diagnose the original typed provider cause; no automatic no-provider retry |
| `MaintenanceError` | Policy, ticket, maintenance ownership or durable-fence refusal | `reason` | follow the maintenance outcome; closing a handle does not forgive activated debt |
| `IllegalTransitionError`           | `transition` asked for a lifecycle move the state machine forbids            | `from_state`, `to_state`, `legal` / `fromState`, `toState`, `legal`      | pick a target from `legal` |
| `NotLifecycleAddressableError`     | `transition` / `purge` addressed a non-`l:` id (`h:` content, `p:` passage)  | `id_space` / `idSpace`                                                   | only `logical`-space ids are lifecycle-addressable |
| `ErasureIncompleteError`           | An erasure verb deleted its rows but could not finish the erasure at rest    | `stage`, `detail`                                                        | retry the verb (idempotent) once concurrent readers have finished |
| `ProjectionDestructiveError`       | `configure_projections` refused a destructive change to a live projection with no explicit `drop` | `name`, `delta`                                     | re-issue naming the projection in `drop`, or make the change non-destructive |
| `FrozenReadError`                  | A frozen read context is tampered, foreign, unsupported, unavailable, or drifted | `reason`, `field_path` / `fieldPath` | mint a new context from the same Engine/database state |
| `PageError`                        | A frozen page request or continuation is malformed or inconsistent            | `reason`, `field_path` / `fieldPath` | correct the bounded request or restart from the first page |
| `EvidenceError`                    | Evidence search or resolution cannot authenticate or disclose the requested source | `reason`, `field_path` / `fieldPath` | preserve the frozen context; treat `evidence_unavailable` as nondisclosure |
| `DependencyTraceError`             | A bounded dependency trace request is malformed or exceeds its contract       | `reason`, `field_path` / `fieldPath` | correct the root, direction, context, or bounds |
| `GraphExpansionError`              | A constrained graph request or native response violates its closed contract (including `graph_edge_predicates_invalid` and `graph_target_predicates_invalid`) | `reason`, `field_path` / `fieldPath` | correct seeds, read context, filters, predicates, or work bounds |
| `ScopeViolationError`              | A read-only scoped handle invoked a write, mutation, or admin verb, or a `bulk_non_strict` write referenced an active edge endpoint in another scope | `FDB_SCOPE_VIOLATION` (TS envelope code; message-only detail in Py)      | reopen with `ScopePolicy.single` / `read_write` / `readWrite` authorizing the target scope, or keep bulk edges within the caller's `write_scope` |

Per-engine configuration errors are separate from process-start SQLite mode
errors: Rust returns `EngineOpenError::EngineConfiguration`, which maps to
`InvalidArgumentError` in Python and TypeScript. Python can raise `TypeError`
or `ValueError` and TypeScript can raise `TypeError` or `RangeError` during
early input validation, before native open. `RuntimeConfigurationError`
continues to cover only the process-wide SQLite mode.

The embed queue and provider have different outcomes. A direct `embed_text`
request gets `OverloadedError` for a full queue or expiry before provider
start, and `EmbedderError` for a started failure or timeout. Ordinary and
frozen hybrid search can fall back to sparse results from the same snapshot.
Projection capacity waits leave durable work pending without spending a
provider retry; started failures/timeouts use the fixed retry ladder and may
record a failed terminal. Closing cancels queued work; a provider still
running after the shared 30-second drain budget yields `SchedulerError`.

`EngineError` (Python) and `FathomDbError` (TypeScript) share **48** concrete
leaf subclasses (**49** total shared error classes including the base class,
matching Rust `fathomdb_sdk::ErrorKind::ALL`, with typed `MigrationError`
attributes added in `0.8.34` alongside `ScopeViolationError` and
`DatabaseNotFoundError` from `0.8.32`).

## Caller scope isolation and D-01 nondisclosure (0.8.32)

`ScopeViolationError` (`FDB_SCOPE_VIOLATION` in TypeScript, `ErrorKind::ScopeViolation`
in `fathomdb-sdk`) is raised when a read-only scoped handle (`ScopePolicy.read_only`
/ `ScopePolicy.readOnly` with no `write_scope`) attempts any write, mutation,
actuation, erasure, projection-configuration, or extraction verb.

Cross-scope lookups preserve **D-01 nondisclosure** — out-of-scope records
never announce their existence:

- Under strict mode (`engine.write` and `engine.actuate`), an edge targeting a
  node in another scope fails with `WriteValidationError` (or
  `ActuationOutcomeV1::Refused` with `reference_unavailable`), identically to a
  missing node. Under opt-in `bulk_non_strict` mode (`write_with_options` /
  `writeWithOptions`), an edge whose `from` or `to` matches an active node in a
  distinct scope is refused atomically with `ScopeViolationError` rather than
  admitted as dangling.
- An evidence reference minted in another scope fails with
  `EvidenceError("evidence_unavailable")`, identically to a missing or superseded
  token.
- Replaying a `FrozenReadContextV1` across different read/write `ScopePolicy`
  handles fails with `FrozenReadError`.

## `WriteValidationError` carries no payload (breaking in 0.8.20)

`WriteValidationError` is a **message-less** class: Python raises it with the
fixed string `"write validation error"`, TypeScript with the envelope
`FDB_WRITE_VALIDATION` / `data: null`.

Two refusals moved onto it in 0.8.20 and no longer name the offending value:

- an unsatisfiable node validity window (`valid_from >= valid_until`) —
  previously `InvalidArgumentError` **carrying both bounds**;
- a projection spec that declares an `fts` / `vector` sub-object without the
  `searchable` role.

If you parsed the bounds out of the message, validate the pair before calling
instead. `InvalidArgumentError` is unchanged for every other use.

## Catching erasure failures

`erase_source` / `eraseSource` can fail after deleting rows but before the
erasure is complete at rest. The class is **`ErasureIncompleteError`** — note
the `Error` suffix:

```python
from fathomdb.errors import ErasureIncompleteError, WriteValidationError

try:
    report = engine.erase_source("tenant-a")
except ErasureIncompleteError as e:
    # Deleted, but not finished at rest (e.g. a reader pinned the WAL).
    # Idempotent — retry once the reader has finished.
    log.warning("erasure incomplete at stage %s: %s", e.stage, e.detail)
except WriteValidationError:
    # Empty, whitespace-only, or reserved ("_"-prefixed) source_id.
    raise
```

```ts
import { ErasureIncompleteError, WriteValidationError } from "fathomdb";

try {
  const report = await engine.eraseSource("tenant-a");
} catch (e) {
  if (e instanceof ErasureIncompleteError) {
    console.warn(`erasure incomplete at stage ${e.stage}: ${e.detail}`);
  } else if (e instanceof WriteValidationError) {
    throw e;
  } else {
    throw e;
  }
}
```

## Recovery hint codes

`CorruptionError.recovery_hint_code` is a stable string identifier
(e.g. `E_CORRUPT_INTEGRITY_CHECK`) keyed in `dev/design/errors.md`.
Operators dispatch on the code, not the message.

## Panic carriers

Rust runtime panics surface as:

- Python: `pyo3_runtime.PanicException` (PyO3-owned; **not**
  `EngineError`).
- TypeScript: `FathomDbPanicError` (TS-owned; **not** `FathomDbError`).

Panics indicate a contract bug. They are deliberately outside the
catch-all root so `except EngineError` / `catch FathomDbError` does
not silently swallow them.

## Worked example — corruption recovery

```python
from fathomdb import Engine
from fathomdb.errors import CorruptionError

try:
    engine = Engine.open("./mydb.fdb")
except CorruptionError as e:
    print("kind:", e.kind)
    print("stage:", e.stage)
    print("hint:", e.recovery_hint_code)
    # operator path: see CLI reference
    # fathomdb doctor check-integrity --full --json
    # fathomdb recover --accept-data-loss --rebuild-vec0 --json
    raise
```

## See also

- [Python API](python-api.md)
- [TypeScript API](typescript-api.md)
- [CLI](cli.md)
- [Erasure](../operations/erasure.md)
- Authoritative spec: [`dev/design/errors.md`](https://github.com/fathomadb/fathomdb/blob/main/dev/design/errors.md)
