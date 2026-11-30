---
title: Competitive Landscape Review & Production Database Feature Readiness Rubric (2026-11-28)
status: SNAPSHOT
date: 2026-11-28
role: Competitive DB Analyst & Rubric Architect (independent subagent)
---

# Competitive Landscape Review & Production Database Feature Readiness Rubric

**Target Class:** Embedded hybrid retrieval + graph + governed-record database (in-process local store, Rust core, SQLite/FTS5/vector foundation, Python/TypeScript/Rust SDKs, optional MCP server, operator CLI, targeting production applications and AI agents).

**Independence Attestation:** Built solely from 2025–2026 competitive research and database engineering standards; zero inspection of the FathomDB codebase.

---

## PART 1 — COMPETITIVE LANDSCAPE REVIEW (2025–2026)

### 1.1 Competitor Matrix by Category

| System | Category & 2025–2026 Status | Core Architecture & Deployment | Key Production Features Shipped | Primary Production Caveats / Gaps |
| :--- | :--- | :--- | :--- | :--- |
| **LanceDB (OSS)** | Embedded vector & multimodal retrieval (Active, Rust core + Lance v2.2+) | In-process library (Rust/Py/TS) over Lance columnar files on local FS or object storage (S3/GCS); no server required | Copy-on-write ACID versioning & time travel; OCC multi-reader/writer; disk-based/mmap ANN (IVF-PQ/SQ/HNSW); BM25 FTS + RRF hybrid; `optimize()` compaction/pruning/incremental index; Arrow/DuckDB interop | **No native graph engine**; newly appended rows stay **unindexed in FTS** until re-indexed/`wait_for_index()`; version/fragment bloat without periodic `optimize()`; POSIX/NFS multi-writer corruption hazard on shared FS; OSS lacks native at-rest encryption (relies on storage/enterprise KMS). |
| **DuckDB (`vss` + `fts`)** | Embedded analytical SQL + vector/FTS extensions (Mature core, experimental `vss`) | In-process single-writer / multi-reader (same-process threads via MVCC+OCC; multi-process `READ_ONLY` only when no writer holds OS lock) | Battle-tested backward-compatible core storage (since 0.10); WAL ACID; `EXPORT DATABASE`/hot MVCC snapshot; native core at-rest encryption; `fts` BM25 extension | **`vss` HNSW persistence is experimental** (`hnsw_enable_experimental_persistence`), **lacks full WAL crash recovery** (crash risk → corruption/drift), serializes whole graph on checkpoint (no incremental persistence), **bypasses `memory_limit`** (OOM hazard), and extension binary format can drift across versions; hard OS exclusive lock blocks multi-process writers. |
| **Turso / libSQL & `tursodb`** | Embedded SQLite fork (`libSQL`) + Rust SQLite rewrite (`tursodb`) (Very active 2025–2026) | In-process file DB + embedded replicas + Turso Sync (logical CDC `push`/`pull`); `tursodb` adds async I/O (`io_uring`) & MVCC | SQLite dialect & format lineage; **DiskANN** on-disk vector index (scales past RAM); integrated FTS; **native per-page encryption + BYOK/rekey**; **`journal_mode=mvcc`** concurrent writers+readers; embedded edge sync | `tursodb` is a ground-up Rust rewrite (younger crash-hardening history than C SQLite); encryption/MVCC flags still maturing across releases; no native property-graph query engine (relational joins/recursive CTEs only). |
| **Chroma (1.0+)** | Embedded / single-node vector store (Rust core rewrite shipped in 1.0) | `PersistentClient` in-process (Py/JS) or client-server; hybrid storage: **SQLite metadata + binary HNSW segments** | 4x faster Rust core; simple CRUD + `$where` metadata filtering; easy local dev ergonomics | **Dual-store split-brain risk** between SQLite and HNSW disk segments on crash/compaction; **`sync_threshold` durability trap** (low-volume writes below threshold can be silently lost on clean restart); RAM-bound HNSW (OOM on large collections or unsanitized HNSW params); ~10 concurrent op throttle locally; no hot consistent backup (copying files mid-write corrupts state). |
| **Qdrant (Local vs Server)** | Vector DB with embedded local mode (Mature server; limited local mode) | Python/Rust `QdrantClient(path=...)` in-process vs distributed Rust server (gRPC/HTTP, Raft) | Rich payload filtering, dense+sparse+hybrid search, quantization, HNSW, snapshots (server) | **Local mode is explicitly non-concurrent across processes** (exclusive file lock → crash/corruption); lacks server resource governance/strict-mode quotas → easy OOM; no snapshots/replication/cluster parity in local mode; no graph traversal. |
| **SQLite + `sqlite-vec` / FTS5** | Embedded relational + vector/FTS extension | In-process single-file SQLite + C virtual table (`vec0`) + FTS5 | Gold-standard SQLite ACID, WAL, `VACUUM INTO`, `integrity_check`, single-file portability; SIMD brute-force KNN + binary quantization + `vec0` partition keys/metadata columns | **Brute-force O(N) scan ceiling** (degrades past ~100K–1M vectors depending on dim/quantization; ANN/DiskANN still evolving); trailing SQL `WHERE` filters after `LIMIT k` cause **post-filter recall collapse** if not structured via partition keys; FTS5 external-content tables require careful trigger/tx hygiene to avoid drift; no native graph or built-in encryption (needs SQLCipher/SEE). |
| **Kùzu → LadybugDB** | Embedded columnar property-graph DB (Upstream `kuzudb/kuzu` **archived Oct 2025** post-Apple acquisition; **LadybugDB** community fork continues) | In-process C++ embedded graph engine (Cypher), "DuckDB for graphs" | ACID transactions; columnar/factorized multi-hop graph execution; native FTS + HNSW vector index (*NaviX*) | **Ecosystem/supply-chain shock** from upstream archival (Graphiti deprecated Kùzu backend); single-writer embedded locking; younger operational tooling (backup/online migration/encryption) than SQLite. |
| **SurrealDB (Embedded / 4.0)** | Embedded & server multi-model (Document + Graph + Vector + FTS; **SurrealKV 1.0** Rust LSM shipped Oct 2026) | Embedded (Rust/Node/Wasm via SurrealKV/RocksDB/OPFS) or client-server | Native `RELATE` graph edges, HNSW + DiskANN vectors (strictly rejects unindexed ANN queries in 4.0+), BM25 FTS + `search::rrf()`; SurrealKV adds snapshot isolation, **versioned key history**, transparent encryption | High internal multi-model complexity; index rebuilds (dimension/analyzer changes) are expensive/blocking; embedded HNSW heap spikes inside host process; security surface area (e.g., embedded JS scripting CVE-2026-134292) requires strict sandboxing/patching; format & major-version migrations across 2.x→3.x→4.x have historically been heavy. |
| **CozoDB** | Embedded Datalog + Graph + HNSW (Largely **unmaintained since late 2024**) | Rust embedded engine over RocksDB/SQLite/Sled | Expressive Datalog recursive graph queries, HNSW, time-travel validity | Stalled upstream maintenance; RocksDB operational/build weight; limited SDK/tooling maturity; unsuitable for new long-lived production bets without forking. |
| **SQLite (Gold Standard)** | Embedded relational storage reference | Single-file in-process C library; WAL multi-reader / single-writer | 100% branch-coverage **TH3** fault-injection suite; rock-solid file format stability (decades); `VACUUM INTO` hot consistent backup; `PRAGMA integrity_check`/`quick_check`; deterministic crash recovery | Single writer; **WAL checkpoint starvation** under long-lived readers (unbounded `-wal` growth + read degradation); `sqlite3_backup` API can starve under sustained write pressure (`VACUUM INTO` preferred); no built-in encryption in public-domain build (SQLCipher/SEE required). |
| **RocksDB / LMDB / redb** | Embedded KV storage engine references | In-process KV engines: LSM-tree (RocksDB), mmap CoW B-tree (LMDB), pure-Rust CoW B-tree (redb) | **RocksDB:** high concurrent write throughput, checkpoints, column families. **LMDB/redb:** MVCC zero-copy CoW crash safety, ACID, no WAL replay | **RocksDB:** write stalls, compaction tuning, high amplification. **LMDB:** `mmap` map-size exhaustion + long-reader page-reclaim stalls + unsafe FFI pointer hazards. **redb:** single-writer, no query/index layer. |
| **Graphiti (Zep) & Mem0** | App-layer AI agent memory frameworks (**not** embedded databases) | **Graphiti:** orchestration over Neo4j/FalkorDB/Neptune + LLM extraction. **Mem0:** LLM fact-extraction layer over external vector/KV/graph stores | **Graphiti:** bi-temporal validity windows (`valid_from`/`valid_until`), episode provenance, append-only fact invalidation, sub-200ms hybrid read. **Mem0:** low-token current-state CRUD + broad framework/MCP integrations | **Operational & latency tax:** LLM-in-the-write-path causes multi-second write latency, non-determinism, rate-limit (429) failures, and entity-resolution node bloat; requires operating **two** external tiers (LLM gateway + Neo4j/FalkorDB/Qdrant) rather than a single ACID embedded file. |

