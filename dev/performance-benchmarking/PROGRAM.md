# Overall performance benchmarking and agent-memory experiments program

This is the portfolio overview for FathomDB's performance benchmarking and
experiments program. It prioritizes tracks, records dependencies, and names the
decision each track may inform. Each linked track file is its short plan.
Execution details belong in configuration and receipts, not here.

The completed program's product boundary and durable cross-track findings are
summarized in [FathomDB's boundary](FATHOMDB-BOUNDARY.md) and the
learning register. Product foldback is allocated to
the [0.8.25 plan](../plans/plan-0.8.25.md); it does not reopen completed tracks.

The intended product outcome is stated in
[the program goals](PROGRAM-GOALS.md): an agent-memory database with one
provenance-preserving canonical record and selectively materialized retrieval
projections. This program tests whether a projection or retrieval treatment
earns use for a named query shape; it does not assume that vectors, chunking,
graphs, or an external comparator are product defaults.

## Track names and execution status

Track identifiers use a readable `WORD-01` form. The word names the capability
or corpus; the number distinguishes its step. An identifier is an anchor, not
a substitute for the track's decision question.

- **Active** means the named plan may execute after its stated preconditions.
- **Planned** means the program has authorized planning, but a dated
  measurement contract is required before execution.
- **Parked** means neither implementation nor paid work may start until the
  listed diagnostic or external prerequisite is satisfied.
- **Complete historical** means retained evidence; it does not authorize a
  current product claim.

## System of record

Three layers have distinct responsibilities:

| Layer | Answers | Source of truth |
| --- | --- | --- |
| Program planning | What should run next, why, and after which prerequisites? | This document and its track plans |
| Coordination progress | Which lanes are active, reviewed, blocked, or next? | [Track Runner status](TRACK-RUNNER-STATUS.md), updated only by the coordinator |
| Execution evidence | What actually ran, with which configuration, and what did it measure? | [`../../experiments/`](../../experiments/README.md) — append-only `index.jsonl` and per-run receipts |
| Decision record | What does the evidence establish or rule out? | [`../experiments-ledger.md`](../experiments-ledger.md) and the relevant result note |

Raw corpus-derived output, databases, and logs remain in the access-controlled
external artifact root. `experiments/runs/` contains only safe, committed
receipts. A planned track never becomes complete merely because a receipt
exists; its stated exit condition and any required HITL ruling still apply.

## Portfolio rules

- Every new performance or experiment plan names its track ID here and links
  back to this program before execution begins.
- Every executed evaluation writes a typed `record.json` and an append-only
  `experiments/index.jsonl` row before it is closed. Plans link to run IDs;
  they do not copy result fields or reimplement the scoreboard.
- Timing is partitioned into ingestion/indexing, retrieval/query, and
  answerer/judge time. CPU, CUDA, reranker-enabled, cold, and steady-state
  treatments are distinct cells and must not be pooled.
- A single run is descriptive unless its track pre-registers repetitions,
  uncertainty, and an eligibility rule for a stronger claim.
- `blocked_prerequisite` is evidence, not failure. Credential, cost, license,
  corpus-integrity, or environment blockers remain visible until resolved or
  explicitly retired.
- A retrieval treatment earns a default only against its declared baseline and
  query shape. A dense-only gain, a single receipt, or a competitor result does
  not establish a product default.
- Derived memories are projections, not independent sources of truth. A
  vector child, summary, extracted fact, or graph edge must retain canonical
  source identity and participate in its supersession and erasure semantics.
- Report LOCOMO factoid, temporal, and multi-session results separately. An
  overall score may screen candidates, but it must not conceal a material
  class regression.

## Metric families

| Family | Measures | Examples |
| --- | --- | --- |
| Retrieval quality | Whether the needed evidence is retrieved, at the appropriate unit | R@10, R@5/R@20, MRR, r@1, nDCG@10, child-evidence recall, parent/document recall, duplicate-result rate |
| Answer and task quality | Whether retrieved evidence yields a useful and grounded answer | answer accuracy, temporal correctness, MuSiQue EM/F1, AutoE comprehensiveness/diversity/empowerment |
| Time and resource cost | Observed work cost under a named treatment | query p50/p95/p99, ingest acknowledgement and ready-to-search time, mutation-to-ready time, projection storage amplification, throughput, seed/open cost, stress errors |
| Projection and lifecycle fidelity | Whether derived retrieval units remain correct, attributable, and erasable | canonical-source coverage, stale-hit rate after supersession, post-erasure searchability, projection completeness |
| Fidelity and scale | Retrieval fidelity at a specified corpus size and backend | vector-stage recall@10, bootstrap CI, completeness, manifest-qualified scale envelope |

## Portfolio board

Priority orders authorized effort; it does not authorize credentials, paid
work, or a release claim. Status is verified from the cited plan and execution
receipts, not inferred from a branch name or narration.

| ID | Priority | Track and decision | Status and dependency | Current plan |
| --- | --- | --- | --- | --- |
| SAFETY-01 | complete | Campaign controls and safe experiment receipts | Complete; retain as infrastructure | [track plan](tracks/safety-01-campaign-controls.md) |
| TRACE-01 | complete | Projection lifecycle integrity: can every derived retrieval unit retain canonical source identity and be superseded or erased without a stale hit? | Complete canary: `trace-projection.v1` is contract-tested on a fixed synthetic lifecycle fixture, independently reviewed, and integrated at `ca5b656d`. It enables lifecycle-dependent preparation; it does not authorize a live benchmark. | [track plan](tracks/trace-01-projection-lifecycle-integrity.md) |
| LOCOMO-01 | P1 | LOCOMO self-characterization: which FathomDB retrieval configuration is eligible for answer scoring? | Directional GPU data complete: the 26-cell RTX 3090 grid identifies turn-level `hybrid_ce_alpha_10_pool_20` as the retrieval survivor. Formal CPU+GPU closure was intentionally not pursued. | [track plan](tracks/locomo-01-self-characterization.md) |
| PARENT-01 | P1 | Parent-child LOCOMO screening: does retrieving a turn/child and returning its session/parent plus bounded neighbors improve evidence and answer context over parent-only retrieval? | Directional GPU data complete: bounded parent context does not improve child-evidence retrieval over the turn baseline, so it remains opt-in. | [track plan](tracks/parent-01-parent-child-screening.md) |
| SCALE-01 | complete | TC-5 eu7 scale fidelity: what manifest-qualified all-real GPU-primary vector-stage fidelity envelope is observed? | Complete: the registered 17,272-document, 100-query GPU primary provides bounded vector-stage fidelity and uncertainty evidence. CPU was not required. | [track plan](tracks/scale-01-tc5-fidelity.md) · [primary receipt](../../experiments/runs/tc5-gpu-primary-20260822T1605Z-2d574205/record.json) · [smoke receipt](../../experiments/runs/tc5-gpu-smoke-20260822T1446Z-2d574205/record.json) |
| CORPUS-01 | complete, limited | Agent-memory gold coverage: are temporal change, knowledge update, supersession, and erasure represented well enough for a broad personal-memory claim? | Two human reviewers judged both remaining supersession cases `insufficient_evidence` at `seq-269`. No qualified supersession gold exists, so the broad mutable-memory claim remains unsupported. | [track plan](tracks/corpus-01-gold-coverage.md) · result |
| ANSWER-01 | P2 | LOCOMO shortlist scoring: does the accepted retrieval winner improve answer and temporal quality over A0? | Complete: the [32-question paired receipt](../../experiments/runs/answer-01-shortlist-live-20260822T1234Z-8a050808/record.json) did not show the required overall or temporal improvement; retain A0. | [track plan](tracks/answer-01-shortlist-scoring.md) |
| TEMPORAL-01 | P3 | Time-scoped retrieval: do temporal filters and version-aware projections return the correct state without stale superseded evidence? | Synthetic TRACE validity passed. The official releases lack an external validity-window manifest, so external-corpus comparison remains blocked on a reviewed manifest and adapter. | [track plan](tracks/temporal-01-time-scoped-retrieval.md) · [synthetic receipt](../../experiments/runs/temporal-01-trace-validity-20260823T1625Z-af0c03f1/record.json) · source review |
| EXTRACT-01 | complete, limited | FathomDB-native extracted semantic memory: do provenance-linked facts improve knowledge-update quality enough to justify extraction and lifecycle costs? | Complete on 78 LongMemEval-S knowledge-update cases. The +1/78 descriptive quality delta does not overcome failed value-changing supersession; retain raw A0. Preferences, episodes, general memory, and confidence calibration are outside the claim. | [track plan](tracks/extract-01-semantic-memory.md) · [receipt](../../experiments/runs/extract-01-knowledge-update-20260823T2236Z-59e805cb/record.json) · result |
| MEMORY-01 | complete; refresh after REASON-01 eligibility | Native Mem0 comparison: is the selected FathomDB memory profile near-parity or better under the official harness? | Pass against the pinned Mem0 OSS build: A0 scored 75.19% versus 67.21%; the +7.99-point paired delta has a +5.78-point one-sided 95% lower bound. Mem0 retains an 8.16-point multi-hop advantage. Refresh the comparison against a newly pinned official build only after REASON-01 accepts a FathomDB multi-hop treatment; do not rerun unchanged A0 as confirmation. | [track plan](tracks/memory-01-native-mem0-comparison.md) · result · [receipt](../../experiments/runs/fathomdb-vs-mem0-locomo-comparison-20260824T2140Z-01e702be/record.json) |
| SCALE-02 | complete | F-17 advisory scale envelope: what measured local-first range is supportable for the selected projection profile? | The original fixed-policy A0 envelope remains 17,272. The rank-boundary off-shoot passes through 50k with exact retrieval equivalence. HITL `seq-268` approved `stream_default`; the production FTS path is landed and code-verified. | [track plan](tracks/scale-02-local-first-envelope.md) · original result · scale extension · rank-boundary result · implementation note |
| LATENT-01 | P3 | Long-context/late-chunking feasibility: does a token-output, long-context embedder address a diagnosed cross-window discourse failure at acceptable cost? | Parked until LOCOMO-01/PARENT-01 diagnose that failure. Requires a model/interface preflight, labelled subset, and separate quality-and-cost contract; it is not a stride sweep. | [track plan](tracks/latent-01-late-chunking-feasibility.md) |
| GRAPH-01 | complete, rejected | FathomDB graph-projection self-characterization: do high-confidence, provenance-backed graph projections improve multi-hop retrieval enough to justify extraction and maintenance? | The provenance and lifecycle substrate passed, but `protected_bridge_v1` reduced pooled multi-hop retrieval slightly, changed only 2.67% of questions, and produced no answer-F1 change. Retain the fused control and do not start REASON-01 from this evidence. | [track plan](tracks/graph-01-projection-characterization.md) · result · [receipt](../../experiments/runs/graph-01-protected-bridge-20260830T0035Z-d6e7c4b2/record.json) |
| GRAPH-EVIDENCE-01 | implemented, smoke verified | Does frozen graph expansion disclose and resolve exact target and terminal-edge evidence without stale or unauthorized disclosure? | Native 12-cell evidence matrix and tamper refusal smoke pass; full lifecycle campaign remains deliberate. | [track plan](tracks/graph-evidence-01-fidelity.md) · implementation plan |
| GRAPH-EXPAND-01 | implemented, smoke verified | What correctness and performance envelope does native bounded graph expansion provide under a frozen workload? | Oracle parity, query seeds, work bounds, latency, throughput, concurrency, storage, and RSS smoke pass; larger scales remain unrun. | [track plan](tracks/graph-expand-01-bounded-traversal.md) · implementation plan |
| GRAPH-RETRIEVAL-01 | directional run complete | Does native bounded expansion improve labelled MuSiQue evidence retrieval over identical fused seeds? | CUDA qualification matched 300/300 historical top-10 rankings; the 300-question native run completed, with both expansion depths producing a 100% no-op rate and zero retrieval delta. | [track plan](tracks/graph-retrieval-01-native-expand.md) · 0.8.26 result |
| GLOBAL-01 | complete | Global sensemaking: can a bounded source-linked coverage treatment close the first run's coverage gap without losing directness, attribution, lifecycle fidelity, or acceptable cost? | Complete: the 39-question held-out comparison rejected `global_lazy_coverage_v1` on headline quality and assertion recall. Retain the source-linked map-reduce control; grounding and efficiency gains do not earn adoption. | [track plan](tracks/global-01-native-graphrag.md) · result · [receipt](../../experiments/runs/global-01-lazy-coverage-20260829T2159Z-60b3642c/record.json) |
| REASON-01 | complete, rejected | Multi-hop treatment eligibility and native HippoRAG-2 comparison: can an explicit FathomDB relationship profile improve the diagnosed multi-hop gap, and how does an accepted treatment compare with the native system? | `protected_multiquery_v1` remains rejected. Compact-ledger v2 completed all 109 consumed-cohort cases and fixed the v1 abstention/continuation flaw, but lost 9.17 points groundedness and 5.50 points attribution versus A0. Close the offshoot; no confirmation, native comparison, or MEMORY-01 refresh is eligible. | [track plan](tracks/reason-01-native-hipporag2.md) · held-out result · v2 result · [v2 receipt](../../experiments/runs/reason-01-compact-ledger-v2-20260830T2156Z-572f51ea/record.json) |
| SEARCH-01 | complete | IR-C FTS population: establish a FathomDB-only descriptive retrieval baseline. | Complete historical baseline; not a competitor, answer-quality, lifecycle, or latency claim. | [track plan](tracks/search-01-ir-c-baseline.md) |
| COMP-01 | P1 | NFCorpus FTS: how do FathomDB 0.8.27 and local LanceDB compare on the same 3,633 documents and 323 test queries? | Preparing the FathomDB arm; no measured result. | [track plan](tracks/comp-01-nfcorpus-fts.md) · campaign design |

## Execution order

Every track below is governed by the Codex-native
[Track Runner control](TRACK-RUNNER.md): a coordinator integrates isolated,
reviewed worker lanes; it is not a release-ladder workflow. The control fixes
the worker handoff, review, WIP, and authorization boundaries for the duration
of this program.

```text
SAFETY-01
├── TRACE-01 ──→ LOCOMO-01 ──→ PARENT-01 ──→ ANSWER-01 ──→ MEMORY-01
│                                     │
│                                     └──→ diagnosis: LATENT-01 or GRAPH-01
├── CORPUS-01 ──→ broad agent-memory claim eligibility
└── SCALE-01 ──→ SCALE-02

ANSWER-01 + CORPUS-01 + TRACE-01 ──┬──→ TEMPORAL-01
                                  └──→ EXTRACT-01
MEMORY-01 multi-hop diagnosis ──→ REASON-01
GLOBAL-01 starts only from a named global-synthesis failure and an eligible
graph or source-linked summary/map-reduce treatment.
```

LOCOMO-01 and PARENT-01 have accepted directional decisions and should not run
confirming grids. ANSWER-01 retains A0 as the answer-scored profile. SCALE-01
is complete on the registered GPU primary; no CPU bridge was required.
SCALE-02 retains its fixed-20-ms 17,272-record A0 envelope. Its separately
authorized rank-boundary off-shoot completed at 25k, 40k, and 50k. Streamed
BM25 boundary-tie completion preserved exact ordered top-100 and top-10
results, passed the scale-adjusted policy through 50k, and removed the need
for mmap128. HITL `seq-268` approved `stream_default` as the production FTS
path with shipped reader defaults. The production landing is complete; no
confirming benchmark was required.

CORPUS-01 is complete but limited: the two remaining supersession cases were
human-reviewed as `insufficient_evidence`, so the broad mutable-memory claim
remains unsupported. TimeQA, evaluation-only TimelineQA, and LongMemEval-S/oracle
are acquired, pinned, and registered as external evaluation inputs. The
upstream releases do not provide an external validity-window manifest, so
TEMPORAL-01's synthetic TRACE validity cell is complete; its corpus comparison
remains blocked on a reviewed manifest and adapter. EXTRACT-01 is complete for
its limited knowledge-update claim and retains raw A0 because native
value-changing extracted facts were not consolidated. LATENT-01 remains parked
until a cross-window failure set exists.
GLOBAL-01 is complete. Its source-linked lazy-coverage treatment reduced
unsupported claims, model cost, and p95 latency, but lost the registered
headline comparison and assertion-recall boundary on the 39-question held-out
set. Retain `source_mapreduce_c_v1_fts50`; do not tune the rejected treatment
against held-out outcomes.

GRAPH-01 is complete. Its provenance-complete, lifecycle-clean graph met the
registered edge-quality, latency, and storage boundaries, but exact-anchor
protected bridge completion did not improve multi-hop retrieval or answer F1.
Retain the fused control and reject `protected_bridge_v1`.

REASON-01 was opened because MEMORY-01 identified a material multi-hop gap and
preserved development evidence identified a distinct, non-graph candidate. It
is now complete. `protected_multiquery_v1` improved supporting-session
retrieval but failed answer correctness, groundedness, and attribution on the
untouched held-out cohort. Reject it, preserve deep compact as rejected
development evidence, and do not run native HippoRAG-2 or refresh MEMORY-01 from
this treatment. The non-confirmatory `protected_evidence_ledger_v1` offshoot is
closed incomplete. Its v2 correction completed all 109 consumed-cohort cases
and proved deterministic all-missing abstention and continuation, but failed
the descriptive no-regression boundary on groundedness and attribution. Close
the offshoot and retain A0. No untouched confirmation, native HippoRAG-2 run,
or MEMORY-01 refresh is eligible from either treatment.
The npm-recovery assertions and expired CUDA release-candidate manifest remain
unrelated repository debt.

## Program close and 0.8.25 foldback

All currently authorized decision tracks are complete, rejected, limited, or
parked on an explicit new-evidence condition. No additional benchmark run is
the immediate next action.

Release 0.8.25 preserves those performance foldbacks and adds the complete
Memex 0.6.0 data-plane needs inventory. The expanded scope includes executable
measurement classification, durable revision/source provenance, dependencies,
atomic semantic actuation, lifecycle and erasure closure, frozen reads,
eligibility-before-ranking, projection generation identity, ordered pagination
and `latest_state`, source-complete evidence, constrained graph expansion,
structural tracing/integrity, benchmark-gated deterministic retrieval, and
integrated performance verification.

This planning does not reopen completed experiment tracks or promote rejected
treatments. The durable crosswalk is
`memex-0.6.0-needs-in-fathomdb-0.8.25.md`.
The proposed successor architecture and delivery sequence are
[`fathomdb-data-plane-architecture-v2.md`](../design/fathomdb-data-plane-architecture-v2.md)
and
`fathomdb-data-plane-foldback-v2.md`.
Release prework is governed by
`0.8.25-prework-slices-0-7.md`.
Slices 0–6 identify, review, and decide repository preparation; Slice 7 may
implement only the approved prework. Feature work starts at Slice 10 after that
boundary closes.
Semantic interpretation, decomposition, synthesis, and answer verification
remain external memory-system responsibilities.

## Track organization

Track files are the plans. Keep them short. Runnable detail goes in one small
configuration per run, and measured evidence goes in receipts:

```text
dev/performance-benchmarking/
  PROGRAM.md                  # this portfolio board and sequencing
  contracts/                  # shared comparison and measurement contracts
  tracks/                     # one short plan per decision-bearing track

experiments/
  configs/<track>/            # typed executable configurations
  <track runner>.py           # adapters and runners
  runs/<run-id>/              # safe typed receipts
  index.jsonl                 # append-only execution ledger
  INDEX.md, SCOREBOARD.md     # generated execution views
```

Do not create `dev/performance-benchmarking/results/`: measured evidence
belongs in `experiments/`. A concise narrative result note may interpret that
evidence, but it must link to the run ID and its receipt rather than duplicate
metrics. Historical result notes remain immutable evidence.

## Maintaining this board

Update this board when a track changes state, priority, dependency, or decision
question. In the same change, update the track plan and link the relevant
`experiments` run IDs. Do not update historical plans solely to make their
past state resemble the current portfolio; instead, link them from the active
track or result note that supersedes their role.

Before execution, the track plan must name its inputs, run, decision rule, and
stop condition. Put parameter lists in configuration rather than expanding the
plan. Do not let this portfolio overview become an executable measurement
contract.

## Potential later work

These items are not active tracks and do not authorize implementation, paid
execution, or a claim. Promote one only when an accepted result identifies its
decision as the next unresolved program question.

- Qualify [MemOps](https://github.com/MemTensor/MemOps) as a possible external
  lifecycle and supersession manifest for TEMPORAL-01 and CORPUS-01.
- Consider a GLOBAL-02 source-linked hierarchical community-summary treatment
  only as a new mechanism; do not retune the rejected GLOBAL-01 lazy treatment.
- Use [LongMemEval-V2](https://github.com/xiaowu0162/LongMemEval-V2) for broader
  agent-memory accuracy and latency validation after a FathomDB profile is
  selected.
- Extend quality-and-scale characterization with
  [BEAM](https://github.com/mohammadtavakoli78/BEAM) only after current
  comparator parity and the existing local envelope are reconciled.
- Consider GPU late-interaction or cross-encoder selection only if the simpler
  deep-candidate compact profile fails its eligibility boundary.
- Reopen graph retrieval only for a materially different mechanism with a new
  source-linked hypothesis; do not continue tuning `protected_bridge_v1`.
