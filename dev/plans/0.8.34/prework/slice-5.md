---
title: FathomDB 0.8.34 Prework Slice 5 — Testing & Verification Adequacy
status: DRAFT
target_release: 0.8.34
date: 2026-11-30
---

# Slice 5 — Testing & Verification Adequacy (`0.8.34`)

Read-only audit on `/mnt/data/worktrees/fathomdb-0.8.34` (`HEAD` at `b454b9534`, `SCHEMA_VERSION = 39`) against `dev/design/schema-management/requirements-and-acceptance.md` (`SM-AC-01..15`), `dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md` (`PR-01..PR-07`), and `dev/notes/fathomdb-quality-testing-roadmap.md`.

---

## 1. `SM-AC-01..15` Coverage Traceability

| ID | Status | Existing Coverage (Exact Files) | Verified Gaps vs. `0.8.34` Acceptance |
| :--- | :--- | :--- | :--- |
| **SM-AC-01** | Partial | `fathomdb-engine/tests/compatibility.rs:53-91`, `slice60_store_format.rs:45-59`, `slice50_migrate_37_to_38.rs:58-67`, `slice20_migrate_38_to_39.rs:150,175`, `slice95_visibility_coalescing.rs:153-178` (checks `.sqlite`/`-wal`/`-shm`/`.lock` with pre-existing `.lock`). | **Zero** coverage when `.lock` is absent before `Engine::open`. Live `src/rust/crates/fathomdb-engine/src/open.rs:1002,1035-1038` only calls `pending_lock.cleanup_if_created()` on `DatabaseNotFound`, leaking a 0-byte `.lock` on `IncompatibleSchemaVersion`. |
| **SM-AC-02** | Partial | `fathomdb-cli/tests/migrate_cli.rs:297-433`, `fathomdb-engine/tests/slice50_migrate_37_to_38.rs:394-482`, `slice20_migrate_38_to_39.rs:169-341`. | `dev/fixtures/golden-0.8.32-schema39.sqlite` is missing; `MigrationChainRunner` does not exist (`fathomdb-cli/src/lib.rs:681-696` hardcodes pair chaining); `slice50_migrate_37_to_38.rs:416-418` excludes `vector_default%`/`search_index%`/`property_search_index%` instead of comparing against identically configured bootstrap. |
| **SM-AC-03** | Partial | (a) Lock held `71`: `migrate_cli.rs:103-135`, `slice50_migrate_37_to_38.rs:70-93`, `slice20_migrate_38_to_39.rs:84-99`. (d) Erasure debt: `slice50_migrate_37_to_38.rs:127-293`, `slice20_migrate_38_to_39.rs:101-116`, `migrate_cli.rs:189-219`. (e) Missing/superseded edge endpoints: `migrate_cli.rs:222-295`, `slice50_migrate_37_to_38.rs:296-341`. | **(b)** Symlink/reparse `.lock` untested & unimplemented in `open.rs:506-541`/`data_plane.rs:417`. **(c)** Non-empty `-journal` & corrupt `-wal` untested in `migrate` suites. **(d)** `slice50_migrate_37_to_38.rs:177` asserts `phase = 'queued'` refusal (contradicts `SM-REQ-05`/`R34-02` preservation). **(e)** `count_edge_endpoint_preflight` (`operator/migrate.rs:772-809`) omits `n.state='active'` and `n.scope=ep.scope`; zero `migrate` tests for `pending`/`deleted`/`purged`/cross-scope endpoints. `operator/migrate.rs:204` calls `pending_lock.initialize()` before preflights, mutating `.lock` on refusal. |
| **SM-AC-04** | Partial | `migrate_cli.rs:316-325,385-394`, `slice50_migrate_37_to_38.rs:493-495`, `slice20_migrate_38_to_39.rs:180-190` check `backup_sha256` on single hops. | Hardcoded `37 -> 38 -> 39` currently writes **2** backups (`fathomdb-cli/src/lib.rs:685-686`); **zero** tests for `--backup-dir == canonical_db.parent()` rejection (`precheck_backup_dir` at `migrate.rs:518` compares dir to DB file), post-truncate free-space (`>=2.2x`/`>=1.2x`), `<=64 KiB` streaming `.part` -> verify -> `fsync` -> rename, or abort on verify fail. |
| **SM-AC-05** | Partial | `slice50_migrate_37_to_38.rs:344-391` (`arm_migrate_37_to_38_before_version_stamp_hook_for_test`), `slice20_migrate_38_to_39.rs:118-142` (`arm_migrate_38_to_39_before_version_stamp_hook_for_test` + retry). | Not generalized across all steps `>=38`; `slice20_migrate_38_to_39.rs:125-136` never closes connection and queries `vector_default` (`SELECT count(*) FROM vector_default` / `MATCH`) after rolling back `DROP TABLE vector_default`; `slice50_migrate_37_to_38.rs` does not test resume. |
| **SM-AC-06** | Zero | None (`slice50_sync_mode.rs` covers `Engine::open` only, not `migrate`). | `operator/migrate.rs` omits `PRAGMA secure_delete = ON`, `synchronous = FULL`, `foreign_keys = OFF`, `DELETE FROM _tmp` before `DROP TABLE _tmp`, Stage 6 `PRAGMA foreign_key_check`, and `-wal == 0` byte test assertions. |
| **SM-AC-07** | Zero | None (`fathomdb-schema/src/lib.rs:1606` creates unpopulated `_fathomdb_migrations`; `src/inspector/src/admission.rs:156` checks it). | Schema `40` (`DROP TABLE _fathomdb_migrations`, `CREATE TABLE _fathomdb_schema_migrations` with `CHECK`s, bootstrap row, buffered `<40` chain hops, zero rows on rollback, Inspector sync) not yet implemented or tested. |
| **SM-AC-08** | Zero | None (`MigrateArgs` in `fathomdb-cli/src/lib.rs` lacks `--plan` / `--dry-run`). | Read-only version-aware `chain_preflight(ro_conn, seen_version)`, `--backup-dir` optionality under `--plan`, JSON/text plan shape, and zero `.sqlite`/`-wal`/`-shm`/`.lock` mutation have zero coverage. |
| **SM-AC-09** | Partial | `migrate_cli.rs:143-162` (CLI `AlreadyCurrent` exit `70`), `slice20_migrate_38_to_39.rs:56-68` (engine `AlreadyCurrent`). | `--allow-current` exit `0` (`status: "already_current"`), `.lock`-absent preservation on `AlreadyCurrent`, and multi-step resume after failure between committed step `k` and failed step `k+1` have zero coverage. |
| **SM-AC-10** | Partial | `slice50_migrate_37_to_38.rs:485-586`, `slice20_migrate_38_to_39.rs:169-299,344-399`, `slice41_frozen_read_stability.rs:1446-1486`, `default_slices/slice40_reopen_cursor_and_projection_ns.rs:430-667`. | No unified post-upgrade semantic oracle across superseded rows, `properties`, provenance, dependencies, FTS5, dense vectors, frozen reads, and `queued` erasure on `37/38/39 -> 40`; **zero** test triggers Stage 7 findings exit `65` verifying `backup_path` + `backup_sha256` preservation. |
| **SM-AC-11** | Partial | `slice50_migrate_37_to_38.rs:521-534` (SQL `COUNT(*)` for `src-erase-1 == 0` on `v37`). | Missing `golden-0.8.32-schema39.sqlite` and zero raw-byte scan of upgraded `.sqlite`, `-wal`, and pre-chain backup confirming `0` occurrences of `CANARY_ERASED_PII`. |
| **SM-AC-12** | Partial | `fathomdb-engine/tests/slice50_logical_export_and_rebuild.rs:135-665,1044-1228`, `slice50_fuzz_regressions.rs:750-780,849-893`, `fuzz/fuzz_targets/{fuzz_wire_codecs,fuzz_export_and_open_recovery}.rs` (internal `v1` single-JSON seam only). | `fathomdb.logical-export/v2` streaming NDJSON + `manifest.json` + CLI `export`/`import`, `<= 16 MiB` RSS bound, `auto_vacuum = INCREMENTAL` target init, `operational_mutations.id` preservation across sparse logs, completed closure non-resurrection, and post-import rejection of old `FrozenReadContextV1`/`PageCursor` tokens all have zero coverage. |
| **SM-AC-13** | Partial | `slice50_logical_export_and_rebuild.rs:571-759` (`v1` 4-gate pending-erasure refusal and `MEAN_VEC_PIN_THRESHOLD = 256` `NULL` vs pinned `mean_vec`). | `v1` omits `_fathomdb_embed_probe` (`slice50_logical_export_and_rebuild.rs:452-454`); **zero** coverage for `fathomdb import --reuse-vectors` `EmbedderIdentity` mismatch refusal and open-time 45-probe source-machine equivalence check. |
| **SM-AC-14** | Zero | `.github/workflows/release.yml:512-584` (`build-python-cli` checks wheel zip contents + glibc floor only); `.github/workflows/ci.yml:907` (runs `cargo test -p fathomdb-cli --test migrate_cli` on Windows only). | Neither `ci.yml` nor `release.yml` builds the `fathomdb-cli` wheel (`maturin build`), installs it into a `PATH`-stripped venv without `cargo`, and runs `fathomdb migrate` over the golden matrix + `SCHEMA_VERSION + 1` refusal. |
| **SM-AC-15** | Partial | `scripts/agent-lint-migrations.sh`, `scripts/agent-lint-migrations.py`, `fathomdb-schema/src/lib.rs:3443-3456`, `fathomdb-schema/tests/{migrations.rs:361-383,slice25_logical_id_pin.rs:562-605,step38_property_schema.rs:540-557,step39_scope_schema.rs:89-106}`. | `agent-lint-migrations.py` scans only the 11 stale `src/rust/crates/fathomdb-schema/migrations/001..013.sql` files (missing `STEP_38_SQL`/`STEP_39_SQL`), does not invoke Rust `fathomdb-schema` checks, and `StepMetadata` / `step_checksum_sha256` / Tier-A/B `INSERT...SELECT` allowlist / `ENGINE_STEPS` bijection do not exist yet. |

