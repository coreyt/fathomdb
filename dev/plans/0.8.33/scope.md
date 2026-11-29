---
title: FathomDB 0.8.33 release scope — internal-only repository and workstation hygiene
status: COMPLETE
target_release: 0.8.33
date: 2026-11-29
---

# FathomDB 0.8.33 release scope (internal-only, non-deployed)

## Theme & Release Posture

**Internal-only, non-deployed repository and workstation hygiene release.**
Clean out accumulated historical process sediment, root clutter, test/script
bloat, offline ONNX exporter Dependabot debt, Rust integration-test binary
link bloat, and approved local workstation/worktree sprawl so the repository is
lean, fast to verify (`2m 20s` `--tier=fast`, `25m 52.1s` warm / `32m 09.5s`
cold full `--tier=all` under mandatory TC-74 serial `test-rust`, vs. `43.1 min`
baseline), and cleanly structured before
the subsequent public open-source documentation release.

- **No external deployment:** `0.8.33` merges cleanly onto `main` after full
  local qualification and green hosted `ci.yml`, with **no `v0.8.33` tag**, **no
  Axis-W version bump** (workspace remains at `0.8.32`,
  `public_docs_target_release` remains `0.8.32`), **no registry publishing**
  (crates.io, PyPI, npm, GitHub Releases, Tegra Pages, or Docs Pages), and **no
  product API, runtime, or Schema 39 behavior changes**.
- **Prior public-OSS scope preserved:** The previously drafted public
  open-source readiness, auto-documentation, MkDocs theme, architecture
  diagrams, runnable recipes, and Rust `1.95.0 -> 1.100.0` MSRV scope is
  preserved intact in
  [rolled-forward-public-oss-scope.md](./rolled-forward-public-oss-scope.md)
  for the next public release.
- **Gate 1 owner rulings recorded:** All scope refinements (`G1-01`–`G1-06`)
  are durably recorded in `prework/slice-9-triage.md` (archived in Git history at `470f3a2d4`).

## Baseline Problem Statement (Verified at Slice 0 on `aa16bb6b0` / `f38f33493`)

- `dev/` holds **`11,521` tracked files (`408.21 MB`)** versus **`1,359` tracked
  files (`19.30 MB`)** in `src/` (`8.5×` more process/history files than product
  code): `385.85 MB` (`9,997` files) in `dev/plans/` (`277.75 MB` / `6,600`
  files in `0.8.27/features/slice-135` alone), `8.43 MB` in `dev/experiments/`,
  `3.89 MB` (`243` files) in `dev/design/`, and `0.57 MB` in `dev/interfaces/`.
  In the primary checkout, untracked build/cache artifacts (`dev/research/eu-0`
  `4.0 GiB`, `dev/tools/module-boundary-gate/target` `229 MB`) inflated
  on-disk `dev/` to `4.6 GiB`.
- `scripts/` holds **`1,134` tracked files (`8.83 MB`, `690` files in
  `scripts/tests/` including `359` scripts/helpers and `331` fixtures)**,
  driving full `./scripts/agent-verify.sh` (`252` registered suites) to
  **`43.1 minutes`** (`test-rust` `19.4 min` across `453` binaries / `323` in
  `fathomdb-engine/tests/`, `test-slice30-m-cli` `3.5 min`,
  `test-windows-wal-attribution-ci-job` `2.8–3.1 min`), while **`19` active
  security/release self-tests** sat unwired.
- Repo root contains `4` stray working files (`0.8.23-release-todo.md`,
  `CORPUS-01-supersession-questions.txt`, `plan-slice-85-recovery.md`,
  `plan-slice-85-review.md`) and empty top-level `test/` overlapping `tests/`.
- `44` open Dependabot alerts sit on `main` (`0` shipping: `43` on live offline
  `dev/tools/onnx/export-requirements.txt`, `1` low dev-only `katex` on root
  `package-lock.json`).
- Root SSD `/` is **`90%` full (`90G` free)** with stale FathomDB worktrees
  and regenerable caches across `~/projects/fathomdb-worktrees/` (`4.24 GiB`),
  `~/.codex/worktrees/` (`1.52 GiB` FathomDB-owned), `/mnt/data/worktrees/` &
  `/mnt/data/repos/` (`2.45 GiB` landed `0.8.29`), and primary-repo caches
  (`4.18 GiB`).

