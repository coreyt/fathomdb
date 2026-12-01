---
title: FathomDB 0.8.34 Slice 30 Plan — Streaming Logical Export & Import (fathomdb.logical-export/v2, PR-01)
status: ACTIVE
target_release: 0.8.34
slice: 30
date: 2026-12-01
---

# Slice 30 Plan — Streaming Logical Export & Import (`fathomdb.logical-export/v2`, `PR-01`) (`ACTIVE`)

## 1. Goals & Non-Goals

### Goals

1. **Streaming `fathomdb.logical-export/v2` engine container (`PR-01`, `SM-REQ-11`, `SM-AC-12`, `SM-AC-13`):**
   - Implement `fathomdb-engine/src/logical_export_v2.rs` alongside the untouched internal `v1` single-JSON seam (`logical_export.rs`).
   - Bound streaming working RSS overhead to `<= 16 MiB` (eliminating `v1`'s full-table `Vec` buffering, `node_bodies: BTreeMap`, and `canonical_cursors: BTreeSet<u64>`, capping `manifest.json` at `<= 1 MiB` and single NDJSON lines at `<= 16 MiB`, and bounding SQLite `PRAGMA cache_size = -4096`).
   - Support both flat directory containers and zero-dependency streaming POSIX USTAR `.tar` archives (no new third-party crates in `Cargo.lock`).
   - Export `manifest.json` (format `"fathomdb.logical-export/v2"`, `SCHEMA_VERSION`, `ManifestEmbedderIdentityV2`, `physical_erasure_policy`, `dependency_generation`, `max_closure_sequence`, per-file SHA-256 checksums, `byte_len`, `row_count`) + streaming NDJSON files for all **12 explicitly named `DurableAuthority` tables** + `non_canonical_terminal_cursors` + **mandatory** `_fathomdb_dependency_closures` (never audit-gated) + opt-in `--include-audit` (`_fathomdb_actuation_receipts`, `_fathomdb_actuation_receipt_source_refs`).
   - Support opt-in `--include-vectors` (packed little-endian uncentered `vectors.f32.bin` + `vector_rows.ndjson` with `created_at` + `vector_spans.ndjson` + `embed_probe.ndjson` with 0 or 45 content-free `_fathomdb_embed_probe` rows; strictly never `embedding_bin` or `mean_vec`).
   - Preserve `operational_mutations.id` and `vector_rowid` span ordinals; fail closed on active physical erasure gates (`pending_physical_closures`, `physical_erasure::active`, non-terminal `_fathomdb_erasure_requests` including `phase = 'queued'` per `HITL-3`, and `erasure_pending_redaction` mutations) while **not** blocking healthy DBs whose FTS sanitation state is merely `"dirty"`.
   - Implement `fathomdb import` with strict non-overwrite target refusal (any existing inode at `<NEW_DB_PATH>`, any `-wal`/`-shm`/`-journal`/`.import.part*`, symlink `.lock`, or `dir`-mode parent collision), staged atomic `.import.part` creation (zero half-written targets or leaked `.lock` on failure), default `PRAGMA auto_vacuum = INCREMENTAL` (with `--auto-vacuum incremental|none`), default re-embedding (`projections_pending` accurately reflecting pending vector work), opt-in `--reuse-vectors` (exact `EmbedderIdentity` match, pinning `mean_vec` iff `identity_requires_mean_centering && vector_count >= 256`, recomputing `embedding_bin`, importing validated `_fathomdb_embed_probe` rows so open-time `TC-68` equivalence enforces parity), and fresh `_fathomdb_database_id`/`_fathomdb_read_context_key`/`_fathomdb_erasure_store` token invalidation.
2. **Public CLI surface (`fathomdb export` / `fathomdb import`):**
   - Add `src/rust/crates/fathomdb-cli/src/cli/export.rs` (wired in `cli/mod.rs`, `cli/args.rs`, and `lib.rs`) with pinned JSON schemas (verified by tests against `dev/interfaces/cli.md`) and exit codes `0`, `66` (`EXPORT_FAILURE`), `70` (`UNRECOVERABLE`), `71` (`LOCK_HELD`).
   - Keep `export`/`import` strictly behind `#[cfg(feature = "operator")]` on `fathomdb` facade (never exposed on default `fathomdb` / `fathomdb-sdk` / `fathomdb-mcp`; `governed-surface-pin.json` stays `58` ops / `97` members).
3. **Property & fuzz verification:**
   - Add `proptest` suites for `ManifestV2`/NDJSON/USTAR round-trip, truncation/tamper/path-traversal/prefix-traversal/forbidden-field refusal, and stateful SQLite round-trip; update `fuzz/fuzz_targets/{fuzz_wire_codecs,fuzz_export_and_open_recovery}.rs`.
4. **Lockstep governance, interface, and doc updates:**
   - Update `dev/tools/module-boundary-policy.txt`, `scripts/tests/slice65_managed_connection_owners.py`, `src/rust/crates/fathomdb-cli/src/lib.rs`, `dev/interfaces/{cli,wire,rust}.md`, `dev/design/recovery.md`, `dev/design/schema-management/{design,requirements-and-acceptance}.md` (`status: PROPOSED -> ACTIVE`), `dev/design/document-lifecycle.json`, and `dev/design/current-owner-authority.json` (listing existing Slice 20/30 witnesses; verified by `scripts/lint-design-status.sh` and `scripts/check-design-lifecycle.py`).

### Non-Goals

- Breaking or removing internal `fathomdb.logical-export/v1` (kept intact for `AC32-BACKUP-REBUILD-01..04`).
- Exposing `export` or `import` on the governed SDK surface (`fathomdb-sdk`, Python, TypeScript) or `fathomdb-mcp`.
- Postgres + `pgvector` exit and multi-DB combine recipes (authored and tested in Slice 50 on top of this CLI).

## 2. Dependencies & Sequencing

- **Depends on:** Slice 20 (`e0b7a88e1` + `56b304c20`: Schema 40, fresh `PRAGMA auto_vacuum = INCREMENTAL` bootstrap, hardened `.lock` `open_regular_file_nofollow`, un-gated `export_manifest.rs`, atomic bootstrap ledger row).
- **Parallelism note:** Core engine work (`logical_export_v2.rs`) is independent of Slice 40, but shared edits to `fathomdb-cli/src/cli/args.rs`, `fathomdb-cli/src/lib.rs`, `dev/tools/module-boundary-policy.txt`, `scripts/tests/slice65_managed_connection_owners.py`, `dev/interfaces/{cli,rust}.md`, and `dev/design/recovery.md` must be serialized cleanly.
- **Unblocks:** Slice 50 (Postgres exit / multi-DB combine recipes and full qualification).

## 3. Prerequisites & Lessons Carried Forward From Slice 20

1. **Zero `v1` RAM traps:** Neither `logical_export.rs:1171` (`node_bodies: BTreeMap`) nor `logical_export.rs:842` (`canonical_cursors: BTreeSet<u64>`) may be copied into `v2`; `v2` import queries `(body, properties)` and cursor ownership via prepared SQLite statements.
2. **Mandatory closures & non-blocking FTS `"dirty"` state:** `v2` exports `_fathomdb_dependency_closures` unconditionally so closure-ineligible rows can never resurrect, and uses `physical_erasure::active(tx)` rather than `physical_erasure::has_diagnostics(tx)` so normal written DBs with `"dirty"` FTS sanitation export cleanly.
3. **Zero new Cargo dependencies:** `tar` is not in `Cargo.lock`; implement a minimal, strict, zero-dependency streaming POSIX USTAR reader/writer inside `logical_export_v2.rs`.
4. **Slice 20 filesystem/lock discipline (baked into `design.md` § 3–§ 4):**
   - Check `wal_nonempty` (`len() > 0`, never `.exists()`) so quiescent DBs with 0-byte `-wal` in read-only directories open `immutable=1` cleanly using read-only `.lock` fallback.
   - Never restore `ShmSnapshot` without holding `.lock`; keep `PendingDatabaseLock` un-initialized until after atomic promotion (and clean up newly created `.lock` on any refusal or completion).
   - Normalize relative paths via `canonicalize(parent).join(file_name)` and `.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."))` so bare filenames (`"store.sqlite"`) and symlinked DBs cannot bypass collision checks.
   - Verify everything (manifest, SHA-256, `byte_len`, `PRAGMA wal_checkpoint(TRUNCATE)` `busy == 0` + 0-byte `-wal`, `PRAGMA integrity_check == "ok"`, `PRAGMA foreign_key_check`, `audit_schema_39_sqlite_master`, `BUILTIN_NON_VISIBILITY_TRIGGERS`, 64-hex visibility nonces) **before** atomically promoting staged output (`<out>.part` / `<NEW_DB_PATH>.import.part`) into place.
5. **Lockstep gate inventory (update in the same slice commit):**
   - `dev/tools/module-boundary-policy.txt` (`reported logical_export_v2`)
   - `scripts/tests/slice65_managed_connection_owners.py` (every `Connection::open_with_flags` in `logical_export_v2.rs`)
   - `dev/interfaces/rust.md` (exact `#[cfg(feature = "operator")]` type + function counts matching `fathomdb/src/lib.rs`, baseline `43` types + `9` functions)
   - `dev/interfaces/cli.md` (exact `export` / `import` flags, exit codes, and JSON schemas verified by CLI tests)

## 4. TDD Implementation & Adversarial Verification Plan

### 4.1 Happy-Path & Acceptance Tests (`SM-AC-12`, `SM-AC-13`)

1. **`SM-AC-12` (Directory & `.tar` round-trip):** Multi-scope store (`non_canonical_terminal_cursors`, completed `_fathomdb_dependency_closures`, `_fathomdb_vector_kinds`, sparse `operational_mutations.id`, `vector_rowid` spans, `vectors.f32.bin`, opt-in `--include-audit`) exported to both a directory and a `.tar` archive, imported into a fresh `auto_vacuum = INCREMENTAL` (`2`) DB and also `--auto-vacuum none` (`0`); assert:
   - 100% canonical, FTS5 search, property predicate, graph traversal, and projection-cursor equivalence;
   - `fathomdb-inspector` admission (both default re-embed import and `--reuse-vectors` import), `Engine::open`, `doctor check-integrity --full`, and `doctor data-plane-integrity` all pass;
   - `_fathomdb_schema_migrations` has the atomic `'bootstrap'` row, `_fathomdb_read_visibility_state` has 64-char lower-hex nonces and `coalescing = 0`, and zero `embedding_bin` / `mean_vec` appear in the archive;
   - pre-export `FrozenReadContextV1`, `PageCursor`, `fdbev1.`, and `fdbgev1.` tokens are rejected on the imported store;
   - streaming RSS peak delta `<= 16 MiB` measured on a multi-thousand-row store.
2. **`SM-AC-13` (Erasure & `--reuse-vectors`):**
   - `export` succeeds on a normal written DB whose FTS sanitation is `"dirty"` (no prior `recover --complete-erasures` needed);
   - `export` fails closed on active physical erasure gates (`pending_physical_closures`, `physical_erasure::active`, `executing`/`sanitizing`/`finalizing` requests, `erasure_pending_redaction`) **and** on `phase = 'queued'`;
   - completed physical erasure of `CANARY_ERASED_PII` exports cleanly with `0` raw-byte occurrences in the archive and imported DB;
   - `import --reuse-vectors` refuses mismatched `EmbedderIdentity` (via `expected_embedder`, probe-vs-manifest mismatch, and open-time `Engine::open`), sets `mean_vec IS NULL` when `vector_count < 256` and pins `mean_vec` when `identity_requires_mean_centering && vector_count >= 256` (both passing Inspector admission), and fails closed on tampered/mismatched 45-row `_fathomdb_embed_probe` at open time.
3. **`proptest` & fuzzing:** Property tests for `ManifestV2`/NDJSON/USTAR round-trip, truncation, bit-flip, unknown fields, and stateful SQLite round-trip; update `fuzz_wire_codecs` and `fuzz_export_and_open_recovery`.

### 4.2 Adversarial & Negative Test Matrix (Lessons From Slice 20)

- **Container security:** `.tar` path traversal (`../evil`, `/abs/path`, non-zero 155-byte USTAR `prefix`), `.tar` symlinks/hardlinks/directories/special typeflags, GNU base-256 sizes, duplicate `.tar` entries, trailing non-zero bytes after EOF, extra undeclared files in directory or `.tar`, `manifest.json` listed in `manifest.files`, missing declared file, 1-byte tamper in NDJSON or `vectors.f32.bin`, `byte_len`/`row_count` mismatch vs `manifest.json`, invalid UTF-8, truncated NDJSON line, unknown JSON field (`#[serde(deny_unknown_fields)]`), forbidden `embedding_bin`/`mean_vec` fields, `dim > LOGICAL_EXPORT_MAX_VECTOR_DIM` or `NaN`/`Inf` floats in `vectors.f32.bin`.
- **Filesystem, lock & sidecar hygiene:**
  - `.lock` symlink refusal on both `fathomdb export` and `fathomdb import` without touching symlink target;
  - live `Engine` lock contention returns exit `71` (`LOCK_HELD`) without mutating source DB or creating output;
  - non-empty `-journal` or malformed `-wal` refused on `export`;
  - quiescent DB with 0-byte `-wal` (or absent `-wal`) in a read-only (`0555`) directory exports cleanly via `immutable=1` without creating `-shm` or `.lock`;
  - `--out` already existing (any file, symlink, or directory, even empty) or colliding with canonical `<DB_PATH>`, `<DB_PATH>.parent()`, sidecars, or `.lock` fails closed;
  - `<NEW_DB_PATH>` already existing (regular file, symlink, directory, or 0-byte file + non-empty `-wal`) or `dir`-mode `canonical_new_db_parent == canonical_in` fails closed without mutating existing files;
  - mid-import failure (e.g., bad NDJSON row halfway through) leaves **zero** `<NEW_DB_PATH>`, **zero** `.import.part*`, and **zero** leaked `.lock`.
- **Schema & compatibility:** `export` refuses `< SCHEMA_VERSION` (e.g., golden `v39`) and `> SCHEMA_VERSION` (`41`) without mutating source DB; `v1` tests (`slice50_logical_export_and_rebuild`, `slice50_fuzz_regressions`) remain 100% green; `governed-surface-pin` stays `58 / 97`.

### 4.3 Proportional Verification Commands

- `cargo check --offline --workspace --all-targets`
- `cargo clippy -p fathomdb-schema -p fathomdb-engine -p fathomdb-sdk -p fathomdb -p fathomdb-cli -p fathomdb-mcp --all-targets -- -D warnings`
- `bash scripts/check-module-boundaries.sh`
- `python3 scripts/tests/slice65_managed_connection_owners.py src/rust/crates/fathomdb-engine/src`
- `python3 scripts/check-sdk-surface-parity.py && bash scripts/check-governed-surface-pin.sh`
- `bash scripts/check-release-smoke-sdk-compile.sh`
- `cargo test -p fathomdb-engine --features "operator test-hooks" --test slice50_logical_export_and_rebuild --test slice50_fuzz_regressions` + new `v2` engine & `proptest` tests
- `cargo test -p fathomdb-cli --test parser --test export_import_cli`
- `cargo test -p fathomdb-inspector`
- `./scripts/agent-lint-md.sh`
