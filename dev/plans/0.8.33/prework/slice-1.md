---
title: FathomDB 0.8.33 Prework Slice 1 — Library, Dependabot & dev/tools/ Audit
status: COMPLETE
target_release: 0.8.33
slice: 1
date: 2026-11-28
---

# Slice 1 · Library, Dependabot & `dev/tools/` Audit (`0.8.33`)

**Scope & posture:** Read-only audit of `/mnt/data/worktrees/release-0.8.33` (`dev/0.8.33` @ `f38f33493`), reconciled against the live GitHub Dependabot snapshot (`44` open alerts on `main`) and primary-checkout workstation forensics (`/home/coreyt/projects/fathomdb`). Per the `0.8.33` internal-only hygiene contract, zero product API, Schema 39, runtime, or MSRV (`1.95.0`) changes are proposed here; Rust `1.95.0 -> 1.100.0` remains deferred in `dev/plans/0.8.33/rolled-forward-public-oss-scope.md`.

## Executive Summary

1. **Shipping product manifests have `0` open Dependabot alerts.** Root `Cargo.lock` (`455` packages across `13` workspace crates), `src/ts/package-lock.json` (`0` runtime deps), `src/python/pyproject.toml`, `src/python/uv.lock`, `src/python-cli/pyproject.toml`, and `src/python-mcp/pyproject.toml` all carry **zero** open alerts.
2. **All `44` open Dependabot alerts come from just `2` active non-shipping dev-tooling manifests — NOT from dead `dev/tools/` sediment:**
   - **`43` alerts (`97.7%`)** are in `dev/tools/onnx/export-requirements.txt` (`pip`: `transformers==4.44.2` [18], `filelock==3.32.3` [12], `torch==2.4.1+cpu` [10], `setuptools==78.1.0` [3]). **Important guardrail:** this manifest is **live, not dead sediment** — `scripts/lib/feature_complete.py` (`scripts/test-feature-complete.sh`, called by `scripts/check.sh`), `scripts/tests/test_test_targets.py` (`agent-test.sh:160`), and `scripts/sbom-survey/` actively depend on it to reproduce the pinned ONNX graph (`SHA-256 c92689ec…`).
   - **`1` alert (`2.3%`)** is in root `package-lock.json` (`npm`: `katex@0.16.47`, low, `#77`, transitive dev-only via `markdownlint-cli2 -> markdownlint -> micromark-extension-math`).
   - **Implication for `R33-06`:** Pruning dead `dev/tools/` files will close **`0`** of the `44` alerts automatically. Closing/quieting them in `0.8.33` requires explicit GitHub Security triage/dismissal (`tolerable_risk` / offline dev-only non-shipping scope) rather than deleting `dev/tools/onnx/`, while deferring the full CPython 3.12 ONNX exporter refresh (`torch`/`transformers`/`filelock`/`setuptools` + model-digest re-qualification) to a post-`0.8.33` embedder slice.
3. **Why `dev/tools/` is `230 MB` in the primary checkout vs. `489.9 KiB` tracked:** Tracked `dev/tools/` holds only **`32` files (`501,683` bytes / `0.48 MiB`)**. `99.6%` (`229 MB`) of the primary checkout's `dev/tools/` disk usage is the untracked Rust build directory `dev/tools/module-boundary-gate/target/` (gitignored via `.gitignore:41`), created on every `agent-lint.sh` run because `scripts/check-module-boundaries.sh:12` hardcodes `TARGET_DIR="$TOOL_DIR/target"`. Relocating `TARGET_DIR` to `$REPO_ROOT/target/module-boundary-gate` permanently removes `229 MB` from `dev/` and prevents `agent-lint.sh` from tripping `scripts/check-dev-hygiene.sh`'s `< 10 MB` on-disk `dev/` budget.
4. **`dev/tools/` file disposition (`32` tracked files):**
   - **Keep (`21` files, `374.7 KiB`):** `9` live gate/linter/comparator files (`md_neutrality_guard.py`, `md-fix-corruption-ledger.md`, `module-boundary-policy.txt`, `module-boundary-gate/*`, `surface_comparator.py`), `3` live offline ONNX exporter files (`dev/tools/onnx/*`), and `9` clean Mermaid renderer files (`dev/tools/mermaid/*`, `0` alerts, earmarked in `rolled-forward-public-oss-scope.md:74` for the next public docs release).
   - **Safe to delete in Slice 20 (`6` files, `59.5 KiB`):** Zero-caller historical slice runners and self-tests (`slice45_pagination_benchmark.py`, `test_slice45_pagination_benchmark.py`, `slice60_cuda_reset_actor.c`, `tests/test_slice60_cuda_reset_actor.py`, `slice76_ac020.py`, `test_slice76_ac020.py`), plus `2` unwired `slice80` self-tests (`test_slice80_read_acceptance.py`, `test_slice80_ac072_acceptance.py`, `19.6 KiB`) if not wired.
   - **Coupled historical slice helpers — coordinate with Slice 40 (`3` files, `44.9 KiB`):** `slice50_orin_profile.py` is imported by `scripts/tests/test_slice130_soak.py:344` (`agent-test.sh:142`), and `slice80_read_acceptance.py` + `slice80_ac072_acceptance.py` are required by `scripts/perf-experiments/gauntlet_cells.py` and `tests/experiments/test_perf_gauntlet_cells.py` (`agent-test.sh:847`). Do not delete without updating/retiring those callers.
