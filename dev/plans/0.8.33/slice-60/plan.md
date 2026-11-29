---
title: FathomDB 0.8.33 Slice 60 Plan — Internal Qualification & Closeout
status: DRAFT_FOR_REVIEW
target_release: 0.8.33
slice: 60
date: 2026-11-28
---

# Slice 60 Plan · `INTERNAL-QUALIFICATION-AND-CLOSEOUT` (`0.8.33`)

> **Branch / Worktree:** `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33` (base `origin/main` `aa16bb6b0`).
> **Depends On:** Slices `10`, `20`, `30`, `40`, and `50` landed cleanly on `dev/0.8.33`.
> **Authorizing Policy:** Internal-only, non-deployed hygiene release (`R33-01`–`R33-07`, [plan.md](../plan.md), [scope.md](../scope.md), [HANDOFF-FROM-0.8.32.md](../HANDOFF-FROM-0.8.32.md), [slice-9-triage.md](../prework/slice-9-triage.md), [RELEASE-AND-SLICE-PLANNING-TEMPLATE.md](../../prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md)). **Zero `v0.8.33` tag, zero Axis-W bump (`0.8.32`), zero external publication.**

## Slice Prep

### 1. Goals & Non-Goals

#### Goals

1. Qualify the integrated `0.8.33` candidate unconfined on the host (`./scripts/agent-verify.sh` cold/engine-touched and warm both `< 15 min`, `check-dev-hygiene.sh`, `check-low-core-concurrency.sh`, `check-test-target-coverage.py`, standing tripwires `T1`–`T3`, `check-public-doc-truth.py`, `mkdocs build --strict`, `gitleaks-current.sh`, `check-transcript-hygiene.sh`, and zero-deployment invariants).
2. Record the complete before/after delta table against Slice 0 ([slice-0.md](../prework/slice-0.md)) across `dev/` tracked files/MB, `scripts/` files/suites, `fathomdb-engine` test binaries, and `/` + `/mnt/data` freed GiB.
3. Pass independent read-only adversarial review (`ROLE_REVIEWER`, `TIER_DEEP` / `pro`) over `origin/main..HEAD` (`VERDICT: APPROVE`), author closeout docs (`status.md`, `CLOSEOUT.md`, `plan.md` `status: COMPLETE`), confirm [rolled-forward-public-oss-scope.md](../rolled-forward-public-oss-scope.md) is intact, and evaluate `dev/agent-memory/` for durable operational lessons.
4. Cleanly integrate `dev/0.8.33` into `main`, watch hosted `.github/workflows/ci.yml` on `main` to `success` across all jobs, verify GitHub Dependabot alerts on `main` drop `44 -> 0`, and execute Phase D worktree/branch cleanup and primary-checkout sync without touching preserved host assets.

#### Non-Goals (Strict Zero-Deploy & Preservation Boundaries)

- **Zero external deployment:** Never bump Axis-W (`0.8.32`), never alter `SCHEMA_VERSION = 39`, never create or push `v0.8.33*` tags, and never trigger `release.yml`, `promote-npm-release.yml`, `jetson-tegra-cuda-evidence.yml`, or `docs-pages.yml` publication.
- **Zero product-API/runtime changes:** Zero diffs across `src/rust/crates/fathomdb-*/src/` runtime/API/Schema logic beyond Slice 20/50 cleanup/test grouping.
- **Zero mutation of preserved paths:** Leave `/home/coreyt/projects/fathomdb/.wake/`, `.wake-archive/`, `data/0.8.26` symlink (`D` entries untouched — never `git restore`), `dev/notes/production-readiness/`, `46 MB` `dev/research/eu-0/` (`19` data files), `fathomdb-0.8.{31,32}-golden`, `fathomdb-0.8.32-dmflakey-vm`, `fathomdb-0.8.29-cudarc-reset-20261114`, `~/projects/fathomdb-forks/`, and `/mnt/data/fathomdb/*` untouched.

### 2. Draft Needs, Requirements & Acceptance Criteria

