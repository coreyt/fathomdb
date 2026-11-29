---
title: FathomDB 0.8.33 Slice 60 Plan — Internal Qualification & Closeout
status: COMPLETE
target_release: 0.8.33
slice: 60
date: 2026-11-29
---

# Slice 60 Plan · `INTERNAL-QUALIFICATION-AND-CLOSEOUT` (`0.8.33`)

> **Branch / Worktree:** `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33` (base `origin/main` `aa16bb6b0`).
> **Depends On:** Slices `10`, `20`, `30`, `40`, and `50` (`c877cbe38`, final code/script commit) landed cleanly on `dev/0.8.33`.
> **Authorizing Policy:** Internal-only, non-deployed hygiene release (`R33-01`–`R33-07`, [plan.md](../plan.md), [scope.md](../scope.md), [HANDOFF-FROM-0.8.32.md](../HANDOFF-FROM-0.8.32.md), [slice-9-triage.md](../prework/slice-9-triage.md), [dev/design/release.md](../../../design/release.md) § "Nonpublishing qualification while Pages is held", [RELEASE-AND-SLICE-PLANNING-TEMPLATE.md](../../prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md)). **Zero `v0.8.33` tag, zero Axis-W bump (`0.8.32`), zero external publication (including zero `docs-pages.yml` deploy).**

## Slice Prep

### 1. Goals & Non-Goals

#### Goals

1. Qualify the integrated `0.8.33` candidate unconfined on the host: preserve the clean-tree cold (`32m 09.5s`) and warm (`25m 52.1s`, `7m 34.4s` outside mandatory TC-74 serial `test-rust`, `2m 20s` `--tier=fast`) `./scripts/agent-verify.sh` receipts on the final code/script commit `c877cbe38` (vs. `43.1 min` baseline), and run `cargo test -p fathomdb-inspector --locked --offline`, `check-dev-hygiene.sh` (worktree + primary dry-run), `check-low-core-concurrency.sh --require-taskset`, `check-test-target-coverage.py`, standing tripwires `T1`–`T3`, `check-public-doc-truth.py`, `mkdocs build --strict`, `gitleaks-current.sh`, `check-transcript-hygiene.sh`, and zero-deployment invariants.
2. Record the complete before/after delta table against Slice 0 ([slice-0.md](../prework/slice-0.md)) across `dev/` tracked files/MiB, `scripts/` files/suites, `fathomdb-engine` test binaries, and `/` + `/mnt/data` freed GiB, and explicitly reconcile the `R33-07` / `G1-06` measured variance (`93` binaries vs. `~30` draft estimate; `25m 52.1s` warm / `32m 09.5s` cold vs. `< 15 min` draft target due to mandatory TC-74 serial `--test-threads=1` execution in `test-rust`, with `7m 34.4s` non-`test-rust` warm and `2m 20s` `--tier=fast`) in `plan.md`, `scope.md`, and `CLOSEOUT.md`.
3. Pass independent read-only adversarial review (`ROLE_REVIEWER`, `TIER_DEEP` / `pro`) over `origin/main..HEAD` (`VERDICT: APPROVE`), author closeout docs (`status.md`, `CLOSEOUT.md`, `plan.md` `status: COMPLETE`), confirm [rolled-forward-public-oss-scope.md](../rolled-forward-public-oss-scope.md) is unchanged vs. seed commit `f38f33493`, and evaluate `dev/agent-memory/` for durable operational lessons.
4. Integrate `dev/0.8.33` into `main` via the documented nonpublishing qualification route ([dev/design/release.md](../../../design/release.md) § "Nonpublishing qualification while Pages is held"): mark the final reviewed closeout commit with literal `[skip ci]` (with normal hooks), push `HEAD:refs/heads/release/0.8.33`, qualify that exact 40-hex SHA through full manual hosted `.github/workflows/ci.yml` (`workflow_dispatch`, `candidate_sha`), fast-forward push that exact qualified SHA to `refs/heads/main`, verify **zero** deploy/publish workflow runs across `release.yml`, `docs-pages.yml`, `promote-npm-release.yml`, and `jetson-tegra-cuda-evidence.yml`, verify GitHub Dependabot alerts on `main` drop `44 -> 0`, and execute clean Phase D worktree/branch cleanup (without `--force`) and primary-checkout sync without touching preserved host assets.

