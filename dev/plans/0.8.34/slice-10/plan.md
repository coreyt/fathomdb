---
title: FathomDB 0.8.34 Slice 10 Plan — Governance ADRs, Release State, Hotspot Splits, PR-07 CI & Golden v39 Fixture
status: DRAFT
target_release: 0.8.34
slice: 10
date: 2026-11-30
---

# Slice 10 Plan — Governance ADRs, Release State, Hotspot Splits, `PR-07` CI & Golden `v39` Fixture (`DRAFT` — FIX-1)

> **Status: DRAFT (FIX-1 applied after `TIER_DEEP` adversarial review; awaiting re-review `APPROVE` and HITL Gate 2 sign-off).**

## 1. Goals & Non-Goals

### Goals

1. **Worktree environment provisioning (`S0-P1`, `S0-P2`):** Provision checkout-owned `.venv` (`bash scripts/setup-python-owned.sh --provision`), root `node_modules` (`npm ci`), and local `cargo-deny` (`cargo install --locked cargo-deny`) in `/mnt/data/worktrees/fathomdb-0.8.34`.
2. **Governance, specs & release state (`S3-P1..S3-P3`, `S3-P7`, `S4-P10`, `S8-P5`, `S8-P6`):**
   - Ratify `dev/adr/ADR-0.8.34-standing-migration-and-day2-maintenance.md` (`#104`, `supersedes_in_part` `ADR-0.8.26 #53`, `ADR-0.8.31 #76`, and `ADR-0.8.26 #55` for `doctor compact`, recording `HITL-1`, `HITL-3`, and `HITL-5`), and append `#104` to `dev/adr/ADR-0.6.0-decision-index.md`.
   - Finalize `dev/plans/0.8.34/scope.md` (aligning `lines 15-16, 23, 35, 44, 84-88, 99-127` with `HITL-1..6`: `supersedes_in_part`, `doctor check-integrity --full`, opt-in SDK `open(..., migrate=True)`, decoupled Hermes/OpenClaw kits) and `dev/plans/0.8.34/plan.md`.
   - Add explicit requirements & ACs for `PR-03` Phase A, `PR-04`, `PR-05`, and `PR-07` (`S3-P2`, keeping locked `dev/requirements.md`/`dev/acceptance.md` `0.6.0` IDs untouched), and apply `S4-P10` clarifications + § 8 slice renumbering (`10/20/30`) in `dev/design/schema-management/{requirements-and-acceptance,design}.md`.
   - Create `dev/plans/release-state-0.8.34.json` (with non-empty `generated_views`, `design_refs` resolving every token in `ladder[].{short,title}`, and **`public_docs_target_release` omitted until Slice 60**) and `dev/plans/runs/STATUS-0.8.34.md` (with `| Slice | ... | Status |` table matching `ladder`).
3. **Zero-behavior-change hotspot splits (`S4-P2`, `S3-P7`, `S7-P5`):**
   - Split `fathomdb-schema/src/lib.rs` (3,851 lines) into `lib.rs` + `schema/{mod,manifest,triggers,migrations}.rs`, updating BOTH `scripts/check-c1-conformance.sh` (`SCH`) and `scripts/tests/test_check_c1_conformance.sh` (all 10 fixture arms).
   - Split `fathomdb-cli/src/lib.rs` (4,054 lines) into `lib.rs` + `cli/{mod,args,doctor,doctor_gpu,recover,migrate,output}.rs` (no premature `ExportArgs`/`ImportArgs` stubs), updating `dev/design/cross-cutting-change-checklist.md:66,114`.
   - Thin `fathomdb-engine/src/lib.rs` (4,123 lines) by extracting non-`wal_attribution_*` unit tests (~1,300 lines) into `src/unit_tests/` (via `unit_tests/mod.rs`), keeping `pub struct Engine`, `mod tests {`, `fn wal_attribution_*`, and exact `1` `#[cfg(test)]\nmod unit_tests;` verbatim in `lib.rs`, and updating `dev/tools/module-boundary-policy.txt` (`reported unit_tests::<mod>` + `unparsed-macro` `proptest` hash) without adding any `configuration-feature`/`configuration-case` (`16/16` ceiling).
