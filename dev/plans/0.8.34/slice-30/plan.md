---
title: FathomDB 0.8.34 Slice 30 Plan — Streaming Logical Export & Import (fathomdb.logical-export/v2, PR-01)
status: DRAFT
target_release: 0.8.34
slice: 30
date: 2026-11-30
---

# Slice 30 Plan — Streaming Logical Export & Import (`fathomdb.logical-export/v2`, `PR-01`) (`DRAFT`)

## 1. Goals & Non-Goals

### Goals

1. **Streaming `fathomdb.logical-export/v2` engine container (`PR-01`, `SM-REQ-11`, `SM-AC-12`, `SM-AC-13`):**
   - Implement `fathomdb-engine/src/logical_export_v2.rs` alongside the untouched internal `v1` single-JSON seam (`logical_export.rs`).
   - Bound streaming working RSS overhead to `<= 16 MiB` (eliminating `v1`'s full-table `Vec` buffering and `node_bodies: BTreeMap` cache).
   - Export `manifest.json` (format `"fathomdb.logical-export/v2"`, `SCHEMA_VERSION`, `EmbedderIdentity`, `physical_erasure_policy`, `dependency_generation`, per-file SHA-256 checksums, record counts) + streaming NDJSON files for all 12 `DurableAuthority` tables + `non_canonical_terminal_cursors` + `_fathomdb_vector_kinds` + **mandatory** completed `_fathomdb_dependency_closures` + opt-in `--include-audit` (`_fathomdb_actuation_receipts`, `_fathomdb_actuation_receipt_source_refs`).
   - Support opt-in `--include-vectors` (packed uncentered `vectors.f32.bin` + `vector_spans.ndjson` + 45 content-free `_fathomdb_embed_probe` rows; never `embedding_bin` or `mean_vec`).
   - Preserve `operational_mutations.id` and `vector_rowid` span ordinals; fail closed on any in-progress (or `queued`, preventing erasure-intent leakage) physical erasure obligation.
   - Implement `fathomdb import` with non-overwrite target refusal, hardened `.lock`, default `PRAGMA auto_vacuum = INCREMENTAL` (with `--auto-vacuum incremental|none`), default re-embedding, opt-in `--reuse-vectors` (exact `EmbedderIdentity` match, pinning `mean_vec` iff `identity_requires_mean_centering && vector_count >= 256`, recomputing `embedding_bin`, verifying open-time 45-probe equivalence), and fresh `_fathomdb_database_id`/`_fathomdb_read_context_key` token invalidation.
2. **Public CLI surface (`fathomdb export` / `fathomdb import`):**
   - Add `cli/export.rs` with exit codes `0`, `66` (`EXPORT_FAILURE`), `70` (`UNRECOVERABLE`), `71` (`LOCK_HELD`).
3. **Property & fuzz verification:**
   - Add `proptest` suites for `ManifestV2`/NDJSON round-trip, truncation/tamper/forbidden-field refusal, and stateful SQLite round-trip; update `fuzz/fuzz_targets/{fuzz_wire_codecs,fuzz_export_and_open_recovery}.rs`.
4. **Interface & doc updates:**
   - Update `dev/interfaces/{cli,wire}.md`, `dev/design/recovery.md`, `dev/design/schema-management/design.md` (flipping to `ACTIVE` once Slice 20+30 witnesses land).

### Non-Goals

- Breaking or removing internal `fathomdb.logical-export/v1` (kept intact for `AC32-BACKUP-REBUILD-01..04`).
- Postgres + `pgvector` exit and multi-DB combine recipes (authored and tested in Slice 50 on top of this CLI).

## 2. Dependencies & Sequencing

- **Depends on:** Slice 20 (Schema 40, fresh `PRAGMA auto_vacuum = INCREMENTAL` bootstrap, hardened `.lock`, `export_manifest.rs` generalization).
- **Parallelism note:** Core engine work (`logical_export_v2.rs`) is independent of Slice 40, but shared edits to `fathomdb-cli/src/cli/args.rs`, `fathomdb-cli/src/lib.rs`, `dev/tools/module-boundary-policy.txt`, `dev/interfaces/cli.md`, and `dev/design/recovery.md` must be serialized/merged cleanly.
- **Unblocks:** Slice 50 (Postgres exit / multi-DB combine recipes and full qualification).

## 3. Prerequisites Discovered in Prework

- `logical_export.rs:1171` (`node_bodies: BTreeMap`) must NOT be copied into `v2`; `v2` import must look up `(body, properties)` by `write_cursor` via prepared SQL query during projection rebuild.
- `logical_export.rs:830-836` gated `_fathomdb_dependency_closures` behind `include_audit`; `v2` MUST export completed closures unconditionally so closure-ineligible rows can never resurrect.
- Register `logical_export_v2` in `dev/tools/module-boundary-policy.txt`.

## 4. TDD Implementation & Proportional Verification Plan

1. **RED tests first:**
   - `SM-AC-12`: Multi-scope store round-trip (`non_canonical_terminal_cursors`, completed closures, `_fathomdb_vector_kinds`, sparse `operational_mutations.id`, `vector_rowid` spans, `vectors.f32.bin`) into fresh `auto_vacuum = INCREMENTAL` DB; assert zero `embedding_bin`/`mean_vec` in archive, non-overwrite refusal, old `FrozenReadContextV1`/`PageCursor` rejection, and `<= 16 MiB` streaming RSS overhead.
   - `SM-AC-13`: Fail-closed export on pending erasure; `--reuse-vectors` mismatch refusal, `mean_vec` `NULL` at `< 256` and pinned at `>= 256` (passing Inspector admission), and 45-probe mismatch refusal.
   - `proptest` codec round-trip + truncation/tamper/forbidden-field rejection.
2. **GREEN + proportional verification:**
   - `cargo check --workspace --all-targets --all-features`
   - `bash scripts/check-module-boundaries.sh`
   - `cargo test -p fathomdb-engine --test slice50_logical_export_and_rebuild --test slice50_fuzz_regressions`
   - `cargo test -p fathomdb-cli --test parser` + new `export_import_cli` integration tests
   - `cargo test -p fathomdb-inspector`
