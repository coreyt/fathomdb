---
title: FathomDB Path to Production Readiness Checklist
status: ACTIVE
updated: 2026-12-02
baseline_version: 0.8.30
baseline_commit: 2d0132a1b
baseline_score: 2.99
baseline_tier: Tier 1 (Pre-Production Beta)
---

# FathomDB — Path to Production Readiness Checklist

Living engineering checklist derived from the independent competitive rubric ([RUBRIC.md](RUBRIC.md)) and baseline `0.8.30` assessment ([REPORT.md](runs/2026-11-28-v0.8.30/REPORT.md)). Use this file during development to prioritize work, check off completed gates with commit/PR evidence, and measure progress toward **Tier 2** and **Tier 3** production readiness.

## Current Readiness Snapshot

| Dimension | Baseline (`0.8.30`) | Tier 2 Target | Tier 3 Target | Status |
| :--- | :---: | :---: | :---: | :--- |
| **Composite Score** | **2.99 / 5.00** | `>= 3.00` | `>= 3.70` | 0.01 pts from Tier 2 numeric threshold; blocked by D2/D6 floors & `HG-3` |
| **D1 Core Storage & ACID (15%)** | **3.7** | `>= 3.5` | `>= 4.0` | Meets Tier 2 |
| **D2 Schema & Format Evolution (11%)** | **2.4** | `>= 3.0` | `>= 3.8` | **Tier 2 Blocker** |
| **D3 Concurrency & WAL (11%)** | **3.3** | `>= 3.0` | `>= 3.8` | Meets Tier 2 |
| **D4 Query, Hybrid & Graph (12%)** | **3.5** | `>= 2.5` | `>= 3.8` | Meets Tier 2 |
| **D5 Scalability & Compaction (11%)** | **2.7** | `>= 2.5` | `>= 3.5` | Meets Tier 2 floor; fails `HG-7`/`HG-8` for Tier 3 |
| **D6 Day-2 Operations (10%)** | **1.8** | `>= 3.0` | `>= 3.8` | **Tier 2 Blocker** |
| **D7 Governance & Security (9%)** | **2.8** | `>= 2.5` | `>= 3.5` | Meets Tier 2 floor; fails `HG-9` for Tier 3 |
| **D8 Observability & Errors (6%)** | **3.3** | `>= 2.5` | `>= 3.5` | Meets Tier 2 |
| **D9 DX, SDK Parity & Stability (7%)** | **2.8** | `>= 2.5` | `>= 3.5` | Meets Tier 2 floor; fails `HG-10` for Tier 3 |
| **D10 Verification & Supply Chain (8%)** | **3.3** | `>= 2.5` | `>= 3.8` | Meets Tier 2 floor; fails `HG-10` for Tier 3 |

---

## Hard-Gate Tracker (`HG-1` .. `HG-10`)

