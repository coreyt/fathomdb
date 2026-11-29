---
title: FathomDB 0.8.33 Slice 0 — Environment, Infrastructure & Baseline Scaffold
status: COMPLETE
target_release: 0.8.33
date: 2026-11-28
---

# Slice 0 · Environment, Infrastructure & Baseline Scaffold (`0.8.33`)

## Release Parameters

- **Project:** FathomDB (`fathomadb/fathomdb`)
- **Release posture:** Internal-only, non-deployed repository and workstation hygiene release (Axis-W remains `0.8.32`, no `v0.8.33` tag, no external publish, no product API or Schema 39 changes)
- **Base commit (`origin/main`):** `aa16bb6b0` (`fix(scripts): resolve SC2312 masked command substitutions in retro scripts`)
- **Development branch:** `dev/0.8.33` (`HEAD` at `f38f33493`)
- **Development worktree:** `/mnt/data/worktrees/release-0.8.33`
- **Primary checkout (untouched):** `/home/coreyt/projects/fathomdb` (`main` at `aa16bb6b0`)
- **Durable plan directory:** `dev/plans/0.8.33/`
- **Active harness + model pairing:** Antigravity + Gemini (`pro` for `TIER_DEEP`/`TIER_ANALYSIS_PLAN`, `inherit` for `TIER_STANDARD`, `flash` for `TIER_FAST`)

## 1. Environment & Toolchains Verified

Checkout-owned Python virtual environment provisioned in `/mnt/data/worktrees/release-0.8.33/.venv` via `bash scripts/setup-python-owned.sh --provision`:

- **Rust toolchain:** `rustc 1.95.0 (59807616e 2026-04-14)`, `cargo 1.95.0 (f2d3ce0bd 2026-03-21)`
- **Python (.venv owned):** `Python 3.12.3`, `fathomdb-0.8.32-cp310-abi3-manylinux_2_39_x86_64.whl` installed (`receipt: .cache/agent/python-native.json`), `pytest 9.2.0`, `hypothesis 6.170.23`, `ruff 0.15.17`, `pyright 1.1.410`, `maturin 1.16.0`
- **Node / npm:** `node v26.8.2`, `npm 12.0.2`
  - Repo-root `node_modules` present (`markdownlint-cli2`, `js-yaml`)
  - `src/ts/node_modules` not yet installed in this worktree (not needed for prework; install only if TS verification requires it in Slice 40/50)
- **Linters & security tools:** `actionlint 1.7.12`, `shellcheck 0.11.0`, `lychee 0.24.2`, `gitleaks` present, `mkdocs 1.6.1` (`/home/coreyt/.local/bin/mkdocs`), `uv 0.11.6`
- **`scripts/release-current.py`:** returns empty output (no active pre-tag `release-state-0.8.33.json` yet, consistent with internal-only hygiene release keeping `0.8.32` published baseline intact)

## 2. Host Disk & Workstation Storage Baseline

| Mount | Size | Used | Avail | Use% | Notes |
| --- | ---: | ---: | ---: | ---: | --- |
| `/` (`/dev/nvme0n1p1`) | 937G | 800G | 90G | **90%** | Root SSD pressure — holds `~/projects/fathomdb` (incl. untracked `4.0G` `dev/research/eu-0`, `838M` `.wake`, `229M` `dev/tools/module-boundary-gate/target`), `~/projects/fathomdb-worktrees/` (`4.2G`), and `~/.codex/worktrees/` |
| `/mnt/data` (`/dev/nvme1n1p2`) | 937G | 270G | 658G | 30% | Data NVMe — holds `/mnt/data/fathomdb` (`4.3G`), `/mnt/data/fathomdb-performance-benchmarking` (`93M`), `/mnt/data/repos/fathomdb-0.8.29-continuation.git` (`282M`), `/mnt/data/worktrees/fathomdb-*` (`~3.4G`), `/mnt/data/worktrees/release-0.8.33` |

### Workstation FathomDB Inventory Summary (Detailed Forensics in Slice 5)

- **Primary checkout (`/home/coreyt/projects/fathomdb`):** `main` at `aa16bb6b0`; untracked/ignored local footprint includes `dev/research/eu-0` (`4.0G`), `.wake` (`838M`), `go/fathom-integrity/.wake` (`36K`), `dev/tools/module-boundary-gate/target` (`229M`), and preserved `dev/notes/production-readiness/` (`224K`, strictly off-limits).
- **`/mnt/data/fathomdb/` (`4.3G`):** `0.8.29-S50-data` (`3.0G`, has `HITL-RULING-seq-393.json`), `cleanup-2026-11-17` (`1.3G`), `0.8.29-release-evidence` (`32M`).
- **`/mnt/data/fathomdb-performance-benchmarking/` (`93M`):** `scale-02`.
- **`/mnt/data/repos/fathomdb-0.8.29-continuation.git` (`282M`):** bare continuation repo backing `fathomdb-0.8.29-s50-data`, `s80-data`, and `s100-data` worktrees.
- **`/mnt/data/worktrees/fathomdb-*` (`~3.4G` excl. golden):** 12 legacy `0.8.29` worktrees/data dirs (including `fathomdb-0.8.29-cudarc-reset-20261114` which is a `cudarc` fork worktree, `fathomdb-0.8.29-g-integration-20261116` ahead=1/dirty=1, `fathomdb-0.8.29-publication-docs-20261117` dirty=1, `s50`/`s80`/`s100` continuation worktrees) + `fathomdb-0.8.32-dmflakey-vm` (`1.2G`).
- **`~/projects/fathomdb-worktrees/` (`4.2G`):** `release-0.8.27-slice-135` (`3.6G`, 851 untracked `2026-10-07`/`10-08` files), `qualification-evidence` (`352M`), `cypher-try-2` (`142M`, 4 staged files), `0.8.27-slice-55-inspection` (`142M`, dirty=2), plus empty/tiny helper dirs and log files.
- **`~/.codex/worktrees/` (FathomDB-owned only):** `comp-01-fts-adapter` (`1.1G`, ahead=10, dirty=6) and `comp01-release-base-draft` (`421M`, dirty=12), plus several `4K` empty stub dirs. All non-FathomDB worktrees (`coral*`, `harvester`, `website`, `dev-029`, etc.) are strictly excluded.
- **Strictly preserved (verified present, untouched):**
  - `/mnt/data/worktrees/fathomdb-0.8.31-golden` (`1.7M`)
  - `/mnt/data/worktrees/fathomdb-0.8.32-golden` (`1.2M`)
  - `/home/coreyt/projects/fathomdb-forks/` (`candle-fathomdb` `48M`, `cudarc` `452M`, `cudarc-baseline` `8.3M`)
  - `/home/coreyt/projects/fathomdb/dev/notes/production-readiness/` (`224K`)