---

## 2. `PR-01..PR-07` Coverage & `check-integrity` Oracle Verification

### `PR-01..PR-07` Coverage Matrix

| Item | Status | Existing Witnesses | Missing Verification |
| :--- | :--- | :--- | :--- |
| **PR-01** (`export`/`import` `v2`) | Partial | `slice50_logical_export_and_rebuild.rs`, `slice50_fuzz_regressions.rs`, `fuzz_{wire_codecs,export_and_open_recovery}.rs` (`v1` only). | Streaming `v2` CLI (`fathomdb export`/`import`), `<=16 MiB` RSS, `auto_vacuum=INCREMENTAL`, `HOW-TO-RUN.md` Step 3 suite, `proptest` on `v2`. |
| **PR-02** (`fathomdb migrate` + matrix) | Partial | `slice50_migrate_37_to_38.rs`, `slice20_migrate_38_to_39.rs`, `migrate_cli.rs`, `slice40_reopen_cursor_and_projection_ns.rs`, `slice41_frozen_read_stability.rs`. | `SM-AC-02..15` deltas (`MigrationChainRunner`, `_fathomdb_schema_migrations`, `--plan`, `--allow-current`, `--restore`, `golden-0.8.32-schema39.sqlite`, Rust linter, wheel smoke, `dm-flakey` cut). |
| **PR-03** (`VACUUM INTO` hot backup, Phase A) | Partial | `fathomdb-cli/tests/slice50_backup_restore_rebuild.rs`, `operator_cli.rs:508`, `recovery_cli.rs:301` (offline `doctor safe-export` only). | `Engine::backup(out)` via pooled `query_only=ON` reader under concurrent write/projection/erasure load (Probe 6A); `64 KiB` streaming SHA-256 (replacing `std::fs::read(out)` at `operator.rs:302`); `fathomdb doctor verify-export`; verified restore. |
| **PR-04** (`data-plane-integrity` resume + `check-integrity` oracle) | Partial | `op_hooks_suite/slice55_data_plane_integrity.rs`, `fathomdb-cli/tests/{slice30_operator_integrity_cli.rs,slice55_data_plane_integrity_cli.rs,doctor_dangling_edges.rs}`, `fathomdb-engine/tests/operator_only/check_integrity.rs`, `slice55_composed_recovery.rs:56-82`. | Multi-step resumable cursor + `--unbounded` offline audit over >15k-row DBs; fixing `check-integrity` `--quick`/`--round-trip` no-op flags, real product data-page corruption oracle, and 7 `#[ignore]` placeholders in `recovery_cli.rs:552-601`. |
| **PR-05** (`auto_vacuum=INCREMENTAL` & `compact`) | Zero | None (`auto_vacuum` / `incremental_vacuum` absent from `src/`; `truncate_wal.rs` & `erasure_completeness.rs` cover `wal_checkpoint(TRUNCATE)` only). | Fresh Schema-40 / `import` `auto_vacuum=INCREMENTAL` init, `Engine::compact(max_pages)` / `doctor compact`, Probe 5B (50k-row 50% update/delete churn disk shrink under readers, WAL/freelist telemetry, GDPR raw-byte canary = 0). |
| **PR-06** (`SR-005` `.lock` symlink/TOCTOU) | Zero | DB-path symlink tests exist (`compatibility.rs:202`, `slice30_operator_integrity_cli.rs:136`), but zero tests for `.lock` symlink/reparse point. | `open.rs:517-521` and `operator/data_plane.rs:417` omit `O_NOFOLLOW \| O_CLOEXEC` (Unix) / `FILE_ATTRIBUTE_REPARSE_POINT` (Windows); zero test pre-populating `<db>.sqlite.lock` as a symlink and asserting refusal with untouched target. |
| **PR-07** (Supply-chain & license CI) | Zero | `deny.toml` exists at repo root (`yanked = "deny"`, `Apache-2.0`/`MIT`/`Unicode-3.0`); `.github/dependabot.yml` is paused (`open-pull-requests-limit: 0`). | `.github/workflows/` has zero `cargo deny`, `cargo audit`, `pip-audit`, or `npm audit` jobs (only `npm ci --no-audit` in `jetson-tegra-cuda-evidence.yml:319`); `cargo-deny` is not installed locally. |

