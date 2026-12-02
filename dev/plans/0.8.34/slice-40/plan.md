---
title: FathomDB 0.8.34 Slice 40 Plan — Tier-2 Day-2 Operations (Governed Hot Backup, Compaction & Resumable/Unbounded Integrity)
status: ACTIVE
target_release: 0.8.34
slice: 40
date: 2026-12-01
---

# Slice 40 Plan — Tier-2 Day-2 Operations (`PR-03` Phase A, `PR-04`, `PR-05`, `HITL-5`) (`ACTIVE`)

## 1. Goals & Non-Goals

### Goals

1. **In-process governed hot backup & streaming verify (`PR-03` Phase A, `R34-05`, `HITL-5`):**
   - Implement un-gated governed `Engine::backup(out_path)` executing SQLite `VACUUM INTO ?1` via a dedicated method in `reader_pool` (`ReaderWorkerPool`, never acquiring the writer mutex and respecting `ReaderRequest` module-boundary ownership).
   - Verify `PRAGMA integrity_check == "ok"` on `<out_path>.part` (`immutable_uri`) *before* atomically promoting to `<out_path>` and writing `<out_path>.sha256` (`open_regular_file_nofollow`); clean up `<out_path>.part` (and `<out_path>` if `.sha256` fails) on any error.
   - Replace `std::fs::read(out)` in `Engine::safe_export` (`operator.rs:302`) with `64 KiB` streaming SHA-256 hashing and atomic `.part` -> `fsync` -> rename manifest writes.
   - Ship `fathomdb doctor verify-export <EXPORT_PATH> [--json]` (opening snapshots `immutable=1`, safe in read-only directories) and activate `t_039b_safe_export_tampered_artifact_detected`.
2. **Hot, non-blocking disk-space reclamation (`PR-05`, `R34-06`, `HITL-5`):**
   - Build on Slice 20's fresh Schema-40 `PRAGMA auto_vacuum = INCREMENTAL` bootstrap to ship un-gated governed `Engine::compact(max_pages)` and CLI `fathomdb doctor compact --max-pages <N> [--json] <DB>` executing small-batch `PRAGMA incremental_vacuum(N)` + non-blocking `PRAGMA wal_checkpoint(PASSIVE)` (hard ban on live full in-place `VACUUM`; preserving `PRAGMA secure_delete = ON` GDPR zeroing) and returning freelist/page/WAL telemetry.
3. **Full 7-layer governed SDK parity for `Engine::backup` and `Engine::compact` (`HITL-5`, pre-authorized `58 -> 60` ops, `97 -> 99` allowlist, `45 -> 47` facade types):**
   - Expose `backup` and `compact` across `fathomdb`, `fathomdb-sdk`, `fathomdb-py` + `src/python/fathomdb/` (including `_fathomdb.pyi` and `python_surface_additions.json` `native_stub_sha256`), and `fathomdb-napi` + `src/ts/`. Both map errors onto existing `ErrorKind` variants (keeping `SHARED_ERROR_CLASSES` unchanged at `49`).
   - Confirm `fathomdb-mcp` does **not** expose `backup` or `compact` (strictly SDK/CLI per `HITL-5`; add both to `fathomdb-mcp/tests/slice50_fuzz_regressions.rs` forbidden-tool regression table).
   - Update in lockstep: `src/conformance/governed-operation-parity.json`, `src/conformance/governed-surface-allowlist.json`, `scripts/governed-surface-pin.json`, `fathomdb/tests/governed_surface.rs` (`45 -> 47`), `fathomdb/tests/reexports.rs`, `fathomdb-sdk/tests/surface.rs`, `fathomdb-cli/tests/operator_cli.rs` (`DOCTOR_VERBS` `18 -> 20`), `dev/design/recovery.md` (remove stale `--quick`/`--round-trip` docs), `dev/interfaces/{contracts/erasure-maintenance,cli,rust,rust-sdk,python,typescript}.md` (updating `cli.md` doctor verb count `18 -> 20` + exact JSON schemas and `rust.md` operator counts), `scripts/tests/slice65_managed_connection_owners.py`, `scripts/tests/test_check_governed_surface_pin.sh`, `scripts/tests/test_check_sdk_surface_parity.py`, `scripts/tests/test_generated_public_docs.py` (`58 -> 60`), and `src/ts/tests/sdk-surface-parity.test.ts`.
   - Regenerate `docs/generated/sdk-operation-map.md` via `python3 scripts/generate-public-docs.py --write` in the same slice so `scripts/agent-lint.sh` (`--check`) stays green.
