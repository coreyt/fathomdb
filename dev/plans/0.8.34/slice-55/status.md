---
title: FathomDB 0.8.34 Slice 55 Status — Pre-Tag SDK Smokes, Live Postgres+pgvector Parity Harness, Test Plan Update & 0.8.35 Backlog
status: LANDED
target_release: 0.8.34
slice: 55
date: 2026-12-03
---

# Slice 55 Status — Pre-Tag SDK Consumer Smokes, Live Postgres+`pgvector` Comparison Harness, Test Plan Update & `0.8.35` Backlog (`LANDED`)

## Summary

Completed all four Slice 55 deliverables on `dev/0.8.34`: installed-package SDK
consumer smoke extensions for `0.8.34` day-2 operations across Python,
TypeScript/Node, and Rust SDK; a live PostgreSQL + `pgvector` data-parity and
query-comparison harness executed against a real `pgvector/pgvector:pg16`
container; an updated `0.8.34` (Schema `40`) operational test architecture and
coverage matrix in `dev/test-plan.md` (explicitly covering `fathomdb-inspector`);
and a HITL-gated potential verification backlog in `dev/plans/0.8.35/plan.md`.

## Key Changes

- **Installed-Package SDK Consumer Smokes (`0.8.34` Features):**
  - Extended `scripts/release/smoke/registry-python.py`,
    `src/python/tests/smoke_slice55_installed.py`,
    `scripts/release/smoke/registry-node.mjs`,
    `scripts/release/smoke/registry-sdk.rs`, and
    `scripts/release/smoke/smoke-crates-sdk.sh` (invoked by
    `smoke-pypi-wheel.{sh,ps1}`, `smoke-npm-package.{sh,ps1}`, and
    `smoke-crates-sdk.sh`) to exercise:
    - `Engine.backup(out_path)` (verifying `<path>.sha256` receipt digest,
      `bytes > 0`, `schema_version == 40`, and reopening snapshot to read back
      written records);
    - `Engine.compact(64)` (verifying `auto_vacuum_mode == "incremental"` and
      `CompactReport` page counts);
    - Conditional `Engine.open(..., migrate=True, migrate_backup_dir=...)`
      upgrading `dev/fixtures/golden-0.8.32-schema39.sqlite` -> Schema `40` with
      `.sha256` backup receipt when running inside a repo checkout, and cleanly
      skipping when running standalone outside a checkout.
  - Added structural assertions in `scripts/tests/test_smoke_scripts.sh` while
    preserving all existing `test_pypi_smoke_shell.sh`,
    `check-release-smoke-sdk-compile.sh`, and `check-release-contract-truth.py`
    contracts.
- **Live PostgreSQL + `pgvector` Data-Parity Harness:**
  - Added `scripts/tests/test_postgres_pgvector_parity.py` (zero extra host
    Python deps; supports both `FATHOMDB_TEST_PG_DSN` in an isolated temp schema
    and auto-container mode launching an ephemeral rootless `podman`/`docker`
    `pgvector/pgvector:pg16` container with `--rm` and TCP readiness check).
  - Seeds a real `0.8.34` FathomDB store (`use_default_embedder=True`, CPU),
    exports via `fathomdb export --include-vectors`, verifies `manifest.json`
    SHA-256 digests, loads into PostgreSQL + `pgvector` using the exact DDL and
    streaming NDJSON + `vectors.f32.bin` (`:.9g`) recipe from
    `docs/operations/postgres-exit-and-combine.md`, and asserts exact parity on
    active/total node & edge counts, named & anonymous (`IS NULL`) lookups,
    typed JSONB `properties` predicates, and cosine `<=>` top-3 vector ordering.
- **Repo Test Plan & `0.8.35` Verification Backlog:**
  - Updated `dev/test-plan.md` applicability to `0.8.34` (Schema `40`) and added
    the **0.8.34 Operational Test Architecture & Coverage Matrix** (covering
    Rust engine/schema/CLI/SDK/MCP, concurrency/KVM durability, Python/TS/Rust
    consumer smokes, live Postgres+`pgvector` parity, and `fathomdb-inspector`
    Rust/JS/Playwright/packaging suites) while preserving all locked `AC-*`/`T-*`
    traceability rows.
  - Added the **Potential Verification Scope (Requires Explicit HITL Approval
    Before Adding)** section with the 6 deferred pre-1.0 verification gaps to
    `dev/plans/0.8.35/plan.md`.

## Adversarial Reviews

- **Plan & Design Review (`research`, `pro`):** `REQUEST_CHANGES` -> `FIX-1`
  resolved both blockers (`OpenOptions::with_migrate(&bak_dir)` signature in
  `registry-sdk.rs`, `engine.embed(query)` `Pooling::Mean` alignment in
  `test_postgres_pgvector_parity.py`) and all warnings (active-named `JOIN` on
  `fathom_vectors`, two-phase temp-dir isolation, `.sha256` token parsing,
  standalone path-depth guard, preserving `test_pypi_smoke_shell.sh` /
  `test_smoke_scripts.sh` wrapper contracts).
- **Code / Diff Review (`research`, `pro`):** `REQUEST_CHANGES` -> `FIX-1`
  resolved both blockers (`contextlib.closing(sqlite3.connect(...))` in
  `registry-python.py` to prevent Windows `WinError 32` temp-dir cleanup
  failures, and separate `SET search_path` execution in `_psycopg_conn`
  `query_json()`), the container-cleanup warning in `_PgExecutor.__enter__`,
  and the TCP localhost readiness guard against Docker Postgres's temporary
  `initdb` startup race.

## Verification Results

- Live `.venv/bin/python scripts/tests/test_postgres_pgvector_parity.py` &
  `.venv/bin/python -m pytest -o pythonpath= -v scripts/tests/test_postgres_pgvector_parity.py`
  against real `docker.io/pgvector/pgvector:pg16` container: **PASS**
  (`counts: {edges_active: 2, edges_anon_active: 1, edges_total: 2, nodes_active: 5, nodes_anon_active: 1, nodes_total: 6}`,
  `property_predicate_ids: ["node:arctic", "node:volcano"]`,
  `vector_top3_order: ["node:arctic", "node:volcano", "node:botany"]`,
  `vectors_loaded: 6`)
- `env -u PYTHONPATH .venv/bin/python src/python/tests/smoke_slice55_installed.py`: **PASS**
- Live `registry-python.py` (`write` + `reopen`) and `registry-sdk.rs`
  (`write --migrate-fixture=...` + `reopen`) against local `0.8.34` artifacts: **PASS**
- `node --check scripts/release/smoke/registry-node.mjs`: **PASS**
- `.venv/bin/python -m pytest -o pythonpath= -v src/python/tests/test_slice50_postgres_exit_and_combine.py`: **PASS** (`6 passed`)
- `bash scripts/tests/test_smoke_scripts.sh`, `bash scripts/tests/test_pypi_smoke_shell.sh`,
  `bash scripts/agent-lint-shell.sh`, `bash scripts/check-release-smoke-sdk-compile.sh`,
  `python3 scripts/check-release-contract-truth.py`: **PASS**
- `.venv/bin/ruff check scripts/release/smoke/registry-python.py src/python/tests/smoke_slice55_installed.py scripts/tests/test_postgres_pgvector_parity.py`: **PASS**
- `python3 scripts/check-traceability-contracts.py --root .`,
  `./scripts/agent-lint-md.sh`, `./scripts/agent-lint-docs.sh`,
  `mkdocs build --strict`: **PASS**