### 1.2 Table-Stakes Production Features vs. Common Embedded Hybrid/Graph Failure Modes

**Industry Table-Stakes (What Production Teams Expect in 2025–2026):**

1. **Atomic crash-safe durability** across *all* subsystems (relational records + graph edges + FTS + vector index) — not just the metadata table.
2. **Deterministic, safe schema & store-format upgrades** (explicit version headers, forward/backward detection, automatic or transactional migrations, fail-closed on unknown newer format).
3. **Explicit, documented concurrency contract** (graceful lock/busy handling, snapshot isolation, WAL checkpoint boundedness, clear single-process vs multi-process guarantees).
4. **Correct hybrid retrieval under filters** (pre-filter or partition-aware vector search without silent top-K recall collapse; synchronized FTS + vector + graph traversal).
5. **Predictable scaling & resource ceilings** (bounded memory/RAM, graceful transition or documented ceiling between exact SIMD scan and ANN/DiskANN, compaction/vacuum).
6. **Hot, verified backup & restore + integrity checks** (single-command consistent snapshot without stopping readers; structural + cross-index consistency verification).
7. **Governance primitives for regulated & agent workloads** (optional at-rest encryption, tenant/namespace isolation, provenance/audit lineage, temporal validity, verifiable physical erasure for GDPR/RTBF).
8. **Actionable diagnostics & stable contracts** (query explain/plan/timings, typed error hierarchy, SemVer/1.0 stability, cross-language SDK parity).