### Verification of `PR-04` (`check-integrity` No-Op Flags & Corruption Oracle Gap)

1. **Verified `--quick` and `--round-trip` no-op flags:**
   - `src/rust/crates/fathomdb-cli/src/lib.rs:402-413, 815-819` defines `--quick` and `--round-trip` on `CheckIntegrityArgs` and forwards them into `CheckIntegrityOpts { quick, full, round_trip }`.
   - `src/rust/crates/fathomdb-cli/tests/parser.rs:45-62` explicitly pins both flags at the Clap parser layer (`assert!(args.quick); assert!(args.round_trip);`).
   - `src/rust/crates/fathomdb-engine/src/operator.rs:169-178, 223-238` documents them as *"accepted in 0.6.0 but treated as default"* and **never reads `opts.quick` or `opts.round_trip`** — only `opts.full` reaches `physical_section(connection, opts.full)`. Neither flag has any behavioral test.
2. **Verified `check-integrity` corruption oracle & `recovery_cli.rs` gap:**
   - `src/rust/crates/fathomdb-cli/tests/slice55_composed_recovery.rs:56-82` (`full_integrity_reports_actual_index_finding_and_exact_cli_class`) and `src/rust/crates/fathomdb-engine/tests/operator_only/check_integrity.rs:38-70` (`ac_043c_full_findings_include_integrity_check_code`) already assert exit `65` and `E_CORRUPT_INTEGRITY_CHECK`, **but** both rely solely on `tests/support/integrity_findings.rs:5-31`, which uses `PRAGMA writable_schema=ON` to inject a **synthetic side table (`slice55_witness`) and partial index (`slice55_witness_gap`)** that passes `PRAGMA quick_check`. There is zero test corrupting a real FathomDB product table/index data page (or `vector_default`/`canonical_nodes` B-tree) and checking `doctor check-integrity --full` exit `65` vs `Engine::open` exit `70`.
   - `src/rust/crates/fathomdb-cli/tests/recovery_cli.rs:552-601` still retains **7 `#[ignore]` `unimplemented!()` placeholders** (`t_026`, `t_027a`–`d`, `t_039b`, `t_043c`) whose assertions were either built in sibling files (`slice50_backup_restore_rebuild.rs`, `slice55_composed_recovery.rs`) or never linked back (`t_039b` tamper verifier).
