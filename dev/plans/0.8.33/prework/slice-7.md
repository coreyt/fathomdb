---
title: FathomDB 0.8.33 Slice 7 — CI/CD Workflow & Verification Friction Forensics
status: COMPLETE
target_release: 0.8.33
date: 2026-11-28
---

# Slice 7 · CI/CD Workflow & Verification Friction Forensics (`0.8.33`)

Read-only forensic audit of `.github/workflows/` (`11` workflows, `5,578` total lines) in `/mnt/data/worktrees/release-0.8.33` (`dev/0.8.33`, base `origin/main` at `aa16bb6b0`) cross-referenced against the pre-collected GitHub Actions run/job records (`gh-runs.json`, `ci-jobs-9ac2d56bb.json`, `ci-jobs-88435cd8a.json`, and `ci-jobs-aa16bb6b0.json`).

---

## 1. Workflow Inventory & Recent `main` Execution Posture

### `.github/workflows/` Inventory (`11` workflows, `5,578` LOC)

| Workflow | Lines | Trigger | Role |
| --- | ---: | --- | --- |
| `ci.yml` | 1,829 | `push: [main]`, `pull_request`, `workflow_dispatch` | Primary informational CI (16 always-on/conditional jobs + 2×5 OS matrices) |
| `release.yml` | 2,087 | `push: tags: [v*]`, `workflow_dispatch` | Multi-registry release (crates.io, PyPI, npm, GitHub Release, CUDA) |
| `jetson-tegra-cuda-evidence.yml` | 625 | `workflow_dispatch` | Self-hosted Jetson Orin Tegra CUDA wheel/Node build & Pages route |
| `perf-canonical.yml` | 340 | `workflow_dispatch` | Long-run `AGENT_LONG=1` release-mode perf & experiment harness |
| `promote-npm-release.yml` | 205 | `workflow_dispatch` | Finalization recovery for `npm` `latest` dist-tag & GitHub Release |
| `docs-pages.yml` | 188 | `push: [main]` (path-filtered), `workflow_dispatch` | Authorized public docs + retained Tegra PEP 503 Pages deployer |
| `corpus-freeze.yml` | 116 | `workflow_dispatch` | Reproducible COR-2 eval corpus snapshot freeze |
| `aarch64-release-preflight.yml` | 67 | `workflow_dispatch` | Manual Linux ARM64 native artifact rehearsal |
| `ci-diagnostic-cancellation.yml` | 54 | `workflow_dispatch` | Cancellation-spill observability probe |
| `runner-readiness.yml` | 41 | `workflow_dispatch` | Self-hosted runner (`linux-gpu`, `windows`, `jetson`) liveness probe |
| `gitleaks-history.yml` | 26 | `workflow_dispatch` | Full reachable-history Gitleaks secret scan |

### Last-40 Runs Summary (`gh-runs.json`)

- **`CI` (`ci.yml`):** Only `9ac2d56bb` (`46094299119`, `docs_only == true`) completed green (`3m 10s`). Every non-`docs_only` push across `0.8.32` wrap-up (`947787625`, `15d19f573`, `06abc24c6`, `6854ed767`, `88435cd8a`) failed `CI`, while `b7b7b971d` (`46163998598`) and `aa16bb6b0` (`46165325046`) were `in_progress` at capture.
- **`Publish public documentation` (`docs-pages.yml`):** `4/5` completed `success` (authorized after `0.8.32` truth flip); `46090748875` (`6854ed767`) failed on push while `46090774665` succeeded on dispatch.
- **`Release` (`release.yml`) & `Promote npm release`:** `v0.8.32` run `46080698565` passed `52/53` jobs (sole failure `promote-npm-latest` `E403`), recovered cleanly by `promote-npm-release.yml` (`46088912921`).
- **`CodeQL` (dynamic):** `8/8` completed runs passed, taking `20m 36s`–`31m 00s` per push.
- **`Dependabot Updates` (dynamic):** `7/7` recent runs (`npm_and_yarn` root `katex`, `uv` `/python`, `pip` `/dev/tools/onnx`) failed dynamically; root Dependabot PR creation is paused (`open-pull-requests-limit: 0` in `.github/dependabot.yml`).

