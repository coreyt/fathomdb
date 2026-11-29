---
title: FathomDB 0.8.33 Slice 10 Plan — Workstation, Worktree, .wake Archive & Root Cleanup
status: APPROVED_FOR_GATE_2
target_release: 0.8.33
slice: 10
date: 2026-11-28
---

# Slice 10 Plan · `WORKSTATION-AND-ROOT-CLEANUP` (`0.8.33`)

> **Branch / Worktree:** `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33` (revised for `FIX-1`).
> **Authorizing Rulings:** HITL Gate 1 (`G1-01`–`G1-04`, recorded in [slice-9-triage.md](../prework/slice-9-triage.md#L112-L132)) + HITL Gate 2 approval required prior to execution.
> **Scope Mapping:** `R33-01` (workstation, worktree & `.wake` cleanup) and `R33-02` (stray root files & empty `test/` dir).

---

## 1. Goals & Non-Goals

### Goals

1. **Archive all FathomDB `.wake*` directories safely (`W1`, `W2`):**
   - COPY `/home/coreyt/projects/fathomdb/.wake/` (`838M`, preserving active `.wake/` untouched) -> `/home/coreyt/projects/fathomdb/.wake-archive/.wake/`.
   - COPY `/home/coreyt/projects/fathomdb/go/fathom-integrity/.wake/` (`36K`) -> `/home/coreyt/projects/fathomdb/.wake-archive/go/fathom-integrity/.wake/`.
   - Write `/home/coreyt/projects/fathomdb/.wake-archive/PROVENANCE.json` first, then generate `SHA256SUMS`, verify `sha256sum -c SHA256SUMS`, and run `sqlite3` `PRAGMA integrity_check` on both archived `events.db` files.
   - Add `.wake-archive/` to `.gitignore` on `dev/0.8.33` (directly beneath `.wake/`).
2. **Archive unique unmerged work before deleting legacy worktrees (`W5`, `W6`):**
   - Export `cypher-try-2` (`142M`): verify `git diff`, `git ls-files --others --exclude-standard`, and `git stash list` are all empty (confirming zero work outside the 4 staged entries); export `git diff --cached` patch + exact copies of the `3` `dev/design/approach-*.md` files (`1,840` lines) + `PROVENANCE.json` -> `SHA256SUMS` into `/mnt/data/fathomdb/archives/cypher-try-2-20260927/`; verify `sha256sum -c`; then remove worktree & `experiment/cypher-try-2` branch.
   - Export Codex `comp-01-fts-adapter` (`1.1G`) and `comp01-release-base-draft` (`421M`) into **separate, non-overlapping subdirectories** (`/mnt/data/fathomdb/archives/codex-comp01-20261013/comp-01-fts-adapter/` and `.../comp01-release-base-draft/`), running all `git -C` commands against each worktree's `.../fathomdb` subdirectory: capture `git status --porcelain`, `git diff HEAD`, `git stash list`, and `git cherry origin/main HEAD` (confirming all 10 ahead commits in `comp-01-fts-adapter` match `origin/main`), copy every modified/staged/untracked file enumerated by `git status --porcelain -z` preserving repo-relative paths, write `PROVENANCE.json` -> `SHA256SUMS`, and verify `sha256sum -c` before deleting.
3. **Delete owner-approved superseded worktrees, caches & empty stubs (`W3`, `W4`, `W7`, `W9`, `22` Codex stubs):**
   - `~/projects/fathomdb-worktrees/`: remove `release-0.8.27-slice-135` (`3.6G`, branch `llm/0.8.27-slice-135`), `qualification-evidence` (`352M`), `0.8.27-slice-55-inspection` (`142M`, branch `0.8.27-slice-55-inspection`), and stray clutter (`slice95-ac011-repair-base.log`, `.pytest_cache`, `claude-0f17-cwd`, `claude-4939-cwd`, empty `pre-work`, `prework`, `.agents`, `.aws`, `.codex`, `.git`).
   - `/mnt/data/worktrees/` & `/mnt/data/repos/`: remove `fathomdb-0.8.29-g-integration-20261116` (`431M`, branch `llm/0.8.29-g-integration-20261116`), `fathomdb-0.8.29-publication-docs-20261117` (`448M`, branch `llm/0.8.29-publication-docs-20261117`), `fathomdb-0.8.29-s50-data` (`428M`), `fathomdb-0.8.29-s80-data` (`428M`), `fathomdb-0.8.29-s100-data` (`427M`), `/mnt/data/repos/fathomdb-0.8.29-continuation.git` (`282M`), and the `6` small `0.8.29-*-data` dirs (`candle-lifetime-20261115-data`, `cudarc-libraries-20261115-data`, `cudarc-reset-20261114-data`, `s110-tracked-20261115-data`, `s130-light-20261115-data`, `tegra-runtime-20261115-data` — `7.1M`).
   - Primary checkout regenerable caches (`W9`, approved in `G1-03`): delete ONLY `/home/coreyt/projects/fathomdb/dev/research/eu-0/hf_cache` (`2.7G`) and `/home/coreyt/projects/fathomdb/dev/research/eu-0/.venv` (`1.3G`) while verifying all `19` non-cache files in `eu-0/` remain intact; delete `/home/coreyt/projects/fathomdb/dev/tools/module-boundary-gate/target` (`229M`); delete orphaned `/home/coreyt/projects/fathomdb/go/fathom-integrity/` (`36K`, and `rmdir /home/coreyt/projects/fathomdb/go` only if empty) *after* `.wake-archive` SHA-256 verification succeeds.
   - `~/.codex/worktrees/`: delete **only** the `22` verified empty `4K` FathomDB-named stubs (`fathomdb-0-8-29`, `fathomdb-0829-work`, `filtered-body-fts-roadmap`, `release-0827-slice-150`, `release-0828-ci-followup`, `roadmap-0928-fts-duplicates`, `sdk-benchmark-acceptance`, `sdk-python-driver`, `sdk-rust-driver`, `sdk-typescript-driver`, `sequence-adapter-boundary`, `slice-100-pyo3`, `slice-132-rust-sdk-parity`, `slice-90-ac081`, `slice117-close-audit`, `slice135-logic-first`, `slice135-pilot-adapter`, `slice135-python-capability`, `slice135-robust-first`, `slice135-rust-sdk-capability`, `slice135-ts-capability`, `vec1-corpora-0828`), asserting each contains zero files other than `.codex-worktree-name` (and empty `dev-0.8.29/` in `fathomdb-0829-work`) immediately before deletion.
4. **Repo root & empty `test/` cleanup on `dev/0.8.33` (`T-07`):**
   - Delete `0.8.23-release-todo.md`, `CORPUS-01-supersession-questions.txt`, `plan-slice-85-recovery.md`, `plan-slice-85-review.md` from repo root.
   - Delete empty top-level `test/` (`5` stub READMEs: `test/README.md`, `test/cross-language/README.md`, `test/fixtures/README.md`, `test/performance/README.md`, `test/smoke/README.md`).
   - Update both `README.md:160` (replace `[Cross-language fixtures](test/) complement package-local tests.` with `[Corpus and experiment tests](tests/) complement package-local tests.`, leaving `13 Rust workspace members` at `README.md:158` and all `check-public-doc-truth.py` / `slice72` text intact) and `src/ts/tests/README.md:4` (drop `test/` reference).
   - Replace all `4` `lychee`-checked inbound links to deleted root files with plain backticked historical paths (avoiding `` `<needle>` in `<path>` `` anchor syntax in `ACTIVE` `plan-0.8.27.md`):
     1. `dev/plans/plan-0.8.27.md:725` -> `` `plan-slice-85-recovery.md` ``
     2. `dev/plans/0.8.27/features/slice-85/plan.md:13` -> `` `plan-slice-85-recovery.md` ``
     3. `dev/plans/0.8.30/prework/slice-2.md:37` (2 links) -> `` `0.8.23-release-todo.md` `` and `` `plan-slice-85-recovery.md` ``

### Non-Goals & Strict Preservation Guardrails (Pre- and Post-Check Asserted)

- **MUST NOT touch or mutate:**
  - `/mnt/data/worktrees/fathomdb-0.8.32-dmflakey-vm` (`1.2G`, `G1-04` KEEP)
  - `/mnt/data/worktrees/fathomdb-0.8.29-cudarc-reset-20261114` (`18M`, `G1-04` KEEP in place)
  - `/mnt/data/worktrees/fathomdb-0.8.31-golden` (`1.7M`) & `/mnt/data/worktrees/fathomdb-0.8.32-golden` (`1.2M`)
  - `/home/coreyt/projects/fathomdb-forks/` (`candle-fathomdb`, `cudarc`, `cudarc-baseline`)
  - `/home/coreyt/projects/fathomdb/dev/notes/production-readiness/` (`224K`)
  - `/home/coreyt/projects/fathomdb/.wake/` (active Wake store — COPY only, never move/delete!)
  - `/home/coreyt/projects/fathomdb/data/0.8.26` symlink (never run `git restore` in primary checkout!)
  - All `19` non-cache files in `/home/coreyt/projects/fathomdb/dev/research/eu-0/` (`46M` data: `all_results.json`, `doc_vecs_*.npy`, `queries.json`, `query_vecs_*.npy`, `requirements-freeze.txt`, `result_*.json`, `run_*.py`, `sweep.log`)
  - `/mnt/data/fathomdb/{0.8.29-S50-data, 0.8.29-release-evidence, cleanup-2026-11-17}` and `/mnt/data/fathomdb-performance-benchmarking/scale-02`
  - All non-FathomDB directories under `/mnt/data/worktrees/` (`coral-*`, `scrubbai-*`, `td-north-shore-*`, etc.) and `~/.codex/worktrees/` (`coral*`, `harvester`, `website`, `dev-029`, etc.)
- **No `dev/` sediment pruning, `dev/interfaces/` edits, ONNX upgrades, or `scripts/` pruning in Slice 10** (allocated to Slices `20–50`).
- **No version bump, `v*` tag, or external publish.**

---

## 2. Exact Execution Sequence (Ordered Safety Protocol)

> **Execution-Boundary Rule (Host Unconfined vs. Sandbox):** Steps `10.1–10.4` touch paths outside the standard workspace sandbox (`/mnt/data/fathomdb/`, `/mnt/data/repos/`, `~/.codex/worktrees/`, primary `.git/worktrees/`, and the `/media/coreyt/...` target of `data/0.8.26`) and therefore MUST execute **unconfined on the host** (`BypassSandbox: true`, after HITL Gate 2 approval per `AGENTS.md § 11`). **NEVER run `git worktree prune` inside a sandbox** that hides `~/.codex/worktrees/`, because sandboxed git falsely marks unmounted Codex worktrees as `prunable` and would unlink live metadata before Step 10.3 archives them. For Step 10.6 verification, if `/tmp` is read-only inside a sandbox, set a writable `AGENT_LOG_DIR` (or run unconfined).

Every step uses explicit paths (zero wildcards across non-FathomDB directories) and aborts immediately on any unexpected file or checksum mismatch:

### Step 10.1 — Pre-Flight Preservation Snapshot (Read-Only, Unconfined)

1. Record baseline `df -h / /mnt/data`, `git -C /home/coreyt/projects/fathomdb worktree list`, and pre-cleanup manifest (exact file list + SHA-256) for all `19` non-cache files in `/home/coreyt/projects/fathomdb/dev/research/eu-0/`, plus existence/stat checks for `W8`, `cudarc-reset`, `W11`, and primary `data/0.8.26` symlink.
2. Check for any active open file handles across `/home/coreyt/projects/fathomdb/.wake/events.db*` using `lsof` / `fuser` (covering `wake`, MCP, Python, or shell processes). Abort if any writer holds an active lock.

### Step 10.2 — `.wake*` Archive (`W1`, `W2`) — Archive BEFORE Any Deletion

1. Inspect `/home/coreyt/projects/fathomdb/.wake/events.db-wal` and `/home/coreyt/projects/fathomdb/go/fathom-integrity/.wake/events.db-wal` **before copying**.
2. Create `/home/coreyt/projects/fathomdb/.wake-archive/` and `/home/coreyt/projects/fathomdb/.wake-archive/go/fathom-integrity/` (do NOT pre-create leaf `.wake/` dirs so `cp -aT` cannot nest `.wake/.wake/`).
3. Copy `/home/coreyt/projects/fathomdb/.wake` -> `.wake-archive/.wake` (`cp -aT`) and `/home/coreyt/projects/fathomdb/go/fathom-integrity/.wake` -> `.wake-archive/go/fathom-integrity/.wake` (`cp -aT`). If either source `events.db-wal` is non-zero, replace the copied `events.db` using `sqlite3 "<src>" ".backup '<dst>'"` and remove stale `-wal`/`-shm` sidecars from the archived copy so the archived DB is transactionally consistent.
4. Write `/home/coreyt/projects/fathomdb/.wake-archive/PROVENANCE.json` **first** (absolute source paths, byte counts, mtimes, WAL sizes, timestamp), then generate `/home/coreyt/projects/fathomdb/.wake-archive/SHA256SUMS` covering every file in `.wake-archive/` (including `PROVENANCE.json`, excluding `SHA256SUMS` itself).
5. Verify `(cd /home/coreyt/projects/fathomdb/.wake-archive && sha256sum -c SHA256SUMS)` exits `0` AND `sqlite3 <archived-events.db> "PRAGMA integrity_check;"` returns `ok` on both archived databases.
6. Verify `/home/coreyt/projects/fathomdb/.wake/` is still intact and unchanged.

### Step 10.3 — Archive Unique Unmerged Work (`W5` `cypher-try-2` & `W6` Codex `comp-01*`)

1. **`cypher-try-2` (`W5`):**
   - Assert `git -C ~/projects/fathomdb-worktrees/cypher-try-2 diff`, `git -C ... ls-files --others --exclude-standard`, and `git -C ... stash list` are all empty (confirming zero work outside the 4 staged entries).
   - Create `/mnt/data/fathomdb/archives/cypher-try-2-20260927/`.
   - Export `git diff --cached > staged.patch`, copy the 3 `dev/design/approach-*.md` files + `dev/design/document-lifecycle.json` preserving repo-relative paths, write `PROVENANCE.json` first, generate `SHA256SUMS`, and verify `sha256sum -c SHA256SUMS` exits `0`.
2. **Codex `comp-01-fts-adapter` & `comp01-release-base-draft` (`W6`):**
   - Create two separate subdirectories:
     - `/mnt/data/fathomdb/archives/codex-comp01-20261013/comp-01-fts-adapter/`
     - `/mnt/data/fathomdb/archives/codex-comp01-20261013/comp01-release-base-draft/`
   - For each worktree, run all git commands against the `.../fathomdb` git root (`~/.codex/worktrees/<name>/fathomdb`):
     - Save `git status --porcelain > status.txt`, `git diff HEAD > diff-head.patch`, `git diff --cached > diff-cached.patch`, `git stash list > stash.txt`, and `git cherry -v origin/main HEAD > cherry-vs-main.txt` (asserting every commit in `comp-01-fts-adapter` is `-` / already on `origin/main` or explicitly accounted for).
     - Copy every modified, staged, or untracked file enumerated by `git status --porcelain -z` into `<archive-subdir>/files/<repo-relative-path>`.
   - Write `PROVENANCE.json` first, then generate `SHA256SUMS` across `/mnt/data/fathomdb/archives/codex-comp01-20261013/`, and verify `sha256sum -c SHA256SUMS` exits `0`.
3. **Hard gate:** Do NOT proceed to Step 10.4 unless all three archive `sha256sum -c` checks exit `0`.

### Step 10.4 — Execute Owner-Approved Deletions (`W3`, `W4`, `W5`, `W6`, `W7`, `W9`, `22` Codex Stubs)

1. **Git-registered FathomDB worktrees (unconfined, via `git -C /home/coreyt/projects/fathomdb worktree remove --force` + branch cleanup):**
   - `~/projects/fathomdb-worktrees/release-0.8.27-slice-135` (`git branch -D llm/0.8.27-slice-135`)
   - `~/projects/fathomdb-worktrees/0.8.27-slice-55-inspection` (`git branch -D 0.8.27-slice-55-inspection`)
   - `~/projects/fathomdb-worktrees/cypher-try-2` (`git branch -D experiment/cypher-try-2`)
   - `/mnt/data/worktrees/fathomdb-0.8.29-g-integration-20261116` (`git branch -D llm/0.8.29-g-integration-20261116`)
   - `/mnt/data/worktrees/fathomdb-0.8.29-publication-docs-20261117` (`git branch -d llm/0.8.29-publication-docs-20261117`)
   - `~/.codex/worktrees/comp-01-fts-adapter` and `~/.codex/worktrees/comp01-release-base-draft`: remove both Codex roots, then run unconfined `git -C /home/coreyt/projects/fathomdb worktree prune` and `git branch -D llm/0.8.27-performance-draft`.
2. **Non-git `~/projects/fathomdb-worktrees/` items (`W4`):**
   - Remove `qualification-evidence`, `slice95-ac011-repair-base.log`, `.pytest_cache`, `claude-0f17-cwd`, `claude-4939-cwd`, and remove empty dirs `pre-work`, `prework`, `.agents`, `.aws`, `.codex`, `.git` via `rmdir` (failing closed if any is non-empty).
3. **Continuation repo & `0.8.29` `/mnt/data` dirs (`W7`):**
   - Remove `/mnt/data/worktrees/fathomdb-0.8.29-{s50,s80,s100}-data`, `/mnt/data/repos/fathomdb-0.8.29-continuation.git`, and the `6` small `0.8.29-*-data` dirs (`candle-lifetime-20261115-data`, `cudarc-libraries-20261115-data`, `cudarc-reset-20261114-data`, `s110-tracked-20261115-data`, `s130-light-20261115-data`, `tegra-runtime-20261115-data`).
4. **Approved primary-repo regenerable caches (`W9`):**
   - Remove `/home/coreyt/projects/fathomdb/dev/research/eu-0/hf_cache` and `/home/coreyt/projects/fathomdb/dev/research/eu-0/.venv` ONLY; immediately verify all `19` non-cache data files in `eu-0/` match Step 10.1's pre-cleanup SHA-256 manifest.
   - Remove `/home/coreyt/projects/fathomdb/dev/tools/module-boundary-gate/target`.
   - Remove orphaned `/home/coreyt/projects/fathomdb/go/fathom-integrity/` (and `rmdir /home/coreyt/projects/fathomdb/go` only if empty).
5. **The `22` empty FathomDB Codex stubs (`G1-04`):**
   - For each of the exact `22` named stub paths under `~/.codex/worktrees/`, programmatically assert it contains **zero** regular files other than `.codex-worktree-name` (and zero files inside `dev-0.8.29/` for `fathomdb-0829-work`) before deleting. Abort on any unexpected content.

### Step 10.5 — Repo Edits on `dev/0.8.33` (`/mnt/data/worktrees/release-0.8.33`)

1. Add `.wake-archive/` to `.gitignore` directly beneath `.wake/`.
2. `git rm` the `4` stray root files: `0.8.23-release-todo.md`, `CORPUS-01-supersession-questions.txt`, `plan-slice-85-recovery.md`, `plan-slice-85-review.md`.
3. `git rm -r test/` (`5` stub READMEs).
4. Update `README.md:160` (`[Cross-language fixtures](test/)` -> `[Corpus and experiment tests](tests/)`) and `src/ts/tests/README.md:4` (drop `test/` mention).
5. Replace all `4` `lychee`-checked inbound links to deleted root files with plain backticked paths:
   - `dev/plans/plan-0.8.27.md:725` -> `` `plan-slice-85-recovery.md` `` (anchor-safe: no `` `<needle>` in `<path>` `` phrasing)
   - `dev/plans/0.8.27/features/slice-85/plan.md:13` -> `` `plan-slice-85-recovery.md` ``
   - `dev/plans/0.8.30/prework/slice-2.md:37` -> `` `0.8.23-release-todo.md` `` and `` `plan-slice-85-recovery.md` ``

---

## 3. TDD & Verification Plan

### Pre-Execution Red / Invariant Checks

- Verify `.wake-archive/` is NOT yet ignored (`git check-ignore .wake-archive/` exits `1`), then becomes ignored (`exit 0`) after `.gitignore` edit.
- Verify `0.8.23-release-todo.md`, `CORPUS-01-supersession-questions.txt`, `plan-slice-85-*.md`, and `test/` exist before cleanup and are gone after.

### Step 10.6 — Post-Execution Verification (Independent `ROLE_VERIFIER`)

1. **Archive integrity:** `sha256sum -c` and SQLite `PRAGMA integrity_check` on `.wake-archive/`, `/mnt/data/fathomdb/archives/cypher-try-2-20260927/`, and `/mnt/data/fathomdb/archives/codex-comp01-20261013/`.
2. **Preservation audit:** Confirm exact existence and unchanged state of `fathomdb-0.8.32-dmflakey-vm`, `fathomdb-0.8.29-cudarc-reset-20261114`, `fathomdb-0.8.{31,32}-golden`, `~/projects/fathomdb-forks/`, `dev/notes/production-readiness/`, `/home/coreyt/projects/fathomdb/.wake/`, primary `data/0.8.26` symlink, all `19` `eu-0/` data files (matching pre-cleanup SHA-256), `/mnt/data/fathomdb/{0.8.29-S50-data,0.8.29-release-evidence,cleanup-2026-11-17}`, `/mnt/data/fathomdb-performance-benchmarking/scale-02`, and non-FathomDB worktrees.
3. **Git worktree & disk delta receipt:** Confirm `git -C /home/coreyt/projects/fathomdb worktree list` shows ONLY `/home/coreyt/projects/fathomdb` and `/mnt/data/worktrees/release-0.8.33`; record exact before/after `df -h / /mnt/data` freed GiB.
4. **Proportional repo & `verify-fast` parity checks (on `/mnt/data/worktrees/release-0.8.33`):**
   - `./scripts/agent-lint-md.sh` (includes `markdownlint-cli2`, `check-agents-md-paths.py`, `check-release-state-views.sh`, `lint-plan-anchors.sh`, `lychee --offline`)
   - `python3 scripts/check-public-doc-truth.py`
   - `bash scripts/check-design-refs.sh`
   - `bash scripts/check-transcript-hygiene.sh`
   - `bash scripts/security/gitleaks-current.sh`
   - `git status -sb` & `git diff --stat`
5. **Adversarial code/diff review (`ROLE_REVIEWER`, `TIER_DEEP`):** Verify zero unintended mutations, zero leaked secrets, and clean commit on `dev/0.8.33`.
6. **Status record:** Write `dev/plans/0.8.33/slice-10/status.md` and commit all Slice 10 changes on `dev/0.8.33`.
