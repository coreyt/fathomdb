---
title: FathomDB 0.8.34 Slice 55 Plan — Pre-Tag SDK Smokes, Live Postgres+pgvector Parity Harness, Test Plan Update & 0.8.35 Verification Backlog
status: APPROVED
target_release: 0.8.34
slice: 55
date: 2026-12-03
---

# Slice 55 Plan — Pre-Tag SDK Consumer Smokes, Live Postgres+`pgvector` Comparison Harness, Test Plan Update & `0.8.35` Backlog

## 1. Goals & Non-Goals

### Goals

1. **Installed-Package SDK Consumer Smoke Coverage (`0.8.34` Features):**
   - Extend the installed-package consumer harnesses (`scripts/release/smoke/registry-python.py`, `scripts/release/smoke/registry-node.mjs`, `scripts/release/smoke/registry-sdk.rs`, `scripts/release/smoke/smoke-crates-sdk.sh`, and `src/python/tests/smoke_slice55_installed.py` — invoked by `smoke-pypi-wheel.{sh,ps1}`, `smoke-npm-package.{sh,ps1}`, and `smoke-crates-sdk.sh`) to exercise `0.8.34` features end-to-end on installed packages:
     - `Engine.open(..., migrate=True, migrate_backup_dir=...)` (upgrading a Schema 39 golden DB to Schema 40 with verified backup);
     - `Engine.backup(out_path)` (verifying `.sha256` receipt and reopening the backup snapshot);
     - `Engine.compact(max_pages)` (verifying `CompactReport` fields).
   - Keep `scripts/tests/test_smoke_scripts.sh` and `scripts/check-release-contract-truth.py` green.
2. **Live Postgres + `pgvector` Data-Parity & Query-Comparison Harness:**
   - Add a repeatable harness (`scripts/tests/test_postgres_pgvector_parity.py` + helper runner) that:
     - seeds a real FathomDB `0.8.34` store with active & superseded nodes (including anonymous `logical_id = None` and typed `properties`), edges, and deterministic vectors;
     - exports via `fathomdb export --include-vectors`;
     - spins up a live `pgvector/pgvector:pg16` instance (via rootless `podman` / `docker` or `FATHOMDB_TEST_PG_DSN` env override), creates the exact schema from `docs/operations/postgres-exit-and-combine.md`, and streams the exported NDJSON + `vectors.f32.bin` into PostgreSQL;
     - executes paired queries against both FathomDB and PostgreSQL + `pgvector` and asserts **exact data parity**: active node/edge counts, exact `logical_id`/body lookups, typed JSONB `properties` predicate queries (`->>` / `@>`), and cosine `<=>` top-k vector similarity ordering — proving the exported data made it over intact without rebuilding FathomDB semantics on Postgres.
   - Run the harness live locally against a real `pgvector` container and record the receipt.
3. **Update the Repo's Test Plan (`dev/test-plan.md`, including Inspector):**
   - Update `dev/test-plan.md` for `0.8.34` (Schema 40) so it accurately documents **what gets tested** and **how it gets tested** across all layers:
     - Rust engine/schema/CLI/SDK/MCP (`agent-verify.sh`, `check.sh AGENT_LONG=1`, `check-low-core-concurrency.sh`, `dm-flakey` KVM campaign);
     - Python & TypeScript bindings + installed-package consumer smokes (`smoke-pypi-wheel`, `smoke-npm-package`, `smoke-crates-sdk`, `smoke-cli-wheel-migrate`);
     - Live Postgres + `pgvector` exit parity harness;
     - **`fathomdb-inspector` (`src/inspector/`):** Rust admission/integration/backup/export tests, JS unit tests, headless Playwright browser tests (`api.mjs`, `ux.mjs`, `scope.mjs`, backup/export UI), and `local-release.py` packaging checks (`inspector-browser-smoke` in `ci.yml`).
4. **Record Remaining Verification Gaps in `dev/plans/0.8.35/plan.md` (HITL-Gated Potential Scope):**
   - Add a dedicated **Potential Verification Scope (Requires Explicit HITL Approval Before Adding)** section to `dev/plans/0.8.35/plan.md` capturing the remaining pre-1.0 verification gaps identified in the `0.8.34` testing adequacy review:
     - real `CandleBgeEmbedder` + CUDA/Tegra concurrent `Engine::backup()` / `Engine::compact()` test;
     - real loopback/tmpfs `ENOSPC` fault injection during `migrate`, `backup`, `export`, and `import` (`PR-09`);
     - `SIGKILL` mid-`fathomdb import` recovery test;
     - non-`hard_link` filesystem (`FAT32`/FUSE) fallback runtime test for `promote_file_no_clobber`;
     - `cargo-fuzz` targets for `logical-export/v2` NDJSON/tar parsers and `DataPlaneIntegrityCursorV1` decoder (`PR-13`);
     - long-running stateful client-app lifecycle soak harness (multi-session migrate → embed → backup → compact → MCP → export/import → Inspector).

### Non-Goals

- Do not rebuild FathomDB features (RRF fusion, frozen reads, graph traversal, erasure closures) inside PostgreSQL — only verify exported data & query parity.
- Do not add the `0.8.35` potential verification gaps to `0.8.34` or commit them as approved `0.8.35` scope (explicitly mark as requiring HITL approval).

## 2. Dependencies & Sequencing

- **Depends on:** Slices 50 and 54 (`INSPECTOR-BACKUP-EXPORT`).
- **Unblocks:** Slice 60 final verification refresh & merge to `main` for cross-OS `ci.yml`.

## 3. Verification Plan

- Local execution of updated `smoke-pypi-wheel.sh`, `smoke-npm-package.sh`, `smoke-crates-sdk.sh`, `smoke_slice55_installed.py`, and `scripts/tests/test_smoke_scripts.sh`.
- Live execution of `scripts/tests/test_postgres_pgvector_parity.py` against a real `pgvector/pgvector:pg16` container.
- `bash scripts/agent-lint-shell.sh`, `python3 scripts/check-release-contract-truth.py`, `./scripts/agent-lint-md.sh`, `./scripts/agent-lint-docs.sh`, `mkdocs build --strict`, `bash scripts/check-release-state-views.sh`, `bash scripts/check-board-currency.sh --tip HEAD`.