**Top 10 Real-World Failure Modes in Embedded Hybrid & Graph Databases:**

1. **Dual-Store Split-Brain / Index Drift:** SQLite commits a row, but sidecar HNSW/FTS state lags, crashes mid-flush, or isn't WAL-protected (seen in Chroma & DuckDB `vss`), causing ghost hits, missing results, or unrecoverable corruption.
2. **Silent Durability Gaps:** Buffered write queues or deferred sync thresholds (e.g., Chroma `sync_threshold`) dropping committed writes on clean exit or crash.
3. **No Safe Format/Schema Migration Path:** Pre-1.0 format churn forcing full export/rebuild or silently corrupting stores opened by mismatched library versions.
4. **Multi-Process Lock Contention & Corruption:** Second process (CLI, MCP server, worker) opening the same file concurrently → immediate crash (DuckDB/Qdrant local), `SQLITE_BUSY` storms, or POSIX/NFS manifest corruption (LanceDB).
5. **WAL Checkpoint Starvation & Disk Exhaustion:** Long-lived read cursors/iterators pinning WAL snapshots, causing unbounded `-wal` growth, OOM, or severe read degradation (SQLite/LMDB).
6. **Brute-Force Vector Scan Ceilings & Post-Filter Recall Collapse:** Linear O(N) scans saturating CPU past ~100K–500K vectors, or applying metadata/temporal/ACL filters *after* vector top-K (returning 0–2 hits when 100 matching rows exist).
7. **Unbounded Memory & Embedded ML Model OOMs:** In-RAM HNSW graphs (DuckDB `vss`/Chroma/SurrealDB) or in-process local embedding/reranker models (ONNX/Candle/PyTorch/CUDA) exhausting host RSS/VRAM without eviction, batching limits, or clean unloading.
8. **FTS / Vector Index Staleness:** Newly written records invisible to hybrid search until manual compaction/optimize (LanceDB FTS) without surfacing staleness to callers.
9. **Broken Hot Backups & Unreclaimed Space:** Users running `cp db.sqlite` while WAL/sidecars are live (corrupt backup), or CoW/tombstone deletes never physically reclaiming space or purging deleted payloads (GDPR violation).
10. **Upstream / Format / Supply-Chain Fragility:** Unmaintained dependencies (CozoDB), archived cores (Kùzu), non-deterministic wheel/native builds across Linux/macOS/ARM64/x86_64, or SDK behavioral drift across Rust/Python/TS.

---

## PART 2 — PRODUCTION DATABASE FEATURE READINESS RUBRIC

### 2.1 Scoring Scale (0 to 5)

| Score | Label | Observable Anchor Criteria |
| :---: | :--- | :--- |
| **0** | **Absent** | Capability does not exist; no code, contract, or workaround. |
| **1** | **Prototype / Experimental** | Exists only as a demo, opt-in experimental flag, or partial stub; known data-loss/corruption/crash risks; no automated tests or documented contract. |
| **2** | **Early Beta / Major Gaps** | Works on happy paths, but missing critical production safeguards (e.g., no crash recovery, no migration path, silent failure modes, severe scale/concurrency cliffs, or major SDK/CLI gaps). |
| **3** | **Conditional / Narrow Production** | Solid within an explicitly bounded envelope (e.g., single-process, <100K vectors, trusted local host, manual maintenance); invariants tested and caveats honestly documented; safe fail-closed behavior outside envelope. |
| **4** | **Production Ready** | Complete, battle-tested, and safe for general production applications; automated failure/crash/regression tests pass; predictable performance & operational tooling; clear SemVer/migration guarantees; no unmitigated corruption traps. |
| **5** | **Best-in-Class Standard** | Matches or exceeds category gold standards (SQLite-grade durability/testing, DiskANN/filtered hybrid at scale, verified hot backup + PITR/sync, native encryption + GDPR physical erasure, full observability & multi-SDK parity). |

