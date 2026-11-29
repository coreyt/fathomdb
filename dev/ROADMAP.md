---
status: ACTIVE
scope: post-0.8.32
updated: 2026-11-29
---

# FathomDB Roadmap

Start here for active release placement, deferred scope, review checkpoints,
and preserved backlog.

The [product hygiene roadmap](hygiene-roadmap.md) tracks cross-release
correctness, quality, performance, and qualification risks separately from this
release schedule.

This is a roadmap, not implementation authority. Release placement is owned by
[`plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md`](plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md).
A release becomes executable only when it has an approved plan, release-state
file, and board. Public publication always requires a distinct explicit HITL
decision.

## Current position

- **Active release lookup:** Run `python3 scripts/release-current.py` for the
  authoritative live release state and board.
- **Latest published public release:** **`0.8.32`** (`v0.8.32`, published
  `2026-11-28`, Schema `39`): engine-enforced caller `scope` & write authority,
  production read+write `fathomdb-mcp` (7/9 tools, 3-channel distribution),
  opt-in bulk writes, WAL `sync_mode`, Inspector `0.3.0` active-`scope` UI, and
  `dm-flakey` durability + fuzzing. See [0.8.32 plan](plans/0.8.32/plan.md),
  [state](plans/release-state-0.8.32.json), and
  [board](plans/runs/STATUS-0.8.32.md).
- **Latest internal hygiene release (`0.8.33`, complete):** **`0.8.33`** was an
  internal-only, non-deployed repository and workstation hygiene release
  (workstation cleanup, `dev/` sediment detox + advisory loud-warn
  `scripts/check-dev-hygiene.sh`, `dev/interfaces/` capability-contract
  refactor, `scripts/` consolidation & verify optimization, and Rust
  integration-test binary grouping). It merged cleanly to `main` with zero
  Axis-W bump, zero `v0.8.33` tag, and zero publication. See
  [0.8.33 closeout](plans/0.8.33/CLOSEOUT.md), [plan](plans/0.8.33/plan.md),
  and [scope](plans/0.8.33/scope.md).
- **Rolled-forward public OSS scope:** The public OSS documentation overhaul,
  automated docs/recipes, and Rust MSRV evaluation (`1.95 -> 1.100`) are
  preserved verbatim for the next public release in
  [rolled-forward-public-oss-scope.md](plans/0.8.33/rolled-forward-public-oss-scope.md).
- An open todo does not automatically become roadmap scope. Work enters this
  map only when backed by a schedule, draft scope, or explicit backlog record.

## Status vocabulary

| Status | Meaning |
| --- | --- |
| **Reported release blocker** | Defect assigned to a release for reproduction and disposition before publication. |
| **Proposed release scope** | Candidate work assigned to a release for revalidation; not implementation authority. |
| **Review checkpoint** | Decision point to run, defer, or park a preregistered experiment. |
| **Backlog** | Preserved work with no release slot; scheduling requires an HITL decision. |
| **Parked** | Deliberately outside the release path until named evidence or an ADR reopens it. |
| **Requested** | Owner-requested candidate with no release slot yet. |

## Release map

| Release | Status | Theme |
| --- | --- | --- |
| **`0.8.27`–`0.8.32`** | **Published** | Correction-safe erasure (`0.8.27`), Tegra CUDA pool + explicit maintenance (`0.8.28`–`0.8.29`), model release (`0.8.30`), property graph core + offline `37 -> 38` migrate + Inspector `0.3.0` (`0.8.31`), caller `scope` + production `fathomdb-mcp` + bulk writes + `sync_mode` (`0.8.32`, Schema `39`; [plan](plans/0.8.32/plan.md)). |
| **`0.8.33`** | **Complete (internal-only)** | Repository & workstation hygiene, `dev/` detox, `dev/interfaces/` capability contracts, `scripts/` & verify-runtime optimization, Rust test-binary grouping; merged to `main` non-deployed ([closeout](plans/0.8.33/CLOSEOUT.md), [plan](plans/0.8.33/plan.md)). |
| **Next public OSS release** | **Rolled forward** | Public OSS readiness, MkDocs overhaul, architecture guides, CI-tested recipes, and MSRV evaluation ([rolled-forward scope](plans/0.8.33/rolled-forward-public-oss-scope.md)). |
| **`0.8.34`** | **Planned** | Full crash-resilient multi-version `fathomdb migrate` (`0.8.30+`) and local personal-agent enablement ([plan](plans/0.8.34/plan.md)). |
| **`0.8.35`** | **Planned** | Publishable scale/latency benchmarking and competitive evaluations ([plan](plans/0.8.35/plan.md)). |
| **`0.8.36`** | **Proposed** | `cargo-nextest` evaluation for per-test OS process isolation in `fathomdb-engine/tests/` and retiring the `TC-74` serial `--test-threads=1` floor ([scope](plans/0.8.36/scope.md)). |
| **`0.9.0`** | **Planning only** | Post-`0.8.x` product identity and next major release; Vercel UI SDK research and agent data interfaces preserved in [0.9.0 backlog](plans/0.9.0/backlog.md) (`seq-404`). |
| **Post-1.0, pre-2.1** | **Backlog** | ANN indexing (`HNSW`/`IVF`/`DiskANN`) for 100k/1M vector-latency tiers. |

