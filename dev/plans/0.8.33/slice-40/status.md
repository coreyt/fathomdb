---
title: FathomDB 0.8.33 Slice 40 Status — Scripts Detox & Verify Optimization
status: COMPLETE
target_release: 0.8.33
slice: 40
date: 2026-11-29
---

# Slice 40 Status · Scripts Detox, Suite Consolidation & Verify Optimization

**Status:** `COMPLETE` (landed on `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33`, zero version bump, zero tag/publish).

---

## 1. Delivered Scope & Metrics

- **Dead script & helper detox (`AC40-01`):**
  - Retired **`41`** dead files under `scripts/` (`40` non-test + `test_verify_slice90_python_wheel.py`) plus superseded `dev/DOC-INDEX.md`, while preserving live `closed_release_state.py`, `graph_cell_adapter.py`, `slice90-node-installed-qualification.sh`, `slice65_managed_connection_owners.py`, `test_seat_path_guard.sh`, `run_slice71b.py`, `run-slice80-*.sh`, `sbom-survey/`, `vec1bench/`, and `worktree-consolidator.py`.
  - Relocated `dev/tools/slice80_{read,ac072}_acceptance.py` -> `scripts/perf-experiments/` and `dev/tools/slice50_orin_profile.py` + `scripts/slice130_soak.py` -> `tests/experiments/slice70_qualification/` (`0` `dev/tools/slice*` files remain; `32/32` experiment `pytest` tests green in `0.64 s`).
  - Synchronized `scripts/shellcheck-sc2312-ratchet.txt` (shrink-only) and trimmed stale comments (`agent-state-paths.sh`, `check-transcript-hygiene.sh`, `context-clarity.sh`, `memory-clarity.sh`, `.claude/hooks/sealed-worktree-guard.sh`).
  - `check-dev-hygiene.sh`: **`373`** tracked `dev/` files (`7.41 MiB`, `0` banned dirs/dumps).
- **Suite consolidation & 100% reachability (`AC40-02`):**
  - Added fail-closed `scripts/lib/run-script-batch.sh` (`bash`, `python3` `__main__`-guarded, `--pytest` fail-closed, `--mode-script`).
  - Consolidated unpinned micro-suites in `scripts/agent-test.sh` into **`64`** registered suites (`50` fast, `14` heavy) while preserving all pinned standalone lines and `# Python`..`# ledgerwatch` markers, moved the `3` always-skipped live controls to `scripts/run-slice30-live-controls.sh`, and wired all **`26`** CI-runnable unwired tests + `test_rust_source_lex.py` + `4` sibling `.py` suites directly (replacing `rg` with `grep` in `test_slice80_*` and fixing dynamic negative-control paths for `test_slice31_retired_cudarc_references.sh`).
  - Hardened `scripts/check-agent-test-tier-totality.sh` (`--repo-root`) with strict `-s scripts/tests` glob scoping, zero heuristic child-file scanning, and `2` `LOCAL-ONLY` allowlist entries (`test_check_design_refs.sh` [`G1-01`] and bare-metal `test_slice80_collector_readiness.sh`): **`189/191`** tracked `scripts/tests/test_*` directly reachable, verified with unwired `.sh`/`.py` + spoofed-echo mutation arms in `test_agent_test_tiers.sh`.