**Evidence Rule:** Self-reported docs or design notes without verifiable code + automated tests cap any sub-criterion at **1**. Undocumented production caveats or silent failure modes incur a **-1** penalty on the affected domain (minimum 0).

### 2.2 Weighted Domains & Sub-Criteria (Total = 100%)

#### Domain 1: Core Storage, ACID Transactions & Crash Safety — **15%**

*Why highest weight:* For an embedded database, data loss or silent corruption invalidates every other feature.

- **1.1 Atomicity & Cross-Subsystem Consistency (40% of D1):** Single transactional commit boundary spans primary records, graph edges, FTS5/lexical indexes, and vector representations (no dual-store split-brain or orphaned index entries on crash/rollback).
- **1.2 Durability & Fsync Guarantees (30% of D1):** Proper WAL / `fsync` / directory-sync discipline; explicit durability modes (e.g., `NORMAL` vs `FULL`); zero silent write loss on clean close, `SIGKILL`, or power cut; no un-flushed memory queues lost on exit.
- **1.3 Crash Recovery & Corruption Resistance (30% of D1):** Automatic, deterministic recovery on reopen after abrupt kill or `ENOSPC`; fail-closed on truncated/corrupt headers or checksum mismatches; no silent fallback to empty/ephemeral store.
  - *Score 3 anchor:* Atomic SQLite WAL commits across core + FTS + vectors; deterministic `SIGKILL` recovery tested; documented durability defaults.
  - *Score 4 anchor:* Full cross-index crash recovery + `ENOSPC`/partial-write tests + zero orphaned index drift verified by automated consistency checker.
  - *Score 5 anchor:* Fault-injection / power-loss simulation (TH3-style) + checksummed pages/frames + deterministic simulation testing.

#### Domain 2: Schema & Store-Format Evolution — **11%**

*Why critical:* Pre-1.0 embedded stores routinely strand production users during upgrades.

- **2.1 Format Versioning & Compatibility Guardrails (35% of D2):** Explicit store-format version and schema version metadata; opening a store from a newer incompatible version fails closed with an actionable error; opening older supported versions detects exact version.
- **2.2 Safe Automated / Transactional Migrations (40% of D2):** Forward upgrade path is atomic (rollback on failure, or automatic pre-migration backup); supports additive schema changes without full data rewrite; deterministic, idempotent migration ledger.
- **2.3 Embedder / Vector & Index Evolution (25% of D2):** Safe handling of embedding model/dimension changes, tokenizer/analyzer upgrades, and index format changes (explicit provenance binding vector space to embedder identity; clean re-index workflow without corrupting live queries).
  - *Score 3 anchor:* Version header + fail-closed mismatch detection + tested upgrade path across at least N-1 → N (even if offline CLI migrate).
  - *Score 4 anchor:* Transactional in-place migrations across multi-release history with automated downgrade-safety check and embedder/re-index lifecycle.
  - *Score 5 anchor:* Zero-downtime / online additive evolution with N-2+ compatibility matrix tested in CI on real historical fixture DBs.

#### Domain 3: Concurrency, Isolation & Multi-Process / Multi-Thread Behavior — **11%**

*Why critical:* Agentic apps routinely combine an app process, background indexer, MCP server, and operator CLI against one local store.

- **3.1 Thread-Safety & Connection/Pool Semantics (30% of D3):** Safe concurrent multi-thread reads and serialized/MVCC writes within a process; clear `Send`/`Sync` (Rust), GIL release (Python), and async/worker-thread (TS) safety; no deadlocks or UAF across FFI.
- **3.2 Multi-Process Access & Lock Contention Control (40% of D3):** Explicit multi-process contract (WAL multi-reader + coordinated single-writer with configurable `busy_timeout`/backoff, or clean process-level write lock with clear error); CLI/MCP/app coexistence without corruption; network-FS (NFS/SMB) hazard detection or warning.
- **3.3 Isolation, Snapshot Consistency & WAL Hygiene (30% of D3):** Point-in-time snapshot isolation for multi-step reads/hybrid pipelines; protection against WAL checkpoint starvation (bounded reader lifetimes, automatic/configurable checkpointing, WAL size guardrails).
  - *Score 3 anchor:* Thread-safe single-process + safe multi-process read/write via SQLite WAL with configurable busy timeout, bounded WAL checkpoints, and tested contention behavior.
  - *Score 4 anchor:* Tested multi-process stress suite (concurrent writers + readers + CLI inspection) with zero `SQLITE_CORRUPT`/deadlocks, snapshot-consistent hybrid reads, and automated WAL growth protection.
  - *Score 5 anchor:* True MVCC concurrent writes or seamless embedded-to-daemon/replica escalation with strict serializability/snapshot proofs.

#### Domain 4: Query, Hybrid Retrieval & Graph Capabilities — **12%**

*Why critical:* Core functional value proposition of this database class.

