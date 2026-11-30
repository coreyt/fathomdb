---
title: 0.8.34 Prework Slice 8 — CUDA Version Review, Overflow-Chunking Tripwires & ADR Index Audit
status: DRAFT
target_release: 0.8.34
slice: 8
date: 2026-11-30
---

# Slice 8 — Mandatory Release-Planning Policy Checks (`0.8.34`)

Read-only audit of `/mnt/data/worktrees/fathomdb-0.8.34` (`dev/0.8.34` @ `b454b9534`), paired with a `2026-11-30` primary-source web check per `AGENTS.md` § 1, `dev/design/cuda-version-support-review.md`, `dev/adr/ADR-0.8.28-cuda-version-support-policy.md`, `dev/adr/ADR-0.6.0-decision-index.md`, `dev/adr/ADR-0.8.26-breaking-v1-contract-and-fresh-database-boundary.md`, and `dev/adr/ADR-0.8.31-cli-pypi-wheel-and-37-to-38-upgrade.md`. No files, drivers, or host settings were modified.

Epistemic labels: **MEASURED** (verified directly in `/mnt/data/worktrees/fathomdb-0.8.34` or local host outputs), **REPORTED** (retrieved via `search_web` on `2026-11-30`), **INFERRED** (auditor synthesis), **UNKNOWN** (unavailable without direct ClickHouse SQL / GitHub REST API / PyPI JSON shell access).

---

## 1. `0.8.34` CUDA Version Support Review (`dev/design/cuda-version-support-review.md`)

### 1.1 Prior Review & Baseline State

- Baseline adoption records cited in `dev/design/cuda-version-support-review.md:13-16` (`dev/plans/0.8.28/features/slice-31/research/cuda-version-adoption.md` and `cuda-version-support-proposal.md`) plus `0.8.32/prework/slice-8.md` and `0.8.31/cuda-delivery-plan.md` were pruned from `HEAD` in `0.8.33` Slice 20 (`2b750478b`, `2026-11-29`; preserved in Git history). On `HEAD`, the prior `2026-11-24` review summary lives in `dev/plans/0.8.32/plan.md:59-80`, and `dev/plans/0.8.34/plan.md` currently lacks the mandatory `"CUDA version review"` paragraph required by `AGENTS.md` § 1 and `dev/design/cuda-version-support-review.md:61-63`.
- Open CUDA ledger follow-ups in `dev/todos-and-considerations-ledger.jsonl`: `TC-d244fe8e-4f77-4fd3-966b-a6d6308c82d7` (`seq: 376`, CUDA 13 artifacts + compiler `6111901` audit), `TC-b267d940-1add-4d08-a596-a7669ae4a500` (`seq: 378`, Tegra CUDA 13 qualification), `TC-48442a08-8feb-4776-930a-d6496d627440` (`seq: 377`, quantitative CUDA-adoption tests), and `TC-cab4c8d7-0ea1-426c-9166-22ebd4cc4fc9` (`seq: 375`, CUDA-loss reset qualification).

### 1.2 Usage Data Refresh (`2026-11-30`)

**Signals `UNKNOWN` without direct SQL / REST API shell access:**

- ClickPy monthly shares (`sql-clickhouse.clickhouse.com`, `pypi.pypi_downloads_per_day_by_version`), `pepy.tech` 91-day per-version breakdowns, comparable cross-major `nvidia-cuda-runtime` vs. `-cu12` PyPI denominators, GitHub release-asset download-count splits (`ggml-org/llama.cpp`, `ollama/ollama`), and live FathomDB consumer driver distribution remain **UNKNOWN**.

**Observed Ecosystem Signals (`2026-11-30`):**

