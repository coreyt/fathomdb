---
title: FathomDB 0.8.33 Slice 5 — Workstation, Legacy Worktrees & .wake* Forensics
status: COMPLETE
target_release: 0.8.33
date: 2026-11-28
---

# Slice 5 · Workstation, Legacy Worktrees & `.wake*` Forensics (`0.8.33`)

Read-only forensic audit of host `.wake*` state, `~/projects/fathomdb-worktrees/release-0.8.27-slice-135`, every dirty/ahead FathomDB worktree and data directory across `/` and `/mnt/data`, and primary-checkout untracked footprint against `origin/main` (`aa16bb6b0`) / `dev/0.8.33` (`f38f33493`).

> **Zero mutations performed.** Inspection used read-only commands plus host-collected snapshots (`workstation-forensics.json`, `mnt-data-notes.json`) for directories outside the sandbox mount (`/mnt/data/fathomdb/`, `/mnt/data/fathomdb-performance-benchmarking/`, `/mnt/data/repos/`, `~/projects/fathomdb-forks/`, `~/.codex/worktrees/`).

---

## 0. Preservation Boundaries & Scope Exclusions (Verified Untouched)

| Preserved Path | Volume | Measured Size | Verification Result |
| --- | --- | ---: | --- |
| `/mnt/data/worktrees/fathomdb-0.8.31-golden` | `/mnt/data` | `1.7M` | Present (`golden-0.8.30-schema37.sqlite`, `golden-0.8.31-schema38.sqlite`); untouched |
| `/mnt/data/worktrees/fathomdb-0.8.32-golden` | `/mnt/data` | `1.2M` | Present (`golden-0.8.32-schema39.sqlite`, SHA-256 `e232232e2c669a53400bdd78e655efad16c3d92b2e6305ba6d6431d41e3ffaa8`); untouched |
| `/home/coreyt/projects/fathomdb-forks/` | `/` | `508M` | `candle-fathomdb` (`48M`), `cudarc` (`452M`), `cudarc-baseline` (`8.3M`); strictly off-limits |
| `/home/coreyt/projects/fathomdb/dev/notes/production-readiness/` | `/` | `224K` | Present (`HOW-TO-RUN.md`, `PATH-TO-PRODUCTION-CHECKLIST.md`, `README.md`, `RUBRIC.md`, `runs/`); strictly off-limits |
| Non-FathomDB `/mnt/data/worktrees/*` | `/mnt/data` | — | `art3d-prototypes`, `coral-*`, `coralsmol`, `eb-dashboard-0.1.0`, `monotrue-0.7.0`, `placement-ux`, `router-0.2.10`, `scratch`, `scrubbai-*`, `sfx-review`, `td-north-shore-*` (plus `claude-*-cwd`); excluded |
| Non-FathomDB `~/.codex/worktrees/*` | `/` | — | `ascii-renderer-svg-rebaseline` (`coral`, `203M`), `character-028-*`, `coral-028-*`, `coralsmol`, `dev-029` (`coral`, `1.5G`), `harvester`, `new-svg-graphir-integration`, `renderer-028-merge-review`, `website` (`coral`, `38M`); excluded |

---

## 1. `.wake*` Archive Map (`S5-01`, `S5-02`)

### 1.1 Complete FathomDB `.wake*` Discovery

Exhaustive scan across `/home/coreyt/projects/fathomdb`, `~/projects/fathomdb-worktrees/`, `/mnt/data/worktrees/fathomdb-*`, `/mnt/data/worktrees/release-0.8.33`, and host `workstation-forensics.json` found **exactly two** FathomDB `.wake*` directories (zero `.wake*` files in any FathomDB worktree or `/mnt/data/fathomdb*`; non-FathomDB `.wake` dirs in `router-0.2.10`, `placement-ux`, `coral-0.2.12`, and `coralsmol/coral` are excluded; Rust `atomic_waker` build artifacts under `target/` are false-positive substrings, not `.wake*`):

1. **`/home/coreyt/projects/fathomdb/.wake/` (`838M`, active/historical Wake store)**
   - `events.db`: `877,559,808 B` (`837M`), SQLite 3.45.0, `99,986` rows in `events` spanning `2026-03-21T17:49:11.247336+00:00` to `2026-11-02T16:31:50.737888+00:00`; `245` rows in `wake_read_items_v2` (`2026-03-21` to `2026-05-25`), `926` `wake_read_scopes_v2`, `8` `item_conflicts`, `10` `meta` rows; Codex hook tables (`wake_codex_*`) all `0` rows.
   - `events.db-shm` (`3 B`, mtime `2026-11-22 19:27`) & `events.db-wal` (`0 B`, mtime `2026-11-22 19:24`). No running `wake` processes observed (`ps aux`).
   - `projection.md`: `60,164 B` (mtime `2026-11-22 19:23`; reports schema v7, `96,287` events at last projection).
   - `decisions.md` (`56,780 B`), `stack.json` (`18,632 B`), `knowledge.md` (`12,651 B`), `constraints.md` (`4,598 B`), `rejected.md` (`1,801 B`), `blocked.md` (`81 B`) — all mtime `2026-10-31 17:28`.
   - `shared/coreyt.jsonl`: `234,846 B` (`236K`, events `2026-03-30` to `2026-05-25`). **Important:** `git ls-files '*wake*'` is **empty** (`shared/coreyt.jsonl` is NOT tracked in Git), even though `.gitignore:1-3` declares `.wake/` with `!.wake/shared/` and `!.wake/shared/**`.
   - `8` zero-byte hook state files: `.{context_warning_sent,diff_review_nudged,high_signal_count,session_reads}.{claude,codex}` (`Mar 30` / `Nov 2`).
2. **`/home/coreyt/projects/fathomdb/go/fathom-integrity/.wake/` (`36K`, orphaned pre-0.6.0 directory)**
   - `events.db`: `32,768 B` (`32K`, mtime `2026-03-30`, SQLite 3.31.1). Contains `meta` (`1` row), `events` (`0` rows), `sqlite_sequence` (`0` rows).
   - `go/fathom-integrity/` was removed from active Git history in `39ee27126` (`archive: relocate pre-0.6.0 work out of active tree`); only this untracked `.wake/events.db` remains in `/home/coreyt/projects/fathomdb/go/fathom-integrity/`.

### 1.2 Origin-Preserving Archive Mapping & `.gitignore` Change

Archive root: `/home/coreyt/projects/fathomdb/.wake-archive/` (preserving origin paths relative to `/home/coreyt/projects/fathomdb/`):

| Source Path | Archive Target Path | Size | Integrity Check |
| --- | --- | ---: | --- |
| `/home/coreyt/projects/fathomdb/.wake/` | `/home/coreyt/projects/fathomdb/.wake-archive/.wake/` | `838M` | `SHA256SUMS` + `sqlite3` `PRAGMA integrity_check` |
| `/home/coreyt/projects/fathomdb/go/fathom-integrity/.wake/` | `/home/coreyt/projects/fathomdb/.wake-archive/go/fathom-integrity/.wake/` | `36K` | `SHA256SUMS` + `sqlite3` `PRAGMA integrity_check` |
| Metadata index (new) | `/home/coreyt/projects/fathomdb/.wake-archive/PROVENANCE.json` | `<4K` | Absolute source paths, mtimes, byte counts, SHA-256 |