- **4.1 Hybrid Search Correctness & Fusion (30% of D4):** Native lexical (BM25/FTS5) + dense/sparse vector similarity + deterministic score fusion (RRF, weighted, or learned reranking) over a single consistent snapshot; no silent stale-index omissions without caller visibility.
- **4.2 Filtered Retrieval & Recall Integrity (25% of D4):** Rich metadata, temporal, namespace, and structural predicates evaluated cleanly *with* vector/FTS search (pre-filtering / over-fetch-with-budget / partition keys) preventing post-filter recall collapse.
- **4.3 Graph Data Model & Traversal Expressiveness (25% of D4):** First-class typed nodes/edges (or relations), multi-hop traversal with cycle detection and hop/fanout bounds, graph-guided retrieval (combining neighborhood expansion with hybrid scoring).
- **4.4 Pagination, Determinism & Result Contracts (20% of D4):** Stable cursor/keyset pagination (no duplicate/skipped rows under concurrent writes), deterministic tie-breaking, clear scoring/ranking semantics.
  - *Score 3 anchor:* Working FTS + vector + RRF hybrid, basic pre-filtered queries, bounded multi-hop graph traversal, deterministic tie-breaking.
  - *Score 4 anchor:* Filter-resilient hybrid search (verified recall under 1% selectivity), cycle-safe bounded graph+vector fusion, cursor-stable pagination under concurrent mutation.
  - *Score 5 anchor:* Cost-based hybrid planner, sparse+dense+lexical+graph unified execution, formal recall/latency benchmarks across selectivities.

#### Domain 5: Scalability, Indexing & Resource Management — **11%**

*Why critical:* Embedded databases share RAM, CPU, GPU, and disk with the host application.

- **5.1 Vector & Lexical Indexing Architecture (35% of D5):** Clear scaling strategy beyond small datasets (SIMD exact scan + quantization and/or ANN such as HNSW/IVF/DiskANN); documented empirical latency/recall curves at 10K, 100K, 1M+ records.
- **5.2 Memory, Compute & Embedded Model Lifecycle (35% of D5):** Bounded RAM/cache budgets; if local embedding/reranker models are supported, explicit batching, memory caps, lazy load/unload, CPU/GPU fallback, and deterministic model-artifact pinning (zero unexpected network downloads in prod).
- **5.3 Compaction, Vacuum & Disk Space Reclamation (30% of D5):** Automated or operator-invocable compaction/vacuum/incremental-vacuum; bounded write/space amplification under sustained churn (updates/deletes); graceful behavior on `ENOSPC`.
  - *Score 3 anchor:* Documented scale envelope (e.g., <100K–250K records via exact SIMD or bounded ANN), explicit cache/model memory controls, manual vacuum/compaction CLI/API.
  - *Score 4 anchor:* Sub-100ms P99 hybrid queries at >=500K–1M records via ANN/quantization/DiskANN; strict memory caps (no OOM under heavy ingest/query); online/incremental space reclamation tested under churn.
  - *Score 5 anchor:* Disk-backed ANN (DiskANN/mmap IVF-PQ) scaling past RAM with tunable recall/latency SLAs and automatic background maintenance without P99 tail spikes.

#### Domain 6: Day-2 Operations: Backup, Restore, Integrity Inspection, Recovery & Sync — **10%**

*Why critical:* What separates a library from an operable production database.

- **6.1 Online Hot Backup & Verified Restore (35% of D6):** Single-command API/CLI to produce a transactionally consistent snapshot while live reads/writes occur (e.g., `VACUUM INTO` or consistent snapshot bundling all required files); tested restore procedure + post-backup integrity verification.
- **6.2 Integrity Verification & Repair Tooling (30% of D6):** Operator CLI + API to run structural integrity checks (`PRAGMA quick_check`/`integrity_check`) AND logical cross-index audits (orphan vectors, FTS row-count/content drift, dangling graph edges), plus safe index rebuild/repair commands.
- **6.3 Export/Import, Portability & Sync/Replication (35% of D6):** Lossless logical export/import (e.g., JSONL/Parquet/SQL dump) for disaster recovery and migration; optional replication/sync/CDC hooks (e.g., Litestream-compatible WAL shipping, changefeed/event log, or snapshot sync).
  - *Score 3 anchor:* Consistent hot backup + verified restore CLI/API; structural + logical integrity check; lossless logical export/import.
  - *Score 4 anchor:* Automated backup-verify-restore tested under concurrent load; cross-subsystem repair/rebuild tooling; documented WAL-shipping / CDC / incremental sync path.
  - *Score 5 anchor:* Built-in PITR / continuous replication / encrypted snapshot sync with deterministic conflict semantics and zero-RPO recovery drills.

#### Domain 7: Governance, Security, Isolation & Compliance — **9%**

*Why critical:* Governed-record and AI-agent databases store sensitive user/enterprise context subject to compliance and prompt-injection/exfiltration threats.

