---
title: FathomDB 0.8.34 Slice 50 Design — dm-flakey Mid-Migrate Cut, Packaged Wheel Smoke & Exit/Combine Recipes
status: DRAFT
target_release: 0.8.34
slice: 50
date: 2026-11-30
---

# Slice 50 Design — `dm-flakey` Mid-Migrate Cut, Wheel Smoke & Exit/Combine Recipes (`DRAFT`)

## 1. `AC32-DMFLAKEY` Mid-Migrate Power-Loss Design

- **Harness extension (`fathomdb-dmflakey-harness.rs`):**
  - New `Scenario::MigrateCut { source_fixture, cut_stage }`: copies pre-target fixture (`golden-0.8.32-schema39.sqlite` or `v37`) onto `/mnt/flakey/fathom.db` with `--backup-dir /mnt/flakey/backups`.
  - Emits deterministic virtio-serial oracle events (`/dev/virtio-ports/oracle.0`): `READY_FOR_CUT migrate_stage4` and `INFLIGHT migrate_step <from> <to>` immediately before `QMP quit` / `drop_writes` triggers.
  - **Dual-outcome post-reboot verifier:** Runs `fsck.ext4 -p`, inspects `PRAGMA user_version` read-only **before** `Engine::open`:
    - *Outcome A (Rollback):* `user_version == seen_start` (or committed intermediate hop `k < 40`), zero partial Schema-40 tables/triggers, `SELECT count(*) FROM vector_default` succeeds, and re-running `fathomdb migrate` completes cleanly to `40`.
    - *Outcome B (Atomic Commit):* `user_version == 40`, `_fathomdb_schema_migrations` row consistent.
    - In both outcomes, opens `Engine`, verifies `check-integrity --full`, `data-plane-integrity --unbounded`, semantic oracle parity, and `0` raw-byte occurrences of `CANARY_ERASED_PII` across `.sqlite`, `-wal`, and verified backup.

## 2. Packaged `fathomdb-cli` Wheel Smoke (`SM-AC-14`)

- **Script (`scripts/release/smoke/smoke-cli-wheel-migrate.sh` / `.ps1`):**
  1. Creates isolated temp venv, installs built `fathomdb_cli-*.whl`, strips `cargo`/`rustc` from `PATH`.
  2. Copies `golden-0.8.30-schema37.sqlite`, `golden-0.8.31-schema38.sqlite`, and `golden-0.8.32-schema39.sqlite` to temp dir.
  3. Runs `fathomdb migrate --plan --json`, `fathomdb migrate --backup-dir <separate_dir> --json`, `fathomdb migrate --allow-current --json`, `fathomdb doctor migration-history --json`, `fathomdb doctor check-integrity --full --json`, and `fathomdb doctor data-plane-integrity --unbounded --json` on each.
  4. Creates a synthetic `user_version = SCHEMA_VERSION + 1` copy and asserts exit `70` with identical SHA-256 bytes before/after.
- **CI/Release wiring:**
  - `release.yml`: runs inside `build-python-cli` on all 5 native runners right after `check_python_wheel_contents.py` and `check-glibc-floor.sh`.
  - `ci.yml`: runs inside `native-artifact-runtime-validation` (not `verify`/`verify-fast`); updates `paths-filter` to trigger on `src/python-cli/**`, `src/python-mcp/**`, and `dev/fixtures/golden-*.sqlite`.

## 3. Postgres + `pgvector` Exit & Multi-DB Combine Recipes

- **Postgres + `pgvector` Exit (`docs/operations/postgres-exit-and-combine.md`):**
  - Uses `fathomdb export --include-vectors --out <dir> <db>` to produce NDJSON + `vectors.f32.bin`, paired with a tested Python loader snippet mapping `canonical_nodes`, `canonical_edges`, `properties` (`JSONB`), and `vectors.f32.bin` (`vector(384)`) into PostgreSQL DDL.
- **Multi-DB Combine:**
  - Documents and tests merging two `fathomdb.logical-export/v2` archives into a unified target store with explicit conflict policies (`scope`-namespaced isolation, deterministic `logical_id`/`source_id` conflict refusal vs. rename) and strict erasure-resurrection blocking (checking target/source completed `_fathomdb_dependency_closures` before merging).
