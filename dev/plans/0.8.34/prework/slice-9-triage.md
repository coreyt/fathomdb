---
title: FathomDB 0.8.34 Prework Slice 9 — Triage & HITL Gate 1
status: DRAFT
target_release: 0.8.34
slice: 9
date: 2026-11-30
---

# Slice 9 — Prework Triage & HITL Gate 1 (`0.8.34`)

Consolidated triage of all proposals from Prework Slices 0–8 (`dev/plans/0.8.34/prework/slice-{0..8}.md`).
**Status:** Awaiting owner rulings at **HITL Gate 1** before finalizing Slice 10's implementation plan, running the `TIER_DEEP` Slice 10 plan review loop, and presenting **HITL Gate 2**.

---

## 1. Consolidated Proposal Triage Table

| ID | Source Slice | Proposal | Understood (H/M/L) | Risk (H/M/L) | Effort (S/M/L) | Recommendation (`include` / `postpone` / `reject`) |
| --- | --- | --- | :---: | :---: | :---: | :--- |
| **S0-P1** | Slice 0 | Provision worktree-owned `.venv` (`scripts/setup-python-owned.sh --provision`) and root `node_modules` (`npm ci`) in Slice 10 | H | L | S | `include` (Slice 10) |
| **S0-P2** | Slice 0 | Install `cargo-deny` locally (or document CI-only fallback) for `PR-07` supply-chain checks | H | L | S | `include` (Slice 10) |
| **S0-P3** | Slice 0 | Freeze `dev/fixtures/golden-0.8.32-schema39.sqlite` (`<= 1.5 MiB`, `CANARY_ERASED_PII` completed erasure + 1 `phase='queued'` ticket) from published `0.8.32` | H | L | S | `include` (Slice 10) |
| **S0-P4** | Slice 0 | Audit npm Trusted Publisher OIDC access on `fathomdb` so `release.yml` `promote-npm-latest` does not hit `E403` | H | L | S | `include` (Slice 60) |
| **S1-P1** | Slice 1 | Harden `deny.toml` (`[sources]`, `[licenses]`, `[bans]`, `RUSTSEC-2024-0436` `paste 1.0.15`) and wire `PR-07` audits (`cargo deny`, `cargo audit`, `npm audit`, `pip-audit`) in CI + scheduled workflow | H | L | M | `include` (Slice 10; `HITL-6` for Dependabot) |
| **S1-P2** | Slice 1 | Keep all Rust/Python/npm fork & exact dependency pins unchanged in `0.8.34` (`0` CVEs, `check-pinned-override-rot.py` green) | H | L | S | `include` (status-quo hold) |
| **S1-P3** | Slice 1 | Postpone Rust toolchain / MSRV upgrade (`1.95.0 -> 1.100.0`, LLVM `22.1 -> 23.1`, 14 `rust-cache` sites, 19 clippy sites, Dockerfiles, self-hosted runners) out of `0.8.34` | H | M | L | `postpone` (`HITL-4`) |
| **S1-P4** | Slice 1 | Deduplicate minor Rust version skew (`sha2 0.10/0.11`, `thiserror 1/2`, `tokenizers 0.20/0.23`) | M | L | S | `postpone` |
| **S2-P1** | Slice 2 | Retire 11 stale `fathomdb-schema/migrations/*.sql` files alongside landing Rust-backed `scripts/agent-lint-migrations.sh` (`SM-AC-15`) | H | L | M | `include` (Slice 20) |
| **S2-P2** | Slice 2 | Execute `QW-08`: move `docs/operations/worktree-consolidation.md` into `dev/tools/`, remove from `mkdocs.yml` & `docs/operations/index.md`, fix `worktree-branch-consolidator.md` ref | H | L | S | `include` (Slice 10) |
| **S2-P3** | Slice 2 | Delete orphaned `.prettierrc.json` and `.prettierignore` at repo root | H | L | S | `include` (Slice 10) |
| **S2-P4** | Slice 2 | Delete obsolete `0.8.22` release scratch notes (`dev/release/*0.8.22*`) and mark `QW-09` complete (`3c4b84439`) in `PATH-TO-PRODUCTION-CHECKLIST.md` | H | L | S | `include` (Slice 10) |
| **S2-P5** | Slice 2 | Repair broken relative links in active `dev/design/` & `dev/notes/` (from `0.8.33` pruning) and mark stale `dev/hygiene-roadmap.md` historical | H | L | S | `include` (Slice 10) |
| **S2-P6** | Slice 2 | Reconcile `migrations.md`/`recovery-0.8.25.md`, prune `experiments/{runs,attempts}`, and execute full rolled-forward `0.8.33` public OSS docs overhaul | M | M | L | `postpone` (`HITL-4`) |
| **S3-P1** | Slice 3 | Author unified partial-supersession ADR (`ADR-0.8.34-*`, `#104`) with `supersedes_in_part` on BOTH `ADR-0.8.26 #53` (no-migration clause) AND `ADR-0.8.26 #55` (authorizing `doctor compact`), plus `ADR-0.8.31 #76` Decision 2 | H | L | M | `include` (Slice 10) |
| **S3-P2** | Slice 3 | Add explicit requirements & ACs for `PR-03` Phase A, `PR-04`, `PR-05`, and `PR-07` without touching locked `0.6.0` IDs in `dev/requirements.md`/`dev/acceptance.md` | H | L | M | `include` (Slice 10) |
| **S3-P3** | Slice 3 | Reconcile `dev/plans/0.8.34/{plan,scope}.md` & `schema-management/design.md` § 8 onto canonical `0–9`/`10`/`20..60` ladder, `logical-export/v2`, `doctor check-integrity --full`, and `--allow-current` exit `70`/`0` | H | L | S | `include` (done in draft; finalize Slice 10) |
| **S3-P4** | Slice 3 | Promote `dev/design/schema-management/*` to `ACTIVE`/`maintained` in `document-lifecycle.json`, `current-owner-authority.json`, and `dev/design/README.md` alongside Slice 20/30 witnesses (respecting `LEGACY_BUDGET` ratchet) | H | L | S | `include` (Slices 20–30) |
| **S3-P5** | Slice 3 | Expose `Engine::backup(out)` and `Engine::compact(max_pages)` across governed SDKs (`fathomdb-sdk`, Py, TS; `58 -> 60` ops, `97 -> 99` allowlist) while keeping `restore` CLI-only (`recovery_denylist`) | H | M | M | `include` (`HITL-5` required for `governed-surface-pin.json`) |
| **S3-P6** | Slice 3 | Standardize CLI maintenance surfaces: keep restore on `fathomdb migrate --restore`, add `doctor compact`/`verify-export`/`migration-history`, add `data-plane-integrity --resume`/`--unbounded`, remove no-op `check-integrity --quick`/`--round-trip`, fix `recovery.md` `"15 commands"` count | H | L | M | `include` (Slices 20–40) |
| **S3-P7** | Slice 3 | Update `AGENTS.md` § 10, `cross-cutting-change-checklist.md`, and `module-boundary-policy.txt` in lockstep with Slice 10 splits and Slice 20 Rust linter | H | L | S | `include` (Slices 10–20) |
| **S3-P8** | Slice 3 | Keep `Engine.open(..., migrate=True)` opt-in runtime auto-migration out of `0.8.34` (explicit offline `fathomdb migrate` only) | H | M | M | `postpone` (`HITL-1`) |
| **S3-P9** | Slice 3 | Decouple Hermes/OpenClaw personal-agent kits (`R34-04..06`) and rolled-forward `0.8.33` OSS docs overhaul from `0.8.34` (keeping Postgres+`pgvector` exit & multi-DB combine recipes in `0.8.34`) | M | L | L | `postpone` (`HITL-2`, `HITL-4`) |
| **S4-P1** | Slice 4 | Centralize `PR-06` `.lock` hardening (`libc` Unix `O_NOFOLLOW \| O_CLOEXEC`, `windows-sys` `FILE_ATTRIBUTE_REPARSE_POINT`) across `open.rs`, `data_plane.rs`, `migrate.rs`, `inspector/admission.rs` + `open.rs` `cleanup_if_created()` on all refusals | H | M | M | `include` (Slice 20) |
| **S4-P2** | Slice 4 | Lockstep hotspot split couplings (`SCHEMA_VERSION` literal in `fathomdb-schema/src/lib.rs`, `check-c1-conformance.sh`, `cli/doctor_gpu.rs`, keep `struct Engine` + `wal_attribution_*` in `fathomdb-engine/src/lib.rs`, `module-boundary-policy.txt` without exceeding `16/16` config cap) | H | M | S | `include` (Slice 10) |
| **S4-P3** | Slice 4 | Resolve `Engine::backup`/`Engine::compact` governed-SDK vs `operator`-feature visibility at HITL Gate 1 + verify bundled SQLite `VACUUM INTO` under `query_only = ON` | H | H | S | `include` (`HITL-5` + Slice 40 spike) |
| **S4-P4** | Slice 4 | Stream `safe_export` (`64 KiB` SHA-256 + atomic manifest) and run `Engine::backup` via `VACUUM INTO` on `ReaderWorkerPool` (`PR-03` Phase A) | H | M | M | `include` (Slice 40) |
| **S4-P5** | Slice 4 | Dual-hook `PRAGMA auto_vacuum = INCREMENTAL` on fresh Schema-40 bootstraps (`open.rs` before `WAL` + `migrate_with_event_sink`) + bounded `Engine::compact` (`PR-05`) | H | M | M | `include` (Slice 40) |
| **S4-P6** | Slice 4 | Fix all 5 verified `migrate.rs` drifts inside `MigrationChainRunner` (Stage 3 lock init, `canonical_db.parent()` check, post-truncate free-space check, `phase='queued'` preservation, edge-endpoint `active`+`scope` parity, hardened PRAGMAs, `.part` atomic backup) | H | M | M | `include` (Slice 20) |
| **S4-P7** | Slice 4 | Implement streaming `fathomdb.logical-export/v2` without `node_bodies` RAM cache, mandatory completed closures, `_fathomdb_embed_probe`, and `--reuse-vectors` `mean_vec >= 256` pin (`PR-01`) | H | M | L | `include` (Slice 30) |
| **S4-P8** | Slice 4 | Redesign `data_plane_integrity::active_projection_findings` from 6 full-DB `BTreeMap`s into paged/indexed passes for `--resume` (`nextCursor`) and bounded-RAM `--unbounded` (`PR-04`) | H | H | L | `include` (Slice 40) |
| **S4-P9** | Slice 4 | Schema 40 lockstep sync across Inspector (`admission.rs`, `scope.rs`), `v1` fuzz fixtures, golden `v39` fixture, and Rust migration linter | H | M | M | `include` (Slices 10 & 20) |
| **S4-P10** | Slice 4 | Clarify minor `schema-management` spec details (`O_NOFOLLOW` scope including `inspector/admission.rs`, mandatory closures in `v2`, `export` refusing `queued` while `migrate` preserves it) | H | L | S | `include` (Slice 10) |
| **S5-P1** | Slice 5 | Close all `SM-AC-01..15` migration test gaps (absent `.lock`, `queued` preservation, edge parity, single backup, per-step rollback + `vector_default` reopen, Stage-7 exit `65`, `CANARY_ERASED_PII` raw-byte scan) | H | H | L | `include` (Slices 20 & 50) |
| **S5-P2** | Slice 5 | Implement `PR-04` verification (remove no-op `--quick`/`--round-trip`, real product-page corruption oracle exit `65`, retire 7 `#[ignore]` placeholders in `recovery_cli.rs`, >15k-row `--resume` vs `--unbounded` parity) | H | M | M | `include` (Slice 40) |
| **S5-P3** | Slice 5 | Extend `AC32-DMFLAKEY` (`run-dmflakey-campaign.sh`, `fathomdb-dmflakey-harness.rs`) with mid-`fathomdb migrate` power-loss cut-point under `synchronous = FULL` | H | M | M | `include` (Slice 50) |
| **S5-P4** | Slice 5 | Add mandatory `proptest` suites + fuzz-target updates for `logical-export/v2` and `data-plane-integrity` resumable cursor codec | H | M | M | `include` (Slices 30 & 40) |
| **S5-P5** | Slice 5 | Add Probe 6A (`PR-03` concurrent `VACUUM INTO`), Probe 5B (`PR-05` 50k-row churn shrink + GDPR canary), and `PR-06` `.lock` symlink refusal tests | H | M | M | `include` (Slices 20 & 40) |
| **S5-P6** | Slice 5 | Wire `PR-07` supply-chain & license audit CI gates | H | L | S | `include` (Slice 10; merged with `S1-P1`/`S7-P3`) |
| **S5-P7** | Slice 5 | Defer `PR-03` Phase B / `PR-08` live CLI `safe-export` + Litestream (`0.8.37`), `PR-09` loopback `ENOSPC`, `PR-11` 100k–500k vector scale, and `2.x` ANN | H | L | S | `postpone` |
| **S6-P1** | Slice 6 | Update `AGENTS.md` § 10, `dev/design/migrations.md`, `cross-cutting-change-checklist.md`, and promote `dev/design/schema-management/` in lockstep with ADR `#104` | H | M | M | `include` (Slices 10 & 20) |
| **S6-P2** | Slice 6 | Relocate `docs/operations/worktree-consolidation.md` (`QW-08`) | H | L | S | `include` (Slice 10; merged with `S2-P2`) |
| **S6-P3** | Slice 6 | Fix `docs/inspector/releases/0.3.0.md` `0.8.31`/Schema-38 contradiction and update Inspector docs for Schema 40 | H | L | S | `include` (Slices 10 & 60) |
| **S6-P4** | Slice 6 | Update `docs/operations/`, `docs/compatibility/`, `docs/reference/{cli,errors}.md`, `docs/embedder.md`, add stdlib `sqlite3` warning, and flip `check-public-doc-truth.py` for `0.8.34` | H | M | M | `include` (Slices 50 & 60) |
| **S6-P5** | Slice 6 | Refresh stale `dev/design/{bindings,recovery}.md`, `dev/hygiene-roadmap.md`, and repair broken internal/`docs/` links | H | L | M | `include` (Slice 10) |
| **S6-P6** | Slice 6 | Update `docs/guides/extractor-provenance.md` (and agent recipes if `HITL-2` keeps); defer full `0.8.33` OSS site/theme/auto-doc overhaul | H | M | L | `include` (targeted) / `postpone` (full OSS overhaul, `HITL-4`) |
| **S7-P1** | Slice 7 | Wire `SM-AC-14` `PATH`-stripped `fathomdb-cli` wheel `migrate` smoke in `ci.yml` (`native-artifact-runtime-validation`) & `release.yml` (`build-python-cli`) + update `ci.yml` `paths-filter` for `src/python-cli/**`, `src/python-mcp/**`, `dev/fixtures/golden-*.sqlite` | H | M | M | `include` (Slice 50) |
| **S7-P2** | Slice 7 | Switch `scripts/agent-lint-migrations.sh` to Rust-backed `fathomdb-schema` lint and refactor `ac_049_*` test to avoid recursive `cargo` deadlock (`SM-AC-15`) | H | M | M | `include` (Slice 20) |
| **S7-P3** | Slice 7 | Add dedicated `.github/workflows/security-audit.yml` (`PR-07`) separate from `ci.yml` `verify-fast` to protect 45m timeout budget | H | L | M | `include` (Slice 10) |
| **S7-P4** | Slice 7 | Audit `fathomdb` npm Trusted Publisher OIDC (`promote-npm-latest` `E403`) + add token-redacted error diagnostics in `promote-npm-latest.py` | H | L | S | `include` (Slice 60) |
| **S7-P5** | Slice 7 | Guard `dev/tools/module-boundary-gate` `16/16` (`ConfigSet(u128)`) ceiling (widen to `[u128; 2]` only if needed; avoid adding new cases in Slice 10) | H | L | S | `include` (Slice 10) |
| **S7-P6** | Slice 7 | Add `Swatinem/rust-cache` to `release.yml` `build-python*` (14 jobs) + use checksum-verified `scripts/install-actionlint.sh` in `verify-release` | H | L | S | `include` (Slice 60) |
| **S7-P7** | Slice 7 | Relax `test_dev_environment_tools.sh` TS preflight / align Node `26.13.1` vs `25.9.0` / clean legacy `v0.8.20`/`v0.8.27` release branches | M | M | M | `postpone` |
| **S7-P8** | Slice 7 | Move `build-python-cli` `migrate` smoke into `verify` / `verify-fast` (would breach 60m/45m CI timeout budgets) | H | H | M | `reject` |
| **S8-P1** | Slice 8 | Record `2026-11-30` CUDA version support review in `0.8.34/plan.md` (`ADR-0.8.28` tiers unchanged, `12.6` tier 1 floor) | H | L | S | `include` (done in draft) |
| **S8-P2** | Slice 8 | Pull CUDA 13 artifact delivery (`TC-d244fe8e`, `TC-b267d940`) into `0.8.34` | H | H | L | `postpone` |
| **S8-P3** | Slice 8 | Record `T1`–`T3` = `NOT FIRED`, preserve `T2` constants across refactors, retarget `TC-2a9f89fa` to `0.8.35` at close | H | L | S | `include` (Slices 10 & 60) |
| **S8-P4** | Slice 8 | Repair dangling citations to deleted `dev/design/overflow-chunking-reevaluation.md` (`fusion.rs`, `candle_bge.rs`, `plan.md`, `PATH-TO-PRODUCTION-CHECKLIST.md`) | H | L | S | `include` (Slice 10) |
| **S8-P5** | Slice 8 | Draft & ratify `ADR-0.8.34-*` (`#104`) with `supersedes_in_part` on `#53`, `#76`, and `#55` | H | M | M | `include` (Slice 10; merged with `S3-P1`) |
| **S8-P6** | Slice 8 | Reconcile stale wording in `0.8.34/{scope,plan}.md` (`supersedes_in_part` + `logical-export/v2`) | H | L | S | `include` (done in draft) |
| **S8-P7** | Slice 8 | Wholesale supersession of `ADR-0.8.26 #53` or adding `doctor compact` without amending `ADR-0.8.26 #55` | H | H | S | `reject` |

