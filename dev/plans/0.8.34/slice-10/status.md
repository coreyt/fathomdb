---
title: FathomDB 0.8.34 Slice 10 Status — PREWORK-PREP
status: COMPLETE
target_release: 0.8.34
slice: 10
date: 2026-11-30
---

# Slice 10 Status — `PREWORK-PREP` (`COMPLETE`)

## Summary

Slice 10 (`PREWORK-PREP`) completed all planned governance, release-state, zero-behavior-change crate split, `PR-07` supply-chain CI, golden `0.8.32` Schema-39 fixture, and repo cruft/link hygiene deliverables on `dev/0.8.34` in `/mnt/data/worktrees/fathomdb-0.8.34`.

## Landed Deliverables

- **Worktree provisioning (`S0-P1`, `S0-P2`):** Installed root `node_modules/` (`npm ci`), worktree-owned `.venv` (`bash scripts/setup-python-owned.sh --provision`, including owned non-editable `fathomdb` wheel and `ruff 0.15.17` / `pyright 1.1.410` / `pytest` / `hypothesis`), and local `cargo-deny v0.22.2`.
- **Governance & release state (`S10-AC-01`):**
  - Ratified [`dev/adr/ADR-0.8.34-standing-migration-and-day2-maintenance.md`](../../../adr/ADR-0.8.34-standing-migration-and-day2-maintenance.md) (`#104`, `supersedes_in_part` `ADR-0.8.26 #53`, `ADR-0.8.26 #55`, `ADR-0.8.31 #76`) and indexed it in [`dev/adr/ADR-0.6.0-decision-index.md`](../../../adr/ADR-0.6.0-decision-index.md).
  - Finalized `dev/plans/0.8.34/scope.md`, `dev/plans/0.8.34/plan.md` (`ACTIVE`), `dev/design/schema-management/{requirements-and-acceptance,design}.md` (`D2-REQ-01..04`, `D2-AC-01..04`, `HITL-1`/`HITL-3`/`S4-P10` updates, § 8 slice renumbering), `dev/plans/release-state-0.8.34.json` (`public_docs_target_release` intentionally omitted until Slice 60), and `dev/plans/runs/STATUS-0.8.34.md`.
- **Zero-behavior-change hotspot splits (`S10-AC-02`):**
  - `fathomdb-schema`: split `lib.rs` (preserving literal `SCHEMA_VERSION = 39`) into `schema/{mod,manifest,triggers,migrations}.rs`; updated `scripts/check-c1-conformance.sh`, `scripts/tests/test_check_c1_conformance.sh`, and `dev/design/cross-cutting-change-checklist.md`.
  - `fathomdb-cli`: split `lib.rs` into `cli/{mod,args,doctor,doctor_gpu,recover,migrate,output}.rs` (zero premature Slice 20/30 stubs); updated `dev/design/cross-cutting-change-checklist.md`.
  - `fathomdb-engine`: extracted non-`wal_attribution_*` and non-CI-pinned Windows WAL unit tests from `lib.rs` into `unit_tests/{runtime_path_and_reader_tests,write_and_visibility_tests}.rs`, keeping `pub struct Engine`, `mod tests {` (with all `wal_attribution_*` and Windows CI `--exact` selectors), and single `#[cfg(test)]\nmod unit_tests;` verbatim in `lib.rs`; updated `dev/tools/module-boundary-policy.txt` without touching the `16/16` configuration ceiling.
- **Golden `0.8.32` Schema-39 fixture (`S10-AC-03`):**
  - Generated `dev/fixtures/golden-0.8.32-schema39.sqlite` (`974,848 B <= 1.5 MiB`, SHA-256 `b3862bdd46b417c854364a006bf45e100376fa295d36c11d852cb4d8827b5987`) from published `fathomdb==0.8.32` in a throwaway `/tmp` venv (removed after generation).
  - Verified `user_version == 39`, clean `_fathomdb_fts_sanitation` (`phase = "clean"`), `0` raw `CANARY_ERASED_PII` bytes, `1` `phase = 'queued'` + `1` `phase = 'complete'` erasure request, multi-scope + superseded nodes, properties/EAV, provenance versions/links, source dependencies, dense `vec0` rows/spans/kinds/registry/state, `search_index_edges`, operational collections/state/mutations, and zero `-wal` sidecars; pinned in `src/rust/crates/fathomdb-cli/tests/migrate_cli.rs::golden_0832_schema39_fixture_invariants`.
