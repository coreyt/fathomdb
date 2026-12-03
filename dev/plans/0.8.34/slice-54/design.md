---
title: FathomDB 0.8.34 Slice 54 Design — Inspector Whole-Database Backup & Logical Export v2
status: DRAFT
target_release: 0.8.34
slice: 54
date: 2026-12-03
---

# Slice 54 Design — Inspector Whole-Database Backup & Logical Export `v2` (`DRAFT`)

## 1. Architecture & Process Boundary

- **Worker & HTTP Protocol (`src/inspector/src/{server,process,worker,storage}.rs`):**
  - Keep existing single-record `op: "export"` unchanged.
  - Add two explicit whole-database maintenance-export operations on the authenticated localhost HTTP API and worker IPC:
    1. **`database_backup` (`POST /api/database/backup`):**
       - Input JSON: `{ "destination": "<path>" }`.
       - Validates destination path (non-empty, parent exists, refuses symlinks/existing target) and delegates to `Engine::backup(out_path)` via the session's `Engine` (or `safe_export` / `VACUUM INTO` path if engine is not yet materialized, ensuring identical streaming `64 KiB` SHA-256 + `.sha256` sidecar + `PRAGMA integrity_check` contract).
       - Response JSON: `{ "status": "ok", "path", "sha256_path", "sha256", "bytes", "schema_version" }`.
    2. **`database_export` (`POST /api/database/export`):**
       - Input JSON: `{ "destination": "<path>", "format": "dir" | "tar", "include_vectors": bool, "include_audit": bool }`.
       - Enforces `D-01` disclosure policy: `include_audit: true` is refused unless Inspector was launched with explicit disclosure authorization (`--show-erased` / policy flag); `include_audit` defaults to `false`.
       - Validates destination path (refuses symlinks/existing target), releases any Inspector `Engine` lock cleanly (or runs against quiescent DB per `export_logical_archive_v2` lock rules, then cleanly re-attaches read-only handles if needed), and delegates to `fathomdb::export_logical_archive_v2(...)`.
       - Response JSON: `{ "status": "ok", "out_path", "format", "manifest_sha256", "total_rows", "include_vectors", "vectors_exported" }`.

## 2. UI Controls (`src/inspector/ui/`)

- Add a compact, clearly labeled **Database Actions** control group (e.g., in the top/overview bar alongside database summary) with:
  - **Backup DB** action: destination path input, submit button, progress state, and copyable result summary (`path`, `sha256`, `bytes`, `schema_version`) or typed error banner.
  - **Export Archive (v2)** action: destination path input, format selector (`Directory` / `.tar`), `Include vectors` checkbox, `Include audit` checkbox (disabled/gated when `D-01` prohibits audit disclosure), submit button, and result summary (`out_path`, `manifest_sha256`, `total_rows`).
- All DOM rendering uses `.textContent` only (preserving Inspector's strict XSS safety).

## 3. Security & Verification

- Both endpoints require the per-session CSRF/origin checks already enforced by `src/inspector/src/server.rs`.
- Rust integration tests verify backup output via `fathomdb doctor verify-export` and logical export output via `fathomdb import` + `doctor check-integrity --full` + `doctor data-plane-integrity --unbounded`.
- Playwright browser tests verify end-to-end UI interaction, result rendering, and error display against a real Schema-40 database.
