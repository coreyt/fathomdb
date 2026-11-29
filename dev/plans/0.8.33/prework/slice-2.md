---
title: 0.8.33 Prework Slice 2 — Repo-Wide Cruft & dev/ Sediment Audit
status: COMPLETE
target_release: 0.8.33
slice: 2
date: 2026-11-28
---

# 0.8.33 Prework Slice 2 — Repo-Wide Cruft & `dev/` Sediment Audit

Read-only audit executed on `/mnt/data/worktrees/release-0.8.33` (branch `dev/0.8.33`) using `git ls-files`, filesystem byte sizes, and cross-repo `grep` verification across `src/`, `scripts/`, `tests/`, `.github/`, `docs/`, `Cargo.toml`, `pyproject.toml`, and `AGENTS.md`. No files were modified or deleted.

> **Baseline measurement note:** In a clean tracked checkout (`/mnt/data/worktrees/release-0.8.33`), `git ls-files` records **`11,521` tracked files (`408.21 MB`)** in `dev/` (including `32` tracked files / `0.48 MB` in `dev/tools/`). The `621 MB` `dev/` (`230 MB` `dev/tools/`) figure in `scope.md` included untracked local build/node artifacts in the main checkout (`~/projects/fathomdb`); `du -sh dev/` here is `389M` (binary/KiB vs MiB rounding). All counts and sizes below are exact tracked-index measurements (`1 MiB = 1,048,576 B`).

---

## 1. Repo Root Stray Files

All 26 tracked root files were inspected. 22 are legitimate repository root configs/docs (`Cargo.toml`, `Cargo.lock`, `AGENTS.md`, `README.md`, `ROADMAP.md`, `CHANGELOG.md`, `LICENSE`, `deny.toml`, `lychee.toml`, `mkdocs.yml`, `package.json`, `package-lock.json`, `rustfmt.toml`, `rust-toolchain.toml`, `.cargo`, `.gitattributes`, `.gitignore`, `.markdownlint.jsonc`, `.markdownlint-cli2.jsonc`, `.nvmrc`, `.prettierignore`, `.prettierrc.json`, `.shellcheckrc` — note `.cargo` is 1 tracked file). Four stray working files remain at root:

| File | Size | Purpose / Origin | Active Code/CI/Test Refs | Disposition |
| --- | ---: | --- | --- | --- |
| `0.8.23-release-todo.md` | 7,635 B | Stale `0.8.23` execution note whose historical banner still names `dev/plans/plan-0.8.25.md` active | None (`dev/design/ci-cd-final-recommendation-20260821.md:459` & `0.8.25`–`0.8.33` prework docs only) | **delete** (Slice 10) |
| `CORPUS-01-supersession-questions.txt` | 714 B | One-off 2-question human review note (answered in `dev/performance-benchmarking/2026-08-23-corpus-01-supersession-human-review-result.md`) | None | **delete** (Slice 10) |
| `plan-slice-85-recovery.md` | 41,453 B | `0.8.27` Slice 85 recovery plan (`2026-09-29`) | Inbound links only from `dev/plans/plan-0.8.27.md:725` and `dev/plans/0.8.27/features/slice-85/{plan.md,recovery-receipt.md,status.md}` | **delete** (Slice 10, alongside `0.8.27` pruning) |
| `plan-slice-85-review.md` | 4,943 B | `0.8.27` Slice 85 review plan (`2026-09-30`) | None in code/scripts/CI/tests | **delete** (Slice 10) |

---

## 2. Top-Level Directory Overlaps

