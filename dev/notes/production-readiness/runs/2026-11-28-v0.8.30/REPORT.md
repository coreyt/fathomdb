---
title: FathomDB 0.8.30 Production Database Feature Readiness Review
status: SNAPSHOT
date: 2026-11-28
target_version: 0.8.30
target_commit: 2d0132a1b
composite_score: 2.99
readiness_tier: Tier 1 (Pre-Production Beta)
---

# FathomDB `0.8.30` Production Database Feature Readiness Review

**Evaluated Target:** FathomDB `0.8.30` (Axis W `0.8.30`, Axis E `0.8.0`, `SCHEMA_VERSION = 37`, commit `2d0132a1b`)

**Review Date:** 2026-11-28

**Supporting Snapshot Artifacts:**

- [Independent Competitive Landscape & Rubric](00-competitive-rubric-deliverable.md)
- [Audit — Domains 1–3 (Storage, Migrations, Concurrency)](01-audit-domains-1-3-storage-schema-concurrency.md)
- [Audit — Domains 4–6 (Query, Scale, Day-2 Ops)](02-audit-domains-4-6-query-scale-ops.md)
- [Audit — Domains 7–10 (Governance, Observability, DX, Verification)](03-audit-domains-7-10-governance-obs-dx-verify.md)
- [Empirical Probe Execution Log](04-empirical-probes.md)

---

## Executive Verdict

| Metric | Result |
| :--- | :--- |
| **Raw Weighted Composite Score** | **2.99 / 5.00** |
| **Hard-Gate Verdict Cap** | **Capped at Tier 1** (`HG-3` Format Upgrade Path; `HG-7..HG-10` cap Tier 3) |
| **Final Readiness Tier** | **Tier 1 — Pre-Production Beta** (approaching Tier 2 once upgrade/backup/export gaps close) |
| **Strongest Domains** | **D1 Core Storage & ACID (3.7)**, **D4 Hybrid Retrieval & Graph (3.5)**, **D3 Concurrency (3.3)**, **D8 Observability (3.3)**, **D10 Verification & Supply Chain (3.3)** |
| **Weakest Domains (Tier 2 Blockers)** | **D6 Day-2 Operations (1.8)**, **D2 Schema & Format Evolution (2.4)**, **D5 Scalability & Compaction (2.7)**, **D7 Encryption/Tenancy (2.8)**, **D9 API Stability & Packaging (2.8)** |

**Core Takeaway:** FathomDB `0.8.30` has an unusually disciplined, well-tested embedded storage and governance core — outperforming embedded peers like Chroma, DuckDB `vss`, and Qdrant Local on cross-index consistency, fail-closed corruption detection, pre-KNN filter recall integrity, provenance/bi-temporal governance, raw-byte-verified GDPR physical erasure, 3-language SDK parity, and 5-platform post-publish registry verification. However, as a **production database for irreplaceable long-lived data**, it is decisively held at **Tier 1 (Pre-Production Beta)** by operational lifecycle gaps rather than core engine correctness: **zero in-place schema/format migrations** (4 format bumps in 6 micro releases), **no logical export/import**, **no online hot backup or restore**, **no disk-space reclamation (`VACUUM`)**, **no cross-process read-only access** (CLI/MCP cannot inspect a live DB), **brute-force O(N) vector scaling ceiling (~50k–100k records)**, and **no encryption at rest**.

---

## Master Domain Scorecard