3. **Verified `data-plane-integrity` bound gap:**
   - `src/rust/crates/fathomdb-engine/src/data_plane_integrity.rs:22-23, 3111-3150` hard-caps `MAX_WORK_UNITS = 10_000` and `MAX_FINDINGS = 100` (`IntegrityLimitInvalid` / `IntegrityBoundExceeded`), and `DataPlaneIntegrityArgs` (`fathomdb-cli/src/lib.rs:429-448`) has no `--resume` cursor token and no `--unbounded` flag.

---

## 3. `AC32-DMFLAKEY` Harness Assessment for Mid-`fathomdb migrate` Cut-Point

Current harness: `scripts/run-dmflakey-campaign.sh` (924 lines, `11` hardcoded cases in `ALL_CASES` / `run_self_test:183`) + `src/rust/crates/fathomdb-tc5-benchmark/src/bin/fathomdb-dmflakey-harness.rs` (2,253 lines). It already stages both `fathomdb-dmflakey-harness` and `fathomdb` release binaries into `/usr/local/bin` inside the QEMU/KVM Ubuntu 24.04 guest (`run-dmflakey-campaign.sh:432-438`), writes `INFLIGHT`/`ACK`/`ERR` over `/dev/virtio-ports/oracle.0`, and runs post-reboot `fsck.ext4 -p`, `doctor check-integrity --full`, and `doctor data-plane-integrity`.

