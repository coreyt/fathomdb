---
title: FathomDB 0.8.34 release scope — full multi-version data migration and personal agent enablement
status: PROPOSED
target_release: 0.8.34
date: 2026-11-21
---

# FathomDB 0.8.34 release scope

## Theme

Deliver FathomDB's **full, crash-resilient multi-version schema and data
migration contract** across `0.8.30` (schema 37), `0.8.31`, and `0.8.32`
databases — generalizing the minimal 37→38 helper introduced in `0.8.31` — and
enable local personal agents (**Hermes, OpenClaw**, and similar
local-first agents) to adopt FathomDB cleanly as their primary database.

## In scope

### 1. Full controlled data migration from `0.8.30`, `0.8.31`, and `0.8.32`

- **Policy ADR and guard update**:
  - Author an ADR superseding `ADR-0.8.26-breaking-v1-contract-and-fresh-database-boundary.md`
    to formalize FathomDB's standing forward-migration contract (explicit
    `fathomdb migrate` verb, mandatory backup/verification, atomic transaction +
    `PRAGMA user_version` step-up, deterministic projection rebuild, and
    post-migration integrity verification).
  - Update `AGENTS.md` § 10 and `scripts/agent-lint-migrations.sh` to distinguish
    forbidden ad-hoc rewrite-era shims from tested, versioned forward
    migrations.
- **Migration execution path (`37 -> 38+ -> current` and `38+ -> current`)**:
  - Deliver `fathomdb migrate <db>` — distributed directly via the lockstep
    `fathomdb-cli` PyPI binary wheel established in `0.8.31` so Python-only
    agent installs (`pip install` / `uv tool install`) upgrade with zero Rust
    toolchain — and evaluate an opt-in SDK/open upgrade path that:
    1. Refuses active locks or corrupt inputs cleanly before touching the store.
    2. Creates a verified pre-migration backup (or requires explicit caller
       confirmation of an external backup).
    3. Applies deterministic schema/data steps atomically inside
       `BEGIN IMMEDIATE`, preserving all canonical nodes, edges, properties,
       scopes, revisions, provenance links, source dependencies, closures,
       operational collections, and queued erasure state.
    4. Rebuilds affected derived projections cleanly and runs full post-upgrade
       integrity verification (`fathomdb doctor full-integrity`).
- **Public logical export / import (`fathomdb export` / `fathomdb import`,
  `fathomdb.logical-export/v2`)**:
  - Ship streaming cursor-free NDJSON + `manifest.json` export/import via the
    lockstep `fathomdb-cli` PyPI wheel alongside `fathomdb migrate` (extending
    `logical_export.rs`'s internal `v1` JSON seam to a streaming `v2` container
    preserving `scope`, outside-`body` `properties`, app-declared vector kinds,
    `non_canonical_terminal_cursors`, `_fathomdb_dependency_closures`,
    provenance/dependencies, operational collections/state, and causal
    `full-history` order; fail-closed on unfinished erasure obligations; see
    [schema-management design](../../design/schema-management/design.md) and
    [carbon-medium review](../../notes/production-readiness/schema-management-review-carbon-medium.md)).
  - Support opt-in `--include-vectors` (packed uncentered `vectors.f32.bin` +
    `_fathomdb_vector_spans` + `EmbedderIdentity`, never `embedding_bin` or
    `mean_vec`), defaulting FathomDB-to-FathomDB import to re-embedding with an
    opt-in same-`EmbedderIdentity` `--reuse-vectors` fast path (computing
    `mean_vec` when `>= 256` rows + `embedding_bin` and verifying open-time
    equivalence probes).