5. **Lockfiles (`63` tracked across repo, `2.32 MiB`) and fork pins:**
   - `33` historical `0.8.27` `slice-135` `Cargo.lock` snapshots (`1.58 MB`) and `4` historical `dev/experiments/*/Cargo.lock` files (`168.6 KiB`) are prime Slice 20 pruning targets, **subject to coordinating** with `scripts/tests/test_slice135_*.py` (`agent-test.sh:855-857`), `scripts/tests/test_slice20_windows_archive.py` (`agent-test.sh:140`), and `scripts/sbom-survey/tiers.toml` / `tests/test_exporter.py`.
   - `src/python/uv.lock` (`161.2 KiB`, `0` alerts) is frozen at `fathomdb 0.8.20` (12 releases behind) and ignored by `setup-python-owned.sh --provision`, but actively read by `scripts/tests/test_pyright_pin_consistency.sh` (`agent-test.sh:620`) and `scripts/sbom-survey/tests/test_discovery.py`.
   - Fork pins (`cudarc-fathomdb =0.21.0` @ `3509cd6b`, `candle-{core,nn,transformers,kernels}-fathomdb =0.13.0` @ `952edb7d`) and `.cargo/config.toml` mirrors are tightly enforced by `scripts/check-pinned-override-rot.py` (including `experiments/sdk_drivers/rust/Cargo.toml`) and `scripts/cudarc-fathomdb-lock-set.json`. Retain all of them unchanged in `0.8.33`.

---

## 1. Analysis of All `44` Open Dependabot Alerts on `main`

Source: `dependabot-alerts.json` (live GitHub API snapshot on `main`, `44` open alerts; the `106` stale/historical alerts identified in `0.8.32` Prework Slice 1 were already dismissed during `0.8.32`).

Note on `.github/dependabot.yml`: The repo's `.github/dependabot.yml` configures `5` directories (`/src/python`, `/`, `/src/ts`, root npm `/`, `github-actions /`), all paused for automated PRs (`open-pull-requests-limit: 0`). GitHub's Dependency Graph vulnerability scanner independently scans **all** tracked requirements/lockfiles across the tree, which is why `dev/tools/onnx/export-requirements.txt` generates `43` open alerts despite being outside `.github/dependabot.yml`. Three held remote branches also remain on `origin`: `origin/dependabot/pip/dev/tools/onnx/{filelock-4.2.1,setuptools-84.1.0,transformers-5.10.1}`.

### 1.1 Breakdown by Manifest, Surface Class, Ecosystem, Package, and Severity

| Manifest Path | Surface Class | Ecosystem | Package & Pin | Rel / Scope | Crit | High | Med | Low | Total | Alert Numbers |
| --- | --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| `Cargo.lock` | **Shipping product** | `cargo` | *(455 crates)* | — | 0 | 0 | 0 | 0 | **0** | — |
| `src/ts/package-lock.json` | **Shipping product** | `npm` | *(0 runtime, 4 dev)* | — | 0 | 0 | 0 | 0 | **0** | — |
| `src/python/uv.lock` & `src/python*/pyproject.toml` | **Shipping product** | `pip` | *(0 runtime deps)* | — | 0 | 0 | 0 | 0 | **0** | — |
| `dev/tools/mermaid/package-lock.json` | Live/planned `dev/tools/` | `npm` | `mermaid-cli 12.2.0` / `puppeteer 25.18.1` | — | 0 | 0 | 0 | 0 | **0** | — |
| `dev/tools/module-boundary-gate/Cargo.lock` | Live `dev/tools/` gate | `cargo` | `syn 2.0.119`, `proc-macro2 1.0.107` | — | 0 | 0 | 0 | 0 | **0** | — |
| `package-lock.json` (root) | **Root dev tooling** (`private: true`) | `npm` | `katex` (`0.16.47`) | Transitive / dev | 0 | 0 | 0 | 1 | **1** | `#77` |
| `dev/tools/onnx/export-requirements.txt` | **Live offline `dev/tools/`** (never shipped) | `pip` | `transformers==4.44.2` | Direct / runtime | 0 | 6 | 11 | 1 | **18** | `#47`–`#51`, `#53`, `#56`–`#60`, `#62`–`#65`, `#71`, `#72`, `#75` |
| `dev/tools/onnx/export-requirements.txt` | **Live offline `dev/tools/`** (never shipped) | `pip` | `filelock==3.32.3` | Direct / runtime | 0 | 1 | 9 | 2 | **12** | `#88`, `#89`, `#174`–`#183` |
| `dev/tools/onnx/export-requirements.txt` | **Live offline `dev/tools/`** (never shipped) | `pip` | `torch==2.4.1+cpu` | Direct / runtime | 1 | 1 | 3 | 5 | **10** | `#54`, `#55`, `#61`, `#66`–`#70`, `#73`, `#123` |
| `dev/tools/onnx/export-requirements.txt` | **Live offline `dev/tools/`** (never shipped) | `pip` | `setuptools==78.1.0` | Direct / runtime | 0 | 1 | 1 | 1 | **3** | `#52`, `#74`, `#90` |
| **Total** | **`0` shipping · `1` root dev · `43` offline `dev/tools/`** | **`43` pip · `1` npm · `0` cargo** | **`5` distinct packages** | — | **1** | **9** | **24** | **10** | **44** | — |

### 1.2 Detailed Advisory Inventory (`44` Alerts)

#### A. Root Dev Tooling (`package-lock.json` — `1` alert)

- **`#77` [LOW] `npm:katex@0.16.47`** — `GHSA-238p-pmpm-9mq7` / `CVE-2026-103923` (patched `0.18.2`): read-side prototype-pollution gadget when rendering untrusted math in a browser with an already-polluted `Object.prototype`.
  - **Exact dependency chain:** root `package.json` (`fathomdb-dev-tooling`, `private: true`) -> `markdownlint-cli2@0.24.2` -> `markdownlint@0.42.2` -> `micromark-extension-math@3.1.0` (`"katex": "^0.16.0"`) -> `katex@0.16.47`.
  - **Risk & guardrail:** Never shipped; invoked only locally/CI to lint Markdown. Adding an `overrides` entry in root `package.json` is explicitly rejected because `scripts/check-pinned-override-rot.py` fails closed on live npm overrides and `package.json` has an intentional zero-override posture.

