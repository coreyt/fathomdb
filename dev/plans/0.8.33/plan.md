---
title: FathomDB 0.8.33 release plan — internal-only repository and workstation hygiene
status: DRAFT
target_release: 0.8.33
date: 2026-11-28
---

# FathomDB 0.8.33 release plan (internal-only, non-deployed)

> **Status: DRAFT (Slice 0 scaffold seeded on `dev/0.8.33` at `/mnt/data/worktrees/release-0.8.33`).**
> Follow [RELEASE-AND-SLICE-PLANNING-TEMPLATE.md](../prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md)
> for Phase A prework audits (`Slices 0–9`), HITL Gate 1, Phase B/C slice plans,
> and Slices `10–50` execution.
>
> **Internal-only release contract:** `0.8.33` is **NOT deployed externally**.
> No `v0.8.33` tag, no Axis-W version bump (stays `0.8.32`), no crates.io / PyPI
> / npm / GitHub Release / Tegra Pages / Docs Pages publication, and zero
> product/API/Schema 39 behavior changes.

## Goal and scope

Execute a disciplined, slice-gated hygiene pass that removes accumulated
repository sediment (`11,519` files / `621 MB` in `dev/`), trims redundant
script/test bloat (`1,134` files in `scripts/`, `43.1 min` `agent-verify.sh`),
rationalizes `dev/interfaces/` and top-level directories, archives `.wake*`
files safely, investigates and cleans up stale local FathomDB worktrees/data
directories (~10+ GB), and installs permanent anti-regrowth CI guards.

Full scope boundaries live in [scope.md](./scope.md). The previously drafted
public open-source documentation & MSRV scope is preserved intact in
[rolled-forward-public-oss-scope.md](./rolled-forward-public-oss-scope.md).

## Quality roadmap & standing invariants check

- **Quality testing roadmap**
  ([fathomdb-quality-testing-roadmap.md](../../notes/fathomdb-quality-testing-roadmap.md)):
  - **Applies in `0.8.33`**: test-suite signal-to-noise hygiene (retiring
    redundant string-grep slice contracts while preserving 100% of real
    engine/SDK/security/release-safety tests and shrinking `agent-verify.sh`
    wall-clock time).
  - **Unchanged / deferred**: no new engine features or schema changes; CUDA
    support policy (`ADR-0.8.28`, CUDA `12.6`) and standing tripwires `T1`–`T3`
    remain untouched (re-verified at Slice 50 close).
- **Published `0.8.32` truth preservation:** `scripts/check-public-doc-truth.py`,
  `scripts/check-release-state-views.sh`, `scripts/release/tegra-pages-retained.json`,
  and `docs/` public truth for `0.8.32` MUST remain 100% intact and passing
  across every slice (no deletion of `release-state-*.json` files required by
  historical published-truth validators).

## Requirements and acceptance signals (`R33-01` – `R33-06`)

| ID | Requirement | Falsifiable acceptance signal |
| --- | --- | --- |
| `R33-01` | Workstation, worktree & `.wake` cleanup | Every `.wake*` file across FathomDB directories/worktrees is archived with origin paths into `/home/coreyt/projects/fathomdb/.wake-archive/` (gitignored); `release-0.8.27-slice-135` (`3.6 GB`, `851` files) and every dirty/ahead legacy worktree (`cypher-try-2`, `0.8.27-slice-55-inspection`, `fathomdb-0.8.29-*`, `.codex/worktrees/`) and stale `/mnt/data/fathomdb*` data dir has an explicit HITL-approved keep/archive/delete disposition executed cleanly; `fathomdb-0.8.31-golden`, `fathomdb-0.8.32-golden`, `~/projects/fathomdb-forks/`, and all non-FathomDB repos remain untouched. |
| `R33-02` | Repo root & top-level directory hygiene | Stray root files (`0.8.23-release-todo.md`, `CORPUS-01-supersession-questions.txt`, `plan-slice-85-recovery.md`, `plan-slice-85-review.md`) are deleted; `test/` vs. `tests/`, `tools/` vs. `scripts/`/`dev/tools/`, `experiments/` vs. `dev/experiments/`, and `data/0.8.26/` are audited and consolidated/resolved; unreferenced one-off experiment binaries (e.g. `scope_schema_experiment.rs`) are dispositioned cleanly with workspace build/tests green. |
| `R33-03` | `dev/` sediment detox + permanent CI guard | `dev/` shrinks from `11,519` files / `621 MB` to `< 400` tracked files and `< 10 MB` on disk (with `≤ 25` live `dev/design/` docs and zero raw `.jsonl`/benchmark dumps in `dev/plans/`); TDD-tested `scripts/check-dev-hygiene.sh` is wired into `scripts/agent-lint.sh` and enforces all budgets on every commit/CI run. |
| `R33-04` | `dev/interfaces/` & contributor map rationalization | `dev/interfaces/` append-only logs (`488 KB`) are refactored into capability-scoped current-state contracts (`≤ 35 KB` each) + thin language deltas; `dev/hygeine-roadmap.md` typo is fixed; `dev/README.md`, `dev/ROADMAP.md`, `dev/design/README.md`, and `dev/design/cross-cutting-change-checklist.md` are current; a fresh read-only agent starting from `AGENTS.md` enumerates all schema+SDK touchpoints in `≤ 4` reads. |
| `R33-05` | `scripts/`, `scripts/tests/` & `agent-verify.sh` runtime trim | Obsolete historical slice-contract shell tests in `scripts/tests/` (`359` files) are retired/consolidated without weakening any security (`AC-036`/`037`/`038`/`050a`/`050c`), release-safety, doc-truth, or engine correctness check; measured full unconfined `./scripts/agent-verify.sh` wall-clock drops significantly from `43.1 min` (target `≤ 15 min`, or documented itemized floor if Rust test compilation dominates). |
| `R33-06` | Dependabot alert cleanup & zero-regression internal closure | Open Dependabot alerts on `main` (`44` at `0.8.32` close) are triaged/resolved where driven by pruned `dev/tools/` sediment; full unconfined `./scripts/agent-verify.sh` (`0` failed, `0` security violations), `scripts/check-dev-hygiene.sh`, `check-public-doc-truth.py` (`0.8.32` untouched), `mkdocs build --strict`, independent `pro` adversarial review (`APPROVE`), and hosted `ci.yml` on `main` all pass; `dev/0.8.33` merges cleanly to `main` with **zero `v0.8.33` tag or external publication**. |

