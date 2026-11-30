---
title: FathomDB 0.8.34 release scope — Tier-2 production foundations (schema migration, streaming export/import v2, hot backup, online compaction, integrity & supply-chain hardening)
status: ACTIVE
target_release: 0.8.34
date: 2026-11-30
---

# FathomDB 0.8.34 release scope

## Theme

Deliver FathomDB's **Tier 2 Production Foundations (`PR-01`–`PR-07`)**: a crash-resilient, standing multi-version schema and data migration engine (`37 -> 38 -> 39 -> 40`) via explicit CLI `fathomdb migrate` and opt-in SDK `Engine.open(..., migrate=True, migrate_backup_dir=...)`, lossless streaming logical export/import (`fathomdb.logical-export/v2`), in-process hot backup (`Engine::backup` via `VACUUM INTO`), hot non-blocking disk reclamation (`PRAGMA auto_vacuum = INCREMENTAL` + `Engine::compact` / `fathomdb doctor compact`), resumable/unbounded data-plane integrity (`--resume` / `--unbounded`), `.lock` symlink/reparse hardening (`SR-005`), supply-chain CI audits (`PR-07`), and tested Postgres + `pgvector` exit & multi-DB combine recipes.

*(Per owner ruling `HITL-2` / `HITL-4` on `2026-11-30`, Hermes/OpenClaw/generic personal-agent adapters, the broad `0.8.33` public OSS docs overhaul, and the Rust `1.95 -> 1.100` MSRV upgrade are decoupled into follow-on releases so Tier-2 DB foundations ship cleanly.)*

## In scope

### 1. Standing Multi-Version Schema & Data Migration (`PR-02`, Schema 40)

- **Policy ADR (`#104`) and lint-policy update:**
  - Accepted [ADR-0.8.34-standing-migration-and-day2-maintenance.md](../../adr/ADR-0.8.34-standing-migration-and-day2-maintenance.md) (`supersedes_in_part` `ADR-0.8.26 #53`, `ADR-0.8.26 #55`, and `ADR-0.8.31 #76` Decision 2), establishing the standing `>= 37` (`0.8.30+`) migration floor through `1.0` (`N-2` post-`1.0`) while preserving `CurrentOnly` default runtime open and no-parallel-V1/V2 API governance.
  - Update `AGENTS.md` § 10 and replace stale `.sql` scanning in `scripts/agent-lint-migrations.sh` with a Rust-backed `fathomdb-schema` migration linter (retiring the 11 stale `migrations/*.sql` files).
- **Declarative migration engine (`37 -> 38 -> 39 -> 40`) & opt-in SDK open (`HITL-1`):**
  - Deliver leaf `StepMetadata` (`fathomdb-schema`) + un-gated `pub(crate)` 8-stage `MigrationChainRunner` (`fathomdb-engine`) backing both `fathomdb migrate` (shipped in the lockstep `fathomdb-cli` PyPI wheel) and opt-in `OpenOptions` / `Engine.open(..., migrate=True, migrate_backup_dir=...)` across Rust (`fathomdb-sdk`), Python, and TypeScript (explicit `migrate_backup_dir` required fail-closed; default `Engine::open` and `fathomdb-mcp` remain strictly `CurrentOnly`).
  - Drop dead `_fathomdb_migrations` and create `_fathomdb_schema_migrations` (`TABLE_MANIFEST` + Inspector `admission.rs` synced).
  - Support `--plan`/`--dry-run`, `--allow-current` (`70` default / `0` opt-in), `--restore`, single atomic streaming `64 KiB` pre-chain backup, hardened PRAGMAs (`secure_delete=ON`, `synchronous=FULL`, `foreign_keys=OFF` + Stage-6 `foreign_key_check`), `phase = 'queued'` erasure preservation (`HITL-3`), Stage-2/Stage-7 edge-endpoint parity, and post-upgrade `fathomdb doctor check-integrity --full` + `doctor data-plane-integrity`.

### 2. Streaming Logical Export / Import (`PR-01`, `fathomdb.logical-export/v2`)

- Ship public streaming NDJSON + `manifest.json` `fathomdb export` / `fathomdb import` (`fathomdb.logical-export/v2`, `<= 16 MiB` streaming RSS, keeping internal `v1` untouched) exporting all 12 `DurableAuthority` tables + `non_canonical_terminal_cursors` + `_fathomdb_vector_kinds` + mandatory completed `_fathomdb_dependency_closures` + opt-in `--include-audit` + opt-in `--include-vectors` (uncentered `vectors.f32.bin` + `vector_spans.ndjson` + 45-row `_fathomdb_embed_probe`, never `embedding_bin`/`mean_vec`).
- Fail closed on in-progress and `phase = 'queued'` erasure requests (`HITL-3`); initialize fresh import targets with `PRAGMA auto_vacuum = INCREMENTAL`; pin `mean_vec` on `--reuse-vectors` iff `>= 256` with 45-probe equivalence verification; invalidate prior frozen-read/cursor tokens.
- Ship tested **Postgres + `pgvector` exit** and **multi-database combine** recipes in `docs/operations/`.

