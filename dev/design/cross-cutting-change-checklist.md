---
status: ACTIVE
---

# Cross-Cutting Change Checklist

Operational checklist for changes that span multiple crates, language bindings,
conformance manifests, or repository gates. Pair this with the subsystem owner
map in [`README.md`](README.md), the capability contracts in
[`../interfaces/README.md`](../interfaces/README.md), and the governing
decisions in [`../adr/ADR-0.6.0-decision-index.md`](../adr/ADR-0.6.0-decision-index.md).

## Shared interface contracts (`dev/interfaces/contracts/`)

Every shared cross-language contract lives under `dev/interfaces/contracts/`
(each `<= 51,200 B`), paired with thin language deltas in
`dev/interfaces/{rust,rust-sdk,python,typescript}.md`:

| Capability | Shared contract | Protocol / language companion |
| --- | --- | --- |
| Open, config, scope, sync, CUDA | [`../interfaces/contracts/open-config.md`](../interfaces/contracts/open-config.md) | `dev/interfaces/{rust,rust-sdk,python,typescript,cli}.md` |
| Write, bulk, actuate, deps | [`../interfaces/contracts/write-actuate.md`](../interfaces/contracts/write-actuate.md) | `dev/interfaces/{rust,rust-sdk,python,typescript,mcp-tools}.md` |
| Projections & readiness | [`../interfaces/contracts/projections.md`](../interfaces/contracts/projections.md) | `dev/interfaces/{rust,rust-sdk,python,typescript}.md` |
| Search, filters, `read.*`, hints | [`../interfaces/contracts/search-filter.md`](../interfaces/contracts/search-filter.md) | `dev/interfaces/{rust,rust-sdk,python,typescript,mcp-tools}.md` |
| Graph, frozen reads, evidence | [`../interfaces/contracts/graph-evidence.md`](../interfaces/contracts/graph-evidence.md) | `dev/interfaces/{wire,rust-sdk,python,typescript,mcp-tools}.md` |
| Purge, erasure, maintenance | [`../interfaces/contracts/erasure-maintenance.md`](../interfaces/contracts/erasure-maintenance.md) | `dev/interfaces/{cli,rust-sdk,python,typescript}.md` |
| Shared error taxonomy (`49`) | [`../interfaces/contracts/errors.md`](../interfaces/contracts/errors.md) | `dev/design/errors.md`, `dev/interfaces/{cli,mcp}.md` |

## 1. Schema and table additions (`TABLE_MANIFEST` & `ExportClass`)

Whenever adding, renaming, or retiring a SQLite table, virtual table, trigger,
or schema version:

1. Update the schema DDL, `SCHEMA_VERSION` (`40`), `MIGRATIONS`,
   `UPGRADE_STEPS`, `FTS5_VIRTUAL_TABLES`, `BUILTIN_NON_VISIBILITY_TRIGGERS`,
   and single-source `TABLE_MANIFEST` (`36` tables: `31` regular + `5` virtual; `20`
   visibility-trigger tables / `60` triggers) in
   `src/rust/crates/fathomdb-schema/src/lib.rs` and
   `src/rust/crates/fathomdb-schema/src/schema/{manifest,migrations,triggers}.rs`
   (additive-only when staying on
   the same schema version; never write `INSERT...SELECT` data migrations in
   managed-vec releases — enforced by `scripts/agent-lint-migrations.sh`). Keep
   `src/rust/crates/fathomdb-schema/tests/step39_scope_schema.rs`,
   `src/rust/crates/fathomdb-schema/README.md`, and `dev/design/migrations.md`
   synchronized.
2. Keep `ExportClass` (`src/rust/crates/fathomdb-engine/src/export_manifest.rs`,
   which inherits the table inventory directly from `fathomdb_schema::TABLE_MANIFEST`),
   `src/rust/crates/fathomdb-engine/src/projection_registry.rs`, and internal
   `fathomdb.logical-export/v1` (`src/rust/crates/fathomdb-engine/src/logical_export.rs`,
   strictly gated behind `#[cfg(any(test, feature = "test-hooks", feature = "operator"))]`)
   synchronized so erasure completeness, logical export/restore
   (`src/rust/crates/fathomdb-engine/tests/slice50_logical_export_and_rebuild.rs`),
   and `sqlite_master` audit tests
   (`src/rust/crates/fathomdb-engine/tests/op_hooks_suite/slice38_erasure_and_audit.rs`) cover
   every object with zero uncategorized tables.
3. Keep Schema 40 / `ADR #103` & `ADR #104` visibility, CLI migration, and Inspector
   admission touchpoints synchronized across crates:
   - `_fathomdb_scope_visibility_watermarks` (`WITHOUT ROWID`) and
     `_fathomdb_read_visibility_state.{global_struct_gen, global_struct_nonce}`;
   - the 20-table / 60-trigger classification (`8` scope-bearing, `5`
     row-owned, `7` global metadata);
   - `VisibilityCoalescingGuard` / `VisibilityDelta`
     (`canonical_batch_has_no_custom_triggers` vs.
     `projection_batch_has_no_custom_triggers`);
   - `ReadSurface` and `validate_on_open` in
     `src/rust/crates/fathomdb-engine/src/frozen_read.rs`;
   - `projection_generation.rs::bootstrap_is_fresh`;
   - `src/rust/crates/fathomdb-cli/src/cli/{migrate,doctor}.rs` (`migrate` and `doctor`);
   - `src/inspector/src/admission.rs` and
     `src/inspector/tests/integration/{admission,scope}.rs`.