#### B. Live Offline ONNX Exporter (`dev/tools/onnx/export-requirements.txt` — `43` alerts)

`dev/tools/onnx/export-requirements.txt` pins `28` CPython 3.12 `x86_64-linux` wheels by SHA-256 (`--require-hashes --no-deps --only-binary=:all:`). `scripts/lib/feature_complete.py` (`ONNX_EXPORT_LOCK`) installs it into a disposable throwaway venv only when regenerating the local eval asset `model.onnx` from the pinned local Hugging Face `model.safetensors` snapshot (`HF_HUB_OFFLINE=1`, `TRANSFORMERS_OFFLINE=1`, `local_files_only=True`), asserting exact output `SHA-256 c92689ecdefc35c3b533f68449cf1a50e7a1301736d8031372b0fa70e862c5a5`.

| Package (Pinned) | Severity | Count | Alert IDs & Advisories (Patched Version) | Exposure in Offline Exporter |
| --- | --- | ---: | --- | --- |
| `torch==2.4.1+cpu` | **Critical** | 1 | `#61` `CVE-2025-32434` / `GHSA-53q9-r3pm-6pq6` (`weights_only=True` RCE, patched `2.6.0`) | Loads pinned `model.safetensors` only (no `.pth` pickle checkpoints; documented in `dev/tools/onnx/README.md`). |
| `torch==2.4.1+cpu` | **High** | 1 | `#123` `CVE-2026-24747` / `GHSA-63cw-57p8-fm3p` (`weights_only` unpickler RCE, patched `2.10.0`) | Same: `safetensors` weights only. |
| `torch==2.4.1+cpu` | Medium | 3 | `#69` `CVE-2025-2999` (`2.9.1`), `#67` `CVE-2025-2998` (no patch on `<=2.6.0`), `#55` `CVE-2025-3730` (`2.8.0`) | Local RNN/CTC memory/DoS paths; unused by BERT ONNX export. |
| `torch==2.4.1+cpu` | Low | 5 | `#73` `CVE-2025-3000` (`2.13.0`), `#70` `CVE-2025-3001` (`2.10.0`), `#68` `CVE-2025-2149` (null), `#66` `CVE-2025-2148` (null), `#54` `CVE-2025-2953` (`2.7.1-rc1`) | Local JIT/LSTM/quantized/profiler/mkldnn paths; unused by exporter. |
| `transformers==4.44.2` | **High** | 6 | `#75` `CVE-2026-9856` (`5.10.0`), `#72` `CVE-2026-5241` (`5.5.0`), `#71` `CVE-2026-4372` (`5.3.0`), `#49` `CVE-2024-11393` (`4.48.0`), `#48` `CVE-2024-11394` (`4.48.0`), `#47` `CVE-2024-11392` (`4.48.0`) | Untrusted HF model-repo / checkpoint / chat-template loading; exporter runs offline against one pinned `BAAI/bge-small-en-v1.5` SHA (`5c38ec7c…`). |
| `transformers==4.44.2` | Medium | 11 | `#65` `CVE-2026-1839` (`5.0.0rc3`), `#64` `CVE-2025-6921` (`4.53.0`), `#63` `CVE-2025-6051` (`4.53.0`), `#62` `CVE-2025-6638` (`4.53.0`), `#60` `CVE-2025-5197` (`4.53.0`), `#59` `CVE-2025-3933` (`4.52.1`), `#57` `CVE-2025-3264` (`4.51.0`), `#56` `CVE-2025-3263` (`4.51.0`), `#53` `CVE-2025-2099` (`4.50.0`), `#51` `CVE-2025-1194` (`4.50.0`), `#50` `CVE-2024-12720` (`4.48.0`) | Trainer pickle load and ReDoS in unused tokenizers/normalizers/processors. |
| `transformers==4.44.2` | Low | 1 | `#58` `CVE-2025-3777` (`4.52.1`) | URL validation in `image_utils.py`; offline text-only BERT exporter. |
| `filelock==3.32.3` | **High** | 1 | `#88` `CVE-2026-112940` (`4.2.1`, `ReadWriteLock` SQLite symlink/side-file) | `huggingface_hub` uses basic `FileLock` on single-user offline cache; `ReadWriteLock` / `StrictSoftFileLock` / Windows paths are unused. |
| `filelock==3.32.3` | Medium | 9 | `#183` `CVE-2026-112908`, `#182` `CVE-2026-112911`, `#181` `CVE-2026-112910`, `#180` `CVE-2026-112915`, `#179` `CVE-2026-112939`, `#178` `CVE-2026-112909`, `#177` `CVE-2026-112936` (`4.0.9`), `#176` `CVE-2026-112938`, `#175` `CVE-2026-112935` (all others patched `4.2.1`) | Multi-user shared-directory local attacks on Linux/Windows lock classes; exporter runs in a single-user `mktemp -d` venv. |
| `filelock==3.32.3` | Low | 2 | `#174` `CVE-2026-112907` (`4.2.1`), `#89` `CVE-2026-112913` (`4.2.1`) | Windows-only oplock / SQLite side-file advisories on a Linux `x86_64` exporter. |
| `setuptools==78.1.0` | **High** | 1 | `#52` `CVE-2025-47273` (`78.1.1`, deprecated `PackageIndex.download` path traversal) | Never invoked (`pip install --require-hashes --no-deps --only-binary=:all:` installs prebuilt wheels only). |
| `setuptools==78.1.0` | Medium | 1 | `#74` `CVE-2026-59890` (`83.0.0`, macOS APFS `MANIFEST.in` sdist bypass) | Exporter never builds sdists and targets Linux `x86_64`. |
| `setuptools==78.1.0` | Low | 1 | `#90` `GHSA-xmj3-9gf7-h52w` (`84.1.0`, Windows legacy egg wheel install) | Windows-only legacy egg path; unused. |

