---
title: FathomDB 0.8.34 Slice 50 Plan — Qualification Matrix, dm-flakey, Wheel Smoke & Exit/Combine Recipes
status: DRAFT
target_release: 0.8.34
slice: 50
date: 2026-12-01
---

# Slice 50 Plan — Qualification Matrix, `dm-flakey`, Wheel Smoke (`SM-AC-14`) & Exit/Combine Recipes (`DRAFT`)

## 1. Goals & Non-Goals

### Goals

1. **QEMU/KVM `dm-flakey` mid-`fathomdb migrate` power-loss cut-point (`SM-AC-05`, `PR-02`):**
   - Extend `src/rust/crates/fathomdb-tc5-benchmark/src/bin/fathomdb-dmflakey-harness.rs` and `scripts/run-dmflakey-campaign.sh` (`ALL_CASES`, `run_self_test`) with `Scenario::MigrateCut` under `PRAGMA synchronous = FULL`, placing both the pre-target golden DB and `--backup-dir` on `/mnt/flakey`, emitting deterministic stage markers to `/dev/virtio-ports/oracle.0`, and running a dual-outcome pre-`Engine::open` post-reboot verifier (clean rollback + `vector_default` health + clean resume OR clean atomic completion + `PRAGMA foreign_key_check` + 64-hex visibility nonces + `audit_schema_39_sqlite_master` + `BUILTIN_NON_VISIBILITY_TRIGGERS` + `0` raw-byte `CANARY_ERASED_PII`).
2. **Packaged `fathomdb-cli` wheel golden-matrix smoke in CI & Release (`SM-AC-14`):**
   - Add shared smoke scripts (`scripts/release/smoke/smoke-cli-wheel-migrate.sh` and `.ps1`) that install the built `fathomdb-cli` wheel (`src/python-cli`) into a `PATH`-stripped venv (zero `cargo`) and verify end-to-end:
     - `fathomdb migrate` (`--plan`, `--backup-dir`, `--allow-current`, `--restore` round-trip, corrupt-backup-with-valid-`.sha256` refusal leaving live DB untouched) across `golden-0.8.30-schema37.sqlite`, `golden-0.8.31-schema38.sqlite`, and `golden-0.8.32-schema39.sqlite`;
     - `SCHEMA_VERSION + 1` (`41`) refusal exiting `70` with exact byte-identical `.sqlite` and **zero** leaked `.lock` files (`PR-06`);
     - `fathomdb doctor migration-history --json` (asserting exact JSON keys `verb == "migration-history"` and `entries` `[38, 39, 40]` on `v37 -> 40`), `doctor check-integrity --full`, `doctor data-plane-integrity --resume` (multi-step `--max-work 1` cursor covering canonical default scope `''` + non-empty scopes) + `--unbounded`, `doctor compact`, `doctor verify-export` (clean exit `0` + 1-byte tamper exit `65`), and `fathomdb export` -> `fathomdb import` (`v2`, both directory and `.tar` modes, plus pre-existing `<out>.part` preservation on export refusal).
   - Wire into `.github/workflows/release.yml` (`build-python-cli`, all 5 native runners) and `.github/workflows/ci.yml` (`native-artifact-runtime-validation` / dedicated job — NOT `verify`/`verify-fast` to protect 60m/45m budgets), and update `ci.yml` `paths-filter` to route `src/python-cli/**`, `src/python-mcp/**`, and `dev/fixtures/golden-*.sqlite` (updating `test_ci_proportional_routing.py` & `check-release-contract-truth.py` in lockstep).
3. **Tested Postgres + `pgvector` exit & multi-DB combine recipes (`R34-04`):**
   - Author and CI-test Postgres + `pgvector` exit and multi-database combine workflows in `docs/operations/postgres-exit-and-combine.md` (streaming NDJSON line-by-line without buffering full tables into Python RAM, covering explicit conflict policies for `logical_id`/`source_id`/`scope`, `operational_mutations.id` re-indexing, `physical_erasure_policy` compatibility, manifest SHA-256 verification, erasure-resurrection blocking via completed `_fathomdb_dependency_closures`, and `fathomdb-inspector` + `doctor check-integrity --full` verification on the combined store).
4. **Slice 40 Carry-Forward Qualification Closures (TS Runtime + Scale Probes):**
   - **TypeScript full build & runtime gate:** Provision `src/ts/node_modules` and run `tsc --noEmit`, `npm run build`, and `npm test` (`slice40-day2-ops.test.ts` + `sdk-surface-parity.test.ts`), closing the Slice 40 TS runtime deferral before Slice 60 publication.
   - **Scale Probe 5B & Probe 6A qualification:** Expand Probe 5B (`compact` under concurrent readers) to `50k` rows asserting `pages_reclaimed > 0`, measurable file-size shrinkage, zero blocked readers, and `PRAGMA secure_delete = ON`; expand Probe 6A (`backup` under concurrent writes, vector projection-worker commits, `erase_source`, and `drain`) asserting `fathomdb-inspector` admission and `doctor verify-export` clean pass.
   - **Real-data precondition discipline:** Every qualification/smoke/recipe test must assert non-empty preconditions (e.g., `vector_default` row counts > 0, non-empty WAL when testing WAL coverage, injected-defect parity between `--resume` and `--unbounded`, never tautological zero-row passes).
5. **Personal-agent kits (`HITL-2`):** Explicitly decoupled out of `0.8.34` per owner ruling `HITL-2` (deferred to follow-on release).

### Non-Goals

- Public docs version flip (`0.8.32 -> 0.8.34`) and final release publication (Slice 60).

## 2. Dependencies & Sequencing

- **Depends on:** Slices 30 (`fathomdb export`/`import` `v2`) and 40 (Day-2 Ops).
- **Unblocks:** Slice 60 (final qualification & publication).

## 3. TDD Implementation & Proportional Verification Plan

1. **RED -> GREEN:**
   - Run `scripts/run-dmflakey-campaign.sh --self-test` and execute the `migrate_*` `dm-flakey` cases locally on KVM (`windchill3`).
   - Build `src/python-cli` wheel with `maturin build --locked` and run `scripts/release/smoke/smoke-cli-wheel-migrate.sh` in a `PATH`-stripped venv locally.
   - Run `actionlint .github/workflows/ci.yml .github/workflows/release.yml` + `python3 scripts/check-release-contract-truth.py` + `pytest scripts/tests/test_ci_proportional_routing.py`.
   - Execute the Postgres exit (NDJSON schema/SQL transform) and multi-DB combine recipe tests (including negative tests for conflict refusal, mismatched `physical_erasure_policy`, and completed-closure resurrection blocking) against real FathomDB stores.
   - Provision `src/ts/node_modules` (if absent) and run `cd src/ts && npx tsc --noEmit && npm run build && npm test` (`slice40-day2-ops.test.ts` + `sdk-surface-parity.test.ts`).
   - Run the expanded `50k`-row Probe 5B and concurrent vector projection-worker Probe 6A qualification tests.
   - `./scripts/agent-lint-md.sh` and `./scripts/agent-lint-docs.sh` (for `docs/operations/postgres-exit-and-combine.md`).
