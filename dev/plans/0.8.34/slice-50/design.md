---
title: FathomDB 0.8.34 Slice 50 Design — dm-flakey Mid-Migrate Cut, Packaged Wheel Smoke & Exit/Combine Recipes
status: DRAFT
target_release: 0.8.34
slice: 50
date: 2026-12-01
---

# Slice 50 Design — `dm-flakey` Mid-Migrate Cut, Wheel Smoke & Exit/Combine Recipes (`DRAFT`)

## 1. `AC32-DMFLAKEY` Mid-Migrate Power-Loss Design

- **Harness extension (`fathomdb-dmflakey-harness.rs`):**
  - New `Scenario::MigrateCut { source_fixture, cut_stage }`: copies pre-target fixture (`golden-0.8.32-schema39.sqlite` or `v37`) onto `/mnt/flakey/fathom.db` with `--backup-dir /mnt/flakey/backups`.
  - Emits deterministic virtio-serial oracle events (`/dev/virtio-ports/oracle.0`): `READY_FOR_CUT migrate_stage4` and `INFLIGHT migrate_step <from> <to>` immediately before `QMP quit` / `drop_writes` triggers.
  - **Dual-outcome post-reboot verifier:** Runs `fsck.ext4 -p`, inspects `PRAGMA user_version` read-only **before** `Engine::open`:
    - *Outcome A (Rollback):* `user_version == seen_start` (or committed intermediate hop `k < 40`), zero partial Schema-40 tables/triggers, `SELECT count(*) FROM vector_default` succeeds, and re-running `fathomdb migrate` completes cleanly to `40` (or `fathomdb migrate --restore` reverts cleanly from verified backup when present).
    - *Outcome B (Atomic Commit):* `user_version == 40`, `_fathomdb_schema_migrations` row consistent.
    - In both outcomes (post-resume for A), verifies `PRAGMA foreign_key_check` empty, `_fathomdb_read_visibility_state` 64-char lower-hex `state_nonce` & `global_struct_nonce` (`coalescing = 0`), `audit_schema_39_sqlite_master`, `BUILTIN_NON_VISIBILITY_TRIGGERS`, `fathomdb-inspector` admission, `Engine::open`, `check-integrity --full`, `data-plane-integrity --unbounded`, semantic oracle parity, and `0` raw-byte occurrences of `CANARY_ERASED_PII` across `.sqlite`, `-wal`, and verified backup.

## 2. Packaged `fathomdb-cli` Wheel Smoke (`SM-AC-14`)

- **Script (`scripts/release/smoke/smoke-cli-wheel-migrate.sh` / `.ps1`):**
  1. Creates isolated temp venv, installs built `fathomdb_cli-*.whl`, strips `cargo`/`rustc` from `PATH`.
  2. Copies `golden-0.8.30-schema37.sqlite`, `golden-0.8.31-schema38.sqlite`, and `golden-0.8.32-schema39.sqlite` to temp dir.
  3. On each golden DB, runs and asserts exact JSON contract keys (`dev/interfaces/cli.md`):
     - `fathomdb migrate --plan --json` (`mode == "plan"`, `status == "plan"`)
     - `fathomdb migrate --backup-dir <separate_dir> --json` (`status == "ok"`, `to_version == 40`)
     - `fathomdb migrate --allow-current --json` (`status == "already_current"`)
     - `fathomdb doctor migration-history --json` (`verb == "migration-history"`, `entries` ordered `[38, 39, 40]` for `v37`)
     - `fathomdb doctor check-integrity --full --json`, `fathomdb doctor data-plane-integrity --resume` (multi-step `--max-work 1` exercising canonical default scope `''` alongside non-empty scopes), and `fathomdb doctor data-plane-integrity --unbounded --json`
  4. On upgraded `v39 -> 40`, verifies:
     - `fathomdb migrate --restore` refuses a corrupt backup with matching `.sha256` without mutating the live DB, then restores the real pre-upgrade backup cleanly (matching original SHA-256);
     - `fathomdb export` -> `fathomdb import` (`v2`, both directory and `.tar` modes, plus pre-existing `<out>.part` preservation on export refusal) -> `fathomdb doctor verify-export` (clean exit `0` + 1-byte tamper exit `65`) -> `fathomdb doctor compact` round-trips cleanly.
  5. Creates a synthetic `user_version = SCHEMA_VERSION + 1` (`41`) copy and asserts exit `70`, identical SHA-256 bytes before/after, and **zero** leaked `.lock` file (`PR-06`).
- **CI/Release wiring:**
  - `release.yml`: runs inside `build-python-cli` on all 5 native runners right after `check_python_wheel_contents.py` and `check-glibc-floor.sh`.
  - `ci.yml`: runs inside `native-artifact-runtime-validation` (not `verify`/`verify-fast`); updates `paths-filter` to trigger on `src/python-cli/**`, `src/python-mcp/**`, and `dev/fixtures/golden-*.sqlite`.

## 3. Postgres + `pgvector` Exit & Multi-DB Combine Recipes

- **Postgres + `pgvector` Exit (`docs/operations/postgres-exit-and-combine.md`):**
  - Uses `fathomdb export --include-vectors --out <dir> <db>` to produce NDJSON + `vectors.f32.bin`, paired with a tested Python loader snippet verifying `manifest.json` SHA-256 digests and **streaming NDJSON line-by-line** (never `json.load`ing whole tables) to map `canonical_nodes`, `canonical_edges`, `properties` (`JSONB`), and `vectors.f32.bin` (`vector(384)`) into PostgreSQL DDL.
- **Multi-DB Combine:**
  - Documents and tests merging two verified `fathomdb.logical-export/v2` archives into a unified target store via line-by-line streaming with:
    - explicit conflict policies (`scope`-namespaced isolation, deterministic `logical_id`/`source_id` conflict refusal vs. rename, and monotonic `operational_mutations.id` re-indexing per collection);
    - fail-closed refusal on mismatched `physical_erasure_policy` or unverified `manifest.json` SHA-256;
    - strict erasure-resurrection blocking (checking both archives' mandatory completed `_fathomdb_dependency_closures` before merging) and `fathomdb-inspector` + `doctor check-integrity --full` verification on the combined store.

## 4. Slice 40 Carry-Forward Qualification Closures

- **TypeScript Full Verification Gate:** Provision `src/ts/node_modules` and verify `tsc --noEmit`, `npm run build`, and `npm test` (`src/ts/tests/slice40-day2-ops.test.ts` + `src/ts/tests/sdk-surface-parity.test.ts`) against the built `fathomdb-napi` addon so zero TS runtime checks remain deferred entering Slice 60.
- **Scale Probe 5B (`50k` rows) & Probe 6A (concurrent vector projection worker):**
  - Probe 5B: populate `50k` rows, erase a contiguous slice to create real freelist pages, and run `Engine::compact` concurrently with reader threads, asserting `pages_reclaimed > 0`, measurable file-size shrinkage, `PRAGMA secure_delete = ON`, and zero blocked readers.
  - Probe 6A: run `Engine::backup` concurrently with active writes, a deterministic offline vector embedder + projection worker commits (`drain`), and `erase_source`, asserting `vector_default` row count > 0 in the live store and clean `fathomdb-inspector` + `doctor verify-export` admission on the snapshot.
- **Real-Data Precondition Discipline:** Every qualification test must fail loudly on empty preconditions (`vector_default` count, WAL presence, freelist shrinkage, injected-defect `--resume` vs `--unbounded` parity) rather than allowing vacuous passes.