4. Update `dev/interfaces/wire.md` and `docs/compatibility/index.md` if the
   format boundary or migration note changes.
5. Keep `scripts/check-public-doc-truth.py` `RELEASE_SCHEMAS` untouched until
   the target release locks its `SCHEMA_VERSION` and publication truth flips.

## 2. Governed SDK operation parity, surface pins & 7-layer errors

Whenever adding, renaming, or changing a governed SDK operation, option, or
error type across Rust, Python, and TypeScript:

1. **Core, facade & three SDK implementations in lockstep:**
   - Core & facade: `src/rust/crates/fathomdb-engine/`, `src/rust/crates/fathomdb/src/lib.rs`,
     and facade pins `src/rust/crates/fathomdb/tests/{governed_surface.rs,reexports.rs,no_recovery_surface.rs}`
     (`GOVERNED_SURFACE_ALLOWLIST` `47` types).
   - Rust SDK: `src/rust/crates/fathomdb-sdk/` and compile-time surface pin
     `src/rust/crates/fathomdb-sdk/tests/surface.rs` (`SHARED_ERROR_CLASSES: [&str; 49]`).
   - Python SDK: `src/rust/crates/fathomdb-py/`, `src/python/fathomdb/`,
     `src/python/fathomdb/_fathomdb.pyi`, `src/python/tests/python_surface_additions.json`
     (`native_stub_sha256`), and boundary/parity tests
     `src/python/tests/{test_slice130_package_boundary.py,test_sdk_surface_parity_oracle.py,test_surface.py}`.
   - TypeScript SDK: `src/rust/crates/fathomdb-napi/`, `src/ts/src/`, and parity
     tests `src/ts/tests/sdk-surface-parity.test.ts` (`ENGINE_NON_COMMAND`,
     `PACKAGE_NON_COMMAND`, `60/60` assertion) and `src/ts/tests/surface.test.ts`.
   - Include `EngineConfig` knobs (`scope_policy`/`scopePolicy`,
     `sync_mode`/`syncMode`, etc.) and `fathomdb-mcp` store config parity
     (`SC-03`/`SC-05`/`SC-06`/`SC-10`).
2. **Conformance manifests & HITL surface pin:**
   - Update `src/conformance/governed-operation-parity.json` and
     `src/conformance/governed-surface-allowlist.json`.
   - Only update `scripts/governed-surface-pin.json` after explicit HITL
     pre-authorization for the exact surface delta (`60` live governed ops / `99`
     allowlist members, `runtime_controls = 2`, `49` shared error classes = `1`
     base + `48` leaf; `core = 5` and `recovery_denylist = 5` stay invariant).
   - Sync scripted parity exclusions and pin recurrence tests when surface sets
     change: `scripts/check-sdk-surface-parity.py` (`RUST_NON_COMMAND`,
     `RUST_QUALIFICATION_DIAGNOSTICS`, `RUST_ENGINE_TRAITS`,
     `RUST_NAMESPACE_FILES`), `scripts/tests/test_check_governed_surface_pin.sh`
     (`99`/`5`/`5`/`2`), and `scripts/tests/test_check_sdk_surface_parity.py`
     (`99`/`60`).
3. **Full 7-layer typed error taxonomy chain (whenever adding/changing an error):**
   1. `dev/design/errors.md` (`49` classes = `1` base + `48` leaf)
   2. `src/rust/crates/fathomdb-engine/src/errors.rs` + `src/rust/crates/fathomdb-engine/tests/default_core/error_taxonomy.rs`
   3. `src/rust/crates/fathomdb-sdk/src/error.rs` (`ErrorKind`) + `src/rust/crates/fathomdb-sdk/tests/surface.rs`
   4. `src/rust/crates/fathomdb-py/src/errors.rs` + `src/python/fathomdb/{errors.py,__init__.py}`
   5. `src/rust/crates/fathomdb-napi/src/errors.rs` + `src/ts/src/{errors.ts,index.ts}`
   6. `src/rust/crates/fathomdb-cli/src/lib.rs` and `src/rust/crates/fathomdb-cli/src/cli/output.rs` (`dev/interfaces/cli.md`)
   7. `src/rust/crates/fathomdb-mcp/src/error.rs` (`dev/interfaces/mcp.md`)
   - Update `dev/interfaces/contracts/errors.md` and `docs/reference/errors.md`.
4. **Interface & public docs:**
   - Update the matching shared contract in `dev/interfaces/contracts/*.md`,
     any affected language delta in `dev/interfaces/{rust,rust-sdk,python,typescript}.md`,
     `docs/reference/{rust-sdk,rust-api,python-api,typescript-api,errors}.md`,
     and regenerate `docs/generated/sdk-operation-map.md` via
     `python3 scripts/generate-public-docs.py --write`.
