---
status: ACTIVE
scope: post-0.8.26
updated: 2026-11-24
---

# FathomDB roadmap after 0.8.26

Start here for future work. This document consolidates the active release
schedule, draft scopes, experimental review checkpoints, and explicitly
preserved backlog into one readable map.

The [product hygiene roadmap](hygiene-roadmap.md) tracks cross-release
correctness, quality, performance and qualification risks separately from
this release schedule.

This is a roadmap, not implementation authority. Release placement is owned by
[`plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md`](plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md).
A release becomes executable only when it has an approved plan, release-state
file, and board. Publishing always requires a separate explicit HITL decision.

## Current position

- **Active release lookup:** Run `python3 scripts/release-current.py` for the
  authoritative live release state and board. As of `2026-11-24`, **`0.8.32` is
  the active release** on `dev/0.8.32` (engine-enforced caller `scope` & write
  authority, production read+write `fathomdb-mcp`, opt-in bulk writes,
  Inspector active-`scope` UI, and `dm-flakey` durability + fuzzing). See
  [0.8.32 plan](plans/0.8.32/plan.md),
  [state](plans/release-state-0.8.32.json), and
  [board](plans/runs/STATUS-0.8.32.md).
- **`0.8.31` is published** (`v0.8.31`, published `2026-11-23`, schema `38`,
  including lockstep `fathomdb-cli` PyPI wheels and matching Tegra CUDA Pages
  artifacts). See [0.8.31 plan](plans/0.8.31/plan.md),
  [state](plans/release-state-0.8.31.json), and
  [board](plans/runs/STATUS-0.8.31.md). Historical `0.8.27`–`0.8.30` snapshots
  below remain for archival continuity until the `0.8.33` repo declutter.
- An open todo does not automatically become roadmap scope. This file includes
  work only when a current schedule, draft scope, or explicit backlog/proposal
  record preserves it.

## Status vocabulary

| Status | Meaning |
| --- | --- |
| **Reported release blocker** | A reported defect assigned to a release for reproduction and disposition; it must be resolved or disproved before publication. |
| **Proposed release scope** | Candidate work assigned to a release for revalidation; not implementation authority. |
| **Review checkpoint** | A date to decide whether to run or promote an experiment; not a product commitment. |
| **Backlog** | Preserved work with no release slot. Scheduling requires an HITL decision. |
| **Parked** | Deliberately outside the release path until named evidence or an architecture decision reopens it. |
| **Requested** | Work the owner has asked to be added, with a recorded reason; no release slot until an HITL decision places it. |

## Release map

| Release | Status | Theme |
| --- | --- | --- |
| **0.8.27–0.8.31** | **Published** | Completed releases (`0.8.31` published `2026-11-23` on schema 38: property graph core Option 1, strict-only write integrity, historical graph `as_of`, lockstep `fathomdb-cli` PyPI wheel, offline `37 -> 38` `fathomdb migrate`, Inspector integration; [0.8.31 plan](plans/0.8.31/plan.md)). |
| **0.8.32** | **Active implementation (`dev/0.8.32`)** | Engine-enforced caller scope & write authority, production read+write `fathomdb-mcp`, opt-in bulk writes, Inspector active-`scope` UI, and hardened durability/fuzzing ([plan](plans/0.8.32/plan.md)). |
| **0.8.33** | **Planned** | Public OSS readiness, repo declutter, automated docs, architecture guides, and CI-tested recipes ([plan](plans/0.8.33/plan.md)). |
| **0.8.34** | **Planned** | Full crash-resilient multi-version `fathomdb migrate` (`0.8.30+`) and local personal-agent enablement ([plan](plans/0.8.34/plan.md)). |
| **0.8.35** | **Planned** | Publishable scale/latency benchmarking and competitive evaluations ([plan](plans/0.8.35/plan.md)). |
| **0.9.0** | Planning only | Define post-0.8.x product identity and the next major release. Vercel UI SDK research and agent data interfaces are preserved in the [0.9.0 backlog](plans/0.9.0/backlog.md) under seq-404. No implementation is scheduled by the program schedule. |
| **Post-1.0, pre-2.1** | Backlog | ANN indexing for the 100k/1M vector-latency tiers. |