| Signal | Label | Observation (`2026-11-30`) | Source / Path |
| --- | --- | --- | --- |
| PyPI runtime headlines | **REPORTED** | `nvidia-cuda-runtime-cu12`: ~321k/day, ~3.1M/wk, ~15.68M/mo; `nvidia-cublas-cu12`: ~396k/day, ~3.91M/wk, ~18.83M/mo (vs. `nvidia-cublas-cu11` ~1.6M/mo). `nvidia-cuda-runtime-cu13` is a deprecated `0.0.1` redirect stub (CUDA 13 uses `nvidia-cuda-runtime`). | `pypistats.org` / `pypi.org` (`2026-11-30`) |
| PyTorch defaults | **REPORTED** | `torch 2.15.0` remains latest stable (`2.16` targeted `2026-12-17`); standard Linux wheels target CUDA `13.2` (`cu132`) / `13.4` (`cu134`) alongside `12.8`, with `12.6` wheels dropped after `2.14`. | `pytorch.org` / `pypi.org` (`2026-11-30`) |
| NVIDIA toolkits & drivers | **REPORTED** | Latest toolkit remains **CUDA 13.5** (`R620` LTSB, EOL Sept 2029). Minor compatibility: `13.x` >= `R580`, `12.x` `525`–`<580`. `R580` LTSB (EOL June 2028) remains the final branch supporting Maxwell/Pascal/Volta. | NVIDIA CUDA Release Notes / Driver Matrix (`2026-11-30`) |
| Compiler safety (`6111901`) | **REPORTED** / **UNKNOWN** | Reconvergence bug `6111901` affects CUDA `12.8`–`13.2.1` (fixed `13.2.2`). FathomDB's shipped `12.6` predates `12.8` (**MEASURED**); exact exposure of `candle-kernels-fathomdb` on `13.0` remains **UNKNOWN**. | NVIDIA CUDA `13.2.2` Notes; `dev/plans/0.8.32/plan.md:69` |
| Jetson / JetPack | **REPORTED** | **JetPack 6.2.3** (`L4T 36.5.2`, Ubuntu 22.04, CUDA `12.6.10`) active for Orin; **JetPack 7.2.2** (`L4T 39.2.2`, Ubuntu 24.04 SBSA, CUDA `13.2.2`) current for Thor/Orin. | NVIDIA JetPack Archive (`2026-11-30`) |
| Peers | **REPORTED** | `vLLM` (`v0.33/v0.34`) primary builds are CUDA `13.0+`; `onnxruntime-gpu` (`1.27+`/`1.32.0`) defaults CUDA `13.0` + cuDNN `9.x` with separate `cuda12` packages; `llama.cpp v1.0.0` ships parallel CUDA `12` (`12.8`) and `13` (`13.5`); `Ollama v0.40.x` dropped JetPack 5 (`11.4`); `JAX` and `CuPy` retain parallel CUDA 12/13 builds. | Upstream releases / PyPI (`2026-11-30`) |
| FathomDB artifacts & pins | **MEASURED** | `CUDA_TOOLKIT_VERSION='12.6.3'` (`fathomdb-cuda-manylinux:12.6-manylinux_2_28`), `CUDA_COMPUTE_CAP_X86_64='75'` (Turing+), `CUDA_COMPUTE_CAP_TEGRA_ORIN='87'`, `CUDA_TEGRA_HOST_CUDART_LIB='/usr/local/cuda-12.6/targets/aarch64-linux/lib'`, `CUDA_RUST_VERSION='1.95.0'`. `Cargo.toml:78-86` pins `cudarc-fathomdb` (`3509cd6b`) and `candle-*-fathomdb` (`952edb7d`). | `scripts/release/cuda-artifact-contract.sh`; `Cargo.toml:78-86` |
| Test hosts (`windchill3` & Orin) | **MEASURED** | `windchill3`: `nvidia-smi` reports GPU `0,1` RTX 3090 (`8.6`), GPU `2` Quadro K620 (`5.0`, unused/display-only), driver `580.178.04`, `/usr/local/cuda-12.6/bin/nvcc` `12.6.68`. Orin (`10.83.10.13`) remains on JetPack 6 (`12.6`) per `dev/agent-memory/hardware-and-host-notes.md:7-27`. | Local `nvidia-smi` / `nvcc`; `dev/plans/0.8.34/prework/slice-0.md:33,36` |

### 1.3 Importance Ratings & Actions Assessment (`0.8.34`)

