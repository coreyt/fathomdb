---
title: FathomDB 0.8.34 Prework Slice 2 — Repo-Wide Cruft Review
status: DRAFT
target_release: 0.8.34
date: 2026-11-30
---

# Slice 2 — Repo-Wide Cruft Review (`0.8.34`)

Read-only audit on `/mnt/data/worktrees/fathomdb-0.8.34` at `b454b9534`.

## 1. Baseline & `0.8.33` Hygiene Delta

`0.8.33` (internal-only hygiene release, `4880aeeda`–`e4c90aecb`) already eliminated the primary repository sediment pools, while explicitly rolling forward public OSS documentation/MSRV work in `dev/plans/0.8.33/rolled-forward-public-oss-scope.md`:

| Area | Pre-`0.8.33` | Current (`b454b9534`) | Status |
| :--- | :--- | :--- | :--- |
| Stray root working files (`0.8.23-release-todo.md`, `CORPUS-01-supersession-questions.txt`, `plan-slice-85-{recovery,review}.md`) & empty `test/` | Present | **Deleted** (`0.8.33` Slice 10) | Resolved |
| `dev/` tracked files & bytes | `11,521` files / `408.21 MB` | **`372` tracked files / `7.25 MiB`** (`7,599,693 B`) | `scripts/check-dev-hygiene.sh` PASS |
| `dev/plans/` | `~9,900` files / `~369 MB` | **`51` files (`~1.6 MiB`)** | Active + guarded `release-state-0.8.{20..32}.json` / `STATUS-*` |
| `dev/design/` | `242` files | **`36` files (`~712 KiB`)** (`25` maintained, `5` proposal, `2` reference, `2` JSON catalogs, `2` OPP-12 sub-ledger files) | `check-design-lifecycle.py` PASS |
| `dev/interfaces/` | `8` logs / `599 KB` | **`16` files (`~160 KiB`)**, all `< 50 KiB` with YAML `status:` | Option A complete (`0.8.33` Slice 30) |
| `dev/notes/` & `dev/tools/` | Mixed | **`21` files (`456 KiB`)** / **`21` files (`432 KiB`)** | Mostly active, some broken historical links |
| `docs/` | `57` files (raw `dev/` links, default `mkdocs` theme, `0` diagrams) | **`57` files** | Rolled-forward OSS overhaul pending |
| `src/rust/crates/fathomdb-schema/migrations/*.sql` | `11` stale partial `.sql` files (`001`–`009`, `011`, `013`) | **`11` `.sql` files still present** | Targeted for retirement in `dev/design/schema-management/design.md` |
| `QW-09` (`71` unknown legacy `gitleaks` history records) | Unclassified in `v0.8.30` readiness audit | **Resolved in `0.8.31` Slice 10 (`3c4b84439`, `P7-10`)** (`171` records / `108` unique in `scripts/security/gitleaks-history-manifest.json`; `gitleaks-history.sh` exits `0`) | Only `PATH-TO-PRODUCTION-CHECKLIST.md:184` checkbox is stale |
| `QW-08` (`docs/operations/worktree-consolidation.md` in public docs) | In `docs/operations/` & `mkdocs.yml:40` | **Still in `docs/operations/`** | Open |

## 2. Cruft & Hygiene Candidates Inventory