## Experimental review checkpoints

Promotion from any checkpoint requires requirements, acceptance criteria,
design, TDD, and verification:

- **Candidate selection & associative retrieval:** entity/alias expansion,
  complementary-evidence selection, MMR/diversity beyond accepted `A0`,
  associative PPR/graph diffusion, and automatic profile routing (only after
  at least two manual profiles show valid held-out gain with inspectable
  fallback).
- **SDK `hints` default:** `hints` is default `true` in MCP and opt-in
  (`default = false`, landed in `0.8.31`) in SDKs; revisit only if measured
  caller value justifies changing the SDK default.
- **Concurrent query coalescing:** evaluate single-flight or GPU batching for
  burst query embeddings only when query embedding becomes a measured
  bottleneck.
- **Overflow-chunking triggers:** chunked embedding beyond the 512-token vector
  cutoff remains parked until a concrete trigger fires (see Requested below).
- **Integrity & release expansion:** full integrity-job orchestration,
  generalized repair planning, and exhaustive scale-by-feature-by-CUDA matrices
  require proof that representative checks miss a material failure.

## Unscheduled product backlog

- **Multi-source dependency semantics:** current profile admits one canonical
  source; multi-source and derived dependency sets (`all_required` /
  `any_surviving`) remain deferred ([architecture v2](design/fathomdb-data-plane-architecture-v2.md)).
- **Governed-surface candidates (unscheduled):** op-store
  `read.state(collection, record_key?)` + current-state scan, touch/last-accessed
  support, `graph.neighbors` label filtering, and a 50-result cap for
  `graph.neighbors`. Each requires governed-surface allowlist review.
- **Caller-selected advanced reads (unscheduled):** manual named profiles,
  specialized time-scoped/changed-fact retrieval, generalized graph/state
  continuation cursors, expanded deterministic exclusion tracing, cross-op
  frozen-snapshot leases, and persisted source-complete evidence replay.
- **Independent evaluation backlog:** `EXP-C` (global-query productization at
  larger corpus cap), `EXP-D` (larger entity-rich eval set, pending HITL spend
  approval), `EXP-E` (fork gate behind `EXP-D`), and fixture-scoped scale
  characterization.
- **Runtime, connection, and read-performance backlog:** maintained in root
  [`ROADMAP.md`](../ROADMAP.md) (SQLite diagnostic-log routing, diagnostics-mode
  heap limits, runtime page-cache provisioning, connection busy timeouts,
  prepared-statement cache sizing, lookaside/page-cache profiling, f32 BLOB
  query-vector transport, Rust binary quantization).
- **Consumer documentation note:** document that opening a stdlib `sqlite3`
  connection to the same file in-process alongside an open FathomDB `Engine` is
  unsafe due to distinct SQLite library copies (separate-process inspection is
  safe).

## Requested (unscheduled)

- **Chunked embedding for long records (requested `2026-10-18`):** the vector
  arm currently embeds only the first 512 tokens; overflow chunking multiplies
  the `O(N)` vector scan and remains parked pending trigger evidence alongside
  embedded-extent guards in `orient` and `EP-17` snippets.

## Parked work

Deliberately outside the release path unless an explicit architecture or
program-direction decision reopens it:

- database-owned query decomposition, synthesis, consolidation judgment,
  answer verification, or abstention;
- arbitrary dependency or liveness languages;
- mandatory frozen snapshots and unbounded browse/trace APIs;
- public projection-work schedulers or generalized repair planners without a
  concrete operational requirement;
- multi-field / per-kind-tokenizer FTS (`0.9.x+`); and
- exhaustive release matrices where representative regression cells suffice.

## Maintenance rule

When placement changes, update [`plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md`](plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md)
or the owning decision record first, then update this roadmap in the same change.
Do not use this summary to bypass release-state, plan, board, review, or HITL
gates.

## Inspector product roadmap

Inspector owns its [engineering index](inspector/README.md),
[ROADMAP](inspector/ROADMAP.md), and
[0.3.0 release notes](../docs/inspector/releases/0.3.0.md). Inspector versioning
is independent of the FathomDB database release ladder.
