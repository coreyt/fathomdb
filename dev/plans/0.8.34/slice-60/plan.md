---
title: FathomDB 0.8.34 Slice 60 Plan — Public Docs Lockstep, Full Qualification & Authorized Publication
status: APPROVED
target_release: 0.8.34
slice: 60
date: 2026-12-02
---

# Slice 60 Plan — Public Docs Lockstep, Full Qualification & Authorized `0.8.34` Publication

## 1. Goals & Non-Goals

### Goals

1. **Single version flip (`0.8.32 -> 0.8.34`) & local artifact rebuild:**
   - Run `bash scripts/set-version.sh --workspace 0.8.34` (updating `Cargo.toml` Axis-W package/dep pins, `src/python/pyproject.toml` + `fathomdb-cli==0.8.34`/`fathomdb-mcp==0.8.34`, `src/python-cli/pyproject.toml`, `src/python-mcp/pyproject.toml`, `src/python/fathomdb/__init__.py`, `src/ts/package.json` + `src/ts/package-lock.json` + `src/ts/npm/*/package.json`, and `Cargo.lock`).
   - Verify `bash scripts/set-version.sh --check-files` and `cargo check --offline --locked --workspace --all-targets`.
   - Rebuild the checkout-owned Python wheel (`bash scripts/setup-python-owned.sh --build`) and TypeScript build (`cd src/ts && npm run build`) so local artifacts carry `0.8.34`.