- **`.gitignore` addition (in `dev/0.8.33`):** Add `.wake-archive/` alongside existing `.wake/` rules at the top of `.gitignore`.
- **Slice 10 ordering note:** Because `.wake-archive/` is added to `.gitignore` on `dev/0.8.33` (which merges to `main` in Slice 50), creating `/home/coreyt/projects/fathomdb/.wake-archive/` in Slice 10 means `git -C /home/coreyt/projects/fathomdb status` on `main` will temporarily show `?? .wake-archive/` until Slice 50 merges `dev/0.8.33` -> `main` (do **not** hand-edit `.gitignore` in the primary checkout).

### 1.3 Copy vs. Move Recommendation for `.wake`

- **Recommendation: COPY (preserve active `.wake/`) for `/home/coreyt/projects/fathomdb/.wake/` (`S5-01`); COPY + optional HITL delete after archive for orphaned `go/fathom-integrity/.wake/` (`S5-02`).**
- **Rationale:**
  1. `/home/coreyt/projects/fathomdb/.wake/projection.md` and `events.db-shm` were updated on `2026-11-22` (only 6 days prior to audit), and `.gitignore` preserves `.wake/shared/**`. Moving `.wake/` breaks any Wake hook, MCP integration, or Claude/Codex session still reading repo-root `.wake/` and violates the primary-checkout non-mutation boundary.
  2. Copying leaves active `.wake/` untouched and creates an immutable verified snapshot in `.wake-archive/` at an incremental cost of `838M` on `/` (easily offset by reclaiming `~5.76G` elsewhere on `/`).
  3. `go/fathom-integrity/.wake/` has `0` events and sits inside an orphaned `go/` tree deleted from `main` in `39ee27126`; copying it into `.wake-archive/go/fathom-integrity/.wake/` preserves it byte-for-byte, with optional HITL approval to remove the empty orphaned `go/fathom-integrity/` directory afterward (`36K` + directory clutter).

---

## 2. Deep-Dive: `~/projects/fathomdb-worktrees/release-0.8.27-slice-135` (`3.6G`, `S5-03`)

### 2.1 Git Lineage & Working-Tree Inventory

- **Worktree:** `/home/coreyt/projects/fathomdb-worktrees/release-0.8.27-slice-135` (branch `llm/0.8.27-slice-135`, `HEAD` at `a815584b3` `docs(slice135): record final diagnostic disposition and raw retention`, `2026-10-08 18:31:45 -0500`).
- **Ancestry vs. `origin/main`:** `git rev-list --left-right --count origin/main...HEAD` = `3366\t0` — **`HEAD` (`a815584b3`) is 100% merged/ancestral to `origin/main` (`0` commits ahead)**. Two subsequent commits on `origin/main` (`9a16f8116` `docs(release): close Slice 135 and advance to Slice 117`, `18ef03da9` `docs(slice140): converge integrated handoff and evidence links`) touched `19` files under `dev/plans/0.8.27/features/slice-135/` solely to advance release state and replace broken relative Markdown links to local-only `results/...` paths with inline code paths.
- **Untracked / dirty footprint:** `0` modified tracked files; `851` untracked entries reported by `git status`, **100% confined to `dev/plans/0.8.27/features/slice-135/results/`** (`git status --porcelain | grep -v '^?? dev/plans/0.8.27/features/slice-135/results/'` returned empty).
- **Physical `du` breakdown (`3.6G` total):**
  - `dev/plans/0.8.27/features/slice-135/results/`: **`2.8G`** physical on disk (`775M` in `2026-10-07-*`, `2.0G` in `2026-10-08-*`; un-deduplicated file sum is `14.1 GiB` due to hardlinked binaries/raw files across `results/` subdirectories).
  - `.venv/`: **`334M`** (Python virtual environment).
  - Remainder (`~450M`): tracked checkout (`src`, `dev`, `scripts`, `third_party`, `experiments`).

### 2.2 Verification Against Tracked `main` Docs & Existing `.tar.zst` Archives

1. **All `130` subdirectories under `results/` cross-checked against `origin/main`:**
   - `123` of `130` directories are cited directly by directory name in tracked `dev/plans/0.8.27/features/slice-135/*.md` on `origin/main`.
   - Direct inspection of the remaining `7` directories not referenced by exact string name confirms all findings are already recorded:
     - `2026-10-07-e12-vector-repaired-smoke` (`148.46 MiB` apparent; includes `19M` binary), `2026-10-07-python-s01-vector-repaired-smoke` (`0.03 MiB`), `2026-10-07-python-s02-vector-repaired-smoke` (`<0.01 MiB`), `2026-10-07-ts-s01-vector-repaired-smoke` (`0.03 MiB`), `2026-10-07-ts-s02-vector-repaired-smoke` (`0.01 MiB`): pre-freeze functional probes at intermediate commit `3f29d649d` superseded by the frozen `224e44c59` runs; conclusions recorded in `phase1-capability-register.md` and `phase1-checkpoint-2026-10-08.md`.
     - `2026-10-07-open-profile` (`3.23 MiB`): bounded 16-interrupt populated-open profile probe on `0245733e4` concluding *"Sixteen interrupts per version are insufficient to localize the observed populated-open difference to a specific function"*; recorded in `phase1-checkpoint-2026-10-08.md` and `status.md`.
     - `2026-10-08-phase2-python-x1-pilot` (`1.08 MiB`): pre-matrix deterministic query contract pilot on `224e44c59`; conclusions recorded in `phase2-query-correctness-report-2026-10-08.md`.
   - **Finding:** **Zero unrecorded benchmark conclusions** from `2026-10-07` or `2026-10-08` exist in `release-0.8.27-slice-135`; all five area verdicts, latency leads, robustness limits, query-correctness scores, and CPU–CUDA parity (`611/611` queries) are durably tracked in `status.md`, `phase1-checkpoint-2026-10-08.md`, `phase2-query-correctness-report-2026-10-08.md`, and `phase2-gpu-sample-2026-10-08.md` on `main`.
