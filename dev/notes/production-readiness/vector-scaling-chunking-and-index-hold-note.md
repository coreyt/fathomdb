---
title: Vector Scaling, Chunked Embedding, and Vector Index — Session Hold Note
status: ACTIVE
date: 2026-11-29
scope: Items 5, 6, and 7 from 2026-11-29 owner review (queued to revisit in-session)
---

# Vector Scaling, Chunked Embedding, and Vector Index — Hold Note

**Purpose:** Durable record of three vector-subsystem workstreams explicitly placed on hold during the 2026-11-29 architecture pass so they are not lost and can be revisited next in this session.

---

## 1. Vector Scale Testing & `< 100 ms` Crossover Forecast (Item 5)

- **Owner Direction:** Test vector index performance at **10k, 100k, 250k, and 500k** records (sizing the fixture cleanly so we do not exhaust local disk as happened on earlier 1M attempts), and use those four measured points to fit the empirical latency curve and forecast the exact record count `N` where FathomDB loses `< 100 ms` p50/p99 retrieval latency.
- **Measurement Plan When Resumed:**
  - Verify available disk on `/mnt/data` / scratch path before generating fixtures; checkpoint WAL between ingest batches so peak disk stays bounded (~1.5–3.5 GB at 500k for 384-d `f32` + `bit[384]` + compact canonical body).
  - Measure warm and cold **vector-only** and **hybrid** p50/p95/p99 latency, RSS, and DB byte size at `N in {10_000, 100_000, 250_000, 500_000}` (reusing/extending existing `slice60_vec0_scale` / benchmark harness).
  - Fit `latency(N) = a + b * N` and report the exact `< 100 ms` crossover for both p50 and p99, paired with **Experiment E1** overhead attribution (archived at `2b750478b^:dev/design/1-2M-chunk-scaling-DECISION-BRIEF.md`) to separate `sqlite-vec` per-row virtual-table overhead from raw Hamming popcount cost.

---

## 2. Chunked Embedding — Evidence-Gated Re-Evaluation (Item 6)

- **Owner Direction:** Do **not** implement chunked embedding until we empirically prove *where* retrieval/answer performance improves enough to pay for the latency and storage overhead. Prior experiments (archived at `2b750478b^:dev/design/long-record-embedding.md` and `2b750478b^:dev/design/overflow-chunking-reevaluation.md`) found flat pooled hybrid recall (`0.000`) while multiplying O(N) vector rows by 3–5×.
- **Hypothesis to Investigate When Resumed (Was the Test Set Misaligned?):**
  - Prior corpora had two masking effects:
    1. Turn-level datasets (`LoCoMo` turns, `Memex` extraction gold) had ~0% of gold past the 512-token cut.
    2. On session/article datasets where 19–37% of gold *was* past 512 tokens, the **vector arm alone gained +0.086 R@10**, but FathomDB's **3:1 text-dominant RRF (`RRF_WEIGHT_TEXT = 3.0`, `RRF_WEIGHT_VECTOR = 1.0`)** let FTS5 (which indexes the full record with no 512-token cut) rescue lexical-overlap queries, flattening pooled hybrid gain.
  - Answer-level evaluation (`Tripwire T1`) has never been run.
- **Discriminating Test Set Needed Before Any Chunking Commit:**
  - Long records (`1,000–8,000+` tokens) with gold evidence strictly past token 512 **AND** low-lexical-overlap / paraphrased / conceptual queries where FTS5 cannot rescue retrieval, evaluated on both retrieval recall and end-to-end answer quality + EP-17 match-centered snippet accuracy, weighed against CS64/vector-scan latency cost (`2b750478b^:dev/design/overflow-chunking-reevaluation.md` § 4).

---

## 3. Vector Index Strategy — SQLite Ecosystem vs. FathomDB-Owned (Item 7)

- **Current Assessment Recorded for Revisit:**
  - **Upstream SQLite (C core):** Will not provide a native ANN vector index.
  - **`sqlite-vec` (`0.1.9`):** Zero-dependency pure-C flat SIMD scan; carries sole-maintainer risk (`ADR-0.6.0-sqlite-vec-acceptance.md`) and is unlikely to deliver crash-safe, filter-aware, WAL-transactional ANN on FathomDB's timeline.
  - **Third-party C++ extensions (`vectorlite`/`sqlite-vss`):** Heavy external C++ deps (`hnswlib`/FAISS) that break FathomDB's single-file WAL ACID + `secure_delete` GDPR erasure + pre-KNN filter invariants.
  - **Turso (`libSQL`/`tursodb` DiskANN):** Would require replacing upstream SQLite (`libsqlite3-sys` 3.54.1) with Turso's fork/rewrite.
- **Decision to Revisit After Item 5 Measurements & E1:**
  - Confirm whether FathomDB should build a **FathomDB-owned Rust vector layer over normal SQLite BLOB/table pages** (preserving 100% single-file WAL ACID, `secure_delete`, `VACUUM INTO`, and pre-KNN filtering):
    1. **Path A (near/mid-term, up to ~1–2M vectors):** Packed/SIMD Hamming exact-scan kernel in Rust bypassing `vec0` per-row overhead (`dev/design/1-2M-chunk-scaling-DECISION-BRIEF.md`).
    2. **Long-term (`> 2M` vectors):** Engine-owned IVF-over-partition-keys or DiskANN stored inside SQLite pages.
