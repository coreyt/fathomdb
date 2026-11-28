---
title: FathomDB 0.8.33 release scope — internal-only repository and workstation hygiene
status: DRAFT
target_release: 0.8.33
date: 2026-11-28
---

# FathomDB 0.8.33 release scope (internal-only, non-deployed)

## Theme & Release Posture

**Internal-only, non-deployed repository and workstation hygiene release.**
Clean out accumulated historical process sediment, root clutter, test/script
bloat, and local workstation/worktree sprawl so the repository is lean, fast to
verify, and ready for the subsequent public open-source documentation release.

- **No external deployment:** `0.8.33` merges cleanly onto `main` after full
  local qualification and green hosted `ci.yml`, with **no `v0.8.33` tag**, **no
  Axis-W version bump** (workspace remains at `0.8.32`, `public_docs_target_release`
  remains `0.8.32`), **no registry publishing** (crates.io, PyPI, npm, GitHub
  Releases, Tegra Pages, or Docs Pages), and **no product API, runtime, or
  Schema 39 behavior changes**.
- **Prior public-OSS scope preserved:** The previously drafted public
  open-source readiness, auto-documentation, MkDocs theme, architecture
  diagrams, runnable recipes, and Rust `1.95.0 -> 1.100.0` scope is preserved
  intact in [rolled-forward-public-oss-scope.md](./rolled-forward-public-oss-scope.md)
  for the next public release.

## Baseline Problem Statement (Measured at `0.8.32` Close, `aa16bb6b0`)

- `dev/` holds **`11,519` tracked files (`621 MB`)** versus **`1,359` tracked
  files (`116 MB`)** in `src/` (`8.5×` more process/history files than product
  code): `363 MB` in `dev/plans/`, `230 MB` in `dev/tools/`, `13 MB` in
  `dev/experiments/`, `4.4 MB` in `dev/design/`.
- `scripts/` holds **`1,134` tracked files (`15 MB`, `359` files in
  `scripts/tests/`)**, driving full `./scripts/agent-verify.sh` (`252`
  registered suites) to **`43.1 minutes`** (`test-rust` `19.4 min`,
  `test-slice30-m-cli` `3.5 min`, `test-windows-wal-attribution-ci-job`
  `2.8 min`).
- Repo root contains stray working files (`0.8.23-release-todo.md`,
  `CORPUS-01-supersession-questions.txt`, `plan-slice-85-recovery.md`,
  `plan-slice-85-review.md`) and overlapping top-level directories (`test/` vs.
  `tests/`, `tools/` vs. `scripts/` vs. `dev/tools/`, `experiments/` vs.
  `dev/experiments/`).
- Local workstation holds **~10+ GB** of stale FathomDB directories and legacy
  worktrees across `/mnt/data/fathomdb/` (`4.3 GB`),
  `/mnt/data/fathomdb-performance-benchmarking/` (`93 MB`),
  `/mnt/data/worktrees/fathomdb-0.8.29-*` & `fathomdb-0.8.32-dmflakey-vm`
  (`~3.4 GB`), `~/projects/fathomdb-worktrees/` (`4.2 GB`, including
  `release-0.8.27-slice-135` at `3.6 GB` / `851` untracked files), and
  `~/.codex/worktrees/`.

## In scope

### 1. Local workstation, worktree & `.wake` hygiene

- **Preserve `.wake*` files without data loss:** Scan all FathomDB directories
  and legacy worktrees for `.wake` / `*.wake*` files and copy them into
  `/home/coreyt/projects/fathomdb/.wake-archive/` (preserving origin-relative
  paths and adding `.wake-archive/` to `.gitignore` so it stays local and
  untracked).
- **Forensic investigation of `release-0.8.27-slice-135` (`3.6 GB`, `851`
  untracked files):** Inspect `dev/plans/0.8.27/features/slice-135/results/2026-10-07-*`
  and determine whether any benchmark findings are unrecorded in tracked docs or
  safe to archive/delete.
- **Forensic disposition of remaining dirty/ahead worktrees & data dirs:**
  Inspect every FathomDB-owned directory under `/mnt/data/fathomdb/`,
  `/mnt/data/fathomdb-performance-benchmarking/`, `/mnt/data/worktrees/fathomdb-*`,
  `~/projects/fathomdb-worktrees/`, and `~/.codex/worktrees/` (including
  `cypher-try-2`, `0.8.27-slice-55-inspection`,
  `fathomdb-0.8.29-g-integration-20261116` `ahead=1`,
  `fathomdb-0.8.29-publication-docs-20261117`, `fathomdb-0.8.32-dmflakey-vm`,
  `qualification-evidence`, `comp-01-fts-adapter` `ahead=10`, and
  `comp01-release-base-draft`), produce a scored keep/archive/delete manifest at
  HITL Gate 1, and execute only owner-approved deletions.
- **Strict preservation boundaries:** Never delete or mutate
  `fathomdb-0.8.31-golden`, `fathomdb-0.8.32-golden`,
  `~/projects/fathomdb-forks/` (unless explicitly ruled), `~/projects/fathomdb/dev/notes/production-readiness/`,
  or any non-FathomDB project directories under `/mnt/data/worktrees/`.