#### Non-Goals (Strict Zero-Deploy & Preservation Boundaries)

- **Zero external deployment:** Never bump Axis-W (`0.8.32`), never alter `SCHEMA_VERSION = 39`, never create or push `v0.8.33*` tags, and never trigger `release.yml`, `docs-pages.yml`, `promote-npm-release.yml`, or `jetson-tegra-cuda-evidence.yml` publication.
- **Zero product-API/runtime/script changes in Slice 60:** Slice 60 mutates only closeout docs, `plan.md`/`scope.md` variance reconciliation, `dev/todos-and-considerations-ledger.jsonl` (via `ledgerwrite.py`), and optional `dev/agent-memory/` entries; final code/script state remains `c877cbe38`.
- **Zero mutation of preserved paths:** Leave `/home/coreyt/projects/fathomdb/.wake/`, `.wake-archive/`, `data/0.8.26` symlink (`D` entries untouched — never `git restore`), `dev/notes/production-readiness/`, `46 MB` `dev/research/eu-0/` (`19` data files), `fathomdb-0.8.{31,32}-golden`, `fathomdb-0.8.32-dmflakey-vm`, `fathomdb-0.8.29-cudarc-reset-20261114`, `~/projects/fathomdb-forks/`, and `/mnt/data/fathomdb/*` untouched.

### 2. Needs, Requirements & Acceptance Criteria

| AC ID | Scope Ref | Falsifiable Assertion & Verification Signal |
| --- | --- | --- |
| `AC33-60-01` | `R33-05`, `R33-07` | Unconfined `./scripts/agent-verify.sh` (`STRICT=1`, `AC-036` ptrace executed, `64/64` suites, `0` failed / `0` skipped / `0` excluded, `.venv` + `src/ts/node_modules` active) exits `0` on the final code/script commit (`c877cbe38`) both cold/engine-touched (`32m 09.5s`, `-25.4%`) and warm (`25m 52.1s`, `-40.0%`; `--tier=fast` `2m 20s`; non-`test-rust` warm `7m 34.4s`; TC-74 serial `test-rust` floor `18m 17.6s` reconciled in `plan.md`, `scope.md`, and `CLOSEOUT.md`); `cargo test -p fathomdb-inspector --locked --offline` exits `0`. |
| `AC33-60-02` | `R33-01`–`R33-03`, `R33-07` | `bash scripts/check-dev-hygiene.sh` exits `0` in `/mnt/data/worktrees/release-0.8.33` (`< 400` tracked `dev/` files, `< 10 MiB`, `<= 25` maintained `dev/design/` docs, `dev/interfaces/**/*.md <= 35 KiB`) AND `bash scripts/check-dev-hygiene.sh --root /home/coreyt/projects/fathomdb --untracked-only` exits `0` (confirming preserved `46 MB` `eu-0/` `19` data files produce zero false failures and banned build dirs are absent); full before/after delta table recorded. |
| `AC33-60-03` | `HANDOFF-04`, `R33-07` | Unconfined `bash scripts/check-low-core-concurrency.sh --require-taskset` (`taskset -c 0,1`, 3 iterations on `slice41_frozen_read_stability` & `slice40_status_cache`) and `.venv/bin/python scripts/check-test-target-coverage.py` (`226` targets, `0` uncovered targets, `0` matrix drift, `0` stale allowlist entries) both exit `0`. |
| `AC33-60-04` | Standing Gates, `R33-06` | Standing tripwires `T1`–`T3` **NOT FIRED** (`overflow_chunking_{fusion,embedder}_tripwire` pass; zero `packed_popcount`/`exact_scan`/`centroid_id` in `src/`); `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` retargeted to `0.8.34` via `ledgerwrite.py`; `python3 scripts/check-public-doc-truth.py` (`0.8.32`), `mkdocs build --strict`, `agent-lint-docs.sh`, `check-release-state-views.sh`, `check-ledgers.sh`, `check-board-currency.sh`, `gitleaks-current.sh`, and `check-transcript-hygiene.sh` all exit `0`. |
| `AC33-60-05` | Zero-Deploy Invariant | `bash scripts/set-version.sh --check-files` emits `ok: Axis W = 0.8.32; Axis E = 0.8.0` across Rust, Python (`fathomdb`, `fathomdb-cli`, `fathomdb-mcp`), CLI, MCP, and TS; `src/inspector/Cargo.toml` = `0.3.0`; `dev/platform-capabilities.json` `"release"` = `"0.8.32"`; `SCHEMA_VERSION == 39`; `git tag -l 'v0.8.33*'` and `git ls-remote --tags origin 'refs/tags/v0.8.33*'` are empty; zero runs across `release.yml`, `docs-pages.yml`, `promote-npm-release.yml`, and `jetson-tegra-cuda-evidence.yml` for the integrated SHA. |
| `AC33-60-06` | Review & Closeout | Independent read-only `ROLE_REVIEWER` (`pro`) audit of `origin/main..HEAD` returns `VERDICT: APPROVE` (`0 P0`, `0 P1`); `dev/plans/0.8.33/slice-60/status.md`, `dev/plans/0.8.33/CLOSEOUT.md`, and `dev/plans/0.8.33/plan.md` (`status: COMPLETE`) land cleanly with `check-dev-hygiene.sh` green (`< 400` files); [rolled-forward-public-oss-scope.md](../rolled-forward-public-oss-scope.md) unchanged vs. seed commit `f38f33493`; `dev/agent-memory/` reviewed. |
| `AC33-60-07` | CI, Dependabot & Phase D | Final reviewed closeout commit (carrying literal `[skip ci]`) is pushed to `refs/heads/release/0.8.33`, qualified to `success` across all jobs via manual `gh workflow run ci.yml --ref release/0.8.33 -f candidate_sha=<SHA>`, and fast-forward pushed to `refs/heads/main` (NO `v0.8.33` tag, zero `docs-pages.yml` deploy); GitHub open Dependabot alerts on `main` = **`0`** (`43` ONNX auto-resolved + `#77` `katex` dismissed); `/mnt/data/worktrees/release-0.8.33` cleanly removed (without `--force`), `worktree prune` run, `dev/0.8.33` deleted, and `/home/coreyt/projects/fathomdb` synced via `pull --ff-only` with `check-dev-hygiene.sh` green and preserved assets intact. |

