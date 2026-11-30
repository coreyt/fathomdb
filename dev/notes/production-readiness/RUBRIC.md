---
title: Production Database Feature Readiness Rubric (v1.0)
status: ACTIVE
rubric_version: "1.0"
created: 2026-11-28
source_snapshot: runs/2026-11-28-v0.8.30/00-competitive-rubric-deliverable.md
---

# Production Database Feature Readiness Rubric (`v1.0`)

**Target Class:** Embedded hybrid retrieval + graph + governed-record database (in-process local store, Rust core, SQLite/FTS5/vector foundation, Python/TypeScript/Rust SDKs, optional MCP server, operator CLI, targeting production applications and AI agents).

**Origin:** Derived independently on 2026-11-28 from a 2025–2026 competitive survey (LanceDB, DuckDB `vss`/`fts`, Turso/`libSQL`/`tursodb`, Chroma 1.0+, Qdrant Local vs Server, SQLite + `sqlite-vec`/FTS5, Kùzu/LadybugDB, SurrealDB 4.0/SurrealKV, CozoDB, SQLite/RocksDB/LMDB/redb, and Graphiti/Mem0) prior to inspecting FathomDB's codebase. Full competitive matrix: [00-competitive-rubric-deliverable.md](runs/2026-11-28-v0.8.30/00-competitive-rubric-deliverable.md).

> Keep this rubric stable across runs so longitudinal scores remain directly comparable. If industry table-stakes shift materially (e.g., once per year or before 1.0), re-run Phase 1 independently and bump `rubric_version` (`v1.1` / `v2.0`).

---

## 1. Scoring Scale (0 to 5)

| Score | Label | Observable Anchor Criteria |
| :---: | :--- | :--- |
| **0** | **Absent** | Capability does not exist; no code, contract, or workaround. |
| **1** | **Prototype / Experimental** | Exists only as a demo, opt-in experimental flag, or partial stub; known data-loss/corruption/crash risks; no automated tests or documented contract. |
| **2** | **Early Beta / Major Gaps** | Works on happy paths, but missing critical production safeguards (e.g., no crash recovery, no migration path, silent failure modes, severe scale/concurrency cliffs, or major SDK/CLI gaps). |
| **3** | **Conditional / Narrow Production** | Solid within an explicitly bounded envelope (e.g., single-process, <100K vectors, trusted local host, manual maintenance); invariants tested and caveats honestly documented; safe fail-closed behavior outside envelope. |
| **4** | **Production Ready** | Complete, battle-tested, and safe for general production applications; automated failure/crash/regression tests pass; predictable performance & operational tooling; clear SemVer/migration guarantees; no unmitigated corruption traps. |
| **5** | **Best-in-Class Standard** | Matches or exceeds category gold standards (SQLite-grade durability/testing, DiskANN/filtered hybrid at scale, verified hot backup + PITR/sync, native encryption + GDPR physical erasure, full observability & multi-SDK parity). |

**Evidence & Penalty Rules:**

1. Self-reported docs or design notes without verifiable code + automated tests cap any sub-criterion at **1**.
2. Undocumented production caveats or silent failure modes incur a **-1** penalty on the affected domain (minimum 0).

---

## 2. Weighted Domains & Sub-Criteria (Total = 100%)

| # | Domain | Weight | Sub-Criteria (Internal Weights) |
| :-: | :--- | :---: | :--- |
| **D1** | Core Storage, ACID Transactions & Crash Safety | **15%** | 1.1 Atomicity & Cross-Subsystem Consistency (40%) · 1.2 Durability & Fsync Guarantees (30%) · 1.3 Crash Recovery & Corruption Resistance (30%) |
| **D2** | Schema & Store-Format Evolution | **11%** | 2.1 Format Versioning & Compatibility Guardrails (35%) · 2.2 Safe Automated / Transactional Migrations (40%) · 2.3 Embedder / Vector & Index Evolution (25%) |
| **D3** | Concurrency, Isolation & Multi-Process / Multi-Thread Behavior | **11%** | 3.1 Thread-Safety & Connection/Pool Semantics (30%) · 3.2 Multi-Process Access & Lock Contention Control (40%) · 3.3 Isolation, Snapshot Consistency & WAL Hygiene (30%) |
| **D4** | Query, Hybrid Retrieval & Graph Capabilities | **12%** | 4.1 Hybrid Search Correctness & Fusion (30%) · 4.2 Filtered Retrieval & Recall Integrity (25%) · 4.3 Graph Data Model & Traversal Expressiveness (25%) · 4.4 Pagination, Determinism & Result Contracts (20%) |
| **D5** | Scalability, Indexing & Resource Management | **11%** | 5.1 Vector & Lexical Indexing Architecture (35%) · 5.2 Memory, Compute & Embedded Model Lifecycle (35%) · 5.3 Compaction, Vacuum & Disk Space Reclamation (30%) |
| **D6** | Day-2 Operations: Backup, Restore, Integrity, Recovery & Sync | **10%** | 6.1 Online Hot Backup & Verified Restore (35%) · 6.2 Integrity Verification & Repair Tooling (30%) · 6.3 Export/Import, Portability & Sync/Replication (35%) |
| **D7** | Governance, Security, Isolation & Compliance | **9%** | 7.1 Encryption at Rest & Key Management (30%) · 7.2 Multi-Tenancy, Access Scoping & Injection Defense (25%) · 7.3 Provenance, Temporal Validity & Auditability (25%) · 7.4 Physical Erasure & Retention (20%) |
| **D8** | Observability, Diagnostics & Error Semantics | **6%** | 8.1 Query Explain & Performance Profiling (35%) · 8.2 Structured Errors & Failure Semantics (35%) · 8.3 Metrics, Tracing & Health Checks (30%) |
| **D9** | Developer Experience, SDK Parity, API Stability & Ecosystem | **7%** | 9.1 API Stability & SemVer Discipline (35%) · 9.2 Multi-Language SDK Parity & Idiomatic Ergonomics (35%) · 9.3 Operator CLI, MCP Server & Production Docs (30%) |
| **D10** | Verification, Reliability Engineering & Release Supply Chain | **8%** | 10.1 Crash, Fault-Injection & Concurrency Testing (35%) · 10.2 Property-Based, Fuzz & Golden/Upgrade Testing (30%) · 10.3 Cross-Platform CI, Packaging & Post-Publish Verification (35%) |

