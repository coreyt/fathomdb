---
title: FathomDB 0.8.34 Slice 50 Design — dm-flakey Mid-Migrate Cut, Packaged Wheel Smoke & Exit/Combine Recipes
status: APPROVED
target_release: 0.8.34
slice: 50
date: 2026-12-02
---

# Slice 50 Design — `dm-flakey` Mid-Migrate Cut, Wheel Smoke & Exit/Combine Recipes

## 1. `AC32-DMFLAKEY` Mid-Migrate Power-Loss Design (`Deliverable 1`)

### 1.1 Harness Extension (`src/rust/crates/fathomdb-tc5-benchmark/src/bin/fathomdb-dmflakey-harness.rs`)

- **`vec0` extension registration:** Re-export `pub fn register_sqlite_vec_extension()` from `fathomdb-engine` under `#[cfg(feature = "operator")]` and call it once at `fathomdb-dmflakey-harness` startup so raw read-only `rusqlite::Connection` queries against `vector_default` succeed pre-`Engine::open`.
- **New scenario variant:** `Scenario::MigrateCut` (`"migrate_cut"`).
- **New CLI flags:**
  - `run`: `--source-fixture <path>` (required for `migrate_cut`) and `--backup-dir <path>` (required for `migrate_cut`, placed on `/mnt/flakey/backups`).
  - `verify`: `--backup-dir <path>` (optional; defaults to `<db_parent>/backups` for `migrate_cut`).
- **Guest `run` flow (`Scenario::MigrateCut`):**
  1. Enforces `args.sync_mode == SyncMode::Full` (fail-closed otherwise).
  2. Copies `--source-fixture` to `--db` (`/mnt/flakey/fathom.db`), `fsync`s the copied file and parent directory, and computes its SHA-256 (`fixture_sha256`).
  3. Opens `--db` read-only to read `PRAGMA user_version` (`seen_start`, asserting `37 <= seen_start < SCHEMA_VERSION`), asserts `SELECT count(*) FROM canonical_nodes > 0`, queries `SELECT count(*) FROM vector_default` (`vec_count`), and asserts `vec_count > 0` whenever `seen_start >= 38` (`golden-0.8.30-schema37.sqlite` has 0 vector rows while `v38` has 7 and `v39` has 1).
  4. Creates `--backup-dir` on `/mnt/flakey`.
  5. Emits to `/dev/virtio-ports/oracle.0`:
     - `SESSION_START migrate_cut full <scope>`
     - `MIGRATE_START <seen_start> 40 <vec_count> <fixture_sha256>`
  6. In `drop_writes` mode (`--wait-signal-file`), emits `READY_FOR_CUT migrate_start`, waits for the host to switch `dm-flakey` to `drop_writes` and touch the signal file, emits `INFLIGHT 1 migrate_step <seen_start>->40`, and runs `migrate_to_current`. In `poweroff` mode (`--hold-after-ms > 0`), emits `INFLIGHT 1 migrate_step <seen_start>->40`, arms `arm_migrate_before_version_stamp_hook_for_test` inside the `BEGIN IMMEDIATE` migration transaction immediately before `PRAGMA user_version = 40` to emit `READY_FOR_CUT migrate_before_version_stamp` (via a cloned oracle fd) and sleep while holding the uncommitted transaction + hot `-journal`, so `QMP quit` deterministically cuts power mid-transaction before `ACK` or `SCENARIO_COMPLETE`.
  7. On completion (when not cut), emits `ACK 1 0 migrate_step <seen_start>->40` (or `ERR ...`) followed by `SCENARIO_COMPLETE migrate_cut 1`.