- [x] **HG-1 (Durability — Tier 0 cap):** Clean close and `SIGKILL` preserve committed canonical writes (`WAL + synchronous=NORMAL`). *(Caveat: add optional `synchronous=FULL` + OS power-loss proof in P1.)*
- [x] **HG-2 (Cross-Index Atomicity — Tier 1 cap):** Canonical + FTS5 + EAV share one SQLite tx; async `vec0` is durably tracked, crash-resumed on reopen, and verifiable/rebuildable.
- [x] **HG-3 (Format Safety — Tier 1 cap):** Unblocked in `0.8.34` (`PR-01` streaming `logical-export/v2` + `PR-02` standing Schema `37 -> 38 -> 39 -> 40` `MigrationChainRunner` + `_fathomdb_schema_migrations` ledger + QEMU/KVM `dm-flakey` mid-migrate cut).
- [x] **HG-4 (Data Integrity — Tier 1 cap):** Unblocked in `0.8.34` (`PR-03` Phase A governed `Engine::backup` `VACUUM INTO` + streaming SHA-256 + `PR-04` resumable/unbounded `doctor data-plane-integrity`).
- [x] **HG-5 (Concurrency Safety — Tier 1 cap):** Thread-safe in-process; second process fails cleanly with `DatabaseLocked` (exit `71`) without corruption.
- [x] **HG-6 (Query Correctness — Tier 1 cap):** Pre-KNN `vec0` filtering prevents post-filter collapse on supported filters; FTS5/filter/graph/SSRF injection defenses verified.
- [ ] **HG-7 (Bounded Resources — Tier 2 cap):** Unblock via `PR-03` (streaming `safe-export` hash), `PR-05` (`auto_vacuum`/compaction + WAL checkpointer), and `PR-12` (streaming `recompute-mean` + `embed_batch` chunking).
- [ ] **HG-8 (Scale Ceiling — Tier 2 cap):** Unblock via `PR-11` (ANN/DiskANN/partitioned indexing for >=250k–1M vectors).
- [ ] **HG-9 (Governance & Compliance — Tier 2 cap):** Physical GDPR erasure passes; unblock full Tier 3/4 compliance via `PR-06` (`SR-005`), `PR-19` (encryption at rest), and `PR-20` (tenant/namespace scoping + TTL).
- [ ] **HG-10 (Verification & Stability — Tier 2 cap):** Unblock via `PR-07` (CI dep audits), `PR-13` (coverage-guided fuzzing + upgrade fixtures), and `PR-18` (1.0 API/format freeze).

---

## Phase 1 (P0) — Unlock Tier 2: Narrow Single-Process Embedded Production

*Goal: Lift **D2 >= 3.0**, **D6 >= 3.0**, composite **>= 3.3**, and clear **HG-3** & **HG-4** so teams can safely store irreplaceable data in single-process embedded production.*

- [x] **PR-01 — Lossless Logical Export & Import (CLI + SDK)** `[D6, D2, HG-3]` *(Landed in `0.8.34` Slice 30, `4945e462a`)*
  - **Gap:** `logical_export.rs` ships an internal single-JSON `v1` seam, but streaming NDJSON `fathomdb export`/`import` (`v2`) CLI/archive workflow is not yet shipped (`dev/plans/0.8.34/scope.md`).
  - **Acceptance:** Streaming export of all durable authority tables (`canonical_nodes`, `canonical_edges`, provenance, dependencies, `non_canonical_terminal_cursors`, `_fathomdb_dependency_closures`, operational state/collections, `_fathomdb_vector_kinds`, projection declarations) + lossless import into a fresh DB (initialized with `PRAGMA auto_vacuum = INCREMENTAL`); verified by round-trip equality test without loading entire DB into RAM.
  - **Verification:** Add round-trip CLI + engine test suite to `HOW-TO-RUN.md` Step 3.

- [x] **PR-02 — Supported Release-to-Release Upgrade Path (`N-1 -> N` Migration + Historical Fixtures)** `[D2, D10, HG-3]` *(Landed in `0.8.34` Slices 10, 20 & 50: `5b8e9d338`, `e0b7a88e1`, `f0547d5d2`)*
  - **Gap:** On `HEAD` (`0.8.32`/`0.8.33`, Schema `39`), narrow `37 -> 38` and `38 -> 39` helpers landed in `operator/migrate.rs`, but CLI chaining is hardcoded per pair (creating redundant backups), `_fathomdb_migrations` is dead/unpopulated, there is no `--plan`/`--dry-run`, no explicit `secure_delete=ON`/`synchronous=FULL` on migrate connections, and `agent-lint-migrations.py` misses inline Rust `STEP_*_SQL`.
  - **Acceptance:** Remediate the `gemini-4-carbon-medium` findings (`schema-management-review-carbon-medium.md`) and deliver `MigrationChainRunner`, `_fathomdb_schema_migrations` ledger (dropping `_fathomdb_migrations`), single streaming pre-chain backup, `--plan`, hardened PRAGMAs, golden historical fixture CI matrix (`v37`/`v38`/`v39`), and Rust-backed migration linter per `dev/design/schema-management/`.
  - **Verification:** `SM-AC-01`..`SM-AC-15` green in CI.