| AC ID | Scope Ref | Falsifiable Assertion & Verification Signal |
| --- | --- | --- |
| `AC33-60-01` | `R33-05`, `R33-07` | Unconfined `./scripts/agent-verify.sh` (`STRICT=1`, `AC-036` ptrace executed, `0` excluded suites, `.venv` + `src/ts/node_modules` active) exits `0` in **`< 15 min` both cold/engine-touched and warm** (vs. `43.1 min` baseline); `cargo test -p fathomdb-inspector --locked --offline` exits `0`. |
| `AC33-60-02` | `R33-01`–`R33-03`, `R33-07` | `bash scripts/check-dev-hygiene.sh` exits `0` in `/mnt/data/worktrees/release-0.8.33` (`< 400` tracked `dev/` files, `< 10 MiB`, `<= 25` maintained `dev/design/` docs, `dev/interfaces/**/*.md <= 35 KiB`) AND passes read-only dry-run verification against `/home/coreyt/projects/fathomdb` (confirming preserved `46 MB` `eu-0/` `19` data files produce zero false failures and banned build dirs are absent); full before/after delta table recorded. |
| `AC33-60-03` | `HANDOFF-04`, `R33-07` | Unconfined `bash scripts/check-low-core-concurrency.sh --require-taskset` (`taskset -c 0,1`, 3 iterations on `slice41_frozen_read_stability` & `slice40_status_cache`) and `.venv/bin/python scripts/check-test-target-coverage.py` (`0` uncovered targets, `0` matrix drift, `0` stale allowlist entries) both exit `0`. |
| `AC33-60-04` | Standing Gates, `R33-06` | Standing tripwires `T1`–`T3` **NOT FIRED** (`overflow_chunking_{fusion,embedder}_tripwire` pass; zero `packed_popcount`/`exact_scan`/`centroid_id` in `src/`); `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` retargeted to `0.8.34` via `ledgerwrite.py`; `python3 scripts/check-public-doc-truth.py` (`0.8.32`), `mkdocs build --strict`, `agent-lint-docs.sh`, `check-release-state-views.sh`, `check-ledgers.sh`, `check-board-currency.sh`, `gitleaks-current.sh`, and `check-transcript-hygiene.sh` all exit `0`. |
| `AC33-60-05` | Zero-Deploy Invariant | `bash scripts/set-version.sh --check-files` emits `ok: Axis W = 0.8.32; Axis E = 0.8.0` across Rust, Python (`fathomdb`, `fathomdb-cli`, `fathomdb-mcp`), CLI, MCP, and TS; `src/inspector/Cargo.toml` = `0.3.0`; `dev/platform-capabilities.json` `"release"` = `"0.8.32"`; `SCHEMA_VERSION == 39`; `git tag -l 'v0.8.33*'` and `git ls-remote --tags origin 'refs/tags/v0.8.33*'` are empty; zero `release.yml`/`promote-npm-release.yml` runs. |
| `AC33-60-06` | Review & Closeout | Independent read-only `ROLE_REVIEWER` (`pro`) audit of `origin/main..HEAD` returns `VERDICT: APPROVE` (`0 P1`, `0 P2`); `dev/plans/0.8.33/slice-60/status.md`, `dev/plans/0.8.33/CLOSEOUT.md`, and `dev/plans/0.8.33/plan.md` (`status: COMPLETE`) land cleanly with `check-dev-hygiene.sh` green (`< 400` files); [rolled-forward-public-oss-scope.md](../rolled-forward-public-oss-scope.md) unchanged vs. `aa16bb6b0`; `dev/agent-memory/` reviewed. |
| `AC33-60-07` | CI, Dependabot & Phase D | `dev/0.8.33` cleanly merges to `main` (NO `v0.8.33` tag); hosted `.github/workflows/ci.yml` on `main` completes `success` across all triggered jobs; GitHub open Dependabot alerts on `main` = **`0`** (`43` ONNX auto-resolved + `#77` `katex` dismissed); `/mnt/data/worktrees/release-0.8.33` removed, `worktree prune` run, `dev/0.8.33` deleted, and `/home/coreyt/projects/fathomdb` synced via `pull --ff-only` with `check-dev-hygiene.sh` green and preserved assets intact. |

### 3. Architecture & Draft Design

Slice 60 introduces zero product or architecture changes; it runs a **five-stage qualification-to-closure workflow**:

1. **Stage A — Local Qualification (Unconfined on `/mnt/data/worktrees/release-0.8.33`):** Execute cold/engine-touched and warm `./scripts/agent-verify.sh`, `fathomdb-inspector` Cargo tests, `check-dev-hygiene.sh` (worktree + primary read-only dry-run), `check-low-core-concurrency.sh`, `check-test-target-coverage.py`, standing tripwires `T1`–`T3`, `0.8.32` doc/contract truth, `mkdocs build --strict`, `gitleaks-current.sh`, `check-transcript-hygiene.sh`, and zero-deployment assertions on clean code.
2. **Stage B — Ledger Retarget, Memory Review & Closeout Docs:** Retarget `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` (`0.8.32 -> 0.8.34`) via `ledgerwrite.py`, check `dev/agent-memory/` for concise durable `0.8.33` lessons, and write `dev/plans/0.8.33/slice-60/status.md`, `dev/plans/0.8.33/CLOSEOUT.md`, and `dev/plans/0.8.33/plan.md` (`status: COMPLETE`), proving `dev/` remains `< 400` tracked files / `< 10 MiB`.
3. **Stage C — Independent Adversarial Review (`pro`) & Final Scoped Gate:** Submit `git diff origin/main..HEAD` and receipts to `ROLE_REVIEWER` (`TIER_DEEP`) -> `VERDICT: APPROVE`; re-run scoped markdown/doc/hygiene/security checks on the final pre-merge commit per [AGENTS.md](../../../../AGENTS.md) § 3.
4. **Stage D — `main` Integration, Hosted CI & Dependabot Closure:** Fast-forward (or clean merge if `origin/main` advanced, re-qualifying if needed) `dev/0.8.33` -> `main`, push `HEAD:refs/heads/main`, watch hosted `ci.yml` to `success` across all cross-OS jobs, confirm open Dependabot alerts on `main` drop `44 -> 0`, and prune superseded remote `origin/dependabot/pip/dev/tools/onnx/*` branches.
5. **Stage E — Phase D Worktree & Primary Checkout Cleanup:** Sync `/home/coreyt/projects/fathomdb` via `git pull --ff-only origin main` (leaving `data/0.8.26` symlink, `.wake/`, `.wake-archive/`, `dev/notes/production-readiness/`, and `46 MB` `eu-0/` data untouched), confirm `check-dev-hygiene.sh` passes in primary checkout, remove `/mnt/data/worktrees/release-0.8.33`, run `worktree prune`, and delete merged `dev/0.8.33`.

### 4. Prerequisites Discovered

1. **Unconfined host executor (`BypassSandbox: true`):** Required for `AC-036` (`strace` `PTRACE_TRACEME`), `taskset -c 0,1`, reading `/home/coreyt/projects/fathomdb` (`eu-0/`), and Phase D `git worktree remove` / `worktree prune` (sandboxes hide parent `.git/worktrees/` or fail open on `prunable` worktrees).
2. **Worktree TS & Python parity:** Confirm `src/ts/node_modules` (`(cd src/ts && npm ci)`) and checkout-owned `.venv` (`bash scripts/setup-python-owned.sh --provision`) are present before running `./scripts/agent-verify.sh` so TS and Python never emit skip notices.
3. **Cross-slice contracts inherited from Slices 20–50:**
   - Slice 20's `scripts/check-dev-hygiene.sh` must expose a read-only dry-run / untracked-check path (e.g., `--root <dir> --untracked-only` or equivalent) so Slice 60 can validate `/home/coreyt/projects/fathomdb`'s preserved `46 MB` `eu-0/` data pre-merge without tripping on pre-merge `main`'s `11,521` tracked `dev/` files.
   - Slice 50 must keep `slice40_status_cache` and `slice41_frozen_read_stability` as standalone targets (required by `scripts/check-low-core-concurrency.sh`) and keep `scripts/test-feature-matrix.toml` drift-free.
   - Tracked `dev/` count entering Slice 60 must leave `<= 397` files before adding `slice-60/status.md` and `CLOSEOUT.md` so total `dev/` stays `< 400`.
4. **Watchdog cadence:** Monitor cold `agent-verify.sh` and hosted `ci.yml` (`gh run watch`) with `<= 15 min` progress checks per [execution-and-review-traps.md](../../../agent-memory/execution-and-review-traps.md).