## In scope

### 1. Local workstation, worktree & `.wake` hygiene (`R33-01`)

- **Preserve `.wake*` directories without data loss:** COPY both discovered
  FathomDB `.wake/` directories (`/home/coreyt/projects/fathomdb/.wake/` `838M`
  and `go/fathom-integrity/.wake/` `36K`) into
  `/home/coreyt/projects/fathomdb/.wake-archive/` with `PROVENANCE.json`,
  `SHA256SUMS`, and SQLite `PRAGMA integrity_check` (preserving live `.wake/`
  untouched; adding `.wake-archive/` to `.gitignore`).
- **Execute Gate 1–approved workstation manifest (`W3–W7`, `W9`, `22` empty
  Codex stubs):** `DELETE` `release-0.8.27-slice-135` (`3.6G`),
  `qualification-evidence` (`352M`), `0.8.27-slice-55-inspection` (`142M`),
  stray `fathomdb-worktrees/` clutter, landed `/mnt/data` `0.8.29` worktrees +
  continuation repo (`2.45G`), regenerable primary-repo caches (`eu-0/{hf_cache,.venv}`
  `3.95G` keeping `46M` data, `module-boundary-gate/target` `229M`, orphan
  `go/fathom-integrity/` after `.wake` archive), and `22` verified empty
  FathomDB Codex stubs; `ARCHIVE-THEN-DELETE` `cypher-try-2` and Codex
  `comp-01*` into `/mnt/data/fathomdb/archives/`.
- **Strict preservation boundaries (`W8`, `cudarc-reset`, `W11`):** Keep
  `/mnt/data/worktrees/fathomdb-0.8.32-dmflakey-vm` (`G1-04`),
  `/mnt/data/worktrees/fathomdb-0.8.29-cudarc-reset-20261114` (`G1-04`),
  `fathomdb-0.8.{31,32}-golden`, `~/projects/fathomdb-forks/`,
  `~/projects/fathomdb/dev/notes/production-readiness/`,
  `/mnt/data/fathomdb/{0.8.29-S50-data,0.8.29-release-evidence,cleanup-2026-11-17}`,
  `/mnt/data/fathomdb-performance-benchmarking/scale-02`, primary `data/0.8.26`
  symlink, and all non-FathomDB directories strictly untouched.

### 2. Repo root & top-level directory cleanup (`R33-02`)

- Remove the `4` stray root files and empty top-level `test/` (`5` stub READMEs,
  updating `README.md:160` and `src/ts/tests/README.md:4`), preserving `tests/`,
  `data/`, `experiments/`, and `tools/docs/` (with refreshed README).
- Delete unreferenced `src/rust/crates/fathomdb-tc5-benchmark/src/bin/scope_schema_experiment.rs`
  (`3,989` LOC) with workspace build/tests green.

### 3. `dev/` sediment detox, ONNX pin upgrade & permanent CI guard (`R33-03`, `R33-06`)

- Prune tracked `dev/` from `11,521` files / `408.21 MB` down to **`< 400`
  tracked files and `< 10 MiB` tracked**, relocating
  `scripts/check-module-boundaries.sh` `TARGET_DIR` to
  `$REPO_ROOT/target/module-boundary-gate` and relocating active
  `dev/experiments/` / `dev/plans/` test fixtures out of `dev/`.
- Consolidate `dev/design/` to `≤ 25` maintained docs (`23`–`25` + `2` catalogs)
  with lockstep updates to `document-lifecycle.json`,
  `current-owner-authority.json`, and `lint-design-status.sh` `LEGACY_BUDGET`.
- **Keep `scripts/check-design-refs.sh` scoped to active releases** (`G1-01`),
  decoupled from retired `commission-manifest.sh`, while keeping all `12`
  `release-state-*.json` and `0.8.32` published truth 100% intact.
- **Upgrade & re-qualify `dev/tools/onnx/export-requirements.txt`** (`G1-05`)
  to patched CPython 3.12 hash-locked wheels (`torch >= 2.10+cpu`,
  `transformers >= 5.10`, `filelock >= 4.2.1`, `setuptools >= 84.1`) to
  genuinely close the `43` ONNX alerts (triage/dismiss `#77` low root `katex`
  without injecting banned npm `overrides`); retire stale `src/python/uv.lock`.