- **Wall-clock optimizations & parallel `fast` pool (`AC40-03`, `AC40-04`, `AC40-05`):**
  - `scripts/test-rust-workspace.sh`: parallel `cargo test --workspace --quiet --no-run` precedes serial `--jobs 1 -- --test-threads=1` (`test_rust_workspace_gate.sh` & `test_ci_rust_workspace_gate.sh` PASS).
  - `scripts/tests/rust_source_lex.py` + `test_rust_source_lex.py`: `O(N)` raw-string scanning (`0.085 s`, `4` tests).
  - `scripts/tests/test_windows_wal_attribution_ci_job.sh` -> single-process `scripts/tests/windows_wal_attribution_ci_job.py` + `@lru_cache` per-file scanning in `slice65_managed_connection_owners.py`: **`186.7 s -> 1.62 s`** (`345 passed, 0 failed`, verified exact `345/345` `PASS`-line parity; `test_windows_wal_diagnosis_ci_job.sh` `0.21 s`).
  - `scripts/agent-lint-shell.sh`: self-contained 16-shard parallel single-pass `shellcheck --enable=check-extra-masked-returns --format=json1` + inline Python early-consumer scanner: **`63 s -> 3.23 s`**.
  - `scripts/repo-prune/bin/{context,memory}-clarity.sh` + `test_md_generators.sh`: inline byte-sum + isolated temp-dir fixture (zero live `dev/target`/`scripts/target` writes, `mktemp`): **`52 s -> 0.77 s`**.
  - `scripts/test-slice30-m-{cli,control}.sh` + `tests/slice30-measurements/m_native_tests.py` + `#[cfg(test)]` `Config::default()` timeout lock in `src/rust/crates/fathomdb-mcp/src/config.rs`: **`~210 s -> 32.4 s`** (`24/24` tests PASS).
  - `scripts/lib/agent-suite-run.sh` (`scripts/lib/agent-output.sh` untouched): bounded `AGENT_FAST_JOBS=8` parallel `fast` worker pool with registration-ordered parent replay and single redacted `AGENT_CI_LIVE=1` first-failure emission (`test_agent_test_collect_all.sh` Arm G + `test_ci_verify_observability.sh` PASS).
  - Isolated `scripts/tests/test_set_version.sh` and `scripts/tests/test_verify_release_gates.sh` into throwaway `mktemp -d` fixtures so parallel `fast` workers never race on live manifests or `.git/refs/tags`.
  - `scripts/agent-typecheck.sh`: scoped `-Dwarnings` target dir to gitignored `target/typecheck-warnings` (warm `typecheck-rust-engine-*` drops to **`< 0.33 s`** each; `git status` stays clean).
  - `scripts/agent-security.sh` & `scripts/agent-verify.sh`: deduplicated `AC-038` ONLY on `--tier=all` via `AGENT_SECURITY_SKIP_FTS5=1` (remains active on `--tier=fast` and standalone `agent-security.sh`).
  - `scripts/bootstrap.sh`: dropped duplicate `.venv/bin/pyright -p src/python`.
  - `.github/workflows/ci.yml`: added pinned `actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9` entries for live tools per job (`gitleaks` on `gitleaks`+`verify-fast`; `actionlint`+`shellcheck` on `verify-fast`+`verify`; `lychee` on `verify-fast` only; `setup-node` count untouched).
  - Fixed `scripts/tests/module_boundary_gate_qualification.py` workspace fixture copies (`src/inspector`, `src/conformance`, `dev/vector-bench-corpora`) + shared `target/boundary-qualification` cache (`49/49` cases PASS).
  - Regenerated `docs/generated/contributor-map.md` (`generate-public-docs.py --check` PASS).

---

## 2. Verification & Review Receipts

| Check | Result | Timing / Evidence |
| --- | --- | --- |
| Unconfined `AGENT_VERBOSE=1 bash scripts/agent-verify.sh --tier=fast` | **PASS** | **`2m 39.3s`** (`50/50` fast suites, `0` failed, `0` skipped, `0` excluded; `lint-shell: 3.2 s`, `typecheck-rust-engine-*: 0.30–0.32 s`, `agent-security: 0` violations w/ `AC-038` active) |
| Standalone `STRICT=1 AC037_LIVE_OPTIONAL=1 bash scripts/agent-security.sh` | **PASS** | `17.7 s`, `0` violations / `0` blockers / `0` downgrades (`AC-038` `2/2` passed) |
| Heavy tier suites (`test-rust`, `test-check-low-core-concurrency`, `test-slice140-test-seam-boundary`, `test-module-boundary-gate-qualification`, `test-heavy-engine-slice-suites`, `test-heavy-sdk-slice-suites`, `test-slice30-{g,m}-cli`, `test-slice30-g-feature-boundary`, `test-ts`, `test-napi-build-hermetic-executable`, `test-tegra-node-early-cuinit`) | **PASS** | All `12` non-clean-tree heavy suites passed in full `agent-verify.sh` baseline (`test-rust: 21m 09s`, scheduled for Slice `50` `G1-06` grouping; `test-python` + `test-python-native-receipt` verified on clean committed Slice `40` tree) |
| `cargo test -p fathomdb-mcp --lib config::` | **PASS** | `1 passed, 0 failed` (`0.00 s`) |
| `.venv/bin/pytest -q tests/experiments/test_perf_gauntlet_cells.py tests/experiments/test_slice70_*.py` | **PASS** | `32 passed` (`0.64 s`) |
| `bash scripts/tests/test_windows_wal_attribution_ci_job.sh` | **PASS** | `1.62 s` standalone (`345 passed, 0 failed`, exact `345/345` oracle parity) |
| `actionlint .github/workflows/ci.yml` + `test_actionlint_fixture.sh` + `test_ci_long_job_efficiency.sh` + `test_ci_proportional_routing.py` + `test_runtime_release_alignment.sh` | **PASS** | All green (`31/31` long-job efficiency) |
| `./scripts/agent-lint-md.sh` + `./scripts/agent-lint-docs.sh` + `scripts/check-dev-hygiene.sh` + `generate-public-docs.py --check` | **PASS** | `0` issues |
| Independent `ROLE_REVIEWER` (`TIER_DEEP`, `Model: pro`) Plan Review (`bf2ba6f8`) | **`APPROVE`** | `3 P0`, `7 P1`, `4 P2` resolved before execution |
| Independent `ROLE_REVIEWER` (`TIER_DEEP`, `Model: pro`) Diff Review (`79050ed8`) | **`APPROVE`** | `1 P0`, `2 P1`, `4 P2` resolved and independently re-verified |

---

## 3. Next Step

Proceed directly to **Slice 50 (`RUST-TEST-BINARY-GROUPING`, `G1-06`)** per `dev/plans/0.8.33/slice-50/plan.md`.
