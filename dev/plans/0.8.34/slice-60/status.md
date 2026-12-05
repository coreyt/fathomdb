---
title: FathomDB 0.8.34 Slice 60 Status — Public Docs Lockstep, Full Qualification & Pre-Publication Gate
status: PREP_COMPLETE_PUBLISH_HELD
target_release: 0.8.34
slice: 60
date: 2026-12-04
---

# Slice 60 Status — `DOCS-AND-PUBLICATION` (`PREP_COMPLETE_PUBLISH_HELD`)

**Pre-publication qualification is COMPLETE on `dev/0.8.34`.** Execution stopped
cleanly at the HITL publication hard-stop boundary: `dev/0.8.34` has **not**
been merged to `main`, `pages_publication_authorized` remains `false`,
`publication_authorized` remains `false`, no `v0.8.34` tag has been pushed, and
no external registries or GPU runners have been touched.

## Commits on `dev/0.8.34`

- `76556d22d` — `docs(plans): approve 0.8.34 Slice 60 plan and design` (after independent adversarial plan/design review `FIX-1` cycle)
- `6eff60c09` — `chore(0.8.34): Slice 60 version flip, public docs lockstep, release hardening & TC-2a9f89fa retarget`
- `635f6120b` — `fix(0.8.34): align Slice 60 tests with Schema 40, attribute-name cap, and runtime init ordering`
- `d68e30166` — `fix(0.8.34): resolve Slice 60 adversarial review FIX-1 doc accuracy findings and Python mock open signatures`
- `580b348ab`..`f8ee0f4a9` — Slice 54 (`INSPECTOR-BACKUP-EXPORT`, `da82e9e99`) and Slice 55 (`PRETAG-HARNESS-AND-TESTPLAN`, `d4265f905`) landed after Slice 60 pre-publish qualification
- `55a2060a9` — `fix(0.8.34): allow VACUUM INTO vacuum_<hex> schema under Inspector cached-cpu confinement & silence logical-export-v2 dead_code` (resolving all 5 findings from fresh adversarial review of Slices 54–55; re-audited `APPROVE`)
- `05ca07578` — `chore(0.8.34): wire postgres parity offline self-test into agent-test and refresh Slice 60 gate`
- `20ed61374` — `fix(0.8.34): drain PRAGMA incremental_vacuum rows in compact and use PRIMARY KEY row-value seek in DPI` (local ~387 MiB multi-index corpus soak: `10.1x` faster `compact`, `34.9x` faster unbounded DPI; adversarial review `APPROVE`)
- `53aef3b74` — `docs(0.8.34): align READMEs, contributor docs, and user/Inspector docs with Schema 40 and 0.8.34 surfaces` (`32` markdown files; adversarial review `APPROVE`)
- `1573cd81b` — `fix(0.8.34): fix Windows staged-db fsync and Tegra clippy dead_code, wire Inspector backup-export into CI` (local Windows 11 VM `WINDOWS_CLI_SDK_ALL_PASS` + Jetson Orin Tegra `TEGRA_0_8_34_ALL_PASS`)
- `779b107e1`, `557151e3f`, `af3329ccf` — Slice 56 (`CI-SCALING-AND-EFFICIENCY`): Tier C roadmap placement, Tier A + Tier B CI scaling (`cargo-nextest` archive sharding, `sccache`, `pytest-xdist`, build-once native test artifacts, phased `TC-74`), plus post-review CI observability (`AGENT_CI_LIVE`), Linux `manylinux` `target/` ownership restoration, and `inspector` Python-routing parity hardening (`[F-1]`–`[F-4]`)

## Completed Pre-Publication Deliverables

1. **Version flip (`0.8.32 -> 0.8.34`) & local artifact rebuild:**
   - Ran `bash scripts/set-version.sh --workspace 0.8.34` (`ok: Axis W = 0.8.34; Axis E = 0.8.0`) across `Cargo.toml`, `Cargo.lock`, `src/python/pyproject.toml` (`fathomdb-cli==0.8.34`, `fathomdb-mcp==0.8.34`), `src/python-cli/pyproject.toml`, `src/python-mcp/pyproject.toml`, `src/python/fathomdb/__init__.py`, `src/ts/package.json`, `src/ts/package-lock.json`, and `src/ts/npm/*/package.json`.
   - Verified `cargo check --offline --locked --workspace --all-targets`.
   - Rebuilt checkout-owned Python wheel (`bash scripts/setup-python-owned.sh --build`, `fathomdb-0.8.34`) and TypeScript package (`cd src/ts && npm run build`, `fathomdb@0.8.34`).