### 3. Tier-2 Day-2 Operations (`PR-03` Phase A, `PR-04`, `PR-05`, `HITL-5`)

- **In-process hot backup (`PR-03` Phase A):** Governed SDK `Engine::backup(out)` (Rust/Python/TS, via `reader_pool` `VACUUM INTO` without writer lock), `64 KiB` streaming SHA-256 in `safe-export`, and `fathomdb doctor verify-export`.
- **Hot non-blocking disk reclamation (`PR-05`):** `PRAGMA auto_vacuum = INCREMENTAL` on fresh Schema-40 bootstraps and `fathomdb import` targets; governed SDK `Engine::compact(max_pages)` (Rust/Python/TS) and `fathomdb doctor compact` running bounded `PRAGMA incremental_vacuum(N)` + `PRAGMA wal_checkpoint(PASSIVE)` + freelist/page telemetry (hard ban on live full `VACUUM`; preserving `secure_delete = ON` GDPR zeroing).
- **Resumable 10k-bounded & offline unbounded `doctor data-plane-integrity` (`PR-04`):** Decompose `active_projection_findings` for cursor-resumable (`--resume`) and bounded-RAM offline (`--unbounded`) audits; remove no-op `check-integrity --quick`/`--round-trip` flags, add a real product-page corruption oracle (`exit 65`), and retire the 7 `#[ignore]` placeholders in `recovery_cli.rs`.

### 4. Tier-2 Security, Supply-Chain CI & Zero-Behavior-Change Hotspot Splits (`PR-06`, `PR-07`, `HITL-6`)

- **`.lock` hardening (`PR-06`):** `O_NOFOLLOW | O_CLOEXEC` (Unix) / `FILE_ATTRIBUTE_REPARSE_POINT` (Windows) across `open.rs`, `operator/data_plane.rs`, `migration_runner`, and `inspector/admission.rs`, plus `pending_lock.cleanup_if_created()` on all `open.rs` admission/policy refusals.
- **Supply-chain CI (`PR-07`, `HITL-6`):** Hardened `deny.toml` + `.cargo/audit.toml` + `.github/workflows/security-audit.yml` (`cargo deny`, `cargo audit`, `npm audit --audit-level=high`, `pip-audit`) + Dependabot security updates enabled via GitHub repo settings (version updates kept at `open-pull-requests-limit: 0`).
- **Hotspot splits (Slice 10):** Split `fathomdb-schema/src/lib.rs` (`schema/{mod,manifest,triggers,migrations}.rs`), `fathomdb-cli/src/lib.rs` (`cli/{mod,args,doctor,doctor_gpu,recover,migrate,output}.rs`), and `fathomdb-engine/src/lib.rs` (`unit_tests/` extraction) with lockstep conformance & boundary-gate updates.

### 5. Historical Producer Qualification & Targeted Docs

- Qualify against closed golden `0.8.30` (v37), `0.8.31` (v38), and newly frozen `0.8.32` (v39) fixtures (`<= 1.5 MiB`, `CANARY_ERASED_PII` completed erasure + 1 `phase='queued'` ticket), QEMU/KVM `dm-flakey` mid-migrate power-loss cut-point (`synchronous = FULL`), and `PATH`-stripped `fathomdb-cli` wheel `migrate` smoke in `ci.yml` + `release.yml`.
- Update targeted `docs/operations/`, `docs/compatibility/`, `docs/reference/`, `docs/inspector/`, and `docs/release-notes/0.8.34.md` (including `QW-08` relocation of `docs/operations/worktree-consolidation.md`).

## Out of scope

- Migration from pre-`0.8.30` prototype formats (`SCHEMA_VERSION < 37`).
- Hermes/OpenClaw/generic personal-agent adapters (decoupled per `HITL-2`).
- Broad `0.8.33` public OSS docs/theme/auto-doc overhaul and Rust `1.95 -> 1.100` MSRV bump (deferred per `HITL-4`).
- Out-of-process live CLI `safe-export` and Litestream mode (`PR-03` Phase B / `PR-08`, targeted for `0.8.37`).
- Publishable competitive benchmark campaigns (allocated to [0.8.35](../0.8.35/scope.md)).