2. **External raw `.tar.zst` archives already verified outside the worktree:**
   - `raw-retention-transfer-2026-10-08.md` documents three compressed raw bundles stored in `/home/coreyt/projects/fathomdb/data/corpus-data/eval/`. Direct `sha256sum` on disk confirms all three remain intact and exact:
     - `slice135-phase1-raw-2026-10-08.tar.zst` (`121 MiB`): `9674227303546aa9a7bffb9152ebc2c25fa4dfeaad6ec89469d455ad2c15ea8e` (identical to `results/2026-10-08-raw-retention-review/phase1-exact-raw.tar.zst`, which is duplicated inside the worktree)
     - `slice135-phase2-raw-2026-10-08.tar.zst` (`95 MiB`): `1817c5a961e9a4e419b78eaef63a9680e7ba2bbf821600f4322054b6b343bfdb`
     - `slice135-gpu-query-sample-raw-2026-10-08.tar.zst` (`83 MiB`): `f61c7c958cc97af1ec252cd788076dc544de9b781da0f79c70e92f44c5c0ef33`
   - **Recommended Action:** **`DELETE`** (`S5-03`, reclaiming `3.6G` on `/`, since all conclusions are tracked on `main` and Phase 1/Phase 2/GPU raw bundles are already retained in `data/corpus-data/eval/`; optional `ARCHIVE-THEN-DELETE` alternative if owner also wishes to compress the `775M` intermediate `2026-10-07-*` pilot dirs to `/mnt/data` first).

---

## 3. Forensics of All Other Worktrees, Data Directories & Primary-Repo Items

### 3.1 `~/projects/fathomdb-worktrees/` (`4.2G` total on `/`)

1. **`cypher-try-2` (`142M`, branch `experiment/cypher-try-2`, `HEAD` `24813b8eb`, `0` ahead / `4285` behind `origin/main`, `staged=4`) — `S5-05`**
   - Staged additions **not present on `origin/main`**:
     - `dev/design/approach-one-add-cypher-and-supporting-substrate.md` (`513` lines, `status: PROPOSED`)
     - `dev/design/approach-two-add-property-graph-entities-to-fathomdb.md` (`677` lines, `status: PROPOSED`)
     - `dev/design/approach-three-property-graph-core-with-cypher-sidecar.md` (`650` lines, `status: PROPOSED`)
     - `dev/design/document-lifecycle.json` (`+27` lines registering the 3 proposal entries)
   - While `ADR-0.8.31-property-graph-inline-and-declared-indexes.md` implemented property-graph entities/indexes later, these `1,840` lines of comparative Armada/Cypher architectural analysis (core Cypher vs. property-graph entities vs. optional Cypher sidecar) never landed on `main` and remain **unique unmerged design notes**.
   - **Action:** **`ARCHIVE-THEN-DELETE`** (export `git diff --cached` patch + copy the 3 `approach-*.md` files to `/mnt/data/fathomdb/archives/cypher-try-2-20260927/` or `dev/archive/` if desired, then `git worktree remove` + delete `experiment/cypher-try-2`).

2. **`0.8.27-slice-55-inspection` (`142M`, branch `0.8.27-slice-55-inspection`, `HEAD` `517e05452`, `0` ahead / `4375` behind `origin/main`, `dirty=2`) — `S5-06`**
   - Unstaged diff (`+63` lines) across `dev/plans/0.8.27/slice-execution-contract.md` (`+7` lines) and `dev/plans/plan-0.8.27.md` (`+56` lines) inserting `**Classification: behavior-preserving refactor / hybrid / qualification only.**` boilerplate paragraphs for `0.8.27` Slices 70–150 (`2026-09-25`).
   - Verified `NOT` merged to `main` (`slice-execution-contract.md` has no commits after `a3e6cff6f`), because `0.8.27` subsequently executed, closed (`v0.8.27` `c82faa95d`), and is now six releases behind `0.8.33` (which is actively pruning `dev/plans/0.8.27/` in Slice 20).
   - **Action:** **`DELETE`** (superseded unmerged `0.8.27` process draft; `git worktree remove --force` + `git branch -D 0.8.27-slice-55-inspection`).

3. **`qualification-evidence` (`352M`, non-git, only `slice-150/` `Oct 10`) — `S5-04`**
   - Contains `0.8.27` Slice 150 qualification artifacts (`hidden-c3239879e.json` `11M`, `public-c3239879e.json` `11M`, `feature-complete-*`, `node-installed-*`, `rust-workspace-source-with-patches-*.tar.gz` `7.8M × 2`, `memex-consumer-receipt.json`, `rust-source-consumer-receipt.json`, `agent-verify-*.log`).
   - Note: `slice-90/` was previously relocated to `data/0.8.26/qualification-evidence/slice-90/` (`retention-survey.md`), and `scripts/check-runtime-checkpoints.py` **only** checks `slice-90/`, never `slice-150/`. Slice 150 receipts are historically documented in `dev/plans/0.8.27/features/slice-150/status.md` (`0.8.27` closed and superseded by `v0.8.32`).
   - **Action:** **`DELETE`** (or **`ARCHIVE-THEN-DELETE`** moving `slice-150/` to `/mnt/data/fathomdb/` if owner wants long-term cold retention off `/`).

4. **Stray files & empty directories in `~/projects/fathomdb-worktrees/` (`~272K`) — `S5-07`**
   - `slice95-ac011-repair-base.log` (`232,330 B`, `Nov 7`): git fast-forward pull log (`310ee10d4..b0d897b7`); actual Slice 95 AC-011 evidence is recorded in `0.8.29/features/slice-160/status.md`.
   - `.pytest_cache` (`36K`, `Oct 2`), `claude-0f17-cwd` (`41 B`, contains `/home/coreyt/projects/fathomdb-worktrees`), `claude-4939-cwd` (`41 B`, same), and empty `4.0K` dirs `.agents`, `.aws`, `.codex`, `.git`, `pre-work` (`Oct 6`), `prework` (`Sep 29`).
   - **Action:** **`DELETE`** all (`~272K` + workspace hygiene).

### 3.2 `/mnt/data/worktrees/` & `/mnt/data/repos/` (`0.8.29` & `0.8.32`, FathomDB Only)

1. **`fathomdb-0.8.29-g-integration-20261116` (`431M`, `llm/0.8.29-g-integration-20261116`, `HEAD` `f409e347a`, `ahead=1`, `dirty=1`) — `S5-09`**
   - Direct `diff -u` against `/mnt/data/worktrees/release-0.8.33` (`origin/main`) confirms **zero diff** for both the `ahead=1` file (`dev/experiments/0.8.29-slice30-measurements/test_g_serial_public_resume.py`, `f409e347a`) and the `dirty=1` working edit (`dev/experiments/0.8.29-slice30-measurements/g_closed_matrix.py`, lines 93–97). Both landed verbatim on `main` under subsequent `0.8.29` commits.
   - **Action:** **`DELETE`** (`git worktree remove --force` + `git branch -D llm/0.8.29-g-integration-20261116`).

2. **`fathomdb-0.8.29-publication-docs-20261117` (`448M`, `llm/0.8.29-publication-docs-20261117`, `HEAD` `5b04a8b28`, `ahead=0`, `dirty=1`) — `S5-09`**
   - `git rev-list --left-right --count origin/main...5b04a8b28` = `374\t0` (`0` ahead of `origin/main`). The sole dirty edit adds `"public_docs_target_release": "0.8.29"` to `dev/plans/release-state-0.8.29.json`, which is **already present** at `release-state-0.8.29.json:2175` on `origin/main` (`v0.8.29` completed/published at `b86b19847`).
   - **Action:** **`DELETE`** (`git worktree remove --force` + `git branch -d llm/0.8.29-publication-docs-20261117`).

