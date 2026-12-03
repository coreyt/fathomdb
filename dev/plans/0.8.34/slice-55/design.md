---
title: FathomDB 0.8.34 Slice 55 Design — Pre-Tag SDK Smokes, Live Postgres+pgvector Parity Harness & Test Plan Refresh
status: APPROVED
target_release: 0.8.34
slice: 55
date: 2026-12-03
---

# Slice 55 Design — Pre-Tag SDK Smokes, Live Postgres+`pgvector` Parity Harness & Test Plan Refresh

## 1. Installed-Package SDK Consumer Smoke Extensions

- **`scripts/release/smoke/registry-python.py`, `scripts/release/smoke/smoke-pypi-wheel.{sh,ps1}`, & `src/python/tests/smoke_slice55_installed.py`:**
  - Keep existing `smoke-pypi-wheel.{sh,ps1}` CLI invocations (`-I`, exact argv count, `test_pypi_smoke_shell.sh` and `test_smoke_scripts.sh` contracts) intact.
  - Extend `registry-python.py` (in the `reopen` phase, using a fresh temporary directory cleaned up in `finally` to avoid two-phase path collisions) and `src/python/tests/smoke_slice55_installed.py` to exercise `0.8.34` features on the installed wheel:
    1. Call `engine.backup(backup_path)` and assert `Path(report.path).is_file()`, `Path(f"{report.path}.sha256").is_file()`, `len(report.sha256) == 64`, `report.bytes > 0`, `report.schema_version == 40`, `<path>.sha256` first whitespace-delimited token equals `report.sha256`, and opening `report.path` in a fresh `Engine.open(..., use_default_embedder=False)` reads back the written record.
    2. Call `engine.compact(64)` and assert `report.auto_vacuum_mode == "incremental"`, `report.page_count_after <= report.page_count_before`, and `report.pages_reclaimed >= 0`.
    3. Guard path depth (`len(resolved.parents) > 3`) before probing `dev/fixtures/golden-0.8.32-schema39.sqlite` so standalone non-repo execution cleanly skips the fixture step. When present, copy it into a temp dir with a separate `bak_dir`, open with `Engine.open(db, use_default_embedder=False, migrate=True, migrate_backup_dir=bak_dir)`, assert `open_report().schema_version_before == 39`, `open_report().schema_version_after == 40`, `PRAGMA user_version == 40`, and at least one `.sha256` backup receipt in `bak_dir`.
- **`scripts/release/smoke/registry-node.mjs` & `scripts/release/smoke/smoke-npm-package.{sh,ps1}`:**
  - Keep `smoke-npm-package.{sh,ps1}` wrapper invocations intact.
  - Extend `registry-node.mjs` (in the `reopen` phase, using a fresh temp dir cleaned up in `finally`) to exercise:
    1. `await engine.backup(backupPath)` — assert `existsSync(report.path)`, `existsSync(`${report.path}.sha256`)`, `report.sha256.length === 64`, `readFileSync(`${report.path}.sha256`, "utf8").trim().split(/\s+/)[0] === report.sha256`, `report.bytes > 0`, `report.schemaVersion === 40`, and reopening `report.path` reads back `"source"`.
    2. `await engine.compact(64)` — assert `report.autoVacuumMode === "incremental"` and `report.pageCountAfter <= report.pageCountBefore`.
    3. When `dev/fixtures/golden-0.8.32-schema39.sqlite` exists relative to `registry-node.mjs` (clean no-op if absent), copy to a temp dir with a distinct `bakDir`, open with `Engine.open(copyPath, { useDefaultEmbedder: false, migrate: true, migrateBackupDir: bakDir })`, assert `openReport().schemaVersionBefore === 39`, `openReport().schemaVersionAfter === 40`, and a `.sha256` receipt in `bakDir`.
- **`scripts/release/smoke/registry-sdk.rs` & `scripts/release/smoke/smoke-crates-sdk.sh`:**
  - Use `std` only in `registry-sdk.rs` (compatible with `smoke-crates-sdk.sh`, `smoke-source-archive.sh`, and `check-release-smoke-sdk-compile.sh`).
  - Extend `registry-sdk.rs` (in the `reopen` phase for `backup`/`compact` using a unique per-pid subdirectory under `path.parent()` cleaned up before exit, and optional `--migrate-fixture=<path>` single-token third CLI arg passed by `smoke-crates-sdk.sh` on the `write` invocation only when `dev/fixtures/golden-0.8.32-schema39.sqlite` exists, keeping `"$consumer" "$work/smoke.sqlite" reopen` intact for `test_smoke_scripts.sh`):
    1. `engine.backup(&backup_path)` — assert `report.path.is_file()`, `<path>.sha256` exists and its first whitespace-delimited token equals `report.sha256`, `report.bytes > 0`, `report.schema_version == 40`, and reopening `report.path` reads back `RECORD_ID`.
    2. `engine.compact(64)` — assert `report.auto_vacuum_mode == "incremental"` and `report.page_count_after <= report.page_count_before`.
    3. When `--migrate-fixture=<path>` is passed and exists, copy it into a temp dir with a distinct child `bak_dir` (`bak_dir != db_copy.parent()`), open with `OpenOptions::default().with_migrate(&bak_dir)`, and assert `open_report().schema_version_before == 39`, `open_report().schema_version_after == 40`, and a `.sha256` backup receipt in `bak_dir`.
- Keep all existing structural assertions in `scripts/tests/test_smoke_scripts.sh` and `scripts/tests/test_pypi_smoke_shell.sh` green and add structural assertions for the new `backup`, `compact`, and `migrate` coverage.

