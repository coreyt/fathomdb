---
title: FathomDB 0.8.34 Slice 54 Plan — Inspector Whole-Database Backup & Logical Export v2
status: APPROVED
target_release: 0.8.34
slice: 54
date: 2026-12-03
---

# Slice 54 Plan — Inspector Whole-Database Backup & Logical Export `v2` (`FIX-1`)

## 1. Goals & Non-Goals

### Goals

1. **Whole-Database Hot Backup from Inspector (`fathomdb-inspector`):**
   - Expose whole-database backup (`Engine::backup(out_path)` — `VACUUM INTO` with streaming `64 KiB` SHA-256 + `.sha256` sidecar + `PRAGMA integrity_check` verification) via Inspector's authenticated localhost `POST /api` envelope (`op: "database_backup"`), worker/supervisor IPC (`src/inspector/src/{server,process,worker,storage,session,failure}.rs`), and Inspector UI (`src/inspector/assets/{app.js,style.css}`).
   - Support both default builds and Landlock-confined `cached-cpu` builds (running shared Inspector destination/cache/sidecar validation first, staging in the confined worker's private `work/<nonce>/<file_name>` directory, and materializing `<destination>` + `<destination>.sha256` in the supervisor via directory-anchored `O_DIRECTORY | O_NOFOLLOW` + `parent_device`/`parent_inode` check + `openat(O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)` with rollback unlink on error and unconditional staging cleanup).
   - Enforce `D-01` consistency: refuse if `--no-show-inactive` is active (`"refused"`), and refuse if `!show_erased` while non-terminal/pending erasures exist (`"queued_erasure_pending"`).
   - Return structured backup summary (`status: "complete"`, `path`, `sha256_path`, `sha256`, `bytes`, `schema_version`) and fail closed on empty/relative/NUL/trailing-slash paths, `..` traversal, `/dir/.`, symlinks, existing target or companion (`.part`, `.sha256`, `.sha256.part`) files, non-existent parent directories, or DB/sidecar/cache/private-root collisions.
2. **Whole-Database Streaming Logical Export `v2` from Inspector (`fathomdb-inspector`):**
   - Gate `logical_export_v2` behind a narrow `fathomdb-engine` Cargo feature (`logical-export-v2`, implied by `operator`) so `fathomdb-inspector` does NOT pull recovery/migration/compact operator code into the release binary.
   - Expose whole-database `fathomdb.logical-export/v2` (`fathomdb_engine::export_logical_archive_v2` — directory or POSIX USTAR `.tar` container, optional `include_vectors`, optional `include_audit` strictly gated by Inspector's `D-01` `show_erased` policy) via `POST /api` (`op: "database_export"`), 3-phase supervisor-executed worker IPC, and Inspector UI without breaking existing single-record `op: "export"`.
   - Enforce `D-01` (`!no_show_inactive`; `include_audit: true` requires `show_erased`), all 4 `HITL-3` erasure gates on `ReadConnection` BEFORE closing `Engine`, format-extension consistency (`tar` iff `.tar`), and destination/symlink/staging safety.
   - Coordinate `<db>.lock`, session integrity, and timeouts safely:
     - `Session::connection()` refuses (`"attachment_expired"`) whenever `self.engine.is_none()`.
     - Whole-DB backup/export use an explicit `300s` maintenance timeout (restoring `30s` afterward) and check `job.epoch != state.epoch` between Phase 1->2 and Phase 2->3.
     - Any Phase 1 close failure or Phase 3 `resume_engine` failure returns `"attachment_expired"` so `server.rs` drops `worker` and clears `attachment`.
     - `resume_engine` verifies DB and `.lock` fingerprints before & after reopen + `_fathomdb_database_id`, preserving active `engine_scope` and embedder mode.
   - Return structured export summary (`status: "complete"`, `out_path`, `format`, `archive_format`, `manifest_sha256`, `total_rows`, `file_count`, `total_bytes`, `include_vectors`, `include_audit`, `vectors_exported`) using bounded (`<= 1 MiB`) `O_NOFOLLOW` `manifest.json` / first-entry USTAR header parsing.
3. **End-to-End Verification & Docs:**
   - Rust integration tests in `src/inspector/tests/integration/` verifying:
     - whole-database backup passes `verify_export_file` + `fathomdb doctor verify-export` (exit `0`) and reopens cleanly in Inspector (`Session::attach`);
     - whole-database logical export `v2` (both `dir` and `.tar`, with vectors) imports cleanly via `fathomdb import` and passes `doctor check-integrity --full` + `doctor data-plane-integrity --unbounded`, and subsequent scoped/unscoped Inspector reads succeed after engine resume;
     - negative safety tests: existing destination refusal, companion `.part`/`.sha256`/`.stage.d` refusal without clobbering, symlink refusal, non-existent parent refusal, format-extension mismatch refusal, `D-01` `include_audit: true` refusal under default policy, `--no-show-inactive` refusal, and `HITL-3` queued-erasure refusal.
   - Headless Playwright browser UI tests in `src/inspector/tests/browser/` exercising both Backup DB and Export Archive (v2) controls end-to-end against a real Schema-40 DB, plus regression runs of existing browser & JS unit suites.
   - Update `docs/inspector/{index.md,guides/index.md,operations/index.md,releases/0.3.0.md}` and `src/inspector/package/README.md` to document whole-database Backup and Logical Export `v2` and their `D-01` / `HITL-3` safety boundaries.

### Non-Goals

- Do not add destructive/in-place mutation controls (`restore`, `compact`, `migrate`, `recover`, `erase_source`) to Inspector.
- Do not break Inspector's existing single-record `op: "export"` contract, `POST /api` Envelope security model, or `D-01` disclosure defaults.

## 2. Dependencies & Sequencing

- **Depends on:** Slices 30 (`export_logical_archive_v2`), 40 (`Engine::backup`), and 50.
- **Unblocks:** Slice 55 (test plan & consumer harnesses) and Slice 60 final refresh.

## 3. TDD Implementation & Verification Plan

1. Plan/design adversarial review (`research` `pro`) completed -> `FIX-1` applied addressing all P0/P1/P2 findings.
2. Write failing Rust integration + Playwright browser tests first (RED -> GREEN -> Refactor).
3. Run:
   - `cargo fmt --all -- --check`
   - `cargo clippy --offline -p fathomdb-inspector --all-targets -- -D warnings`
   - `cargo clippy --offline -p fathomdb-inspector --no-default-features --features cached-cpu --all-targets -- -D warnings`
   - `cargo test --offline -p fathomdb-inspector -- --test-threads=4`
   - `scripts/check-module-boundaries.sh`
   - Inspector JS unit tests (`src/inspector/tests/unit/*.mjs`) + headless Playwright browser tests (`src/inspector/tests/browser/`)
   - `python3 -m unittest src/inspector/tests/tools/test_local_release.py`
   - `./scripts/agent-lint-md.sh && ./scripts/agent-lint-docs.sh && mkdocs build --strict`
   - `bash scripts/check-release-state-views.sh --write && bash scripts/check-release-state-views.sh && bash scripts/check-board-currency.sh --tip HEAD`