---

## 2. Exact `ci.yml` Job Runtimes & `88435cd8a` Failure Forensics

### Per-Job Runtime Comparison (`ci-jobs-9ac2d56bb.json`, `ci-jobs-88435cd8a.json`, `ci-jobs-aa16bb6b0.json`)

All three runs report `total_count: 27` job entries. Wall-clock durations are `completed_at - started_at` from the GitHub Actions job payloads.

| Job | `9ac2d56bb` (`46094299119`, `docs_only=true`) | `88435cd8a` (`46100194572`, `docs_only=false`) | `aa16bb6b0` (`46165325046`, `docs_only=false`, in progress) | Bottleneck / Step Notes |
| --- | --- | --- | --- | --- |
| `governed-surface-pin` | `success` (**12s**) | `success` (**9s**) | `success` (**9s**) | Depth-1 checkout + `check-governed-surface-pin.sh` |
| `ledger-integrity` | `success` (**11s**) | `success` (**13s**) | `success` (**9s**) | Depth-1 checkout + `check-ledgers.sh` |
| `plan-anchors` | `success` (**14s**) | `success` (**11s**) | `success` (**11s**) | Depth-1 checkout + `lint-plan-anchors.sh` + fixture |
| `design-status` | `success` (**15s**) | `success` (**14s**) | `success` (**13s**) | Depth-1 checkout + `lint-design-status.sh` + fixture |
| `docs` | `success` (**14s**) | `success` (**13s**) | `success` (**14s**) | Uncached `pip install --upgrade pip mkdocs` (`3s`) + `mkdocs build --strict` (`1s`) |
| `changes` | `success` (**19s**) | `success` (**16s**) | `success` (**14s**) | `fetch-depth: 0` checkout (`10–12s`) + `dorny/paths-filter` ×2 (`0–1s`) |
| `board-currency` | `success` (**16s**) | `success` (**19s**) | `success` (**16s**) | `fetch-depth: 0` checkout (`10–11s`) + `check-board-currency.sh` (`3–4s`) |
| `pinned-override-rot` | `success` (**22s**) | `success` (**19s**) | `success` (**18s**) | `check-pinned-override-rot.sh` (`0s`) + fixture (`8–10s`) |
| `steward-orient` | `success` (**20s**) | `success` (**23s**) | `success` (**22s**) | Retired Steward cold-start briefing test (`9–11s`) |
| `transcript-hygiene` | `success` (**25s**) | `success` (**24s**) | `success` (**27s**) | `check-transcript-hygiene.sh` (`2–3s`) + fixture (`12–14s`) |
| `release-state-views` | `success` (**29s**) | `success` (**31s**) | `success` (**35s**) | `fetch-depth: 0` (`10–11s`) + `check-release-state-views.sh` (`5–7s`) + fixture (`11–15s`) |
| `markdownlint` | `success` (**43s**) | `skipped` | `skipped` | `markdownlint-cli2` (**23s**); `npm ci` uncached |
| `commission-manifest` | `success` (**53s**) | `success` (**57s**) | `success` (**39s**) | `--verify-all` (`0–1s`) + `test_commission_manifest.sh` (**25–40s**) |
| `c1-contract-conformance` | `success` (**59s**) | `success` (**39s**) | `success` (**49s**) | `check-c1-conformance.sh` (`0–2s`) + `test_check_c1_conformance.sh` (**29–47s**) |
| `shell-lint` | `success` (**1m 15s / 75s**) | `success` (**1m 29s / 89s**) | `success` (**1m 32s / 92s**) | `agent-lint-shell.sh` (**58s–74s**) over `376` tracked `*.sh` |
| `gitleaks` | `success` (**3m 06s / 186s**) | `success` (**3m 12s / 192s**) | `success` (**2m 25s / 145s**) | Uncached `go install` (**22–35s**) + `gitleaks-current.sh` (**1m 53s–2m 27s**) |
| `verify-fast` | `skipped` | **`failure` (`28m 46s / 1726s`)** | `in_progress` (bootstrap `4m 41s` + step 10 running) | `bootstrap.sh --tools-only` (**3m 42s–4m 41s**) + `agent-verify.sh --tier=fast` (**24m 37s** on `88435cd8a`) |
| 9 scoped heavy/downstream jobs (`verify`, `inspector-browser-smoke`, `rust-workspace-race-report`, `security`, `default-embedder-tests`, `wheel-size-gate`, `native-artifact-runtime-validation`, `collect-native-artifact-receipts`, `windows-wal-checkpoint-diagnosis`, `windows-wal-attribution`) | `skipped` (10 jobs) | `skipped` (10 jobs) | `skipped` (10 jobs) | Not matched by changed paths in any of the 3 runs |

