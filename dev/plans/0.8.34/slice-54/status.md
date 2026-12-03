---
title: FathomDB 0.8.34 Slice 54 Status — Inspector Whole-Database Backup & Logical Export v2
status: LANDED
target_release: 0.8.34
slice: 54
date: 2026-12-03
---

# Slice 54 Status — Inspector Whole-Database Backup & Logical Export `v2` (`LANDED`)

## Summary

Implemented whole-database hot backup (`op: "database_backup"`) and streaming
logical export `v2` (`op: "database_export"`) across FathomDB Inspector's
authenticated `POST /api` envelope, supervisor/worker IPC, Engine lock
coordination, Database inventory UI, Rust integration tests, Playwright browser
tests, and Inspector documentation.

## Key Changes

- **Narrow Cargo Feature Gate:** Added `logical-export-v2` feature in
  `fathomdb-engine` (`operator = ["logical-export-v2"]`) and enabled only
  `features = ["logical-export-v2"]` in `src/inspector/Cargo.toml` so
  `fathomdb-inspector` stays free of recovery/migration/compact operator code.
- **Whole-Database Hot Backup (`op: "database_backup"`):**
  - Validates absolute destination path, rejects `..`/`.`/trailing slashes,
    symlinks, existing targets and companion `.part`/`.sha256`/`.sha256.part`
    files, DB/sidecar/cache collisions, `--no-show-inactive`, and non-terminal
    erasures when `!show_erased`.
  - Runs `Engine::backup(&destination)` directly when unconfined and stages in
    private `work/<nonce>/<file_name>` with supervisor `O_DIRECTORY | O_NOFOLLOW`
    and `openat(O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)`
    materialization with rollback unlink when Landlock-confined (`cached-cpu`).
- **Whole-Database Logical Export `v2` (`op: "database_export"`):**
  - Enforces `D-01` (`!no_show_inactive`; `include_audit: true` gated on
    `--show-erased`), 4-gate `HITL-3` erasure preflight before closing `Engine`,
    and format-extension consistency (`tar` iff `.tar`).
  - Coordinates `<db>.lock` safely across a 3-phase supervisor handshake
    (`prepare_database_export` -> `export_logical_archive_v2` -> `resume_engine`)
    with `300s` maintenance timeouts, epoch cancel checks, `Session::connection()`
    `engine.is_some()` guard, and bounded (`<= 1 MiB`) `manifest.json` / USTAR
    header parsing.
- **UI & Docs:**
  - Added responsive **Database actions** section (`Backup DB` and
    `Export Archive (v2)` forms, `.textContent`-only XSS safety, `--show-erased`
    audit checkbox gating, progress state, copyable SHA-256 summaries, and local
    error display without losing active attachment) to `src/inspector/assets/`.
  - Updated `docs/inspector/{index.md,guides/index.md,operations/index.md,releases/0.3.0.md}`
    and `src/inspector/package/README.md`.

## Adversarial Reviews

- **Plan & Design Review (`research`, `pro`):** `REVISE` -> `FIX-1` resolved all
  3 `P0`s (`Session::connection()` unlocked guard + `resume_engine` failure
  expiry, `300s` maintenance timeouts + cancel epoch checks, `D-01` consistency)
  and all `P1`/`P2` findings (narrow `logical-export-v2` feature, 4-gate
  `HITL-3` preflight, confined `openat` materialization, bounded USTAR parser,
  `app.js` `aria-busy` & non-retained error handling).
- **Code Review (`research`, `pro`):** `REVISE` -> `FIX-1` resolved all 4 `P1`s
  (`/dir/.` segment rejection, `app.js` epoch-safe `maintenanceState` / re-render
  handling, `backup-export.mjs` `installedWorkspace` callback wrapper, real
  vector seeding in `backup_export.rs` asserting `vectors_exported >= 2`) and
  all `P2` findings (supervisor staging-path validation, `usize::try_from` +
  strict octal digits, `resume_engine` explicit close, `local-ci.sh` wiring).

## Verification Results

- `cargo fmt --all -- --check`: PASS
- `cargo clippy --offline -p fathomdb-inspector --all-targets -- -D warnings`: PASS
- `cargo clippy --offline -p fathomdb-inspector --no-default-features --features cached-cpu --all-targets -- -D warnings`: PASS
- `cargo test --offline -p fathomdb-inspector -- --test-threads=4`: PASS (`103 passed, 0 failed`: 87 bin incl. 4 new `backup_export` integration tests verifying `fathomdb doctor verify-export`, `fathomdb import`, `doctor check-integrity --full`, `doctor data-plane-integrity --unbounded`, and all negative safety gates; 1 cli; 3 launch; 12 worker)
- Inspector JS unit + Playwright browser tests (`unit/{comparison,ux}.mjs`, `browser/{api,backup-export,ux,scope}.mjs`): PASS (`25 passed, 0 failed`)
- `python3 -m unittest src/inspector/tests/tools/test_local_release.py`: PASS (`9 passed, 0 failed`)
- `bash scripts/check-module-boundaries.sh`: PASS (`161 modules, 31 governed, 128 reviewed configurations`)
- `./scripts/agent-lint-md.sh && ./scripts/agent-lint-docs.sh && mkdocs build --strict`: PASS