- [x] **PR-03 — Live Online Hot Backup (`VACUUM INTO`), Streaming Checksum, Verified Restore & Litestream Study** `[D6, D5, HG-4, HG-7]` *(Phase A landed in `0.8.34` Slice 40, `cd840f034`; Phase B Live CLI + Litestream Target: `0.8.37`)*
  - **Gap:** `doctor safe-export` requires closing the live `Engine` (exit `71`) and calls `std::fs::read(out)` (full-DB RAM OOM hazard in `operator.rs:290`); no `restore` or `verify-export` command exists; Litestream conflicts with `wal_checkpoint(TRUNCATE)` and `wal_autocheckpoint`.
  - **Acceptance:** (`0.8.34` Phase A) Implement `Engine::backup(out_path)` using native SQLite **`VACUUM INTO 'path'`** on a pooled `query_only=ON` reader connection, replace `std::fs::read` with `64 KiB` streaming SHA-256 hashing, ship `fathomdb doctor verify-export` + verified restore; (`0.8.37` Phase B, paired with `PR-08`) unlock live out-of-process CLI `safe-export` and evaluate/design opt-in Litestream-compatible WAL/checkpoint mode (reconciling `wal_checkpoint(TRUNCATE)` vs GDPR erasure).
  - **Verification:** Probe 6A — continuous `VACUUM INTO` hot backup under concurrent write/projection/erasure load -> restore to fresh dir -> `integrity_check` + logical invariant + hybrid search pass.

- [x] **PR-04 — Resumable 10k-Bounded + Offline Unbounded `doctor data-plane-integrity` & Fix `check-integrity` Oracle** `[D6, HG-4]` *(Landed in `0.8.34` Slice 40, `cd840f034`)*
  - **Gap:** `data-plane-integrity` hard-caps `max_work_units <= 10_000` with no resume cursor and no unbounded offline mode; `check-integrity` accepts no-op `--quick`/`--round-trip` flags and has a weak full-findings test oracle (`coverage-audit.md:73`).
  - **Acceptance:** Keep the `10_000` work-unit budget as a bounded mode **and make it resumable** (opaque cursor/checkpoint token across quiescent runs), AND add an explicit **offline unbounded integrity mode** (`--unbounded`) for full-store audits; remove or implement `--quick`/`--round-trip`; add deterministic data-page corruption test asserting exit `65` and exact findings code.
  - **Verification:** CLI tests auditing a >15k-row DB via both multi-step resumable 10k runs and `--unbounded`, plus deterministic corruption test in `fathomdb-cli/tests/`.

- [x] **PR-05 — Hot/Non-Blocking Disk-Space Reclamation (`auto_vacuum = INCREMENTAL` + `incremental_vacuum(N)`) & Steady-State WAL Hygiene** `[D5, D3, HG-7]` *(Landed in `0.8.34` Slices 20 & 40: `e0b7a88e1`, `cd840f034`)*
  - **Gap:** `PRAGMA auto_vacuum` is never set (`NONE`), no `incremental_vacuum` verb exists (main `.sqlite` grows monotonically under churn), and no periodic WAL checkpointer exists outside erasure.
  - **Acceptance:** Enable `PRAGMA auto_vacuum = INCREMENTAL` on new stores (before first table creation; existing stores convert via `VACUUM INTO` or `fathomdb export`/`import`), expose bounded online `Engine::compact(max_pages)` / `fathomdb doctor compact` running small-batch `PRAGMA incremental_vacuum(N)` + `PRAGMA wal_checkpoint(PASSIVE)` between writes (hard rule: **never run full in-place `VACUUM` on a live hot DB**), preserve `PRAGMA secure_delete = ON` GDPR zeroing before truncation, and add WAL/freelist telemetry + checkpoint guardrail.
  - **Verification:** Probe 5B — 50% update + 50% delete churn over 50k rows -> verify disk size shrinks measurably under concurrent readers without long write stalls, raw-byte GDPR canary remains 0, and WAL stays bounded.