### 5. TDD Implementation & Verification Plan

#### Pre-Closeout Invariant Checks (Before Final Qualification)

- Confirm `git -C /mnt/data/worktrees/release-0.8.33 status --porcelain` is empty, `git fetch origin main` (never `--depth=1`) succeeds, and `dev/` count has headroom (`<= 397` tracked files).
- Confirm Slice 20 ONNX pin upgrade (`dev/tools/onnx/export-requirements.txt`) already re-qualified `--verify` export + `ort_bge_embeds_384` + `candle_onnx_equivalence` (rerun `python3 -m unittest discover -s scripts/sbom-survey/tests` + CPU ONNX equivalence with on-host `ORT_DYLIB_PATH` if touched since Slice 20).

#### Stage A — Unconfined Qualification Suite, Timings & Delta Capture

```bash
cd /mnt/data/worktrees/release-0.8.33
[ -d src/ts/node_modules ] || (cd src/ts && npm ci)
# 1. Cold/engine-touched full verify (< 15 min target; mtime touch leaves zero git diff)
touch src/rust/crates/fathomdb-engine/src/lib.rs
AGENT_VERBOSE=1 ./scripts/agent-verify.sh
# 2. Warm full verify (< 15 min target)
AGENT_VERBOSE=1 ./scripts/agent-verify.sh
cargo test --locked --offline -p fathomdb-inspector
# 3. Dev hygiene in release worktree + read-only dry-run on primary checkout (eu-0/ preserved)
bash scripts/check-dev-hygiene.sh
bash scripts/check-dev-hygiene.sh --root /home/coreyt/projects/fathomdb --untracked-only
# 4. Low-core concurrency + strict target coverage
bash scripts/check-low-core-concurrency.sh --require-taskset
.venv/bin/python scripts/check-test-target-coverage.py
```

Record exact before/after metrics in `dev/plans/0.8.33/slice-60/status.md` and `dev/plans/0.8.33/CLOSEOUT.md`:

| Metric | Slice 0 Baseline (`aa16bb6b0`) | Slice 60 Final | Delta |
| --- | --- | --- | --- |
| Full `agent-verify.sh` (warm / cold-engine) | `43.1 min` | `< 15 min` / `< 15 min` | Measured |
| Tracked `dev/` files / MiB (`git ls-files`) | `11,521` / `408.21 MB` | `< 400` / `< 10 MiB` | Measured |
| Tracked `scripts/` files / `agent-test.sh` suites | `1,134` / `252` | Measured (`~115` suites) | Measured |
| `fathomdb-engine/tests/` binaries & `#[test]` parity | `323` binaries (`3,498` workspace tests) | `~30` binaries (`100%` parity) | Measured |
| Disk free (`/` and `/mnt/data`, `df -h`) | `/` `90G` (`90%`) / `/mnt/data` `658G` (`30%`) | Measured | Measured |

#### Stage A (Continued) — Tripwires `T1`–`T3`, `0.8.32` Public Truth, Security & Zero-Deploy Audit

```bash
cargo test --locked --offline -p fathomdb-engine --lib fusion::tests::overflow_chunking_fusion_tripwire -- --exact
cargo test --locked --offline -p fathomdb-embedder --features default-embedder --lib candle_bge::tests::overflow_chunking_embedder_tripwire -- --exact
! grep -rnE 'packed_popcount|exact_scan|centroid_id' src/
python3 scripts/check-public-doc-truth.py
mkdocs build --strict
bash scripts/agent-lint-docs.sh
python3 scripts/generate-public-docs.py --check
bash scripts/check-release-state-views.sh
python3 scripts/release-current.py
python3 scripts/check-release-contract-truth.py
bash scripts/check-platform-capabilities.sh
bash scripts/check-governed-surface-pin.sh
python3 scripts/check-sdk-surface-parity.py
python3 scripts/check-sdk-surface-parity.py --binding rust --rust-crate src/rust/crates/fathomdb-sdk
bash scripts/check-pinned-override-rot.sh
bash scripts/check-license-consistency.sh
bash scripts/check-board-currency.sh
bash scripts/check-ledgers.sh
bash scripts/security/gitleaks-current.sh
bash scripts/check-transcript-hygiene.sh
bash scripts/set-version.sh --check-files
test -z "$(git tag -l 'v0.8.33*')"
test -z "$(git ls-remote --tags origin 'refs/tags/v0.8.33*')"
git diff --exit-code origin/main..HEAD -- dev/plans/0.8.33/rolled-forward-public-oss-scope.md dev/platform-capabilities.json scripts/release/tegra-pages-retained.json
```