3. **`fathomdb-0.8.29-s50-data` (`428M`), `fathomdb-0.8.29-s80-data` (`428M`), `fathomdb-0.8.29-s100-data` (`427M`) + `/mnt/data/repos/fathomdb-0.8.29-continuation.git` (`282M`) — `S5-09`**
   - All three are `2026-11-12` documentary/reconciliation worktrees backed by bare repo `/mnt/data/repos/fathomdb-0.8.29-continuation.git` (with `ahead=6..8`, `dirty=7..10`).
   - Direct file comparisons against `origin/main` prove all three hold **pre-decision `Nov 12` `PROPOSED`/`REVIEWED` drafts** that were completely superseded when `0.8.29` executed and shipped (`v0.8.29` tag `b64d32f80`, closed `b86b19847`):
     - `s50-data` has `ADR-0.8.29-retrieval-record-identity.md` as `status: proposed; HITL decision required` vs. `origin/main` `status: accepted; implementation pending` (owner `seq-374` on `2026-11-14`, implemented `9036507bc`, closed `5de5fb47c`).
     - `s80-data` has `slice-80/status.md` as `status: PROPOSED` vs. `origin/main` `status: COMPLETE` (with `seq-384`).
     - `s100-data` has `slice-100/status.md` as `2026-11-12` `status: REVIEWED` vs. `origin/main` `2026-11-15` `status: COMPLETE` (re-executed in `fathomdb-0.8.29-s100-20261113`, `seq-386`).
   - **Action:** **`DELETE`** all three worktrees (`1.28G`) AND the backing bare repo `/mnt/data/repos/fathomdb-0.8.29-continuation.git` (`282M`) (`1.56G` total on `/mnt/data`).

4. **Six small `0.8.29-*-data` non-git telemetry directories (`~7.1M` total on `/mnt/data`) — `S5-09`**
   - `fathomdb-0.8.29-candle-lifetime-20261115-data` (`500K`: `candle-light-{setup,run}.py`, `red/green-build.jsonl`)
   - `fathomdb-0.8.29-cudarc-libraries-20261115-data` (`108K`: `cudarc-first-unit-run.py`, `libraries-*.log`)
   - `fathomdb-0.8.29-cudarc-reset-20261114-data` (`1.3M`: `operators/*.py`, `logs/`, `pending/*.patch` from `Nov 14–15`)
   - `fathomdb-0.8.29-s110-tracked-20261115-data` (`2.7M`: `integration.toml`, `metadata.json`, `logs/`)
   - `fathomdb-0.8.29-s130-light-20261115-data` (`32K`: `green-test-check.log`, `red-test.log`, `transport-fix-wire-test.log`)
   - `fathomdb-0.8.29-tegra-runtime-20261115-data` (`2.5M`: `supervisor.py`, `metadata.json`, `samples.jsonl`, `tegra-source-compile.log`)
   - All belong to completed/landed `0.8.29` Slices `110`/`130`/`140` (`release-state-0.8.29.json` `LANDED`, superseded by `0.8.30` Slice 60 `3509cd6b`/`952edb7d` and `0.8.32`).
   - **Action:** **`DELETE`** (`7.1M`; or `ARCHIVE-THEN-DELETE` into `/mnt/data/fathomdb/cleanup-2026-11-17/` if owner wants historical fork operator logs kept).

5. **`fathomdb-0.8.29-cudarc-reset-20261114` (`18M`, `cudarc` fork worktree, `llm/0.8.29-cudarc-reset-20261114`, `HEAD` `cb36642`, `ahead=258` vs `coreyt/cudarc` `origin/main`, `dirty=6`) — `S5-10`**
   - Linked worktree of preserved `/home/coreyt/projects/fathomdb-forks/cudarc` (`gitdir: /home/coreyt/projects/fathomdb-forks/cudarc/.git/worktrees/fathomdb-0.8.29-cudarc-reset-20261114`).
   - `cb36642fad90c1796693c36ee59e3d3d162f4410` is cited in `dev/plans/0.8.29/features/slice-140/plan.md:24` as the qualified `0.8.29` Slice 140 cudarc source (`312` CPU controls), later succeeded in `0.8.30` Slice 60 by `3509cd6bd83b44204be1880e833474ab0f75e060` (`cudarc-fathomdb = 0.21.0`, pinned on `origin/main` in `Cargo.toml` / `Cargo.lock` / `scripts/pinned-override-rot.json`). Note `ahead=258` is relative to `coreyt/cudarc` `origin/main` (upstream `ec1cac71` base).
   - Inspected the `6` dirty files directly:
     - `fathomdb/{design,plan,requirements,test-plan}.md` (`+2` lines each = `+8` lines): identical cross-link header (`Active 0.8.29 context-loss repair: [requirements, design and TDD units](context-loss-repair.md).`).
     - `fathomdb/context-loss-repair.md` (`14,387 B`, untracked, `Nov 15 04:54`): proposed repair note (`# Primary-context loss repair for FathomDB 0.8.29`).
     - `src/driver/safe/lifetime_library_cleanup_tests.rs` (`8,151 B`, untracked, `Nov 15 06:30`): early test draft (`lost_blas_drop_disarms_native_destroy`, etc.) **not** declared in `src/driver/safe/mod.rs` — superseded later that morning (`Nov 15 08:38–09:24`) by committed `src/cublas/safe/fathomdb_library_*.rs` and `src/curand/fathomdb_library_*.rs` inside `cb36642`.
   - **Boundary constraint:** Removing this worktree via `git worktree remove` mutates `/home/coreyt/projects/fathomdb-forks/cudarc/.git/worktrees/`, and `~/projects/fathomdb-forks/` is strictly preserved unless explicitly ruled.
   - **Action:** **`DEFER`** (default, preserving `~/projects/fathomdb-forks/` untouched; only `18M` on 30%-full `/mnt/data`). Optional HITL alternative: **`ARCHIVE-THEN-DELETE`** *only* if owner explicitly approves pruning the worktree entry in `~/projects/fathomdb-forks/cudarc` after running `git merge-base --is-ancestor cb36642 3509cd6bd83b44204be1880e833474ab0f75e060` outside the sandbox and archiving `context-loss-repair.md` + `lifetime_library_cleanup_tests.rs`.

