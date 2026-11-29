---
title: FathomDB 0.8.33 Slice 10 Status — Workstation, Worktree, .wake Archive & Root Cleanup
status: COMPLETE
target_release: 0.8.33
slice: 10
date: 2026-11-28
---

# Slice 10 Status · `WORKSTATION-AND-ROOT-CLEANUP` (`0.8.33`)

> **Verdict:** `COMPLETE` (independent `TIER_DEEP` adversarial review returned **`VERDICT: APPROVE`**, `0 P1`, `0 P2`).
> **Branch / Worktree:** `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33`.
> **Authorizing Rulings:** HITL Gate 1 (`G1-01`–`G1-04` in [slice-9-triage.md](../prework/slice-9-triage.md)) and HITL Gate 2 approval (`2026-11-28`).

## 1. Archive & Integrity Receipts (Executed Before Any Deletion)

| Archive Root | Source(s) | `sha256sum -c` | SQLite `PRAGMA integrity_check` |
| --- | --- | --- | --- |
| `/home/coreyt/projects/fathomdb/.wake-archive/` | `/home/coreyt/projects/fathomdb/.wake/` (`838M`, live copy preserved untouched) + `go/fathom-integrity/.wake/` (`36K`) | `23/23 OK` | Both `events.db` -> `ok` |
| `/mnt/data/fathomdb/archives/cypher-try-2-20260927/` | `~/projects/fathomdb-worktrees/cypher-try-2` (`4` staged files + `staged.patch` + `PROVENANCE.json`) | `8/8 OK` | N/A |
| `/mnt/data/fathomdb/archives/codex-comp01-20261013/` | `~/.codex/worktrees/{comp-01-fts-adapter,comp01-release-base-draft}/fathomdb` (separate subdirs + `ahead-patches/` + `PROVENANCE.json`) | `39/39 OK` | N/A |

## 2. Workstation & Worktree Cleanup Summary (`W3–W7`, `W9`, `22` Codex Stubs)

- **Disk space delta (`df -h / /mnt/data`):**
  - Root SSD (`/`): `801G` used / `89G` free (`91%`) -> **`792G` used / `98G` free (`90%`)** (**`+9 GiB` net freed** even after `838M` `.wake-archive/` copy).
  - Data NVMe (`/mnt/data`): `271G` used / `657G` free (`30%`) -> **`269G` used / `660G` free (`29%`)** (**`+3 GiB` net freed**).
- **Removed git worktrees & branches:** `release-0.8.27-slice-135` (`llm/0.8.27-slice-135`), `0.8.27-slice-55-inspection` (`0.8.27-slice-55-inspection`), `cypher-try-2` (`experiment/cypher-try-2`), `fathomdb-0.8.29-g-integration-20261116` (`llm/0.8.29-g-integration-20261116`), `fathomdb-0.8.29-publication-docs-20261117` (`llm/0.8.29-publication-docs-20261117`), and Codex `comp-01-fts-adapter` + `comp01-release-base-draft` (`llm/0.8.27-performance-draft`). `git worktree list` now reports strictly `/home/coreyt/projects/fathomdb` (`main`) and `/mnt/data/worktrees/release-0.8.33` (`dev/0.8.33`).
- **Removed non-git clutter & approved caches:** `qualification-evidence`, `.pytest_cache`, `slice95-ac011-repair-base.log`, `claude-{0f17,4939}-cwd`, `6` empty dirs in `~/projects/fathomdb-worktrees/` (directory now empty); `/mnt/data/worktrees/fathomdb-0.8.29-{s50,s80,s100}-data`, `/mnt/data/repos/fathomdb-0.8.29-continuation.git`, `6` small `0.8.29-*-data` dirs; primary checkout `dev/research/eu-0/{hf_cache,.venv}`, `dev/tools/module-boundary-gate/target`, orphaned `go/fathom-integrity/` + empty `go/`; and **`22/22`** verified empty FathomDB Codex stubs (`fathomdb-0829-work/dev-0.8.29` confirmed broken symlink to absent `/mnt/data/worktrees/fathomdb-0.8.29`).
- **Preservation audit (100% intact):** Verified `19/19` `eu-0/` non-cache data files match pre-cleanup SHA-256 digests and all `12` protected paths (`fathomdb-0.8.32-dmflakey-vm`, `fathomdb-0.8.29-cudarc-reset-20261114`, `fathomdb-0.8.{31,32}-golden`, `~/projects/fathomdb-forks/`, `dev/notes/production-readiness/`, live `.wake/`, primary `data/0.8.26` symlink, `/mnt/data/fathomdb/{0.8.29-S50-data,0.8.29-release-evidence,cleanup-2026-11-17}`, `/mnt/data/fathomdb-performance-benchmarking/scale-02`) plus all non-FathomDB worktrees remain untouched.

## 3. Repository Cleanup on `dev/0.8.33`

- Added `.wake-archive/` to `.gitignore` (`git check-ignore -v .wake-archive/` exits `0`).
- Deleted `4` stray root files (`0.8.23-release-todo.md`, `CORPUS-01-supersession-questions.txt`, `plan-slice-85-recovery.md`, `plan-slice-85-review.md`) and empty top-level `test/` (`5` stub READMEs).
- Updated `README.md:160` (`[Corpus and experiment tests](tests/)`), `src/ts/tests/README.md:4`, and all `4` `lychee`-checked inbound links (`dev/plans/plan-0.8.27.md:725`, `dev/plans/0.8.27/features/slice-85/plan.md:13`, `dev/plans/0.8.30/prework/slice-2.md:37`).

## 4. Verification & Review Receipts

| Check | Result |
| --- | --- |
| `./scripts/agent-lint-md.sh` (`markdownlint-cli2`, `lint-plan-anchors.sh`, `check-release-state-views.sh`, `check-agents-md-paths.py`, `lychee --offline`) | **PASS** (`exit 0`; `7,342` links, `0` errors) |
| `python3 scripts/check-public-doc-truth.py` & `test_public_doc_truth.sh` | **PASS** (`0.8.32` untouched) |
| `.venv/bin/python -m pytest -q scripts/tests/test_generated_public_docs.py` | **PASS** (`8 passed`) |
| `bash scripts/check-design-refs.sh` | **PASS** (`exit 0`) |
| `bash scripts/check-transcript-hygiene.sh` | **PASS** (`exit 0`) |
| `bash scripts/security/gitleaks-current.sh` | **PASS** (`no leaks found`, `257.26 MB`) |
| Independent `ROLE_REVIEWER` (`TIER_DEEP` / `pro`) adversarial diff review | **`VERDICT: APPROVE`** (`0 P1`, `0 P2`) |