- **7.1 Encryption at Rest & Key Management (30% of D7):** Native page/file encryption (e.g., SQLCipher/SEE/AEAD per-page) covering records, FTS, and vector payloads, with key rotation/rekeying and zero plaintext temp-file/WAL leakage (or explicitly scoped OS-layer contract for Tier 2).
- **7.2 Multi-Tenancy, Access Scoping & Injection Defense (25% of D7):** Hard tenant/namespace/partition isolation enforced in the query engine (not ad-hoc caller filtering); parameterized queries/strict filter grammar preventing SQL/FTS/graph injection; safe MCP tool authorization/read-only modes.
- **7.3 Provenance, Temporal Validity & Auditability (25% of D7):** First-class source provenance/lineage, immutable or append-only audit trails, bi-temporal or valid-time semantics (supersede/invalidate vs overwrite) for governed records.
- **7.4 Physical Erasure & Retention (GDPR / RTBF) (20% of D7):** Hard delete / cryptographic or physical purge that removes sensitive payloads from primary tables, FTS inverted indexes, vector stores, WAL/freelist (`secure_delete` / vacuum), and caches — verifiable via raw-byte scan.
  - *Score 3 anchor:* Parameterized injection-safe queries; namespace scoping; provenance/temporal metadata; hard delete purging active tables+indexes (with documented OS-encryption requirement).
  - *Score 4 anchor:* Native at-rest encryption + rekey; enforced tenant isolation across hybrid/graph/MCP; verified physical erasure (raw-file byte check confirms deleted PII absent after purge/vacuum); audit/provenance lineage.
  - *Score 5 anchor:* KMS/BYOK envelope encryption, row/tenant capability policies, cryptographic audit log, and automated retention/TTL + verified zero-residue erasure.

#### Domain 8: Observability, Diagnostics & Error Semantics — **6%**

*Why critical:* Production incidents in embedded DBs are invisible without host-integrable telemetry.

- **8.1 Query Explain & Performance Profiling (35% of D8):** `EXPLAIN` / query-plan & stage timing breakdown (lexical time, vector time, graph traversal hops, filter selectivity, rerank time, index vs brute-force scan indicator).
- **8.2 Structured Errors & Failure Semantics (35% of D8):** Typed, machine-readable error taxonomy distinguishing transient/retryable (`Busy`, `Timeout`), caller/schema errors (`InvalidQuery`, `DimensionMismatch`), capacity (`DiskFull`, `LimitExceeded`), and fatal corruption (`CorruptStore`) across Rust/Py/TS/CLI/MCP.
- **8.3 Metrics, Tracing & Health Checks (30% of D8):** Embeddable structured logging (`tracing`/OTel hooks), store stats (row/edge/vector counts, WAL size, page/freelist fragmentation, index health, cache hit rate), and fast liveness/readiness probes.
  - *Score 3 anchor:* Structured error codes across SDKs; basic store stats & CLI inspection; opt-in logging/timing info.
  - *Score 4 anchor:* Full hybrid query explain/timing breakdown; OTel/tracing hooks; WAL/index-health/fragmentation telemetry; consistent error taxonomy across every binding + MCP.
  - *Score 5 anchor:* Per-query execution trace spans, slow-query hooks, Prometheus/OTel metrics exporters, and automated anomaly warnings (e.g., WAL bloat, brute-force fallback).

#### Domain 9: Developer Experience, SDK Parity, API Stability & Ecosystem — **7%**

*Why critical:* Multi-language embedded DBs fail in production when Python/TS bindings lag Rust or break callers silently.

- **9.1 API Stability & SemVer Discipline (35% of D9):** Explicit public contract, deprecation policy, clean boundary between stable and experimental APIs, zero unannounced breaking changes in minor/patch releases.
- **9.2 Multi-Language SDK Parity & Idiomatic Ergonomics (35% of D9):** Feature, error, and behavioral parity across Rust, Python, and TypeScript (sync/async ergonomics, typing stubs `.pyi`/`.d.ts`, resource lifecycle / context managers / deterministic `close()`).
- **9.3 Operator CLI, MCP Server & Production Docs (30% of D9):** Standalone operator CLI (inspect, migrate, backup, restore, check, vacuum) that doesn't require writing app code; safe, well-scoped MCP server (if shipped); production operations runbook documenting limits, failure modes, and sizing.
  - *Score 3 anchor:* Clean core SDKs + CLI with documented experimental boundaries; core CRUD/hybrid parity across primary languages; accurate quickstart & sizing docs.
  - *Score 4 anchor:* Full behavioral parity across Rust/Py/TS tested by shared conformance suite; deterministic close/resource cleanup; complete operator CLI + production ops guide + hardened MCP server.
  - *Score 5 anchor:* 1.0+ SemVer contract, zero-friction prebuilt wheels/N-API binaries across all major OS/arch targets, interactive migration/diagnostic CLI, and reference production architectures.

#### Domain 10: Verification, Reliability Engineering & Release Supply Chain — **8%**