- [x] **PR-06 — Close Unresolved `SR-005` Sidecar Lock Symlink/TOCTOU Hardening** `[D7, HG-9]` *(Landed in `0.8.34` Slice 20, `e0b7a88e1`)*
  - **Gap:** `open.rs:447-470` still opens existing `<db>.sqlite.lock` without `O_NOFOLLOW | O_CLOEXEC` (POSIX) or `FILE_ATTRIBUTE_REPARSE_POINT` (Windows) before calling `set_len(0)`.
  - **Acceptance:** Apply `O_NOFOLLOW | O_CLOEXEC` on Unix and reparse-point rejection on Windows when opening `.lock`; fail closed with typed error if `.lock` is a symlink or non-regular file.
  - **Verification:** Unit/integration test pre-populating `<db>.sqlite.lock` as a symlink and asserting open refusal with untouched symlink target.

- [x] **PR-07 — Wire Supply-Chain Vulnerability & License Audits into CI** `[D10, HG-10]` *(Landed in `0.8.34` Slice 10, `5b8e9d338`)*
  - **Gap:** `deny.toml` exists but `cargo deny`, `cargo audit`, `npm audit`, and `pip-audit` are not wired in CI; Dependabot is paused (`open-pull-requests-limit: 0`) across all 5 ecosystems.
  - **Acceptance:** Add scheduled + PR advisory CI jobs running `cargo deny check`, `cargo audit`, `npm audit --audit-level=high`, and `pip-audit`; re-enable Dependabot security-updates-only or a documented weekly automated advisory triage workflow.
  - **Verification:** Green security-audit CI run in `.github/workflows/ci.yml`.

---

## Phase 2 (P1) — Unlock Tier 3: General Embedded Production

*Goal: Lift all domains `>= 3.5` (**D1 >= 4.0**, **D2/D3/D4/D6/D10 >= 3.8**), composite **>= 3.70**, and pass **HG-7..HG-10**.*

- [ ] **PR-08 — Cross-Process Read-Only Coexistence (`Engine::open_readonly`)** `[D3, D6, D9]` *(Target: `0.8.37`)*
  - **Gap:** Exclusive `.lock` prevents running `fathomdb doctor`, `fathomdb-mcp`, or read-only workers while the application holds the DB open.
  - **Acceptance:** Support shared/reader lock protocol (or WAL-safe read-only handle) so read-only CLI inspection and `fathomdb-mcp` can query a live writer DB concurrently without corruption or write interference; add NFS/network-FS detection warning.
  - **Verification:** Probe 3B — live writer process + concurrent CLI `doctor` & MCP reader process hammering one DB for 60s with zero corruption or false lock errors.