2. **Public docs, truth gate, `CHANGELOG.md` & checklists:**
   - Set `"public_docs_target_release": "0.8.34"` in `dev/plans/release-state-0.8.34.json` (keeping `pages_publication_authorized: false`, `publication_authorized: false`, `published: null`).
   - Registered `"0.8.34": 40` in `scripts/check-public-doc-truth.py` and updated `docs/compatibility/index.md` + `scripts/check-public-doc-truth.py` + `scripts/tests/test_public_doc_truth.sh` to `"no default automatic migration"` (`HITL-1`).
   - Updated `SOURCE_URL` in `scripts/generate-public-docs.py` (`release/0.8.34/`) + `scripts/tests/test_generated_public_docs.py` and regenerated `docs/generated/{sdk-operation-map,contributor-map}.md`.
   - Authored `docs/release-notes/0.8.34.md` (wired into `mkdocs.yml`, including the stdlib `sqlite3` in-process coexistence warning from `dev/ROADMAP.md:131-134`) and pending `## 0.8.34` in `CHANGELOG.md`.
   - Updated all 16 `PUBLIC_DOCS` files, `docs/embedder.md` (replacing "wipe-and-rewrite" with `fathomdb export`/`import`), `docs/operations/{integrity-inspection,erasure,tegra-pages-publication}.md`, `docs/reference/{errors,rust-sdk,config,mcp}.md`, `docs/getting-started/quickstart.md`, `docs/use-cases.md`, `docs/guides/mcp-server.md`, `docs/positions/sdk-parity.md`, `src/python-cli/README.md`, `src/python-mcp/README.md`, all 9 `docs/inspector/` pages (Schema 40 / refusing Schema 39 and older), `dev/requirements.md` and `dev/needs.md` applicability banners (locked `REQ-001..068` untouched), and checked off `PR-01..PR-07`, `HG-3`, `HG-4`, `QW-06` in `dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md`.
   - Replaced nested globs with explicit `pub use` in `src/rust/crates/fathomdb-cli/src/cli/mod.rs` and `src/rust/crates/fathomdb-schema/src/schema/mod.rs` so `AC-050c` (`check-removal-changelog.sh`) passes cleanly.
3. **Release workflow hardening (`S0-P4`, `S7-P4`, `S7-P6`) & ledger retarget:**
   - Updated `scripts/release/promote-npm-latest.py` + `scripts/tests/test_npm_promotion.py` to emit token-redacted `npm error` lines on non-zero `npm dist-tag add` exit.
   - Updated `.github/workflows/release.yml` to add `Swatinem/rust-cache@c19371144df3bb44fab255c43d04cbc2ab54d1c4 # v2.9.1` + Linux post-maturin `sudo chown -R "$(id -u):$(id -g)" target` to `build-python`, `build-python-cli`, and `build-python-mcp`, and switched `verify-release` `actionlint` install to `bash scripts/install-actionlint.sh` (updating `scripts/tests/test_runtime_release_alignment.sh`).
   - Retargeted `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` to `0.8.35` via `ledgerwrite` (`seq: 389`).

## Verification Evidence (on `d68e30166`)

- `./scripts/agent-verify.sh` (`NPM_CONFIG_CACHE=/tmp/fathomdb-npm-cache`): **PASS** (`64/64` suites passed, `skipped=0`, `excluded=0`, `agent-security: 0 violation(s), 0 blocker(s), 1 environmental downgrade on AC-037 rootless userns`, `AC-050c OK: 47 removals all documented`).
- `bash scripts/check-low-core-concurrency.sh`: **PASS** (`3` iterations, `2` targets, `cpus=0,1`).
- `./scripts/check.sh` (`AGENT_LONG=1`): all Rust workspace targets passed in serial debug run except `perf_gates` (`ac_013_vector_retrieval_latency` and `ac_081_absolute_read_performance` wall-clock latency budgets, which require `--release` optimization); both passed under `cargo test --offline --release -p fathomdb-engine --test perf_gates -- ac_013_vector_retrieval_latency ac_081_absolute_read_performance`, alongside `python3 -m compileall`, `cd src/ts && npm run typecheck`, and `mkdocs build --strict` (`0.60s`, 0 warnings).
- `python3 -m unittest src/inspector/tests/tools/test_local_release.py`: **PASS** (`9/9`).
- `python3 scripts/check-public-doc-truth.py && bash scripts/tests/test_public_doc_truth.sh`: **PASS**.
- `python3 scripts/check-release-contract-truth.py`: **PASS** (`0.8.34 has 5 release-ready native triples`).
- `actionlint -config-file .github/actionlint.yaml .github/workflows/*.yml`, `bash scripts/tests/test_release_workflow_scope.sh`, `bash scripts/tests/test_runtime_release_alignment.sh`, `python3 -m unittest scripts/tests/test_npm_promotion.py scripts/tests/test_generated_public_docs.py`: **PASS**.
- `bash scripts/check-ledgers.sh`: **PASS** (`3` ledgers, `seq 1..389` contiguous).
- `./scripts/agent-lint-md.sh && ./scripts/agent-lint-docs.sh`: **PASS**.
- Independent read-only adversarial diff review (`Model: pro`): **`APPROVE`** on `d68e30166` (after 1 `FIX-1` cycle).

### Post-Slice-54/55 Refresh (on `55a2060a9` + `test-postgres-pgvector-parity-offline` wiring)