---

## 2. Full Audit of `dev/tools/` (`32` Tracked Files, `501,683` Bytes) & the `229 MB` Primary-Checkout Anomaly

### 2.1 Root Cause of the `230 MB` Footprint in `/home/coreyt/projects/fathomdb/dev/tools/`

Forensic breakdown from `workstation-forensics.json` (`primary_repo.dev_tools_du`) and direct `du -sh` inspection of `/home/coreyt/projects/fathomdb/dev/tools/module-boundary-gate/`:

| Path (Primary Checkout) | Disk Size | Tracked Size | Cause |
| --- | ---: | ---: | --- |
| `dev/tools/module-boundary-gate/target/` | **`229 MB`** | `0 B` *(gitignored)* | `scripts/check-module-boundaries.sh:12` hardcodes `TARGET_DIR="$TOOL_DIR/target"` (inside `dev/tools/`) so `cargo build` writes all debug build artifacts inside `dev/`. |
| `dev/tools/module-boundary-gate/{Cargo.*,src/}` | `176 KB` | `163,308 B` | Tracked standalone Rust AST gate (`5` files). |
| `dev/tools/__pycache__/` | `104 KB` | `0 B` *(gitignored)* | Python bytecode from running `surface_comparator.py` / `slice80_*` / `slice50_*`. |
| All other `27` tracked files under `dev/tools/` | `~400 KB` | `338,375 B` | `mermaid/`, `onnx/`, `md_*`, `surface_comparator.py`, historical `slice*` scripts. |
| **Total `dev/tools/`** | **`230 MB`** | **`501,683 B` (`489.9 KiB`)** | **`99.6%` of disk size is untracked Rust `target/` inside `dev/`.** |

**Critical interaction with `R33-03` (`scripts/check-dev-hygiene.sh`):** `scripts/agent-lint.sh:74` runs `scripts/check-module-boundaries.sh` on every lint pass. If `TARGET_DIR` stays inside `dev/tools/module-boundary-gate/target`, every clean checkout immediately inflates `dev/` on disk by `~229 MB`, violating any on-disk `dev/` `< 10 MB` budget and wasting root-SSD space (`/` is at `90%` capacity). Moving `TARGET_DIR` to `$REPO_ROOT/target/module-boundary-gate` (while keeping the explicit `--target-dir` flag that protects against caller `CARGO_TARGET_DIR` skew, and updating `scripts/tests/test_module_boundary_gate.sh`) eliminates this permanently.

### 2.2 File-by-File Audit of All `32` Tracked Files in `dev/tools/`

#### Group A · Live Linters, Gates & Surface Guards — **KEEP** (`9` files, `240,548` B / `234.9 KiB`)

| File | Bytes | Live Callers (Verified) | Disposition |
| --- | ---: | --- | --- |
| `dev/tools/md_neutrality_guard.py` | 6,535 | `scripts/md-safe-fix.sh` (`npm run format:md`), `AGENTS.md` | **Keep** |
| `dev/tools/md-fix-corruption-ledger.md` | 3,653 | `AGENTS.md`, `package.json`, `scripts/hooks/pre-commit`, `scripts/md-safe-fix.sh` | **Keep** |
| `dev/tools/module-boundary-policy.txt` | 10,720 | `dev/tools/module-boundary-gate/src/{config,main}.rs`, `scripts/tests/test_gate_diagnostics_0832.sh`, `scripts/tests/module_boundary_gate_qualification.py` | **Keep** |
| `dev/tools/module-boundary-gate/Cargo.toml` | 311 | `scripts/check-module-boundaries.sh` (`agent-lint.sh:74`), `scripts/tests/test_module_boundary_gate.sh` (`agent-test.sh:202`) | **Keep** (relocate `TARGET_DIR` out of `dev/`) |
| `dev/tools/module-boundary-gate/Cargo.lock` | 890 | Same (`--locked` build; `proc-macro2 1.0.107`, `syn 2.0.119`, `unicode-ident 1.0.26`; `0` alerts) | **Keep** |
| `dev/tools/module-boundary-gate/src/config.rs` | 15,246 | Compiled into `fathomdb-module-boundary-gate`; checked by `test_gate_diagnostics_0832.sh` | **Keep** |
| `dev/tools/module-boundary-gate/src/lib.rs` | 72,434 | Library core of `fathomdb-module-boundary-gate` | **Keep** |
| `dev/tools/module-boundary-gate/src/main.rs` | 74,427 | Binary entry point of `fathomdb-module-boundary-gate` | **Keep** |
| `dev/tools/surface_comparator.py` | 56,332 | `scripts/agent-test.sh:141` (`scripts/tests/test_slice30_surface_comparator.py`), `src/python/tests/test_slice130_package_boundary.py:216`, `scripts/security/check_removal_changelog.py:128` | **Keep** |

#### Group B · Live / Planned Offline Tooling — **KEEP** (`12` files, `134,108` B / `131.0 KiB`)