### 3. Architecture & Design

Slice 60 introduces zero product or architecture changes; it runs a **five-stage qualification-to-closure workflow**:

1. **Stage A — Local Qualification (Unconfined on `/mnt/data/worktrees/release-0.8.33`):** After committing `slice-50/status.md` and approved `slice-60/plan.md` (status `ACTIVE`) so `git status --porcelain` is empty, execute `fathomdb-inspector` Cargo tests, `check-dev-hygiene.sh` (worktree + primary read-only dry-run), `check-low-core-concurrency.sh --require-taskset`, `check-test-target-coverage.py`, standing tripwires `T1`–`T3`, `0.8.32` doc/contract truth, `mkdocs build --strict`, `gitleaks-current.sh`, `check-transcript-hygiene.sh`, and zero-deployment assertions. (Cold + warm unconfined `agent-verify.sh` `64/64` already qualified final code/script commit `c877cbe38`.)
2. **Stage B — Ledger Retarget, Variance Reconciliation, Memory Review & Closeout Docs:** Retarget `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` (`0.8.32 -> 0.8.34`) via `ledgerwrite.py`, reconcile `R33-07`/`G1-06` measured variance in `plan.md` & `scope.md`, review `dev/agent-memory/` for concise durable `0.8.33` lessons, and write `dev/plans/0.8.33/slice-60/status.md`, `dev/plans/0.8.33/CLOSEOUT.md`, `dev/plans/0.8.33/slice-60/plan.md` (`status: COMPLETE`), and `dev/plans/0.8.33/plan.md` (`status: COMPLETE`), proving `dev/` stays `< 400` tracked files / `< 10 MiB`.
3. **Stage C — Independent Adversarial Review (`pro`) & Final Scoped Gate:** Run scoped final checks on the staged closeout commit (`./scripts/agent-lint-md.sh`, `bash scripts/check-dev-hygiene.sh`, `python3 scripts/check-public-doc-truth.py`, `mkdocs build --strict`, `bash scripts/agent-lint-docs.sh`, `bash scripts/check-ledgers.sh`, `bash scripts/check-transcript-hygiene.sh`, `bash scripts/security/gitleaks-current.sh`), submit `git diff origin/main..HEAD` + staged closeout + receipts to `ROLE_REVIEWER` (`TIER_DEEP`) -> `VERDICT: APPROVE`, and commit the final closeout commit on `dev/0.8.33` carrying literal `[skip ci]` in its commit message (with full pre-commit hooks).
4. **Stage D — Nonpublishing Hosted CI Qualification, `main` Fast-Forward & Dependabot `44 -> 0`:** Push `HEAD:refs/heads/release/0.8.33`, dispatch `gh workflow run ci.yml --ref release/0.8.33 -f candidate_sha="$CANDIDATE_SHA"` and watch it complete `success` across all cross-OS jobs; verify `origin/main` ancestry and fast-forward push `HEAD:refs/heads/main` (NO `v0.8.33` tag); verify **zero** triggered runs across `release.yml`, `docs-pages.yml`, `promote-npm-release.yml`, and `jetson-tegra-cuda-evidence.yml`; confirm open Dependabot alerts on `main` drop `44 -> 0`; and inspect `git ls-remote --heads origin 'refs/heads/dependabot/pip/dev/tools/onnx/*'` to record whether Dependabot auto-pruned its branches (reporting any residual remote branches rather than issuing unapproved `--delete`).
5. **Stage E — Phase D Worktree & Primary Checkout Cleanup:** Sync `/home/coreyt/projects/fathomdb` via `git pull --ff-only origin main` (leaving `data/0.8.26` symlink, `.wake/`, `.wake-archive/`, `dev/notes/production-readiness/`, and `46 MB` `eu-0/` data untouched), confirm `check-dev-hygiene.sh` passes in primary checkout, verify `/mnt/data/worktrees/release-0.8.33` is clean and merged into `main`, remove `/mnt/data/worktrees/release-0.8.33` via `git worktree remove` (without `--force`), run `git worktree prune`, and delete merged local branch `dev/0.8.33`.