## Scope-to-Slice Plan (Draft)

### Phase A · Prework Audits & Triage (Slices `0–9` — Read-Only, No Deletions Yet)

| Slice | Focus | Primary outputs |
| --- | --- | --- |
| **Slice 0** | Environment, worktree & baseline scaffold | Branch `dev/0.8.33` + worktree `/mnt/data/worktrees/release-0.8.33` (created), `scope.md` + draft `plan.md` (created), provision checkout-owned `.venv`, record exact baseline metrics (`dev/` files/MB, `scripts/` files, `agent-verify.sh` timings, workstation directory table) in `prework/slice-0.md`. |
| **Slice 1** | Dependabot, lockfile & `dev/tools/` binary/dependency audit | `prework/slice-1.md`: enumerate the `44` Dependabot alerts, inspect what comprises `230 MB` in `dev/tools/`, and separate live tools from retired/vendored sediment. |
| **Slice 2** | Repo-wide cruft & `dev/` sediment audit | `prework/slice-2.md`: itemize every candidate in repo root, `dev/plans/` (`363 MB`), `dev/design/` (`242` files), `dev/experiments/` (`13 MB`), `test/`/`tests/`, `tools/`, `experiments/`, `data/`, and dead experiment Rust binaries (`scope_schema_experiment.rs`), verifying no active linter/test breaks when each is pruned (`keep \| archive \| delete`). |
| **Slice 3** | `dev/interfaces/` & contributor map audit | `prework/slice-3.md`: propose exact target capability-scoped contract layout (`≤ 35 KB` each) and `dev/` index refresh (`AGENTS.md` ≤ 4-read orientation map). |
| **Slice 4** | `scripts/` & `scripts/tests/` consolidation & verify-time audit | `prework/slice-4.md`: classify all `359` `scripts/tests/` files and `252` `agent-test.sh` suites (`keep-invariant \| consolidate \| retire-historical`), plus wall-clock profile of `agent-verify.sh` (`43.1 min`) with concrete speedup proposals that keep every real invariant intact. |
| **Slice 5** | Workstation & legacy worktree forensics (incl. `0.8.27-slice-135` & `.wake*`) | `prework/slice-5.md`: deep-dive inspection of `/home/coreyt/projects/fathomdb-worktrees/release-0.8.27-slice-135` (`3.6 GB`, `851` files), `cypher-try-2`, `0.8.27-slice-55-inspection`, `fathomdb-0.8.29-g-integration-20261116` (`ahead=1`), `fathomdb-0.8.29-publication-docs-20261117`, `.codex/worktrees/` (`comp-01-fts-adapter` `ahead=10`), `/mnt/data/fathomdb/` (`4.3 GB`), `/mnt/data/worktrees/fathomdb-0.8.29-*`, `fathomdb-0.8.32-dmflakey-vm`, and complete `.wake*` inventory with exact archive targets under `~/projects/fathomdb/.wake-archive/`. |
| **Slice 6** | Stale contributor docs & `0.8.32` public-truth protection audit | `prework/slice-6.md`: identify stale internal/contributor docs and confirm exact list of historical files (`release-state-*.json`, `STATUS-*.md`, etc.) that `check-public-doc-truth.py` / `check-release-state-views.sh` / `check-design-refs` depend on so pruning never breaks them. |
| **Slice 7** | CI/CD workflow & friction audit | `prework/slice-7.md`: audit `.github/workflows/ci.yml` runtime, redundant jobs, and shell/doc lint friction (plus confirm `ci.yml` on `aa16bb6b0` baseline). |
| **Slice 9** | Consolidated triage, **HITL Gate 1** & Slice 10 plan | `prework/slice-9-triage.md`: scored proposal table (`include / postpone / reject`) + explicit workstation deletion approval manifest. **STOP for owner HITL rulings** before any deletion or code/script edit. |

