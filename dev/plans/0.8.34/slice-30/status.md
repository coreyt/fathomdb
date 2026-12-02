<!-- status: COMPLETE -->
<!-- release: 0.8.34 -->
<!-- slice: 30 -->
<!-- slug: LOGICAL-EXPORT-V2 -->

# Slice 30 (`LOGICAL-EXPORT-V2`) Status

**Status:** COMPLETE — Independent adversarial plan/design review (`FIX-1` remediated) and adversarial code review `APPROVE` (0 BLOCKER, 0 MAJOR).

## Deliverables Landed

1. **Streaming `fathomdb.logical-export/v2` Engine Container (`PR-01`, `SM-REQ-11`, `SM-AC-12`, `SM-AC-13`):**
   - Implemented `src/rust/crates/fathomdb-engine/src/logical_export_v2.rs` alongside untouched internal `v1` (`logical_export.rs`).
   - Added zero-dependency streaming POSIX USTAR `.tar` writer/reader (`manifest.json` first, `<= 1 MiB`, 155-byte USTAR `prefix` zeroed/rejected, regular-file typeflags `'0'`/`'\0'` only, strict octal sizes `<= 8 GiB - 1`, `"ustar\0"`/`"00"` magic/version, verified 512-byte zero padding and 1024-byte EOF with zero trailing bytes) and flat directory container mode.
   - Bounded streaming RSS (`<= 16 MiB` delta, `LIMIT 1` keyset projection rebuild, `PRAGMA cache_size = -4096`, `64 KiB` buffers, `<= 16 MiB` NDJSON lines, zero `node_bodies` `BTreeMap` or `canonical_cursors` `BTreeSet`; falsified in an isolated subprocess measuring `VmHWM` over a `>= 40 MiB` store with `> 256` large-body rows).
   - Hardened lock/sidecar/staging/TOCTOU invariants: preflight refuses pre-existing `<out>.part`/`<out>.stage.d` without clobbering (`created_tar_part` tracking), validates `-shm`/`-wal`/`-journal` via `symlink_metadata` under the held lock (`ShmSnapshot` hardened with `open_regular_file_nofollow`), pins verified `Arc<File>` FDs from Pass 1 through Pass 2 via `PositionedSliceReader` (`read_at`/`seek_read`), validates all POSIX USTAR octal fields + non-NUL name padding + Pass-1 `embed_probe` count & `vector_dimension`, classifies SQLite constraint/data import errors as `MalformedArchive` (`exit 66`), and validates orphaned vector sidecars and `_fathomdb_embed_probe` blobs on export.
   - Export covers all 12 `DurableAuthority` tables + `non_canonical_terminal_cursors` + mandatory `_fathomdb_dependency_closures` (never audit-gated) + opt-in `--include-audit` + opt-in `--include-vectors` (packed uncentered `vectors.f32.bin`, `vector_rows.ndjson` with `created_at`, `vector_spans.ndjson`, and content-free `_fathomdb_embed_probe`; strictly omits `embedding_bin` and `mean_vec`).
   - Hardened lock/sidecar ordering: acquires `.lock` before inspecting `-journal`/`-wal` (read-only fallback only on `PermissionDenied`/`ReadOnlyFilesystem` when `!wal_nonempty`), fails closed on active physical erasure gates + `phase = 'queued'` (`HITL-3`) without blocking healthy `"dirty"` FTS stores, stages imports atomically via `<NEW_DB_PATH>.import.part` with `fathomdb_schema::migrate_with_options`, verifies `PRAGMA auto_vacuum`, `vector_spans::validate`, `wal_checkpoint(TRUNCATE)`, `PRAGMA foreign_key_check`, `PRAGMA integrity_check == "ok"`, `audit_schema_39_sqlite_master`, `BUILTIN_NON_VISIBILITY_TRIGGERS`, and 64-hex visibility nonces before rename, and initializes `.lock` only after rename succeeds (zero leaked `.lock` on failure; immediate offline `doctor data-plane-integrity` on success).
2. **Public Operator CLI & Facade Gate:**
   - Added `fathomdb export` and `fathomdb import` in `src/rust/crates/fathomdb-cli/src/cli/export.rs` (wired in `args.rs`, `mod.rs`, `lib.rs`) with exit codes `0`/`66`/`70`/`71` and pinned JSON schemas.
   - Kept `logical_export_v2` strictly behind `#[cfg(feature = "operator")]` on `fathomdb` (`51` types + `11` functions) with default-facade `compile_fail` doctest absence proofs (`governed-surface-pin.json` unchanged at `58` ops / `97` members).
3. **Tests, Property Suites & Fuzz Targets:**
   - Added `src/rust/crates/fathomdb-engine/tests/slice30_logical_export_v2.rs` (`SM-AC-12`, `SM-AC-13`, adversarial USTAR/filesystem/lock/read-only-dir/mid-import-cleanup matrix, `< 16 MiB` RSS bound, and `proptest` suites) and `src/rust/crates/fathomdb-cli/tests/export_import_cli.rs`.
   - Updated `fuzz/fuzz_targets/{fuzz_wire_codecs,fuzz_export_and_open_recovery}.rs`.
4. **Lockstep Governance, Interfaces & Lifecycle Promotion:**
   - Updated `dev/tools/module-boundary-policy.txt`, `scripts/tests/slice65_managed_connection_owners.py`, `dev/interfaces/{cli,wire,rust}.md`, and `dev/design/recovery.md`.
   - Promoted `dev/design/schema-management/{design,requirements-and-acceptance}.md` from `PROPOSED` to `ACTIVE` and `"class": "maintained"` in `dev/design/document-lifecycle.json` and `dev/design/current-owner-authority.json`.

## Verification Evidence

- `cargo check --offline --workspace --all-targets`: PASS
- `cargo clippy --offline -p fathomdb-schema -p fathomdb-engine -p fathomdb-sdk -p fathomdb -p fathomdb-cli -p fathomdb-mcp --all-targets -- -D warnings`: PASS (0 warnings)
- `bash scripts/check-module-boundaries.sh`: PASS (`157 modules, 31 governed, 128 reviewed configurations`)
- `python3 scripts/tests/slice65_managed_connection_owners.py src/rust/crates/fathomdb-engine/src`: PASS
- `python3 scripts/check-sdk-surface-parity.py && bash scripts/check-governed-surface-pin.sh`: PASS (`97 / 58`)
- `bash scripts/check-release-smoke-sdk-compile.sh`: PASS
- `cargo test --offline -p fathomdb-engine --features "operator test-hooks" --test slice50_logical_export_and_rebuild --test slice50_fuzz_regressions --test slice30_logical_export_v2`: PASS (`7 + 7 + 7 = 21` passed)
- `cargo test --offline -p fathomdb-cli --test parser --test export_import_cli`: PASS (`18 + 2 = 20` passed)
- `cargo test --offline -p fathomdb-inspector`: PASS (80/80 passed; isolated re-run of `substantial_real_queue_keeps_catalog_and_unrelated_page_usable_and_fresh` passed)
- `cargo test --offline -p fathomdb --doc`: PASS (10/10 passed)
- `./scripts/agent-lint-md.sh`: PASS
- Independent adversarial code review: `APPROVE` (0 BLOCKER, 0 MAJOR).