#### Stage B — Ledger Retarget, Closeout Docs & Memory Review

- Inspect `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` via `python3 dev/agent-tools/ledgerwatch/ledgerwatch.py --project latest --json dev/todos-and-considerations-ledger.jsonl` and retarget to `0.8.34` via `dev/agent-tools/ledgerwrite/ledgerwrite.py --profile todos --expected-prior-seq <SEQ>` (recording `T1`–`T3` NOT FIRED on `0.8.33`), then verify `bash scripts/check-ledgers.sh`.
- Review `dev/agent-memory/` (`execution-and-review-traps.md`, `release-and-packaging-traps.md`, `hardware-and-host-notes.md`) and add concise product-generic lessons only if durable `0.8.33` findings warrant it.
- Author `dev/plans/0.8.33/slice-60/status.md` and `dev/plans/0.8.33/CLOSEOUT.md`, and update `dev/plans/0.8.33/plan.md` to `status: COMPLETE` (confirming `dev/` stays `< 400` files / `< 10 MiB`).

#### Stage C — Independent Adversarial Review (`pro`) & Final Pre-Merge Gate

- Spawn independent read-only `ROLE_REVIEWER` (`Model: "pro"`, `TypeName: "research"`) over `git diff origin/main..HEAD`, all Slice 60 qualification receipts, and zero-deployment assertions -> require `VERDICT: APPROVE` (`0 P1`, `0 P2`).
- Run scoped final checks on the closeout commit (`./scripts/agent-lint-md.sh`, `bash scripts/check-dev-hygiene.sh`, `python3 scripts/check-public-doc-truth.py`, `mkdocs build --strict`, `bash scripts/check-ledgers.sh`, `bash scripts/check-transcript-hygiene.sh`, `bash scripts/security/gitleaks-current.sh`) and commit cleanly on `dev/0.8.33`.

#### Stage D & E — Merge to `main`, Hosted CI, Dependabot `44 -> 0` & Phase D Cleanup

```bash
cd /mnt/data/worktrees/release-0.8.33
git fetch origin main
git merge-base --is-ancestor origin/main HEAD   # else rebase/merge cleanly and re-verify
git push origin HEAD:refs/heads/main            # NO v0.8.33 tag!
MAIN_SHA="$(git rev-parse HEAD)"
gh run list --workflow ci.yml --branch main --commit "$MAIN_SHA" --limit 5
gh run watch <CI_RUN_ID> --exit-status
test -z "$(gh run list --workflow release.yml --limit 5 --json headSha --jq '.[] | select(.headSha=="'"$MAIN_SHA"'")')"
gh api 'repos/fathomadb/fathomdb/dependabot/alerts?state=open&per_page=100' --jq 'length'   # expect 0
gh api repos/fathomadb/fathomdb/dependabot/alerts/77 --jq '.state + ":" + (.dismissed_reason // "")'
# Prune superseded ONNX dependabot branches once 43 ONNX alerts confirm auto-resolved:
git push origin --delete dependabot/pip/dev/tools/onnx/filelock-4.2.1 dependabot/pip/dev/tools/onnx/setuptools-84.1.0 dependabot/pip/dev/tools/onnx/transformers-5.10.1
cd /home/coreyt/projects/fathomdb
git pull --ff-only origin main
bash scripts/check-dev-hygiene.sh
git worktree remove --force /mnt/data/worktrees/release-0.8.33
git worktree prune
git branch -d dev/0.8.33
git worktree list
df -h / /mnt/data
```

Confirm `/home/coreyt/projects/fathomdb` preserves its `data/0.8.26` symlink (`D` entries intact), `.wake/`, `.wake-archive/`, `dev/notes/production-readiness/`, and `46 MB` `dev/research/eu-0/` (`19` data files), and record final hosted CI + Dependabot + Phase D completion receipts.