- **Tier 2 Day-2 Operations Foundations (added `2026-11-29`):**
  - **In-process hot backup (`Engine::backup(out)` via `VACUUM INTO 'path'`) &
    streaming restore/verify (`PR-03` Phase A):** Run `VACUUM INTO` on a pooled
    `query_only=ON` WAL reader connection without blocking live readers/writers,
    stream SHA-256 hashing in `64 KiB` chunks in `safe-export` (eliminating
    full-DB RAM buffering), and ship verified restore + `verify-export`
    (out-of-process live CLI `safe-export` & Litestream navigation follow in
    `0.8.37` alongside cross-process read-only coexistence).
  - **Safe, hot disk-space reclamation (`PR-05`):** Enable
    `PRAGMA auto_vacuum = INCREMENTAL` on fresh Schema-40 bootstraps and
    `fathomdb import` targets, and expose bounded online
    `Engine::compact(max_pages)` / `fathomdb doctor compact` running small-batch
    `PRAGMA incremental_vacuum(N)` + `PRAGMA wal_checkpoint(PASSIVE)` (hard ban
    on live full in-place `VACUUM`; preserving `PRAGMA secure_delete = ON` GDPR
    zeroing before truncation).
  - **Resumable 10k-bounded & offline unbounded `doctor data-plane-integrity`
    (`PR-04`):** Retain the `10,000` work-unit bounded mode with an opaque
    resume cursor (`--resume`), add an explicit offline `--unbounded` full-store
    audit mode for >10k-row migrated databases, and repair the `check-integrity`
    no-op flags / full-findings corruption oracle.
- **Zero-behavior-change CLI / schema / engine-root hotspot splits (Slice 10)**:
  - Split `fathomdb-cli/src/lib.rs` into
    `cli/{args,doctor,recover,migrate,export,output}.rs`, split
    `fathomdb-schema/src/lib.rs` into `schema/{mod,migrations,manifest,triggers}.rs`,
    and thin `fathomdb-engine/src/lib.rs` into focused handle/admin modules
    (updating `dev/tools/module-boundary-gate/src/config.rs`) as Slice 10 builds
    the generalized migration and export engine.
- **Real historical producer qualification**:
  - Qualify migrations against **closed golden `0.8.30` (schema 37)**,
    **`0.8.31` (schema 38+)**, and **`0.8.32`** databases created by the actual
    published artifacts — including active/superseded rows, properties, scopes,
    provenance, dependencies, operational state, and queued erasure.
  - Test crash/interruption mid-migration (proving clean rollback and recovery
    from pre-migration backup with zero silent corruption).
  - Document the forward compatibility and upgrade policy clearly in
    `docs/operations/` and `docs/compatibility/`.

### 2. Local personal agent enablement (Hermes, OpenClaw, and generic local agents)

- **Turnkey personal-agent integration kits / reference adapters**:
  - Provide tested integration adapters, read+write MCP server profiles, and
    starter templates targeting **Hermes, OpenClaw**, and a generic
    local-agent blueprint mapping:
    - conversation turns, long-term preferences, and factual claims (plain-text
      `body` + outside-`body` typed properties);
    - property-rich entity and relationship graphs with temporal supersession
      and historical replay;
    - workflow checkpoints (`operational_state` / `latest_state` via SDK or
      MCP);
    - engine-enforced caller/persona scoping (separating user statements, agent
      inferences, and external tool/policy sources); and
    - user-initiated correction and erasure (`purge` / `erase_source`).
- **Personal-agent operational ergonomics (incorporating `0.8.30`–`0.8.32`
  field lessons)**:
  - Smooth zero-friction local install (`fathomdb`, `fathomdb-cli` PyPI wheels,
    and `fathomdb-mcp`) and offline embedder cache management.
  - Predictable idle memory footprint (`release_models()` and clean lifecycle
    guidance for long-running local daemons).
  - Documented and tested single-writer / multi-reader coordination patterns
    (agent SDK writer + MCP reader/writer + Inspector inspection).
  - Portable local backup/export and live upgrade proof on real closed `0.8.30`
    and `0.8.31` databases upgraded directly to `0.8.34`.
  - Tested **Postgres + `pgvector` exit recipe** and **multi-database combine
    workflow** (explicit conflict policies for `logical_id`/`source_id`/`scope`
    and erasure-resurrection blocking) in `docs/operations/`, eliminating
    pre-1.0 data lock-in concerns for personal-agent and application adopters.

## Out of scope

- Migration from pre-`0.8.30` prototype formats (`SCHEMA_VERSION < 37`).
- Multi-tenant cloud/networked server mode (FathomDB remains local-first
  embedded + local stdio MCP).
- Publishable competitive benchmark campaigns (allocated to
  [0.8.35](../0.8.35/scope.md)).