**Key quantitative observations:**

- **Even a 1-file `docs_only` push (`9ac2d56bb`) consumes `3m 10s` wall-clock and `10m 13s` (`613s`) aggregate runner time** across 16 jobs (`gitleaks` alone accounts for `186s` / `30.3%` of total `docs_only` compute).
- **Non-code metadata/script pushes pay the full `verify-fast` tax (`~29m`):** `88435cd8a` touched only 3 markdown/state files + `scripts/release/tegra-pages-retained.json`, yet `verify-fast` spent `3m 42s` (`222s`) in `Bootstrap dev tooling` and `24m 37s` (`1,477s`) in `agent-verify fast`. On `aa16bb6b0` (which touched 4 `.sh` files), `Bootstrap dev tooling` grew to `4m 41s` (`281s`: `16:29:07Z -> 16:33:48Z`).

### Root Cause of Failure in `ci-jobs-88435cd8a.json` (Run `46100194572`)

- **Failing job & step:** `verify-fast` (`job/140840723538`) failed in step 10 (`agent-verify fast (lint -> typecheck -> security -> cheap suites)`) after `24m 37s` (`02:57:19Z` -> `03:21:56Z`). All 15 independent jobs + `changes` succeeded.
- **Exact defect (verified against commit `88435cd8a` and remediation `b7b7b971d`):**
  1. `88435cd8a` (`chore(release): retain 0.8.32 Tegra Pages artifacts and close Slice 70`) added `0.8.32+tegra` to `scripts/release/tegra-pages-retained.json`, advancing `newest_tegra_wheel_version` from `0.8.31+tegra` to `0.8.32+tegra`, **without updating `docs/operations/tegra-pages-publication.md`**.
  2. Because `scripts/release/tegra-pages-retained.json` is neither `**/*.md` nor `dev/plans/release-state-*.json`, `changes.outputs.docs_only` evaluated to `false`, scheduling `verify-fast`.
  3. Inside `agent-verify.sh --tier=fast`, `lint` (`agent-lint.sh`), `typecheck` (`agent-typecheck.sh`), and `security` (`agent-security.sh`) passed (otherwise `agent-verify.sh` would have short-circuited in ~5–8 min rather than running `24m 37s`), entering `agent-test.sh --tier=fast` (`225` registered suites in collect-all-then-report mode).
  4. `scripts/tests/test_tegra_publication_operator_path.sh` (line 74) dynamically reads `newest_tegra_wheel_version` from `scripts/release/tegra-pages-retained.json` and enforces `require_text "$RUNBOOK" "$EXPECTED_TEGRA_VERSION"`. In `88435cd8a`, `docs/operations/tegra-pages-publication.md` contained `"0.8.32"` but **zero occurrences of `"0.8.32+tegra"`**, failing the suite.
  5. Because `agent-test.sh` executes all `225` fast suites before exiting, a single runbook/manifest mismatch burned **28m 46s** of CI wall-clock before turning red.
  6. **Remediation already landed on `main`:** Commit `b7b7b971d` added `fathomdb==0.8.32+tegra` to `docs/operations/tegra-pages-publication.md` (plus `scripts/materialize-release-baseline.sh`), and `aa16bb6b0` fixed the resulting `SC2312` shellcheck findings.

