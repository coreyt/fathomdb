---
title: Engine Subsystem Design
date: 2026-11-26
target_release: 0.8.32
desc: Current open, connection, write, projection, cursor, identity, and close design
blast_radius: fathomdb-engine runtime/writer/reader; interfaces/*.md; requirements and acceptance engine intersections
status: ACTIVE
---

# Engine design

This file owns the current engine runtime and storage coordination contract.
Public language spelling remains in `dev/interfaces/`; error variants remain in
[`errors.md`](errors.md); embedder identity and mean centering remain in
[`embedder.md`](embedder.md); and projection generations remain in the maintained
[`projections.md`](projections.md) and [`recovery-0.8.25.md`](recovery-0.8.25.md) owners.

## Open path

Public 0.8.32 open is fresh-only (with opt-in `OpenOptions::create_if_missing`
defaulting to `true`; setting `false` refuses missing or zero-length paths with
`DatabaseNotFound` before embedder/CUDA initialization and without creating
lock/database files). A missing or zero-length path (when `create_if_missing`
is `true`) is bootstrapped directly to schema 39. A nonempty database is
accepted only when its `PRAGMA user_version` is exactly 39; every other version
returns `IncompatibleSchemaVersion` before product mutation. Public open does
not run an in-place migration ladder (offline Schema 38 → 39 upgrades run via
`fathomdb migrate`).

Admission canonicalizes the database namespace, acquires the persistent
sidecar lock, configures SQLite for WAL operation without
`locking_mode=EXCLUSIVE`, classifies/bootstrap-validates the file, runs the
always-on corruption and stored embedder-profile checks, prepares the runtime
embedder, and starts readers and projection workers. The sidecar lock prevents
two first openers from racing bootstrap. Detailed corruption stages and codes
are owned by [`errors.md`](errors.md); schema construction remains owned by the
schema crate.

### Untrusted-file posture

Open treats the path as untrusted structured input. It fails closed on a
noncurrent schema, malformed header/schema state, WAL-replay failure, or stored
embedder-identity inconsistency. It neither treats a legacy database as fresh
nor rewrites it into the current format. Operator inspection and recovery use
the boundaries in [`recovery.md`](recovery.md).

## `Engine.open` success result

Open returns a live engine plus an `OpenReport`. The report includes schema
before/after facts, migration-step reporting (the schema construction steps on
a fresh bootstrap and an empty list when reopening a current database),
embedder warmup timing, and current startup events.
Interface documents own binding access and casing; migration and embedder
designs own the meaning of their report fields.

## Writer / reader split

The live engine has three connection roles:

- `Engine.connection` is the mutex-serialized primary caller writer used by
  accepted writes, admin configuration, and synchronous operator maintenance;
- projection workers each use their own connection, do expensive embedding
  outside the critical section, and serialize their write commits through the
  shared `commit_gate`; and
- `ReaderWorkerPool` owns multiple read connections and executes read work in
  DEFERRED transactions rather than behind the primary writer mutex. Each
  worker keeps its connection for life and tracks its own per-connection
  `PRAGMA data_version` alongside a shared `CachedProjectionGenerationStatus`
  carrier guarded by a monotonic cache-epoch counter (`Gate1-D10`, paired with
  `(data_version, total_changes)` tracking on `Engine.connection`) so
  `search(..., explain=true)`, `search_frozen(..., explain=true)`,
  `search_with_evidence`, and query-seeded `graph_expand` share one unified
  snapshot boundary helper and hit the scope-partitioned status cache in `O(1)`
  at steady state without cross-connection cache thrash or stale concurrent
  overwrites while still invalidating immediately on internal, projection, or
  external writes. Dispatch hands a read to an idle
  worker when one is waiting, and waits on the round-robin worker only when
  every worker is busy, so a slow read does not delay reads while another
  worker is idle (EP-18 part A).

SQLite still permits one write transaction at a time. The explicit primary
writer mutex and projection `commit_gate` make the engine's ordering and
maintenance invariants visible without pretending that all work uses one
dedicated writer thread. Admin configuration uses the primary writer path; it
is not arbitrary caller-supplied SQL and does not bypass admission or commit
coordination.

## Canonical identity and supersession

Canonical node and edge identity has two forms:

- a nullable caller-supplied `logical_id` identifies a governed entity across
  revisions; and
- the engine-assigned `write_cursor` identifies the physical stored revision
  position and is also the current row-identity carrier.

Callers do not supply a separate canonical `row_id`. Anonymous inserts may
leave `logical_id` null. For governed rows in Schema 39, the active uniqueness
constraint is on `(scope, logical_id)` (default single-scope `scope = ''`),
separately for nodes and edges; `kind` is payload classification, not part of
identity. A new revision may therefore change kind while superseding the prior
active revision with the same `(scope, logical_id)`.

Supersession appends the new physical revision and marks the previous active
revision inactive in the same transaction. Edges reference logical endpoint
IDs; a missing or superseded active endpoint is counted, not silently repaired.
There is no public restore operation. `purge` and source erasure are deletion
operations and cannot reactivate history.

Search results expose a typed public `IdSpace`, which is distinct from the
internal positional `write_cursor`. The two must not be conflated in binding or
pagination code. Direct logical lookup (`read.get` / `read.get_many`) with
`include_superseded = true` avoids scanning `canonical_nodes` by emitting a
zero-schema-change `UNION ALL` over existing
`canonical_nodes_scope_logical_active_idx` and
`canonical_nodes_scope_logical_sup_idx`, performing max-`write_cursor`
tiebreaking in Rust (no SQL `ORDER BY write_cursor`), and gating
`read_eligibility_sql` on `has_source_dependencies`.

## Batch submission semantics

`Engine.write(&[PreparedWrite])` validates a batch before commit-sensitive
work. An accepted batch executes in caller order inside one SQLite transaction;
mixed canonical and operational-store writes either all commit or none do.

Each written row receives its own monotonically increasing cursor. The
`WriteReceipt` returns:

- `row_cursors`, one-to-one with input order;
- `cursor`, the batch high-water cursor (the final row cursor); and
- `dangling_edge_endpoints`, the informational count of edge endpoints that
  did not resolve to an active node at commit time.

Projection jobs are published only after the canonical transaction commits.
No public partial-success batch contract exists.

## Cursor contract

`write_cursor` is a monotonically increasing committed-row position. It backs
physical revision identity, stable ordering, pagination/high-water boundaries,
and projection source positions. A batch of N rows receives N consecutive
positions; the batch receipt's `cursor` is the last one.

Projection progress has separate generation/readiness authority. A canonical
write cursor therefore does not claim that asynchronous vector work is already
visible. Frozen reads authenticate the canonical boundary and surface-relevant
dependency/projection partitions (`ADR-0.8.32` `#103` `ReadSurface`-selective
validation on Schema `39+`, where `OperationalState` and `CanonicalPage`
intentionally skip unrelated dependency/projection partitions).

## Projection maintenance

Lexical projections are maintained transactionally with canonical writes.
Dense projection is asynchronous: committed source state becomes vector-ready
only when the owning projection generation records a successful current
outcome. Failed or stale work is explicit state, not silent eligibility.

Dense rows share the engine-created runtime-dimension `vector_default` vec0
table with 64-row chunks and native `scope`, lifecycle, and validity metadata. Authority and
recovery metadata live in `_fathomdb_vector_rows`, the projection registry, and
generation tables. `_fathomdb_vector_spans` records UTF-8 head coverage per
vector row; vector IDs need not equal canonical cursors. The current design does not create one vector table per
kind; `scope`, `source_type`, and `kind` distinguish governed rows inside the shared
projection.

Projection workers may compute concurrently, but their commits are ordered by
`commit_gate`. Mean pinning and manual mean recomputation use that same gate so
no centered/uncentered vector commit can interleave with the unique
requantization transaction.

## Operational store

Operational collections, append-only mutations, latest state, canonical rows,
and projections live in the same SQLite product database. Typed
`PreparedWrite` variants, rather than raw SQL, cross the engine write boundary.
Declared payload validation occurs before commit; operational rows may commit
atomically with canonical rows in the same batch.

The operational API is a logical surface, not a second database, and it does
not weaken the single product namespace, durability, or close rules.

## EngineConfig ownership

Engine configuration controls runtime behavior; interface documents own the
exact Rust/Python/TypeScript spellings and conversion precedence. Adding a
public knob requires all supported bindings in the same slice. Configuration
does not select a legacy schema, enable automatic recovery, supply vector
identity strings, or expose raw SQL.

The runtime settings below resolve and validate before filesystem, lock,
provider, SQLite or worker work. Rust owns the effective defaults and final
range/capacity checks; the SDKs may reject malformed input earlier without
changing the accepted values. `EngineOpenError::EngineConfiguration` reports
invalid values or native-width derived-capacity overflow. Process-wide SQLite
mode failures remain `EngineOpenError::RuntimeConfiguration`.

| Setting | Accepted values; default | Consuming effect |
| --- | --- | --- |
| `scheduler_runtime_threads` | `1..=64`; `2` | Exact projection worker and worker-owned connection count; active plus queued projection rows and each scan are bounded by `64 * workers`. |
| `embedder_pool_size` | `1..=64`; `5` | Exact provider worker count and simultaneous-call ceiling; waiting queue holds `4 * workers`. Without a provider there is no embed worker or queue. |
| `embedder_call_timeout_ms` | `1..=u32::MAX`; `30_000` ms | One absolute queue-plus-service deadline per call or batch across all production inference routes. |
| `provenance_row_cap` | `0..=2^53-1`; `1_000_000` rows | Bounds retained provenance after write and actuation commits; zero disables retention. |
| `slow_threshold_ms` | `0..=2^53-1`; `100` ms | Operation and SQLite-statement slow signals when elapsed time is strictly greater than the threshold. Zero accepts every positive duration. |
| `sync_mode` | `Option<SyncMode>` (`Normal` \| `Full`); `None` -> `SyncMode::Normal` | Applies `PRAGMA synchronous = NORMAL` (`1`, default) or `FULL` (`2`, opt-in) across the primary writer and every projection-worker, runtime, dispatcher, and probe connection on open and reopen (`ADR-0.8.32` `#101`). |

`sync_mode` is fixed per open handle and is not persisted in the database file.
`SyncMode::Normal` guarantees zero corruption and checkpoint-bounded atomic
prefix recovery (un-checkpointed volatile-cache commits may roll back atomically
as a contiguous suffix on power loss); opt-in `SyncMode::Full` issues per-commit
WAL `fsync` (`SQLITE_SYNC_FULL`) for strict zero loss of every client-acknowledged
commit on an `fsync`/`FLUSH`/`FUA`-honoring local POSIX filesystem (such as
`ext4` with barriers/`data=ordered`). Network filesystems lacking reliable
`flock`/`fsync`, flush-ignoring write-back caches, silent hardware media
corruption, and `.lock` bypass fall outside automatic `Engine::open` recovery.

The additional CUDA pool fields are process-wide settings described in
[`embedder.md`](embedder.md) and the interfaces. `query_stop_words` is an
open-only query compiler setting, with a hash reported on open/traces.
`physical_erasure_policy` is persisted: omitted honors reopen policy and defaults
new stores to Autonomous; an explicit conflicting request refuses open.
[`Explicit maintenance`](explicit-maintenance-erasure/contract.md) owns queue,
exclusive-window, durable-debt and fence semantics. Its owned maintenance handle
excludes ordinary readers/writers/admin/projection work; closing it releases
temporary ownership without forgiving activated debt. Current storage is Schema 39
for both policies, with no migration-on-open or immediate-revocation/deadline guarantee.

The reader pool remains eight dedicated workers and is not controlled by
either executor setting. The primary writer and projection `commit_gate`
ownership remain as described above. Embed admission and route outcomes are
owned by [`embedder.md`](embedder.md) and [`errors.md`](errors.md).

The exposed configuration value is the immutable requested-open snapshot, not
a live effective-value view. The existing slow-threshold control may change
the effective threshold after open without rewriting that snapshot. Bindings
must prevent caller alias mutation; TypeScript therefore clones and freezes
the supplied object and exposes readonly fields.

## Close path

`Engine.close` is explicit and idempotent. It has two phases; database
quiescence waits for active SQLite operations to reach a safe boundary, so
total close time is not bounded. Its order is:

1. mark the engine closed so new operations observe the typed closing state;
2. cancel queued and pending embed replies, then stop and join the projection
   runtime;
3. shut down and join reader workers after their active operation finishes;
   queued requests are discarded, and each worker uninstalls its profile
   callback and releases its connection;
4. uninstall the primary profile callback and release the primary connection;
5. release test-only connection registration and clear profile callback
   contexts;
6. release the sidecar admission lock after every SQLite owner has exited; and
7. drain embed-only workers against one absolute 30-second deadline that begins
   after database quiescence, then release the engine-owned embedder reference
   when those workers have exited.

Step 6 is load-bearing: readers drain before the primary writer connection so
SQLite's last-handle checkpointer runs on that connection, and the admission
lock remains held until every owned SQLite resource is gone.

Each `sqlite3_profile` callback holds a pointer to a stable, engine-owned
context. Reader workers uninstall their callbacks before releasing their
connections; the primary callback is uninstalled before the primary
connection closes; only then are the contexts freed. The Python logging
adapter's delivery worker is binding-owned, not an engine worker. Explicit
`PyEngine.close()` disables and detaches its subscription before native close;
native close does not wait for an arbitrary Python handler. On implicit
`PyEngine` destruction, Rust field drop order may release the native engine
before the logging slot detaches. The Python adapter's profile callback in
that path can only enqueue a record; the logging slot then disables and
detaches it when dropped. The callback transport and reentry rules are owned by
[`bindings.md`](bindings.md) § 8; the engine subscriber's panic boundary is
owned by [`lifecycle.md`](lifecycle.md).

An unfinished provider worker owns no SQLite state. `close` returns
`EngineError::Scheduler` while one remains, and a later call succeeds after it
exits. Concurrent calls share the teardown and deadline; repeated close and
Drop do not start another budget. Worker-owned accounting continues to count a
provider after the engine is dropped.

Drop/finalizer paths are best-effort safety nets and must not panic. Bindings
preserve a bounded provider drain even when application code omits an explicit
close; explicit close remains the only path that can report shutdown failure.

During open, the post-probe startup guard owns the writer, unopened reader
connections, projection runtime, profile contexts, and admission lock until the
engine takes them. A startup error stops the runtime, uninstalls callbacks,
releases SQLite owners and the lock, then drains provider-only workers under
the same one-deadline rule. Cleanup does not replace the original open error.

Historical dedicated-writer-thread, caller `row_id`, per-kind vector-table,
single-cursor-per-batch, restore, and public migration-on-open descriptions are
retained in Git history but are not current 0.8.32 authority.

## Transactional visibility coalescing

The [technical successor ADR](../adr/ADR-0.8.28-transactional-visibility-coalescing.md),
[partitioned frozen-read ADR `#103`](../adr/ADR-0.8.32-frozen-read-additive-stability-and-evidence-eligibility.md),
and `TABLE_MANIFEST` in `fathomdb-schema` own the visibility-trigger manifest
and outer writer admission inventory across all 20 trigger-bearing tables
(`8` scope-bearing: `cn, ce, ar, sv, sl, sd, dc, os`; `5` row-owned:
`ca, vr, vs, pt, cpv`; `7` global metadata: `oc, pr, vk, ep, pg, pc, ps`). An owned IMMEDIATE transaction — generalized across all non-`AdminSchema` write
batches (canonical, `OpStore` `AppendOnlyLog`/`LatestState`, and mixed
`[Node/Edge, OpStore]` batches retaining `('up_to_date', 'non_canonical')`
terminal cursors and `advance_projection_cursor` without deadlocks), plus
`actuate`, `record_lifecycle::transition`, `purge_inner`, and `excise_source`
(gated on `canonical_batch_has_no_custom_triggers` /
`guard_canonical_custom_triggers`), alongside `projection_commit` (gated on
`projection_batch_has_no_custom_triggers` / `guard_projection_custom_triggers`,
which additionally guards `vector_default`) — arms the persisted integer marker
(`coalescing = 1`), retains fresh fence reads and mapping cleanup, explicitly
upserts only the touched `(scope, partition_kind)` rows in
`_fathomdb_scope_visibility_watermarks` (and `(global_struct_gen, global_struct_nonce)`
only on global structural mutations such as `mean_vec` pin or projection
registry/generation changes), and atomically advances the checked global
`_fathomdb_read_visibility_state.(generation, state_nonce)` while clearing the
marker before commit. By contrast, `physical_erasure::{sanitize_unit,
prepare_redacted, finalize}` run uncoalesced: `sanitize_unit` and
`prepare_redacted` touch zero visibility-trigger tables (only
`_fathomdb_erasure_requests`, FTS5 shadow tables, and `_fathomdb_open_state`),
while `finalize` updates `_fathomdb_dependency_closures` under its scope-local
`dc_au` trigger (`OLD.scope`/`NEW.scope` `scope_dependency` +
`scope_destructive`). Raw uncoalesced (`coalescing = 0`) SQL triggers fail
closed per table class (scope-local on scope-bearing tables; DB-wide
`global_struct` on row-owned/global tables). Missing, malformed, or
committed-armed state refuses writer/frozen binding admission. Native trigger
execution is checked but never toggled, preserving compiled SQLite programs
across the owned interval. Transaction rollback owns cleanup; no destructor
SQL can create an autocommit disarm.