---

## 2. HITL Gate 1 Owner Rulings (Recorded `2026-11-30`)

| Gate | Decision | Impacted Slices / Artifacts |
| :--- | :--- | :--- |
| **HITL-1** | **Also add opt-in `Engine.open(..., migrate=True)` across SDKs in `0.8.34`** (default `Engine::open` remains `CurrentOnly` fail-closed; opt-in requires explicit backup dir / verified pre-chain backup and delegates to `MigrationChainRunner`). | `ADR-0.8.34` (`#104`), Slice 20 (`open.rs`, `fathomdb-sdk`, Python, TS, `open-config.md`), Slice 60 (`check-public-doc-truth.py` line 317). |
| **HITL-2** | **Decouple Hermes/OpenClaw/generic agent adapters out of `0.8.34`**; keep Postgres + `pgvector` exit & multi-DB combine recipes in `0.8.34`. | `plan.md` (`R34-10` deferred), Slice 50 (focuses on `dm-flakey`, wheel smoke, and Postgres exit / multi-DB combine). |
| **HITL-3** | **Confirm Schema 37 (`0.8.30+`) floor through `1.0` (`N-2` post-`1.0`)**, preserve `phase = 'queued'` across `migrate`, and fail closed on `queued` in `export`. | `ADR-0.8.34` (`#104`), Slice 20 (`migrate.rs`), Slice 30 (`logical_export_v2.rs`). |
| **HITL-4** | **Defer both the broad `0.8.33` OSS docs overhaul and Rust `1.95 -> 1.100` MSRV bump** out of `0.8.34`; ship targeted `0.8.34` ops/compat/Inspector docs + `QW-08`. | Slice 10 (`QW-08`, Inspector `0.3.0.md`, cruft/link cleanup), Slice 60 (targeted `0.8.34` docs). |
| **HITL-5** | **Expose `Engine::backup` and `Engine::compact` on full governed SDKs** (Rust `fathomdb-sdk`, Python, TypeScript — pre-authorizing `governed-surface-pin.json` `58 -> 60` ops, `97 -> 99` allowlist members; `restore` stays CLI-only). | `ADR-0.8.34` (`#104`), Slice 40 (full 7-layer parity + `governed-surface-pin.json`). |
| **HITL-6** | **Add weekly + PR `.github/workflows/security-audit.yml` AND re-enable Dependabot security-updates-only** (updating `.github/dependabot.yml` to security-updates-only alongside `PR-07`). | Slice 10 (`deny.toml`, `.github/workflows/security-audit.yml`, `.github/dependabot.yml`). |