| Directory Pair | Tracked Files / Size | Findings & Active References | Disposition |
| --- | --- | --- | --- |
| `test/` vs. `tests/` | `test/`: `5` files (`<0.01 MB`); `tests/`: `332` files (`1.33 MB`) | `test/` holds only 5 empty placeholder `README.md`s (`README.md`, `cross-language/`, `fixtures/`, `performance/`, `smoke/`). Zero scripts, tests, or workflows reference `test/` (only prose in `src/ts/tests/README.md:4`). Conversely, `tests/` holds `tests/corpus/` (`244` files), `tests/experiments/` (`85` files — actively run by `scripts/agent-test.sh:837-856`), and `tests/fixtures/` (`3` files). | **delete** `test/` (and update `src/ts/tests/README.md:4` to drop `test/`); **keep** `tests/` |
| `tools/` vs. `scripts/` & `dev/tools/` | `tools/`: `5` files (`0.01 MB`); `scripts/`: `1,134` files (`8.83 MB`); `dev/tools/`: `32` files (`0.48 MB`) | `tools/` contains only `tools/docs/{.gitignore,README.md,build.sh,requirements.txt,serve.sh}` (`mkdocs==1.6.1`). `tools/docs/requirements.txt` is explicitly pinned in `scripts/sbom-survey/tiers.toml:52` and tested in `scripts/sbom-survey/tests/test_discovery.py:188,196`. `tools/docs/README.md` has stale `0.6.0` prose. | **keep** `tools/docs/` in Slice 10/20 (or move to `scripts/docs/` in Slice 30 with synchronized `sbom-survey/tiers.toml` + `test_discovery.py` updates; scrub `0.6.0` note in `tools/docs/README.md`) |
| `experiments/` vs. `dev/experiments/` | `experiments/`: `686` files (`14.08 MB`); `dev/experiments/`: `544` files (`8.43 MB`) | `experiments/` (`399` `runs/`, `130` `configs/`, `47` `attempts/`, `87` root `.py`/`.md`/`.json`, `15` `sdk_drivers/`, `4` `comp_drivers/`) is actively referenced by `scripts/check-track-runner.sh`, `scripts/agent-test.sh:837-847` (`tests/experiments/` imports `experiments.*`), `scripts/release/slice75-global-native.sh:52`, `scripts/pinned-override-rot.json:84`, `scripts/security/gitleaks-current.toml:20,34`, and `0.8.35/scope.md`. It sits outside `dev/`. | **keep** `experiments/` harness/configs/drivers for `0.8.35` (optional Slice 40/0.8.35 review for `experiments/runs/` [`4.65 MB`] & `attempts/` [`4.73 MB`]); prune `dev/experiments/` per § 3 |
| `data/` (`data/0.8.26/`) | `4` files (`<0.01 MB`) | `data/README.md` + `data/0.8.26/{,qualification-evidence/,qualification-evidence/slice-90/}README.md`. Explicitly referenced by `scripts/check-runtime-checkpoints.py:67` (`DURABLE_SLICE90_BUNDLES = Path("data/0.8.26/qualification-evidence/slice-90")`) and `scripts/tests/test_runtime_checkpoint.py:309,359,365,396`, and anchors gitignored `77.92 MiB` Slice 90 host-local evidence. | **keep** `data/` |

---

## 3. `dev/` Breakdown by Subdirectory & Target Math (`< 400` Files / `< 10 MB`)

### 3.1 Complete `dev/` Subdirectory Inventory (`11,521` files, `408.21 MB`)

