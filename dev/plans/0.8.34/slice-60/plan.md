---
title: FathomDB 0.8.34 Slice 60 Plan — Public Docs Lockstep, Full Qualification & Authorized Publication
status: DRAFT
target_release: 0.8.34
slice: 60
date: 2026-12-01
---

# Slice 60 Plan — Public Docs Lockstep, Full Qualification & Authorized `0.8.34` Publication (`DRAFT`)

## 1. Goals & Non-Goals

### Goals

1. **Public documentation & truth-gate lockstep:**
   - Update all 16 `PUBLIC_DOCS` files tracked by `scripts/check-public-doc-truth.py` (`README.md`, `docs/index.md`, `docs/getting-started/index.md`, `docs/install/{python,typescript,rust}.md`, `docs/compatibility/index.md`, `docs/concepts/index.md`, `docs/operations/index.md`, `docs/reference/{index,python-api,typescript-api,rust-api,cli}.md`, `docs/embedder.md`, `src/ts/README.md`) plus `docs/operations/{integrity-inspection,erasure}.md`, `docs/reference/{errors,rust-sdk,config,mcp}.md` (documenting `MigrationError.{schema_version_before, schema_version_current, step_id}` / TS camelCase equivalents and `BackupReport` / `CompactReport`), `src/python-cli/README.md`, `src/python-mcp/README.md`, `docs/inspector/releases/0.3.0.md`, and `docs/release-notes/0.8.34.md` (including the stdlib `sqlite3` in-process coexistence warning from `dev/ROADMAP.md:131-134`, and replacing "wipe-and-rewrite" in `docs/embedder.md` with `fathomdb export`/`import`). Note: `docs/operations/postgres-exit-and-combine.md` already landed in Slice 50.
   - Regenerate `docs/generated/{sdk-operation-map,contributor-map}.md` via `python3 scripts/generate-public-docs.py --write`.
   - Flip `scripts/check-public-doc-truth.py` (`"0.8.34": 40`), `dev/requirements.md` applicability banner (never touching locked `REQ-001..068`), and check off `PR-01..PR-07` in `PATH-TO-PRODUCTION-CHECKLIST.md`.
   - **Pre-tag lockstep audit (Slice 20 lesson):** Verify zero stale `0.8.32` / Schema `39` / operator-count / doctor-verb-count drift across `dev/interfaces/*.md`, `dev/interfaces/contracts/*.md`, `src/inspector/tests/tools/test_local_release.py`, `src/inspector/tests/browser/{package,installed}.mjs`, `src/python/fathomdb/_fathomdb.pyi` + `python_surface_additions.json`, and `Cargo.lock` (`cargo check --offline --locked --workspace --all-targets` after the `0.8.32 -> 0.8.34` version bump).
2. **Release CI friction fixes (`S0-P4`, `S7-P4`, `S7-P6`):**
   - Complete npm Trusted Publisher OIDC audit for `fathomdb` (`promote-npm-latest` `E403`) and add sanitized error diagnostics in `scripts/release/promote-npm-latest.py` (with `test_npm_promotion.py` update).
   - Add `Swatinem/rust-cache` to `release.yml` `build-python`, `build-python-cli`, and `build-python-mcp` and switch `verify-release` `actionlint` download to checksum-verified `scripts/install-actionlint.sh`.
3. **Full-workspace & hardware qualification:**
   - Run full `./scripts/agent-verify.sh` (unconfined if sandbox blocks `strace` `PTRACE_TRACEME` on `AC-036`), `bash scripts/check-low-core-concurrency.sh` (2-core `taskset -c 0,1`), `./scripts/check.sh` (`mkdocs build --strict`), and cross-OS `ci.yml` on `main`.
   - Retarget `TC-2a9f89fa` to `0.8.35` via `ledgerwrite`.
4. **Authorized `0.8.34` publication (separate HITL publish gate):**
   - Only after explicit owner tag/publish authorization: tag `v0.8.34`, configure CUDA route via `scripts/release/configure-tag-cuda-route.sh v0.8.34`, run Jetson Orin `jetson-tegra-cuda-evidence.yml` (`publish_to_pages=true` on final `RELEASE_SHA`), verify live registries (`crates.io`, PyPI `fathomdb`/`fathomdb-cli`/`fathomdb-mcp`, npm `dist-tags`, GitHub Releases, Docs Pages HTTP `200`), run clean-venv consumer smokes, and clean up temporary worktrees/branches per Phase D.

### Non-Goals

- Never push a `v*` tag without explicit HITL publication approval.

## 2. Dependencies & Sequencing

- **Depends on:** Slice 50 green + separate HITL publication authorization.

## 3. Verification Plan

- `cargo check --offline --locked --workspace --all-targets`
- `./scripts/agent-verify.sh`
- `bash scripts/check-low-core-concurrency.sh`
- `./scripts/check.sh` (includes `mkdocs build --strict`)
- `bash scripts/agent-lint-migrations.sh && bash scripts/check-module-boundaries.sh`
- `python3 scripts/tests/slice65_managed_connection_owners.py src/rust/crates/fathomdb-engine/src`
- `python3 -m unittest src/inspector/tests/tools/test_local_release.py`
- `python3 scripts/check-sdk-surface-parity.py && bash scripts/check-governed-surface-pin.sh`
- `python3 scripts/check-public-doc-truth.py && bash scripts/tests/test_public_doc_truth.sh`
- `python3 scripts/check-release-contract-truth.py`
- `bash scripts/check-release-state-views.sh && bash scripts/check-board-currency.sh`
- `./scripts/agent-lint-md.sh && ./scripts/agent-lint-docs.sh`
- Cross-OS `ci.yml` on `main` -> tag `v0.8.34` -> post-publish consumer smokes (`smoke-pypi-wheel.sh`, `smoke-pypi-mcp.sh`, `smoke-crates-sdk.sh`, `smoke-crates-mcp.sh`, `smoke-cli-wheel-migrate.sh`).