*Why critical:* Embedded databases run inside user processes across heterogeneous hardware; bugs cannot be hot-patched server-side.

- **10.1 Crash, Fault-Injection & Concurrency Testing (35% of D10):** Automated tests covering abrupt process kill (`SIGKILL`), corrupted/truncated files, disk-full (`ENOSPC`), multi-process contention, and WAL checkpoint races.
- **10.2 Property-Based, Fuzz & Golden/Upgrade Testing (30% of D10):** Property tests (`proptest`/`hypothesis`) for codecs, query/filter equivalence (e.g., indexed vs brute-force recall/filter parity), graph invariants, and CI tests opening real historical store fixtures from prior versions.
- **10.3 Cross-Platform CI, Packaging & Post-Publish Verification (35% of D10):** Deterministic cross-platform builds (Linux x86_64/aarch64, macOS arm64, Windows if supported); clean native packaging (manylinux/musllinux wheels, N-API prebuilds); post-publish smoke tests installing published artifacts from registries; security/dependency auditing.
  - *Score 3 anchor:* Strong unit + integration suite (real DB, no mocks), property tests on core codecs, cross-platform CI builds, basic crash/recovery tests.
  - *Score 4 anchor:* Automated `SIGKILL`/corruption/concurrency tests + historical upgrade fixture tests + property/fuzz testing + verified registry post-publish smoke tests across target OS/architectures.
  - *Score 5 anchor:* Deterministic simulation testing (DST), continuous fuzzing (OSS-Fuzz/cargo-fuzz), soak/chaos suites, reproducible signed releases with SBOMs.

### 2.3 Production Readiness Tiers & Hard-Gate Blockers

**Weighted Composite Score Formula:**

`Score = sum(w_i * s_i for i in 1..10)` in `[0.00, 5.00]`, where `w_i` are the domain weights summing to `1.00`, and `s_i` is the weighted average of domain `i`'s sub-criteria, rounded to 1 decimal place.

#### Readiness Tiers

| Tier | Verdict | Composite Score | Minimum Domain Floors | Allowed Production Scope |
| :---: | :--- | :---: | :--- | :--- |
| **Tier 0** | **Prototype / Not Ready** | `< 2.0` | Any Hard Gate `HG-1..HG-4` failed | Local demos/experiments only. Do not store irreplaceable data. |
| **Tier 1** | **Pre-Production Beta** | `2.0 – 2.9` | D1 >= 2.0; no `HG-1..HG-3` failure | Internal dev, ephemeral caches, or rebuildable derived indexes only. |
| **Tier 2** | **Narrow Single-Process Embedded Production** | `3.0 – 3.6` | All domains >= 2.5; **D1 >= 3.5**; **D2, D3, D6 >= 3.0**; passes `HG-1..HG-6` | Production within an explicitly bounded envelope (e.g., single-host/single-writer app, documented scale ceiling, OS-level disk encryption, scheduled ops). |
| **Tier 3** | **General Embedded Production** | `3.7 – 4.3` | All domains >= 3.5; **D1 >= 4.0**; **D2, D3, D4, D6, D10 >= 3.8**; passes `HG-1..HG-9` | Broad production deployment for business-critical apps, multi-process local services (app+CLI+MCP), and persistent AI agent stores. |
| **Tier 4** | **Mission-Critical / Best-in-Class** | `>= 4.4` | All domains >= 4.0; **D1, D2, D6, D10 >= 4.5**; passes `HG-1..HG-10` | Regulated, high-availability, multi-tenant, or zero-data-loss production systems comparable to SQLite/Turso/SurrealDB gold standards. |

#### Explicit Hard Gates (Must-Have Blockers)

*Failing any Hard Gate caps the overall tier regardless of total weighted score:*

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

### 2.4 Objective Measurement & Audit Protocol