### Composite Score Formula

```text
domain_score[i] = round(sum(sub_weight * sub_score) - domain_penalty, 1)
composite_score = round(sum(domain_weight[i] * domain_score[i] for i in 1..10), 2)
```

---

## 3. Readiness Tiers

| Tier | Verdict | Composite Score | Minimum Domain Floors | Allowed Production Scope |
| :---: | :--- | :---: | :--- | :--- |
| **Tier 0** | **Prototype / Not Ready** | `< 2.0` | Any Hard Gate `HG-1..HG-4` failed | Local demos/experiments only. Do not store irreplaceable data. |
| **Tier 1** | **Pre-Production Beta** | `2.0 – 2.9` | D1 >= 2.0; no `HG-1..HG-3` failure | Internal dev, ephemeral caches, or rebuildable derived indexes only. |
| **Tier 2** | **Narrow Single-Process Embedded Production** | `3.0 – 3.6` | All domains >= 2.5; **D1 >= 3.5**; **D2, D3, D6 >= 3.0**; passes `HG-1..HG-6` | Production within an explicitly bounded envelope (single-host/single-writer app, documented scale ceiling, OS-level disk encryption, scheduled ops). |
| **Tier 3** | **General Embedded Production** | `3.7 – 4.3` | All domains >= 3.5; **D1 >= 4.0**; **D2, D3, D4, D6, D10 >= 3.8**; passes `HG-1..HG-9` | Broad production deployment for business-critical apps, multi-process local services (app+CLI+MCP), and persistent AI agent stores. |
| **Tier 4** | **Mission-Critical / Best-in-Class** | `>= 4.4` | All domains >= 4.0; **D1, D2, D6, D10 >= 4.5**; passes `HG-1..HG-10` | Regulated, high-availability, multi-tenant, or zero-data-loss production systems comparable to SQLite/Turso/SurrealDB gold standards. |

---

## 4. Hard Gates (Must-Have Blockers)

Failing any Hard Gate caps the overall tier regardless of composite score:

| Gate ID | Failure Condition | Maximum Verdict Cap |
| :---: | :--- | :--- |
| **HG-1 (Durability)** | Committed writes can be silently lost on clean close or process crash (`SIGKILL`), or crash leaves unrecoverable/corrupt store. | **Capped at Tier 0** |
| **HG-2 (Cross-Index Atomicity)** | Crash or rollback causes silent permanent divergence between primary records, graph edges, FTS, and vector indexes with no detection/recovery. | **Capped at Tier 1** |
| **HG-3 (Format Safety)** | Opening a store created by a newer/incompatible format silently corrupts data instead of failing closed; or zero upgrade path exists between releases. | **Capped at Tier 1** |
| **HG-4 (Data Integrity)** | No verified way to check store structural + logical integrity, or no safe way to take a consistent backup without risking WAL/sidecar corruption. | **Capped at Tier 1** |
| **HG-5 (Concurrency Safety)** | Multi-thread use causes UB/deadlock/data race, OR a second process opening the DB (e.g., operator CLI / MCP) corrupts the file instead of locking/failing cleanly. | **Capped at Tier 1** |
| **HG-6 (Query Correctness)** | Filtered vector/hybrid queries suffer silent post-filter recall collapse or injection vulnerabilities (SQL/FTS/graph) with no documented/enforced mitigation. | **Capped at Tier 1** |
| **HG-7 (Bounded Resources)** | Unbounded WAL growth (checkpoint starvation) or unbounded memory/model allocation causes predictable OOM/disk-full crashes under sustained production workload. | **Capped at Tier 2** |
| **HG-8 (Scale Ceiling)** | Vector/hybrid latency breaches interactive SLAs (e.g., >500ms P99) at moderate production scale (~250K+ records) with no ANN/quantization/partitioning path. | **Capped at Tier 2** |
| **HG-9 (Governance & Compliance)** | Sensitive deleted records remain recoverable in active indexes or freelist/WAL after purge (fails GDPR physical erasure), or tenant/namespace isolation can be bypassed. | **Capped at Tier 2** |
| **HG-10 (Verification & Stability)** | Pre-1.0 unstable public APIs/formats with breaking churn, missing cross-platform release smoke tests, or lack of automated crash/upgrade-fixture CI tests. | **Capped at Tier 2** |

---

## 5. Domain Anchor Criteria & Audit Protocol

Full per-domain 3/4/5 scoring anchors and concrete measurement probes (`Probe 1A` through `Probe 10B`) are preserved verbatim in [00-competitive-rubric-deliverable.md](runs/2026-11-28-v0.8.30/00-competitive-rubric-deliverable.md).