6. **`fathomdb-0.8.32-dmflakey-vm` (`1.2G`, non-git) — `S5-11`**
   - Contains downloaded Ubuntu `24.04` image (`noble-server-cloudimg-amd64.img` `593M`, `SHA256SUMS`), `root-prepared.qcow2` (`73M`), `cidata.iso` (`372K`), `seed/`, `id_ed25519*`, `work/` (`512M` ephemeral per-case overlays), and `results/` (`68K`, `campaign-summary.json` showing `all_ok: true`, `11/11` cases).
   - Verified **100% of campaign results** are already committed in `dev/plans/0.8.32/features/slice-50/dm-flakey-campaign-report.md` (`ba77948e3`), and the entire directory is deterministically reconstructible via `bash scripts/run-dmflakey-campaign.sh --vm-dir ...` (though deleting requires re-downloading the `593M` Noble cloudimg if `dm-flakey` is re-run in `0.8.34`/`0.8.35`).
   - **Action:** **`DELETE`** (to reclaim `1.2G` on `/mnt/data`; or **`KEEP`** if owner wants to skip re-downloading the `593M` Ubuntu cloudimg for future `dm-flakey` runs, since `/mnt/data` has `658G` free).

### 3.3 `/mnt/data/fathomdb/` (`4.3G`) & `/mnt/data/fathomdb-performance-benchmarking/` (`93M`) — `S5-14`

1. **`/mnt/data/fathomdb/0.8.29-S50-data` (`3.0G`):**
   - Verified via `mnt-data-notes.json` (`README.md`, `HITL-RULING-seq-393.json`) and `dev/plans/0.8.30/features/slice-30/status.md:20`: `HITL seq-393` requires preserving the original `g-w-b10-s1-sdk-hybrid-r0` sample `860` score difference (`+1.24%` / `+0.85%`) and SHA-256-verified raw DBs/streams as permanent diagnostic evidence; `0.8.30` Slice 30 explicitly recorded *"Historical cause unresolved. The original diagnostic remains a mismatch under seq-393."*
   - **Action:** **`KEEP`** (authoritative owner-ruled evidence archive on 30%-full `/mnt/data`).
2. **`/mnt/data/fathomdb/0.8.29-release-evidence` (`32M`):**
   - Directly cited by `dev/plans/release-state-0.8.29.json:1676,2213,2228,2241,2242` as the release and Tegra source-phase log archive (`tegra-source-phase-verify-20261117.log`, `tegra-python-clean-failed-only-20261118.log`).
   - **Action:** **`KEEP`** (`32M`, cited in tracked release state).
3. **`/mnt/data/fathomdb/cleanup-2026-11-17` (`1.3G`):**
   - Directly cited by `dev/plans/release-state-0.8.29.json:2192` (`cleanup-summary.json`). Holds `old-dev-0.8.29-native-artifacts.tar` (`~608M`), `release-0.8.27-native-and-evidence-20261118T040313Z.tar`, and cleanup JSON receipts from reclaiming `65.1 GiB` on `/`.
   - **Action:** **`KEEP`** (or **`DEFER`**; optional HITL deletion of the two `.tar` payloads later if `/mnt/data` ever needs space while retaining the tiny JSON receipts).
4. **`/mnt/data/fathomdb-performance-benchmarking/scale-02` (`93M`):**
   - Cited by `dev/plans/0.8.30/features/slice-70/design.md:59` (`scale-02/inputs/input-pack-v1`). Useful benchmark input baseline ahead of `0.8.35`.
   - **Action:** **`KEEP`** (or **`DEFER`** to `0.8.35` benchmark planning).

### 3.4 `~/.codex/worktrees/` (FathomDB-Owned Entries on `/`, Outside Sandbox Mount)

Because `~/.codex` is not mounted inside this subagent sandbox, git lineage was verified directly against `/home/coreyt/projects/fathomdb/.git` and `origin/main` while dirty file diffs/lists are read from host-collected `workstation-forensics.json`:

1. **`/home/coreyt/.codex/worktrees/comp-01-fts-adapter/fathomdb` (`1.1G`, detached `HEAD` `fa8d8822f`, `ahead=10`, `dirty=6`) — `S5-08`**
   - **All 10 "ahead" commits are ALREADY landed on `origin/main`!** Direct `git log` inspection confirms all 10 commits (`fa8d8822f`, `2429fefdf`, `d515ab2f4`, `61b5c3b33`, `943fd880e`, `5a0b3cb29`, `a30e52944`, `03ad8268e`, `11d9bab21`, `37ce8d3e3`) were rebased/cherry-picked onto `v0.8.27` (`c82faa95d`) as `97a410c64`, `26889a60b`, `35640579f`, `ed08e003b`, `ef0da2b28`, `4109607e0`, `738d5ca91`, `e5fa66002`, `67a6ba9f2`, `a80d4648f` — all ancestors of `origin/main`.
   - **Dirty files (`dirty=6`) contain unmerged adapter/test work:**
     - `experiments/comp01_nfcorpus.py` and `tests/experiments/test_comp01_nfcorpus.py` landed in `626c60584` (`2026-10-15`, alongside `experiments/comp_fts.py`).
     - **However**, `experiments/adapters/fathomdb_fts.py` on `origin/main` is still the `196`-line `2026-10-13` version (`a80d4648f`), whereas `comp-01-fts-adapter` holds a `259`-line diff (`+256/-131`) on `fathomdb_fts.py`, a `128`-line diff on `tests/experiments/test_competitive_fts_adapter.py`, plus two untracked test files **absent from `main`** (`tests/experiments/test_competitive_fts_rank_ids.py`, `tests/experiments/test_competitive_fts_scoring.py`). Because `0.8.35` (`dev/plans/0.8.35/scope.md`) explicitly builds on `competitive.adapter.v1` / `competitive_runner.py`, deleting without archiving risks losing useful adapter/scoring tests.
   - **Action:** **`ARCHIVE-THEN-DELETE`** (outside sandbox, save `git diff` + tar/copy the `6` dirty/untracked files into `/mnt/data/fathomdb/archives/codex-comp01-20261013/` or `~/projects/fathomdb` archive, then remove worktree; reclaims `1.1G` on `/`).

2. **`/home/coreyt/.codex/worktrees/comp01-release-base-draft/fathomdb` (`421M`, `llm/0.8.27-performance-draft`, `HEAD` `cf590d7c4`, `ahead=0`, `dirty=12`) — `S5-08`**
   - `git rev-list --left-right --count origin/main...cf590d7c4` = `3233\t0` (`0` commits ahead of `origin/main`).
   - `dirty=12` includes the exact same `6` dirty/untracked files as `comp-01-fts-adapter` PLUS `6` additional modified files (`experiments/competitive_product.py` `10+-`, `experiments/competitive_run.py` `111+-`, `experiments/competitive_runner.py` `14+-`, and their `tests/experiments/test_competitive_*.py` counterparts `+80`). Since `345d4aedf` later merged `COMP` updates onto `0.8.28`, some or all may be superseded, while dirty changes could still hold unmerged helpers relevant to `0.8.35`.
   - **Action:** **`ARCHIVE-THEN-DELETE`** (save `git diff` + untracked files alongside `comp-01-fts-adapter` archive before removing; reclaims `421M` on `/`).

