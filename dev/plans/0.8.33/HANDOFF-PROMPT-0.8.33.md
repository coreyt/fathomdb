---
title: FathomDB 0.8.33 Session Handoff Prompt (Internal-Only Repo & Workstation Hygiene)
status: ACTIVE
target_release: 0.8.33
date: 2026-11-28
---

# FathomDB `0.8.33` Session Handoff Prompt

Copy and paste the prompt block below into a fresh agent session to begin
`0.8.33` Slice 0 cleanly.

```markdown
We are starting **FathomDB `0.8.33`**, an **internal-only, non-deployed repository and workstation hygiene release**.

## Purpose & Why We Are Doing This
Following the `0.8.32` release retrospective (committed on `main` at `aa16bb6b0`), the core product (Rust/Python/TS SDKs, Schema 39, CLI, `fathomdb-mcp`, Inspector `0.3.0`, CUDA + Jetson Tegra) is in strong shape, but the repository and local workstation have accumulated heavy process sediment:
- `dev/` has **`11,519` tracked files (`621 MB`)** vs. **`1,359` files (`116 MB`)** in `src/` (`363 MB` in `dev/plans/`, `230 MB` in `dev/tools/`, `13 MB` in `dev/experiments/`, `4.4 MB` in `dev/design/`).
- `scripts/` has **`1,134` tracked files (`15 MB`, `359` files in `scripts/tests/`)**, and full `./scripts/agent-verify.sh` (`252` suites) currently takes **`43.1 minutes`**.
- The repo root has stray working files (`0.8.23-release-todo.md`, `CORPUS-01-supersession-questions.txt`, `plan-slice-85-recovery.md`, `plan-slice-85-review.md`) and overlapping top-level dirs (`test/` vs. `tests/`, `tools/` vs. `scripts/`/`dev/tools/`, `experiments/` vs. `dev/experiments/`).
- Local disk holds **~10+ GB** of stale FathomDB directories and legacy worktrees across `/mnt/data/fathomdb/`, `/mnt/data/fathomdb-performance-benchmarking/`, `/mnt/data/worktrees/fathomdb-*`, `~/projects/fathomdb-worktrees/` (including `release-0.8.27-slice-135` at `3.6 GB` / `851` untracked files), and `~/.codex/worktrees/`.

Cleaning this up *first* as an isolated internal-only release makes the repo lean, fast to verify, and cleanly structured before we execute the rolled-forward public open-source documentation & MSRV release.

## Hard Release Boundaries (Read First)
- **Internal-only, non-deployed:** `0.8.33` merges cleanly to `main` after full local qualification and green hosted `ci.yml`. Do **NOT** bump Axis-W version (keep `0.8.32`), do **NOT** create or push a `v0.8.33` tag, do **NOT** publish to crates.io / PyPI / npm / GitHub Releases / Tegra Pages / Docs Pages, and do **NOT** change public product APIs or Schema 39.
- **Worktree & checkout isolation:** Work ONLY in `/mnt/data/worktrees/release-0.8.33` on branch `dev/0.8.33` (already created from `origin/main` `aa16bb6b0`). Never mutate `/home/coreyt/projects/fathomdb` (except archiving `.wake*` files into `/home/coreyt/projects/fathomdb/.wake-archive/` once approved in Slice 10).
- **Strict preservation boundaries:** Never delete or mutate `fathomdb-0.8.31-golden`, `fathomdb-0.8.32-golden`, `~/projects/fathomdb-forks/`, `~/projects/fathomdb/dev/notes/production-readiness/`, or any non-FathomDB directories under `/mnt/data/worktrees/`. Never delete any dirty or unmerged worktree before presenting forensics and getting explicit owner approval at HITL Gate 1.
- **Keep `.wake*` files safe:** Archive all `.wake*` files discovered across FathomDB worktrees/directories into `/home/coreyt/projects/fathomdb/.wake-archive/` (preserving origin paths; add `.wake-archive/` to `.gitignore`).

## Already Seeded on `dev/0.8.33` (`/mnt/data/worktrees/release-0.8.33`)
Read these files first before taking any action:
1. `AGENTS.md` and `dev/agent-memory/README.md`
2. `dev/plans/prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md`
3. `dev/plans/0.8.33/scope.md` (internal-only repo & workstation hygiene scope)
4. `dev/plans/0.8.33/plan.md` (draft scope-to-slice plan: Slices `0–9` prework -> Slices `10–50` execution)
5. `dev/plans/0.8.33/HANDOFF-FROM-0.8.32.md` (baselined `0.8.32` receipts)
6. `dev/plans/0.8.33/rolled-forward-public-oss-scope.md` (preserved public-OSS scope deferred to the next public release)

## How to Proceed Now
Follow `dev/plans/prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md` strictly:
1. **Complete Slice 0 (`prework/slice-0.md`):** Provision the checkout-owned `.venv` in `/mnt/data/worktrees/release-0.8.33` (`bash scripts/setup-python-owned.sh --provision`), verify baseline environment/tooling, and record exact baseline measurements (`dev/` file/MB counts, `scripts/` counts, workstation FathomDB directory inventory, and `ci.yml` baseline on `aa16bb6b0`). Take NO destructive or repo-mutating actions beyond Slice 0 scaffold.
2. **Fan out Slices 1–7 in parallel (read-only `ROLE_AUDITOR` subagents):**
   - `Slice 1`: Dependabot alerts (`44`), lockfiles, and `dev/tools/` (`230 MB`) dependency/binary sweep.
   - `Slice 2`: Repo root, `dev/plans/` (`363 MB`), `dev/design/` (`242` files), `dev/experiments/` (`13 MB`), top-level directory overlaps (`test/`/`tests/`, `tools/`/`scripts/`, `experiments/`), and dead experiment binaries (`scope_schema_experiment.rs`).
   - `Slice 3`: `dev/interfaces/` (`488 KB` -> `≤ 35 KB` capability contracts) & contributor map (`≤ 4`-read cold-start orientation).
   - `Slice 4`: `scripts/` & `scripts/tests/` (`359` files, `252` suites, `43.1 min` `agent-verify.sh`) consolidation and wall-clock profiling.
   - `Slice 5`: Workstation & legacy worktree forensics — specifically investigate `~/projects/fathomdb-worktrees/release-0.8.27-slice-135` (`3.6 GB`, `851` untracked `2026-10-07` results), `cypher-try-2` (`dirty=4`), `0.8.27-slice-55-inspection` (`dirty=2`), `fathomdb-0.8.29-g-integration-20261116` (`ahead=1`), `fathomdb-0.8.29-publication-docs-20261117`, `.codex/worktrees/` (`comp-01-fts-adapter` `ahead=10`), `/mnt/data/fathomdb/` (`4.3 GB`), `/mnt/data/fathomdb-performance-benchmarking/`, `/mnt/data/worktrees/fathomdb-0.8.29-*`, `fathomdb-0.8.32-dmflakey-vm`, and map every `.wake*` file for archiving to `~/projects/fathomdb/.wake-archive/`.
   - `Slice 6`: Stale internal/contributor docs & exact dependency map of files required by `check-public-doc-truth.py`, `check-release-state-views.sh`, `check-design-refs`, and `test_preflight_release_state.py` so pruning never breaks `0.8.32` published truth.
   - `Slice 7`: CI/CD workflow & verification friction forensics.
3. **Synthesize Slice 9 (`prework/slice-9-triage.md`) and STOP at HITL Gate 1:** Present the scored triage table (`include` / `postpone` / `reject`) AND the explicit workstation keep/archive/delete manifest with concrete options and recommendations. Wait for owner approval before executing Slice 10+.
4. **After HITL Gate 1 approval:** Run Critical Release-Plan Review (`TIER_DEEP`), draft Phase C per-slice plans (`Slices 10–50`), and execute `Slice 10` (`WORKSTATION-AND-ROOT-CLEANUP`) -> `Slice 20` (`DEV-SEDIMENT-DETOX` + TDD `scripts/check-dev-hygiene.sh`) -> `Slice 30` (`INTERFACES-AND-REPO-MAP`) -> `Slice 40` (`SCRIPTS-AND-VERIFY-OPTIMIZATION`) -> `Slice 50` (`INTERNAL-QUALIFICATION-AND-CLOSEOUT` + merge to `main`, zero tag/publish).
```