---

## 3. Workflow Friction, Redundancy, Cache & Lint Bottlenecks

### A. How `ci.yml` Invokes the Verification Scripts vs. `check.sh`

- `verify-fast` runs `bash scripts/bootstrap.sh --tools-only` then `AGENT_VERBOSE=1 bash scripts/agent-verify.sh --tier=fast`, which runs **all four stages**:
  1. `agent-lint.sh` (shellcheck, module-boundaries, `cargo clippy --workspace --all-targets`, `cargo fmt --check`, migrations, platform-capabilities, release-contract-truth, public-doc-truth, pinned-override-rot, property-test-scaffolds, `generate-public-docs.py --check`, `experiments.measurement_classification validate-tree`, ruff, actionlint, and `agent-lint-md.sh` including `lychee --offline`)
  2. `agent-typecheck.sh` (4 `cargo check` profiles across `--workspace`, `-p fathomdb-engine --all-targets`, `--release --lib --tests`, `--release --lib --tests --features test-hooks,operator`, `check-release-smoke-sdk-compile.sh`, `pyright`, and `tsc --noEmit` if `src/ts/node_modules` exists)
  3. `agent-security.sh` (`STRICT=1 AC037_LIVE_OPTIONAL=1` — compiles/runs `fts5_injection_safety`, `strace` AC-036, `ast_scan.py` across Rust/Python/TS, `check-removal-changelog.sh`)
  4. `agent-test.sh --tier=fast` (**`225`** fast suites + `15` `maybe` suites evaluated across `fast`/`heavy`).