### 4. Prerequisites

1. **Unconfined host executor (`BypassSandbox: true`):** Required for `taskset -c 0,1`, reading `/home/coreyt/projects/fathomdb` (`eu-0/`), `git push` / `gh` calls, and Phase D `git worktree remove` / `worktree prune`.
2. **Pre-Stage-A clean commit:** Commit updated `dev/plans/0.8.33/slice-50/status.md` and `TIER_DEEP`-approved `dev/plans/0.8.33/slice-60/plan.md` (`status: ACTIVE`) on `dev/0.8.33` so Stage A starts with an empty `git status --porcelain`.
3. **Host `mkdocs` binary:** `mkdocs 1.6.1` resolves from `/home/coreyt/.local/bin/mkdocs` on `PATH` (outside `.venv`), and `site/` is gitignored (`.gitignore:54`).
4. **Watchdog cadence:** Monitor hosted `ci.yml` (`gh run watch`) with `<= 15 min` progress checks per [execution-and-review-traps.md](../../../agent-memory/execution-and-review-traps.md).

### 5. Verification & Execution Plan

#### Pre-Closeout Invariant Checks

- Commit `slice-50/status.md` + approved `slice-60/plan.md` (`status: ACTIVE`), then confirm `git -C /mnt/data/worktrees/release-0.8.33 status --porcelain` is empty, `git fetch origin main` (never `--depth=1`) succeeds, and tracked `dev/` count has headroom (`375 <= 397`).
- Confirm `dev/tools/onnx/` and `scripts/sbom-survey/` were not modified since Slice 20 (`git diff --exit-code 2b750478b..HEAD -- dev/tools/onnx scripts/sbom-survey`); if touched, re-run `bash scripts/sbom-survey/smoke-install-run.sh` + CPU ONNX equivalence.