## 2. Live Postgres + `pgvector` Data-Parity & Query-Comparison Harness

- **Script (`scripts/tests/test_postgres_pgvector_parity.py`):**
  - Zero extra host Python dependencies required: uses Python stdlib (`subprocess`, `json`, `hashlib`, `struct`, `tempfile`, `socket`, `unittest`) plus `fathomdb` and `fathomdb` CLI. SQL execution uses `psql` inside the ephemeral container (`podman exec -i <cid> psql ...`) in auto-container mode, or host `psql` / `psycopg` when `FATHOMDB_TEST_PG_DSN` is set.
  - Supports two modes:
    1. `FATHOMDB_TEST_PG_DSN` provided: connects to that PostgreSQL + `pgvector` database inside an isolated temporary schema (`CREATE SCHEMA ...` + `SET search_path`), cleaned up with `DROP SCHEMA ... CASCADE` in `finally`.
    2. Auto-container mode: launches an ephemeral rootless `podman` (falling back to `docker`) `pgvector/pgvector:pg16` container with `--rm` on an ephemeral localhost port, waits for `pg_isready`, runs the full comparison, and stops/removes the container in `finally`.
  - **Paired Query Comparison (FathomDB vs. PostgreSQL + `pgvector`):**
    1. Seed a real FathomDB `0.8.34` store (`Engine.open(..., use_default_embedder=True)` with `FATHOMDB_EMBED_DEVICE=cpu`) with filterable `region` and `priority` node projections and a vector-enabled `doc` projection:
       - 4 named active nodes with distinct semantic domains and typed `properties` (`region`, `priority`), plus 1 anonymous active node (`logical_id = None`),
       - 1 superseded node (written twice under the same `logical_id`),
       - 2 edges (1 named `logical_id`, 1 anonymous `logical_id = None`).
       Drain projections (`engine.drain(timeout_s=30)`) so `vector_default` has real 384-dim vectors.
    2. Export via `fathomdb export --include-vectors --out <dir> <db>` and verify `manifest.json` SHA-256 digests and byte lengths.
    3. Load into PostgreSQL + `pgvector` using the exact DDL and streaming NDJSON + `vectors.f32.bin` (`:.9g` float32 formatting) logic from `docs/operations/postgres-exit-and-combine.md`.
    4. Run paired queries on both FathomDB and PostgreSQL + `pgvector` and assert exact equality:
       - Active (`superseded_at IS NULL`) and total `canonical_nodes` and `canonical_edges` counts;
       - Exact `logical_id` + `body` lookup for named active rows and `logical_id IS NULL` count for anonymous rows;
       - Typed JSONB `properties` predicate query (`properties->>'region' = 'north' AND (properties->>'priority')::int >= 5`) matching FathomDB's `SearchFilter(property_predicates=[...])` results;
       - Cosine `<=>` top-k vector similarity query over active named nodes (`SELECT n.logical_id FROM fathom_vectors v JOIN fathom_nodes n ON n.write_cursor = v.write_cursor WHERE n.superseded_at IS NULL AND n.state = 'active' AND n.logical_id IS NOT NULL ORDER BY v.embedding <=> $1::vector LIMIT 3`, using `engine.embed(query)` — matching the engine's `Pooling::Mean` vector space) returning the exact same ordered `logical_id` list as FathomDB's vector search (`engine.search(query, limit=3)` on a non-lexical-overlap semantic query, asserting `all(hit.branch == "vector" and hit.id.space == "logical" for hit in res.results)` and comparing `[hit.id.value for hit in res.results]`).
  - If real PostgreSQL flags any syntax or type issue in `docs/operations/postgres-exit-and-combine.md`, fix the doc in the same slice.

## 3. Repo Test Plan (`dev/test-plan.md`) & `0.8.35` Backlog (`dev/plans/0.8.35/plan.md`)

- Preserve all locked `AC-*` / `T-*` traceability rows and frontmatter invariants in `dev/test-plan.md` (preserving downstream `NEED-* -> REQ-* -> AC-* -> T-*` traceability alongside `scripts/check-traceability-contracts.py --root .`).
- Update `dev/test-plan.md` `Current applicability` to `0.8.34` (Schema `40`) and add a clear **0.8.34 Operational Test Architecture & Coverage Matrix** documenting what gets tested and how across:
  - Rust engine, schema, CLI, SDK, MCP (`agent-verify.sh`, `check.sh AGENT_LONG=1`, `check-low-core-concurrency.sh`, `dm-flakey` KVM campaign);
  - Python & TypeScript bindings + installed-package consumer smokes (`smoke-pypi-wheel`, `smoke-npm-package`, `smoke-crates-sdk`, `smoke-cli-wheel-migrate`);
  - Live Postgres + `pgvector` exit parity harness (`scripts/tests/test_postgres_pgvector_parity.py`);
  - **`fathomdb-inspector` (`src/inspector/`):** Rust admission/integration/backup/export tests (`cargo test -p fathomdb-inspector`), JS unit tests (`src/inspector/tests/unit/{comparison,ux}.mjs`), headless Playwright browser suites (`src/inspector/tests/browser/{api,ux,scope,backup-export}.mjs`), `local-release.py` packaging tests (`src/inspector/tests/tools/test_local_release.py`), `src/inspector/tools/local-ci.sh`, and hosted `inspector-browser-smoke` in `.github/workflows/ci.yml`.
- Add a clearly marked **Potential Verification Scope (Requires Explicit HITL Approval Before Adding)** section to `dev/plans/0.8.35/plan.md` listing the 6 deferred pre-1.0 verification gaps without altering approved `0.8.35` requirements.