- **Importance ratings (INFERRED):** No new threshold crossed between `2026-11-24` and `2026-11-30`. All `dev/adr/ADR-0.8.28-cuda-version-support-policy.md:40-50` tiers remain **unchanged** for `0.8.34` (`11.x` none; `12.6` tier 1 shipping floor; `other 12.x` covered; `13.0` tier 1 next; `13.2` low; `13.4+` compile-check only).
- **Test hosts & tests (MEASURED/INFERRED):** `windchill3` (`580.178.04` + CUDA `12.6.68`, RTX 3090 GPU0, K620 unused) and Orin JetPack 6 (`12.6`) remain fully valid for `0.8.34`. CUDA 13 artifact delivery (`TC-d244fe8e`, `TC-b267d940`, `TC-48442a08`) stays deferred post-`0.8.35`, with zero `ADR-0.8.28` amendment needed.
- **Ready-to-paste paragraph for `dev/plans/0.8.34/plan.md`:**
  > **CUDA version review (`2026-11-30`, `prework/slice-8.md`):** Re-verified against [`ADR-0.8.28-cuda-version-support-policy.md`](../../../adr/ADR-0.8.28-cuda-version-support-policy.md) and [`cuda-version-support-review.md`](../../../design/cuda-version-support-review.md) (ClickPy SQL, `pepy.tech` 91-day splits, comparable cross-major runtime denominators, and GitHub release-asset download splits remain `UNKNOWN` without shell SQL/API access). Ecosystem posture is unchanged since `2026-11-24`: `torch 2.15.0` (`cu132`/`cu134`/`cu128`), `vLLM v0.33/v0.34`, and `onnxruntime-gpu 1.27+/1.32.0` default to CUDA `13.x`, while `llama.cpp v1.0.0`, `JAX`, `CuPy`, and NVIDIA `JetPack 6.2.3` (`12.6.10`) / `R580` LTSB (EOL June 2028) continue active CUDA 12 support; `CUDA 13.5`/`R620` LTSB and `JetPack 7.2.2` (`13.2.2`) are current. **Importance table & host posture:** All `ADR-0.8.28` tiers (`11.x` none; `12.6` tier 1 shipping floor; `other 12.x` covered; `13.0` tier 1 next; `13.2` low; `13.4+` compile-check only) remain **unchanged** for `0.8.34`; `windchill3` (`580.178.04`, `/usr/local/cuda-12.6` `12.6.68`, RTX 3090 GPU0 canonical, K620 unused) and Orin JetPack 6 (`12.6`) remain valid; CUDA 13 delivery (`TC-d244fe8e`, `TC-b267d940`, `TC-48442a08`, gated on compiler bug `6111901` kernel audit) stays deferred post-`0.8.35` with no `ADR-0.8.28` amendment required.

---

## 2. Overflow-Chunking Standing Tripwires (`T1`–`T3`) for `0.8.34`

### 2.1 File-State & Stale-Reference Finding (`MEASURED`)

- `dev/design/overflow-chunking-reevaluation.md` **does not exist on `HEAD` (`b454b9534`)** — it (along with `dev/design/long-record-embedding.md` and `dev/design/1-2M-chunk-scaling-DECISION-BRIEF.md`) was deleted in `0.8.33` Slice 20 (`2b750478b`, `2026-11-29`; preserved at `2b750478b^:dev/design/overflow-chunking-reevaluation.md`). Its active hold summary is now recorded in `dev/notes/production-readiness/vector-scaling-chunking-and-index-hold-note.md` (`b454b9534`, `2026-11-29`) and `dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md:108-114` (`PR-11`).
- **Dangling pointers on `HEAD`** still cite deleted `dev/design/overflow-chunking-reevaluation.md`:
  - `src/rust/crates/fathomdb-engine/src/fusion.rs:433,436,440` (`overflow_chunking_fusion_tripwire`)
  - `src/rust/crates/fathomdb-embedder/src/candle_bge.rs:992,996` (`overflow_chunking_embedder_tripwire`)
  - `dev/plans/0.8.34/plan.md:35`, `dev/plans/0.8.35/plan.md:34`, `dev/plans/prompts/0.8.34-start-prompt.md:18,59`
  - `dev/notes/production-readiness/vector-scaling-chunking-and-index-hold-note.md:26,33`, `dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md:109,113` (which also cite deleted `dev/design/1-2M-chunk-scaling-DECISION-BRIEF.md`).