#### Stage A — Unconfined Qualification Suite, Timings & Delta Capture

```bash
cd /mnt/data/worktrees/release-0.8.33
# Cold (32m 09.5s) & warm (25m 52.1s) unconfined full agent-verify.sh (64/64 PASS,
# 0 failed/skipped/excluded) already qualified final code/script commit c877cbe38.
cargo test --locked --offline -p fathomdb-inspector
bash scripts/check-dev-hygiene.sh
bash scripts/check-dev-hygiene.sh --root /home/coreyt/projects/fathomdb --untracked-only
bash scripts/check-low-core-concurrency.sh --require-taskset
.venv/bin/python scripts/check-test-target-coverage.py
```

Record exact before/after metrics in `dev/plans/0.8.33/slice-60/status.md` and `dev/plans/0.8.33/CLOSEOUT.md`:

| Metric | Slice 0 Baseline (`aa16bb6b0`) | Slice 60 Final | Delta |
| --- | --- | --- | --- |
| Full `agent-verify.sh` (warm / cold-engine / `--tier=fast`) | `43.1 min` (`2,586 s`) | `25m 52.1s` / `32m 09.5s` / `2m 20s` (`7m 34.4s` non-`test-rust` warm) | `-40.0%` warm / `-25.4%` cold |
| Tracked `dev/` files / MiB (`git ls-files`) | `11,521` / `408.21 MB` | `377` / `~7.44 MiB` (`< 400` / `< 10 MiB`) | `-96.7%` files / `-98.2%` bytes |
| Tracked `scripts/` files / `agent-test.sh` suites | `1,134` / `252` | `841` / `64` (`50` fast, `14` heavy) | `-25.8%` files / `-74.6%` suites |
| `fathomdb-engine/tests/` binaries & `#[test]` parity | `323` binaries (`456` workspace targets) | `93` binaries (`226` workspace targets, `100%` 1-to-1 bijection) | `-71.2%` engine / `-50.4%` workspace |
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
git diff --exit-code f38f33493..HEAD -- dev/plans/0.8.33/rolled-forward-public-oss-scope.md
git diff --exit-code origin/main..HEAD -- dev/platform-capabilities.json scripts/release/tegra-pages-retained.json
```

#### Stage B — Ledger Retarget, Variance Reconciliation, Closeout Docs & Memory Review

- Inspect `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` (`seq: 387`, `target_release: 0.8.32`) via `python3 dev/agent-tools/ledgerwatch/ledgerwatch.py --project latest --json dev/todos-and-considerations-ledger.jsonl` and retarget to `0.8.34` via:

```bash
python3 dev/agent-tools/ledgerwrite/ledgerwrite.py \
  dev/todos-and-considerations-ledger.jsonl \
  --profile todos \
  --expected-prior-seq 387 \
  --kind todo \
  --field id=TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90 \
  --field status=open \
  --field target_release=0.8.34 \
  --summary "Retarget open 0.8.32 standing follow-up to 0.8.34 after internal-only 0.8.33 hygiene release (T1-T3 NOT FIRED)" \
  --ref dev/plans/0.8.33/CLOSEOUT.md