- `verify` (heavy) runs `bash scripts/bootstrap-heavy.sh` then `AGENT_VERBOSE=1 bash scripts/agent-verify.sh --tier=heavy`, which skips `lint`/`typecheck`/`security` and runs only `agent-test.sh --tier=heavy` (`12` heavy suites: `test-rust`, `test-check-low-core-concurrency`, release-profile `slice130`/`slice50`/`slice30` cargo targets, `test-python`, `test-ts`, `test-slice135-harness`, etc.).
- `scripts/check.sh` is **not** invoked directly by `ci.yml` (`AGENT_LONG=1` workspace runs live in `perf-canonical.yml`, while `mkdocs build --strict` lives in `ci.yml`'s `docs` job).

### B. Measured Friction, Redundant Work & Cache Gaps

1. **Uncached tool compilation in `verify-fast` (`3m 42s`–`4m 41s` per run):**
   - `scripts/bootstrap.sh` runs `cargo install --locked --quiet lychee` (line 62), compiling `lychee` from crates.io source on every `verify-fast` run because `Swatinem/rust-cache` caches `target/` and `~/.cargo/registry`, **not** `~/.cargo/bin/lychee`.
   - `scripts/install-gitleaks.sh` runs `go install github.com/gitleaks/gitleaks/v8@...` uncached in both `gitleaks` (`22s–35s`) and `verify-fast`.
   - `scripts/install-actionlint.sh` runs `go install ... actionlint@...` uncached in both `verify-fast` and `verify`.
   - `scripts/install-shellcheck.sh` is cached via `actions/cache` only in `shell-lint` (`ci.yml` line 95), not in `verify-fast` or `verify`.
   - `scripts/bootstrap.sh` line 44 runs `.venv/bin/pyright -p src/python` during bootstrap, and `agent-typecheck.sh` runs `pyright -p src/python` a second time immediately afterward.
2. **Heavy duplication between `verify-fast` and the 15 independent / scoped jobs:**
   - `verify-fast` re-runs `agent-lint-shell.sh` (already run by always-on `shell-lint`, `75s–92s`), `lint-plans-status.sh`, `lint-design-status.sh`, `lint-findings.sh`, `lint-plan-anchors.sh`, `check-release-state-views.sh`, `check-architecture-authority.py`, `check-design-lifecycle.py`, `check-pinned-override-rot.sh` (all already run in always-on jobs or `markdownlint`), **plus** `agent-test.sh --tier=fast` re-runs the 8 recurrence-guard fixture suites (`test_shell_lint_ci_job.sh`, `test_check_c1_conformance.sh` [`29–47s`], `test_commission_manifest.sh` [`25–40s`], `test_check_release_state_views.sh`, `test_steward_orient.sh`, `test_check_pinned_override_rot.sh`, `test_check_transcript_hygiene.sh`, `test_lint_plan_anchors.sh`, `test_design_status_frontmatter.sh`) that ALREADY run in parallel always-on CI jobs!
   - `verify-fast` also runs `agent-security.sh` (`fts5_injection_safety`, `strace`, `ast_scan.py`, `check-removal-changelog.sh`) even when the dedicated `ubuntu-22.04` `security` job runs the exact same suite without AppArmor userns downgrade.
3. **`gitleaks` current-tree scan bottleneck (`2m 25s`–`3m 12s` on every push):**
   - `gitleaks-current.sh` scans all tracked files (`11,521` files / `408 MB` in `dev/` alone), taking `1m 53s`–`2m 27s` on top of `22s–35s` uncached `go install`.
4. **Shell lint bottleneck (`shell-lint`: `1m 15s`–`1m 32s`, `agent-lint-shell.sh`: `58s`–`74s`):**
   - Scans `376` tracked `*.sh` files (`>250` are `scripts/tests/*.sh`).
   - Leg 2 in `scripts/agent-lint-shell.sh` (lines 246–263) invokes `$shellcheck_bin --severity=style --include=SC2312 --format=quiet -- "$entry"` **one subprocess per entry** across all `61` entries in `scripts/shellcheck-sc2312-ratchet.txt`, and Leg 3 iterates `detect_early_consumer` line-by-line in pure bash over `~300` files + `77` ratchet entries.
5. **Markdown lint bottleneck & `docs_only` blind spot:**
   - `markdownlint-cli2` took `23s` on `9ac2d56bb` because `.markdownlint-cli2.jsonc` excludes `dev/plans/runs/**`, `dev/plans/prompts/**`, `dev/experiments/**`, `dev/archive/**`, and `docs/**`, yet still traverses thousands of historical `.md` files in `dev/plans/0.8.*/` and `dev/design/`.
   - `ci.yml`'s `markdownlint` job lacks `cache: npm` on `setup-node` and omits `check-agents-md-paths.py`, `check-runtime-checkpoints.py`, `check-traceability-contracts.py`, `check-track-runner.sh`, and `lychee` that `agent-lint-md.sh` runs — creating a small `docs_only` blind spot on markdown-only PRs.
   - `docs` job installs `mkdocs` uncached (`pip install --upgrade pip mkdocs`) on every push.
6. **Retired `steward-orient` job still always-on in `ci.yml`:**
   - `AGENTS.md` § 7 explicitly retired Steward/Orchestrator workflows, yet `steward-orient` still runs unconditionally on every push (`20s–23s` in `ci.yml` + inside `agent-test.sh --tier=fast`).
7. **Impact of `0.8.33` `dev/` detox (Slice 20) and `scripts/tests/` pruning (Slice 40):**
   - Pruning `dev/` from `11,521` files / `408 MB` to `< 400` files / `< 10 MB` will immediately shrink `gitleaks` current-tree scan time (`1m 53s–2m 27s`), `markdownlint-cli2` (`23s`), `lychee '**/*.md'`, and `actions/checkout` transfer size across all 16–27 jobs.
   - Retiring obsolete slice-contract shell/Python tests from `scripts/tests/` (`690` tracked files, `376` `*.sh` repo-wide) will shrink `agent-lint-shell.sh` (`58s–74s`, plus `61`/`77`-entry ratchets) and cut `agent-test.sh --tier=fast` (`225` suites) substantially, directly dropping `verify-fast` from `~29m` toward `< 10m` when paired with tool caching and CI deduplication.

---

## 4. Workflow Path References Potentially Affected by Slices 20 / 30 / 40

Direct grep across all `.github/` files confirms the following **load-bearing** references to `dev/`, `scripts/tests/`, `tests/`, and `tools/` paths that Slices 20, 30, and 40 must preserve, relocate, or update in lockstep:

| Workflow / Job | Line(s) | Referenced Path(s) | Impact if Pruned/Moved Without Update |
| --- | --- | --- | --- |
| `ci.yml` (`shell-lint`, **always-on**) | 112 | `scripts/tests/test_shell_lint_ci_job.sh` | Breaks `shell-lint` on every push |
| `ci.yml` (`changes` -> `verify_harness`) | 242–243 | `scripts/tests/test_slice135_*.py`, **`dev/plans/0.8.27/features/slice-135/**`** | Slice 20 plans to prune `dev/plans/0.8.27/features/`; also hardcoded in `scripts/tests/test_ci_proportional_routing.py:489–515` & `scripts/slice135_*.py` (`test_slice135_*` will break if `slice-135` fixtures disappear without retiring/relocating `slice135`) |
| `ci.yml` (`changes` -> `native_artifact_harness`) | 270–272 | `dev/fixtures/slice20-dependency-conformance-v1.json`, `dev/fixtures/slice25-actuation-conformance-v1.json`, `dev/fixtures/slice60-graph-expand-conformance-v1.json` | Silent routing miss if moved/deleted (`dev/fixtures/` must be kept or filter updated) |
| `ci.yml` (`changes` -> `non_metadata`) | 280 | `!dev/plans/release-state-+([0-9]).+([0-9]).+([0-9]).json` | Must remain intact for release-state `docs_only` fast path |
| `ci.yml` (`plan-anchors`, **always-on**) | 1622 | `scripts/tests/test_lint_plan_anchors.sh` | Breaks `plan-anchors` on every push |
| `ci.yml` (`pinned-override-rot`, **always-on**) | 1656 | `scripts/tests/test_check_pinned_override_rot.sh` | Breaks `pinned-override-rot` on every push |
| `ci.yml` (`c1-contract-conformance`, **always-on**) | 1687 | `scripts/tests/test_check_c1_conformance.sh` | Breaks `c1-contract-conformance` on every push (also reads `dev/design/record-lifecycle-protocol/OPP-12-C1-converged-contract.md`) |
| `ci.yml` (`transcript-hygiene`, **always-on**) | 1720 | `scripts/tests/test_check_transcript_hygiene.sh` | Breaks `transcript-hygiene` on every push |
| `ci.yml` (`release-state-views`, **always-on**) | 1753 | `scripts/tests/test_check_release_state_views.sh` | Breaks `release-state-views` on every push |
| `ci.yml` (`commission-manifest`, **always-on**) | 1773 | `scripts/tests/test_commission_manifest.sh` | Breaks `commission-manifest` on every push; also `commission-manifest.sh` / `test_commission_manifest.sh` inspect `dev/plans/`, `dev/design/`, `dev/adr/`, `dev/interfaces/` |
| `ci.yml` (`design-status`, **always-on**) | 1792 | `scripts/tests/test_design_status_frontmatter.sh` | Breaks `design-status` on every push |
| `ci.yml` (`steward-orient`, **always-on**) | 1815 | `scripts/tests/test_steward_orient.sh` | Breaks `steward-orient` on every push unless retired together |
| `ci.yml` (`markdownlint`) | 1546–1553 | `scripts/lint-plans-status.sh`, `scripts/lint-findings.sh`, `scripts/check-architecture-authority.py`, `scripts/check-design-lifecycle.py` | Fail if `dev/plans/0.8.6-0.8.16-PROGRAM-SEQUENCING.md` (`lint-findings.sh`), `dev/architecture.md`, `dev/design/document-lifecycle.json`, or `dev/design/current-owner-authority.json` are pruned out of sync |
| `release.yml` (`verify-cuda-trusted-route` & CUDA rehearsal) | 235, 249, 267, 325, 388, 876, 957, 1018, 1058 | `dev/release/cuda-protection-baseline.json`, `dev/release/cuda-unmerged-candidates.json` | Hard-fails `release.yml` (`test -f dev/release/cuda-protection-baseline.json`) if pruned |
| `release.yml` (`build-inspector`) | 1126, 1138–1139 | `src/inspector/tools/package.sh`, `src/inspector/tools/local-release.py` | Under `src/inspector/tools/`, **not** top-level `tools/`; must remain untouched during `tools/` cleanup |
| `perf-canonical.yml` (`workflow_dispatch`) | 196, 297, 326, 333 | `dev/perf-history`, `dev/plans/runs/0.7.0-PERF-EXP-*-output.json` | `perf-regression-check -- dev/perf-history` fails exit 2 if `dev/perf-history/` is deleted |
| `corpus-freeze.yml` (`workflow_dispatch`) | 54–115 | `tests/corpus/snapshot.json`, `tests/corpus/scripts/*` | Breaks COR-2 reproducibility if `tests/corpus/` is moved during `test/`/`tests/` reconciliation |

**Also note implicit `agent-lint-md.sh` & `agent-test.sh` dependencies on `dev/plans/0.8.*`:** `scripts/check-runtime-checkpoints.py` reads `dev/plans/0.8.27/features/slice-90/`, and several `scripts/tests/test_slice*.py` tests read manifests under `dev/plans/0.8.{25,26,27,28}/features/slice-*/`. Slice 20/40 must retire/update those scripts alongside pruning those `dev/plans/0.8.*` subdirectories.

---

## 5. Scope Boundary: `0.8.33` Internal Hygiene vs. Next Public Release

- **In `0.8.33` (internal-only hygiene, `Slice 20` / `Slice 30` / `Slice 40` / `Slice 50`):**
  - Tool binary caching (`lychee`, `gitleaks`, `actionlint`, `shellcheck`) in `ci.yml`, deduplicating `verify-fast` vs. always-on jobs, retiring `steward-orient` CI job, updating `ci.yml` path filters / always-on test references in lockstep with `dev/` and `scripts/tests/` pruning, speeding up `agent-lint-shell.sh` / `markdownlint` / `gitleaks` via sediment removal, and preserving `dev/release/`, `dev/fixtures/`, `dev/perf-history/`, `tests/corpus/`, and `src/inspector/tools/`.
- **Explicitly deferred to Next Public Release (per `HANDOFF-03`, `HANDOFF-08`, and `rolled-forward-public-oss-scope.md`):**
  - **Rust `1.95.0 -> 1.100.0` MSRV bump & `Swatinem/rust-cache` `v2.9.1 -> >= v2.9.2`** (`14` sites across `ci.yml` [10], `perf-canonical.yml` [2], and `release.yml` [2] for Cargo `1.100.0` intermediate build-dir v2).
  - **`HANDOFF-03` npm Trusted Publisher audit** (`https://www.npmjs.com/package/fathomdb/access` reconciliation for `release.yml`'s `promote-npm-latest` `E403` on `46080698565`).
  - **Node `25.9.0` -> `26.13.1` alignment** across `release.yml`, `jetson-tegra-cuda-evidence.yml`, `aarch64-release-preflight.yml`, and `promote-npm-release.yml` (should land alongside the next public release's toolchain bump rather than touching `release.yml` in an internal-only release).
  - **`docs/` auto-docs freshness pipeline & MkDocs theme upgrade** (only existing `0.8.32` `docs/` truth checks stay green in `0.8.33`).

---

## 6. Numbered Proposals (`S7-01` – `S7-11`)

| ID | Proposal | Understood (H/M/L) | Risk (H/M/L) | Effort (S/M/L) | Recommendation (include / postpone / reject) | Target Slice |
| --- | --- | :---: | :---: | :---: | --- | --- |
| `S7-01` | Cache `~/.cargo/bin/lychee`, `~/go/bin/{gitleaks,actionlint}` (or `~/.local/bin/gitleaks`), and `~/.cache/fathomdb/shellcheck` via `actions/cache` across `ci.yml` (`verify-fast`, `verify`, `security`, `gitleaks`), plus `cache: npm` on `markdownlint` and `pip` cache on `docs` | H | L | S | include | Slice 40 |
| `S7-02` | Remove redundant `.venv/bin/pyright -p src/python` invocation in `scripts/bootstrap.sh` (line 44; already run in `agent-typecheck.sh` immediately after) | H | L | S | include | Slice 40 |
| `S7-03` | Deduplicate `verify-fast` in `ci.yml` (via explicit `--ci-fast` / skip-already-gated flag or splitting CI vs. local invocation) so `verify-fast` does not re-run `agent-lint-shell.sh`, the 8 always-on recurrence-guard fixture suites (`c1-contract-conformance`, `commission-manifest`, etc.), or `agent-security.sh` when `security` runs, while preserving 100% full local `agent-verify.sh` coverage and all CI contract tests (`test_ci_proportional_routing.py`, `test_shell_lint_ci_job.sh`) | H | M | M | include | Slice 40 |
| `S7-04` | Update `ci.yml` (`verify_harness` filter `dev/plans/0.8.27/features/slice-135/**`, `dev/fixtures/*`, and the always-on `scripts/tests/test_*.sh` invocations) and `scripts/tests/test_ci_proportional_routing.py` in lockstep with `dev/plans/` and `scripts/tests/` pruning/relocation | H | L | S | include | Slice 20 / Slice 40 |
| `S7-05` | Retire the `steward-orient` always-on CI job (`ci.yml` line 1806) and `test-steward-orient` (`scripts/agent-test.sh` line 687) consistent with `AGENTS.md` § 7 retirement of Steward workflows | H | L | S | include | Slice 40 |
| `S7-06` | Retire obsolete `scripts/tests/*.sh` entries from `scripts/shellcheck-sc2312-ratchet.txt` (`61` entries) and `scripts/shell-early-consumer-ratchet.txt` (`77` entries), and batch `shellcheck --include=SC2312` across remaining ratchet entries if needed to cut `shell-lint` from `75–92s` to `< 20s` | H | L | M | include | Slice 40 |
| `S7-07` | Leverage Slice 20 `dev/` detox (`11,521 -> <400` files) to shrink `markdownlint-cli2` (`23s`) and `gitleaks-current.sh` (`1m 53s–2m 27s`), and add `check-agents-md-paths.py` + `check-runtime-checkpoints.py` to `ci.yml`'s `markdownlint` job to close the `docs_only` gap | H | L | S | include | Slice 20 / Slice 40 |
| `S7-08` | Explicitly protect workflow-referenced `dev/release/` (`cuda-protection-baseline.json`, `cuda-unmerged-candidates.json`), `dev/fixtures/` (`slice{20,25,60}-*-conformance-v1.json`), `dev/perf-history/`, `tests/corpus/`, and `src/inspector/tools/` in Slice 20/30 allowlists | H | L | S | include | Slice 20 / Slice 30 |
| `S7-09` | Run fast metadata/doc-sync suites (including `test_tegra_publication_operator_path.sh`, `test_release_contract_truth.sh`, `test_public_doc_truth.sh`) ahead of Rust compilation or in `agent-lint-md.sh` so `88435cd8a`-class manifest/doc drift fails in `< 5s` instead of `28m 46s` | H | L | S | include | Slice 40 |
| `S7-10` | Align `node-version` across `.github/workflows/*.yml` (`26.13.1` in `ci.yml` vs. `25.9.0` in `release.yml`, `jetson-tegra-cuda-evidence.yml`, `aarch64-release-preflight.yml`, `promote-npm-release.yml`) | M | M | S | postpone | Next public release |
| `S7-11` | Bump `Swatinem/rust-cache` `v2.9.1 -> >= v2.9.2` across `ci.yml` (`10` sites), `perf-canonical.yml` (`2` sites), and `release.yml` (`2` sites) with Rust `1.95.0 -> 1.100.0` MSRV upgrade, and complete `HANDOFF-03` npm Trusted Publisher UI audit (`fathomdb` `promote-npm-latest` `E403`) | H | L | S | postpone | Next public release |