To add a mid-`fathomdb migrate` power-loss cut-point (`design.md` §7.1 #4) under `PRAGMA synchronous = FULL`:

1. **Seeded source fixture & on-device backup target:** Upload a closed pre-target store (`v37`/`v38`/`v39`, with seeded nodes/edges/properties/op-state/`CANARY_ERASED_PII` completed erasure + `queued` request, e.g., `golden-0.8.32-schema39.sqlite` or a multi-thousand-row pre-target store) onto `/mnt/flakey/fathom.db` and place `--backup-dir /mnt/flakey/backups` on the same `dm-flakey` block device so Stage 4 backup + Stage 5 DDL/backfill/reshape + Stage 6 checkpoint all exercise real faulted storage.
2. **Deterministic mid-migrate cut hook & external oracle markers:** A ~1 MiB migration commits too fast for blind wall-clock `sleep 0.20` after `READY_FOR_CUT` to reliably hit inside Stage 5. Add a `Scenario::MigrateCut` runner in `fathomdb-dmflakey-harness.rs` (invoking `fathomdb migrate` as a subprocess or via `migrate_chain` with `SyncMode::Full` PRAGMA enforced per `SM-REQ-07`) plus a harness-gated pause/signal hook (e.g., wait-for-signal or deterministic stage markers emitted to `/dev/virtio-ports/oracle.0`: `READY_FOR_CUT migrate_stage4` / `INFLIGHT migrate_step <from> <to>` / `ACK migrate_step <to>` before `QMP quit` / `drop_writes`).
3. **Dual-outcome pre-`Engine::open` post-reboot verifier:** Current `verify_database()` (`fathomdb-dmflakey-harness.rs:1394`) opens with `EngineConfig::default()` (`CurrentOnly`) immediately, which would fail if power cut rolled back `user_version` to `< SCHEMA_VERSION`. `VerifyArgs` needs a `Scenario::MigrateCut` branch that:
   - Inspects `PRAGMA user_version` read-only after `fsck.ext4 -p` (plus backup `.part`/`.sqlite`/`.sha256` state);
   - Validates **either** clean rollback (`user_version == seen_start` or intermediate hop `k < target`, zero partial tables/triggers from failed step, `SELECT count(*) FROM vector_default` healthy, and re-running `fathomdb migrate` completes cleanly) **or** clean atomic completion (`user_version == target`, `_fathomdb_schema_migrations` ledger consistent);
   - Opens `Engine`, checks `check-integrity --full`, `data-plane-integrity`, semantic row equivalence, and `0` raw-byte occurrences of `CANARY_ERASED_PII` across `.sqlite`, `-wal`, and verified backup.
4. **Orchestrator updates (`scripts/run-dmflakey-campaign.sh`):** Register new `migrate_*` cases in `ALL_CASES`, `run_case`, and update `run_self_test` (`[ "${#SELECTED_CASES[@]}" -eq 11 ]` at line 183).

---

## 4. `proptest` / `hypothesis` Property-Test Expectations

**Current baseline:** `AGENTS.md` §5 requires `proptest` / `hypothesis` coverage on codec, projection, recovery, and round-trip layers. Today:

- Existing cursor/token `proptest!` coverage is strong for pagination (`src/rust/crates/fathomdb-engine/src/pagination.rs:296-350`: canonical round-trip + every prefix `0..len` fails with `CursorMalformed`) and frozen reads (`src/rust/crates/fathomdb-engine/src/frozen_read.rs:1678-1734`: canonical round-trip + magic-byte corruption -> `TokenMalformed` + hex round-trip).
- `op_hooks_suite/slice55_data_plane_integrity.rs:2210-2324` tests receipt boundaries and dependency chain faults, **with zero cursor tests** (no resume cursor exists yet).
- `logical_export.rs` and `slice50_logical_export_and_rebuild.rs` have **zero `proptest!` blocks** (`v1` relies on unit tests + `fuzz_wire_codecs` / `fuzz_export_and_open_recovery`).
- `fathomdb-schema/tests/property_template.rs` only tests `MIGRATIONS` suffix contiguity; `src/python/tests/test_property_template.py` is the generic identity reopen template (plus 3 domain `@given` tests in `test_slice38_properties.py`, `test_ep17_snippets.py`, `test_slice22_projection_status.py`).

**Expectations for `0.8.34`:**

1. **`fathomdb.logical-export/v2` (`proptest` in `fathomdb-engine` + fuzz updates in `fuzz/fuzz_targets/`):**
   - *Manifest & NDJSON codec round-trip:* Canonical encode -> decode -> re-encode equality over generated `ManifestV2` and arbitrary multi-scope rows (Unicode bodies, null vs non-empty `logical_id`, typed properties across `string`/`i64 > 2^53`/`f64`/`bool`, sparse `operational_mutations.id`, `vector_rowid` spans, `non_canonical_terminal_cursors`, `completed` `_fathomdb_dependency_closures`).
   - *Fail-closed tamper/truncation/forbidden-field properties:* Truncating any NDJSON file or `vectors.f32.bin` at `0..len-1` bytes, corrupting any SHA-256 manifest digest, injecting `embedding_bin`/`mean_vec`/unknown keys (`#[serde(deny_unknown_fields)]`), or exporting/importing non-complete erasure/closure rows must always refuse without mutating target DB state.
   - *Stateful real-SQLite round-trip (`cases = 16`):* Randomized write/supersede/delete/purge/op-store/projection batches -> `export` -> `import` (`auto_vacuum = INCREMENTAL`) -> exact canonical, cursor, closure, and old-token invalidation equivalence.
2. **Resumable `data-plane-integrity` cursor codec (`PR-04`, `proptest` matching `pagination.rs:296-350`):**
   - *Canonical codec round-trip:* Encode -> decode -> re-encode equality over `database_id`, `checks`, snapshot `read_boundary` (`observed_write_boundary`, `dependency_generation`, `projection_generation_id`), `section_index`, per-table keyset position, `checked_so_far`, and `findings_so_far`.
   - *Truncation, bit-flip & drift refusal:* Every prefix `0..len` fails closed (`CursorMalformed`), bit-flips fail MAC/decode, and mismatched `database_id`, `checks`, or drifted `read_boundary` fails closed instead of skipping/duplicating rows.
   - *Chunked-vs-unbounded equivalence (real SQLite):* Randomized multi-table fault injections across arbitrary `--max-work` step sizes yield identical canonical findings and checked-row totals as `--unbounded`.
3. **Python `hypothesis`:** Keep internal Rust wire codecs in Rust `proptest` (`fathomdb-engine` / `fathomdb-cli`); add Python `@given` tests only for any Python SDK surface additions (`Engine.backup` / `Engine.compact` if exposed) or CLI boundary wrappers.

---

## 5. `fathomdb-quality-testing-roadmap.md` Applicability to `0.8.34`

- **Applies to `0.8.34` (extending `dev/plans/0.8.34/plan.md:25-33`):**
  1. *Anomaly testing (first/persistent failures + real DB reopen):* Per-step mid-migration fault hooks + `vec0` reopen health (`SM-AC-05`), QEMU/KVM `dm-flakey` mid-`fathomdb migrate` cut-point (`synchronous = FULL`), `ENOSPC` / post-truncate disk precheck refusal (`SM-AC-04`), lock contention & `SR-005` symlink/reparse `.lock` refusal (`PR-06`), and `VACUUM INTO` / `incremental_vacuum` interruption recovery (`PR-03`/`PR-05`).
  2. *Resource-leak & bounded-memory checks:* Long-lived personal-agent open/write/search/close/`release_models()` FD/thread/lock leak checks (`slice50_logical_export_and_rebuild.rs:858-1042`); streaming `fathomdb export`/`import` `<= 16 MiB` RSS bound (`PR-01`) and streaming `safe-export` SHA-256 (`PR-03`); WAL/freelist bounds under `PR-05` `incremental_vacuum(N)` churn.
  3. *Boundary-value & property/fuzz smoke:* `proptest` + extended `fuzz_wire_codecs` / `fuzz_export_and_open_recovery` coverage for `logical-export/v2`, `MEAN_VEC_PIN_THRESHOLD (256)` / 45-probe verification, `data-plane-integrity` resumable cursor, and `StepMetadata`/`ENGINE_STEPS` contiguity.
  4. *Reference-route / disabled-optimization equivalence:* Migrated `v37/v38/v39 -> current` DDL + state vs. fresh bootstrap (`SM-AC-02`); chunked resumable `data-plane-integrity` vs. `--unbounded` reference (`PR-04`); `MigrationVisibilityCoalesceGuard` parity vs. uncoalesced triggers.
  5. *Branch/mutation & packaging verification:* Targeted branch/mutation checks on migration preflight/rollback, `v2` erasure/closure gates, and `check-integrity` corruption oracle; actual `fathomdb-cli` wheel execution in `PATH`-stripped venv in `ci.yml` + `release.yml` (`SM-AC-14`) and CI supply-chain/license audits (`PR-07`).
- **Deferred beyond `0.8.34`:**
  1. `PR-03` Phase B / `PR-08` cross-process read-only coexistence + live CLI `safe-export` + Litestream WAL-shipping tests (`0.8.37`).
  2. `PR-09` real loopback/tmpfs `ENOSPC` fault sweeps and `0.9.x` multi-fault compound recovery campaigns (`Roadmap` line 71).
  3. `PR-11` 100k–500k vector scaling campaign, `PR-14` observability/tracing/SDK polish, `PR-15` embedder model/dimension swaps, `PR-19/20` encryption & multi-tenancy, and `2.x` ANN backend qualification (`Roadmap` line 73).
  4. Whole-workspace 100% MC/DC, all-allocation OOM sweeps, and general SQLite B-tree fuzzing (`Roadmap` lines 58-63).

---

## 6. Proposals for Slice 9 Triage

- **S5-P1:** Close all `SM-AC-01..15` migration verification gaps (`open.rs:1035` `.lock` cleanup on refusal; `phase = 'queued'` preservation vs `slice50_migrate_37_to_38.rs:177`; `count_edge_endpoint_preflight` parity; `MigrationChainRunner` single-backup + `--plan`/`--allow-current`/`--restore`; hardened PRAGMAs + per-step rollback + `vector_default` reopen check; `golden-0.8.32-schema39.sqlite` + `CANARY_ERASED_PII` raw-byte check; Stage 7 exit `65` test; Rust-backed `scripts/agent-lint-migrations.sh` retiring the 11 stale `.sql` files; `PATH`-stripped `fathomdb-cli` wheel execution in `ci.yml` and `release.yml`).
  - **Understood:** H · **Risk:** H · **Effort:** L · **Recommendation:** `include`
- **S5-P2:** Implement `PR-04` verification & clean up `check-integrity`: implement or remove `--quick`/`--round-trip` no-op flags across CLI/engine/interface (`fathomdb-cli/src/lib.rs`, `operator.rs`, `parser.rs`, `dev/interfaces/cli.md`), add a deterministic real product-table/index data-page corruption test asserting exit `65` (`E_CORRUPT_INTEGRITY_CHECK`) beyond synthetic `slice55_witness`, retire the 7 `#[ignore]` placeholders in `fathomdb-cli/tests/recovery_cli.rs:552-601`, and test >15k-row multi-step resumable + `--unbounded` `data-plane-integrity` parity.
  - **Understood:** H · **Risk:** M · **Effort:** M · **Recommendation:** `include`
- **S5-P3:** Extend `AC32-DMFLAKEY` (`scripts/run-dmflakey-campaign.sh`, `fathomdb-dmflakey-harness.rs`) with mid-`fathomdb migrate` power-loss cut-point cases under `PRAGMA synchronous = FULL` (pre-seeded golden DB + backup dir on `/mnt/flakey`, subprocess oracle events + deterministic cut hook, pre-open `user_version` dual-outcome verification, resume + `CANARY_ERASED_PII` raw-byte scan).
  - **Understood:** H · **Risk:** M · **Effort:** M · **Recommendation:** `include`
- **S5-P4:** Add mandatory `proptest` suites and fuzz-target updates (`fuzz/fuzz_targets/{fuzz_wire_codecs,fuzz_export_and_open_recovery}.rs`) for `fathomdb.logical-export/v2` streaming manifest/NDJSON codecs + stateful DB round-trip (`SM-AC-12`/`SM-AC-13`/`PR-01`) and `doctor data-plane-integrity` resumable cursor codec + chunked-vs-unbounded equivalence (`PR-04`).
  - **Understood:** H · **Risk:** M · **Effort:** M · **Recommendation:** `include`
- **S5-P5:** Add concurrency, reclamation, and lock-security tests for `PR-03` Phase A (Probe 6A: `Engine::backup` via `VACUUM INTO` on pooled reader under write/projection/erasure load + `64 KiB` streaming SHA-256 + `verify-export`), `PR-05` (Probe 5B: `auto_vacuum = INCREMENTAL` + `Engine::compact` churn shrink under readers + GDPR raw-byte canary), and `PR-06` (`SR-005` symlink/reparse `.lock` refusal in `open.rs` & `data_plane.rs`).
  - **Understood:** H · **Risk:** M · **Effort:** M · **Recommendation:** `include`
- **S5-P6:** Wire `PR-07` supply-chain and license audit gates (`cargo deny check`, `cargo audit`, `pip-audit`, `npm audit --audit-level=high`) into `.github/workflows/ci.yml` and local tooling setup.
  - **Understood:** H · **Risk:** L · **Effort:** S · **Recommendation:** `include`
- **S5-P7:** Defer `PR-03` Phase B / `PR-08` out-of-process live CLI `safe-export` + Litestream long-lived reader testing (`0.8.37`), `PR-09` loopback/tmpfs `ENOSPC` sweeps, `PR-11` 100k–500k vector scale campaign, and `2.x` ANN qualification out of `0.8.34`.
  - **Understood:** H · **Risk:** L · **Effort:** S · **Recommendation:** `postpone`