- Wire TDD-tested `scripts/check-dev-hygiene.sh` into `scripts/agent-lint.sh`
  enforcing tracked `dev/` `< 400` files / `< 10 MiB`, banned untracked build
  dirs (`dev/tools/module-boundary-gate/target`, `dev/target`), `≤ 25`
  maintained `dev/design/` docs, banned `dev/plans/**` dump extensions, root
  allowlist, and (from Slice 30) `≤ 35 KiB` per `dev/interfaces/**/*.md` file.

### 4. `dev/interfaces/` & contributor map rationalization (`R33-04`)

- Refactor `dev/interfaces/` via Option A (`7` shared `contracts/*.md` + thin
  in-place `{rust,rust-sdk,python,typescript}.md` deltas + slimmed `cli.md` /
  `wire.md` + `mcp.md` / `mcp-tools.md` + `README.md`, every file `≤ 35 KiB`).
- Rename `dev/hygeine-roadmap.md` -> `dev/hygiene-roadmap.md`; refresh
  `dev/README.md`, `dev/ROADMAP.md`, `ROADMAP.md`, `dev/design/README.md`,
  `dev/design/cross-cutting-change-checklist.md` (closing all `8` omitted
  registries), `dev/traceability.md`/`dev/test-plan.md` banners, broken
  `docs/operations/worktree-consolidation.md:80`, and `AGENTS.md` Task Router;
  pass `≤ 4`-read cold-start proof.

### 5. `scripts/`, `scripts/tests/`, `agent-verify.sh` & Rust test grouping (`R33-05`, `R33-07`)

- Retire `67` historical registered suites (`174` `scripts/tests/` files) +
  `155` dead non-test `scripts/` files, consolidate `69` micro-suites, and wire
  all **`19` currently-unwired active security/release self-tests**.
- Optimize `test-rust-workspace.sh` (parallel `--no-run` before `TC-74` serial
  execution), `test-slice30-m-cli`, `test-windows-wal-attribution-ci-job`
  (Python rewrite), `agent-lint-shell.sh`, `test-md-generators`,
  `agent-typecheck.sh`, `agent-security.sh`, `fast`-tier worker pool (`-P 8`),
  and `ci.yml` tool caching/deduplication.
- **Hybrid Rust integration-test binary grouping (`G1-06` / Slice 50):** Keep
  externally pinned, process-isolation (`std::env`, `configure_runtime`,
  `/proc/self`, `VmRSS`, close-reopen `flock`, process-global counters/traces),
  and singleton `fathomdb-engine/tests/*.rs` binaries intact (`79` standalone)
  and group the remaining `244` pure binaries by `(required-features,
  #![cfg(...)])` class into `14` grouped `tests/<group>/main.rs` crates (`323
  -> 93` engine binaries [`-71.2%`], `456 -> 226` workspace targets [`-50.4%`])
  with 100% 1-to-1 `#[test]` bijection. *(Reconciled variance: keeping mandatory
  TC-74 serial `--test-threads=1` execution in `scripts/test-rust-workspace.sh`
  sets an `18m 17.6s` serial floor; measured unconfined `agent-verify.sh` drops
  from `43.1 min` to `25m 52.1s` warm [`-40.0%`], `32m 09.5s` cold [`-25.4%`],
  `2m 20s` `--tier=fast`, `7m 34.4s` non-`test-rust` warm, and `81.5s` cold
  engine-edit link delta.)*

## Out of scope

- Any public release, version bump, `v0.8.33` tag, or external deployment
  (crates.io, PyPI, npm, GitHub Releases, Tegra Pages, Docs Pages).
- Any engine, schema (`SCHEMA_VERSION = 39`), SDK, CLI, MCP, or Inspector
  feature or public-API changes.
- Public documentation overhaul, MkDocs theme upgrade, auto-generated API docs,
  architecture diagrams, runnable `docs/recipes/`, `CONTRIBUTING.md` / OSS
  community files, Rust `1.95.0 -> 1.100.0` MSRV upgrade, and single-agent
  default guidance review (preserved in
  [rolled-forward-public-oss-scope.md](./rolled-forward-public-oss-scope.md)).
- Multi-version migration generalization and personal-agent adapters
  ([0.8.34/scope.md](../0.8.34/scope.md)) and publishable competitive benchmarks
  ([0.8.35/scope.md](../0.8.35/scope.md)).