| Subdirectory | Files | Size (MB) | Active Code / Gate / Workflow Dependencies | Classification | Post-Prune Target (Files / MB) |
| --- | ---: | ---: | --- | --- | --- |
| `dev/plans/` | 9,997 | 385.85 | `release-state-*.json` (`check-public-doc-truth.py`, `check-release-state-views.sh`, `release-current.py`, `check-design-refs.sh`, `check-runtime-checkpoints.py`); `STATUS-*.md` (`check-board-currency.sh`); `lint-findings.sh`; `lint-plan-anchors.sh`; `slice-90` / `slice-103` / `slice-130` / `slice-135` / 3 `runs/` files (see § 3.2) | **prune-partial** | `~66–80` / `~2.10` |
| `dev/experiments/` | 544 | 8.43 | `agent-test.sh` runs `0.8.29-slice100-checkpoint` (`9`), `0.8.29-slice30-measurements` (`224` files: `219 .py`, `4 .json`, `1 .md`), `agent-remeasure/tests` (`11`); `cuda-cpu-nonuse.py`, `slice30_d_overlap.rs`, `slice30_g_observer.rs`, `slice30_d_measure/entry.rs` read `0.8.29-slice30-measurements/`; `fathomdb-engine/Cargo.toml:996` `[[example]]` points at `slice70-qualification/stress_compare.rs`; `gitleaks-current.toml` lists `code-markers-eval/out/*.jsonl` | **prune-partial** (delete `299` unreferenced files / `6.76 MB`; relocate or retire `245` test-coupled files out of `dev/` in Slice 40 to clear `< 400` budget) | `0` (relocated) or `245` / `1.67` |
| `dev/design/` | 243 | 3.89 | `check-design-lifecycle.py`, `check-architecture-authority.py`, `commission-manifest.sh` (`DESIGN_ROOTS`). `29` `maintained` docs + `2` JSON catalogs (`document-lifecycle.json`, `current-owner-authority.json`) + `3` `evidence_only` refs + `209` historical/proposal/reference/experiment/superseded/deferred/schema/sub-ledger files | **prune-partial** | `27` / `~0.42` (`≤25` maintained + 2 catalogs) |
| `dev/performance-benchmarking/` | 147 | 0.85 | `check-track-runner.sh` checks 6 core docs + `tracks/*.md` (`21` files); `gitleaks-current.toml:20` lists `gauntlet-v1.2/results/...record.json` | **prune-partial** (keep `check-track-runner.sh` + gitleaks-allowlisted files, or move with `experiments/`) | `~28` / `~0.20` (or `0` if moved) |
| `dev/inspector/` | 136 | 1.33 | `src/inspector/README.md`, `local-ci.sh:162`, `local-release.py:155`, `release-state-0.8.31.json` (`ROADMAP.md`) | **prune-partial** (prune `plans/0.1/`, `plans/0.2.0/`, `evaluations/`; keep `~6` core docs + update `src/inspector/README.md` links) | `~6` / `~0.08` |
| `dev/adr/` | 108 | 0.88 | Authoritative ADR index & decisions (`AGENTS.md` § 1; `commission-manifest.sh`; `check-design-lifecycle.py`) | **keep** | `108` / `0.88` |
| `dev/archive/` | 56 | 0.76 | Frozen historical archives (only `lint-plan-anchors.sh` comment / `.markdownlint-cli2.jsonc`) | **delete** (in git history) | `0` / `0.00` |
| `dev/notes/` | 47 | 0.66 | `fathomdb-quality-testing-roadmap.md` (`AGENTS.md` § 1), `ac013-ac019-canonical-scale-policy.md` (`.github/workflows/perf-canonical.yml`), `pyo3-0.28-upgrade-plan.md` (`release.yml`) | **prune-partial** (keep `~6` active notes; delete `41` dated notes) | `~6` / `~0.08` |
| `dev/deps/` | 36 | 0.06 | Stale dependency snapshots (zero code/CI/script references) | **delete** | `0` / `0.00` |
| `dev/tools/` | 32 | 0.48 | Live: `md_neutrality_guard.py`, `md-fix-corruption-ledger.md`, `module-boundary-gate/` (`5`), `module-boundary-policy.txt`, `mermaid/` (`9`), `onnx/` (`4`), `surface_comparator.py`, `slice80_*.py` (`2`). Unreferenced: `slice45/50/60/76` + `dev/tools/tests` (`8`) | **prune-partial** | `~24` / `~0.38` |
| `dev/release/` | 31 | 0.02 | `release.yml`, `check-cuda-release-contract.py`, `scripts/tests/` fixtures (`cargo-skew`, `cargo-publish-if-new`, `co-tagging`) | **keep** (CI/release-test fixtures) | `31` / `0.02` |
| `(dev-root)` | 23 | 1.14 | Live: `README.md`, `ROADMAP.md`, `hygeine-roadmap.md` (rename `hygiene-roadmap.md`), `architecture.md`, `acceptance.md`, `needs.md`, `traceability.md`, `requirements.md`, `platform-capabilities.json`, `learnings.md`, `experiments-ledger.md`, `todos-and-considerations-ledger.jsonl` + `.seq`, `test-plan.md`. Stale: `DOC-INDEX.md` (`65 KB`), `AGENT-HARNESS-EXTRACTED-*`, `agent-harness-bootstrap-prompt.md`, `memex-note-on-0.6.0.md`, `release-policy.md`, `security-review.md`, `tegra-platform-reference.md`, `update-docs.md` | **prune-partial** (also fix `hygeine-roadmap.md` typo) | `~15` / `~0.95` |
| `dev/fixtures/` | 13 | 1.58 | Rust/Python/TS conformance JSONs + `golden-0.8.30-schema37.sqlite` + `golden-0.8.31-schema38.sqlite` + `ci.yml:270-272` | **keep** | `13` / `1.58` |
| `dev/profiling/` | 13 | 0.05 | Historical `0.6.x`/v0.5 profiling notes (zero active refs) | **delete** | `0` / `0.00` |
| `dev/perf-history/` | 10 | 0.004 | `fathomdb-cli/tests/perf_regression_check.rs`, `.github/workflows/perf-canonical.yml` | **keep** | `10` / `0.004` |
| `dev/interfaces/` | 8 | 0.57 | Public contracts (`AGENTS.md` § 1, `field_census.rs`, `governed_surface.rs`, `check-design-lifecycle.py`); refactor to `≤ 35 KB` each in Slice 30 | **keep** (refactor Slice 30) | `8` / `~0.25` |
| `dev/long-file-investigation/` | 8 | 0.08 | Historical refactor investigation (zero active refs) | **delete** | `0` / `0.00` |
| `dev/roadmap/` | 8 | 0.06 | Superseded `0.8.0`–`0.8.5` roadmaps (zero active refs) | **delete** | `0` / `0.00` |
| `dev/agent-tools/` | 7 | 0.17 | `ledgerwatch`, `ledgerwrite`, `codex-nostdin.sh` (`check-transcript-hygiene.sh`) | **keep** | `7` / `0.17` |
| `dev/steward/` | 7 | 0.58 | `steward-ledger.jsonl` + `.seq` (`check-ledgers.sh`); 5 retired Steward prose docs (`tooling-port-*`, `branch-protection*`, `README.md`) | **prune-partial** (keep ledger + `.seq`; delete 5 retired Steward docs) | `2` / `0.56` |
| `dev/doc-index/` | 6 | 0.11 | Bloated/stale split indexes (zero code/gate refs) | **delete** | `0` / `0.00` |
| `dev/prototypes/` | 5 | 0.04 | One-off `l2-router` prototype (zero active refs) | **delete** | `0` / `0.00` |
| `dev/progress/` | 5 | 0.07 | Frozen `0.6.x` logs (`AGENTS.md` § 9, `verify-release-gates.sh:140` comment) | **archive** / **keep** (`0.6.0.md` only = `1` file, or delete with `AGENTS.md` update) | `0–1` / `0.00–0.05` |
| `dev/research/` | 5 | 0.23 | Historical market/router/memstatus research (`.github/dependabot.yml` mentions `dev/research/**` in comment) | **delete** | `0` / `0.00` |
| `dev/agent-memory/` | 4 | 0.01 | Active durable cross-harness operational memory (`AGENTS.md` § 1) | **keep** | `4` / `0.01` |
| `dev/agents/` | 4 | 0.01 | Obsolete agent prompt definitions (`dep-auditor`, `learnings-harvester`, `prose-harvester`) | **delete** | `0` / `0.00` |
| `dev/corpus-survey/` | 4 | 0.08 | Historical corpus survey docs/script (zero active refs) | **delete** | `0` / `0.00` |
| `dev/corpus-creation/` | 3 | 0.05 | Historical corpus creation docs (zero active refs) | **delete** | `0` / `0.00` |
| `dev/ledger/` | 2 | 0.13 | `refactor-background-check-ledger.jsonl` + `.seq` (sidecar-checked by `check-ledgers.sh` if present; unreferenced otherwise) | **delete** (historical refactor ledger) | `0` / `0.00` |
| `dev/turso-watch/` | 2 | 0.01 | Dated `2026-06-21` Turso gap note (zero active refs) | **delete** | `0` / `0.00` |
| `dev/vector-bench-corpora/` | 2 | 0.01 | `vec1bench/datasets.json` (`include_str!` in `vec1bench_corpora.rs`, `scripts/vec1bench/prepare.py`) | **keep** | `2` / `0.01` |
| `dev/acceptance-rowsets/` | 1 | 0.003 | `AC-040a-doctor-verb-set.md` (zero active refs) | **delete** | `0` / `0.00` |
| `dev/interface-inventory/` | 1 | 0.001 | `README.md` stub (zero active refs) | **delete** | `0` / `0.00` |
| `dev/releases/` | 1 | 0.005 | `0.8.0.md` duplicate note (zero active refs) | **delete** | `0` / `0.00` |
| `dev/scripts/` | 1 | 0.01 | `ir_c_ce_latency.py` (zero active refs) | **delete** | `0` / `0.00` |
| `dev/templates/` | 1 | 0.005 | `psd-template.md` (zero active refs) | **delete** | `0` / `0.00` |
| **TOTAL** | **11,521** | **408.21** | | | **~337** / **~7.71 MB** *(with relocations)* |