| Path | Category | Evidence | Proposed Action |
| :--- | :--- | :--- | :--- |
| `src/rust/crates/fathomdb-schema/migrations/*.sql` (`001`–`009`, `011`, `013`) | Stale duplicate DDL | Only 11 partial steps out of 39 (`SCHEMA_VERSION = 39`); not `include_str!`'d (`slice25_logical_id_pin.rs:558-585`). `scripts/agent-lint-migrations.py` scans only these `.sql` files, missing live Rust `STEP_*_SQL`. Referenced by `src/rust/crates/fathomdb-schema/src/lib.rs:1689`, `tests/migrations.rs:361-383`, and `tests/slice25_logical_id_pin.rs:587-605`. Addressed in `dev/design/schema-management/design.md` § 1.7 & § 7.2. | **delete** (after replacing `scripts/agent-lint-migrations.py` with Rust-backed linter over `MIGRATIONS` + `UPGRADE_STEPS` and updating test citations) |
| `docs/operations/worktree-consolidation.md` | Misplaced internal doc (`QW-08` / `PR-17`) | Repo-internal operator runbook for `scripts/worktree-consolidator.py` published in public `mkdocs.yml:40` and `docs/operations/index.md:25-27`; lines `364-365` link to internal `status: PROPOSED` `dev/design/worktree-branch-{consolidation,consolidator}.md`. | **archive** / relocate out of `docs/operations/` into `dev/tools/` or `dev/release/` (remove from `mkdocs.yml` & `docs/operations/index.md`) |
| `.prettierrc.json`, `.prettierignore` | Orphaned tool config | `prettier` was removed from the root toolchain in `0.8.9.1` (`package.json:10`, `scripts/agent-lint-md.sh:85-91`, `AGENTS.md` § 3) and is absent from `src/ts/package.json`. Zero scripts/CI jobs invoke prettier. `.prettierignore` cites deleted paths (`dev/tmp/`, `dev/tmp2/`, `dev/tmp3/`, `dev/archive/`, `.wake/`). | **delete** |
| `dev/design/worktree-branch-consolidator.md`, `dev/design/worktree-branch-consolidation.md` | Stale proposal / broken ref | Both remain `status: PROPOSED` (`"class": "proposal"` in `dev/design/document-lifecycle.json`) even though `scripts/worktree-consolidator.py` (`97 KiB`) and `scripts/tests/test_worktree_consolidator.py` (`87 KiB`) are shipped. `worktree-branch-consolidator.md:9` cites deleted `dev/design/orchestration.md`. | **deprecate-in-place** (or promote to `maintained`/`reference` and remove dangling `orchestration.md` ref) |
| `dev/release/0.8.22-candidate-dry-run.md`, `dev/release/npm-trusted-publishing-0.8.22.md` | Obsolete release-era notes | Release-specific `0.8.22` runbooks with zero inbound references in the repo; `npm-trusted-publishing-0.8.22.md:13` still cites `coreyt/fathomdb` instead of `fathomadb/fathomdb` and overlaps `dev/design/release.md`. | **delete** |
| `dev/hygiene-roadmap.md` | Stale risk register | Intake frozen at `2026-10-09` (`0.8.27`/`0.8.28` `D28-09`..`D28-12` placements); unreferenced by any runtime gate, superseded by `dev/ROADMAP.md` and `dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md`. | **deprecate-in-place** (mark historical/superseded or fold remaining open items into `PATH-TO-PRODUCTION-CHECKLIST.md`) or **archive** |
| `dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md` (`L184`, `QW-09`) | Stale checklist item | `QW-09` (`71` unknown `gitleaks` history records) was resolved in `0.8.31` Slice 10 (`3c4b84439` `P7-10`). | **deprecate-in-place** (mark `QW-09` `[x]` with `3c4b84439` citation) |
| `dev/design/migrations.md`, `dev/design/recovery-0.8.25.md` | Split / transitional specs | `migrations.md` (`0.6.0` loop + `0.8.32` header) overlaps `dev/design/schema-management/design.md` (which defines an explicit ownership split once Schema 40 lands). `recovery-0.8.25.md` (`42` lines) is a small `0.8.25` addendum separate from `dev/design/recovery.md`. | **keep** through `0.8.34` Slice 10 (per `schema-management/design.md` § 1), then fold/reconcile `migrations.md` and `recovery-0.8.25.md` post-Slice 10 |
| Broken relative links in `dev/notes/*.md` & `dev/design/*.md` | Post-`0.8.33` link rot | `dev/notes/erasure-optimization-sequence-findings.md`, `dev/notes/fathomdb-quality-testing-roadmap.md`, `dev/notes/agent-storage-sdk/03-fathomdb-agent-storage-proposal.md`, `dev/design/cuda-version-support-review.md`, `dev/design/explicit-maintenance-erasure/*.md`, `dev/design/fathomdb-data-plane-architecture-v2.md`, `dev/design/gpu-eval-activities-policy.md`, `dev/design/mcp-adapter/requirements.md` point to `dev/plans/0.8.25..0.8.30/features/...` and `dev/experiments/...` deleted in `0.8.33` (masked because `lychee.toml` excludes `dev/design`, `dev/notes`, `dev/plans/0.8.30..32`). | **deprecate-in-place** (convert deleted-file links in live `maintained` docs to Git-tag/commit citations, e.g., `470f3a2d4` / `v0.8.32`) |
| `experiments/runs/` (`6.0 MiB`), `experiments/attempts/` (`4.9 MiB`) | Historical run outputs | `10.9 MiB` of `17 MiB` in `experiments/`. Zero references in `tests/`, `src/`, `scripts/`, or `docs/` (unlike `experiments/configs/`, `experiments/adapters/`, and `experiments/sdk_drivers/`, which ARE imported by `tests/experiments/`). | **keep** (or **archive** to Git history in a dedicated non-`0.8.34` cleanup if repo size reduction is desired; `0.8.33` explicitly preserved `experiments/`) |
| `dev/plans/0.8.6-0.8.16-PROGRAM-SEQUENCING.md`, `dev/plans/plan-0.8.2*.md`, `dev/plans/release-state-0.8.{20..32}.json`, `dev/plans/runs/STATUS-0.8.{20..32}.md` | Historical release records | Protected by `scripts/check-release-state-views.sh`, `scripts/check-design-refs.sh`, and `0.8.33` `plan.md`; `dev/` is well within `750`-file / `25 MiB` hygiene ceilings (`372` / `7.25 MiB`). | **keep** |
| `dev/tools/surface_comparator.py`, `dev/tools/mermaid/`, `dev/tools/module-boundary-gate/`, `dev/tools/onnx/` | Active dev tooling | `surface_comparator.py` is imported by `src/python/tests/test_slice130_package_boundary.py:216`; `module-boundary-gate` & `onnx` are active CI/build tools; `mermaid/` is retained for rolled-forward `docs/` diagrams. | **keep** |
| `dev/plans/0.8.33/rolled-forward-public-oss-scope.md` & public `docs/` gaps (missing `CONTRIBUTING.md`/`SECURITY.md`/`CODE_OF_CONDUCT.md`, raw `dev/` links in `docs/reference/*` & `docs/contributing/index.md`, `mkdocs.yml` plain theme) | Rolled-forward OSS scope | Explicitly deferred from `0.8.33` (`status: DEFERRED`). Not `0.8.34` core schema/migration/personal-agent scope except `docs/operations/` and `docs/compatibility/` updates (`0.8.34/scope.md` § 1). | **keep** tracker until absorbed into public OSS release plan |