| File | Bytes | Live Callers / Status (Verified) | Disposition |
| --- | ---: | --- | --- |
| `dev/tools/onnx/README.md` | 5,209 | Referenced by `.gitignore`, `src/rust/crates/fathomdb-embedder/src/ort_bge.rs`, `tests/candle_onnx_equivalence.rs`, `scripts/lib/feature_complete.py` | **Keep** |
| `dev/tools/onnx/export_bge_small_onnx.py` | 10,140 | Invoked by `scripts/lib/feature_complete.py:487,577` (`scripts/test-feature-complete.sh` -> `scripts/check.sh`); `ADR-0.8.16` | **Keep** |
| `dev/tools/onnx/export-requirements.txt` | 3,249 | Invoked by `scripts/lib/feature_complete.py:490,568`; asserted by `scripts/tests/test_test_targets.py:584,604` (`agent-test.sh:160`); parsed by `scripts/sbom-survey/` | **Keep** (triage/dismiss `43` alerts as offline dev-only; defer refresh) |
| `dev/tools/mermaid/.gitignore` | 14 | Ignores untracked `node_modules/` | **Keep** |
| `dev/tools/mermaid/README.md` | 6,714 | Self-contained diagram renderer docs | **Keep** |
| `dev/tools/mermaid/REQ-AC.md` | 4,024 | Renderer acceptance contract (`test-render-mermaid.sh`) | **Keep** |
| `dev/tools/mermaid/package.json` | 503 | `@mermaid-js/mermaid-cli 12.2.0`, `puppeteer 25.18.1` (`0` alerts); referenced by `scripts/sbom-survey/tests/test_tiering.py:47`; earmarked in `rolled-forward-public-oss-scope.md:74` | **Keep** |
| `dev/tools/mermaid/package-lock.json` | 88,297 | Clean (`0` alerts; `dompurify 3.4.18`, `zod 4.6.7`, `puppeteer 25.18.1`) | **Keep** |
| `dev/tools/mermaid/puppeteer.json` | 59 | `--no-sandbox` Puppeteer config for AppArmor hosts | **Keep** |
| `dev/tools/mermaid/render-mermaid.sh` | 7,608 | Entry point for Mermaid rendering (next public docs release) | **Keep** |
| `dev/tools/mermaid/test-render-mermaid.sh` | 6,872 | Listed in `scripts/shell-early-consumer-ratchet.txt:42` and `scripts/shellcheck-sc2312-ratchet.txt:29` | **Keep** |
| `dev/tools/mermaid/test-sanitizer.mjs` | 1,419 | Sanitizer unit test for Mermaid renderer (`0.8.30` qualified) | **Keep** |

#### Group C1 · Retired One-Off Slice Scripts with Zero Live Callers — **DELETE IN SLICE 20** (`6` files, `60,939` B / `59.5 KiB`)

| File | Bytes | Callers (Verified) | Disposition |
| --- | ---: | --- | --- |
| `dev/tools/slice45_pagination_benchmark.py` | 22,115 | Only `dev/tools/test_slice45_pagination_benchmark.py` (not in `agent-test.sh` or CI) | **Delete** |
| `dev/tools/test_slice45_pagination_benchmark.py` | 1,398 | `0` callers anywhere | **Delete** |
| `dev/tools/slice60_cuda_reset_actor.c` | 6,141 | Only `dev/tools/tests/test_slice60_cuda_reset_actor.py` (not in `agent-test.sh` or CI) | **Delete** |
| `dev/tools/tests/test_slice60_cuda_reset_actor.py` | 4,122 | `0` callers anywhere | **Delete** |
| `dev/tools/slice76_ac020.py` | 20,880 | Only `dev/tools/test_slice76_ac020.py` + `0.8.25` plan manifests (not in `agent-test.sh` or CI) | **Delete** |
| `dev/tools/test_slice76_ac020.py` | 6,283 | Only `0.8.25` plan manifests (`0` live callers) | **Delete** |

#### Group C2 · Historical Slice Helpers Coupled to Active `agent-test.sh` Suites — **COORDINATE WITH SLICE 40** (`5` files, `66,088` B / `64.5 KiB`)

| File | Bytes | Live Callers (Verified) | Disposition |
| --- | ---: | --- | --- |
| `dev/tools/slice50_orin_profile.py` | 18,488 | Dynamically imported by `scripts/tests/test_slice130_soak.py:344` (`agent-test.sh:142` `test-slice130-soak`, which also compiles `dev/experiments/slice50-release/proc_exit_transition.c`) | **Coordinate with Slice 40** (retire/refactor alongside `test_slice130_soak.py`; do not break `agent-test.sh:142`) |
| `dev/tools/slice80_read_acceptance.py` | 17,939 | Required by `scripts/perf-experiments/gauntlet_cells.py:269,326` and `tests/experiments/test_perf_gauntlet_cells.py:349` (`agent-test.sh:847`), plus `scripts/perf-experiments/run-slice{71,80}-*.sh` and 4 unregistered `scripts/tests/test_slice80_*.sh` tests | **Coordinate with Slice 40** (keep or relocate into `scripts/perf-experiments/` alongside perf gauntlet; do not break `agent-test.sh:847`) |
| `dev/tools/slice80_ac072_acceptance.py` | 9,594 | Required by `scripts/perf-experiments/gauntlet_cells.py:270` (`agent-test.sh:847`), `scripts/perf-experiments/run-slice80-ac072-campaign.sh`, and unregistered `scripts/tests/test_slice80_ac072_campaign_stop.sh` | **Coordinate with Slice 40** (same as `slice80_read_acceptance.py`) |
| `dev/tools/test_slice80_read_acceptance.py` | 13,585 | `0` live callers (not in `agent-test.sh`; only `0.8.25` plan docs) | **Delete in Slice 20** (or move beside relocated helper in Slice 40) |
| `dev/tools/test_slice80_ac072_acceptance.py` | 6,482 | `0` live callers (not in `agent-test.sh`) | **Delete in Slice 20** (or move beside relocated helper in Slice 40) |

---

## 3. Repository-Wide Lockfile & Pinned-Fork Audit

### 3.1 Inventory of All `63` Tracked Lockfiles and Requirements Files (`2,432,563` Bytes / `2.32 MiB`)