### 2.2 Tripwire Evaluation (`T1`–`T3` on `HEAD` `b454b9534`)

| Tripwire | Criterion (`2b750478b^:dev/design/overflow-chunking-reevaluation.md` § 3) | Verification Evidence on `HEAD` (`b454b9534`) | Status (`2026-11-30`) | `0.8.34` Posture |
| --- | --- | --- | --- | --- |
| **`T1`** | Answer-level eval on session/doc stores shows loss traced to evidence past 512 wordpieces | **MEASURED:** `dev/notes/production-readiness/vector-scaling-chunking-and-index-hold-note.md:31` confirms *"Answer-level evaluation (`Tripwire T1`) has never been run"*; scheduled for `0.8.35` Tracks 1–2 (`dev/plans/0.8.35/plan.md:33-38`) and `PR-11`. | **NOT FIRED** (unmeasured) | Keep chunking parked; if personal-agent kits ship in `0.8.34`, log real record-length distributions as input for `0.8.35`. |
| **`T2`** | Fusion weights or default embedder / max sequence tokens change | **MEASURED:** `src/rust/crates/fathomdb-engine/src/fusion.rs:11,18,20,432-442` (`RRF_K = 30.0`, `RRF_WEIGHT_VECTOR = 1.0`, `RRF_WEIGHT_TEXT = 3.0`) and `src/rust/crates/fathomdb-embedder/src/candle_bge.rs:53,66,989-998` (`DEFAULT_EMBEDDER_NAME = "fathomdb-bge-small-en-v1.5"`, `MAX_SEQUENCE_TOKENS = 512`; echoed in `open.rs:2107`, `ort_bge.rs:60`), with both tripwire unit tests intact. | **NOT FIRED** | Preserve constants unchanged across `fathomdb-engine` root split and Schema 40 / `logical-export/v2`. |
| **`T3`** | Exact-scan kernel (`1–2M` brief Path A) lands | **MEASURED:** `rg` over `src/` finds `0` occurrences of `packed_popcount` / `exact_scan` / `centroid_id`; `src/rust/crates/fathomdb-engine/src/vector_storage.rs:106` uses `vec0` `chunk_size=64` (`CS64`); `10k-500k` / `E1` scaling study remains on hold (`vector-scaling-chunking-and-index-hold-note.md:14-20`). | **NOT FIRED** | Keep parked. |

- **Ledger status (`MEASURED`):** `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` in `dev/todos-and-considerations-ledger.jsonl` (`seq: 388`, `2026-11-29T13:44:53Z`) is already retargeted to `"target_release": "0.8.34"` (`0.8.33/CLOSEOUT.md:36`). Re-verify and retarget to `0.8.35` via `ledgerwrite` at `0.8.34` close.

---

## 3. ADR Index Audit & Partial-Supersession Scope for `0.8.34`

### 3.1 `dev/adr/ADR-0.6.0-decision-index.md` Integrity Audit (`MEASURED`)

- **Index completeness:** `108` rows (`103` contiguous integers `#1`–`#103` with zero gaps + `5` `'b'` IDs `7b`–`11b`) matching `106` `dev/adr/ADR-*.md` files on disk (`#10` and `#12` share `ADR-0.6.0-single-writer-thread.md`; `#65` lists `None` ADR file — note `dev/plans/0.8.28/features/slice-41/design.md` was pruned in `2b750478b`, leaving `dev/interfaces/python.md`). Zero unindexed ADR files and zero dead ADR file links.
- **Highest assigned ADR ID:** **`#103`** (`dev/adr/ADR-0.8.32-frozen-read-additive-stability-and-evidence-eligibility.md`, accepted `2026-11-26`).
- **Next available ADR IDs for `0.8.34`:** **`#104`** (and **`#105`** if Day-2 operations `Engine::backup` / `auto_vacuum=INCREMENTAL` / `doctor compact` use a separate ADR).