| # | Domain | Weight | Sub-Scores | Domain Score | Weighted Pts | Penalties | Key Summary |
| :-: | :--- | :---: | :--- | :---: | :---: | :---: | :--- |
| **D1** | Core Storage, ACID & Crash Safety | 15% | 1.1: `4.0` · 1.2: `3.2` · 1.3: `3.8` | **3.7** | 0.555 | 0 | Single-file WAL + `BEGIN IMMEDIATE` across canonical/FTS/EAV; durable async vector recovery; strong fail-closed open probes. Gaps: `synchronous=NORMAL` power-loss window, `AC-034c` unimplemented, `foreign_keys=OFF`. |
| **D2** | Schema & Store-Format Evolution | 11% | 2.1: `4.5` · 2.2: `0.5` · 2.3: `2.5` | **2.4** | 0.264 | 0 | Exemplary fail-closed `user_version == 37` admission. **Blocker:** zero in-place production migrations (4 format bumps in 6 micro releases, fresh-DB-only); cannot swap embedder model/dim in place. |
| **D3** | Concurrency, Isolation & WAL | 11% | 3.1: `4.2` · 3.2: `2.3` · 3.3: `3.6` | **3.3** | 0.363 | 0 | Solid in-process topology (1 writer, 8 readers, GIL-detached Py, Tokio-offloaded TS) & starvation-free HMAC frozen contexts. Gaps: strict single-process `.lock` blocks live CLI/MCP reads; no NFS check; no periodic WAL checkpointer. |
| **D4** | Query, Hybrid Retrieval & Graph | 12% | 4.1: `3.9` · 4.2: `3.4` · 4.3: `3.0` · 4.4: `3.7` | **3.5** | 0.420 | 0 | Single-snapshot FTS5+`vec0`+RRF+CE hybrid, pre-KNN eligibility preventing post-filter collapse, HMAC keyset pagination. Gaps: equality-only custom filters (max 10), dead `status` filter, 512-token cap, graph capped at <=3 hops / <=50 rows without Cypher/Datalog. |
| **D5** | Scalability, Indexing & Resources | 11% | 5.1: `2.3` · 5.2: `3.9` · 5.3: `1.8` | **2.7** | 0.297 | 0 | Strong SHA-256 model caching, CPU/CUDA policy, `release_models()`, Tegra pool. Gaps: brute-force O(N) `vec0` (~147ms @ 100k, ~1.5–2.3s @ 1M; no ANN pre-2.x); **zero `VACUUM`/`auto_vacuum`** (DB never shrinks). |
| **D6** | Day-2 Operations | 10% | 6.1: `1.8` · 6.2: `3.4` · 6.3: `0.5` | **1.8** | 0.180 | 0 | 17 `doctor` + 6 `recover` verbs and immutable `data-plane-integrity`. **Severe gaps:** no online hot backup/restore (`safe-export` requires downtime + reads full DB into RAM); **no logical export/import**; no CDC/replication; `data-plane-integrity` caps at 10k work units. |
| **D7** | Governance, Security & Compliance | 9% | 7.1: `0.0` · 7.2: `3.1` · 7.3: `4.5` · 7.4: `4.3` | **2.8** | 0.252 | 0 | Standout provenance, temporal validity, atomic actuation, and raw-byte-verified GDPR physical erasure. Gaps: **zero encryption at rest**, single-tenant only (MCP `scope` unimplemented), unresolved SR-005 lock symlink TOCTOU, unenforced `retention_json` TTL. |
| **D8** | Observability & Error Semantics | 6% | 8.1: `3.1` · 8.2: `3.9` · 8.3: `2.7` | **3.3** | 0.198 | 0 | 47-class cross-SDK error hierarchy, opt-in explain sidecar, bounded Python logger. Gaps: no stage `timings_ms` in explain, no `tracing`/OTel in engine/SDK/CLI, `errors_by_code` dropped in Py/TS, no `is_retryable()`, message-less `WriteValidationError`. |
| **D9** | DX, SDK Parity & Stability | 7% | 9.1: `1.8` · 9.2: `3.8` · 9.3: `2.7` | **2.8** | 0.196 | 0 | 53 governed ops verified across Rust/Py/TS with shared conformance fixture. Gaps: pre-1.0 breaking churn, source-only CLI (`cargo install`), `publish=false` MCP server, Node `>=25 <27` excludes LTS, missing `py.typed` & Python `Engine` context manager. |
| **D10** | Verification & Supply Chain | 8% | 10.1: `3.7` · 10.2: `2.4` · 10.3: `3.8` | **3.3** | 0.264 | 0 | ~4,974 real-DB tests, 5-platform + Tegra post-publish registry smokes, `gitleaks`. Gaps: no `cargo-fuzz`, no power-loss VM tests, no upgrade fixtures, **`cargo deny`/`cargo audit` unwired in CI**, **Dependabot paused across all 5 ecosystems**. |
| | **TOTAL** | **100%** | | **2.99 / 5.00** | **2.989** | **0** | **Capped at Tier 1 (Pre-Production Beta)** |

---

## Hard-Gate Verdict Table