4. **Tier-2 Supply-Chain CI & Dependabot (`PR-07`, `HITL-6`, `S1-P1`, `S7-P3`):**
   - Calibrate `deny.toml` (`[sources]`, audited `[licenses]`, `[bans]`, `[advisories]` for `RUSTSEC-2024-0436` `paste 1.0.15`) and add `.cargo/audit.toml` (ignoring transitive `RUSTSEC-2024-0436` so `cargo audit` is clean).
   - Add `.github/workflows/security-audit.yml` (weekly scheduled + PR advisory `continue-on-error: true`: `cargo deny check`, `cargo audit`, `npm audit --audit-level=high` on root + `src/ts`, `pip-audit` on shipped `src/python` only), passing `actionlint -config-file .github/actionlint.yaml`, `check-release-contract-truth.py`, and `check-cuda-release-contract.py`.
   - Keep `open-pull-requests-limit: 0` in `.github/dependabot.yml` (disabling version-update PRs only), fix its stale `"PAUSED"` header comment, and execute/record the owner GitHub repository-settings enablement of *Code security -> Dependabot alerts & Dependabot security updates*.
5. **Golden `0.8.32` Schema-39 fixture freeze (`S0-P3`):** Generate `dev/fixtures/golden-0.8.32-schema39.sqlite` (`<= 1.5 MiB`, `-wal` truncated to `0` bytes) using published `0.8.32` in an isolated `/tmp` venv (never modifying worktree `.venv`), containing multi-scope nodes/edges/properties/operational state, completed physical erasure of `CANARY_ERASED_PII`, and 1 unadmitted `phase = 'queued'` erasure request, with a pinning test in `src/rust/crates/fathomdb-cli/tests/migrate_cli.rs`.
6. **Prework cruft & link hygiene (`S2-P2..S2-P5`, `S6-P2`, `S6-P3`, `S6-P5`, `S8-P4`):**
   - Execute `QW-08`: relocate `docs/operations/worktree-consolidation.md` into `dev/tools/`, remove references in `mkdocs.yml:40`, `docs/operations/index.md:25-27`, and `docs/index.md:69`.
   - Delete orphaned `.prettierrc.json`, `.prettierignore`, and obsolete `dev/release/*0.8.22*` notes; mark `QW-09` `[x]` (`3c4b84439`) in `PATH-TO-PRODUCTION-CHECKLIST.md:184`; fix `docs/inspector/releases/0.3.0.md` `0.8.31`/Schema-38 contradiction; mark `dev/hygiene-roadmap.md` historical.
   - Repair all dangling links to `0.8.33`-pruned files (including `dev/design/overflow-chunking-reevaluation.md` citations in `fusion.rs:433-440`, `candle_bge.rs:992-996`, `0.8.34/plan.md`, `0.8.35/plan.md:34`, `0.8.34-start-prompt.md:18,59`, `vector-scaling-chunking-and-index-hold-note.md:26,33`, `PATH-TO-PRODUCTION-CHECKLIST.md:109,113`, `cuda-version-support-review.md:13-16`, `worktree-branch-consolidator.md:9,161`, and `dev/{design,adr,notes}/` broken relative links).

### Non-Goals

- No `SCHEMA_VERSION` bump (`39 -> 40`), no `MigrationChainRunner`, no `logical-export/v2`, no `Engine::backup`/`compact`, and no `data_plane_integrity` algorithm changes (all live in Slices 20–40).
- No Rust MSRV `1.95.0 -> 1.100.0` bump or broad `0.8.33` public OSS docs overhaul (`HITL-4`).

## 2. Dependencies & Sequencing

- **Depends on:** Slice 9 `TIER_DEEP` review `APPROVE` + HITL Gate 2 approval.
- **Unblocks:** Slice 20 (Schema 40, `auto_vacuum` bootstrap, `.lock` hardening, un-gated `MigrationChainRunner` + SDK opt-in `migrate`).

## 3. Acceptance Criteria