### 3.2 Partial-Supersession & Governance Scope for `0.8.34`

| Existing ADR | Required `0.8.34` Disposition | Exact Clauses Preserved vs. Modified | Required Lockstep Doc / Manifest Sync |
| --- | --- | --- | --- |
| **`ADR-0.8.26-breaking-v1-contract-and-fresh-database-boundary.md` (`#53`)** | **`supersedes_in_part` ONLY** | **Superseded:** fresh-database-only / no-migration / remove-upgrade-machinery clauses (`lines 54-57, 67, 84-88, 97-99`).<br>**Preserved:** (1) `CurrentOnly` default `Engine::open` admission (subject to `0.8.34/plan.md:65-67` Open HITL #1 on opt-in `migrate=True`); (2) no-parallel-V1/V2 API governance and changed-in-place V1 contract (`lines 16-52`, `dev/design/current-owner-authority.json:54` for `engine.md`); (3) `< 37` prototype refusal (`0.8.34/scope.md:131`). | Fix pre-remediation wholesale wording in `dev/plans/0.8.34/scope.md:23` (`"superseding ADR-0.8.26"`) and `dev/plans/0.8.34/plan.md:44` (`"supersedes ADR-0.8.26"`); align `dev/design/current-owner-authority.json:168` (`migrations.md`) + `ADR-0.6.0-decision-index.md:86` once `#104` lands. |
| **`ADR-0.8.31-cli-pypi-wheel-and-37-to-38-upgrade.md` (`#76`)** | **`supersedes_in_part` (Decision 2 generalized)** | **Superseded/Generalized:** Decision 2 (`lines 41-108`) expands `37 -> 38` helper to standing declarative `StepMetadata` / `MigrationChainRunner` (`37 -> ... -> SCHEMA_VERSION`, `N-2` post-`1.0`), replaces `lines 94-102` `fathomdb.logical-export/v1` planning placeholder with `fathomdb.logical-export/v2` streaming public `fathomdb export`/`import` (retaining `0.8.32`'s internal `v1` JSON seam), and permits preserving `phase = 'queued'` erasure requests across `migrate`.<br>**Preserved:** Decision 1 lockstep `fathomdb-cli` PyPI wheel (`lines 28-40`) and Decision 3 SDK enhancements (`lines 109-123`). | Update `dev/plans/0.8.34/plan.md:50,57` from `fathomdb.logical-export/v1` to `v2` (matching `0.8.34/scope.md:46` and `dev/design/schema-management/design.md:208`); update `ADR-0.6.0-decision-index.md:113`. |
| **`ADR-0.8.26-cli-derived-maintenance-boundary.md` (`#55`)** | **`supersedes_in_part` required if `fathomdb doctor compact` ships** | `#55:48-50` declares `doctor recompute-mean` a **closed, non-extensible** mutable `doctor` exception and mandates a successor decision for any new database-mutating `doctor` verb. `PR-05` (`0.8.34/scope.md:73`, `0.8.34-start-prompt.md:46`) proposes `fathomdb doctor compact` (`incremental_vacuum(N)` + `wal_checkpoint(PASSIVE)`). | Authorize `fathomdb doctor compact` explicitly in `#104` (or `#105`), and update `dev/design/recovery.md:30-53`, `dev/interfaces/cli.md:56-77`, `ADR-0.6.0-decision-index.md:88`, and `dev/design/current-owner-authority.json`. *(Also track `scripts/governed-surface-pin.json` HITL pre-authorization for `Engine::backup` and `Engine::compact`.)* |
| **Schema 40 & Coalescing (`#70`, `#102`, `#103`)** | **Extends / references cleanly** | Schema 40 drops dead `_fathomdb_migrations` and adds `_fathomdb_schema_migrations` (`TABLE_MANIFEST` + `src/inspector/src/admission.rs`) plus offline `MigrationVisibilityCoalesceGuard` (`design.md:104,108-131`). | Sync `dev/design/document-lifecycle.json:248-264` + `current-owner-authority.json` when `dev/design/schema-management/*.md` promote from `PROPOSED` to `ACTIVE`/`maintained`. |

---

## 4. Numbered Proposals (`S8-P1`–`S8-P7`)

| ID | Proposal | Understood (H/M/L) | Risk (H/M/L) | Effort (S/M/L) | Recommendation | Rationale / Target Slice |
| --- | --- | --- | --- | --- | --- | --- |
| `S8-P1` | Add the § 1.3 `"CUDA version review"` paragraph to `dev/plans/0.8.34/plan.md`, keeping `ADR-0.8.28` tiers unchanged (`12.6` tier 1 floor), `windchill3` (`580.178.04` + `/usr/local/cuda-12.6` `12.6.68`) & Orin JetPack 6 (`12.6`) unchanged, and CUDA 13 (`TC-d244fe8e`, `TC-b267d940`, `TC-48442a08`) deferred post-`0.8.35`. | H | L | S | `include` | Satisfies `AGENTS.md` § 1 and `cuda-version-support-review.md` § 3 in Slice 0 / plan finalization. |
| `S8-P2` | Pull CUDA 13 artifact delivery (`TC-d244fe8e`, `TC-b267d940`) into `0.8.34`. | H | H | L | `postpone` | Keep post-`0.8.35` (or dedicated release); `6111901` kernel-exposure audit and CloudJetson vetting are unscheduled, and `0.8.34` focuses on Tier-2 storage ops. |
| `S8-P3` | Record `T1`–`T3` = `NOT FIRED` in `0.8.34/plan.md`, protect `T2` constants (`RRF_K`, `RRF_WEIGHT_*`, `DEFAULT_EMBEDDER_NAME`, `MAX_SEQUENCE_TOKENS`) across `0.8.34` refactors, and retarget `TC-2a9f89fa` from `0.8.34` to `0.8.35` via `ledgerwrite` at `0.8.34` close. | H | L | S | `include` | Preserves standing tripwire governance (`seq: 388` already targets `0.8.34` for planning/close). |
| `S8-P4` | Repair dangling citations to deleted `dev/design/overflow-chunking-reevaluation.md` (`fusion.rs:433-440`, `candle_bge.rs:992-996`, `0.8.34/plan.md:35`, `0.8.35/plan.md:34`, `0.8.34-start-prompt.md:18,59`, `vector-scaling-chunking-and-index-hold-note.md`, `PATH-TO-PRODUCTION-CHECKLIST.md`) and clarify archived `0.8.28/slice-31` baseline links in `cuda-version-support-review.md:13-16`. | H | L | S | `include` | Slice 0 / Slice 10 hygiene — point live code/plan anchors at a maintained owner (e.g., `dev/design/vector.md` / `vector-scaling-chunking-and-index-hold-note.md`) rather than a deleted file. |
| `S8-P5` | Draft and ratify **`ADR-0.8.34-...` (`#104`, and `#105` if split)** with explicit `supersedes_in_part` on `ADR-0.8.26` `#53` (no-migration clause only), `ADR-0.8.31` `#76` (Decision 2 generalization + `logical-export/v2` + `queued` erasure), and `ADR-0.8.26` `#55` (authorizing `fathomdb doctor compact`). | H | M | M | `include` | Mandatory Slice 0 gate before Schema 40 / `migrate` / `export` / `compact` code edits; aligns `ADR-0.6.0-decision-index.md` (`#104`+) and `document-lifecycle.json` / `current-owner-authority.json`. |
| `S8-P6` | Reconcile stale wording in `dev/plans/0.8.34/scope.md:23` and `dev/plans/0.8.34/plan.md:44,50,57` (`supersedes_in_part: ADR-0.8.26` and `fathomdb.logical-export/v2`) ahead of Gate 1/2 approval. | H | L | S | `include` | Eliminates internal contradiction with `dev/design/schema-management/design.md` and `0.8.34-start-prompt.md`. |
| `S8-P7` | Wholesale supersession of `ADR-0.8.26` `#53` or adding `fathomdb doctor compact` without amending `ADR-0.8.26` `#55`. | H | H | S | `reject` | Violates live no-parallel-V1/V2 governance (`engine.md` authority chain) and `#55`'s explicit non-extension rule. |