### 2. Repo root & top-level directory cleanup

- Remove stray working files committed at repo root (`0.8.23-release-todo.md`,
  `CORPUS-01-supersession-questions.txt`, `plan-slice-85-recovery.md`,
  `plan-slice-85-review.md`).
- Audit and reconcile overlapping top-level directories (`test/` vs. `tests/`,
  `tools/` vs. `scripts/` vs. `dev/tools/`, `experiments/` vs.
  `dev/experiments/`, `data/0.8.26/`).
- Audit one-off experiment binaries in workspace crates (such as
  `src/rust/crates/fathomdb-tc5-benchmark/src/bin/scope_schema_experiment.rs`,
  `3,989` LOC) and remove/archive any dead scaffolding no longer referenced by
  active gates.

### 3. `dev/` sediment detox & permanent CI budget guard

- Prune `dev/` from `11,519` tracked files / `621 MB` down to **`< 400` files
  and `< 10 MB`** while preserving git tag archaeology (`v0.8.26`–`v0.8.32`):
  - **`dev/plans/`** (`363 MB`): prune closed pre-`0.8.32` slice dumps,
    intermediate scratch packets, and committed raw evidence/benchmark dumps
    (including the `284 MB` `dev/plans/0.8.27/features/` subtree and historical
    `dev/plans/runs/` where superseded, keeping required `release-state-*.json`
    published receipts intact for `check-public-doc-truth.py` /
    `check-release-state-views.sh`).
  - **`dev/tools/`** (`230 MB`): inspect what occupies `230 MB` (build outputs,
    vendored node/python/rust artifacts, retired tools) and remove all
    non-essential sediment while keeping live linters (`md_neutrality_guard.py`,
    `module-boundary-gate`, etc.).
  - **`dev/design/`** (`4.4 MB`, `~242` files): separate live subsystem owner
    docs (`≤ 25` active files indexed by `dev/design/README.md`) from dated
    historical slice designs whose contracts now live in code, tests, and ADRs.
  - **`dev/experiments/`** (`13 MB`): prune obsolete measurement dumps that are
    not referenced by active gates.
- Wire a permanent TDD-tested anti-regrowth guard
  (`scripts/check-dev-hygiene.sh`) into `scripts/agent-lint.sh` enforcing `dev/`
  file/size budgets (`< 400` files, `< 10 MB`), `≤ 25` live `dev/design/` docs,
  `≤ 35 KB` per `dev/interfaces/` file, and rejecting committed raw
  `.jsonl`/benchmark dumps under `dev/plans/`.

### 4. `dev/interfaces/` & contributor map rationalization

- Refactor append-only chronological slice logs
  (`dev/interfaces/{rust,rust-sdk,python,typescript}.md`, `488 KB`) into concise,
  capability-scoped current-state contracts (`≤ 35 KB` each) plus thin
  language-delta files.
- Fix `dev/hygeine-roadmap.md` filename typo and staleness; refresh
  `dev/README.md`, `dev/ROADMAP.md`, `dev/design/README.md`, and
  `dev/design/cross-cutting-change-checklist.md`.
- Verify cold-start agent orientation: a fresh read-only agent starting from
  `AGENTS.md` can enumerate all touchpoints for a schema + SDK change in
  `≤ 4` file reads with zero missed registries.

### 5. `scripts/`, `scripts/tests/` & `agent-verify.sh` bloat reduction

- Audit all `1,134` tracked files in `scripts/` and `359` files in
  `scripts/tests/` (`252` suites in `scripts/agent-test.sh`).
- Retire or consolidate redundant historical slice-contract / string-grep shell
  tests whose invariants are already enforced by real Rust/Python/TS tests or
  active linters — without weakening any security (`AC-036`/`037`/`038`/`050a`/`050c`),
  release-safety, doc-truth, or engine correctness gate.
- Profile and optimize the slowest serial bottlenecks in `scripts/agent-verify.sh`
  (targeting **`≤ 15 min`** full wall-clock vs. `43.1 min` baseline, with
  measured before/after receipts).
- Triage the `44` open Dependabot alerts on `main` (cleaning up alerts caused by
  pruned `dev/tools/` lockfiles and documenting any remaining shipping alerts).

## Out of scope

- Any public release, version bump, `v0.8.33` tag, or external deployment
  (crates.io, PyPI, npm, GitHub Releases, Tegra Pages, Docs Pages).
- Any engine, schema (`SCHEMA_VERSION = 39`), SDK, CLI, MCP, or Inspector
  feature or public-API changes.
- Public documentation overhaul, MkDocs theme upgrade, auto-generated API docs,
  architecture diagrams, runnable `docs/recipes/`, `CONTRIBUTING.md` / OSS
  community files, Rust `1.95.0 -> 1.100.0` MSRV upgrade, and single-agent
  default guidance review (all preserved in
  [rolled-forward-public-oss-scope.md](./rolled-forward-public-oss-scope.md)
  for the next public release).
- Multi-version migration generalization and personal-agent adapters
  ([0.8.34/scope.md](../0.8.34/scope.md)) and publishable competitive benchmarks
  ([0.8.35/scope.md](../0.8.35/scope.md)).