- **`S10-AC-01` (Governance & release state):** `ADR-0.8.34-*` (`#104`) is indexed in `ADR-0.6.0-decision-index.md`; `scripts/check-release-state-views.sh`, `scripts/check-board-currency.sh`, `scripts/check-design-refs.sh --release 0.8.34`, `scripts/tests/test_check_release_state_views.sh`, and `python3 scripts/check-public-doc-truth.py` all pass (`public_docs_target_release` remains unset until Slice 60).
- **`S10-AC-02` (Hotspot splits):** Zero-behavior-change splits pass `cargo check --workspace --all-targets --all-features`, `bash scripts/check-module-boundaries.sh`, `bash scripts/tests/test_module_boundary_gate.sh`, `bash scripts/check-c1-conformance.sh`, `bash scripts/tests/test_check_c1_conformance.sh`, `bash scripts/tests/test_windows_wal_attribution_ci_job.sh`, `bash scripts/check-release-smoke-sdk-compile.sh`, `cargo test -p fathomdb-schema -p fathomdb-cli -p fathomdb-inspector`, `cargo test -p fathomdb-engine --lib`, and `cargo test -p fathomdb-engine --features operator --lib tests::wal_attribution_`.
- **`S10-AC-03` (Golden `v39` fixture):** `dev/fixtures/golden-0.8.32-schema39.sqlite` (`<= 1.5 MiB`, SHA-256 pinned in `fathomdb-cli/tests/migrate_cli.rs`) has `user_version == 39`, `0` raw-byte occurrences of `CANARY_ERASED_PII`, `1` `phase = 'queued'` row in `_fathomdb_erasure_requests`, and `0`-byte `-wal`.
- **`S10-AC-04` (`PR-07` supply-chain CI & Dependabot):** `actionlint -config-file .github/actionlint.yaml .github/workflows/security-audit.yml`, `python3 scripts/check-release-contract-truth.py`, `python3 scripts/check-cuda-release-contract.py`, `cargo deny check` (local installed `cargo-deny`), `cargo audit --no-fetch` (with `.cargo/audit.toml`), and `bash scripts/check-pinned-override-rot.sh` all pass; GitHub repo Dependabot security updates verified/enabled by owner.
- **`S10-AC-05` (Cruft & links):** `./scripts/agent-lint-md.sh`, `./scripts/agent-lint-docs.sh`, `mkdocs build --strict`, direct broken-link verification across `dev/{design,adr,notes}/`, and `cargo test -p fathomdb-embedder --lib` all pass.

## 4. TDD Implementation & Proportional Verification Plan

1. **RED -> GREEN:**
   - Add failing fixture-pinning test in `src/rust/crates/fathomdb-cli/tests/migrate_cli.rs` before generating `golden-0.8.32-schema39.sqlite` from isolated `/tmp` `0.8.32` install.
   - Refactor `fathomdb-schema`, `fathomdb-cli`, and `fathomdb-engine` one crate at a time, running each crate's unit tests + boundary/conformance gates immediately after each split.
   - Calibrate `deny.toml` + `.cargo/audit.toml` against local `cargo deny check` and `cargo audit --no-fetch` before writing `.github/workflows/security-audit.yml`.
2. **Proportional verification suite:**
   - `cargo check --workspace --all-targets --all-features`
   - `bash scripts/check-module-boundaries.sh && bash scripts/tests/test_module_boundary_gate.sh`
   - `bash scripts/check-c1-conformance.sh && bash scripts/tests/test_check_c1_conformance.sh`
   - `bash scripts/tests/test_windows_wal_attribution_ci_job.sh`
   - `bash scripts/check-release-smoke-sdk-compile.sh`
   - `cargo test -p fathomdb-schema -p fathomdb-cli -p fathomdb-inspector`
   - `cargo test -p fathomdb-engine --lib && cargo test -p fathomdb-engine --features operator --lib tests::wal_attribution_`
   - `cargo test -p fathomdb-embedder --lib`
   - `bash scripts/check-release-state-views.sh && bash scripts/check-board-currency.sh && bash scripts/check-design-refs.sh --release 0.8.34 && bash scripts/tests/test_check_release_state_views.sh`
   - `python3 scripts/check-public-doc-truth.py && python3 scripts/check-release-contract-truth.py && python3 scripts/check-cuda-release-contract.py`
   - `actionlint -config-file .github/actionlint.yaml .github/workflows/security-audit.yml`
   - `cargo deny check && cargo audit --no-fetch && bash scripts/check-pinned-override-rot.sh`
   - `./scripts/agent-lint-md.sh && ./scripts/agent-lint-docs.sh && .venv/bin/mkdocs build --strict`
