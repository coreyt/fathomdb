---
title: Projections Subsystem Design
date: 2026-04-30
target_release: 0.6.0
desc: FTS and vector projection model, projection status, and freshness wiring
blast_radius: FTS/vector derived state; REQ-008, REQ-013, REQ-014, REQ-015, REQ-029, REQ-055, REQ-059
status: locked
---

# Projections Design

This file owns derived FTS/vector state, projection status semantics, and the
relationship between canonical writes, terminal projection states, and
`projection_cursor`.

## Current worker and generation model

The primary writer commits canonical/FTS state and schedules projection work.
Projection workers use their own SQLite connections for vector publication;
their `BEGIN IMMEDIATE` commits are serialized by the shared `commit_gate`, so
there is never more than one SQLite write transaction even though publication
does not run on the primary writer connection.

**Schema 39 / `ADR #103` partitioned visibility (0.8.32 Slice 41):** Background
vector projection commits enter `VisibilityCoalescingGuard` when
`projection_batch_has_no_custom_triggers` holds, advancing only the partitioned
`(scope, 'vector_ready:' || kind)` and `(scope, 'vector_ready_all')` watermarks
in `_fathomdb_scope_visibility_watermarks` so background vector publication for
a disjoint `(scope, kind)` does not drift unrelated frozen read contexts.
`global_struct_gen` / `global_struct_nonce` on `_fathomdb_read_visibility_state`
advance only on structural changes such as `mean_vec` pin updates, projection
registry/kind-enrolment changes, or generation transitions.

The immutable serving generation binds declaration identity and membership.
Jobs capture that generation, revalidate it before terminal/sidecar/vec0
publication, and discard stale results after a generation transition. Receipt
correlation stores the generation current at commit and is never rebound to a
later generation. Generation status and receipt-keyed mutation status are pure
reads; they report corruption or unavailability and never repair state.
Likewise, a populated current database with no generation history/current
singleton is corrupt on open; current admission does not synthesize an
upgrade-era generation authority.

Body-bearing derived edges committed through `Engine::actuate` enter this same
scheduler, terminal-state, generation, and publication path. Their receipt's
pending cursors are correlation metadata, not a second work queue.

## Push model

0.6.0 projections are eager and post-commit:

1. the canonical write commits first
2. the scheduler dispatches projection work after commit
3. vector rows commit later on success
4. terminal failure is recorded durably and the cursor still advances past that
   batch

Canonical and FTS visibility are immediate at write commit. Vector visibility
is governed by terminal projection state and tracked per `(scope, kind)` via
`vector_ready:<kind>` / `vector_ready_all` watermarks in Schema 39.

## Terminal states

Projection status is a three-state runtime view:

- `Pending` — canonical write accepted; terminal projection outcome not yet
  reached
- `Failed` — retries exhausted for the batch; no vector projection was
  materialized for that batch
- `UpToDate` — vector projection for the relevant cursor is committed

`projection_cursor` advances only on terminal outcome (`UpToDate` or `Failed`),
never for in-flight work.

## `projection_failures`

After the fixed retry budget is exhausted, 0.6.0 records one durable failure
event in the op-store `projection_failures` collection.

Storage class:

- collection kind = `append_only_log`
- authoritative table = `operational_mutations`
- rows survive restart and remain available for diagnosis

The failure row is an audit record, not a durable work queue. Restart does not
implicitly clear it or convert it back into pending work once the cursor has
advanced past the failed batch.

## Regenerate workflow

The accepted operator workflow name is **regenerate**, but in 0.6.0 it is
implemented by the existing recovery surface
`fathomdb recover --accept-data-loss --rebuild-projections`; there is no
separate top-level `regenerate` CLI verb.

Workflow contract:

1. failure is recorded durably in `projection_failures`
2. normal reads continue, with vector freshness lag explainable by failure
   status
3. operator explicitly invokes the regenerate workflow
4. regeneration rebuilds projections from canonical rows, not from previously
   failed vector rows

This keeps projection retry policy fixed and automatic behavior narrow, while
still giving operators a concrete repair path.

## Restart and pending selection

Pending work is rediscovered from durable canonical/generation/terminal state;
there is no standalone durable queue table. The projection watermark is not a
complete pending predicate: eligible stranded work can exist below it. Bounded
selection excludes terminal failures and in-flight claims, retains current
eligibility and uses the configured admission/scan limit. Offset/page work does
not grow with the whole pending backlog before selecting that bounded batch.
Without a provider, dense work remains pending rather than falsely completing.

Terminal failure audit is distinct from current pending selection. Restart does
not silently retry exhausted failures; explicit regenerate remains the operator
path, with the provider-free dense-rebuild limitation documented by the embedder
owner. Generation and membership are revalidated before publication.

## Nested-source projections

Declared projections may extract scalar values from nested paths inside a node's
canonical JSON body (steward ledger `seq-242` / `b15-nested-source-projections`,
successor to
[OPP-12/C-1 converged contract](record-lifecycle-protocol/OPP-12-C1-converged-contract.md),
formerly `nested-source-projections.md`):

- **Declaration & path grammar:** `ProjectionSpec` accepts an additive `source:
  Path([...])` of ordered literal JSON object-member segments (not JSONPath).
  Each segment is non-empty and forbids `"`, `\`, and ASCII control characters
  so it encodes safely into SQLite's quoted-member JSON path form. Omitted
  `source` retains direct top-level lookup.
- **Scalar extraction & type-collapsed equality:** Each declared source yields
  at most one terminal JSON scalar encoded in canonical text (verbatim strings,
  SQLite `CAST AS TEXT` decimals, `true`/`false`). Missing paths or `null`
  produce no row and match no equality predicate. Terminal objects or arrays
  fail with a typed `WriteValidation` error and roll back the write or
  `configure_projections` transaction. HITL (2026-08-04) explicitly accepts
  type-collapsed canonical-text equality (`"1"` and `1` compare equal).
- **Public query surface:** `SearchFilter.attributes` (`Vec<(String, String)>`
  and Python/TS ordered-pair equivalents) applies an AND of existential equality
  predicates over `Filterable` projections; converting a `SearchFilter` with
  attributes into the unified `Filter` grammar fails with `InvalidFilter`.
  `search_projected_text` performs lexical FTS5 search over one `Searchable`
  projection (`-bm25` score, `branch=Text`, `soft_fallback=None`, ordered by
  `bm25` ascending then `write_cursor` ascending) under standard validity,
  lifecycle, and attribute filters. The projection name—never a raw body path—is
  the public query key.
- **Lifecycle & compatibility:** Derived attribute, property, and property-FTS
  rows are replaced transactionally on write and cleaned up on rewrite, delete,
  purge, erasure, and reconfiguration. Changing a registered `source` requires
  an explicit drop; new declarations use additive schema metadata and backfill
  inside `configure_projections` without rewriting canonical bodies.