- **`.wake*` locations discovered:**
  1. `/home/coreyt/projects/fathomdb/.wake` (`838M`, contains `events.db`, `decisions.md`, `constraints.md`, `knowledge.md`, `projection.md`, `blocked.md`, `rejected.md`, `stack.json`, `shared/`)
  2. `/home/coreyt/projects/fathomdb/go/fathom-integrity/.wake` (`36K`, contains `events.db`)

## 3. Repository Tracked File & Byte Baseline (`f38f33493`)

Measured directly via `git ls-files` in `/mnt/data/worktrees/release-0.8.33`:

| Path | Tracked Files | Tracked Bytes | Tracked MB | `du -sh` (clean worktree) | Notes |
| --- | ---: | ---: | ---: | ---: | --- |
| `dev/` | **11,521** | 428,043,963 | **408.21 MB** | 389M | Note: primary checkout `dev/` is `4.6G` due to untracked `dev/research/eu-0` (`4.0G`) and `dev/tools/module-boundary-gate/target` (`229M`) |
| `dev/plans/` | 9,997 | 404,596,508 | 385.85 MB | 363M | Dominant tracked sediment pool (`86.8%` of `dev/` files, `94.5%` of `dev/` tracked bytes) |
| `dev/experiments/` | 544 | 8,838,315 | 8.43 MB | 9.8M | Historical experiment dumps |
| `dev/design/` | 243 | 4,082,935 | 3.89 MB | 4.4M | Mix of active subsystem docs and dated slice designs |
| `dev/interfaces/` | 8 | 598,999 | 0.57 MB | 608K | Append-only chronological slice logs |
| `dev/tools/` | 32 | 501,683 | 0.48 MB | 584K | Tracked size is only `480 KB`; `229 MB` in primary checkout is untracked Rust `target/` in `module-boundary-gate` |
| `src/` | 1,359 | 20,235,925 | 19.30 MB | 23M | Core product code |
| `scripts/` | **1,134** | 9,260,442 | **8.83 MB** | 14M | Includes `scripts/tests/` (`690` tracked files, `4.78 MB`) |
| `docs/` | 57 | 544,473 | 0.52 MB | 732K | Public docs (`0.8.32` truth — must stay green) |
| `tests/` | 332 | 1,393,033 | 1.33 MB | 2.3M | Top-level tests |
| `test/` | 5 | 871 | 0.00 MB | 40K | Overlaps with `tests/` |
| `tools/` | 5 | 5,823 | 0.01 MB | 28K | Overlaps with `scripts/` / `dev/tools/` |
| `experiments/` | 686 | 14,761,281 | 14.08 MB | 17M | Overlaps with `dev/experiments/` |
| `data/` | 4 | 4,309 | 0.00 MB | 32K | `data/0.8.26/` |

### Verification & Security Baseline

- **`scripts/agent-test.sh`:** `252` registered suite calls (`225` `fast`, `12` `heavy`, `15` `maybe`). Baseline full `./scripts/agent-verify.sh` runtime from `0.8.32` close: **`43.1 min`**.
- **Open Dependabot alerts on `main`:** **`44`** (fetched via `gh api` for Slice 1 analysis).
- **Hosted CI (`ci.yml`) on `aa16bb6b0`:** Run `46165325046` (`in_progress` at Slice 0 capture, created `2026-11-28T16:28:21Z`); last completed `main` `ci.yml` on `9ac2d56bb` (`46094299119`) was `success`, while `88435cd8a` (`46100194572`) failed (analyzed in Slice 7).

## 4. Infrastructure & Environment Decisions Surfaced

- **No external compute/GPU/Jetson runners needed in `0.8.33`:** Internal-only hygiene release does not build CUDA wheels, run Tegra Pages, or publish to registries.
- **`src/ts/node_modules`:** Install locally in `/mnt/data/worktrees/release-0.8.33/src/ts` only if needed when running full TypeScript verification in Slice 40/50.
- **No destructive or mutating actions taken in Slice 0.** Proceed to parallel read-only prework audits (`Slices 1–7`).