| Domain | Artifacts & Code Paths to Inspect | Concrete Tests, Benchmarks & Behavioral Probes to Run |
| :--- | :--- | :--- |
| **D1. Storage & ACID** | Storage engine init, SQLite PRAGMAs (`journal_mode`, `synchronous`, `foreign_keys`), tx boundaries across record+graph+FTS+vec writes, `close()`/drop paths. | **Probe 1A:** Spawn writer subprocess, send `SIGKILL` mid-batch across 50 iterations; reopen and assert zero corruption, zero partial commits, zero index-vs-record count mismatch. **Probe 1B:** Simulate `ENOSPC` (small tmpfs/loopback) during write + checkpoint; verify clean error & intact prior state. |
| **D2. Migrations & Format** | Format header/`user_version`/meta table, migration runner, schema DDL history, embedder identity metadata & re-index code. | **Probe 2A:** Open fixture DBs from N-1/N-2 versions; verify automatic or CLI upgrade succeeds and preserves all records/edges/vectors/FTS. **Probe 2B:** Bump version header to `current + 99`; verify fail-closed error without mutating file bytes. **Probe 2C:** Interrupt a migration mid-flight; verify atomic rollback or untouched backup. |
| **D3. Concurrency & Isolation** | Connection pooling, mutex/RwLock usage, `busy_timeout`, WAL checkpoint triggers, FFI GIL/async bridges, file-lock strategy. | **Probe 3A:** 16 reader threads + 4 writer threads for 60s under mixed CRUD + hybrid queries; assert zero panics/deadlocks/lost updates. **Probe 3B:** Two OS processes (writer + CLI/reader or two writers) simultaneously hammering one file; verify zero corruption and clean retry/error behavior. **Probe 3C:** Hold a read cursor open while writing 10K rows; measure `-wal` growth and verify checkpoint recovery once released. |
| **D4. Query, Hybrid & Graph** | Query parser/AST, FTS5/BM25 query builder, vector search + filter pushdown, fusion/rerank logic, graph traversal engine, pagination cursors. | **Probe 4A (Filter Recall):** Populate 50K rows where only 1% match a metadata/temporal filter; compare filtered hybrid search recall against exact ground truth (detects post-filter collapse). **Probe 4B (Graph):** Create cyclic graph (A→B→C→A) and dense hub; verify multi-hop query terminates within hop/fanout bounds. **Probe 4C (Pagination):** Paginate while inserting/deleting rows; check for duplicates/skips and deterministic tie-breaking. |
| **D5. Scale & Resources** | Vector index implementation (exact SIMD vs ANN/HNSW/DiskANN), quantization, cache sizing, ML embedder lifecycle, vacuum/compaction code. | **Probe 5A (Scale Curve):** Measure P50/P95/P99 latency, recall@10, RSS RAM, and disk size at 10K, 100K, 500K, and 1M records (768d/1536d). **Probe 5B (Churn):** Run 50% update + 50% delete churn over 100K rows; measure disk bloat before & after compaction/vacuum. **Probe 5C (Model Lifecycle):** Load/unload embedded ML model (if present), verify memory cap and offline/pinned artifact behavior. |
| **D6. Day-2 Ops** | Backup/restore API & CLI, integrity-check & repair commands, export/import serializers, CDC/WAL-shipping hooks. | **Probe 6A (Hot Backup):** Run backup continuously while writer commits 100 tx/sec; restore backup to fresh dir, run `integrity_check` + logical invariant check + hybrid query. **Probe 6B (Corruption/Drift):** Deliberately delete/corrupt one FTS or vector row (or flip bytes); verify integrity CLI detects it and repair/rebuild restores consistency. **Probe 6C (Round-Trip):** Export → import into empty DB; verify lossless equality. |
| **D7. Governance & Security** | Encryption layer/PRAGMAs, temp-file handling, tenant/namespace filter enforcement, MCP tool permissions, provenance/temporal schema, delete/purge paths. | **Probe 7A (GDPR Byte Scan):** Insert unique canary string (`CANARY_PII_9981`), index in FTS+vector+graph, hard-delete/purge + vacuum; `grep -a` raw DB/WAL/sidecar bytes for canary (must return 0 hits). **Probe 7B (Injection & Tenancy):** Fuzz filter/FTS/graph inputs with SQL/FTS5 injection payloads and cross-tenant IDs; verify zero leakage or syntax escape. **Probe 7C (Encryption):** If claimed, inspect raw file header/strings for plaintext leakage and test wrong-key fail-closed + rekey. |
| **D8. Observability & Errors** | `EXPLAIN`/query-plan output, error enums across Rust/Py/TS/MCP, `tracing`/logging spans, metrics/stats APIs. | **Probe 8A:** Run `EXPLAIN` on hybrid+graph query; verify output exposes index vs scan mode, candidate counts, and stage timings. **Probe 8B:** Trigger 6 distinct error classes (locked, corrupt, bad query, dim mismatch, missing record, disk full) across Rust/Py/TS/CLI; verify typed, non-panicking, actionable errors. |
| **D9. DX, SDKs & Stability** | Public Rust/Py/TS API surfaces, `.pyi`/`.d.ts` types, CHANGELOG/SemVer policy, CLI subcommands, MCP tool schemas, ops docs. | **Probe 9A (Parity Matrix):** Compare CRUD, tx, hybrid, graph, backup, errors, and `close()` semantics across Rust, Python, and TS. **Probe 9B (Ops Completeness):** Verify an operator can inspect, migrate, check, vacuum, and backup a DB using only the CLI (zero app code). |
| **D10. Verification & Supply Chain** | CI workflows, test suites (unit/integration/property/fuzz/crash), fixture DBs, wheel/N-API build & publish scripts, dependency audit configs. | **Probe 10A:** Audit test suite for real-DB vs mocked tests, property tests, crash/fault tests, and historical upgrade fixtures. **Probe 10B:** Verify cross-platform CI coverage (x86_64 + aarch64), artifact packaging integrity, and post-publish registry smoke gates. |
