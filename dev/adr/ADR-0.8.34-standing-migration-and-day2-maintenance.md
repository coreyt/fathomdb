---
title: ADR-0.8.34 — Standing Multi-Version Schema Migration, Streaming Logical Export v2, and Day-2 Maintenance Operations
status: ACCEPTED
date: 2026-11-30
target_release: 0.8.34
decision_id: 104
category: architecture
supersedes_in_part:
  - dev/adr/ADR-0.8.26-breaking-v1-contract-and-fresh-database-boundary.md
  - dev/adr/ADR-0.8.26-cli-derived-maintenance-boundary.md
  - dev/adr/ADR-0.8.31-cli-pypi-wheel-and-37-to-38-upgrade.md
---

# ADR-0.8.34 — Standing Multi-Version Schema Migration, Streaming Logical Export `v2`, and Day-2 Maintenance Operations (`#104`)

## Status

**ACCEPTED** — Ratified by owner HITL Gate 1 (`HITL-1`–`HITL-6`, `2026-11-30`) and HITL Gate 2 (`2026-11-30`).

## Context

`0.8.31` and `0.8.32` introduced narrow pairwise `fathomdb migrate` helpers (`37 -> 38`, `38 -> 39`) and an internal single-JSON logical export seam (`fathomdb.logical-export/v1`), while leaving FathomDB blocked on Tier-2 production readiness (`PR-01`–`PR-07`, `HG-3`, `HG-4`):

1. `ADR-0.8.26-breaking-v1-contract-and-fresh-database-boundary.md` (`#53`) prohibited standing in-place upgrades.
2. `ADR-0.8.31-cli-pypi-wheel-and-37-to-38-upgrade.md` (`#76`) Decision 2 scoped migration to pairwise `37 -> 38` helpers and a `logical-export/v1` planning placeholder.
3. `ADR-0.8.26-cli-derived-maintenance-boundary.md` (`#55`) declared `doctor recompute-mean` a closed, non-extensible mutable `doctor` exception and mandated a successor ADR for any new database-mutating `doctor` verb.

## Decision

### 1. Standing Multi-Version Migration Contract (`supersedes_in_part: ADR-0.8.26 #53`, `ADR-0.8.31 #76` Decision 2)

- **Backward window (`HITL-3`):** FathomDB maintains a standing forward migration chain from **`SCHEMA_VERSION = 37` (`0.8.30`)** to current `SCHEMA_VERSION` through `1.0`, and **`N-2` published schema formats** post-`1.0`. Pre-`0.8.30` prototype stores (`< 37`) remain unsupported; downgrades remain forward-only via verified backup restore (`fathomdb migrate --restore`).
- **Declarative architecture & Schema `40` ledger:** Leaf crate `fathomdb-schema` owns `StepMetadata` / `UPGRADE_STEPS` and Rust-backed migration linting (`scripts/agent-lint-migrations.sh`, retiring 11 stale `migrations/*.sql` files). `fathomdb-engine` owns an un-gated `pub(crate)` 8-stage `MigrationChainRunner` (`--plan`/`--dry-run`, `--allow-current`, `--restore`, single atomic streaming `64 KiB` pre-chain backup, hardened PRAGMAs `secure_delete=ON`/`synchronous=FULL`/`foreign_keys=OFF` + Stage-6 `foreign_key_check`, per-step rollback + connection drop). Schema `40` drops legacy unpopulated `_fathomdb_migrations` and introduces `_fathomdb_schema_migrations` (`TABLE_MANIFEST` + Inspector `admission.rs` synced).
- **Default runtime open preserved; opt-in SDK migration authorized (`HITL-1`):** Default `Engine::open` remains strictly `CurrentOnly` fail-closed (never silently migrating nonempty stores) and `fathomdb-mcp` stays strictly `CurrentOnly`. In addition to explicit offline CLI `fathomdb migrate`, SDKs expose opt-in `migrate: bool` + explicit `migrate_backup_dir` on `OpenOptions` / top-level `Engine.open` (Rust `fathomdb_sdk::OpenOptions`, Python `Engine.open(..., migrate=True, migrate_backup_dir=...)`, TypeScript `EngineOpenOptions { migrate, migrateBackupDir }`). Opt-in `migrate = true` without an explicit `migrate_backup_dir` fails closed (never creating implicit hidden backup directories).
- **Preserved clauses of `#53`:** No-parallel-V1/V2 API governance and default `CurrentOnly` open admission remain in full force.
- **`phase = 'queued'` erasure handling (`HITL-3`):** `fathomdb migrate` (and opt-in SDK migrate) refuses in-progress physical erasures (`executing` / `sanitizing` / `finalizing`, unclosed closures, root/FTS/telemetry debt) while **preserving unadmitted `phase = 'queued'` explicit-maintenance requests** intact.