4. **Resumable 10k-bounded & offline unbounded `data-plane-integrity` + `check-integrity` oracle (`PR-04`, `R34-07`):**
   - Decompose `data_plane_integrity::active_projection_findings` (`1679–2426`) from 6 full-DB `BTreeMap` set-diffs into deterministic, subphase-keyed paged scans + bounded SQLite `EXISTS`/index probes.
   - Add opaque `--resume <CURSOR>` cursor token returning `Ok({ complete: false, next_cursor: Some(...), ... })` on budget exhaustion (with `proptest` round-trip, prefix-truncation, bit-flip, checks-mismatch, and snapshot-drift refusal) and `--unbounded` offline full-store mode.
   - Remove no-op `doctor check-integrity --quick` / `--round-trip` flags (updating `parser.rs`, `operator.rs`, `dev/interfaces/cli.md`), add a deterministic real product-table/index data-page corruption test asserting exit `65` (`E_CORRUPT_INTEGRITY_CHECK`), and retire the 7 `#[ignore]` placeholders in `fathomdb-cli/tests/recovery_cli.rs:552-601`.

### Non-Goals

- Out-of-process live CLI `safe-export` and Litestream compatibility (`PR-03` Phase B / `PR-08`, targeted for `0.8.37`).
- `Engine::restore` on SDKs (stays strictly CLI-only on `fathomdb migrate --restore` / `recovery_denylist`).

## 2. Dependencies & Sequencing

- **Depends on:** Slice 20 (`e0b7a88e1` + `56b304c20`: Schema 40, fresh `auto_vacuum = INCREMENTAL` bootstrap, hardened `.lock`, `ADR-0.8.34 #104` authorizing `doctor compact` & `HITL-5` governed SDK exposure).
- **Unblocks:** Slice 50 (end-to-end qualification & recipes).

## 3. Technical Spike Results & Lessons Carried Forward From Slices 20 & 30

1. **Reader-pool `VACUUM INTO` spike (completed):**
   - Verified empirically against SQLite: `PRAGMA query_only = ON` rejects `VACUUM INTO ?1` with `SQLITE_READONLY` (`attempt to write a readonly database`), because SQLite applies `query_only` connection-wide including the attached target DB (`vacuum_db`).
   - Pooled reader connections in `ReaderWorkerPool` (`open.rs:1907-1944`) are opened RW with `PRAGMA secure_delete = ON` and `PRAGMA query_only = ON`.
   - **Resolution:** Implement `ReaderWorkerPool::vacuum_into(&self, target_path: PathBuf) -> Result<(), EngineError>` inside `reader_pool.rs` via a compact `ReaderRequest::VacuumInto { target_path: PathBuf, respond: SyncSender<Result<(), EngineError>> }` (keeping `size_of::<ReaderRequest>() <= 128`), running under `PhysicalRead` admission + thread-local `sqlite3_profile` suppression (matching `INTERNAL_DEBT_PROBE` in `connection_runtime.rs:462`) with an RAII `QueryOnlyRestoreGuard` that sets `PRAGMA query_only = OFF` solely around `VACUUM INTO ?1` and unconditionally restores `PRAGMA query_only = ON` on `Drop` (including error/panic). It never acquires the writer mutex and never writes to `main`.