- [ ] **PR-09 — Configurable Durability Mode (`synchronous = FULL`) & OS-Crash / `ENOSPC` Qualification** `[D1, D10, HG-1]`
  - **Gap:** Writer hardcodes `synchronous = NORMAL` (asymmetric with projection workers' default `FULL`); `AC-034c` OS-crash test is permanently `#[ignore]`; `SQLITE_FULL` is tested only via `max_page_count`.
  - **Acceptance:** Align writer/runtime `synchronous` policy and expose explicit durability config (`Normal` vs `Full`); add real loopback/tmpfs `ENOSPC` test and vm/dm-flakey or power-loss-model qualification (`AC-034c`); evaluate enabling `PRAGMA foreign_keys = ON`.
  - **Verification:** Passing `ENOSPC` and durability-mode tests in `fathomdb-engine`.

- [ ] **PR-10 — Prebuilt `fathomdb-cli` Binaries, Published `fathomdb-mcp`, & Node LTS Support** `[D9, D10]`
  - **Gap:** CLI requires Rust 1.95 `cargo install`; `fathomdb-mcp` is `publish = false`; Node `engines` (`>=25 <27`) excludes Node 22/24 LTS.
  - **Acceptance:** Attach prebuilt `fathomdb` CLI binaries for all 5 generic targets to GitHub Releases (with SHA-256 checksums); graduate `fathomdb-mcp` from `publish = false` once evaluation completes; expand Node N-API support to active LTS lines (Node 22/24+).
  - **Verification:** Post-publish smoke tests install and execute prebuilt CLI and MCP artifacts on clean runners.

- [ ] **PR-11 — Vector Scale Curve (10k/100k/250k/500k), `< 100 ms` Forecast, Engine Vector Scaling & Evidence-Gated Chunking** `[D5, D4, HG-8]` *(Roadmap: Needs discussion before planning — see `vector-scaling-chunking-and-index-hold-note.md`)*
  - **Gap:** Brute-force `sqlite-vec` hits ~147 ms p50 @ 100k and ~1.5–2.3 s @ 1M (prior 1M run hit disk limits); upstream SQLite core will not ship ANN and `sqlite-vec` remains flat/brute-force. Overflow chunking is parked behind [vector-scaling-chunking-and-index-hold-note.md](vector-scaling-chunking-and-index-hold-note.md) tripwires (T1–T3; archived at `2b750478b^:dev/design/overflow-chunking-reevaluation.md`) because prior pooled hybrid recall was flat while scan cost multiplied.
  - **Acceptance:**
    1. Run controlled latency/disk/RSS benchmarks at **10k, 100k, 250k, and 500k** vectors (sized to stay within local disk budget) and fit the empirical scaling curve to forecast the exact `< 100 ms` crossing point + run E1 overhead attribution (`2b750478b^:dev/design/1-2M-chunk-scaling-DECISION-BRIEF.md`).
    2. Decide and implement FathomDB-owned vector acceleration: fast packed/SIMD exact-scan kernel (Path A, targeting `< 100 ms` into 1–2M) and/or engine-owned ANN (IVF/DiskANN/HNSW) for >=500k–1M+ scale with `>= 0.90` recall@10 under filters.
    3. **Do NOT implement chunked embedding until evidence justifies it:** design a properly powered long-document/paraphrase answer-level test set (evaluating T1–T3 in [vector-scaling-chunking-and-index-hold-note.md](vector-scaling-chunking-and-index-hold-note.md)) to prove where hybrid/answer quality actually improves enough to pay for chunk overhead.
  - **Verification:** Committed 10k/100k/250k/500k benchmark receipts + `< 100 ms` forecast + E1 attribution report before selecting kernel vs ANN; chunking gated on T1/T3 evidence.

- [ ] **PR-12 — Eliminate Remaining RAM / GPU Resource Cliffs** `[D5, HG-7]`
  - **Gap:** `doctor recompute-mean` buffers all vector BLOBs into RAM at once; `CandleBgeEmbedder::embed_batch` lacks internal batch chunking; no `FATHOMDB_OFFLINE=1` env kill-switch; co-resident CUDA context reset (`CudaContextLost`) can crash on `CudaSlice` drop at close.
  - **Acceptance:** Stream `recompute-mean` in two bounded passes (online mean + chunked re-quantization); chunk `embed_batch` internally; add `FATHOMDB_OFFLINE=1`; land upstream/fork safe `CudaSlice` drop after context loss; expose configurable SQLite `cache_size`.
  - **Verification:** Memory-bounded tests under large batch/corpus + offline kill-switch refusal test.

- [ ] **PR-13 — Coverage-Guided Fuzzing (`cargo-fuzz`), Mutation Checks & Placeholder Cleanup** `[D10, HG-10]`
  - **Gap:** Zero `cargo-fuzz` targets (allocated to 0.8.31); 7 `#[ignore]` placeholder tests in `recovery_cli.rs`; `slice135_robustness_first` gated to `debug_assertions` only; `durability_soak` skipped outside `AGENT_LONG=1`.
  - **Acceptance:** Add `cargo-fuzz` targets for query/filter compiler, wire/cursor/frozen decoders, and MCP argument parsing with CI smoke budget; retire/map the 7 `recovery_cli.rs` placeholders with real assertions; add scheduled nightly `AGENT_LONG=1` soak CI job.
  - **Verification:** Zero crashes across fuzz smoke runs and retired `#[ignore]` placeholders.

- [ ] **PR-14 — Dedicated Release Focus: Low-Latency Observability, Error Ergonomics & SDK Polish** `[D8, D9]` *(Roadmap: Needs discussion before planning — candidate `0.8.38` / `0.9.0`; see `dev/design/low-latency-observability.md`)*
  - **Scope & Scheduling Direction:** Schedule as a **dedicated focused release** covering D8 + D9 together, with strict latency-preservation gates so observability never clogs the low-latency hot path.
  - **Gap:** `QueryTrace` lacks per-stage `timings_ms` (deferred Q3) and `GraphFrontierStats`; zero `tracing`/OTel hooks in `fathomdb-engine`/`sdk`/`cli`; `CounterSnapshot` omits `errors_by_code` in Python/TS; no `is_retryable()` classifier; `WriteValidationError` is message-less.
  - **Acceptance:**
    1. **Zero-overhead-when-disabled guardrail:** All stage timing, `tracing` spans, and diagnostic instrumentation must be strictly opt-in (fast atomic/flag or `explain=true` gated, zero hot-path heap allocations or mutex contention when off) and proved via matched before/after latency regression gates (`AC-072`/`AC-076`/SCALE-02).
    2. Populate opt-in stage `timings_ms` and `GraphFrontierStats` in `Explanation`; add opt-in `tracing` spans in `fathomdb-engine`; expose `errors_by_code` in Py/TS; add `Error::is_retryable()` / `category()` across all 3 SDKs; attach structured field/reason details to `WriteValidationError`; expose WAL size & freelist stats API.
    3. Bundle with `QW-01..QW-05` SDK ergonomics (`py.typed`, Python `Engine` context manager, TS `Symbol.asyncDispose`).
  - **Verification:** Probe 8A/8B across Rust, Python, and TypeScript + matched hot-path latency gate showing zero regression with observability off.

- [ ] **PR-15 — In-Place Embedder Model / Dimension Evolution Workflow** `[D2]`
  - **Gap:** Locked to single built-in `bge-small-en-v1.5` (384-d) pre-1.x; `recover --rebuild-vec0` cannot reshape `vec0` dimension or swap embedder identity and returns before async re-embedding finishes.
  - **Acceptance:** Define and implement safe embedder swap / dimension migration workflow (`ADR-0.8.0-embedder-identity-change-workflow.md`) with synchronous `--wait` option on rebuilds and clean cutover without corrupting live reads.
  - **Verification:** End-to-end model/dimension migration test preserving canonical/FTS/graph state.

- [ ] **PR-16 — Query & Filter Completeness** `[D4]`
  - **Gap:** Custom `SearchFilter.attributes` are equality-only and capped at 10 slots; `SearchFilter.status` is a dead empty-string sentinel; non-frozen `search_expand` runs across two snapshots without filter on step 2; active dependency closures disable the entire vector arm; `jsonschema` still links `fancy-regex`.
  - **Acceptance:** Fix or remove dead `SearchFilter.status` sentinel; unify `search_expand` onto single-snapshot filtered execution; add range/`IN` filter support where feasible; eliminate `fancy-regex` backtracking exposure if possible.
  - **Verification:** Filter & snapshot-consistency regression tests.

- [ ] **PR-17 — Production Operations Runbook Suite** `[D9, D6]`
  - **Gap:** `docs/operations/` lacks backup/restore automation, capacity/sizing guide, upgrade/migration runbook, and monitoring/alerting guide (and carries internal `worktree-consolidation.md`).
  - **Acceptance:** Publish production ops runbooks under `docs/operations/` and move repo-internal `worktree-consolidation.md` to `dev/`.
  - **Verification:** `./scripts/agent-lint-docs.sh` and `mkdocs build --strict` pass.

- [ ] **PR-18 — 1.0 API & On-Disk Format Stability Contract** `[D9, D2, HG-10]`
  - **Gap:** Pre-1.0 micro releases break V1 contracts and store formats in place (`ADR-0.8.26`).
  - **Acceptance:** Freeze 1.0 public API & store-format SemVer contract with explicit deprecation window and `N-2` read/migrate support policy.
  - **Verification:** Accepted 1.0 stability ADR + CI backward-compatibility matrix.

---

## Phase 3 (P2) — Tier 4 Differentiators (Mission-Critical / Regulated Standard)

*Goal: Lift all domains `>= 4.0` (**D1/D2/D6/D10 >= 4.5**), composite **>= 4.40**.*

- [ ] **PR-19 — Native Encryption at Rest + Key Rotation (`rekey`)** `[D7, HG-9]`
  - Optional per-page encryption (SQLCipher / SEE / AEAD VFS) covering canonical tables, FTS5, `vec0`, and WAL with zero plaintext temp-file leakage and tested wrong-key refusal + `rekey`.
- [ ] **PR-20 — Engine-Enforced Multi-Tenancy / Namespace Isolation & TTL Retention** `[D7, HG-9]`
  - Enforce tenant/namespace `scope` across every read, hybrid, graph, and MCP path (`MR-014.4`); enforce `operational_collections.retention_json` TTL sweeps and optional canonical TTL.
- [ ] **PR-21 — Logical Changefeed / CDC / Replication & PITR Story** `[D6]`
  - Append-only logical changefeed or WAL-shipping / snapshot-sync protocol compatible with off-host PITR and edge replicas.
- [ ] **PR-22 — Expanded Graph Expressiveness** `[D4]`
  - Multi-page `graph_expand` continuation (`D28-03`), edge-property filtering, configurable depth > 3 (with work-unit budget), shortest-path queries, and graph analytics (e.g., PPR).

---

## Quick-Win Hygiene & DX Checklist (Low Effort, High Immediate Payoff)

Can be tackled opportunistically in any upcoming slice:

- [ ] **QW-01:** Add PEP 561 `src/python/fathomdb/py.typed` marker file and include it in wheel packaging `[D9]`.
- [ ] **QW-02:** Implement `__enter__` / `__exit__` context manager on Python `Engine` (`src/python/fathomdb/engine.py`) `[D9]`.
- [ ] **QW-03:** Implement `[Symbol.asyncDispose]()` on TypeScript `Engine` (`src/ts/src/core.ts`) `[D9]`.
- [ ] **QW-04:** Expose `errors_by_code` in Python & TypeScript `CounterSnapshot` bindings for Rust parity `[D8, D9]`.
- [ ] **QW-05:** Add `Error::is_retryable()` / failure-category helper across Rust SDK, Python, and TypeScript `[D8]`.
- [x] **QW-06:** Stream SHA-256 hashing in `Engine::safe_export` instead of `std::fs::read(out)` (`0.8.34` Slice 40, `cd840f034`) `[D6, D5]`.
- [ ] **QW-07:** Align `open_runtime_connection` `PRAGMA synchronous` explicitly with writer connection (`connection_runtime.rs:204-223`) `[D1]`.
- [x] **QW-08:** Move `docs/operations/worktree-consolidation.md` out of public `docs/operations/` into `dev/tools/` (`0.8.34` Slice 10) `[D9]`.
- [x] **QW-09:** Resolve or classify the 71 unknown legacy `gitleaks` history advisory records (`0.8.31` Slice 10, `3c4b84439` `P7-10`) `[D10]`.

---

## Progress Log

Record checklist completions and re-score milestones here:

| Date | Item(s) Completed | Release / Commit | Verification Evidence |
| :--- | :--- | :--- | :--- |
| 2026-11-28 | Baseline established (`v0.8.30`, Format 37, Score `2.99`, Tier 1) | `0.8.30` / `2d0132a1b` | [runs/2026-11-28-v0.8.30/REPORT.md](runs/2026-11-28-v0.8.30/REPORT.md) (233/233 probe tests passed) |
| 2026-12-02 | Completed `PR-01`..`PR-07`, `HG-3`, `HG-4`, `QW-06`, `QW-08` (Schema 40 standing migration, `logical-export/v2`, `Engine::backup`, `Engine::compact`, resumable/unbounded `data-plane-integrity`, `.lock` hardening, supply-chain CI) | `0.8.34` / Slices 10–60 (`dev/0.8.34`) | Full workspace verification, QEMU/KVM `dm-flakey` mid-migrate cut, and packaged CLI wheel smoke (`dev/plans/0.8.34/slice-50/status.md`) |