- **Dual-outcome post-reboot `verify` flow (`verify_migrate_cut`):**
  1. Parses `MIGRATE_START <seen_start> <target_version> <initial_vec_count> <fixture_sha256>` from `--oracle-log`.
  2. Opens `--db` read-only **before** any `Engine::open` or write, reads `PRAGMA user_version`:
     - **Outcome A (Rollback / intermediate hop: `user_version < 40`):**
       - Asserts `user_version >= seen_start` and `user_version < 40`.
       - Asserts `_fathomdb_schema_migrations` table does not exist (zero partial Schema-40 DDL).
       - Asserts `SELECT count(*) FROM vector_default` succeeds (`vec0` shadow tables intact) and matches `>= initial_vec_count` (which is `> 0` for `v38`/`v39`).
       - Closes read-only handle and resumes migration via `migrate_to_current(&args.db, &resume_backup_dir, false)` (using a fresh subdir `<backup_dir>/resume`), asserting clean upgrade to `40`.
     - **Outcome B (Atomic Commit: `user_version == 40`):**
       - Asserts `_fathomdb_schema_migrations` contains the expected target steps (`(seen_start + 1)..=40`).
  3. **Common post-recovery assertions (both Outcome B and post-resume Outcome A):**
     - `PRAGMA foreign_key_check` returns 0 rows.
     - `_fathomdb_read_visibility_state` has 64-char lower-hex `state_nonce` and `global_struct_nonce` and `coalescing = 0`.
     - `fathomdb_engine::audit_schema_39_sqlite_master(&conn)` returns `Ok(_)`.
     - Every trigger in `fathomdb_schema::BUILTIN_NON_VISIBILITY_TRIGGERS` is present in `sqlite_master`.
     - `Engine::open` succeeds, `pending_erasures()` is empty, `check_integrity(CheckIntegrityOpts { full: true })` is all `Section::Clean`.
     - `inspect_data_plane_integrity` (`unbounded`) returns `0` findings.
     - Raw-byte scan confirms `0` occurrences of `CANARY_ERASED_PII` across `--db`, `<db>-wal` (if present), and any `.sqlite` backup in `--backup-dir` whose `.sha256` sidecar validates.

### 1.2 Campaign Orchestrator (`scripts/run-dmflakey-campaign.sh`)

- Appends two cases to `ALL_CASES` (11 -> 13):
  - `full_migrate_v39_poweroff`: `golden-0.8.32-schema39.sqlite`, hard `QMP quit` immediately after `READY_FOR_CUT migrate_start` with `--step-delay-ms 0`.
  - `full_migrate_v37_drop_writes`: `golden-0.8.30-schema37.sqlite`, switches `dm-flakey` to `drop_writes` after `READY_FOR_CUT migrate_start`, releases `/tmp/flakey-signal` so the migration writes into `drop_writes`, then hard `QMP quit` (exercising rollback + clean resume).
- Updates `run_self_test` expected case count from `11` to `13`.
- Stages `dev/fixtures/golden-0.8.30-schema37.sqlite` and `dev/fixtures/golden-0.8.32-schema39.sqlite` into `/usr/local/share/fathomdb-dmflakey/` during `prepare_guest_template` (included in `root-prepared.sha256`).
- Adds `run_migrate_cut_case` plumbing `--source-fixture` and `--backup-dir /mnt/flakey/backups` into `fathomdb-dmflakey-harness run`, and updates `verify_after_reboot` to pass `--backup-dir /mnt/flakey/backups` and invoke `fathomdb doctor data-plane-integrity --unbounded --json` for `migrate_cut`.

## 2. Packaged `fathomdb-cli` Wheel Smoke (`Deliverable 2`, `SM-AC-14`)

### 2.1 Shared Smoke Scripts

