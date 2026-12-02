<!-- status: COMPLETE -->
<!-- release: 0.8.34 -->
<!-- slice: 40 -->
<!-- slug: DAY2-OPS -->

# Slice 40 (`DAY2-OPS`) Status

**Status:** COMPLETE — Independent adversarial plan/design review (`APPROVE`, commit `85c0f67db`) and independent adversarial code review (`APPROVE`, 0 remaining BLOCKER/MAJOR/MINOR findings).

## Deliverables Landed

1. **Governed Hot Backup & Streaming Verify (`PR-03` Phase A, `HITL-5`):**
   - Implemented `Engine::backup(out_path) -> BackupReport` in `src/rust/crates/fathomdb-engine/src/day2_ops.rs` routed through `ReaderWorkerPool::vacuum_into` (`reader_pool.rs`, never holding the writer mutex, RAII `QueryOnlyRestoreGuard`, `internal_debt_probe` suppression, `sqlite_runtime_path` Windows normalization, non-UTF-8 path refusal).
   - Preflight `symlink_metadata` refusal on `out`, `.part`, `.sha256`, `.sha256.part`; randomized `.part.<hex>` staging with `created_staging` cleanup guard set before `VACUUM INTO`; streaming `64 KiB` SHA-256 digest + `immutable_uri` `PRAGMA integrity_check == "ok"` verification before non-overwriting `hard_link` + `remove_file` promotion and atomic `.sha256` sidecar write (concurrent same-target race safe).
   - Upgraded `Engine::safe_export` (`operator.rs`) to streaming `64 KiB` SHA-256 + atomic manifest write (eliminating full-DB `std::fs::read`).
   - Added CLI `fathomdb doctor verify-export <PATH> [--json]` (`immutable=1` `PRAGMA quick_check` via `/proc/self/fd/{fd}` on Linux with canonical + `FileFingerprint` fallback, bounded `.sha256`/`.manifest.json` reads, filename-token validation, symlink/non-regular refusal, exit codes `0`/`65`/`70`), activating `t_039b_safe_export_tampered_artifact_detected`.
   - Added Probe 6A (`slice40_probe_6a_hot_backup_snapshot_passes_inspector_preflight`) in `src/inspector/tests/integration/admission.rs`.
2. **Online Incremental Compaction (`PR-05`, `HITL-5`):**
   - Implemented `Engine::compact(max_pages) -> CompactReport` (`day2_ops.rs`) and CLI `fathomdb doctor compact [--max-pages N] [--json] <DB>` executing bounded `PRAGMA incremental_vacuum(N)` in `<= 256`-page chunks (summing per-chunk `pages_reclaimed`) + `PRAGMA wal_checkpoint(PASSIVE)`, never full live `VACUUM`, preserving `PRAGMA secure_delete = ON`, reporting `auto_vacuum_mode: "none"` with `pages_reclaimed: 0` on legacy `NONE` stores, and hardening `.lock` + all-sidecar symlink checks (`Drop for PendingDatabaseLock` ensures zero leaked `.lock` files on failure).
3. **Full 7-Layer Governed SDK Parity (`HITL-5`, pre-authorized `58 -> 60` ops, `97 -> 99` allowlist, `45 -> 47` Rust facade types):**
   - Exposed `backup` & `compact` + `BackupReport` & `CompactReport` across `fathomdb`, `fathomdb-sdk`, `fathomdb-py` + `src/python/fathomdb/` (including `_fathomdb.pyi`, `python_surface_additions.json`, `test_slice130_package_boundary.py`), and `fathomdb-napi` + `src/ts/`.
   - Confirmed `fathomdb-mcp` excludes `backup` and `compact` (`slice50_fuzz_regressions.rs`).
   - Updated conformance, pins, docs, and parity tests in lockstep (`governed-operation-parity.json`, `governed-surface-allowlist.json`, `scripts/governed-surface-pin.json`, `docs/generated/sdk-operation-map.md`, `dev/interfaces/{contracts/erasure-maintenance,cli,rust,rust-sdk,python,typescript}.md`, `dev/design/recovery.md`, `scripts/tests/*`, `src/ts/tests/{sdk-surface-parity,slice40-day2-ops}.test.ts`, `src/python/tests/test_slice40_day2_ops.py`).