### 2. Lossless Streaming Logical Export / Import (`fathomdb.logical-export/v2`) (`supersedes_in_part: ADR-0.8.31 #76` Decision 2)

- Public `fathomdb export` / `fathomdb import` ship a streaming NDJSON + `manifest.json` container (`fathomdb.logical-export/v2`, `<= 16 MiB` streaming RSS overhead), keeping internal `fathomdb.logical-export/v1` intact for existing fuzz/recovery tests.
- Exports all 12 `DurableAuthority` tables + `non_canonical_terminal_cursors` + `_fathomdb_vector_kinds` + **mandatory** completed `_fathomdb_dependency_closures` + opt-in `--include-audit` actuation tables + opt-in `--include-vectors` uncentered `vectors.f32.bin` / `vector_spans.ndjson` / 45-row `_fathomdb_embed_probe` (never `embedding_bin` or `mean_vec`).
- **`phase = 'queued'` refusal in `export` (`HITL-3`):** Unlike `migrate`, `fathomdb export` fails closed on `phase = 'queued'` erasure requests (preventing un-erased selector/intent leakage across portable archives).
- `fathomdb import` refuses non-empty targets, defaults fresh targets to `PRAGMA auto_vacuum = INCREMENTAL`, mints fresh `_fathomdb_database_id` / `_fathomdb_read_context_key` (invalidating old frozen-read/cursor tokens), and on `--reuse-vectors` pins `mean_vec` iff `identity_requires_mean_centering && vector_count >= 256` with 45-probe equivalence verification.

### 3. Day-2 Maintenance Operations (`supersedes_in_part: ADR-0.8.26 #55`; `HITL-5`)

- **Hot in-process backup (`PR-03` Phase A):** `Engine::backup(out_path)` runs native SQLite `VACUUM INTO` on a pooled `query_only=ON` WAL reader connection (`reader_pool`, never acquiring the writer mutex) with `64 KiB` streaming SHA-256 hashing and atomic manifest/digest staging.
- **Hot non-blocking disk reclamation (`PR-05`):** Fresh Schema-40 bootstraps and `fathomdb import` targets execute `PRAGMA auto_vacuum = INCREMENTAL` before `journal_mode = WAL` and table DDL. `Engine::compact(max_pages)` and CLI `fathomdb doctor compact` execute bounded `PRAGMA incremental_vacuum(N)` + non-blocking `PRAGMA wal_checkpoint(PASSIVE)` (hard ban on live full in-place `VACUUM`; preserving `PRAGMA secure_delete = ON` GDPR zeroing).
- **Mutable `doctor` authorization (`#55` partial supersession):** Authorizes `fathomdb doctor compact` as a bounded, non-lossy freelist reclamation command alongside `doctor recompute-mean`, while preserving `recover --accept-data-loss` boundaries and keeping `restore` strictly CLI-only (`fathomdb migrate --restore`, never on SDKs / `recovery_denylist`).
- **Governed SDK exposure (`HITL-5`):** `Engine::backup` and `Engine::compact` are exposed across the full governed SDK parity surface (`fathomdb`, `fathomdb-sdk`, Python, TypeScript; pre-authorizing `scripts/governed-surface-pin.json` update `58 -> 60` ops, `97 -> 99` allowlist members; `core = 5` and `recovery_denylist = 5` unchanged).

## Consequences

- Unblocks `PR-01`–`PR-07`, `HG-3`, and `HG-4` for Tier-2 embedded production.
- `AGENTS.md` § 10 is updated in Slice 20 to permit tested, Rust-linted `StepMetadata` migrations and Tier-C `logical-export/v2` reshapes while continuing to ban unreviewed ad-hoc legacy table-copy shims.
- `fathomdb-engine` extracts core migration execution out of `#[cfg(feature = "operator")]` into un-gated `pub(crate)` modules so default SDK builds support `HITL-1` without forwarding `operator`.