| Category | Files | Total Bytes | Paths & Health / Disposition |
| --- | ---: | ---: | --- |
| **Shipping core** | 3 | 275,236 | `Cargo.lock` (`112.0 KB`, `455` crates, `0` alerts — **Keep unchanged**); `src/ts/package-lock.json` (`2.1 KB`, `5` entries, `0` runtime deps, `0` alerts — **Keep unchanged**); `src/python/uv.lock` (`161.2 KB`, `0` alerts, **stale at `fathomdb 0.8.20`** — unused by `setup-python-owned.sh --provision`, but read by `scripts/tests/test_pyright_pin_consistency.sh` [`agent-test.sh:620`] and `scripts/sbom-survey/tests/test_discovery.py` -> **Retire or refresh in lockstep with test updates**). |
| **Live dev tooling** | 5 | 142,084 | `package-lock.json` (`49.6 KB`, `1` low alert `#77` `katex` — **Keep**); `dev/tools/mermaid/package-lock.json` (`88.3 KB`, `0` alerts — **Keep**); `dev/tools/module-boundary-gate/Cargo.lock` (`890 B`, `0` alerts — **Keep**); `dev/tools/onnx/export-requirements.txt` (`3.2 KB`, `43` alerts, live in `feature_complete.py` — **Keep, dismiss alerts as offline dev-only**); `tools/docs/requirements.txt` (`14 B`, `mkdocs==1.6.1`, `0` alerts — **Keep**). |
| **Eval / experiments** | 7 | 413,065 | `dev/experiments/{0.8.29-slice60-projected-metadata/driver,current-history-search,current-history-search/followups,erasure-availability}/Cargo.lock` (`4` files, `168.6 KB` — **Prune in Slice 20** with `dev/experiments/` detox, updating `scripts/sbom-survey/tests/test_exporter.py:66`); `experiments/sdk_drivers/rust/Cargo.lock` (`78.7 KB`, paired with `experiments/sdk_drivers/rust/Cargo.toml` which is **actively governed** by `scripts/check-pinned-override-rot.py:106` & `test_check_pinned_override_rot.sh:662` — **Keep**); `experiments/comp_drivers/surrealdb/Cargo.lock` (`134.8 KB`, `eval-only` competitive benchmark driver for `0.8.35` — **Coordinate with Slice 2 `experiments/` audit**); `experiments/configs/release-0825-slice71b-probe.Cargo.lock` (`30.9 KB`, bound by `release-0825-slice71b-attribution-manifest.v1.json` — **Coordinate with Slice 2**). |
| **Historical `0.8.27` `slice-135` snapshots** | 33 | 1,585,004 | `33` `Cargo.lock` files under `dev/plans/0.8.27/features/slice-135/results/` (previously produced `81` Dependabot alerts, dismissed in `0.8.32`). **Prune in Slice 20** as part of the `284 MB` `dev/plans/0.8.27/features/` detox, **coordinating** with retiring `scripts/tests/test_slice135_*.py` (`agent-test.sh:855-857`), updating `scripts/tests/test_slice20_windows_archive.py` (`agent-test.sh:140`), and removing the `historical-evidence` exclusion rule/test in `scripts/sbom-survey/tiers.toml:96` & `tests/test_exporter.py:77`. |
| **Test fixtures** | 15 | 17,174 | `9` under `scripts/tests/fixtures/cudarc-lock-set/` + `6` under `scripts/tests/fixtures/single-cudarc/tree/`. Active unit-test inputs for single-`cudarc` and lock-set gates (`0` alerts; excluded in `tiers.toml`). **Keep**. |

*Note:* Standalone `fuzz/Cargo.toml` (`[workspace]`, excluded from root `Cargo.toml`) intentionally tracks no `fuzz/Cargo.lock`.

### 3.2 Pinned Versions, Forks & MSRV Posture (Internal-Only `0.8.33` Contract)

| Surface | Current Pin (Verified on `f38f33493`) | Enforcement Gates | `0.8.33` Posture |
| --- | --- | --- | --- |
| **Rust MSRV / Toolchain** | `Cargo.toml`: `rust-version = "1.95"`; `rust-toolchain.toml`: `1.95.0` | `agent-lint.sh`, `agent-typecheck.sh`, `ci.yml` | **Freeze (`1.95.0`).** `1.95.0 -> 1.100.0` explicitly deferred to next public release (`rolled-forward-public-oss-scope.md`). |
| **`cudarc-fathomdb` fork** | `=0.21.0` via `[patch.crates-io]` (`git+file:///home/coreyt/projects/fathomdb-forks/cudarc?rev=3509cd6b…`, mirrored in `.cargo/config.toml` to `https://github.com/coreyt/cudarc.git` @ `3509cd6bd83b44204be1880e833474ab0f75e060`) | `scripts/check-pinned-override-rot.py`, `scripts/check-cudarc-fathomdb-lock-set.py` (`scripts/cudarc-fathomdb-lock-set.json`), single-`cudarc` check (`cudarc`, `ug`, `ug-cuda` absent) | **Freeze unchanged.** Retiring `[patch.crates-io]` touches shipping build provenance and requires CUDA/Tegra re-qualification — out of `0.8.33` scope. |
| **`candle-*-fathomdb` fork** | `candle-{core,nn,transformers,kernels}-fathomdb =0.13.0` (`https://github.com/coreyt/candle-fathomdb.git` / local mirror @ `952edb7dcd1e29563acedd485a3c1ce8ef07a85c`) | `scripts/check-pinned-override-rot.py` (`Cargo.toml` + `experiments/sdk_drivers/rust/Cargo.toml`), `ADR-0.8.25` static CUDART | **Freeze unchanged.** Defer `[patch.crates-io]` retirement to next public release. |
| **Core runtime pins** | `sqlite-vec =0.1.9`, `rusqlite 0.41.1` / `libsqlite3-sys 0.39.1`, `pyo3 0.29.0`, `napi 2.16.17`, `rmcp =3.5.1`, `ort =2.0.0-rc.10`, `dunce =1.0.5`, `httpmock =0.8.3`, `fathomdb-embedder-api 0.8.0` (Axis E), Axis W `0.8.32` | `Cargo.lock` (`0` alerts), `tests/manifest.rs`, `check-license-consistency.sh` | **Freeze unchanged.** Zero advisories; no product/runtime/version changes allowed in `0.8.33`. |
| **Dev-gate tool pins** | `ruff==0.15.17`, `pyright==1.1.410`, `actionlint 1.7.12`, `shellcheck 0.11.0`, `mkdocs==1.6.1`, `markdownlint-cli2 ^0.24.2`, `maturin>=1.9,<2` | `agent-lint.sh`, `agent-typecheck.sh`, `test_pyright_pin_consistency.sh` | **Freeze unchanged.** |