2. **Public documentation & truth-gate lockstep:**
   - Set `"public_docs_target_release": "0.8.34"` in `dev/plans/release-state-0.8.34.json` (keeping `"pages_publication_authorized": false` and `"publication_authorized": false` until separate HITL publication approval) and register `"0.8.34": 40` in `scripts/check-public-doc-truth.py` (`RELEASE_SCHEMAS`).
   - Update `docs/compatibility/index.md`, `scripts/check-public-doc-truth.py`, and `scripts/tests/test_public_doc_truth.sh` from `"no public automatic migration"` to `"no default automatic migration"` (reflecting `HITL-1`: `CurrentOnly` default open, explicit offline CLI `fathomdb migrate`, and opt-in SDK `Engine.open(..., migrate=True, migrate_backup_dir=...)`).
   - Update `SOURCE_URL` in `scripts/generate-public-docs.py` (`release/0.8.32/ -> release/0.8.34/`), update `scripts/tests/test_generated_public_docs.py` to match, and regenerate `docs/generated/{sdk-operation-map,contributor-map}.md` via `python3 scripts/generate-public-docs.py --write`.
   - Add a pending `## 0.8.34` section to `CHANGELOG.md` (preserving `CHANGELOG.md`'s pending-release header note, summarizing `0.8.34` changes, and satisfying `scripts/security/check-removal-changelog.sh` [`AC-050c`] + `scripts/release/extract-changelog-section.sh` — including explicit `### Removed` entries for any removed public symbols or single-level `pub use` restoration for still-public re-exported symbols).
   - Author `docs/release-notes/0.8.34.md` (wire into `mkdocs.yml`, include the stdlib `sqlite3` in-process coexistence warning from `dev/ROADMAP.md:131-134`, highlight Schema 40 standing migration chain, `logical-export/v2`, Day-2 `backup`/`compact`/`verify-export`/resumable & unbounded `data-plane-integrity`, and Postgres + `pgvector` exit & multi-DB combine recipes).
   - Update all 16 `PUBLIC_DOCS` files tracked by `scripts/check-public-doc-truth.py` (`README.md`, `docs/index.md`, `docs/getting-started/index.md`, `docs/install/{python,typescript,rust}.md`, `docs/compatibility/index.md`, `docs/concepts/index.md`, `docs/operations/index.md`, `docs/reference/{index,python-api,typescript-api,rust-api,cli}.md`, `docs/embedder.md` [replacing "wipe-and-rewrite" with `fathomdb export`/`import`], `src/ts/README.md`) plus:
     - `docs/getting-started/quickstart.md`, `docs/use-cases.md`, `docs/guides/{mcp-server,frozen-evidence,graph-retrieval}.md`,
     - `docs/operations/{integrity-inspection,erasure,tegra-pages-publication}.md` (preserving retained `0.8.26..0.8.32` history in `tegra-pages-publication.md`),
     - `docs/reference/{errors,rust-sdk,config,mcp}.md` (documenting `MigrationError.{schema_version_before, schema_version_current, step_id}` / TS camelCase equivalents and `BackupReport` / `CompactReport`),
     - `src/python-cli/README.md`, `src/python-mcp/README.md`,
     - `docs/inspector/{index,getting-started/index,concepts/index,guides/index,reference/index,operations/index,contributing/index,ROADMAP,releases/0.3.0}.md`.
     Note: `docs/operations/postgres-exit-and-combine.md` already landed in Slice 50.
   - Update `dev/requirements.md` and `dev/needs.md` applicability banners (never touching locked `REQ-001..068`) and check off `PR-01..PR-07` in `PATH-TO-PRODUCTION-CHECKLIST.md`.
   - **Pre-tag lockstep audit (Slice 20 lesson):** Verify zero stale `0.8.32` / Schema `39` / operator-count / doctor-verb-count drift across `dev/interfaces/*.md`, `dev/interfaces/contracts/*.md`, `src/inspector/tests/tools/test_local_release.py`, `src/inspector/tests/browser/{package,installed}.mjs`, `src/python/fathomdb/_fathomdb.pyi` + `python_surface_additions.json`, `scripts/tests/slice65_managed_connection_owners.py`, and `Cargo.lock`.
3. **Release CI friction fixes (`S0-P4`, `S7-P4`, `S7-P6`) & ledger retarget:**
   - Update `scripts/release/promote-npm-latest.py` (and `scripts/tests/test_npm_promotion.py`) to emit token-redacted `npm error` lines on non-zero `npm dist-tag add` exit while preserving all secret-redaction guarantees. (Live npmjs.com Trusted Publisher OIDC UI audit for `fathomdb` is a human pre-publish step at the HITL gate.)
   - Update `.github/workflows/release.yml`:
     - Add `Swatinem/rust-cache@c19371144df3bb44fab255c43d04cbc2ab54d1c4 # v2.9.1` (matching `ci.yml`) to `build-python`, `build-python-cli`, and `build-python-mcp`, paired with a Linux post-maturin `sudo chown -R "$(id -u):$(id -g)" target` step (`if: ${{ runner.os == 'Linux' && always() }}`) so containerized `manylinux: "2_28"` root-owned `target/` artifacts never cause `EACCES` during cache save/prune.
     - Switch `verify-release` `actionlint` install to `bash scripts/install-actionlint.sh` and update `scripts/tests/test_runtime_release_alignment.sh` to assert `scripts/install-actionlint.sh`.
   - Retarget `TC-2a9f89fa` to `0.8.35` via `ledgerwrite` (`dev/agent-tools/`) and verify `bash scripts/check-ledgers.sh`.
4. **Full-workspace local qualification (stops at Pre-Publication HITL Gate):**
   - Run full `./scripts/agent-verify.sh` (unconfined if sandbox blocks `strace` `PTRACE_TRACEME` on `AC-036`), `bash scripts/check-low-core-concurrency.sh` (2-core `taskset -c 0,1`), `./scripts/check.sh` (`mkdocs build --strict`), `bash scripts/release/local-dry-run.sh`, release/doc/state validators, and independent adversarial diff review on `dev/0.8.34`.
   - Stop cleanly at the pre-merge/pre-tag HITL gate with `pages_publication_authorized: false`.
5. **Authorized `0.8.34` publication (separate HITL publish gate — post-approval only):**
   - Only after explicit owner merge/tag/publish authorization: audit npm Trusted Publisher OIDC on `fathomdb`, merge `dev/0.8.34` to `main` and cut/push `release/0.8.34` at `RELEASE_SHA`, wait for cross-OS `ci.yml` green on `main` at `RELEASE_SHA` (and optionally rehearse `release.yml` `workflow_dispatch` `dry_run=true` on `RELEASE_SHA`), run `scripts/release/configure-tag-cuda-route.sh --pre-tag v0.8.34` + `bash scripts/release/check-tegra-pages-route.sh 0.8.34 fathomadb/fathomdb "$RELEASE_SHA"`, push annotated `v0.8.34` (`FATHOMDB_RELEASE_TAG_BOOTSTRAP=v0.8.34 git push origin v0.8.34`), run post-tag `scripts/release/configure-tag-cuda-route.sh v0.8.34`, spin up/approve/tear down ephemeral GPU runner, run Jetson Orin `jetson-tegra-cuda-evidence.yml` (`publish_to_pages=true` on `refs/heads/release/0.8.34` at `RELEASE_SHA`), verify live registries + clean-venv consumer smokes + HTTP `200` on Docs Pages & retained Tegra URLs, then land the post-publish receipt & doc-promotion commit (`published` receipt + `pages_publication_authorized: true`, `tegra-pages-retained.json`, `dev/platform-capabilities.json`, `docs/`/`CHANGELOG.md` promoted), explicitly dispatch `gh workflow run docs-pages.yml --ref main` (`workflow_dispatch`, since `push: main` fails closed once `published` is non-null), verify HTTP `200`, and clean up temporary worktrees/branches per Phase D.

### Non-Goals

- Never merge to `main`, flip `pages_publication_authorized: true`, spin up GPU runners, or push a `v*` tag without explicit HITL publication approval.
- Never claim `0.8.34` is already published in public docs while `published` is `null` in `dev/plans/release-state-0.8.34.json`.

## 2. Dependencies & Sequencing

- **Depends on:** Slice 50 green (`60c35aba2` on `dev/0.8.34`) + separate HITL publication authorization for Goal 5.

## 3. Verification Plan

- `bash scripts/set-version.sh --check-files`
- `cargo check --offline --locked --workspace --all-targets`
- `bash scripts/security/check-removal-changelog.sh`
- `bash scripts/release/extract-changelog-section.sh 0.8.34 CHANGELOG.md /tmp/fathomdb-0.8.34-changelog-check.md`
- `bash scripts/release/local-dry-run.sh`
- `./scripts/agent-verify.sh`
- `bash scripts/check-low-core-concurrency.sh`
- `./scripts/check.sh` (includes `mkdocs build --strict`)
- `bash scripts/agent-lint-migrations.sh && bash scripts/check-module-boundaries.sh`
- `python3 scripts/tests/slice65_managed_connection_owners.py src/rust/crates/fathomdb-engine/src`
- `python3 -m unittest src/inspector/tests/tools/test_local_release.py`
- `python3 -m unittest scripts/tests/test_npm_promotion.py`
- `python3 -m unittest scripts/tests/test_generated_public_docs.py`
- `python3 scripts/generate-public-docs.py --check`
- `bash scripts/tests/test_runtime_release_alignment.sh`
- `actionlint -config-file .github/actionlint.yaml .github/workflows/*.yml`
- `bash scripts/tests/test_release_workflow_scope.sh`
- `bash scripts/check-platform-capabilities.sh && bash scripts/check-glibc-floor-doc-truth.sh`
- `bash scripts/check-ledgers.sh`
- `python3 scripts/check-sdk-surface-parity.py && bash scripts/check-governed-surface-pin.sh`
- `python3 scripts/check-public-doc-truth.py && bash scripts/tests/test_public_doc_truth.sh`
- `python3 scripts/check-release-contract-truth.py`
- `bash scripts/check-release-state-views.sh && bash scripts/check-board-currency.sh --tip HEAD`
- `./scripts/agent-lint-md.sh && ./scripts/agent-lint-docs.sh`
- Post-HITL-approval only: Cross-OS `ci.yml` on `main` at `RELEASE_SHA` (+ optional `workflow_dispatch` `dry_run=true` on `release.yml`) -> `--pre-tag` CUDA route & `check-tegra-pages-route.sh` -> tag `v0.8.34` -> post-tag CUDA route & `release.yml` -> Jetson Orin `publish_to_pages=true` -> post-publish consumer smokes (`smoke-pypi-wheel.sh`, `smoke-pypi-mcp.sh`, `smoke-crates-sdk.sh`, `smoke-crates-mcp.sh`, `smoke-cli-wheel-migrate.sh`) -> post-publish receipt & doc-promotion commit.