- `scripts/release/smoke/smoke-cli-wheel-migrate.sh` (POSIX/Bash, Linux & macOS) and `scripts/release/smoke/smoke-cli-wheel-migrate.ps1` (PowerShell, Windows):
  - Follow `scripts/tests/test_smoke_scripts.sh` conventions (`smoke_complete=0` sentinel + EXIT cleanup; explicit `$LASTEXITCODE` guards in `.ps1`).
  - Create an isolated temporary virtualenv, install the single matching `fathomdb_cli-*.whl` with `pip install --no-deps --no-index <exact.whl>`, construct a `cargo`/`rustc`-free `PATH` (venv `bin`/`Scripts` only on Unix; venv `Scripts` + Windows System32 on Windows, avoiding stripping `/usr/bin` when system binaries are needed by launching the venv's Python directly by absolute path), and execute `scripts/release/smoke/cli_wheel_migrate_smoke.py`.
- `scripts/release/smoke/cli_wheel_migrate_smoke.py` assertions:
  1. Confirms `shutil.which("cargo") is None` and `shutil.which("fathomdb")` resolves inside the temporary venv.
  2. For each fixture (`golden-0.8.30-schema37.sqlite`, `golden-0.8.31-schema38.sqlite`, `golden-0.8.32-schema39.sqlite`):
     - Precondition: asserts `canonical_nodes` count > 0 on all 3; asserts `vector_default_rowids` count > 0 on `v38` (`7`) and `v39` (`1`).
     - `fathomdb migrate --plan --json <db>`: exit `0`, `mode == "plan"`, `status == "plan"`, DB SHA-256 unchanged.
     - `fathomdb migrate --backup-dir <sep> --json <db>`: exit `0`, `status == "ok"`, `to_version == 40`, backup + `.sha256` created.
     - `fathomdb migrate --allow-current --json <db>`: exit `0`, `status == "already_current"`.
     - `fathomdb doctor migration-history --json <db>`: exit `0`, `verb == "migration-history"`, `entries` ordered target versions `[38, 39, 40]` (v37), `[39, 40]` (v38), `[40]` (v39).
     - `fathomdb doctor check-integrity --full --json <db>`: exit `0`, all sections clean.
     - `fathomdb doctor data-plane-integrity --max-work 1 --json <db>`: step 1 omits `--resume`, subsequent steps pass `--resume <payload["report"]["nextCursor"]>` until `payload["report"]["complete"] == True` (asserting > 1 step and 0 findings), then runs `--unbounded --json` and asserts 0 findings. Pair with read-only SQLite check confirming scopes (`''` on v37/v38/v39 and `'tenant-alpha'` on v39) are intact.
  3. On upgraded `v39 -> 40`:
     - `--restore` negative test: writes corrupt bytes to a backup copy with a valid recomputed `.sha256` sidecar; asserts `fathomdb migrate --restore` fails non-zero and leaves live DB SHA-256 untouched.
     - `--restore` positive test: restores the real pre-upgrade backup, asserts restored DB SHA-256 equals original `golden-0.8.32-schema39.sqlite`, then re-migrates to `40`.
     - `HITL-3` queued-erasure export refusal: asserts `fathomdb export --out <dir> --json <v39_upgraded>` fails closed with exit `70` and `code == "E_LOGICAL_EXPORT_PENDING_ERASURE"`.
     - `fathomdb doctor compact --max-pages 64 --json <db>`: exit `0`.
     - `fathomdb doctor safe-export` -> `fathomdb doctor verify-export`: clean snapshot exits `0`; flipping 1 byte in the exported snapshot causes `doctor verify-export` to exit `65`.
  4. On upgraded `v38 -> 40` (7 vector rows, 0 pending erasures):
     - `fathomdb export` -> `fathomdb import` (`v2`): both directory and `.tar` modes round-trip cleanly and pass `doctor check-integrity --full --json`; also creates a pre-existing `<out>.part` file, asserts `fathomdb export` refuses non-zero AND preserves `<out>.part` byte-for-byte.
  5. Synthetic `user_version = SCHEMA_VERSION + 1` (`41`) refusal (`PR-06`):
     - Patches bytes `60..64` of a copy to `41` (`0x00000029`), records SHA-256, runs `fathomdb migrate --backup-dir <dir> <db>`, asserts exit code `70`, exact byte-identical `.sqlite`, and zero `.lock` file created.

### 2.2 CI & Release Workflow Wiring

- **`.github/workflows/release.yml` (`build-python-cli`):**
  - After `Assert Linux CLI binary glibc floor`, adds:
    - Unix step (`if: ${{ runner.os != 'Windows' }}`): `bash scripts/release/smoke/smoke-cli-wheel-migrate.sh src/python-cli/dist`
    - Windows step (`if: ${{ runner.os == 'Windows' }}`): `./scripts/release/smoke/smoke-cli-wheel-migrate.ps1 -WheelDirectory "$PWD/src/python-cli/dist"`
- **`.github/workflows/ci.yml`:**
  - In `changes` `filter` (`native_artifact_harness`), adds:
    - `'src/python-cli/**'`
    - `'src/python-mcp/**'`
    - `'dev/fixtures/golden-*.sqlite'`
    - `'scripts/release/smoke/smoke-cli-wheel-migrate.sh'`
    - `'scripts/release/smoke/smoke-cli-wheel-migrate.ps1'`
    - `'scripts/release/smoke/cli_wheel_migrate_smoke.py'`
  - In `native-artifact-runtime-validation`: builds `src/python-cli` wheel via `PyO3/maturin-action` (`target: ${{ matrix.target }}`, `command: build`, `args: --release --out dist --locked`, `manylinux: ${{ matrix.manylinux }}`, `working-directory: src/python-cli`) and executes `smoke-cli-wheel-migrate.sh` (non-Windows) / `smoke-cli-wheel-migrate.ps1` (Windows).
- **Contract & routing guards:**
  - `scripts/tests/test_ci_proportional_routing.py`: adds routing test scenarios for `src/python-cli/pyproject.toml`, `src/python-mcp/pyproject.toml`, `dev/fixtures/golden-0.8.32-schema39.sqlite`, and `scripts/release/smoke/smoke-cli-wheel-migrate.sh`.
  - `scripts/check-release-contract-truth.py`: asserts `build-python-cli` contains both `scripts/release/smoke/smoke-cli-wheel-migrate.sh` and `scripts/release/smoke/smoke-cli-wheel-migrate.ps1`.

## 3. Postgres + `pgvector` Exit & Multi-DB Combine Recipes (`Deliverable 3`, `R34-04`)

- **Documentation (`docs/operations/postgres-exit-and-combine.md`):**
  - Added to `mkdocs.yml` under `Operations:` and linked from `docs/operations/index.md` (preserving existing `0.8.32` doc-truth claims).
  - **Postgres + `pgvector` Exit:**
    - Uses `fathomdb export --include-vectors --out <dir> <db>` (flat `v2` archive layout: `manifest.json`, `canonical_nodes.ndjson`, `canonical_edges.ndjson`, `vector_rows.ndjson`, `vectors.f32.bin`, etc.).
    - Verifies `manifest.json` SHA-256 digests of every shard before reading.
    - Streams `canonical_nodes.ndjson` and `canonical_edges.ndjson` line-by-line (never `json.load`ing whole tables), maps `properties` to `JSONB`, and streams `vectors.f32.bin` in fixed `dim * 4`-byte chunks (`vector(384)`).
    - Emits idempotent PostgreSQL DDL (`CREATE EXTENSION IF NOT EXISTS vector;`) and parameterized `INSERT`/`COPY` rows.
  - **Multi-DB Combine:**
    - Takes two `fathomdb.logical-export/v2` directory exports (`include_vectors: false`, so `fathomdb import` cleanly rebuilds projections without `embed_probe` 45-row collisions or `vectors.f32.bin` binary alignment hazards) and streams them line-by-line into a combined `v2` directory archive, then imports with `fathomdb import`.
    - Enforces:
      1. `manifest.json` SHA-256 verification on both inputs (fail closed on tamper/missing digest).
      2. Identical `physical_erasure_policy` across both inputs (fail closed on mismatch).
      3. Strict erasure-resurrection blocking: scans both archives' mandatory `dependency_closures.ndjson` for completed closures (`cause == "source_erased"` with `root_kind == "source_bucket"` -> `source_id`, `cause == "purged"` with `root_kind == "source_revision"` -> `source_revision_id`) plus any operator-supplied denylist (for 0-dependent erasures, which do not emit closure rows), and refuses any active row in the sibling archive that would resurrect an erased entity.
      4. Explicit conflict policies (`scope` isolation, `fail` on duplicate `(scope, logical_id)` / `source_id`, or deterministic `rename` prefixing that also updates referencing `canonical_edges.{from_id, to_id}`).
      5. Cross-table monotonic remappings:
         - Global monotonic `operational_mutations.id` re-indexing (`1..=N`) across the combined archive;
         - `write_cursor` offsetting of Archive B by `max_cursor_A` across all cursor-bearing tables (`canonical_nodes`, `canonical_edges`, `operational_mutations`, `operational_state`, `artifact_revisions`, `non_canonical_terminal_cursors`, `actuation_receipts`, `dependency_closures`, `commit_timestamps`) including `superseded_at` / cursor references;
         - `closure_sequence` offsetting of Archive B by `manifest_A.max_closure_sequence` and setting combined `manifest.json` `max_closure_sequence` and `dependency_generation = max(gen_A, gen_B)`;
         - Deduplicating catalog tables (`projection_registry.ndjson`, `vector_kinds.ndjson`) while failing closed on incompatible definitions.
      6. Recomputes combined `manifest.json` SHA-256 digests and row counts, imports into a fresh Schema-40 store, and verifies with `fathomdb doctor check-integrity --full`, `fathomdb doctor data-plane-integrity --unbounded`, and `fathomdb-inspector` preflight.
- **CI-runnable real-DB test suite (`src/python/tests/test_slice50_postgres_exit_and_combine.py`):**
  - Uses the real `fathomdb` Python SDK + CLI binary to create real Schema-40 databases, export `v2` archives, and test both recipes end-to-end (positive happy paths + negative tests for manifest tamper, `physical_erasure_policy` mismatch, duplicate ID conflict refusal, and completed-closure erasure-resurrection blocking using a derived dependency so `dependency_closures.ndjson` has a real completed closure row).

## 4. Slice 40 Carry-Forward Qualification Closures (`Deliverable 4`)

- **TypeScript Full Verification Gate:**
  - Provision `src/ts/node_modules` (preferring offline cache / `npm ci`), then execute `npm run typecheck`, `npm test` (`src/ts/tests/slice40-day2-ops.test.ts` + `src/ts/tests/sdk-surface-parity.test.ts`), and `npm run build` (final clean release build).
- **Scale Probe 5B (`50k` rows, `src/rust/crates/fathomdb-engine/tests/slice40_day2_ops.rs`):**
  - Inserts `50_000` rows in batches (half tagged with GDPR canary + `src-erase-5b`, half retained under `src-keep-5b`).
  - Erases `src-erase-5b`, checkpoints WAL via `compact(0)`, asserts `freelist_count > 0` precondition, spawns concurrent reader threads, runs `Engine::compact(65_536)` to reclaim pages, joins concurrent readers, calls `compact(0)` to flush the truncated page count to the `.sqlite` file, and asserts:
    - `pages_reclaimed > 0`, `page_count_after < page_count_before`, measurable `.sqlite` byte shrinkage;
    - `PRAGMA secure_delete = ON` (`1`);
    - zero blocked/errored concurrent reads;
    - `0` raw-byte occurrences of the GDPR canary in `.sqlite` after close.
- **Scale Probe 6A (concurrent writes + vectors + erasure + Inspector/verify-export):**
  - In `src/rust/crates/fathomdb-engine/tests/slice40_day2_ops.rs`: opens a live DB with a deterministic offline `Embedder` (`384`-d) and `configure_vector_kind_for_test("note")`, seeds rows, drains projection worker, asserts `vector_default` count > 0 precondition, spawns a concurrent writer thread performing writes + `erase_source` + `drain`, runs `Engine::backup(&snapshot)` concurrently, and verifies the snapshot passes `Engine::open`, `check_integrity(full: true)`, `inspect_data_plane_integrity(unbounded)`, and `.sha256` sidecar / `verify_export_file` (when `operator` feature is active).
  - In `src/inspector/tests/integration/admission.rs`: adds a test verifying an `Engine::backup` hot-backup snapshot (created with a deterministic offline embedder + `vector_default` > 0) passes `fathomdb-inspector` `preflight` admission cleanly.