2. **Codebase reconciliation findings:**
   - `DoctorCommand` (`fathomdb-cli/src/cli/args.rs`) currently has 18 variants; adding `VerifyExport` and `Compact` brings the count to `20`.
   - Existing `slice55_data_plane_integrity.rs` tests assert `IntegrityBoundExceeded` on `/maxFindings` (preserved) and on `/maxWorkUnits` (updated to assert `complete == false` + `next_cursor.is_some()` and verified resumable to completion).
   - `fathomdb-cli/tests/parser.rs` currently asserts `--quick` and `--round-trip` on `doctor check-integrity`; update it (alongside `CheckIntegrityOpts` struct literals in `fathomdb-engine/tests/operator_only/check_integrity.rs` and `fathomdb-engine/tests/slice20_migrate_38_to_39.rs`, and `DataPlaneIntegrityRequestV1` struct literals in `slice55_data_plane_integrity.rs` and `slice20_migrate_38_to_39.rs`) so dead flags are rejected as unknown while `--full` remains accepted.
   - `data_plane_integrity::candidate_queries_for_test()` (`[&'static str; 15]`) is exercised by existing `EXPLAIN QUERY PLAN` tests; keep indexed query plans green.
3. **Slice 20 & Slice 30 filesystem, lock, memory & oracle discipline (baked into `design.md` § 1–§ 4):**
   - Normalize bare relative paths (`parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(".")`) and canonicalize paths before checking collisions (`out_path` vs live DB path or live DB sidecars).
   - **Pre-existing staging-file safety (Slice 30 lesson):** Check `symlink_metadata` on **all four** backup paths (`out_path`, `<out_path>.part`, `<out_path>.sha256`, `<out_path>.sha256.part`) before invoking `VACUUM INTO`, and track `created_part` / `created_sha_part` booleans so error cleanup **never** deletes a pre-existing `.part` file or symlink.
   - **All-sidecar symlink checks (Slice 30 lesson):** Validate `symlink_metadata` on `-journal`, `-wal`, **and `-shm`** under `.lock` on offline CLI verbs (`doctor compact`, `doctor data-plane-integrity --unbounded`), and reject symlink `<PATH>` / `<PATH>.sha256` on `doctor verify-export`.
   - **Byte-bounded streaming (Slice 30 lesson):** `data_plane_integrity::active_projection_findings` decomposition MUST stream 1 row at a time (`LIMIT 1` keyset) or byte-budgeted pages (`<= 1 MiB` accumulated body bytes, min 1 row) — never fixed `LIMIT 256` over unbounded `body` strings!
   - **Falsifying tests (Slice 30 lesson):** Every negative test that mutates SQLite state (legacy `auto_vacuum = NONE`, product-page flip, snapshot drift) MUST assert the precondition state directly before invoking the verb; `--unbounded` RSS tests MUST run in a dedicated subprocess measuring `VmHWM` over a `>= 40 MiB` store (`> 256` large-body rows); and restored `Engine::backup` snapshots MUST pass real `fathomdb-inspector` `admission::preflight` (reusing the `src/inspector/Cargo.toml` dev-deps landed in Slice 30).
   - Never call `ShmSnapshot::restore()` without holding `.lock`; check `wal_nonempty` (`len() > 0`) vs `immutable=1` on read-only CLI probes (`doctor verify-export`, `doctor data-plane-integrity`).
   - Update `scripts/tests/slice65_managed_connection_owners.py`, `src/python/fathomdb/_fathomdb.pyi`, `src/python/tests/python_surface_additions.json`, `dev/interfaces/cli.md`, and `dev/interfaces/rust.md` in lockstep.

## 4. TDD Implementation & Adversarial Verification Plan

### 4.1 Happy-Path & Probe Tests (`D2-AC-01`, `D2-AC-02`, `D2-AC-03`)