### 3.2 `dev/plans/` Breakdown (`9,997` files, `385.85 MB`)

| Subtree / Group | Files | Size (MB) | Composition & Linter/Test Couplings | Disposition |
| --- | ---: | ---: | --- | --- |
| `0.8.27/` | 6,915 | 309.70 | `prework/` (`15`), `slice-execution-contract.md` (`1`), `features/` (`6,899`). **`slice-135/` alone is `6,600` files / `277.75 MB`** (`results/` `6,498` files / `274.26 MB` — committed `consumer.bin` `17.8 MB`, `.whl` `37.0 MB`, `.tgz` `31.7 MB`, `.gz` `94.5 MB`, `.sqlite` `11.8 MB`, `33` `Cargo.lock` files). `slice-140/` (`11.83 MB`), `slice-30/` (`10.24 MB`), `slice-115/` (`7.85 MB`). **Couplings:** `slice-90/` (`23` files, `0.39 MB`) is checked by `check-runtime-checkpoints.py`, `d27-runtime-*.py`, `test_d27_*.py`, `test_runtime_checkpoint.py`, `test_slice90_root_reconciliation.py`; `slice-103/windows_erasure_probe.py` by `src/python/tests/test_windows_erasure_probe_contract.py`; `slice-130/pre-move-python-surface.json` by `src/python/tests/test_slice130_package_boundary.py`; `slice-135/` protocol JSONs + results by `scripts/tests/test_slice135_*.py` & `.github/workflows/ci.yml:243`; `slice-115/` by `scripts/slice115_runner.py`. | **delete** `6,915` files after Slice 20/40 test decoupling (relocate `slice-103`/`slice-130` test inputs to `src/python/tests/fixtures/`; update `check-runtime-checkpoints.py` + `d27`/`slice135` tests or keep minimal `slice-90` JSON receipts in `dev/fixtures/`) |
| `runs/` | 1,509 | 58.36 | `STATUS-*.md` (`34` files, `0.85 MB`); `codex/` (`140` files, `34.28 MB`); `0.8.25-slice-*` (`380` files); `0.8.27-slice-*` (`203` files); `0.8.28-*` (`352` files); `420` root-level logs/JSONs. **Couplings:** `STATUS-0.8.20..0.8.32.md` (`12` boards) are linked by `release-state-*.json`; **3 Rust tests read files here at runtime:** `cross_backend_calibration.rs` (`0.8.18-slice-0-cross-backend-calibration.md`), `slice19_measurement.rs` (`0.8.22-slice-19-join-index-measurement-20260808.json`), and `pr_g10_reranker.rs` + `slice30_graph_arm.rs` (`IR-C-recall-cdf.json`). | **prune-partial**: keep `STATUS-0.8.20..0.8.32.md` (`12` files, `0.35 MB`; or all `34` `STATUS-*.md`, `0.85 MB`); relocate the 3 Rust-test JSON/MD inputs to `dev/fixtures/`; **delete** remaining `1,472` run dumps (`57.5 MB`) |
| `prompts/` | 253 | 2.49 | Historical one-shot orchestrator/steward prompts (`0.6.1`–`0.8.31`) + `RELEASE-AND-SLICE-PLANNING-TEMPLATE.md`. Only `0.8.20` `design_refs` cites `LIBRARY-BUMP-STEWARD.md`, and `commission-manifest.sh` references 3 deprecated template paths (`0.8.x-RELEASE-ORCHESTRATOR-HANDOFF.md`, `LIBRARY-BUMP-ORCHESTRATOR-TEMPLATE.md`, `0.8.0-SLICE-TEMPLATE.md`) that `AGENTS.md` § 7 already deprecates. | **prune-partial**: keep `RELEASE-AND-SLICE-PLANNING-TEMPLATE.md` (+ 3 `commission-manifest.sh` templates only until manifest script updated); **delete** `249` historical prompts |
| `0.8.24/` | 70 | 0.32 | Closed release prework/feature artifacts | **delete** |
| `0.8.25/` | 331 | 1.67 | Closed release prework/feature artifacts (`175` files cited in `release-state-0.8.25.json` `design_refs`; `verify-slice85-manifest.py` is self-contained in `scripts/tests/test_slice85_final_gate.py`) | **delete** (after scoping `check-design-refs.sh` to unclosed / `>= 0.8.32` releases) |
| `0.8.26/` | 121 | 0.72 | Closed release prework/feature artifacts | **delete** |
| `0.8.28/` | 207 | 4.85 | Closed release artifacts (`research/data/*.{csv,html,json}` up to `773 KB`); `src/conformance/context-pack-fixtures.json` & `fathomdb-embedder/Cargo.toml` cite in comments only | **delete** (after scoping `check-design-refs.sh`) |
| `0.8.29/` | 231 | 2.37 | Closed release artifacts (`design_refs` in `release-state-0.8.29.json`; `scripts/cudarc-fathomdb-lock-set.json` cites `slice-140/design.md` as doc pointer) | **delete** (after scoping `check-design-refs.sh`) |
| `0.8.30/` | 51 | 0.63 | Closed release artifacts (`docs/embedder.md:552` & `docs/release-notes/0.8.30.md:91` link GitHub tag URL, not local path; `design_refs` in `release-state-0.8.30.json`) | **delete** (after scoping `check-design-refs.sh`) |
| `0.8.31/` | 42 | 0.84 | Closed release artifacts (`design_refs` in `release-state-0.8.31.json`) | **delete** (after scoping `check-design-refs.sh`) |
| `0.8.32/` | 41 | 1.13 | Most recent published release (`v0.8.32`); `design_refs` in `release-state-0.8.32.json` | **keep** (or **prune-partial** raw JSONs `scope-schema-results.json` `266 KB`, `paired-latency-report.json` `34 KB` after Slice 20) |
| `0.8.33/` | 5+ | 0.04+ | Active release (`plan.md`, `scope.md`, `HANDOFF-*`, `rolled-forward-public-oss-scope.md`, `prework/*`) | **keep** |
| `0.8.34/`, `0.8.35/`, `0.9.0/` | 5 | 0.02 | Queued forward release plans (`plan.md`, `scope.md`, `backlog.md`) | **keep** |
| `refactor-background-check/` | 122 | 0.60 | Historical refactor scratch (`dev_requirements_md.txt` pip alert source) | **delete** |
| `memex-0.6.0-collaboration/` | 7 | 0.05 | Historical `0.6.0` collaboration notes | **delete** |
| `(plans-root)` | 87 | 2.05 | `12` `release-state-0.8.*.json` (`0.48 MB`) — **MUST KEEP** (`check-public-doc-truth.py`, `check-release-state-views.sh`, `release-current.py`, `check-runtime-checkpoints.py`, `check-design-refs.sh`). `75` top-level `.md` files (`1.57 MB`) — **Couplings:** `lint-findings.sh` reads `0.8.6-0.8.16-PROGRAM-SEQUENCING.md`; `lint-plan-anchors.sh` requires `>= 1` `status: ACTIVE` top-level `dev/plans/*.md`; `check-c1-conformance.sh` references `plan-0.8.20.md` in default comment/var. | **prune-partial**: keep `12` `release-state-*.json` + `README.md` + `0.8.6-0.8.16-PROGRAM-SEQUENCING.md` + `0.8.29-0.8.33-experimental-review-schedule.md` (`ACTIVE` anchor guard); **delete** remaining `72` old top-level plan `.md`s |

