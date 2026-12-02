---
title: FathomDB 0.8.34 Slice 60 Design — Public Docs Lockstep, Release Hardening & Publication Sequence
status: DRAFT
target_release: 0.8.34
slice: 60
date: 2026-12-01
---

# Slice 60 Design — Public Docs Lockstep, Release Hardening & Publication Sequence (`DRAFT`)

## 1. Public Docs & Truth-Gate Synchronization

- **Single version flip:** Bump package versions (`0.8.32 -> 0.8.34`) across Rust workspace crates, `src/python/pyproject.toml`, `src/python-cli/pyproject.toml`, `src/python-mcp/pyproject.toml`, `src/ts/package.json`, and lockstep optional dependencies (`fathomdb-cli==0.8.34`, `fathomdb-mcp==0.8.34`), and immediately refresh `Cargo.lock` offline (`cargo check --offline --workspace --all-targets`) followed by `--locked` verification.
- **Truth gate (`scripts/check-public-doc-truth.py` & `scripts/tests/test_public_doc_truth.sh`):** Set `"public_docs_target_release": "0.8.34"` in `release-state-0.8.34.json`, register `"0.8.34": 40` in `RELEASE_SCHEMAS`, and update `docs/compatibility/index.md` + `check-public-doc-truth.py:317` + `test_public_doc_truth.sh:267-268` from `"no public automatic migration"` to `"no default automatic migration"` (reflecting `HITL-1`: `CurrentOnly` default open, explicit offline CLI `fathomdb migrate`, and opt-in SDK `Engine.open(..., migrate=True, migrate_backup_dir=...)`).
- **Operations, Package & Compatibility Docs:** Publish `docs/release-notes/0.8.34.md` and update all 16 `PUBLIC_DOCS` files (`README.md`, `docs/index.md`, `docs/getting-started/index.md`, `docs/install/{python,typescript,rust}.md`, `docs/compatibility/index.md`, `docs/concepts/index.md`, `docs/operations/index.md`, `docs/reference/{index,python-api,typescript-api,rust-api,cli}.md`, `docs/embedder.md`, `src/ts/README.md`) plus `docs/operations/{integrity-inspection,erasure}.md`, `docs/reference/{errors,rust-sdk,config,mcp}.md`, `src/python-cli/README.md`, `src/python-mcp/README.md`, `docs/inspector/releases/0.3.0.md`, and `mkdocs.yml` (`docs/operations/postgres-exit-and-combine.md` already landed in Slice 50).
- **Pre-tag lockstep invariant check (Slice 20 lesson):** Confirm `dev/interfaces/{cli,wire,rust,rust-sdk,python,typescript}.md` and `dev/interfaces/contracts/*.md` carry `target_release: 0.8.34` and exact operator/verb/error counts, `src/inspector/tests/tools/test_local_release.py` and `src/inspector/tests/browser/{package,installed}.mjs` pass against Schema `40` + `0.8.34`, `python_surface_additions.json` `native_stub_sha256` matches `_fathomdb.pyi`, and `slice65_managed_connection_owners.py` passes.

## 2. Release Workflow Hardening

- **`scripts/release/promote-npm-latest.py`:** On non-zero `npm dist-tag add` exit, emit token-redacted `npm error` lines (preserving `test_npm_promotion.py` secret-redaction guarantees) rather than bare `E403`, paired with audited npm Trusted Publisher configuration on `fathomdb`.
- **`.github/workflows/release.yml`:**
  - Add `Swatinem/rust-cache` (matching `ci.yml` SHA) to `build-python`, `build-python-cli`, and `build-python-mcp` (14 matrix jobs) to eliminate cold Rust dependency builds.
  - Replace unchecksummed `curl | bash` `actionlint` install in `verify-release` with `scripts/install-actionlint.sh`.
  - Keep `scripts/check-release-contract-truth.py` and `scripts/tests/test_release_workflow_scope.sh` green.

## 3. Release Execution & Cleanup Sequence (Phase D)

1. Merge `dev/0.8.34` to `main` (after full local gate + review); wait for cross-OS `ci.yml` green on `main`.
2. Obtain explicit HITL publish approval (`pages_publication_authorized: true` in `release-state-0.8.34.json`).
3. Configure CUDA tag route via `scripts/release/configure-tag-cuda-route.sh v0.8.34`, spin up ephemeral org GPU runner in `/tmp/`, push `v0.8.34` tag, monitor all `release.yml` jobs (including `build-python-cli` golden-matrix migrate/export/import/compact smoke), tear down ephemeral GPU runner immediately on completion.
4. Run Jetson Orin `jetson-tegra-cuda-evidence.yml` (`publish_to_pages=true` on final `RELEASE_SHA`), stop Orin listener, verify `check-tegra-pages-route.sh`.
5. Verify live registries + clean-venv consumer smokes + HTTP `200` on Docs Pages.
6. Remove `/mnt/data/worktrees/fathomdb-0.8.34` (`git worktree remove` + `git worktree prune`), delete merged `dev/0.8.34`, and close `STATUS-0.8.34.md`.
