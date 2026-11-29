---
title: FathomDB 0.8.33 Slice 20 Status — Internal Sediment Detox, Validator Decoupling & ONNX Upgrade
status: COMPLETE
target_release: 0.8.33
slice: 20
date: 2026-11-29
---

# Slice 20 Status · `DEV-SEDIMENT-DETOX` (`0.8.33`)

> **Branch / Worktree:** `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33` (internal-only, non-deployed).
> **Independent Diff Review (`TIER_DEEP`):** `VERDICT: APPROVE` (`0` open `P1`, `0` open `P2` after `FIX-1`).

## Summary of Changes

1. **Pre-prune decouplings & fixture relocations (Phase 20.1):**
   - Moved `scripts/check-module-boundaries.sh` `TARGET_DIR` to `$REPO_ROOT/target/module-boundary-gate` and updated `test_module_boundary_gate.sh`, `module_boundary_gate_qualification.py`, and `test_gate_diagnostics_0832.sh`.
   - Relocated active `dev/experiments/` inputs to `tests/slice30-measurements/`, `tests/experiments/slice70_qualification/`, `tests/slice100-checkpoint/`, and `tests/agent-remeasure/` (updating `14` `parents[3] -> parents[2]` files and all internal callers); removed `[[example]] name = "slice70_stress_compare"` from `src/rust/crates/fathomdb-engine/Cargo.toml`.
   - Relocated active `dev/plans/` & transcript fixtures to `src/python/tests/fixtures/`, `scripts/tests/fixtures/`, `tests/fixtures/slice72-ce/`, and `tests/fixtures/` (including `ASH-Phase2-20260728T034657Z.log` and `0.8.14-slice-10-fix1-review-20260704T011100Z.log`, keeping `scripts/` clean of historical transcripts for `test_check_governed_surface_pin.sh`).
   - Copied `0.8.27-TEGRA-PAGES-PUBLICATION.md` to `scripts/release/0.8.27-tegra-pages-publication.md` and decoupled `test_tegra_publication_operator_path.sh`, `test_slice70_embedding_docs_contract.sh`, `test_check_architecture_authority.sh`, and `scripts/repo-prune/bin/context-clarity.sh`.
   - Deleted dead `src/rust/crates/fathomdb-tc5-benchmark/src/bin/scope_schema_experiment.rs` (`3,989` LOC) and retired `src/python/uv.lock` (`161 KiB`), updating `test_pyright_pin_consistency.sh` and `scripts/sbom-survey/{tiers.toml,tests/test_discovery.py}` (including classifying `src/inspector/` as `shipped`).

2. **`check-design-refs.sh` refactor (`G1-01`) & historical script retirement (Phase 20.2):**
   - Refactored `scripts/check-design-refs.sh` to drop `scripts/commission-manifest.sh`, inline `DESIGN_ROOTS` and TC-100 whole-token boundary matching, preserve the `Arm 11` zero-`"status"` invariant, and handle active-release scoping in both normal sweeps (`scripts/release-current.py`) and `--staged-only` `$SNAPSHOT` mode without `.git/index`. Updated `scripts/tests/test_check_design_refs.sh` (`32/32` arms PASS) and fixture `release-state-9.9.9-design-refs.json`.
   - Retired `261` historical scripts/tests (preserving `scripts/slice130_soak.py` until Slice 40 retires it alongside `dev/tools/slice50_orin_profile.py`, plus `slice65_managed_connection_owners.py`, `test_slice130_build_modes.sh`, `test_tegra_pool_implied_by_cuda_features.sh`, and `dev/tools/surface_comparator.py`). Updated `scripts/agent-test.sh` (`190` labels: `169` fast, `21` heavy), `scripts/agent-lint-md.sh`, `.github/workflows/ci.yml`, `scripts/security/{gitleaks-current.toml,check-gitleaks-current-config.py}`, and shellcheck/early-consumer ratchets.

3. **Tracked `dev/` pruning & design consolidation (Phase 20.3):**
   - Pruned tracked `dev/` from **`11,537` files** to **`368` files** (`~7.96 MiB`, `<= 370` target, `+31` headroom under `< 400` for Slices `30–60`).
   - Folded `4` narrow `maintained` `dev/design/` docs into their owners (`retrieval-result-limits -> retrieval`, `nested-source-projections -> projections`, `perf-regression-detection -> perf-gates`, `temporary-serial-rust-workspace-release-gate -> release`), retaining `dev/design/recovery-0.8.25.md` (`25 <= 25` maintained docs), updating `current-owner-authority.json`, `document-lifecycle.json`, `dev/design/README.md`, and ratcheting `LEGACY_BUDGET=10` in `scripts/lint-design-status.sh`.
   - Renamed `dev/hygeine-roadmap.md` -> `dev/hygiene-roadmap.md`, repaired `181` inbound links across `32` files (`lychee --offline`: `0` errors), updated `AGENTS.md`, and added SHA-256-pinned `experiments/configs/scale-01/slice95-release-fidelity-postrun.md` and frozen closed master plans to `lychee.toml` `exclude_path`.