### 3.3 `dev/design/` Breakdown (`243` files, `3.89 MB`)

`dev/design/` holds `237` `.md` files cataloged in `dev/design/document-lifecycle.json` (`check-design-lifecycle.py`) plus `6` non-`.md` files (`current-owner-authority.json`, `document-lifecycle.json`, `0.8.23-scale-artifact{,-v2}.schema.json`, `record-lifecycle-protocol/OPP-12-sub-ledger.jsonl{,.seq}`):

- **`maintained` (`29` files, `0.48 MB`):** Indexed in `dev/design/README.md` (`actuation.md`, `bindings.md`, `cross-cutting-change-checklist.md`, `embedder.md`, `engine.md`, `errors.md`, `explicit-maintenance-erasure/{contract,production-design}.md`, `fathomdb-data-plane-architecture-v2.md`, `gpu-eval-activities-policy.md`, `lifecycle.md`, `mcp-adapter/{design,requirements}.md`, `migrations.md`, `nested-source-projections.md`, `op-store.md`, `perf-gates.md`, `perf-regression-detection.md`, `pinned-override-rot-guard.md`, `projections.md`, `README.md`, `recovery-0.8.25.md`, `recovery.md`, `release.md`, `retrieval-result-limits.md`, `retrieval.md`, `scheduler.md`, `temporary-serial-rust-workspace-release-gate.md`, `vector.md`).
- **Non-maintained (`208` `.md` files, `3.41 MB`):** `94` `historical`, `58` `proposal`, `29` `reference`, `15` `experiment`, `10` `superseded`, `2` `deferred`.
- **Constraint check:**
  1. `current-owner-authority.json` cites `3` non-maintained docs under `evidence_only` (`0.8.18-slice-5-vector-equivalence-probe.md`, `0.8.23-embedding-configuration-feedback.md`, `mcp-adapter/conformance-0.8.29.md`); deleting those requires updating `current-owner-authority.json` (and `check-design-lifecycle.py` allows empty `evidence_only: []`).
  2. `R33-03` requires **`≤ 25` live `dev/design/` docs** (currently `29` `maintained`). Four pairs are straightforward consolidations/retirements:
     - Merge `recovery-0.8.25.md` (`2 KB`) into `recovery.md`.
     - Merge `retrieval-result-limits.md` (`6 KB`) into `retrieval.md`.
     - Merge `temporary-serial-rust-workspace-release-gate.md` (`13 KB`) into `release.md` (or retire if gate removed).
     - Fold `explicit-maintenance-erasure/production-design.md` into `contract.md` (or `gpu-eval-activities-policy.md` into `embedder.md`).
     That brings `dev/design/` to **`25` maintained `.md` + `2` JSON catalogs = `27` tracked files (`~0.42 MB`)**.