- Wired pure-stdlib `--offline-only` self-test of `scripts/tests/test_postgres_pgvector_parity.py` into `scripts/agent-test.sh` (`fast` tier; total registered suites `65 = 55 fast + 10 heavy`) and regenerated `docs/generated/contributor-map.md`.
- `./scripts/agent-verify.sh` (`55a2060a9`, heavy tier `10/10` passed: `test-rust`, `test-check-low-core-concurrency`, `test-heavy-engine-slice-suites`, `test-heavy-sdk-slice-suites`, `test-slice30-g-cli`, `test-python`, `test-python-native-receipt`, `test-ts`, `test-napi-build-hermetic-executable`, `test-tegra-node-early-cuinit`) + `NPM_CONFIG_CACHE=/tmp/fathomdb-npm-cache ./scripts/agent-verify.sh --tier=fast` (`55/55` fast suites passed, `skipped=0`, `excluded=0`, `agent-security: 0 violation(s), 0 blocker(s), 1 downgrade(s)`): **PASS (`65/65`)**.
- `bash scripts/check-release-state-views.sh`, `bash scripts/check-board-currency.sh --tip HEAD`, `python3 scripts/check-public-doc-truth.py`, `python3 scripts/check-release-contract-truth.py`, `python3 scripts/check-traceability-contracts.py --root .`, `./scripts/agent-lint-md.sh`, `./scripts/agent-lint-docs.sh`, `mkdocs build --strict`: **PASS**.
- Independent read-only adversarial diff review of Slices 54–55 (`Model: pro`): **`APPROVE`** (`0` remaining findings).

### Post-Slice-56 Refresh (Soak, Docs Audit, Windows/Tegra, & CI Scaling)

- Local ~387 MiB corpus soak (`20ed61374`): `compact` `4.97s -> 0.49s` (`10.1x`), unbounded DPI `846.71s -> 24.27s` (`34.9x`); `65/65` suites green.
- Local Windows 11 VM (`runner@192.168.122.51`) & Jetson Orin Tegra (`10.83.10.13`, `aarch64` + CUDA 12.6) qualification (`1573cd81b`): `WINDOWS_CLI_SDK_ALL_PASS`, `TEGRA_0_8_34_ALL_PASS`.
- Slice 56 (`557151e3f` + `[F-1..F-4]` hardening): 10x `cargo nextest` soak (`10/10`, `3,294 passed, 0 failed` in `226s–245s`), 4-shard archive (`51s–168s`), clean-worktree `pytest -n auto` + native hook receipt (`2/2`), `actionlint` `0`, `test_ci_verify_observability.sh` + `test_ci_proportional_routing.py` `PASS`, and `./scripts/agent-verify.sh --tier=fast` (`55/55` fast suites passed, `agent-security: 0 violation(s), 0 blocker(s), 1 downgrade(s)`).

## HITL Publication Gate Checklist (Phase D — Awaiting Owner Sign-Off)

1. Audit npm Trusted Publisher OIDC on `https://www.npmjs.com/package/fathomdb/access` (`promote-npm-latest` `E403` follow-up).
2. Merge `dev/0.8.34` to `main` and cut/push `release/0.8.34` at `RELEASE_SHA`; wait for cross-OS `ci.yml` green on `main` at `RELEASE_SHA` (and optionally rehearse `release.yml` `workflow_dispatch` `dry_run=true`).
3. Obtain explicit HITL publication authorization; run `scripts/release/configure-tag-cuda-route.sh --pre-tag v0.8.34` and `bash scripts/release/check-tegra-pages-route.sh 0.8.34 fathomadb/fathomdb "$RELEASE_SHA"`.
4. Push annotated `v0.8.34` at `RELEASE_SHA` (`FATHOMDB_RELEASE_TAG_BOOTSTRAP=v0.8.34 git push origin v0.8.34`), run post-tag `scripts/release/configure-tag-cuda-route.sh v0.8.34`, spin up ephemeral org GPU runner in `/tmp/`, approve GPU deployment, monitor all `release.yml` jobs, and tear down the GPU runner immediately on completion.
5. Dispatch `jetson-tegra-cuda-evidence.yml` (`candidate_version=0.8.34`, `candidate_sha=$RELEASE_SHA`, `publish_to_pages=true` on `refs/heads/release/0.8.34`), wait for green, and stop the Orin listener.
6. Verify live registries (`crates.io`, PyPI `fathomdb`/`fathomdb-cli`/`fathomdb-mcp`, npm `dist-tags`), run clean-venv consumer smokes, and confirm HTTP `200` on Docs Pages & retained Tegra URLs.
7. Land post-publish receipt & doc-promotion commit on `main` (and fast-forward `release/0.8.34`): record `published` receipt + `pages_publication_authorized: true` in `release-state-0.8.34.json`, append verified `0.8.34` Tegra entries to `scripts/release/tegra-pages-retained.json`, promote `docs/` / `CHANGELOG.md` / `dev/platform-capabilities.json`, explicitly dispatch `gh workflow run docs-pages.yml --ref main` (`workflow_dispatch`), verify HTTP `200`, then remove `/mnt/data/worktrees/fathomdb-0.8.34`, delete merged `dev/0.8.34`, and close `STATUS-0.8.34.md`.
