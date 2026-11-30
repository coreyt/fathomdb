---
title: FathomDB 0.8.34 Slice 40 Plan — Tier-2 Day-2 Operations (Governed Hot Backup, Compaction & Resumable/Unbounded Integrity)
status: DRAFT
target_release: 0.8.34
slice: 40
date: 2026-11-30
---

# Slice 40 Plan — Tier-2 Day-2 Operations (`PR-03` Phase A, `PR-04`, `PR-05`, `HITL-5`) (`DRAFT` — FIX-1)

## 1. Goals & Non-Goals

### Goals

1. **In-process governed hot backup & streaming verify (`PR-03` Phase A, `R34-05`, `HITL-5`):**
   - Implement un-gated governed `Engine::backup(out_path)` executing SQLite `VACUUM INTO ?1` via a dedicated method in `reader_pool` (`ReaderWorkerPool`, never acquiring the writer mutex and respecting `ReaderRequest` module-boundary ownership).
   - Replace `std::fs::read(out)` in `Engine::safe_export` (`operator.rs:302`) with `64 KiB` streaming SHA-256 hashing and atomic `.part` -> `fsync` -> rename manifest writes.
   - Ship `fathomdb doctor verify-export <EXPORT_PATH>` and activate `t_039b_safe_export_tampered_artifact_detected`.
2. **Hot, non-blocking disk-space reclamation (`PR-05`, `R34-06`, `HITL-5`):**
   - Build on Slice 20's fresh Schema-40 `PRAGMA auto_vacuum = INCREMENTAL` bootstrap to ship un-gated governed `Engine::compact(max_pages)` and CLI `fathomdb doctor compact --max-pages <N>` executing small-batch `PRAGMA incremental_vacuum(N)` + non-blocking `PRAGMA wal_checkpoint(PASSIVE)` (hard ban on live full in-place `VACUUM`; preserving `PRAGMA secure_delete = ON` GDPR zeroing) and returning freelist/page/WAL telemetry.
3. **Full 7-layer governed SDK parity for `Engine::backup` and `Engine::compact` (`HITL-5`, pre-authorized `58 -> 60` ops, `97 -> 99` allowlist):**
   - Expose `backup` and `compact` across `fathomdb`, `fathomdb-sdk`, `fathomdb-py` + `src/python/fathomdb/`, and `fathomdb-napi` + `src/ts/`.
   - Update `src/conformance/governed-operation-parity.json`, `src/conformance/governed-surface-allowlist.json`, `scripts/governed-surface-pin.json`, `fathomdb/tests/governed_surface.rs`, `fathomdb-sdk/tests/surface.rs`, `dev/interfaces/{contracts/erasure-maintenance,rust,rust-sdk,python,typescript}.md`, `scripts/tests/test_check_governed_surface_pin.sh`, `scripts/tests/test_check_sdk_surface_parity.py`, and `src/ts/tests/sdk-surface-parity.test.ts`.
   - Regenerate `docs/generated/sdk-operation-map.md` via `python3 scripts/generate-public-docs.py --write` in the same slice so `scripts/agent-lint.sh` (`--check`) stays green.
4. **Resumable 10k-bounded & offline unbounded `data-plane-integrity` + `check-integrity` oracle (`PR-04`, `R34-07`):**
   - Decompose `data_plane_integrity::active_projection_findings` (`1679–2426`) from 6 full-DB `BTreeMap` set-diffs into deterministic, subphase-keyed paged scans + bounded SQLite `EXISTS`/index probes.
   - Add opaque `--resume <CURSOR>` cursor token returning `Ok({ complete: false, next_cursor: Some(...), ... })` on budget exhaustion (with `proptest` round-trip, prefix-truncation, bit-flip, and snapshot-drift refusal) and `--unbounded` offline full-store mode.
   - Remove no-op `doctor check-integrity --quick` / `--round-trip` flags (updating `parser.rs`, `operator.rs`, `dev/interfaces/cli.md`), add a deterministic real product-table/index data-page corruption test asserting exit `65` (`E_CORRUPT_INTEGRITY_CHECK`), and retire the 7 `#[ignore]` placeholders in `fathomdb-cli/tests/recovery_cli.rs:552-601`.

### Non-Goals

- Out-of-process live CLI `safe-export` and Litestream compatibility (`PR-03` Phase B / `PR-08`, targeted for `0.8.37`).
- `Engine::restore` on SDKs (stays strictly CLI-only on `fathomdb migrate --restore` / `recovery_denylist`).

## 2. Dependencies & Sequencing

- **Depends on:** Slice 20 (Schema 40, fresh `auto_vacuum = INCREMENTAL` bootstrap, hardened `.lock`, `ADR-0.8.34 #104` authorizing `doctor compact` & `HITL-5` governed SDK exposure).
- **Unblocks:** Slice 50 (end-to-end qualification & recipes).

## 3. Technical Spike (Verify Early)

- Verify bundled `rusqlite 0.41` SQLite permits `VACUUM INTO ?1` on a pooled `PRAGMA query_only = ON` connection (if `query_only = ON` rejects `VACUUM INTO`, implement a scoped read-only transaction guard inside `reader_pool` without ever writing to the source DB). Classify `backup`/`compact` appropriately relative to `slow_threshold_ms` profiling telemetry.

## 4. TDD Implementation & Proportional Verification Plan

1. **RED tests first:**
   - **Probe 6A (`PR-03`):** Concurrent writes + projection worker + erasure maintenance while `Engine::backup(out)` runs (Rust, Python, TS) -> restore snapshot to fresh dir -> `check-integrity --full` + `data-plane-integrity` + hybrid search pass; `doctor verify-export` detects 1-byte tamper (`t_039b`).
   - **Probe 5B (`PR-05`):** 50k-row 50% update + 50% delete churn on fresh Schema-40 (`auto_vacuum = INCREMENTAL`) -> `Engine::compact(max_pages)` under concurrent readers -> `.sqlite` shrinks measurably, WAL stays bounded, raw-byte GDPR canary = `0`.
   - **`PR-04`:** >15k-row DB audited via multi-step `--resume` (`10k` budget) and via `--unbounded` yield identical findings/counts; `proptest` on resumable cursor codec; real product-page corruption test on `canonical_nodes`/`vector_default` asserting `doctor check-integrity --full` exit `65` (`E_CORRUPT_INTEGRITY_CHECK`).
2. **GREEN + proportional verification:**
   - `cargo check --workspace --all-targets --all-features`
   - `bash scripts/check-module-boundaries.sh`
   - `bash scripts/check-low-core-concurrency.sh` (mandatory — touches WAL/reader-pool/compaction concurrency)
   - `python3 scripts/generate-public-docs.py --check`
   - `python3 scripts/check-sdk-surface-parity.py && bash scripts/check-governed-surface-pin.sh`
   - `bash scripts/tests/test_check_governed_surface_pin.sh && pytest scripts/tests/test_check_sdk_surface_parity.py`
   - `cargo test -p fathomdb -p fathomdb-sdk -p fathomdb-engine --test op_hooks_suite --test operator_only`
   - `cargo test -p fathomdb-cli --test recovery_cli --test slice55_data_plane_integrity_cli --test slice55_composed_recovery --test parser`
   - Rebuild owned `.venv` wheel + run Python `pytest` (`backup`/`compact`/parity); run `cd src/ts && npm test` (including `sdk-surface-parity.test.ts`).
