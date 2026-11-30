---
title: FathomDB 0.8.34 Prework Slice 0 — Environment, Infrastructure & Release Scaffold
status: DRAFT
target_release: 0.8.34
date: 2026-11-29
---

# Slice 0 — Environment, Infrastructure & Release Scaffold (`0.8.34`)

## 1. Branch, Worktree & Preflight Gate

- **Canonical repo:** `/home/coreyt/projects/fathomdb` (`main` at `b454b9534ec6b80a7aa09d36d0bd41c7761848aa`)
- **Development branch:** `dev/0.8.34`
- **Development worktree:** `/mnt/data/worktrees/fathomdb-0.8.34` (clean at `b454b9534`)
- **Ceremony profile:** `Full` (`Schema / Durability / Security` — touches Schema 40 migrations, `PRAGMA auto_vacuum = INCREMENTAL`, `VACUUM INTO` hot backup, `.lock` symlink/reparse security hardening, and multi-platform `fathomdb-cli` wheel packaging)
- **Preflight (`bash scripts/preflight.sh`):** `PASS` (`main_sha: b454b9534ec6b80a7aa09d36d0bd41c7761848aa`, `/tmp` headroom `160G` free, zero hard fails, zero warnings).
- **Live release state (`python3 scripts/release-current.py`):** No active `release-state-0.8.34.json` or `dev/plans/runs/STATUS-0.8.34.md` yet (to be created/activated only after HITL Gate 1/2 approval).
- **Scaffold status:** `dev/plans/0.8.34/scope.md` and `dev/plans/0.8.34/plan.md` exist at `b454b9534` (`status: PROPOSED`); `dev/design/schema-management/{requirements-and-acceptance.md,design.md}`, `dev/design/low-latency-observability.md`, `dev/notes/production-readiness/`, and updated `dev/ROADMAP.md` are already committed at `b454b9534` (no untracked files to carry over).

## 2. Toolchains & Runtimes Audit (Read-Only)

| Component | Current State in `/mnt/data/worktrees/fathomdb-0.8.34` | Decision / Action Needed (Deferred to Slice 10+) |
| :--- | :--- | :--- |
| **Rust / Cargo** | `rustc 1.95.0 (59807616e 2026-04-14)`, `cargo 1.95.0` | Matches `Cargo.toml` MSRV (`1.95.0`). Decide in Slice 9 whether Rust `1.95.0 -> 1.100.0` upgrade (from `0.8.33` rolled-forward scope) rides in `0.8.34` or stays deferred. |
| **Python & `.venv`** | System `/usr/bin/python3` (`3.12.3`), `uv` and `maturin` on PATH. **Worktree `.venv` is absent.** | Provision checkout-owned non-editable `.venv` via `bash scripts/setup-python-owned.sh --provision` in Slice 10 (never borrow another checkout's `.venv`, never `pip install -e` / `maturin develop`). |
| **Node / npm / TS** | `node v26.8.2`, `npm 12.0.2`. **Root `node_modules/` and `src/ts/node_modules/` are absent.** | Run `npm ci` at worktree root (for `markdownlint-cli2` + `js-yaml`) and `cd src/ts && npm ci` if TS bindings are touched. |
| **Lint & Security CLIs** | `cargo-audit`, `actionlint`, `lychee`, `strace` present. **`cargo-deny` is NOT installed locally.** `pip-audit` requires `.venv` provisioning. | Install `cargo-deny` (`cargo install --locked cargo-deny`) or run via CI for `PR-07` (`cargo deny check`). |

## 3. Platforms, Hardware & CI Infrastructure Audit

| Target / Infra | Status & Constraints | Action / Gate |
| :--- | :--- | :--- |
| **Local Workstation (`windchill3`)** | Linux x86_64; `/tmp` 160G free; 2x RTX 3090 (24 GiB, driver `580.178.04`, CUDA `12.6` immutable per `hardware-and-host-notes.md`) + 1x Quadro K620. | Routine dev/tests run CPU-only; GPU0 is canonical release CUDA GPU. Never alter host driver or `/usr/local/cuda`. |
| **Golden Historical Fixtures** | `dev/fixtures/golden-0.8.30-schema37.sqlite` (620 KiB) and `golden-0.8.31-schema38.sqlite` (984 KiB) present. **`golden-0.8.32-schema39.sqlite` is missing.** | Freeze `dev/fixtures/golden-0.8.32-schema39.sqlite` (`<= 1.5 MiB`, with `CANARY_ERASED_PII` completed erasure + 1 `phase='queued'` ticket) from published `0.8.32` artifact in Slice 10/20. |
| **QEMU/KVM `dm-flakey` Power-Loss Harness** | Existing `AC32-DMFLAKEY` harness from `0.8.32`. | Extend in Slice 30 to cover mid-`fathomdb migrate` cut-point under `synchronous = FULL`. |
| **Multi-Platform Release Targets & Runners** | 5 generic CI targets (Linux x64/arm64, macOS arm64, Windows x64) + CUDA Linux x64 (temporary org runner group `3` via `scripts/release/configure-tag-cuda-route.sh`) + Jetson Orin (`10.83.10.13`, `jetson-fathomdb` stopped at idle). | Must pass cross-OS `ci.yml` on `main` + `bash scripts/check-low-core-concurrency.sh` before any `v0.8.34` tag. |
| **Registry / Trusted Publisher Pre-flight** | Rolled-forward `0.8.32` retrospective item: `release.yml` `promote-npm-latest` hit `E403` (`46080698565`), whereas `promote-npm-release.yml` succeeded. | Audit `https://www.npmjs.com/package/fathomdb/access` OIDC Trusted Publisher binding before `0.8.34` release qualification so `release.yml` succeeds on first attempt. |

## 4. Proposals for Slice 9 Triage

- **S0-P1:** Provision worktree-owned `.venv` (`scripts/setup-python-owned.sh --provision`) and root `node_modules` (`npm ci`) as the first setup step of Slice 10.
- **S0-P2:** Install `cargo-deny` locally (or document CI-only fallback) and wire `cargo deny`, `cargo audit`, `npm audit`, `pip-audit` (`PR-07`).
- **S0-P3:** Freeze `dev/fixtures/golden-0.8.32-schema39.sqlite` (`<= 1.5 MiB`, `CANARY_ERASED_PII` + `phase='queued'` ticket) from published `0.8.32`.
- **S0-P4:** Audit npm Trusted Publisher OIDC access for `fathomdb` so `release.yml` `promote-npm-latest` does not hit `E403`.