| Gate | Requirement | Status | Evidence & Impact |
| :-: | :--- | :---: | :--- |
| **HG-1** | **Durability** (zero silent write loss on close/`SIGKILL`) | **PASS (Caveat)** | Canonical writes commit synchronously to WAL before ack (`SIGKILL`-safe). Caveat: `synchronous=NORMAL` has an OS-crash/power-loss window and `AC-034c` is unimplemented. |
| **HG-2** | **Cross-Index Atomicity** (no unrecoverable silent index drift) | **PASS** | Canonical + FTS5 + EAV share one SQLite tx; async `vec0` is durably tracked, crash-resumed on reopen, and verifiable/rebuildable. |
| **HG-3** | **Format Safety** (fail-closed + safe release upgrade path) | **FAIL** | Strict fail-closed on `user_version != 37`, **but zero in-place migration or logical export/import upgrade path** across releases (4 format bumps in 6 micros). **Caps overall verdict at Tier 1.** |
| **HG-4** | **Data Integrity** (verified integrity check + consistent backup) | **CONDITIONAL** | Passes offline only for small DBs (`safe-export` requires app downtime + full-DB RAM hash; `data-plane-integrity` caps at 10k rows). Fails live/uninterrupted production. |
| **HG-5** | **Concurrency Safety** (thread-safe + no multi-process corruption) | **PASS** | Thread-safe in-process; second process fails cleanly with `DatabaseLocked` (exit `71`) without corruption. |
| **HG-6** | **Query Correctness** (no silent filter collapse or injection) | **PASS** | Pre-KNN `vec0` eligibility prevents post-filter collapse on supported filters; FTS5/filter/graph/SSRF injection defenses verified. |
| **HG-7** | **Bounded Resources** (no unbounded disk/WAL/RAM growth) | **CONDITIONAL FAIL** | Frozen reads do not starve WAL, and model memory is bounded. However, `.sqlite` never shrinks (no `VACUUM`), `safe-export` & `recompute-mean` load full DB/vectors into RAM, and `embed_batch` lacks chunking. **Caps at Tier 2.** |
| **HG-8** | **Scale Ceiling** (interactive SLAs at ~250k+ records) | **FAIL** | Brute-force `vec0` reaches ~147 ms p50 @ 100k and ~1.5–2.3 s @ 1M; no ANN until post-1.0. **Caps at Tier 2.** |
| **HG-9** | **Governance & Compliance** (physical erasure + isolation) | **CONDITIONAL** | Best-in-class raw-byte-verified GDPR erasure, but zero encryption at rest, no multi-tenant scoping, unresolved `SR-005` symlink TOCTOU, and unenforced TTL retention. **Caps at Tier 2.** |
| **HG-10** | **Verification & Stability** (1.0 contract, CI crash/upgrade/audit) | **FAIL** | Pre-1.0 breaking churn, zero upgrade fixtures, zero coverage-guided fuzzing, unwired `cargo deny`/`cargo audit`, paused Dependabot. **Caps at Tier 2.** |

---

## Safe Operating Envelope Today (`0.8.30`)

FathomDB `0.8.30` can only be safely deployed today if ALL of the following constraints hold:

1. **Rebuildable or externally sourced data** (can tolerate full re-ingestion on store-format bumps until migrations or logical export/import land).
2. **Single-process exclusive ownership** (no concurrent CLI/MCP/worker processes; scheduled downtime acceptable for `safe-export` and `data-plane-integrity`).
3. **Small-to-moderate corpus (`<= 50k` dense vectors)** for interactive latency (and `<= 10k` authority rows if relying on `data-plane-integrity`), with bounded write/delete churn (since `.sqlite` cannot shrink in place).
4. **Trusted single-tenant host with OS-level disk encryption** (no native encryption at rest or tenant isolation).
5. **Pinned exact release versions** (`==0.8.30` / `--save-exact`) on Node 25–26, Python 3.10–3.12, or Rust 1.95, accepting `synchronous = NORMAL` power-loss semantics.

---

## Competitive Positioning Summary

- **Ahead of embedded peers on:** Single-file cross-index consistency (vs Chroma / DuckDB `vss` split-brain), mandatory provenance + atomic actuation + lifecycle state machines, raw-byte-verified GDPR physical erasure, pre-KNN filter recall integrity, 3-language SDK parity, and 5-platform post-publish registry smoke tests.
- **Behind production peers on:** Format longevity & upgrades (SQLite, DuckDB, LanceDB, Turso), online hot backup & logical export/import, vector scale beyond ~50k–100k (LanceDB, Turso DiskANN, SurrealDB, Qdrant), native encryption at rest (Turso, DuckDB, SurrealDB), and multi-hop declarative graph expressiveness (LadybugDB/Kùzu, SurrealDB).

See [Path to Production Readiness Checklist](../../PATH-TO-PRODUCTION-CHECKLIST.md) for the live, prioritized action list tracked across releases.