- **Probe 6A (`PR-03`):** Concurrent writes + projection worker + erasure maintenance while `Engine::backup(out)` runs (Rust, Python, TS) -> restore snapshot to fresh dir -> `Engine::open` + `close` (creating `.lock`, which `fathomdb-inspector` and `inspect_data_plane_integrity` require) -> `fathomdb-inspector` `admission::preflight` + `check-integrity --full` + `data-plane-integrity` + hybrid search pass; `doctor verify-export` detects 1-byte tamper (`t_039b`).
- **Probe 5B (`PR-05`):** 50k-row 50% update + 50% delete churn on fresh Schema-40 (`auto_vacuum = INCREMENTAL`) -> `Engine::compact(max_pages)` under concurrent readers -> `.sqlite` shrinks measurably, WAL stays bounded, raw-byte GDPR canary = `0`.
- **`PR-04`:** >15k-row DB audited via multi-step `--resume` (`10k` budget) and via `--unbounded` yield identical findings/counts; subprocess `VmHWM` test proves `--unbounded` stays `<= 16 MiB` `VmHWM` delta on a `>= 40 MiB` store (`> 256` large-body rows); `proptest` on resumable cursor codec; real product-page corruption test on `canonical_nodes`/`vector_default` (verifying flipped page is a product leaf page, not header byte 0) asserting `doctor check-integrity --full` exit `65` (`E_CORRUPT_INTEGRITY_CHECK`).

### 4.2 Adversarial & Negative Test Matrix (Lessons From Slices 20 & 30)

- **`Engine::backup` (Rust, Python, TS):** existing non-empty or 0-byte target refused; pre-existing `<out>.part` or `<out>.sha256.part` refused **and preserved intact** (never deleted); symlink target refused without touching symlink destination; collision with live DB path (including bare relative filename `"live.sqlite"`) refused; closed engine returns `Closing`; error leaves zero newly created `.part` / orphan `.sha256` files.
- **`Engine::compact` & `doctor compact`:** legacy `auto_vacuum = NONE` DB (verified `PRAGMA auto_vacuum == 0` beforehand) returns `auto_vacuum_mode: "none"` with `pages_reclaimed == 0` (never runs full `VACUUM`); closed engine returns `Closing`; `doctor compact` on live locked DB exits `71` without mutating DB; `.lock` or `-shm`/`-wal`/`-journal` symlink exits `70` without touching target.
- **`doctor verify-export`:** 1-byte tamper exits `65`; missing, symlinked, or malformed `.sha256` exits `70`; corrupt SQLite snapshot with matching `.sha256` exits `65`; read-only directory with 0-byte `-wal` exits `0` via `immutable=1` without creating `-shm`.
- **`doctor data-plane-integrity --resume` / `--unbounded`:** `.lock` or `-shm`/`-wal`/`-journal` symlink exits `70`; live-DB contention on `--unbounded` exits `71` without clobbering `-shm`; cursor truncation, bit-flip, checks-mask mismatch, and post-mutation snapshot drift (precondition verified) all fail closed (`proptest`).

### 4.3 Proportional Verification Commands

- `cargo check --offline --workspace --all-targets`
- `cargo clippy -p fathomdb-schema -p fathomdb-engine -p fathomdb-sdk -p fathomdb -p fathomdb-cli -p fathomdb-mcp --all-targets -- -D warnings`
- `bash scripts/check-module-boundaries.sh`
- `python3 scripts/tests/slice65_managed_connection_owners.py src/rust/crates/fathomdb-engine/src`
- `bash scripts/check-low-core-concurrency.sh` (mandatory — touches WAL/reader-pool/compaction concurrency)
- `python3 scripts/generate-public-docs.py --check`
- `python3 scripts/check-sdk-surface-parity.py && bash scripts/check-governed-surface-pin.sh`
- `bash scripts/tests/test_check_governed_surface_pin.sh && pytest scripts/tests/test_check_sdk_surface_parity.py`
- `cargo test -p fathomdb -p fathomdb-sdk -p fathomdb-engine --test op_hooks_suite --test operator_only`
- `cargo test -p fathomdb-cli --test recovery_cli --test slice55_data_plane_integrity_cli --test slice55_composed_recovery --test parser`
- Rebuild owned `.venv` wheel + run Python `pytest` (`backup`/`compact`/parity) + `ruff` + `pyright`; run `cd src/ts && npm test` (if `src/ts/node_modules` installed).
- `./scripts/agent-lint-md.sh`