3. **`22` empty `4.0K` FathomDB-named Codex stubs (`~88K` total on `/`) — `S5-15`**
   - Contain only `.codex-worktree-name` (and empty `dev-0.8.29/` in `fathomdb-0829-work`): `fathomdb-0-8-29`, `fathomdb-0829-work`, `filtered-body-fts-roadmap`, `release-0827-slice-150`, `release-0828-ci-followup`, `roadmap-0928-fts-duplicates`, `sdk-benchmark-acceptance`, `sdk-python-driver`, `sdk-rust-driver`, `sdk-typescript-driver`, `sequence-adapter-boundary`, `slice-100-pyo3`, `slice-132-rust-sdk-parity`, `slice-90-ac081`, `slice117-close-audit`, `slice135-logic-first`, `slice135-pilot-adapter`, `slice135-python-capability`, `slice135-robust-first`, `slice135-rust-sdk-capability`, `slice135-ts-capability`, `vec1-corpora-0828`.
   - **Action:** **`DEFER`** (or optional HITL **`DELETE`**; negligible `88K` footprint and `.codex-worktree-name` dirs may be tracked by Codex Desktop's internal worktree list).

### 3.5 Primary Repo (`/home/coreyt/projects/fathomdb`) — Optional HITL Items Only

All items below live inside `/home/coreyt/projects/fathomdb` and are flagged strictly as **OPTIONAL HITL** items requiring explicit owner approval (never touch `target/` `7.1G`, `.venv/` `4.3G`, `data/corpus-data/` `3.5G`, or `dev/notes/production-readiness/` `224K`):

1. **`dev/research/eu-0/` (`4.0G` untracked/git-excluded) — `S5-12` (OPTIONAL HITL)**
   - Breakdown: `hf_cache/` (`2.7G`), `.venv/` (`1.3G`), and `~46M` of actual `0.7.1` research artifacts (`doc_vecs_*.npy`, `query_vecs_*.npy`, `result_*.json`, `all_results.json`, `run_*.py`, `sweep.log`).
   - Note: `src/python/eval/expm4_embedder_ceiling_run.py:196` defaults `--eu0-dir` to `dev/research/eu-0` (reading tiny `result_*.json` files), and `dev/notes/0.7.1-default-embedder-research.md` documents `eu-0` as reproducible local research.
   - **Options:**
     - **Recommended (`include` optional):** Delete ONLY `dev/research/eu-0/hf_cache/` (`2.7G`) + `dev/research/eu-0/.venv/` (`1.3G`), **preserving the `46M` `.npy`/`.json`/`.py` artifacts** (reclaims **`~3.95G` on `/`** without breaking `expm4_embedder_ceiling_run.py`!).
     - Alt A: Archive entire `4.0G` directory to `/mnt/data/fathomdb/` and delete from `/`.
     - Alt B: `KEEP` untouched.
2. **`dev/tools/module-boundary-gate/target/` (`229M` untracked build cache) — `S5-13` (OPTIONAL HITL)**
   - Cargo build directory for primary checkout's `fathomdb-module-boundary-gate` binary (`Oct 11`). `scripts/check-module-boundaries.sh` rebuilds it on demand in seconds (and `release-0.8.33` uses its own copy).
   - **Options:** `DELETE` (`229M` reclaimed on `/`, auto-rebuilds if primary checkout runs lint) or `KEEP`.
3. **Primary repo `D data/0.8.26/{README.md,qualification-evidence/README.md,qualification-evidence/slice-90/README.md}` (`3` unstaged deletions) — Informational `KEEP`**
   - **Root cause verified:** `/home/coreyt/projects/fathomdb/data/0.8.26` is a symlink (`Oct 31 10:37`) -> `/media/coreyt/C8D47C11D47C03CA/data/linux-cold/fathomdb-0.8.26`, while `HEAD` tracks 3 regular `README.md` files inside `data/0.8.26/`. Because Git does not traverse symlinks for tracked tree entries, `git status` reports the 3 tracked files as deleted (`D`). **Do NOT run `git restore` or `git checkout`** in primary repo, as that would overwrite the owner's cold-storage symlink.

---

## 4. Complete Workstation Keep / Archive / Delete Manifest

| Path | Volume | Size | Git / Dirty Status | Forensic Finding | Recommended Action | Risk |
| --- | --- | ---: | --- | --- | --- | --- |
| `/home/coreyt/projects/fathomdb/.wake/` | `/` | `838M` | Untracked (`!.wake/shared/**`) | `99,986` events (`Mar 21–Nov 2`), `projection.md` (`Nov 22`), `shared/coreyt.jsonl` (`236K`) | `ARCHIVE-THEN-KEEP` *(COPY to `.wake-archive/.wake/`)* | Low |
| `/home/coreyt/projects/fathomdb/go/fathom-integrity/.wake/` | `/` | `36K` | Orphaned untracked (`go/` gone in `39ee27126`) | `events.db` (`32K`), `0` event rows, `1` `meta` row (`Mar 30`) | `ARCHIVE-THEN-DELETE` *(COPY to `.wake-archive/go/...`; optional HITL remove orphan)* | Low |
| `/home/coreyt/projects/fathomdb-worktrees/release-0.8.27-slice-135` | `/` | `3.6G` | `llm/0.8.27-slice-135` (`0` ahead, `851` untracked in `results/`) | `a815584b3` in `main`; all `2026-10-07`/`10-08` findings in tracked `main` docs; 3 `.tar.zst` in `data/corpus-data/eval/` match SHA-256 | `DELETE` *(or `ARCHIVE-THEN-DELETE` `775M` `10-07` raws)* | Low |
| `/home/coreyt/projects/fathomdb-worktrees/qualification-evidence` | `/` | `352M` | Non-git (`slice-150/` only) | `0.8.27` Slice 150 logs/tarballs; `check-runtime-checkpoints.py` checks only relocated `slice-90` | `DELETE` *(or move to `/mnt/data`)* | Low |
| `/home/coreyt/projects/fathomdb-worktrees/cypher-try-2` | `/` | `142M` | `experiment/cypher-try-2` (`0` ahead, `staged=4`) | 3 unique unmerged `dev/design/approach-*.md` docs (`1,840` lines) + `document-lifecycle.json` | `ARCHIVE-THEN-DELETE` | Low |
| `/home/coreyt/projects/fathomdb-worktrees/0.8.27-slice-55-inspection` | `/` | `142M` | `0.8.27-slice-55-inspection` (`0` ahead, `dirty=2`) | Unmerged `Sep 25` `Classification:` boilerplate draft in `plan-0.8.27.md` & `slice-execution-contract.md`; `0.8.27` closed | `DELETE` | Low |
| `/home/coreyt/projects/fathomdb-worktrees/{slice95-ac011-repair-base.log,.pytest_cache,claude-*-cwd,pre-work,prework,.agents,.aws,.codex,.git}` | `/` | `272K` | Non-git stray logs/caches/empty dirs | `Nov 7` git pull log (`232K`), `36K` pytest cache, `41B` cwd files, 6 empty `4K` dirs | `DELETE` | Low |
| `/home/coreyt/.codex/worktrees/comp-01-fts-adapter/fathomdb` | `/` | `1.1G` | Detached `fa8d8822f` (`ahead=10`, `dirty=6`) | All `10` commits landed on `main`; `dirty=6` has unmerged `fathomdb_fts.py` (`+256/-131`) & 2 FTS test files relevant to `0.8.35` | `ARCHIVE-THEN-DELETE` *(save diff + untracked)* | Med |
| `/home/coreyt/.codex/worktrees/comp01-release-base-draft/fathomdb` | `/` | `421M` | `llm/0.8.27-performance-draft` (`0` ahead, `dirty=12`) | `cf590d7c4` in `main`; `dirty=12` overlaps `comp-01-fts-adapter` + `competitive_{product,run,runner}.py` edits | `ARCHIVE-THEN-DELETE` *(save diff + untracked)* | Med |
| `/home/coreyt/.codex/worktrees/<22 FathomDB 4K empty stubs>` | `/` | `88K` | Non-git Codex worktree stubs | Only `.codex-worktree-name` (+ empty `dev-0.8.29` dir) | `DEFER` *(optional `DELETE`)* | Low |
| `/mnt/data/worktrees/fathomdb-0.8.29-g-integration-20261116` | `/mnt/data` | `431M` | `llm/0.8.29-g-integration-20261116` (`ahead=1`, `dirty=1`) | Byte-for-byte zero diff vs. `origin/main` on both `f409e347a` & `g_closed_matrix.py` | `DELETE` | Low |
| `/mnt/data/worktrees/fathomdb-0.8.29-publication-docs-20261117` | `/mnt/data` | `448M` | `llm/0.8.29-publication-docs-20261117` (`0` ahead, `dirty=1`) | Dirty 1-line `public_docs_target_release: "0.8.29"` already on `main` (`release-state-0.8.29.json:2175`) | `DELETE` | Low |
| `/mnt/data/worktrees/fathomdb-0.8.29-{s50,s80,s100}-data` | `/mnt/data` | `1.28G` | Continuation repo (`ahead=6..8`, `dirty=7..10`) | Pre-decision `Nov 12` drafts superseded by `0.8.29` completion & `v0.8.29` release | `DELETE` | Low |
| `/mnt/data/repos/fathomdb-0.8.29-continuation.git` | `/mnt/data` | `282M` | Bare Git repo | Backs only the 3 `s50/s80/s100-data` continuation worktrees | `DELETE` | Low |
| `/mnt/data/worktrees/fathomdb-0.8.29-{candle-lifetime,cudarc-libraries,cudarc-reset-20261114,s110-tracked,s130-light,tegra-runtime}-*-data` (`6` dirs) | `/mnt/data` | `7.1M` | Non-git operator/patch logs | Landed `0.8.29` Slices `110`/`130`/`140` run logs (`Nov 14–15`) | `DELETE` | Low |
| `/mnt/data/worktrees/fathomdb-0.8.29-cudarc-reset-20261114` | `/mnt/data` | `18M` | `cudarc` fork worktree (`cb36642`, `dirty=6`) | `cb36642` superseded by `0.8.30` `3509cd6b`; dirty `+8` cross-links, `context-loss-repair.md`, unreferenced test draft; linked to preserved `fathomdb-forks/cudarc` | `DEFER` *(optional HITL `ARCHIVE-THEN-DELETE`)* | Med |
| `/mnt/data/worktrees/fathomdb-0.8.32-dmflakey-vm` | `/mnt/data` | `1.2G` | Non-git QEMU/KVM VM cache | `11/11` `dm-flakey` results committed in `0.8.32/slice-50/dm-flakey-campaign-report.md`; reconstructible via script | `DELETE` *(or `KEEP` to cache `593M` Noble img)* | Low |
| `/mnt/data/worktrees/release-0.8.33` | `/mnt/data` | Active | `dev/0.8.33` (`f38f33493`) | Active `0.8.33` release development worktree | `KEEP` *(until Slice 50)* | — |
| `/mnt/data/worktrees/fathomdb-0.8.{31,32}-golden` | `/mnt/data` | `2.9M` | Non-git golden SQLite baselines | Strictly preserved Schema `37`/`38`/`39` baselines | `KEEP` | — |
| `/mnt/data/fathomdb/0.8.29-S50-data` | `/mnt/data` | `3.0G` | Non-git evidence archive | `HITL seq-393` permanent diagnostic archive; unresolved in `0.8.30` (`slice-30/status.md`) | `KEEP` | — |
| `/mnt/data/fathomdb/0.8.29-release-evidence` | `/mnt/data` | `32M` | Non-git release archive | Cited directly by `release-state-0.8.29.json` (incl. Tegra source-phase logs) | `KEEP` | — |
| `/mnt/data/fathomdb/cleanup-2026-11-17` | `/mnt/data` | `1.3G` | Non-git cleanup tarballs/receipts | `cleanup-summary.json` cited in `release-state-0.8.29.json:2192`; holds `.so` tarballs | `KEEP` *(or `DEFER`)* | Low |
| `/mnt/data/fathomdb-performance-benchmarking/scale-02` | `/mnt/data` | `93M` | Non-git benchmark inputs | Cited in `0.8.30/slice-70/design.md`; baseline for `0.8.35` | `KEEP` | — |
| `/home/coreyt/projects/fathomdb/dev/research/eu-0/{.venv,hf_cache}` *(primary)* | `/` | `3.95G` | Untracked/git-excluded (`46M` data kept) | `hf_cache` (`2.7G`) + `.venv` (`1.3G`) from `0.7.1`; `46M` results/vectors kept intact for `expm4` | `DELETE` *(OPTIONAL HITL)* | Low |
| `/home/coreyt/projects/fathomdb/dev/tools/module-boundary-gate/target` *(primary)* | `/` | `229M` | Untracked Cargo target cache | Reconstructible on demand by `scripts/check-module-boundaries.sh` | `DELETE` *(OPTIONAL HITL)* | Low |
| `/home/coreyt/projects/fathomdb` (`D data/0.8.26/...`, `dev/notes/production-readiness/`) | `/` | `224K` | `data/0.8.26` symlink + preserved notes | Cold-storage symlink explains 3 `D` entries (do not `restore`); `production-readiness/` off-limits | `KEEP` | — |

### Reclaimable Disk Space Summary

- **Root SSD (`/`, currently `800G / 937G` = `90%` full, `90G` free):**
  - Core approved workstation cleanup (`S5-03..S5-08`): **`5.76 GiB`** reclaimed (`4.24G` `fathomdb-worktrees/` + `1.52G` Codex `comp-01*`), minus `0.84 GiB` for `.wake-archive` copy (`S5-01`) = **`~4.92 GiB` net freed on `/`**.
  - With Optional HITL primary-repo caches (`S5-12` `3.95G` + `S5-13` `229M`): **`~9.10 GiB` net freed on `/`**.
- **Data NVMe (`/mnt/data`, currently `270G / 937G` = `30%` full, `658G` free):**
  - Core approved cleanup (`S5-09`, `S5-11`): **`~3.65 GiB`** freed (`2.45G` stale `0.8.29` worktrees/continuation repo/data dirs + `1.20G` `dmflakey-vm`), while preserving `fathomdb-0.8.{31,32}-golden`, `0.8.29-S50-data`, `0.8.29-release-evidence`, `cleanup-2026-11-17`, and `scale-02`.

---

## 5. Standard Triage Proposals (`S5-01` – `S5-15`)

| ID | Source Slice | Proposal | Understood (H/M/L) | Risk (H/M/L) | Effort (S/M/L) | Recommendation |
| --- | --- | --- | --- | --- | --- | --- |
| `S5-01` | Slice 5 | **COPY** `/home/coreyt/projects/fathomdb/.wake/` (`838M`) -> `/home/coreyt/projects/fathomdb/.wake-archive/.wake/` (preserving active `.wake/`), generate `PROVENANCE.json` + `SHA256SUMS` + SQLite integrity check, and add `.wake-archive/` to `.gitignore` on `dev/0.8.33` | H | L | S | `include` |
| `S5-02` | Slice 5 | **COPY** `/home/coreyt/projects/fathomdb/go/fathom-integrity/.wake/` (`36K`, `0` events) -> `/home/coreyt/projects/fathomdb/.wake-archive/go/fathom-integrity/.wake/`; optional HITL removal of orphaned `go/fathom-integrity/` | H | L | S | `include` |
| `S5-03` | Slice 5 | **DELETE** `~/projects/fathomdb-worktrees/release-0.8.27-slice-135` (`3.6G` on `/`, `851` untracked `results/` dirs, `0` commits ahead, all findings tracked on `main` & 3 `.tar.zst` bundles SHA-verified in `data/corpus-data/eval/`) via `git worktree remove --force` + `git branch -D llm/0.8.27-slice-135` | H | L | S | `include` |
| `S5-04` | Slice 5 | **DELETE** `~/projects/fathomdb-worktrees/qualification-evidence` (`352M` on `/`, `0.8.27` `slice-150/` only; `check-runtime-checkpoints.py` checks only relocated `slice-90`) | H | L | S | `include` |
| `S5-05` | Slice 5 | **ARCHIVE-THEN-DELETE** `~/projects/fathomdb-worktrees/cypher-try-2` (`142M` on `/`): archive the 3 unique unmerged `dev/design/approach-*.md` docs (`1,840` lines) + `document-lifecycle.json` patch to `/mnt/data/fathomdb/archives/cypher-try-2-20260927/`, then remove worktree & `experiment/cypher-try-2` branch | H | L | S | `include` |
| `S5-06` | Slice 5 | **DELETE** `~/projects/fathomdb-worktrees/0.8.27-slice-55-inspection` (`142M` on `/`, `0` ahead, unmerged `Sep 25` `Classification:` boilerplate draft in closed `0.8.27` docs) | H | L | S | `include` |
| `S5-07` | Slice 5 | **DELETE** stray `~/projects/fathomdb-worktrees/` clutter (`~272K` on `/`: `slice95-ac011-repair-base.log`, `.pytest_cache`, `claude-*-cwd`, empty `pre-work`/`prework`/`.agents`/`.aws`/`.codex`/`.git`) | H | L | S | `include` |
| `S5-08` | Slice 5 | **ARCHIVE-THEN-DELETE** `~/.codex/worktrees/comp-01-fts-adapter` (`1.1G` on `/`, all 10 ahead commits already on `main`) and `comp01-release-base-draft` (`421M` on `/`, `0` ahead): export `git diff` patches + copy untracked `tests/experiments/test_competitive_fts_{rank_ids,scoring}.py` & `fathomdb_fts.py` changes for `0.8.35` reference to `/mnt/data/fathomdb/archives/codex-comp01-20261013/`, then remove both worktrees (`1.52G` freed on `/`) & `git worktree prune` | M | M | M | `include` |
| `S5-09` | Slice 5 | **DELETE** landed/superseded `/mnt/data` `0.8.29` worktrees & data dirs (`~2.45G`): `g-integration-20261116` (`431M`, zero diff vs `main`), `publication-docs-20261117` (`448M`, zero unmerged diff vs `main`), `s50-data`/`s80-data`/`s100-data` (`1.28G` pre-decision `Nov 12` drafts), `/mnt/data/repos/fathomdb-0.8.29-continuation.git` (`282M`), and the `6` small `0.8.29-*-data` log dirs (`7.1M`) | H | L | S | `include` |
| `S5-10` | Slice 5 | **DEFER** `/mnt/data/worktrees/fathomdb-0.8.29-cudarc-reset-20261114` (`18M` on `/mnt/data`) to protect preserved `~/projects/fathomdb-forks/cudarc` metadata unless owner explicitly rules `ARCHIVE-THEN-DELETE` after verifying `cb36642` ancestry in `3509cd6b` | H | M | S | `postpone` |
| `S5-11` | Slice 5 | **DELETE** `/mnt/data/worktrees/fathomdb-0.8.32-dmflakey-vm` (`1.2G` on `/mnt/data`; `11/11` results committed in `0.8.32/slice-50/dm-flakey-campaign-report.md`, VM image/overlays reconstructible via `scripts/run-dmflakey-campaign.sh`) | H | L | S | `include` *(or `postpone` if keeping `593M` cloudimg cache)* |
| `S5-12` | Slice 5 | **[OPTIONAL HITL — Primary Repo]** Prune `dev/research/eu-0/{hf_cache,.venv}` (`3.95G` on `/`) in `/home/coreyt/projects/fathomdb` while preserving the `46M` `.npy`/`.json`/`.py` research artifacts intact | H | L | S | `include` *(requires explicit owner approval)* |
| `S5-13` | Slice 5 | **[OPTIONAL HITL — Primary Repo]** Delete `dev/tools/module-boundary-gate/target` (`229M` on `/`) in `/home/coreyt/projects/fathomdb` (reconstructible on demand) | H | L | S | `include` *(requires explicit owner approval)* |
| `S5-14` | Slice 5 | **KEEP** `/mnt/data/fathomdb/{0.8.29-S50-data,0.8.29-release-evidence,cleanup-2026-11-17}` (`4.3G`) and `/mnt/data/fathomdb-performance-benchmarking/scale-02` (`93M`) on 30%-full `/mnt/data` (owner `seq-393` & `release-state-0.8.29.json` witness archives + `0.8.35` baseline inputs), plus primary repo `data/0.8.26` symlink (`D` entries left untouched) | H | L | S | `reject` *(do not delete; retain)* |
| `S5-15` | Slice 5 | **DEFER** removal of the `22` empty `4K` FathomDB-named Codex stubs (`88K` total) under `~/.codex/worktrees/` unless owner confirms Codex Desktop UI doesn't rely on them | M | L | S | `postpone` |
