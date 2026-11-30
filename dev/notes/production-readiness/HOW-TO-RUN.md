---
title: How to Run the Production Readiness Review
status: ACTIVE
updated: 2026-11-28
---

# How to Run the Production Readiness Review

This runbook records the exact multi-phase process used to produce the `2026-11-28` FathomDB `0.8.30` readiness review so you (or any coding agent) can re-run it repeatably after major releases, track score deltas over time, and keep `PATH-TO-PRODUCTION-CHECKLIST.md` grounded in live code evidence.

---

## When to Re-Run

- **Standard Re-Score (Reuse `RUBRIC.md` `v1.0`):** Run after every minor/major milestone or whenever multiple P0/P1 checklist items close (e.g., after `0.8.32` logical export, `0.8.35`, `0.9.0`, or `1.0.0-rc1`). Skip Phase 1 so longitudinal scores stay apples-to-apples against `RUBRIC.md` `v1.0`.
- **Full Refresh (Re-Run Phase 1 Competitive Rubric):** Run every 6–12 months or before a `1.0` freeze to update competitive table-stakes (e.g., new DiskANN, embedded MVCC, or encryption norms). Bump `rubric_version` in [RUBRIC.md](RUBRIC.md) and note the rubric version in [README.md](README.md)'s score-history table.

---

## Architecture of a Run

```text
Phase 1 (optional on re-runs): Independent Competitive Research Subagent
  - NO codebase inspection allowed (prevents anchoring bias)
  - Web-researches peer embedded hybrid/vector/graph/ACID DBs
  - Produces/updates competitive matrix + weighted rubric + Hard Gates
            |
            v
Phase 2: Parallel 3-Way Read-Only Codebase Audit (3 research subagents)
  - Subagent A: Domains 1, 2, 3 (Storage/ACID, Schema/Migrations, Concurrency/WAL)
  - Subagent B: Domains 4, 5, 6 (Query/Hybrid/Graph, Scale/Resources, Day-2 Ops)
  - Subagent C: Domains 7, 8, 9, 10 (Governance/Sec, Obs/Errors, DX/SDK, Verify/CI)
  - Mandatory rule: verify EVERY claim in source/tests/CI with exact file:line citations
            |
            v
Phase 3: Live Empirical Probe Execution (main thread, read-only/sandboxed)
  - Run targeted offline cargo test suites + any new probes added for closed gaps
  - Record exact commands, pass/fail/ignore counts, and target commit SHA
            |
            v
Phase 4: Synthesis, Scoring & Durable Persistence
  - Compute weighted sub-scores, domain scores, penalties, composite score, Hard Gates
  - Write dated snapshot under dev/notes/production-readiness/runs/<YYYY-MM-DD>-v<version>/
  - Append trend row to README.md and update PATH-TO-PRODUCTION-CHECKLIST.md
  - Validate with ./scripts/agent-lint-md.sh
```

---

## Step-by-Step Procedure

### Step 0: Establish Target Metadata

Record the exact checkout state before launching subagents:

```bash
git rev-parse --abbrev-ref HEAD
git rev-parse --short HEAD
python3 scripts/release-current.py
```

Create the snapshot folder:

```text
dev/notes/production-readiness/runs/<YYYY-MM-DD>-v<version>/
```

### Step 1 (Only on Full Competitive Refresh): Independent Rubric Subagent

Launch ONE read-only `research` subagent (`Role: Competitive DB Analyst & Rubric Architect`) BEFORE reading FathomDB's internals. Provide only FathomDB's high-level product category from `README.md`.

**Prompt Template (Phase 1):**