### 3.4 Post-Pruning `dev/` Projection (`< 400` Files & `< 10 MB` Feasibility)

A critical finding of this audit is the **strict arithmetic** of `R33-03` (`< 400` files, `< 10 MB`):

- **Base non-negotiable `dev/` core** (`adr/` `108` + `release/` `31` + `fixtures/` `13` + `perf-history/` `10` + `interfaces/` `8` + `agent-tools/` `7` + `agent-memory/` `4` + `steward/` `2` + `vector-bench-corpora/` `2` + `dev-root` `15` + `design/` `27` + `tools/` `24`) = **`251` files / `~4.89 MB`**.
- Add **`dev/plans/`** (`12` `release-state-*.json` + `12`–`34` `STATUS-*.md` + `0.8.32` + `0.8.33` + `0.8.34`/`0.8.35`/`0.9.0` + `3` root/guard files; pruning `0.8.32` prework/raw JSONs or keeping slim `0.8.32`) = **`~66–80` files / `~2.10 MB`**.
- Add pruned `dev/notes/` (`~6` files, `0.08 MB`) + pruned `dev/inspector/` (`~6` files, `0.08 MB`) + pruned `dev/performance-benchmarking/` (`~28` files, `0.20 MB`, or moved to `experiments/`) = **`~40` files / `~0.36 MB`**.
- **Projected total if `dev/experiments/` (`245` test-coupled files) is relocated out of `dev/` (e.g., to `tests/` or retired in Slice 40):** **`~357–371` tracked files and `~7.35 MB`** — comfortably clearing **both `< 400` files and `< 10 MB`**.
- **Conversely, if `dev/experiments/0.8.29-slice30-measurements` (`224` files) stays under `dev/`**, `dev/` remains `~580+` files (`~9.0 MB`) and **cannot** meet `< 400` files without relocating/retiring that suite.

---

## 4. Dead Experiment Binaries in `src/`

All `[[bin]]` and `[[example]]` targets under `src/rust/crates/` were audited:

| Target | LOC / Size | Active References | Disposition |
| --- | ---: | --- | --- |
| `src/rust/crates/fathomdb-tc5-benchmark/src/bin/scope_schema_experiment.rs` | 3,989 LOC (`163,842` B) | One-off `0.8.32` Slice 10 (`WP-10D`) benchmark for `ADR-0.8.32-caller-scope-isolation.md`. Auto-discovered `src/bin/` target (not declared in `fathomdb-tc5-benchmark/Cargo.toml`). Zero references in `scripts/`, `tests/`, `.github/`, or `src/`. Results are durably recorded in `ADR-0.8.32-caller-scope-isolation.md`. | **delete** (Slice 20; workspace `cargo build`/`test`/`clippy` stay green; `rusqlite`, `fathomdb-schema`, `serde`, `tempfile` remain used by `fathomdb-dmflakey-harness.rs` and `main.rs`) |
| `src/rust/crates/fathomdb-tc5-benchmark/src/bin/fathomdb-dmflakey-harness.rs` | 2,253 LOC (`82,715` B) | **Active** (`scripts/run-dmflakey-campaign.sh`, `8` unit tests, `dev/design/cross-cutting-change-checklist.md:145`). | **keep** |
| `src/rust/crates/fathomdb-tc5-benchmark/src/main.rs` | 1,327 LOC (`48,519` B) | **Active** TC-5 GPU benchmark binary (`tc5-benchmark` feature, `scripts/set-version.sh`, `experiments/tc5_gpu_v2.py`). | **keep** |
| `src/rust/crates/fathomdb-cli/src/bin/perf-regression-check.rs` | 565 LOC | **Active** (`.github/workflows/perf-canonical.yml:196`, `dev/perf-history/`). | **keep** |
| `src/rust/crates/fathomdb-engine/Cargo.toml:996` (`[[example]] slice70_stress_compare`) | — | Points directly to `../../../../dev/experiments/slice70-qualification/stress_compare.rs`. Deleting `dev/experiments/slice70-qualification/` breaks `cargo check --all-targets` unless this `[[example]]` entry is removed in lockstep. | **remove `[[example]]` entry** when pruning `dev/experiments/slice70-qualification/` (Slice 20) |
| `src/rust/crates/fathomdb-engine/examples/slice30_d_measure/entry.rs:60` | — | Uses `include_str!(".../dev/experiments/0.8.29-slice30-measurements/d-cells.json")`. | **keep** (or update path if `0.8.29-slice30-measurements/` moves out of `dev/` in Slice 40) |
| `src/rust/crates/fathomdb-mcp/examples/{locomo_load.rs,locomo_eval/}` | — | Already `exclude`d from crates.io package (`fathomdb-mcp/Cargo.toml:13`), referenced by `experiments/mcp_agent_loop.py`. | **keep** (defer `experiments/` move to `0.8.35`) |

---

## 5. Proposed `scripts/check-dev-hygiene.sh` Budget Rules

Wire `scripts/check-dev-hygiene.sh` (with TDD fixture tests in `scripts/tests/test_check_dev_hygiene.sh`) into `scripts/agent-lint.sh`:

1. **Vacuous-pass guard (TC-37):** Fail non-zero if `git ls-files -z -- dev/` returns `0` files.
2. **Total `dev/` tracked file cap:** `<= 399` tracked files (`< 400`).
3. **Total `dev/` tracked byte cap:** `<= 10_485_760` bytes (`< 10 MiB`).
4. **`dev/design/` live-doc budget:**
   - Count of `"class": "maintained"` in `dev/design/document-lifecycle.json` `<= 25`.
   - Total tracked files under `dev/design/` `<= 30` (25 maintained + 2 JSON catalogs + small margin).
5. **`dev/interfaces/` per-file size cap:** Every `dev/interfaces/*.md` `<= 35_840` bytes (`≤ 35 KiB`, enforced after Slice 30 refactor).
6. **Binary / raw-dump / lockfile ban under `dev/plans/**`:** Reject any tracked file matching `*.bin`, `*.whl`, `*.tgz`, `*.tar.gz`, `*.gz`, `*.sqlite`, `*.sqlite3`, `*.jsonl`, `*.profdata`, `*.lcov`, `*.bundle`, `*.mi`, `*.log`, `*.csv`, `*.html`, or `Cargo.lock` (`dev/plans/**` must never accumulate `slice-135`-style dumps again).
7. **Root stray-file guard:** Verify tracked top-level files at repo root match an explicit allowlist of config/docs (`AGENTS.md`, `README.md`, `ROADMAP.md`, `CHANGELOG.md`, `LICENSE`, `Cargo.toml`, `Cargo.lock`, `package.json`, `package-lock.json`, `mkdocs.yml`, `deny.toml`, `lychee.toml`, `.gitignore`, `.gitattributes`, `.markdownlint*.jsonc`, `.nvmrc`, `.prettier*`, `.shellcheckrc`, `.cargo`, `rust*.toml`), failing on stray `*.md` / `*.txt` working files.

---

## 6. Numbered Proposals (`S2-01`–`S2-12`)