4. **ONNX Dependabot upgrade (`G1-05`) & `#77` dismissal (Phase 20.4):**
   - Upgraded `dev/tools/onnx/export-requirements.txt` to `41` single-line SHA-256 hash-pinned CPython 3.12 CPU wheels (`torch==2.15.0+cpu`, `transformers==5.24.1`, `filelock==4.3.2`, `setuptools==84.2.1`, `onnx==1.23.2`, `numpy==2.5.5`), updated `dev/tools/onnx/export_bge_small_onnx.py` (`dtype=torch.float32`, `attn_implementation="eager"`, `dynamo=False`), `dev/tools/onnx/README.md`, `scripts/lib/feature_complete.py` (`ONNX_MODEL_SHA256 = "4346fadab58746974cd43c20e3dca57ca69be69a3b8d5e69ea35185c5189feda"`), and `scripts/sbom-survey/tests/test_exporter.py`.
   - Qualified offline `--verify` export from pinned HF cache `5c38ec7c405ec4b44b94cc5a9bb96e735b38267a`: byte-identical 2-run SHA-256 (`133,077,858` bytes); `ort_bge_embeds_384` + `candle_onnx_equivalence` PASS (`0` / `17,280` sign flips, cosine `1.000000000`, `max_abs_delta = 2.09e-7`).
   - Dismissed Dependabot `#77` (`katex`, low dev-only) on `fathomadb/fathomdb` via `gh api` (`state: dismissed`, `dismissed_reason: tolerable_risk`).

5. **Permanent `dev/` hygiene guard & generated docs (Phase 20.5):**
   - Implemented TDD-verified `scripts/check-dev-hygiene.sh` (`scripts/tests/test_check_dev_hygiene.sh`: `31 passed, 0 failed`), SC2312/early-consumer clean, supporting `--root <dir> --untracked-only` dry-run without false-failing on preserved `dev/research/eu-0/` or `dev/notes/production-readiness/`.
   - Wired into `scripts/agent-lint.sh`, `scripts/agent-test.sh` (`fast`), and always-on CI job `dev-hygiene` in `.github/workflows/ci.yml` (`setup-node` count unchanged at `6`), and regenerated `docs/generated/contributor-map.md`.

## Acceptance Verification

| Criterion | Status | Evidence |
| --- | --- | --- |
| `S20-AC-01` | PASS | `check-design-refs.sh` (normal & `--staged-only`) exit `0`; `test_check_design_refs.sh` `32/32` PASS; `0` `commission-manifest` or `"status"` tokens |
| `S20-AC-02` | PASS | `test_slice70_embedding_docs_contract.sh`, `test_tegra_publication_operator_path.sh`, `test_md_generators.sh`, `test_shell_pipefail_guards.sh`, `test_windows_wal_attribution_ci_job.sh`, `test_perf_gauntlet_adapters.py` all PASS |
| `S20-AC-03` | PASS | `368` tracked `dev/` files (`<= 370`), `~7.96 MiB` (`< 10 MiB`); `check-public-doc-truth.py`, `check-release-state-views.sh`, `check-c1-conformance.sh`, `check-ledgers.sh`, `check-track-runner.sh`, `measurement_classification` all PASS |
| `S20-AC-04` | PASS | `25` maintained design docs (`recovery-0.8.25.md` kept); `check-design-lifecycle.py`, `lint-design-status.sh` (`LEGACY_BUDGET=10`), `check-agents-md-paths.py`, `lychee --offline` (`0` errors) PASS |
| `S20-AC-05` | PASS | `TARGET_DIR="$REPO_ROOT/target/module-boundary-gate"`; `dev/tools/module-boundary-gate/target` absent; `test_module_boundary_gate.sh`, `test_gate_diagnostics_0832.sh` PASS |
| `S20-AC-06` | PASS | `0` tracked files under `dev/experiments/`; `test_slice70_{owned_snapshot,completion}.py` (`8/8`), `tests/slice30-measurements` (`390/390`), `test-slice30-{g,m}-cli.sh`, `cargo check --workspace --all-targets --locked`, and `7` targeted Rust fixture suites PASS (`scripts/slice130_soak.py` retained until Slice 40 alongside `dev/tools/slice50_orin_profile.py`) |
| `S20-AC-07` | PASS | `41` hash-pinned CPython 3.12 wheels; byte-identical `--verify` SHA-256 `4346fada...`; `ort_bge_embeds_384` + `candle_onnx_equivalence` PASS (`0/17,280` sign flips); `test_test_targets.py` & `sbom-survey` (`37/37`) PASS; `#77` dismissed |
| `S20-AC-08` | PASS | `src/python/uv.lock` deleted; `test_pyright_pin_consistency.sh` & `sbom-survey` `test_discovery.py` / `test_tiering.py` PASS |
| `S20-AC-09` | PASS | `check-dev-hygiene.sh` (`31/31` test arms + clean `--untracked-only` on `/home/coreyt/projects/fathomdb`), full `./scripts/agent-lint.sh` exit `0`, all `169/169` fast-tier suites PASS, `docs/generated/contributor-map.md` current |

## Hard Release Boundaries Confirmed

- Zero Axis-W version bump (remains `0.8.32`), zero Schema 39 / public API / runtime behavior changes, zero `Cargo.lock` or `package.json` shipping changes, zero tag/publish actions.