---

## 4. Numbered Proposals (`S1-01` – `S1-12`)

| ID | Proposal | Understood (H/M/L) | Risk (H/M/L) | Effort (S/M/L) | Recommendation (include / postpone / reject) | Target Slice |
| --- | --- | :---: | :---: | :---: | :---: | --- |
| **S1-01** | Triage and formally dismiss the `43` open GitHub Dependabot alerts on `dev/tools/onnx/export-requirements.txt` (`1` Crit, `9` High, `24` Med, `9` Low across `torch==2.4.1+cpu`, `transformers==4.44.2`, `filelock==3.32.3`, `setuptools==78.1.0`) via GitHub Security as `tolerable_risk` / non-shipping offline-only eval exporter, with documented rationale referencing pinned `model.safetensors` (`local_files_only=True`) and `ONNX_MODEL_SHA256 c92689ec…`. | H | L | S | **include** | **Slice 20** (or Slice 50 closeout) |
| **S1-02** | Refresh `dev/tools/onnx/export-requirements.txt` to patched `torch` (`>=2.10.0` / `2.13.0`), `transformers` (`>=5.10.0`), `filelock` (`>=4.2.1`), and `setuptools` (`>=84.1.0`) with full CPython 3.12 hash-locked wheel re-export and `candle_onnx_equivalence` re-qualification (and prune the `3` held `origin/dependabot/pip/dev/tools/onnx/*` branches once merged). | M | M | M | **postpone** | **Next public / embedder refresh release** |
| **S1-03** | Keep root `package.json` `overrides` empty and either leave tracked or dismiss root `package-lock.json` alert `#77` (`npm:katex@0.16.47`, Low, `GHSA-238p-pmpm-9mq7`, transitive dev-only via `markdownlint-cli2`) as `tolerable_risk` until upstream `micromark-extension-math` widens past `^0.16.0`. | H | L | S | **include** | **Slice 20** |
| **S1-04** | Relocate `dev/tools/module-boundary-gate` Cargo build output (`TARGET_DIR`) in `scripts/check-module-boundaries.sh` from `$REPO_ROOT/dev/tools/module-boundary-gate/target` to `$REPO_ROOT/target/module-boundary-gate`, update `scripts/tests/test_module_boundary_gate.sh` in lockstep, and remove the untracked `229 MB` `dev/tools/module-boundary-gate/target/` (and `104 KB` `dev/tools/__pycache__/`) from the primary checkout. | H | L | S | **include** | **Slice 10** (primary cleanup) & **Slice 20** (script relocation) |
| **S1-05** | Delete the `6` zero-caller retired slice scripts/tests under `dev/tools/` (`slice45_pagination_benchmark.py`, `test_slice45_pagination_benchmark.py`, `slice60_cuda_reset_actor.c`, `tests/test_slice60_cuda_reset_actor.py`, `slice76_ac020.py`, `test_slice76_ac020.py` — `59.5 KiB`) plus the `2` unwired `slice80` self-tests (`test_slice80_read_acceptance.py`, `test_slice80_ac072_acceptance.py` — `19.6 KiB`). | H | L | S | **include** | **Slice 20** |
| **S1-06** | Disposition the `3` coupled historical slice helpers under `dev/tools/` (`slice50_orin_profile.py`, `slice80_read_acceptance.py`, `slice80_ac072_acceptance.py` — `44.9 KiB`) in lockstep with their active `agent-test.sh` callers (`scripts/tests/test_slice130_soak.py:344`, `scripts/perf-experiments/gauntlet_cells.py`, `tests/experiments/test_perf_gauntlet_cells.py:349`): either relocate into `scripts/perf-experiments/` (if kept) or retire together with those tests. | H | M | S | **include** | **Slice 40** (coordinated with Slice 4 audit) |
| **S1-07** | Retain all `21` live/planned files in `dev/tools/` (`374.7 KiB` tracked): `md_neutrality_guard.py`, `md-fix-corruption-ledger.md`, `module-boundary-policy.txt`, `module-boundary-gate/*` (`5` files), `surface_comparator.py`, `onnx/*` (`3` files), and `mermaid/*` (`9` files, `0` alerts, earmarked for next public docs release). | H | L | S | **include** | **Slice 20** (guardrail) |
| **S1-08** | Prune the `33` historical `0.8.27/features/slice-135/results/*/Cargo.lock` snapshots (`1.58 MB`) and `4` historical `dev/experiments/*/Cargo.lock` files (`168.6 KiB`) in lockstep with retiring/updating `scripts/tests/test_slice135_*.py` (`agent-test.sh:855-857`), `scripts/tests/test_slice20_windows_archive.py` (`agent-test.sh:140`), and `scripts/sbom-survey/{tiers.toml,tests/test_exporter.py}`. | H | M | M | **include** | **Slice 20** & **Slice 40** |
| **S1-09** | Retire stale `src/python/uv.lock` (`161.2 KiB`, frozen at `fathomdb 0.8.20`, ignored by `setup-python-owned.sh --provision`) — or refresh it via `uv lock` — in lockstep with updating `scripts/tests/test_pyright_pin_consistency.sh` (`agent-test.sh:620`) and `scripts/sbom-survey/tests/test_discovery.py`. *(Recommended: retire `src/python/uv.lock` and keep `test_pyright_pin_consistency.sh` asserting `pyproject.toml` `[typecheck]`/`[dev]` == `scripts/agent-typecheck.sh`, eliminating a 12-release-stale unused lockfile.)* | H | L | S | **include** | **Slice 20** (or **Slice 40**) |
| **S1-10** | Preserve all shipping lockfiles, qualified fork pins, test-fixture lockfiles, and dev-gate tool pins unchanged in `0.8.33`: `Cargo.lock`, `src/ts/package-lock.json`, `package-lock.json`, `tools/docs/requirements.txt`, `experiments/sdk_drivers/rust/Cargo.{toml,lock}`, `scripts/tests/fixtures/**/Cargo.lock`, `cudarc-fathomdb =0.21.0` @ `3509cd6b`, `candle-*-fathomdb =0.13.0` @ `952edb7d`, `.cargo/config.toml`, `scripts/cudarc-fathomdb-lock-set.json`, and `rust-toolchain.toml` `1.95.0`. | H | L | S | **include** | **All slices** |
| **S1-11** | Defer retiring `[patch.crates-io]` fork patches (`cudarc-fathomdb` / `candle-*-fathomdb`), upgrading Rust MSRV (`1.95.0 -> 1.100.0`), retiring EOL Node `25.9.0` / `npm 11.12.1` in release workflows, and deduplicating `tokenizers` (`0.20.4`/`0.23.2`) / `thiserror` (`1.0.69`/`2.0.18`) out of `0.8.33`. | H | L | M | **postpone** | **Next public release** (`rolled-forward-public-oss-scope.md`) |
| **S1-12** | Inject an npm `overrides` pin forcing `katex@0.18.2` into root `package.json`, OR delete `dev/tools/onnx/` or `dev/tools/mermaid/` blindly in `0.8.33`. | H | H | S | **reject** | **N/A (policy & gate guard)** |