bash scripts/check-ledgers.sh
```

- Reconcile the `R33-07` / `G1-06` measured variance (`93` engine binaries vs. `~30` draft estimate; `25m 52.1s` warm / `32m 09.5s` cold vs. `< 15 min` draft target due to mandatory TC-74 serial `--test-threads=1` floor of `18m 17.6s`, with `7m 34.4s` non-`test-rust` warm and `2m 20s` `--tier=fast`) in `dev/plans/0.8.33/plan.md`, `dev/plans/0.8.33/scope.md`, and `dev/plans/0.8.33/CLOSEOUT.md`.
- Review `dev/agent-memory/` (`execution-and-review-traps.md`, `release-and-packaging-traps.md`, `hardware-and-host-notes.md`) and add concise product-generic lessons only if durable `0.8.33` findings warrant it.
- Author `dev/plans/0.8.33/slice-60/status.md` and `dev/plans/0.8.33/CLOSEOUT.md`, and update `dev/plans/0.8.33/slice-60/plan.md` and `dev/plans/0.8.33/plan.md` to `status: COMPLETE` (confirming `dev/` stays `< 400` files / `< 10 MiB`).

#### Stage C — Independent Adversarial Review (`pro`) & Final Pre-Merge Gate

- Run scoped final checks on the staged closeout changes (`./scripts/agent-lint-md.sh`, `bash scripts/check-dev-hygiene.sh`, `python3 scripts/check-public-doc-truth.py`, `mkdocs build --strict`, `bash scripts/agent-lint-docs.sh`, `bash scripts/check-ledgers.sh`, `bash scripts/check-transcript-hygiene.sh`, `bash scripts/security/gitleaks-current.sh`).
- Spawn independent read-only `ROLE_REVIEWER` (`Model: "pro"`, `TypeName: "research"`) over `git diff origin/main..HEAD` + staged closeout, all Slice 60 qualification receipts, and zero-deployment assertions -> require `VERDICT: APPROVE` (`0 P0`, `0 P1`).
- Commit cleanly on `dev/0.8.33` with full pre-commit hooks and literal `[skip ci]` in the commit message per [dev/design/release.md](../../../design/release.md) § "Nonpublishing qualification while Pages is held".

#### Stage D & E — Nonpublishing Hosted CI, `main` Integration, Dependabot `44 -> 0` & Phase D Cleanup

```bash
cd /mnt/data/worktrees/release-0.8.33
git fetch origin main
git merge-base --is-ancestor origin/main HEAD   # else rebase/merge cleanly and re-verify
CANDIDATE_SHA="$(git rev-parse HEAD)"
git push origin HEAD:refs/heads/release/0.8.33
gh workflow run ci.yml --ref release/0.8.33 -f candidate_sha="$CANDIDATE_SHA"
# Watch hosted ci.yml run on release/0.8.33 to success across all triggered jobs:
gh run list --workflow ci.yml --branch release/0.8.33 --commit "$CANDIDATE_SHA" --limit 5
gh run watch <CI_RUN_ID> --exit-status
# Fast-forward push exact qualified SHA (carrying [skip ci]) to main — NO v0.8.33 tag, NO Pages deploy:
git fetch origin main
git merge-base --is-ancestor origin/main HEAD
git push origin HEAD:refs/heads/main
# Verify ZERO runs across all four deploy/publish workflows for CANDIDATE_SHA:
for wf in release.yml docs-pages.yml promote-npm-release.yml jetson-tegra-cuda-evidence.yml; do
  test -z "$(gh run list --workflow "$wf" --limit 5 --json headSha --jq '.[] | select(.headSha=="'"$CANDIDATE_SHA"'")')"
done
# Confirm Dependabot alerts on main drop 44 -> 0 & inspect dependabot/* branch auto-cleanup:
gh api 'repos/fathomadb/fathomdb/dependabot/alerts?state=open&per_page=100' --jq 'length'   # expect 0
gh api repos/fathomadb/fathomdb/dependabot/alerts/77 --jq '.state + ":" + (.dismissed_reason // "")'
git ls-remote --heads origin 'refs/heads/dependabot/pip/dev/tools/onnx/*'
# Phase D: primary sync & clean worktree removal (NO --force):
cd /home/coreyt/projects/fathomdb
git pull --ff-only origin main
bash scripts/check-dev-hygiene.sh
test -z "$(git -C /mnt/data/worktrees/release-0.8.33 status --porcelain --untracked-files=all)"
git merge-base --is-ancestor dev/0.8.33 main
git worktree remove /mnt/data/worktrees/release-0.8.33
git worktree prune
git branch -d dev/0.8.33
git worktree list
df -h / /mnt/data
```

Confirm `/home/coreyt/projects/fathomdb` preserves its `data/0.8.26` symlink (`D` entries intact), `.wake/`, `.wake-archive/`, `dev/notes/production-readiness/`, and `46 MB` `dev/research/eu-0/` (`19` data files), and report final hosted CI + Dependabot + Phase D completion receipts (including any residual remote branches if Dependabot did not auto-prune them).