| ID | Proposal | Understood (H/M/L) | Risk (H/M/L) | Effort (S/M/L) | Recommendation (include / postpone / reject) | Target Slice |
| --- | --- | --- | --- | --- | --- | --- |
| `S2-01` | Delete repo-root stray working files (`0.8.23-release-todo.md`, `CORPUS-01-supersession-questions.txt`, `plan-slice-85-recovery.md`, `plan-slice-85-review.md`). | H | L | S | **include** | Slice 10 |
| `S2-02` | Delete empty top-level `test/` directory (5 stub READMEs) and scrub its prose mention in `src/ts/tests/README.md:4`; keep `tests/`. | H | L | S | **include** | Slice 10 |
| `S2-03` | Keep `data/` (`data/0.8.26/` checkpoint anchor) and keep `tools/docs/` (or relocate to `scripts/docs/` in Slice 30 with synchronized `sbom-survey` config/tests + `0.6.0` prose refresh); keep `experiments/` for `0.8.35`. | H | L | S | **include** | Slice 10 / 30 |
| `S2-04` | Delete unreferenced one-off experiment binary `src/rust/crates/fathomdb-tc5-benchmark/src/bin/scope_schema_experiment.rs` (`3,989` LOC); keep `fathomdb-dmflakey-harness.rs` and `main.rs`. | H | L | S | **include** | Slice 20 |
| `S2-05` | Decouple active code/tests/linters from `dev/plans/` sediment before deletion: relocate `slice-103/windows_erasure_probe.py`, `slice-130/pre-move-python-surface.json`, and 3 Rust-test-pinned `dev/plans/runs/` files (`IR-C-recall-cdf.json`, `0.8.22-slice-19-join-index-measurement-20260808.json`, `0.8.18-slice-0-cross-backend-calibration.md`) to `src/python/tests/fixtures/` & `dev/fixtures/`; scope `scripts/check-design-refs.sh` to unclosed/`>= 0.8.32` releases; update `check-runtime-checkpoints.py` / `d27` / `slice135` test dependencies. | H | M | M | **include** | Slice 20 (pre-prune) & Slice 40 (`slice135`) |
| `S2-06` | Bulk-prune `dev/plans/` (`9,997` → `~66–80` files; `385.85 MB` → `~2.10 MB`): delete `0.8.24`–`0.8.31`, `refactor-background-check/`, `memex-0.6.0-collaboration/`, `249` historical `prompts/`, `1,472` non-STATUS `runs/` dumps, and `72` old top-level plan `.md`s while keeping all `12` `release-state-*.json`, `STATUS-*.md`, `0.8.32`–`0.9.0`, and `lint-findings.sh`/`lint-plan-anchors.sh` targets. | H | M | M | **include** | Slice 20 |
| `S2-07` | Consolidate `dev/design/` from `243` files (`3.89 MB`) to `≤ 25` `maintained` docs + `2` JSON catalogs (`27` files, `~0.42 MB`), folding 4 maintained docs (`recovery-0.8.25.md`, `retrieval-result-limits.md`, `temporary-serial-rust-workspace-release-gate.md`, and 1 erasure/GPU doc) and updating `document-lifecycle.json` + `current-owner-authority.json` in lockstep. | H | M | M | **include** | Slice 20 |
| `S2-08` | Prune unreferenced `dev/` subtrees (`archive/`, `deps/`, `profiling/`, `long-file-investigation/`, `roadmap/`, `doc-index/`, `prototypes/`, `research/`, `agents/`, `corpus-*`, `ledger/`, `turso-watch/`, `acceptance-rowsets/`, `interface-inventory/`, `releases/`, `scripts/`, `templates/`) and trim `dev/notes/`, `dev/steward/`, `dev/tools/`, `dev/inspector/`, `dev/performance-benchmarking/`, and `dev-root` (incl. `dev/hygeine-roadmap.md` → `dev/hygiene-roadmap.md`). | H | L | M | **include** | Slice 20 |
| `S2-09` | Prune `299` unreferenced files (`6.76 MB`) from `dev/experiments/` and remove `[[example]] slice70_stress_compare` from `fathomdb-engine/Cargo.toml:996`; relocate `0.8.29-slice30-measurements/` (`224` files), `0.8.29-slice100-checkpoint/` (`9`), and `agent-remeasure/` (`11`) out of `dev/` into `tests/` (or retire in Slice 40) so `dev/` clears `< 400` files (`~357–371` files, `~7.35 MB`). | H | M | M | **include** | Slice 20 (`Cargo.toml` + `299` prune) & Slice 40 (relocation) |
| `S2-10` | Keep `dev/adr/` (`108`), `dev/agent-memory/` (`4`), `dev/agent-tools/` (`7`), `dev/fixtures/` (`13`), `dev/release/` (`31`), `dev/perf-history/` (`10`), `dev/vector-bench-corpora/` (`2`), and `dev/interfaces/` (`8`, refactored to `≤ 35 KB` each in Slice 30). | H | L | S | **include** | Slice 20 / 30 |
| `S2-11` | Implement TDD-tested `scripts/check-dev-hygiene.sh` (enforcing `< 400` files, `< 10 MiB`, `≤ 25` maintained `dev/design/` docs, `≤ 35 KiB` `dev/interfaces/*.md`, banned `dev/plans/**` dump extensions, and root allowlist) wired into `scripts/agent-lint.sh`. | H | L | S | **include** | Slice 20 |
| `S2-12` | Prune `experiments/runs/` (`399` files, `4.65 MB`) and `experiments/attempts/` (`47` files, `4.73 MB`) under top-level `experiments/`. | M | M | S | **postpone** (`0.8.35`) | `0.8.35` (competitive benchmarks scope) |