4. **Resumable & Unbounded `data-plane-integrity` + `check-integrity` Oracle (`PR-04`):**
   - Decomposed all 5 checks into strictly byte-bounded `LIMIT 1` streaming scans in `src/rust/crates/fathomdb-engine/src/data_plane_integrity/streaming.rs` (eliminating full-DB `BTreeMap` materialization; O(N) monotonic `hint_rowid` merges for body FTS and `property_search_index`; `max_cursor` persisted across `--resume` via `CursorPosition.li2` to detect non-adjacent duplicates; `dense_authority_enabled` + `RetentionPurpose::Dense` gating).
   - Implemented opaque HMAC-authenticated `DataPlaneIntegrityCursorV1` (`data_plane_integrity_cursor.rs`, fail-closed auth material, real `projection_cursor` + `_fathomdb_projection_registry` digest, `proptest` round-trip/truncation/bit-flip/drift coverage) and offline `--unbounded` mode (hardened `.lock` + all-sidecar symlink checks + subprocess `VmHWM <= 16 MiB` delta on a `>= 40 MiB` store).
   - Removed dead `--quick`/`--round-trip` flags from `doctor check-integrity`, added real `canonical_nodes` leaf-page corruption test asserting exit `65` (`E_CORRUPT_INTEGRITY_CHECK`), and retired all 7 `#[ignore]` placeholders in `fathomdb-cli/tests/recovery_cli.rs`.

## Verification Evidence

- `cargo fmt --all -- --check`: PASS
- `cargo check --offline --workspace --all-targets`: PASS
- `cargo clippy --offline -p fathomdb-schema -p fathomdb-engine -p fathomdb-sdk -p fathomdb -p fathomdb-cli -p fathomdb-mcp -p fathomdb-inspector --all-targets -- -D warnings`: PASS (0 warnings)
- `bash scripts/check-module-boundaries.sh`: PASS (`161 modules, 31 governed, 128 reviewed configurations`)
- `python3 scripts/tests/slice65_managed_connection_owners.py src/rust/crates/fathomdb-engine/src`: PASS
- `bash scripts/check-low-core-concurrency.sh`: PASS (3/3 iterations, 2 targets, cpus=0,1)
- `python3 scripts/generate-public-docs.py --check && python3 scripts/check-sdk-surface-parity.py && bash scripts/check-governed-surface-pin.sh`: PASS (`99 allowlist / 60 live ops`)
- `bash scripts/check-release-smoke-sdk-compile.sh`: PASS
- `cargo test --offline -p fathomdb-engine --features "operator test-hooks"` (`data_plane_integrity_cursor` proptest 1/1, `slice40_day2_ops` 5/5, `op_hooks_suite` `slice55_data_plane_integrity` 68/68, `operator_only` 11/11): PASS
- `cargo test --offline -p fathomdb --test governed_surface --test reexports && cargo test --offline -p fathomdb --doc && cargo test --offline -p fathomdb-sdk --test surface && cargo test --offline -p fathomdb-mcp --test slice50_fuzz_regressions`: PASS (`3 + 2 + 10 + 22 + 2 = 39` passed)
- `cargo test --offline -p fathomdb-cli` (`recovery_cli` 23/23 0 ignored, `slice40_day2_cli` 7/7, `slice55_data_plane_integrity_cli` 3/3, `slice55_composed_recovery` 6/6, `parser` 20/20, `operator_cli` 28/28): PASS
- `cargo test --offline -p fathomdb-inspector -- --test-threads=4`: PASS (`98` passed, 0 failed, including `slice40_probe_6a_hot_backup_snapshot_passes_inspector_preflight`)
- Python owned `.venv` wheel (`bash scripts/setup-python-owned.sh --build`) + `pytest` (`test_slice40_day2_ops.py`, `test_slice130_package_boundary.py`, `test_sdk_surface_parity_oracle.py`, `test_surface.py`, `test_native_stub_surface.py`: 31/31 passed) + `ruff` + `pyright` (0 errors): PASS
- TypeScript surface: `node --check` (`src/ts/src/core.ts`, `src/ts/src/index.ts`, `src/ts/tests/slice40-day2-ops.test.ts`), `fathomdb-napi` Cargo compile, and `scripts/check-sdk-surface-parity.py`: PASS (`tsc --noEmit` / `npm run build` / `npm test` remain deferred pending `src/ts/node_modules` provisioning in this worktree)
- `./scripts/agent-lint-md.sh`: PASS
- Independent adversarial code review: `APPROVE` (0 findings).