## 0.8.27 scope

The source of record is
[`plans/plan-0.8.27.md`](plans/plan-0.8.27.md), with live progress on
[`plans/runs/STATUS-0.8.27.md`](plans/runs/STATUS-0.8.27.md). The original
draft intake is retained as a superseded record with every item dispositioned.

### Release-blocking finding

**F27-01 — source erasure after correction/supersession.** An external
consumer reported that registry FathomDB 0.8.26 could not reliably erase a
source bucket after a revision-pinned correction superseded the original and
wrote a live replacement. `Engine.erase_source(bucket)` raised `StorageError`
even when the associated dependency closures reported `complete`, leaving the
original body and other bucket records stored and retrievable.

The same-bucket case remained locked. In the cross-bucket case, erasing the
replacement bucket first could unlock the original. The consumer truthfully
reported `storage_failed` without claiming erasure or bypassing the public API.

This was a privacy-deletion and authority-boundary risk blocking 0.8.27
publication until resolved with durable evidence. Slice 20 implemented and
reviewed correction-safe erasure on `release/0.8.27` (shipped in `0.8.27`),
providing supported, truthfully reported erasure of buckets containing
superseded revisions and closed dependents for both same-bucket and
cross-bucket replacements without private database APIs.

### Deferred candidate work

| ID | Candidate work | Proof required before promotion |
| --- | --- | --- |
| **D27-01** | Full opt-in cross-operation frozen-snapshot leases with typed mismatch, expiry, unavailable, and drift outcomes. | Moved to 0.8.28 D28-05; proof remains unmet. |
| **D27-02** | Opaque cursors bound to request, snapshot, projection generation, ordering, exclusive key, and expiry. | Moved to 0.8.28 D28-06; proof remains unmet. |
| **D27-03** | Generalized graph pagination and richer `operational_state` continuation. | Merged into 0.8.28 D28-03; proof remains unmet. |
| **D27-04** | Persisted source-complete evidence receipts with eligibility-bound replay and retention/expiry behavior. | Moved to 0.8.28 D28-07; proof remains unmet. |

Constraints:

- All features remain opt-in; ordinary search does not acquire lease overhead.
- A cursor or evidence handle never reveals bytes after visibility,
  eligibility, lifecycle, or erasure changes.
- Public state remains compact and versioned.

## 0.8.28 proposed scope