```text
You are a Competitive Database Analyst and Production Readiness Rubric Architect.

TASK:
Review similar competitive databases and build/update an objective, evidence-backed
Production Database Feature Readiness Rubric for an embedded hybrid retrieval + graph +
governed-record database (in-process local store, Rust core, SQLite/FTS5/vector foundation,
Python/TypeScript/Rust SDKs, optional MCP server, operator CLI).

CRITICAL CONSTRAINT:
Do NOT inspect, read, or search any files in /home/coreyt/projects/fathomdb or investigate
FathomDB itself. Derive the rubric independently from industry standards and competitive DBs.

PART 1 — COMPETITIVE LANDSCAPE REVIEW (use web search to verify current status):
Survey LanceDB (OSS), DuckDB (vss+fts), Turso/libSQL/tursodb, Chroma, Qdrant (local vs server),
SQLite+sqlite-vec/FTS5, Kuzu/LadybugDB, SurrealDB (embedded), CozoDB, SQLite/RocksDB/LMDB/redb,
and agent memory frameworks (Graphiti/Zep, Mem0).

PART 2 — WEIGHTED RUBRIC (100% across 10 domains), 0-5 SCORING ANCHORS, TIERS,
EXPLICIT HARD GATES (HG-1..HG-10), AND MEASUREMENT/AUDIT PROTOCOL.
```

Save the verbatim output to `runs/<YYYY-MM-DD>-v<version>/00-competitive-rubric-deliverable.md` and update [RUBRIC.md](RUBRIC.md) with a bumped `rubric_version`. (On standard re-runs, skip Step 1 and evaluate directly against the active [RUBRIC.md](RUBRIC.md).)

### Step 2: Fan Out 3 Parallel Read-Only Codebase Audit Subagents

Launch three parallel `research` subagents in the same turn (read-only subagents may share the checkout safely per `AGENTS.md` § 7):

#### Subagent A — Storage, Migrations & Concurrency (Domains 1–3)

```text
Audit /home/coreyt/projects/fathomdb strictly against Domains 1, 2, and 3 of
dev/notes/production-readiness/RUBRIC.md. Verify EVERY claim in source code and tests
(cite exact file:line and test names — never rely on docs alone).

Cover:
- D1: SQLite/sqlite-vec versions, all PRAGMAs (journal_mode, synchronous, foreign_keys,
  secure_delete, cache_size, wal_autocheckpoint, busy_timeout), sync vs async tx boundaries
  across canonical/FTS5/EAV/vec0, clean close vs Drop vs SIGKILL, fail-closed open probes,
  and all crash/ENOSPC/fault/corruption tests.
- D2: SCHEMA_VERSION / user_version header, open behavior on < current vs > current,
  production migration machinery & CLI upgrade verbs, embedder/vector identity binding,
  and in-place re-embed/rebuild/recompute-mean capabilities & limits.
- D3: Thread safety across Rust/PyO3 (GIL)/N-API (Tokio), multi-process locking (.lock),
  CLI/MCP coexistence, NFS/SMB detection, frozen read snapshot isolation, WAL checkpoint
  management/starvation controls, and concurrency/race tests.
```

Save output to `runs/<YYYY-MM-DD>-v<version>/01-audit-domains-1-3-storage-schema-concurrency.md`.

#### Subagent B — Retrieval, Scale & Day-2 Ops (Domains 4–6)

```text
Audit /home/coreyt/projects/fathomdb strictly against Domains 4, 5, and 6 of
dev/notes/production-readiness/RUBRIC.md. Verify EVERY claim in source code, benchmarks,
and tests (cite exact file:line, benchmark numbers, and test names).

Cover:
- D4: Hybrid search pipeline (FTS5, vec0, graph arm, RRF, cross-encoder reranking), single
  snapshot consistency, projection staleness surfacing, pre-KNN vs post-filter behavior
  under low selectivity, graph primitives/bounds/missing Cypher/Datalog features, cursor/
  keyset pagination & determinism.
- D5: Vector/lexical indexing (exact scan vs ANN, quantization, token limits), empirical
  latency/recall measurements in dev/performance-benchmarking/ & dev/perf-history/ &
  dev/acceptance.md across 10k/50k/100k/1M, embedded ML model caching/pinning/offline/
  RAM-VRAM bounding/release_models/Tegra pool/CUDA OOM, and VACUUM/auto_vacuum/compaction.
- D6: Full fathomdb-cli subcommand inventory, online hot backup & verified restore,
  integrity inspection & bounds (check-integrity, data-plane-integrity), repair/rebuild
  verbs, logical export/import, and CDC/WAL-shipping/replication support.
```

