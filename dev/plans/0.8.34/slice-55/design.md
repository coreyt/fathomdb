---
title: FathomDB 0.8.34 Slice 55 Design — Pre-Tag SDK Smokes, Live Postgres+pgvector Parity Harness & Test Plan Refresh
status: DRAFT
target_release: 0.8.34
slice: 55
date: 2026-12-03
---

# Slice 55 Design — Pre-Tag SDK Smokes, Live Postgres+`pgvector` Parity Harness & Test Plan Refresh (`DRAFT`)

## 1. Installed-Package SDK Consumer Smoke Extensions

- **`smoke-pypi-wheel.{sh,ps1}` & `smoke_slice55_installed.py`:**
  - After existing write/search/close checks on the installed wheel:
    1. Call `engine.backup(backup_path)` and assert `Path(report.path).is_file()`, `Path(report.sha256_path).is_file()`, `report.bytes > 0`, `report.schema_version == 40`, and that opening `report.path` reads back the written node.
    2. Call `engine.compact(64)` and assert `report.auto_vacuum_mode == "incremental"`.
    3. Copy `dev/fixtures/golden-0.8.32-schema39.sqlite` (when fixture is staged/available in repo checkouts) into a temp dir, open with `Engine.open(db, migrate=True, migrate_backup_dir=bak_dir)`, assert `open_report` succeeds and `user_version == 40` with a verified `.sha256` backup in `bak_dir`.
- **`smoke-npm-package.{sh,ps1}` & `smoke-crates-sdk.sh`:**
  - Add equivalent `backup()` + `compact()` (and `migrate: true` when golden fixture is present) checks against the installed npm package and `crates.io` / local `fathomdb-sdk` crate.

## 2. Live Postgres + `pgvector` Data-Parity & Query-Comparison Harness

- **Script (`scripts/tests/test_postgres_pgvector_parity.py`):**
  - Supports two modes:
    1. `FATHOMDB_TEST_PG_DSN` provided: connects directly to that PostgreSQL + `pgvector` database (isolated temporary schema, cleaned up in `finally`).
    2. Auto-container mode: launches an ephemeral rootless `podman` (or `docker`) `pgvector/pgvector:pg16` container on an ephemeral localhost port with `--rm`, waits for `pg_isready`, runs the full comparison, and stops/removes the container in `finally`.
  - **Paired Query Comparison (FathomDB vs. PostgreSQL + `pgvector`):**
    1. Seed FathomDB with 3+ active nodes (carrying typed JSON `properties`, plus 1 anonymous `logical_id = None` node), 1 superseded node, 2 edges (1 named, 1 anonymous), and deterministic unit-norm vectors (`RankTestEmbedder` / `SimulatedBgeEmbedder`) so top-k cosine ordering is strict and reproducible.
    2. Export via `fathomdb export --include-vectors --out <dir> <db>` and verify `manifest.json` SHA-256 digests.
    3. Load into PostgreSQL + `pgvector` using the exact DDL and streaming NDJSON + `vectors.f32.bin` logic from `docs/operations/postgres-exit-and-combine.md`.
    4. Run paired queries on both engines and assert exact equality:
       - Active & total node/edge counts (`canonical_nodes`, `canonical_edges`);
       - Exact `logical_id` + `body` lookup for named nodes and `IS NULL` count for anonymous rows;
       - Typed `properties` JSONB predicate (`properties->>'region' = 'north'` and `(properties->>'priority')::int >= 5`) matching FathomDB's `SearchFilter` property predicate results;
       - Cosine top-k vector similarity (`ORDER BY embedding <=> $1::vector LIMIT 3`) returning the exact same ordered `logical_id` list as FathomDB's pure vector search.

## 3. Repo Test Plan (`dev/test-plan.md`) & `0.8.35` Backlog (`dev/plans/0.8.35/plan.md`)

- Update `dev/test-plan.md` applicability banner to `0.8.34` (Schema 40) and add concise, grounded sections documenting:
  - What gets tested and how across Engine, Schema, CLI, Rust/Python/TS SDKs, MCP, **`fathomdb-inspector`** (Rust integration/admission/backup/export + JS unit + Playwright browser suites + `local-release.py`), `dm-flakey` KVM campaign, installed-package consumer smokes, and the Postgres + `pgvector` parity harness.
  - Gate matrix (`agent-verify.sh` vs `check.sh AGENT_LONG=1` vs `ci.yml` vs `release.yml` vs local hardware/KVM/container harnesses).
- Add a clearly marked **Potential Verification Scope (HITL Approval Required)** section to `dev/plans/0.8.35/plan.md` listing the 6 deferred verification gaps without altering approved `0.8.35` requirements.