## 3. Proposals for Slice 9 Triage

- **S2-P1:** Retire the 11 stale `src/rust/crates/fathomdb-schema/migrations/*.sql` files alongside landing the Rust-backed `scripts/agent-lint-migrations.sh` linter over live `MIGRATIONS` & `UPGRADE_STEPS` (updating `fathomdb-schema/src/lib.rs:1689`, `tests/migrations.rs`, and `tests/slice25_logical_id_pin.rs`) as specified in `dev/design/schema-management/design.md` § 7.2.
  - **Understood:** H | **Risk:** L | **Effort:** M | **Recommendation:** `include` (already planned in `0.8.34` Slice 10)
- **S2-P2:** Execute `QW-08`: move `docs/operations/worktree-consolidation.md` out of public `docs/operations/` into `dev/tools/` (or `dev/release/`), remove it from `mkdocs.yml:40` and `docs/operations/index.md:25-27`, and fix `dev/design/worktree-branch-consolidator.md:9` dangling reference to deleted `dev/design/orchestration.md`.
  - **Understood:** H | **Risk:** L | **Effort:** S | **Recommendation:** `include` (clean fit alongside `0.8.34` `docs/operations/` work)
- **S2-P3:** Delete orphaned `.prettierrc.json` and `.prettierignore` at repo root (`prettier` removed in `0.8.9.1`, zero invocations across repo).
  - **Understood:** H | **Risk:** L | **Effort:** S | **Recommendation:** `include`
- **S2-P4:** Delete obsolete `0.8.22`-specific release scratch notes (`dev/release/0.8.22-candidate-dry-run.md`, `dev/release/npm-trusted-publishing-0.8.22.md`) and mark `QW-09` complete (`[x]`, citing `3c4b84439` `P7-10`) in `dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md:184`.
  - **Understood:** H | **Risk:** L | **Effort:** S | **Recommendation:** `include`
- **S2-P5:** Repair broken relative links in active `dev/design/` and `dev/notes/` docs (`erasure-optimization-sequence-findings.md`, `fathomdb-quality-testing-roadmap.md`, `explicit-maintenance-erasure/*.md`, `cuda-version-support-review.md`, `fathomdb-data-plane-architecture-v2.md`, `mcp-adapter/requirements.md`) by converting references to `0.8.33`-pruned `dev/plans/`/`dev/experiments/` files into immutable Git SHA/tag citations (`470f3a2d4` / `v0.8.32`), and mark/archive stale `dev/hygiene-roadmap.md`.
  - **Understood:** H | **Risk:** L | **Effort:** S | **Recommendation:** `include`
- **S2-P6:** Reconcile `dev/design/migrations.md` + `dev/design/recovery-0.8.25.md` overlap with `dev/design/schema-management/design.md` + `dev/design/recovery.md`, and optionally prune unreferenced `experiments/runs/` + `experiments/attempts/` (`10.9 MiB`) and execute the full rolled-forward public OSS docs/templates overhaul (`dev/plans/0.8.33/rolled-forward-public-oss-scope.md`).
  - **Understood:** M | **Risk:** M | **Effort:** L | **Recommendation:** `postpone` (keep `0.8.34` focused on Schema 40 migration, `export`/`import`, hot backup/reclaim, and personal-agent kits; handle full public OSS docs overhaul in its dedicated follow-up or `0.8.35`+ slot)