The source of record is
`plans/0.8.28-draft-scope.md`. D28-01 to D28-07
are caller-selected advanced reads. D28-08 is owner-placed Tegra pool work;
D28-09 to D28-12 are the four owner-placed items from the
[product hygiene roadmap](hygiene-roadmap.md#open-risk-register).
The owner placed filtered direct body FTS in 0.8.28 as D28-14 on 2026-10-13.
Automatic routing is outside this scope; default changes require their own
reviewed contracts and gates.

Owner update (2026-11-03): the [live release plan](plans/plan-0.8.28.md) and
[release state](plans/release-state-0.8.28.json) govern current allocation rather
than the older candidate intake below. Slice 81's erasure-availability POC is
complete; its results do not qualify
a production erasure fix or SLA. The approved CH1 plan
is assigned to Slice 82 (physical correctness/native cost) and Slice 83
(resumability/availability), then Slice 90. HITL resolved the original end-of-83 contract/API decision on 2026-11-04 by
approving [explicit maintenance](design/explicit-maintenance-erasure/contract.md)
and assigning Slice 85, then 90.
Queued eligibility remains unchanged until maintenance; the approved fresh-store
format revision/API are not implemented yet and introduce no numerical deadline.

| ID | Candidate work | Proof required before promotion |
| --- | --- | --- |
| **D28-01** | Manual named-profile configuration and qualification. | At least one non-A0 treatment has a reviewed, reproducible use case. |
| **D28-02** | Specialized time-scoped and changed-fact retrieval. | External-validity evidence shows improvement beyond filtering without truth inference or answer regression. |
| **D28-03** | Rich constrained-graph continuation, replayable path evidence, and richer `operational_state` continuation. | A consumer needs more than the deterministic one-page graph/state result and can state bounded continuation, authorization, and replay semantics for both components. |
| **D28-04** | Expanded deterministic exclusion and not-selected tracing. | A concrete debugging or compliance decision cannot be answered by compact inclusion/degradation output. |
| **D28-05** | Full opt-in cross-operation frozen-snapshot leases. | Compact frozen reads cannot meet a concrete multi-operation consistency need. |
| **D28-06** | Fully request/snapshot/projection/ordering-bound cursors. | A duplicate, omission, or authorization failure is demonstrated under minimal continuation. |
| **D28-07** | Persisted source-complete evidence replay. | A caller needs resolution beyond compact-reference lifetime without weaker authorization. |
| **D28-08** | **Owner-placed (2026-10-07):** adopt the Tegra private CUDA memory pool as the aarch64-Linux integrated-GPU default, with C7 context-reset instrumentation and an upstream cudarc pool primitive. | Requirements, acceptance criteria, ADR, TDD and an AGX Orin qualification against the study's gates, allocation correctness and release first. |
| **D28-09** | **Owner-placed (2026-10-09, Slice 135 rank 1):** qualify in-transaction erasure and WAL interruption; repair any confirmed contract violation. | Controlled fault positions, independent reopened-state and erasure oracles, truthful status and recovery. |
| **D28-10** | **Owner-placed (2026-10-09, Slice 135 rank 2):** improve qualified multi-hop evidence reachability. | Held-out support-set gain by hop count without correctness, provenance or lifecycle regression. |
| **D28-11** | **Owner-placed (2026-10-09, Slice 135 rank 3):** qualify installed CPU–CUDA and Jetson retrieval parity on 0.8.28 release artifacts. | Frozen same-query audit on real hardware; preserve 0.8.27 Slice 117/150 gates. |
| **D28-12** | **Owner-placed (2026-10-09, Slice 135 rank 7):** attribute and conditionally remediate engine vector, hybrid and populated-open latency leads. | Matched stage/CPU/queue and whole-call boundaries; rerun affected cells after a product change. |
| **D28-13** | **Owner-placed (2026-10-11):** consume and publish the patched `coreyt/cudarc` fork for crates.io FathomDB consumers. | One cudarc 0.19 in the graph; no vendored tree; installed `tegra-pool` GPU smoke. |
| **D28-14** | **Owner-placed (2026-10-13):** accept `SearchFilter` on direct node/edge body FTS-only search across Rust, Python, and TypeScript. | Apply metadata and declared attribute eligibility before candidate/result limits; preserve unfiltered ordering, `ReadView`, and no-embedding behavior with real-database tests. |

### Prework: Tegra CUDA memory-pool study

The owner ruled on 2026-10-05 that 0.8.27 ships the aarch64-Linux synchronous
CUDA allocation fallback with early `cuInit` and no memory pool, and that
0.8.28 evaluates a pool against it. The
study plan defines the
evidence. As of 2026-10-07, Phases 0–4 are complete on branch
`archive/0.8.28-tegra-pool-study-2026-10-07`. On the AGX Orin 64 GB the private pool created
at first use passed the allocation, release, cap and performance gates (steady
embed 0.986 of the default pool; 1.93× faster than the synchronous path).
A spot check on the corrected embedder-close fix (now on `release/0.8.27`)
confirmed the result. On 2026-10-07 the owner placed adoption in 0.8.28 as
D28-08 and ruled:

- a co-resident CUDA context reset stays unsupported and documented in 0.8.28,
  which adds instrumentation (context-id detection, a typed
  `cuda_context_lost` error, a diagnostic snapshot, and a characterization
  test) so 0.8.29 can design the survival fix from data;
- early `cuInit` at module load is the Tegra contract: FathomDB creates the
  pool only when its early `cuInit` ran, otherwise uses the synchronous path,
  and never refuses;
- an upstream cudarc PR for the pool primitive is a goal, with every vendored
  patch item tracked to an upstream status and removal path.

The draft scope
holds the full rulings.

## 0.8.30 backlog (historical — completed in `v0.8.30`)

Placed by HITL decision on 2026-10-07. This historical backlog record is
preserved for traceability; the completed [0.8.30 release plan](plans/0.8.30/plan.md),
[state](plans/release-state-0.8.30.json), and
[board](plans/runs/STATUS-0.8.30.md) record its published disposition.

**B30-01 — release the module-level CUDA models.** Todo
`TC-8d3c1cde-97d7-46d5-af50-9cc479da6de7`. The embedder-close fix releases the
engine-owned embedder at `close()`. The module-level batch-CLS embedder and
reranker live in process-lifetime statics instead. They hold about 17 MiB
(reranker) to 143 MiB (with batch CLS) until exit. The amount is bounded and
does not grow, but on integrated GPUs it is host memory. It also keeps a
private CUDA pool from returning to zero reserved.

- Shape: an explicit, opt-in release call in Rust, Python, and TypeScript, not
  automatic idle release. It needs clearable cells, typed errors, and an
  interface-doc or ADR update. Tests cover reload after release, concurrent
  use, and use after release.
- Prerequisite: fix the cudarc `CudaSlice` drop crash after a co-resident CUDA
  context reset first. A runtime release drops CUDA objects on the path where
  that crash occurs. Statics are never dropped at exit today.
- Revisit triggers: that fix, deployments with many processes, 8 or 16 GB
  integrated devices, or reports of memory held while idle.

## Experimental review checkpoints

The governing inventory is
`plans/0.8.29-0.8.33-experimental-review-schedule.md`.
A checkpoint may authorize a preregistered experiment, move it, or Park it.
Product promotion still requires requirements, acceptance criteria, design,
TDD, and verification.

### 0.8.29 — candidate selection

- Entity and alias expansion.
- Complementary-evidence and coverage-aware selection.
- MMR and diversity treatments beyond accepted A0.

Promotion requires a bounded family that improves held-out answer use without
correctness, groundedness, attribution, latency, lifecycle, or accepted-default
regression.

**Placed experiments (owner ruling 2026-10-18), from the agent-access work
(`design/agent-access/README.md`):**

- **Coalescing concurrent work.** Test whether running identical concurrent
  calls once (single-flight), or batching a burst's query embeddings on the
  GPU, pays for itself after the admission queue lands. Today a query embedding
  takes about 10 ms, so neither is the known bottleneck. See
  `design/agent-access/queue-manager-research.md`
  § 10, question 4.
- **Hints sidecar default for the SDK.** Hints are on by default for MCP;
  opt-in SDK `hints` (`default = false`) landed in `0.8.31` Slice 50 across
  Rust, Python, and TypeScript (`search`, `search_frozen`, and
  `EvidenceSearchRequestV1`). Measure whether SDK callers benefit from changing
  the default from `false`. See
  `design/agent-access/hints-sidecar.md`
  § 10, question 3.

- **MCP compact text block (owner ruling 2026-10-21; implementation placed
  here, not a checkpoint).** Add a `result_format` setting whose default
  `text` sends results as a compact text block without `structuredContent`,
  and counts only that block against the budget. Depends on agent-access
  Block 1. Design and review gate:
  `design/agent-access/compact-text-block.md`.

- **Re-check the overflow-chunking triggers** (owner ruling 2026-10-19).
  Overflow chunking (option C) is parked until a trigger fires. Check each
  trigger in
  `design/long-record-embedding.md`
  § 7.2 and promote C if one has.

**Placed work, not a checkpoint (owner ruling 2026-10-07):** make FathomDB
survive a co-resident library resetting the CUDA primary context (todo
`TC-281155a1-4767-4379-9506-ef97b2ed51a9`). Today cudarc's `CudaSlice` drop
crashes inside `Engine::close` after such a reset. Design the fix from the
data that the 0.8.28 D28-08 instrumentation collects.

### 0.8.31 — associative retrieval and routing

- Associative PPR and graph diffusion.
- Automatic profile routing.

Routing is relevant only after associative retrieval produces a valid gain and
at least two manual profiles have been accepted with inspectable fallback.

### 0.8.33 — integrity and release expansion

- Full integrity-job orchestration.
- Sophisticated repair planning.
- Exhaustive scale-by-feature-by-CUDA matrices.

Promotion requires proof that representative checks miss a material failure or
that the additional machinery changes an operator or release decision.

## 0.9.0 backlog

Owner seq-404 places the Vercel UI SDK research and the resulting FathomDB
agent-data-interface proposal in the [0.9.0 backlog](plans/0.9.0/backlog.md).
Revalidate and select scope during release planning. This placement adds no
implementation to 0.8.30, whose correctness and robustness work remains the
session focus.

## Unscheduled product backlog

### Multi-source dependency semantics

The shipped profile admits one canonical source. Multi-source and derived
dependency sets, bounded membership, prospective cycle validation, and the
Engine-known `all_required` / `any_surviving` liveness grammar remain deferred
beyond 0.8.26. Future allocation requires approval. See
[`design/fathomdb-data-plane-architecture-v2.md`](design/fathomdb-data-plane-architecture-v2.md)
and
`design/0.8.x-after-0.8.25-design-notes.md`.

### Governed-surface candidates

These four consumer-driven additions were rescued from the retired 0.8.15 plan
and remain wanted but unscheduled:

- op-store `read.state(collection, record_key?)` plus current-state list/scan
  over `operational_state`;
- touch or last-accessed support; and
- `graph.neighbors` label filtering; and
- a 50-result cap for `graph.neighbors`.

Their historical design context is in
`plans/plan-0.8.15.md`. Each public addition requires a
governed-surface allowlist change and explicit sign-off.

### Independent evaluation backlog

- **EXP-C:** global-query productization remains wanted but underpowered at the
  existing corpus cap; reopening it requires a larger corpus or a different
  decision rule, not more runs of the same design.
- **EXP-D:** the larger entity-rich evaluation set remains blocked on HITL
  spend approval.
- **EXP-E:** the fork gate remains blocked on EXP-D and on D1/RAPTOR work that
  has no release allocation.
- **Fixture-scoped scale characterization:** preserve and, when commissioned,
  resume the 0.8.23 V2 runner/validator design in
  `design/0.8.23-scale-characterization-v2.md`.

The EXP-C/D/E source context is
`plans/plan-0.8.17.md`; the retired release itself is
not being revived.

### Runtime, connection, and read-performance backlog

The focused backlog in the repository-root [`ROADMAP.md`](../ROADMAP.md)
contains no approved API names or promised features.

Runtime-wide candidates:

- SQLite diagnostic-log routing;
- diagnostics-mode SQLite heap limits; and
- measured, bounded runtime page-cache provisioning.

Engine or connection candidates:

- connection busy timeouts; and
- prepared-statement cache sizing.

Bounded performance experiments:

- lookaside sizing;
- page-cache allocation;
- JSON versus f32 BLOB query-vector transport;
- Rust-side binary quantization after BLOB transport, if incrementally useful;
  and
- residual dispatch or allocation work backed by direct measurements.

### Consumer documentation gap

Document that opening a stdlib `sqlite3` connection to a database while a
FathomDB Engine is open against the same file in the same process is unsafe
because the process contains distinct SQLite library copies. Separate-process
inspection remains the safe route. This is a documentation obligation, not an
engine defect or a new release commitment.

## Requested

Requested by the owner; no release slot yet.

- **Chunked embedding for long records** (requested 2026-10-18). The vector
  arm embeds only the first 512 tokens of each record. Text after that is
  invisible to vector search, so a long record whose relevant passage comes
  late can only be found lexically. It also leaves vector-only hits with no
  match position: the match-centred snippet design has to fall back to the
  start of the record for them. With chunks, the matching chunk is the
  natural snippet anchor and that fallback becomes temporary. See
  `design/agent-access/match-centred-snippets.md`
  § 3.4 and § 10, question 5, and engine proposal
  `design/mcp-adapter/engine-proposals/EP-17-match-centred-snippets.md`.
  - Findings (2026-10-18), in
    `design/long-record-embedding.md`:
    - Session- and document-level records put 19–37 % of gold past the cut;
      turn-level records put almost none there.
    - A preregistered, paired probe moved gold across the cut. The vector
      arm gains 0.09 R@10 when the gold is visible. Hybrid's pooled effect
      is 0.000, but that is opposite stratum effects cancelling: moving
      past-cut gold into the head gains +0.03 on 4 of 133 questions. No
      answer-level measurement exists yet.
    - Every chunking option multiplies the O(N) vector scan.
    - Proposed: a guard now (embedded extent in `orient` and in the EP-17
      snippet), plus one specified overflow-chunking experiment, parked
      until a stated trigger fires. Awaiting owner review.

## Longer-horizon proposals

These records preserve future work but do not override the release map.

- **Readability and navigability:** the bounded engine/binding/SDK semantic
  decomposition moved to the 0.8.27 plan. The original 0.9.0 proposal remains
  historical rationale; unrelated CLI/test splits and duplication cleanup stay
  unscheduled. See
  `design/0.9.0-readability-refactor-proposal.md`.
- **Multi-field and recursive-payload FTS:** multi-field FTS, per-kind
  tokenizers, and related precision controls remain deferred to at least 0.9.x;
  they are not a hidden 0.8.x commitment. See
  `design/0.5.1x0.8.11.2/20-multifield-fts-design.md`
  and
  `design/0.5.1x0.8.11.2/30-perkind-tokenizer-fts-design.md`.
- **1–2M-chunk vector scaling:** the open decision is whether that scale is a
  near-term consumer need. If it is, run the E1 overhead-attribution experiment
  before considering a packed/SIMD exact-scan kernel. See
  `design/1-2M-chunk-scaling-DECISION-BRIEF.md`.
- **ANN indexing:** tracked, not started, and explicitly targeted post-1.0 and
  before 2.1. HNSW, IVF, and DiskANN are candidates to evaluate when the slice
  opens. See `design/ann-index-vec0.md`.
- **Cross-release operational proposals:** CI/CD redesign, downstream consumer
  roadmap alignment, memory-tier and expiry policy, and preservation-first
  worktree/branch consolidation remain proposal records. The reviewed catalog
  is [`design/document-lifecycle.json`](design/document-lifecycle.json).

## Parked work

The following work is deliberately not on a release path:

- database-owned query decomposition, synthesis, consolidation judgment,
  answer verification, or abstention;
- arbitrary dependency or liveness languages;
- mandatory frozen snapshots and unbounded browse or trace APIs;
- a public projection-work scheduler or generalized repair planner without a
  concrete operational requirement; and
- exhaustive release matrices where representative regression cells suffice.

Reconsideration requires an explicit architecture or program-direction
decision; these items must not enter a slice opportunistically.

## Maintenance rule

When placement changes, update the owning schedule, draft, or decision record
first, then update this roadmap in the same closing documentation change. Do
not use this summary to bypass release-state, plan, board, design-review, or
HITL gates.

## Inspector product roadmap

Inspector has a separate [engineering section](inspector/README.md),
[ROADMAP](inspector/ROADMAP.md), and
[0.3.0 release notes](../docs/inspector/releases/0.3.0.md).
This does not change the database release ladder or identify Inspector versions
with a FathomDB 0.8.x release.