5. **Verify:** Run `python3 scripts/check-sdk-surface-parity.py`,
   `bash scripts/check-governed-surface-pin.sh`, and
   `python3 scripts/generate-public-docs.py --check`.

## 3. `fathomdb-mcp` configuration, tools, and packaging

Whenever modifying MCP configuration, startup validation, tool contracts, or
distribution posture:

1. Update `src/rust/crates/fathomdb-mcp/src/config.rs`,
   `src/rust/crates/fathomdb-mcp/src/error.rs`, and the runtime tool handlers
   with fail-fast startup conflict validation (`SC-01`–`SC-10`) before opening
   engines or serving `tools/list`.
2. Keep `dev/interfaces/mcp.md` (launch, config, `SC-01`–`SC-10`, continuations,
   errors, embedded `Adapter` API) and `dev/interfaces/mcp-tools.md` (envelope,
   compact grammar, field census in `tests/field_census.rs`, hints, `7` read +
   `2` write tools) synchronized, with zero recovery-denylist or bulk escape
   hatches exposed.
3. Keep `src/rust/crates/fathomdb-mcp/Cargo.toml`, its `LICENSE` copy (required
   by `scripts/check-license-consistency.sh` since `publish = true`), and
   `AGENTS.md` / public docs aligned with actual publish posture.

## 4. Module-boundary splits and test relocations

Whenever splitting a module inside `fathomdb-engine` (or relocating `*_tests.rs`
files) or adding/removing cross-module edges:

1. Update module declarations in `src/rust/crates/fathomdb-engine/src/lib.rs`.
2. Register every moved, added, or split module and allowed edge in
   `dev/tools/module-boundary-policy.txt` (and check
   `dev/tools/module-boundary-gate/src/config.rs` if gate structural rules
   change).
3. Run `bash scripts/check-module-boundaries.sh` and
   `bash scripts/tests/test_module_boundary_gate.sh`.

## 5. Release smoke and published-surface verification

Whenever changing public `fathomdb-sdk` APIs, package versions, platform
support matrices, or native artifact glibc floors:

1. Keep `scripts/release/smoke/registry-sdk.rs` compiling against the current
   `fathomdb-sdk` surface and verify with
   `bash scripts/check-release-smoke-sdk-compile.sh`.
2. Keep `docs/compatibility/index.md` `Measured glibc floor (<family>): X.Y`
   lines synchronized with `scripts/release/glibc-floor-contract.sh` and verify
   with `bash scripts/check-glibc-floor-doc-truth.sh`.
3. Verify `python3 scripts/check-public-doc-truth.py` and
   `bash scripts/tests/test_public_doc_truth.sh`.

## 6. Generated public docs and design-doc lifecycle

Whenever changing workspace manifests, governed parity files, typed developer
scripts, `AGENTS.md`, `dev/interfaces/**/*.md`, or `dev/design/**/*.md`:

1. Regenerate tracked generated pages with a Python `>= 3.11` interpreter:
   `python3 scripts/generate-public-docs.py --write`, then confirm
   `python3 scripts/generate-public-docs.py --check`.
2. When adding, moving, or reclassifying any file under `dev/design/`, update
   both `dev/design/document-lifecycle.json` and
   `dev/design/current-owner-authority.json` in lockstep, use governed
   uppercase YAML frontmatter `status: ACTIVE` for new maintained docs, and
   verify `python3 scripts/check-design-lifecycle.py`,
   `bash scripts/lint-design-status.sh`, and
   `python3 scripts/check-architecture-authority.py`.
3. Keep every `dev/interfaces/**/*.md` file `<= 51,200 B` (`50 KiB`) with YAML
   `status:` frontmatter (monitored with advisory loud warnings by
   `bash scripts/check-dev-hygiene.sh`).
4. When editing `AGENTS.md`, keep it `<= 300` lines and verify every cited path
   resolves via `python3 scripts/check-agents-md-paths.py --root .`.

## 7. Standalone `fuzz/` workspace and durability harnesses (`ADR #101`)

Whenever adding or updating fuzz targets or block-level durability harnesses:

1. Keep all `libfuzzer-sys` and `arbitrary` dependencies strictly inside the
   standalone `fuzz/` workspace (`exclude = ["fuzz"]` in root `Cargo.toml`,
   `publish = false`, `tier = "dev-tooling"` in `scripts/sbom-survey/tiers.toml`),
   leaving root `rust-toolchain.toml` unchanged at `1.95.0` and shipping crate
   dependency graphs free of fuzz crates
   (`ac32_fuzz_01_shipping_crates_have_zero_fuzz_dependencies`).
2. Commit every confirmed fuzz defect or edge regression as a deterministic
   stable `#[test]` (`slice50_fuzz_regressions.rs`) runnable under stable
   `cargo test` with zero fuzz linkage.
3. Keep QEMU/KVM `dm-flakey` workloads (`fathomdb-dmflakey-harness`) confined to
   the `eval-only` `fathomdb-tc5-benchmark` crate and keep VM images/results
   staged outside the git checkout (`scripts/run-dmflakey-campaign.sh`, zero
   host `sudo`).
