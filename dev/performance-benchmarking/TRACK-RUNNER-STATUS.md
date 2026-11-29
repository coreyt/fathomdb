# Track Runner status

Current coordination state for the
[performance benchmarking program](PROGRAM.md). Track plans define the work;
[`experiments/`](../../experiments/README.md) holds execution receipts and the
append-only evidence index.

- **Last reconciled:** 2026-10-13
- **Branch:** `main`

## Immediate sequence

No data-generating run is active. The three graph benchmark cells and their
optional gauntlet suite are implemented, and the zero-paid-model smoke passes.
GRAPH-RETRIEVAL-01's GPU-only seed qualification and historical-300 scored run
are complete. Both native expansion depths produced a 100% no-op rate and zero
retrieval delta on the qualified frozen seeds.
COMP-01 is preparing the first CPU-only FathomDB NFCorpus FTS cell; no measured
attempt has been run.

## Track status

| Track | State | Next action or condition |
| --- | --- | --- |
| [SAFETY-01](tracks/safety-01-campaign-controls.md) | Complete | Reuse its receipt and artifact checks for every run. |
| [TRACE-01](tracks/trace-01-projection-lifecycle-integrity.md) | Complete | Rerun only if projection lifecycle behavior changes. |
| [LOCOMO-01](tracks/locomo-01-self-characterization.md) | Directional decision accepted | Use reported GPU winner `hybrid_ce_alpha_10_pool_20` in ANSWER-01. The missing safe grid receipt limits reproducibility but does not require a confirming grid. |
| [PARENT-01](tracks/parent-01-parent-child-screening.md) | Directional decision accepted | Keep parent expansion opt-in; reopen only for a diagnosed answer-context gap. |
| [ANSWER-01](tracks/answer-01-shortlist-scoring.md) | Complete | The [paired live receipt](../../experiments/runs/answer-01-shortlist-live-20260822T1234Z-8a050808/record.json) retains A0; reopen only with a new retrieval treatment or larger confirmatory contract. |
| [SCALE-01](tracks/scale-01-tc5-fidelity.md) | Complete | Preserve the [GPU primary receipt](../../experiments/runs/tc5-gpu-primary-20260822T1605Z-2d574205/record.json); rerun only for input or fidelity-contract changes. |
| [CORPUS-01](tracks/corpus-01-gold-coverage.md) | Complete, limited | Preserve `seq-269` and the result; neither reviewed case qualifies as supersession gold. |
| [TEMPORAL-01](tracks/temporal-01-time-scoped-retrieval.md) | Synthetic validity complete, corpus blocked | [Eight exact TRACE boundary probes](../../experiments/runs/temporal-01-trace-validity-20260823T1625Z-af0c03f1/record.json) passed; upstream LongMemEval and TimelineQA releases lack an external validity-window manifest. |
| [EXTRACT-01](tracks/extract-01-semantic-memory.md) | Complete, limited | Preserve the [78-case receipt](../../experiments/runs/extract-01-knowledge-update-20260823T2236Z-59e805cb/record.json); retain raw A0 for knowledge updates until value-changing extraction consolidation exists. |
| [MEMORY-01](tracks/memory-01-native-mem0-comparison.md) | Complete; refresh after REASON-01 eligibility | Preserve the [paired pass receipt](../../experiments/runs/fathomdb-vs-mem0-locomo-comparison-20260824T2140Z-01e702be/record.json); treat the multi-hop loss as a diagnosis. Refresh against a newly pinned official build only after a FathomDB multi-hop treatment is selected. |
| [SCALE-02](tracks/scale-02-local-first-envelope.md) | Complete | Preserve the `stream_default` production path, shipped reader defaults, decision receipt, and implementation note. |
| [LATENT-01](tracks/latent-01-late-chunking-feasibility.md) | Parked | Start only from a labelled cross-window failure set. |
| [GRAPH-01](tracks/graph-01-projection-characterization.md) | Complete, rejected | Preserve the result and [receipt](../../experiments/runs/graph-01-protected-bridge-20260830T0035Z-d6e7c4b2/record.json); retain the fused control. |
| [GRAPH-EVIDENCE-01](tracks/graph-evidence-01-fidelity.md) | Implemented; smoke verified | Run the full lifecycle/refusal campaign when a release artifact is selected. |
| [GRAPH-EXPAND-01](tracks/graph-expand-01-bounded-traversal.md) | Implemented; smoke verified | Run qualified small/medium/large scale cells deliberately; never resize them. |
| [GRAPH-RETRIEVAL-01](tracks/graph-retrieval-01-native-expand.md) | Directional run complete | 300/300 CUDA qualification passed; historical-300 scored run completed with zero candidate changes. |
| [GLOBAL-01](tracks/global-01-native-graphrag.md) | Complete, rejected | Preserve the held-out result and [receipt](../../experiments/runs/global-01-lazy-coverage-20260829T2159Z-60b3642c/record.json); retain the source-linked map-reduce control. |
| [REASON-01](tracks/reason-01-native-hipporag2.md) | Complete, rejected | Preserve the held-out result, v2 result, and [v2 receipt](../../experiments/runs/reason-01-compact-ledger-v2-20260830T2156Z-572f51ea/record.json). Retain A0; no confirmation, native HippoRAG-2 run, or MEMORY-01 refresh is eligible. |
| [SEARCH-01](tracks/search-01-ir-c-baseline.md) | Complete historical | Preserve as the lexical reference; no current run. |
| [COMP-01](tracks/comp-01-nfcorpus-fts.md) | Preparation | Freeze inputs and qualify the FathomDB adapter, runner, receipt, and 0.8.27 build before measurement. |

## Board rules

- Record only current state, the immediate next action, and links to durable
  plans or receipts.
- Do not copy metrics, handoff histories, review dialogue, old blockers,
  credentials, corpus payloads, or model output into this board.
- Update the affected row when its state or next action changes. Git history
  preserves the previous board state.