- **`PR-07` supply-chain CI & Dependabot (`S10-AC-04`):**
  - Hardened `deny.toml`, added `.cargo/audit.toml` (ignoring transitive `RUSTSEC-2024-0436` `paste 1.0.15`), added `.github/workflows/security-audit.yml` (weekly + PR advisory, running `cargo deny --features default-embedder check`, `cargo audit`, `npm audit --audit-level=high`, and shipped-only `pip-audit`), and updated `.github/dependabot.yml` header comment for `HITL-6` (retaining `open-pull-requests-limit: 0` for version updates).
  - **Owner action note (`HITL-6`):** Enable/verify GitHub repository settings *Code security -> Dependabot alerts & Dependabot security updates* outside git.
- **Prework cruft & broken-link hygiene (`S10-AC-05`):**
  - Relocated `docs/operations/worktree-consolidation.md -> dev/tools/worktree-consolidation.md` (`QW-08`) and removed public docs references.
  - Deleted orphaned `.prettierrc.json`, `.prettierignore`, and obsolete `dev/release/*0.8.22*` notes; marked `QW-09` `[x]` in `PATH-TO-PRODUCTION-CHECKLIST.md`; fixed `docs/inspector/releases/0.3.0.md`; marked `dev/hygiene-roadmap.md` historical.
  - Repaired all `0.8.33`-pruned dangling links (including `overflow-chunking-reevaluation.md` citations and all 62 historical broken relative links across `dev/{design,adr,notes}/` -> `0` remaining).

## Independent Adversarial Code Review

- **Reviewer:** Independent read-only `TIER_DEEP` adversarial reviewer (`9a590083-c75a-47c1-a534-566823f542b4`).
- **Round 1:** `REQUEST_CHANGES` (3 BLOCKERs: Windows `--exact` CI test paths, golden `v39` fixture FTS sanitation + table coverage, `PENDING` vs `NOT_STARTED` in `release-state-0.8.34.json`; 2 MAJORs: `deny.toml`/`security-audit.yml` `--features default-embedder`, 62 historical broken links in `dev/{design,adr,notes}/`; 3 MINORs; 1 NIT).
- **Round 2 (post-FIX-1):** **`Verdict: APPROVE`** — all blockers, majors, minors, and nits resolved and verified.

## Verification Evidence

- `cargo check --workspace --all-targets`: PASS (0 errors, 0 warnings)
- `cargo clippy -p fathomdb-schema -p fathomdb-cli -p fathomdb-engine --all-targets -- -D warnings`: PASS
- `cargo test -p fathomdb-schema`: PASS
- `cargo test -p fathomdb-cli --lib --test parser --test migrate_cli`: PASS (`30 + 18 + 7`)
- `cargo test -p fathomdb-engine --lib`: PASS (`222 passed; 0 failed`)
- `cargo test -p fathomdb-engine --features operator --lib tests::wal_attribution_`: PASS (`17 passed; 0 failed`)
- `cargo test -p fathomdb-embedder --lib`: PASS (`135 passed; 0 failed`)
- `cargo test -p fathomdb-inspector`: PASS (`80 passed; 0 failed` after single-test rerun of `substantial_real_queue_keeps_catalog_and_unrelated_page_usable_and_fresh`)
- `bash scripts/check-module-boundaries.sh` & `bash scripts/tests/test_module_boundary_gate.sh`: PASS (`155 modules, 31 governed, 128 reviewed configurations`)
- `bash scripts/check-c1-conformance.sh` & `bash scripts/tests/test_check_c1_conformance.sh`: PASS (`26/26`)
- `bash scripts/tests/test_windows_wal_attribution_ci_job.sh`: PASS (`345 passed; 0 failed`)
- `bash scripts/check-release-smoke-sdk-compile.sh`: PASS
- `bash scripts/check-release-state-views.sh`, `bash scripts/tests/test_check_release_state_views.sh`, `bash scripts/check-board-currency.sh`, `bash scripts/check-design-refs.sh --release 0.8.34`: PASS
- `python3 scripts/check-public-doc-truth.py`, `python3 scripts/check-release-contract-truth.py`, `python3 scripts/check-cuda-release-contract.py`, `bash scripts/check-pinned-override-rot.sh`: PASS
- `cargo deny --offline --features default-embedder check licenses bans sources` & `cargo deny --offline --all-features check licenses bans sources`: PASS (`bans ok, licenses ok, sources ok`)
- `cargo audit --no-fetch`: PASS (`0` vulns, `0` warnings across `455` deps)
- `actionlint -config-file .github/actionlint.yaml .github/workflows/security-audit.yml`: PASS
- `./scripts/agent-lint-md.sh`, `./scripts/agent-lint-docs.sh`, `mkdocs build --strict`: PASS (`0` warnings, `0` broken relative links across `dev/{design,adr,notes,plans/0.8.34}/`)
