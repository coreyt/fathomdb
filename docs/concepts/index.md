# Concepts

Mental model for FathomDB **0.8.34** (publication pending; newest published
release: `0.8.32`). Detailed treatment lives in internal
design docs under
[`dev/design/`](https://github.com/fathomadb/fathomdb/tree/main/dev/design);
this page is the consumer-facing overview.

## Engine lifecycle

```text
open → write / search / admin.configure / instrumentation → close → process exit
```

1. **Open** — `Engine.open(path)` creates or opens the SQLite database
   at `path`. The handle owns the primary SQLite connection, the reader pool with
   thread-affine workers, the scheduler, the op-store, and the
   embedder pool. A missing or zero-length database is initialized at schema
   **40** in `0.8.34` (`39` in `0.8.32`) with `PRAGMA auto_vacuum = INCREMENTAL`
   (existing Schema 37–39 databases upgraded in place retain
   `PRAGMA auto_vacuum = NONE` until rebuilt via `fathomdb export` / `import`).
   By default (`CurrentOnly`), a non-empty database must already have the
   compiled schema version; default open does not upgrade it and rejects a
   different version with a typed incompatibility error. Committed Schema 37,
   38, and 39 stores upgrade offline via
   `fathomdb migrate --backup-dir <dir> <db_path>` or via explicit opt-in SDK
   `Engine.open(..., migrate=True, migrate_backup_dir=...)`.
2. **Write / search / configure** — application code calls the
   governed verb surface. Writes are serialized on the primary
   connection; retrieval reads are served by the reader pool; admin
   configurations apply in write order. Pure projection introspection
   (`read.projections` / `read.projection_status`) instead uses the ordinarily
   opened Engine connection and may briefly take its connection lock; it neither
   mutates nor promises a separately opened read-only SQLite mode.
3. **Close** — `engine.close()` shuts down the projection scheduler and reader workers,
   releases SQLite handles, and releases the on-disk lock (symlink/reparse-point
   `.lock` sidecars are refused before acquisition in `0.8.34`).
   Idempotent.
   Closing an Engine does not release process CLS/cross-encoder caches. Use
   [`release_models` / `releaseModels`](../embedder.md#release-module-models)
   after module model calls finish; engine-owned Mean providers have their own
   close lifecycle.
4. **Process exit** — the process must exit cleanly after close. The
   installed-package release checks verify lock cleanup and clean process
   exit after close.

## Governed runtime surface

The **core** five, present in every binding:

- `Engine.open(path, **config)` — open or create a DB.
- `engine.write(batch)` — enqueue canonical rows.
- `engine.search(query)` — hybrid retrieval (FTS5 + vector).
- `engine.close()` — release resources.
- `admin.configure(engine, name=..., body=...)` — apply a schema /
  embedder / projection configuration.

Around them sit the rest of the governed surface: the `read.*` and
`graph.*` namespaces, the lifecycle/erasure verbs (`transition`,
`purge`, `erase_source`), the projection registry
(`configure_projections`, `read.projections`), the retrieval
primitives (`search_text_only`, `rerank`, `embed`) and the BYO-LLM
verbs (`ingest_with_extractor`, `consolidate_with_provider`). The
membership is pinned by
`src/conformance/governed-surface-allowlist.json`. Python and TypeScript
conformance suites and the Rust SDK operation map check
that membership; the lower-level Rust facade has a separate contract.

Engine-attached instrumentation (`open_report`, `drain`, `counters`,
`set_profiling`, `set_slow_threshold_ms`, subscriber attach) is not
an additional top-level verb; it is a method namespace on the
`Engine` handle.

## 0.8.25 data-plane model

Versioned write provenance assigns immutable artifact, source-version, and
source-revision identities plus an exact whole-body or UTF-8 byte-span locator.
A caller may then register one immutable source-to-derived dependency. The
engine stores and validates that relationship; it does not infer semantic
meaning.

`actuate` applies a bounded caller-decided set of canonical writes, derived
writes, dependency registrations, and lifecycle transitions atomically. Its
operation identifier makes exact replay idempotent. Source-losing lifecycle and
erasure operations close direct registered dependents and expose one keyed
closure status rather than a public administrative queue.

A `ReadContextV1` combines validity and eligibility policy. The Engine can mint
an authenticated frozen form that binds retrieval, pagination, evidence,
dependency trace, and frozen graph expansion to one resolved read authority.
Callers may change ranking controls, but cannot weaken the frozen validity or
eligibility boundary.

Projection generation is distinct from logical writes and dependency
generation. Generation-status reads expose the current serving identity and
physical readiness; mutation-status reads correlate a pending cursor from an
actuation receipt with that generation. Neither read schedules or repairs
projection work.

Evidence and explanation are opt-in. Evidence search returns compact
source-bound references, resolution returns the exact authorized source bytes,
dependency trace is bounded to the registered relationship graph, and
`graph.expand` uses explicit work limits with deterministic ordering and
degradation codes.

## Single-scope default and caller isolation (0.8.32+, Schema 39/40)

**By default a FathomDB database is single-scope / single-agent** (one agent per
database, storing `scope = ""` under the default `ScopePolicy.unscoped()` /
`ScopePolicy::Unscoped`). Schema **39** (retained in Schema **40**) `scope` is
the **opt-in** isolation layer for multi-agent or shared-store deployments
(`S39-COMPOSITE` composite `(scope, ...)` keys and 8-column `vec0` index):

- Single-agent applications do not need to pass a scope or change existing
  `Engine.open` calls.
- Multi-agent or shared-store applications open a handle with an explicit
  `ScopePolicy` (`single`, `read_only` / `readOnly`, or
  `read_write` / `readWrite`). The engine enforces read-scope visibility across
  all retrieval, read, graph, projection, and evidence queries, restricts writes
  to `write_scope`, binds frozen contexts (`FrozenReadContextV1`) to the
  canonicalized policy digest, refuses unauthorized writes with
  `ScopeViolationError` (`FDB_SCOPE_VIOLATION`), and maintains cross-scope
  nondisclosure on missing/out-of-scope edge endpoints and evidence references.

See [Config — Caller scope isolation](../reference/config.md#single-scope-default-and-scopepolicy-0832-schema-39).

## Provenance is mandatory

Every canonical node and edge carries a **`source_id`** — the
provenance handle `erase_source` addresses. It is structurally
mandatory: in Rust an un-provenanced write does not compile
(`SourceId` has no other constructor), and the Python / TypeScript
bindings raise `WriteValidationError`. A row without one would be
reachable by no erasure verb. Treat `source_id` as a public identifier
and keep personal data out of it — see
[Erasure](../operations/erasure.md).

## Identity

Three distinct identifiers, deliberately not interchangeable:

- **`logical_id`** — the caller-supplied, cross-re-ingestion identity
  of a *governed* row. Re-writing the same `logical_id` supersedes the
  prior active version (invalidate-not-delete). Only `logical_id`-keyed
  rows are addressable by `transition` / `purge`.
- **`SearchHit.id`** — a typed `IdSpace` (`{space, value}`) returned by
  `search`. `space` is `logical` (`l:`), `content` (`h:`) or `passage`
  (`p:`). Stable across sessions and re-ingest.
- **`write_cursor`** — the store-local position of a committed canonical
  revision. It persists across reopening and projection rebuilds, but changes
  on re-ingestion and is not a portable identity across recreated stores. Use
  the public typed ID for record identity.

## Canonical rows and projections

- **Canonical rows** are the durable ground-truth writes the client
  enqueues via `engine.write`. They are the source of truth and are
  bit-preservable across recovery actions other than explicit
  data-loss steps.
- **Projections** are engine-maintained derived state computed off the
  canonical row stream — FTS5 indexes, `sqlite-vec` vector indexes,
  and other shape-specific materializations. Projections are
  rebuildable from canonical rows via
  `fathomdb recover --accept-data-loss --rebuild-projections` (or
  `--rebuild-vec0` for the vector subset). No-provider rebuild of previously
  dense state has a known limitation: it can invalidate that state without a
  usable provider and is not certified numerical compatibility repair.

## Embedder model

Production engines select the pinned built-in BGE/Mean provider or explicit
no-provider access. Caller-supplied engine providers are unsupported before 1.x,
including Rust. The independently versioned `fathomdb-embedder-api` trait remains
useful for standalone implementations, tests and evaluation; it does not grant
production engine injection.

Vector identity belongs to the provider, not vector configuration. A provider
identity/dimension mismatch refuses open. A numerical compatibility mismatch
raises `VectorEquivalenceMismatchError`; inability to establish verification
raises `VectorVerificationError`. Neither returns an Engine. A caller may
explicitly reopen without a provider for ordinary canonical/text operations;
that does not certify or repair dense compatibility. See the
[embedder guide](../embedder.md#cross-backend-discipline).

### Explicit erasure maintenance

The persisted `physical_erasure_policy` defaults to autonomous on a new store.
An explicit-policy store can queue typed erase/purge intent without changing
logical visibility, then obtain an exclusive maintenance handle to withdraw or
activate it. Incomplete activated cleanup leaves durable write fences until its
owed work completes. There is no deadline guarantee. See
[erasure operations](../operations/erasure.md#schedule-an-explicit-maintenance-window).

## Recovery, migration, and day-2 maintenance surface

The CLI exposes five roots:

- `fathomdb doctor <verb>` — read-only, maintenance, or artifact-producing
  diagnostics (`20` verbs): `check-integrity`, `data-plane-integrity`
  (bounded `--resume <CURSOR>` or full-store offline `--unbounded`),
  `safe-export`, `verify-export`, `compact` (`PRAGMA incremental_vacuum` +
  passive WAL checkpoint), `migration-history`, `verify-embedder`, `trace`,
  `dump-schema`, `dump-row-counts`, `dump-profile`, `dump-mutations`,
  `orphan-provenance`, `warm-cache`, `recompute-mean`, `gpu`, `reranker-gpu`,
  `platform`, `cuda-allocator`, and `cuda-libraries`.
- `fathomdb recover --accept-data-loss <sub-flag>` — the only lossy
  root: `--truncate-wal`, `--rebuild-vec0`, `--rebuild-projections`,
  `--complete-erasures`, `--excise-source <id>`,
  `--excise-collection`/`--excise-record-key`.
- `fathomdb migrate` (`--backup-dir <dir> [--allow-current]`,
  `--plan | --dry-run [--allow-current]`, or `--restore <backup>`) — explicit
  offline Schema `37 -> 38 -> 39 -> 40` upgrade for quiescent committed Schema
  37/38/39 stores; preserves `phase='queued'` erasure requests while failing
  closed on active/incomplete erasure fences or dangling edges, writes a
  SHA-256-verified backup, records steps in `_fathomdb_schema_migrations`, and
  runs post-upgrade `check-integrity --full`.
  Applications can also opt into the same verified upgrade at open via
  `Engine.open(..., migrate=True, migrate_backup_dir=...)` (`OpenOptions::with_migrate`
  in Rust), while default opens remain strictly `CurrentOnly` and restore
  remains CLI-only.
- `fathomdb export` / `fathomdb import` — streaming `fathomdb.logical-export/v2`
  logical export (`dir` or POSIX USTAR `.tar`, `--include-vectors`,
  `--include-audit`, refusing `phase='queued'` erasures) and import into a
  fresh Schema 40 store (`--reuse-vectors`, `--auto-vacuum incremental|none`).

In addition, all three application SDKs expose governed `backup`
(`VACUUM INTO` hot snapshot + `.sha256` sidecar) and `compact` (bounded
incremental freelist reclamation + passive WAL checkpoint).

Engine errors from the SDK carry recovery hints (notably
`CorruptionError.recovery_hint_code`); operators dispatch on the
hint code, not the message.

The CLI is **operator-only** — it does not mirror the SDK application
surface. There is no `fathomdb search` / `get` / `list`.

**Erasure does not require the CLI.** Since 0.8.20 the SDK ships
`purge` (one governed node, by `logical_id`) and `erase_source` (every
row from one provenance), so an embedded consumer with no `fathomdb`
binary on `PATH` can discharge a deletion obligation. The CLI seam
`fathomdb recover --accept-data-loss --excise-source <id>` remains, and
is the *only* route into the engine's reserved `_`-prefixed provenance
namespace. See [Erasure](../operations/erasure.md).

## See also

- [Quickstart](../getting-started/quickstart.md)
- [Reference — Errors](../reference/errors.md)
- [Reference — CLI](../reference/cli.md)
- [Compatibility](../compatibility/index.md)
- [Erasure](../operations/erasure.md)