### Proposal Justifications

- **`S1-01` & `S1-02`:** Deleting `dev/tools/onnx/export-requirements.txt` breaks `scripts/tests/test_test_targets.py` (`agent-test.sh:160`), `scripts/test-feature-complete.sh`, and `scripts/sbom-survey/`. Conversely, upgrading `torch==2.4.1+cpu` and `transformers==4.44.2` to patched majors (`2.10+`/`2.13+` and `5.10+`) risks changing the deterministic ONNX graph bytes (`c92689ec…`) and requires full `candle_onnx_equivalence` re-qualification — outside `0.8.33`'s zero-product-change hygiene scope. Dismissing the `43` offline-only alerts on GitHub Security with explicit provenance clears `R33-06` cleanly while scheduling the real refresh in `S1-02`.
- **`S1-03` & `S1-12`:** Root `package.json` intentionally maintains zero `overrides` so `scripts/check-pinned-override-rot.py` stays clean and deterministic. Forcing `katex@0.18.2` via an override for a low-severity dev-only Markdown linter alert breaks that invariant; rejecting blind deletion of `dev/tools/onnx/` and `dev/tools/mermaid/` protects active CI tests and the rolled-forward public docs release (`rolled-forward-public-oss-scope.md:74`).
- **`S1-04`:** Directly solves the `230 MB` `dev/tools/` mystery (`workstation-forensics.json`) and eliminates a latent self-sabotage trap where `agent-lint.sh` (`check-module-boundaries.sh`) would recreate `229 MB` inside `dev/` right before `check-dev-hygiene.sh` checks `< 10 MB` on disk.
- **`S1-05` & `S1-06`:** Separates genuinely dead slice scripts (`6` files with zero callers + `2` unwired `slice80` tests) from the `3` slice helpers still wired into `agent-test.sh:142` (`test-slice130-soak`) and `agent-test.sh:847` (`test_perf_gauntlet_cells.py`), preventing mid-hygiene test regressions.
- **`S1-07`:** Establishes the explicit keep-list (`21` files, `374.7 KiB`) so Slice 20 hits `dev/` `< 400` files / `< 10 MB` with huge headroom (`dev/tools/` tracked footprint drops from `32` files / `489.9 KiB` to `21`–`24` files / `375`–`420 KiB` and `0 MB` of build artifacts).
- **`S1-08`:** Eliminates `37` non-shipping historical/experiment `Cargo.lock` files (`1.75 MB`) that are the exact class of files that previously generated `86` Dependabot alerts (`0.8.32` Slice 1), while explicitly naming the `3` test/tiering files that must be updated together so `agent-test.sh` stays green.
- **`S1-09`:** Closes the carried-forward `0.8.32` `P1-11` item (`src/python/uv.lock` stuck at `0.8.20`) without touching shipping wheel metadata or runtime behavior, while accounting for `test_pyright_pin_consistency.sh` and `sbom-survey` discovery tests.
- **`S1-10` & `S1-11`:** Honors the `0.8.33` internal-only contract (`0` shipping advisories, zero runtime/API/CUDA/MSRV drift, preserving `experiments/sdk_drivers/rust/Cargo.toml` for `check-pinned-override-rot.py` and `scripts/tests/fixtures/**/Cargo.lock` for active lock-set gates).
