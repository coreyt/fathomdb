---
title: FathomDB 0.8.34 Slice 50 Plan — Qualification Matrix, dm-flakey, Wheel Smoke & Exit/Combine Recipes
status: DRAFT
target_release: 0.8.34
slice: 50
date: 2026-11-30
---

# Slice 50 Plan — Qualification Matrix, `dm-flakey`, Wheel Smoke (`SM-AC-14`) & Exit/Combine Recipes (`DRAFT`)

## 1. Goals & Non-Goals

### Goals

1. **QEMU/KVM `dm-flakey` mid-`fathomdb migrate` power-loss cut-point (`SM-AC-05`, `PR-02`):**
   - Extend `src/rust/crates/fathomdb-tc5-benchmark/src/bin/fathomdb-dmflakey-harness.rs` and `scripts/run-dmflakey-campaign.sh` (`ALL_CASES`, `run_self_test`) with `Scenario::MigrateCut` under `PRAGMA synchronous = FULL`, placing both the pre-target golden DB and `--backup-dir` on `/mnt/flakey`, emitting deterministic stage markers to `/dev/virtio-ports/oracle.0`, and running a dual-outcome pre-`Engine::open` post-reboot verifier (clean rollback + `vector_default` health + clean resume OR clean atomic completion + `0` raw-byte `CANARY_ERASED_PII`).
2. **Packaged `fathomdb-cli` wheel golden-matrix smoke in CI & Release (`SM-AC-14`):**
   - Add shared smoke scripts (`scripts/release/smoke/smoke-cli-wheel-migrate.sh` and `.ps1`) that install the built `fathomdb-cli` wheel (`src/python-cli`) into a `PATH`-stripped venv (zero `cargo`) and run `fathomdb migrate` against `golden-0.8.30-schema37.sqlite`, `golden-0.8.31-schema38.sqlite`, and `golden-0.8.32-schema39.sqlite` + `SCHEMA_VERSION + 1` refusal.
   - Wire into `.github/workflows/release.yml` (`build-python-cli`, all 5 native runners) and `.github/workflows/ci.yml` (`native-artifact-runtime-validation` / dedicated job — NOT `verify`/`verify-fast` to protect 60m/45m budgets), and update `ci.yml` `paths-filter` to route `src/python-cli/**`, `src/python-mcp/**`, and `dev/fixtures/golden-*.sqlite` (updating `test_ci_proportional_routing.py` & `check-release-contract-truth.py` in lockstep).
3. **Tested Postgres + `pgvector` exit & multi-DB combine recipes (`R34-04`):**
   - Author and CI-test Postgres + `pgvector` exit and multi-database combine workflows in `docs/operations/postgres-exit-and-combine.md` (covering explicit conflict policies for `logical_id`/`source_id`/`scope` and erasure-resurrection blocking on top of `fathomdb.logical-export/v2`).
4. **Personal-agent kits (`HITL-2`):** Explicitly decoupled out of `0.8.34` per owner ruling `HITL-2` (deferred to follow-on release).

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
   - Execute the Postgres exit (NDJSON schema/SQL transform) and multi-DB combine recipe tests against real FathomDB stores.