Save output to `runs/<YYYY-MM-DD>-v<version>/02-audit-domains-4-6-query-scale-ops.md`.

#### Subagent C — Governance, Observability, DX & Verification (Domains 7–10)

```text
Audit /home/coreyt/projects/fathomdb strictly against Domains 7, 8, 9, and 10 of
dev/notes/production-readiness/RUBRIC.md. Verify EVERY claim in source code, CI workflows,
and tests (cite exact file:line and test names).

Cover:
- D7: Encryption at rest & KMS, multi-tenancy/scoping, SQL/FTS5/filter/graph/JSON-Schema
  injection defenses, SR-005 sidecar lock symlink hardening, MCP server auth/read-only/
  input-validation, provenance/bi-temporal validity/lifecycle/actuation, GDPR physical
  erasure + raw-file byte-scan tests, and TTL/retention enforcement.
- D8: Query explain/timings/plan output, error taxonomy & retryable classification across
  Rust/Py/TS/CLI/MCP, tracing/log/OTel hooks, CounterSnapshot parity, health/readiness APIs.
- D9: SemVer/pre-1.0 stability & recent breaking format churn, 3-language SDK parity &
  typing/ergonomics (py.typed, context managers, Symbol.asyncDispose, Node/Py floors),
  CLI/MCP distribution, and operations runbook completeness.
- D10: Real-DB test census (Rust/Py/TS), property tests, cargo-fuzz/mutation testing,
  crash/fault/upgrade-fixture tests, cross-platform CI matrix, post-publish registry smoke
  tests, gitleaks, cargo deny/audit, npm/pip audit, and Dependabot status.
```

Save output to `runs/<YYYY-MM-DD>-v<version>/03-audit-domains-7-10-governance-obs-dx-verify.md`.

### Step 3: Run Live Empirical Verification Probes

Run the targeted offline verification suites sequentially (avoid concurrent `cargo` runs in one checkout):

```bash
cargo test -p fathomdb-query --offline --quiet

cargo test -p fathomdb-engine --offline --features "operator test-hooks" \
  --test durability_open_path \
  --test compatibility \
  --test fts5_injection_safety \
  --test erasure_completeness \
  --test pr_g10_filtered_knn \
  --test slice45_pagination \
  --test slice60_graph_expand \
  --test slice135_robustness_first \
  --test truncate_wal \
  --test write_boundary_atomicity \
  --quiet

cargo test -p fathomdb-sdk --offline --test slice55_shared_behavior --test behavior --quiet
cargo test -p fathomdb-mcp --offline --test readonly --test admission --quiet
cargo test -p fathomdb-cli --offline --test slice30_operator_integrity_cli --test recovery_cli --quiet
```

As new capabilities land (e.g., online backup, logical export/import, migrations, compaction, `cargo-fuzz`, read-only multi-process open), append their corresponding probe suites to this list.

Record the exact commands, commit SHA, and pass/fail/ignore table in `runs/<YYYY-MM-DD>-v<version>/04-empirical-probes.md`.

### Step 4: Score, Verify Hard Gates & Update Living Docs

1. Compute each sub-score (`0.0–5.0`), domain weighted score (rounded to 1 decimal), penalties (per [RUBRIC.md](RUBRIC.md) § 1), and composite score (`sum(w_i * s_i)`). Double-check the arithmetic explicitly.
2. Evaluate `HG-1` through `HG-10` and apply any verdict tier cap.
3. Write `runs/<YYYY-MM-DD>-v<version>/REPORT.md`.
4. Append the new snapshot row to the Longitudinal Score History table in [README.md](README.md).
5. Update checkboxes, status tags, and the Progress Log in [PATH-TO-PRODUCTION-CHECKLIST.md](PATH-TO-PRODUCTION-CHECKLIST.md).

### Step 5: Lint Markdown Before Committing

Run the repo's scoped Markdown gate (per `AGENTS.md` § 3 — never run `prettier` on `.md`):

```bash
./scripts/agent-lint-md.sh
```
