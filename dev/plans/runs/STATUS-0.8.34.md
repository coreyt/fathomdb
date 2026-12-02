# FathomDB 0.8.34 release status

**ACTIVE — `dev/0.8.34` in progress (Slice 10 `PREWORK-PREP`).**
The [state](../release-state-0.8.34.json) owns structured status, decisions, and delivery receipts.
The [master plan](../0.8.34/plan.md), [scope](../0.8.34/scope.md), and [Slice 9 triage](../0.8.34/prework/slice-9-triage.md) own settled HITL decisions, requirements, and execution contracts.

## Current state

<!-- BEGIN GENERATED release-state:0.8.34:status-current-state -->**Next is Slice 40 (DAY2-OPS), NOT_STARTED.** Completed on local `dev/0.8.34` per release state: 10 (`5b8e9d338`) · 20 (`e0b7a88e1`) · 30 (`4945e462a`) — state-owned, not an `origin/main` claim.<!-- END GENERATED release-state:0.8.34:status-current-state -->

- **Phase A Prework Audits (`Slices 0–9`) — COMPLETE (`f1aa7dec6`, HITL Gate 1 & Gate 2 approved `2026-11-30`):**
  - Cut `dev/0.8.34` worktree at `/mnt/data/worktrees/fathomdb-0.8.34` from `origin/main` (`b454b9534`).
  - Completed read-only prework audits (`prework/slice-0.md` through `prework/slice-8.md`), consolidated triage (`prework/slice-9-triage.md`), draft per-slice plans & designs (`slice-10` through `slice-60`), and two independent `TIER_DEEP` adversarial reviews (`VERDICT: APPROVE`).
  - **HITL Gate 1 rulings (`2026-11-30`):**
    - **`HITL-1`:** Ship explicit offline CLI `fathomdb migrate` AND opt-in SDK `OpenOptions` / `Engine.open(..., migrate=True, migrate_backup_dir=...)` (explicit `migrate_backup_dir` required fail-closed; default `Engine::open` & `fathomdb-mcp` remain strictly `CurrentOnly`).
    - **`HITL-2`:** Decouple Hermes/OpenClaw/generic agent adapters out of `0.8.34`; keep Postgres + `pgvector` exit & multi-DB combine recipes in Slice 50.
    - **`HITL-3`:** Confirm Schema `37` (`0.8.30+`) floor through `1.0` (`N-2` post-`1.0`); preserve `phase = 'queued'` across `migrate`; fail closed on `queued` in `export`.
    - **`HITL-4`:** Defer broad `0.8.33` public OSS docs overhaul and Rust `1.95 -> 1.100` MSRV bump out of `0.8.34`.
    - **`HITL-5`:** Expose `Engine::backup` and `Engine::compact` on the full governed SDK surface (Rust/Python/TS; pre-authorized `governed-surface-pin.json` `58 -> 60` ops, `97 -> 99` allowlist; `restore` stays CLI-only).
    - **`HITL-6`:** Add weekly + PR `.github/workflows/security-audit.yml` AND enable GitHub Dependabot security updates via repo settings while keeping version-update PRs paused at `open-pull-requests-limit: 0`.
- **Slice 10 (`PREWORK-PREP`) — LANDED (`5b8e9d338`):** Worktree `.venv` & `node_modules` provisioned; landed `ADR-0.8.34 #104`, release state, cruft/link cleanup, `PR-07` supply-chain CI, `golden-0.8.32-schema39.sqlite`, and zero-behavior-change crate splits.
- **Slice 20 (`SCHEMA40-MIGRATE`) — LANDED (`e0b7a88e1`):** Schema `40` ledger (`_fathomdb_schema_migrations`), fresh `PRAGMA auto_vacuum = INCREMENTAL` bootstrap, `PR-06` `.lock` symlink/reparse hardening & refusal cleanup, un-gated `MigrationChainRunner` + CLI `migrate` + `doctor migration-history`, `HITL-1` opt-in SDK `Engine.open(..., migrate=True, migrate_backup_dir=...)` (Rust/Python/TS), and Rust-backed migration linter (`fathomdb_schema::lint_migrations`).
- **Slice 30 (`LOGICAL-EXPORT-V2`) — LANDED (`4945e462a`):** Streaming `fathomdb.logical-export/v2` engine container (`logical_export_v2.rs`, flat dir + zero-dep POSIX USTAR `.tar`, `<= 16 MiB` bounded RSS, all 12 `DurableAuthority` tables + mandatory closures + opt-in audit/vectors/45-probe, `HITL-3` queued erasure refusal, atomic `.import.part` staging), operator CLI `fathomdb export` / `fathomdb import`, `proptest` + fuzz targets, and lifecycle promotion of `dev/design/schema-management/*.md` to `ACTIVE`/`maintained`.

## Slice ladder

| Slice | Codename | Title | Depends on | Status |
| --- | --- | --- | --- | --- |
| 10 | `PREWORK-PREP` | `ADR #104`, release state, zero-behavior-change crate splits, `PR-07` supply-chain CI, cruft/link cleanup, and golden `0.8.32` Schema-39 fixture | Prework `0–9` | `LANDED` (`5b8e9d338`) |
| 20 | `SCHEMA40-MIGRATE` | Schema `40` ledger, fresh `auto_vacuum` bootstrap, `PR-06` `.lock` hardening, un-gated `MigrationChainRunner`, `HITL-1` SDK opt-in `migrate`, and Rust migration linter | 10 | `LANDED` (`e0b7a88e1`) |
| 30 | `LOGICAL-EXPORT-V2` | Streaming logical export & import `v2` container (`PR-01`, bounded RSS, mandatory closures, embed probe, `proptest`) | 20 | `LANDED` (`4945e462a`) |
| 40 | `DAY2-OPS` | Governed SDK hot backup (`PR-03` Phase A), online compaction (`PR-05`), and resumable/unbounded data-plane integrity (`PR-04`) | 20 | `NOT_STARTED` |
| 50 | `QUALIFICATION-MATRIX` | QEMU/KVM `dm-flakey` mid-migrate cut, packaged CLI wheel smoke (`SM-AC-14`), and Postgres exit / multi-DB combine recipes | 30, 40 | `NOT_STARTED` |
| 60 | `DOCS-AND-PUBLICATION` | Targeted `0.8.34` public docs lockstep, full-workspace qualification, and separately HITL-gated publication | 50 | `NOT_STARTED` |

## Next action

<!-- BEGIN GENERATED release-state:0.8.34:status-next-action -->**Commission Slice 40 (DAY2-OPS)** — Governed SDK hot backup (PR-03 Phase A), online compaction (PR-05), and resumable/unbounded data-plane integrity (PR-04). **Remaining ladder:** 40 → 50 → 60.<!-- END GENERATED release-state:0.8.34:status-next-action -->
