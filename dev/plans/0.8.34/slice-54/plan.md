---
title: FathomDB 0.8.34 Slice 54 Plan — Inspector Whole-Database Backup & Logical Export v2
status: DRAFT
target_release: 0.8.34
slice: 54
date: 2026-12-03
---

# Slice 54 Plan — Inspector Whole-Database Backup & Logical Export `v2` (`DRAFT`)

## 1. Goals & Non-Goals

### Goals

1. **Whole-Database Hot Backup from Inspector (`fathomdb-inspector`):**
   - Expose whole-database backup (`Engine::backup(out_path)` / `VACUUM INTO` with streaming `64 KiB` SHA-256 + `.sha256` sidecar + `PRAGMA integrity_check` verification) through the Inspector worker/HTTP/UI stack (`src/inspector/src/{process,worker,server,storage}.rs` + `src/inspector/ui/`).
   - Return structured backup summary (`path`, `sha256_path`, `sha256`, `bytes`, `schema_version`) and fail closed on symlinks, existing target files, non-writable destinations, or path traversal.
2. **Whole-Database Streaming Logical Export `v2` from Inspector (`fathomdb-inspector`):**
   - Expose whole-database `fathomdb.logical-export/v2` (`export_logical_archive_v2` — directory or `.tar` container, optional `include_vectors`, optional `include_audit` strictly gated by Inspector's `D-01` disclosure policy) through the Inspector worker/HTTP/UI stack without breaking existing single-record text `export`.
   - Enforce `HITL-3` queued-erasure refusal and existing symlink/destination safety; return structured export summary (`out_path`, `format`, `manifest_sha256`, `total_rows`, `include_vectors`, `vectors_exported`).
3. **End-to-End Verification & Docs:**
   - Add Rust integration tests in `src/inspector/tests/integration/` verifying:
     - whole-database backup passes `fathomdb doctor verify-export` and reopens cleanly in Inspector (`fathomdb-inspector` admission);
     - whole-database logical export `v2` (both dir and `.tar`, with/without vectors) round-trips cleanly via `fathomdb import` + `doctor check-integrity --full` + `doctor data-plane-integrity --unbounded`;
     - negative safety tests (existing destination refusal, symlink refusal, `D-01` audit disclosure gating, queued-erasure refusal).
   - Add headless Playwright browser UI coverage in `src/inspector/tests/browser/` exercising both Backup and Logical Export controls.
   - Update `docs/inspector/` (and `dev/inspector/` as appropriate) so Inspector's Backup & Logical Export capabilities are accurately documented.

### Non-Goals

- Do not add destructive/in-place mutation controls (`restore`, `compact`, `migrate`, `recover`, `erase_source`) to Inspector.
- Do not break Inspector's existing single-record `op: "export"` contract or `D-01` disclosure defaults.

## 2. Dependencies & Sequencing

- **Depends on:** Slices 30 (`export_logical_archive_v2`), 40 (`Engine::backup`), and 50.
- **Unblocks:** Slice 55 (test plan & consumer harnesses) and Slice 60 final refresh.

## 3. TDD Implementation & Verification Plan

1. Reconcile & review Slice 54 plan/design (`research` `pro`, max 1 `FIX-n` cycle).
2. Write failing Rust integration + Playwright browser tests first (RED → GREEN).
3. Run:
   - `cargo fmt --all -- --check`
   - `cargo clippy --offline -p fathomdb-inspector --all-targets -- -D warnings`
   - `cargo test --offline -p fathomdb-inspector -- --test-threads=4`
   - Inspector JS/Playwright browser tests (`src/inspector/tests/browser/`) and `python3 -m unittest src/inspector/tests/tools/test_local_release.py`
   - `./scripts/agent-lint-md.sh && ./scripts/agent-lint-docs.sh && mkdocs build --strict`