### Phase B & C · Execution Slice Ladder (Slices `10–50`, Internal-Only)

| Slice | Codename | Scope Mapping | Depends On | Key Deliverables |
| --- | --- | --- | --- | --- |
| **10** | `WORKSTATION-AND-ROOT-CLEANUP` | `R33-01`, `R33-02` | Prework `0–9` | Archive all `.wake*` files to `~/projects/fathomdb/.wake-archive/` (add `.wake-archive/` to `.gitignore`); execute HITL-approved disposition for `release-0.8.27-slice-135` and all stale `/mnt/data/` & `~/projects/fathomdb-worktrees/` & `~/.codex/` FathomDB dirs; delete root stray files and clean up unreferenced root/top-level clutter. |
| **20** | `DEV-SEDIMENT-DETOX` | `R33-03`, `R33-06` | `10` | Prune `dev/plans/`, `dev/tools/`, `dev/experiments/`, and dated `dev/design/` files from `11,519` files / `621 MB` to `< 400` files / `< 10 MB` while preserving required `release-state-*.json` / ADR / memory files; update `check-design-refs` / `document-lifecycle.json` cleanly; remove approved dead experiment binaries; land TDD-tested `scripts/check-dev-hygiene.sh` wired into `scripts/agent-lint.sh`; fix `dev/hygeine-roadmap.md`; resolve/dismiss non-shipping Dependabot alerts. |
| **30** | `INTERFACES-AND-REPO-MAP` | `R33-02`, `R33-04` | `20` | Refactor `dev/interfaces/` into capability-scoped contracts (`≤ 35 KB` each) + thin language deltas; consolidate approved `test/`/`tests/` & `tools/`/`scripts/` overlaps; refresh `dev/README.md`, `dev/ROADMAP.md`, `dev/design/README.md`, `dev/design/cross-cutting-change-checklist.md`, and `AGENTS.md`; pass cold-start `≤ 4`-read orientation proof. |
| **40** | `SCRIPTS-AND-VERIFY-OPTIMIZATION` | `R33-05` | `20`, `30` | Retire/consolidate approved obsolete historical slice-contract tests in `scripts/tests/` (`359` files); optimize `scripts/agent-verify.sh` / `scripts/agent-test.sh` wall-clock from `43.1 min` toward `≤ 15 min` (TDD-verified, zero loss of security, doc-truth, release-safety, or engine test coverage); regenerate `docs/generated/contributor-map.md`. |
| **50** | `INTERNAL-QUALIFICATION-AND-CLOSEOUT` | `R33-06` | `40` | Run full unconfined `./scripts/agent-verify.sh` (recording before/after file count, disk MB, and wall-clock deltas), `scripts/check-dev-hygiene.sh`, `scripts/check-low-core-concurrency.sh`, `check-public-doc-truth.py` (`0.8.32` untouched), `mkdocs build --strict`, `gitleaks`, and independent `pro` adversarial review (`VERDICT: APPROVE`); merge `dev/0.8.33` cleanly to `main`, confirm hosted `ci.yml` green, and remove `/mnt/data/worktrees/release-0.8.33` + `dev/0.8.33`. **No `v0.8.33` tag; no external publication.** |

## Key Risks & Guardrails

1. **Breaking historical release-state / doc-truth / design-ref linters while pruning `dev/`.** `check-public-doc-truth.py`, `check-release-state-views.sh`, `check-design-refs`, and `test_preflight_release_state.py` inspect tracked `dev/plans/release-state-*.json` and selected `STATUS-*.md` files. Slice 6 audits those exact dependencies *before* Slice 20 deletes anything.
2. **Accidental deletion of unmerged local work or non-FathomDB projects.** Slice 5 performs read-only forensics on `release-0.8.27-slice-135`, `fathomdb-0.8.29-g-integration-20261116` (`ahead=1`), `comp-01-fts-adapter` (`ahead=10`), and `cypher-try-2` before HITL Gate 1; `.wake*` files are archived first; non-FathomDB repos under `/mnt/data/worktrees/` and golden DB archives (`0.8.31`, `0.8.32`) are strictly off-limits.
3. **Weakening real test coverage while trimming `scripts/tests/`.** Every test retired in Slice 40 must be mapped either to a stronger live replacement (Rust/Python/TS/linter) or an explicitly retired historical slice artifact, and verified by independent `pro` adversarial review.
4. **Accidental external publish.** `0.8.33` never bumps Axis-W, never creates `v0.8.33`, and never triggers `release.yml`, `promote-npm-release.yml`, or `jetson-tegra-cuda-evidence.yml`.
