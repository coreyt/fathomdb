---
title: FathomDB 0.8.34 Slice 10 Design — Governance ADRs, Hotspot Splits & PR-07 Supply-Chain CI
status: DRAFT
target_release: 0.8.34
slice: 10
date: 2026-11-30
---

# Slice 10 Design — Governance ADRs, Hotspot Splits & `PR-07` Supply-Chain CI (`DRAFT` — FIX-1)

## 1. Architecture & Module Layout (Zero-Behavior-Change Splits)

### 1.1 `fathomdb-schema` Split (`src/rust/crates/fathomdb-schema/src/`)

- **`lib.rs`:** Retains literal `pub const SCHEMA_VERSION: u32 = 39;` (pinned by `check-public-doc-truth.py`, `src/inspector/build.rs`, `local-release.py`), `mod schema;`, and crate-level `pub use` re-exports so downstream callers see zero API change.
- **`schema/mod.rs`:** Submodule wiring and re-exports.
- **`schema/manifest.rs`:** `TableExportClass`, `TableManifestEntry`, `TABLE_MANIFEST`, `BUILTIN_NON_VISIBILITY_TRIGGERS`, `manifest_entry()`.
- **`schema/triggers.rs`:** `visibility_coalescing_trigger_sql!`, visibility trigger constants and generation helpers.
- **`schema/migrations.rs`:** `Migration`, `STEP_38_SQL`, `STEP_39_SQL`, `MIGRATIONS`, `migrate`, `migrate_with_event_sink`, and linter helpers (ready for `StepMetadata` / `UPGRADE_STEPS` in Slice 20).
- **Lockstep conformance updates:** Update `SCH` in `scripts/check-c1-conformance.sh` to single-file `src/rust/crates/fathomdb-schema/src/schema/migrations.rs` AND update all 10 fixture arms in `scripts/tests/test_check_c1_conformance.sh` (`lines 715, 729, 768, 784, 1013, 1043, 1265, 1400, 1428, 2088`) to match.

### 1.2 `fathomdb-cli` Split (`src/rust/crates/fathomdb-cli/src/`)

- **`lib.rs`:** Retains `pub fn run(cli: Cli) -> i32` (`src/main.rs:3`), `exit_code` constants, `mod cli;`, and crate-root `pub use` re-exports.
- **`cli/mod.rs`:** Submodule wiring and command dispatch.
- **`cli/args.rs`:** Clap `Cli`, `Command`, `DoctorCommand`, `RecoverCommand`, `MigrateArgs` (no premature `ExportArgs`/`ImportArgs` stubs before Slice 30).
- **`cli/doctor.rs`:** Core DB doctor commands (`check-integrity`, `data-plane-integrity`, `safe-export`, `recompute-mean`, `dump-schema`, etc.).
- **`cli/doctor_gpu.rs`:** GPU/CUDA/platform diagnostics (`985–2029` lines extracted so `doctor.rs` stays concise).
- **`cli/recover.rs`:** `recover` subcommand handlers.
- **`cli/migrate.rs`:** `migrate` subcommand handler (ready for `MigrationChainRunner` + `--plan`/`--restore` in Slice 20).
- **`cli/output.rs`:** Deterministic JSON/text serializers (`2030–2657`).

### 1.3 `fathomdb-engine` Root Thinning (`src/rust/crates/fathomdb-engine/src/`)

- **`lib.rs`:** Retains `mod` declarations, `pub use` facade re-exports, **`pub struct Engine`** (required by `module-boundary-gate/src/main.rs:490-503`), core handle delegation, verbatim `mod tests {` containing **`fn wal_attribution_*`** + coupled runtime helpers (`1516–3403`, required by `.github/workflows/ci.yml:954-1060` + `windows_wal_attribution_ci_job.py`), and verbatim single `#[cfg(test)]\nmod unit_tests;` (`windows_wal_attribution_ci_job.py:1677,1790`).
- **Extracted unit-test submodules (`src/unit_tests/`):** Move non-`wal_attribution_*` unit tests (~1,300 lines) into focused submodules under existing `src/unit_tests/` (via `unit_tests/mod.rs`), preserving crate-private access AND `slice65_managed_connection_owners.py:100-106` exemption (`rel.startswith("unit_tests/")`). Register each submodule as `reported unit_tests::<mod>` in `dev/tools/module-boundary-policy.txt` and relocate `unparsed-macro root::tests` for `proptest!` (`lib.rs:4076`) to `unit_tests::<mod>`.
- **Config ceiling guard:** Add zero new `configuration-feature` or `configuration-case` entries to `module-boundary-policy.txt` (`16/16` cap in `config.rs:90`).

## 2. Unified Partial-Supersession ADR (`ADR-0.8.34-*`, `#104`)

- **File:** `dev/adr/ADR-0.8.34-standing-migration-and-day2-maintenance.md` (indexed as `#104` in `ADR-0.6.0-decision-index.md`).
- **Explicit `supersedes_in_part` targets:**
  1. `ADR-0.8.26-breaking-v1-contract-and-fresh-database-boundary.md` (`#53`): Supersedes only the fresh-database-only / no-migration clause for explicit offline `fathomdb migrate` AND opt-in SDK `Engine.open(..., migrate=True, migrate_backup_dir=...)` (`HITL-1`, requiring explicit `migrate_backup_dir` fail-closed; `>= 37 -> current`, `N-2` post-`1.0`); preserves `CurrentOnly` default runtime `Engine::open`, `CurrentOnly` `fathomdb-mcp`, `< 37` refusal, and no-parallel-V1/V2 API governance.
  2. `ADR-0.8.31-cli-pypi-wheel-and-37-to-38-upgrade.md` (`#76`): Generalizes Decision 2 from ad-hoc `37 -> 38` to declarative `StepMetadata`/`MigrationChainRunner`, upgrades public logical export planning placeholder from `v1` to streaming `fathomdb.logical-export/v2`, records `HITL-3` (`migrate` preserves unadmitted `phase = 'queued'` erasure requests while `fathomdb export` fails closed on `queued`), and retains Decision 1 lockstep `fathomdb-cli` PyPI wheel.
  3. `ADR-0.8.26-cli-derived-maintenance-boundary.md` (`#55`): Authorizes `fathomdb doctor compact` as a bounded, non-lossy freelist reclamation command alongside `recompute-mean` while preserving `recover --accept-data-loss` boundaries and SDK `recovery_denylist`, and records `HITL-5` governed SDK exposure of `Engine::backup` and `Engine::compact` (`58 -> 60` ops).

## 3. `PR-07` Supply-Chain Audit & Dependabot Design

- **`deny.toml`:**
  - `[sources]`: `unknown-registry = "deny"`, `unknown-git = "warn"` (documented until `Cargo.toml` local `file://` fork URIs migrate directly to HTTPS, as `cargo-deny 0.22` does not match hostless `git+file:///` lockfile URLs; `scripts/check-pinned-override-rot.sh` continues to strictly validate exact fork URLs/revs), `allow-git = ["https://github.com/coreyt/cudarc.git", "https://github.com/coreyt/candle-fathomdb.git"]`.
  - `[licenses]`: Audited minimal SPDX allowlist covering `Cargo.lock`'s 455 crates (verified via local `cargo deny check licenses`).
  - `[advisories]`: `version = 2`, `yanked = "deny"`, documented ignore entry for transitive unmaintained `RUSTSEC-2024-0436` (`paste 1.0.15` via `tokenizers`/`candle`).
  - `[bans]`: `multiple-versions = "warn"`, `wildcards = "deny"`.
- **`.cargo/audit.toml`:** Documented ignore for transitive unmaintained `RUSTSEC-2024-0436` (`paste 1.0.15`) so `cargo audit --no-fetch` exits cleanly with zero noise.
- **`.github/workflows/security-audit.yml`:**
  - Triggers: `schedule` (weekly Monday UTC), `pull_request` (advisory `continue-on-error: true` when `Cargo.lock`, `package-lock.json`, `src/ts/package-lock.json`, `src/python/pyproject.toml`, `deny.toml`, or `.cargo/audit.toml` change), and `workflow_dispatch`.
  - Jobs: `cargo-deny` + `cargo-audit` (pinned SHAs), `npm-audit` (online `npm audit --audit-level=high` on root + `src/ts`; local offline checks stay on `scripts/check-pinned-override-rot.sh`), `pip-audit` (shipped `src/python` only; never unshipped `python/uv.lock`).
- **`.github/dependabot.yml` & GitHub Repo Settings (`HITL-6`):** Retain `open-pull-requests-limit: 0` across all 5 ecosystems (disabling version-update PRs only), update the stale `"PAUSED"` comment block (`lines 17-31`), and enable GitHub *Code security -> Dependabot alerts & Dependabot security updates* at the repository settings level.

## 4. Golden `0.8.32` Schema-39 Fixture Design

- Generated offline in an isolated throwaway `/tmp` venv installing published `fathomdb==0.8.32` (never mutating `/mnt/data/worktrees/fathomdb-0.8.34/.venv`) into `dev/fixtures/golden-0.8.32-schema39.sqlite` (`<= 1.5 MiB`):
  - Multi-scope active + superseded `canonical_nodes` (with outside-`body` `properties`), `canonical_edges`, provenance links/hashes, source dependencies, operational collections/state/mutations, dense `vec0` rows.
  - One completed physical erasure of sentinel `CANARY_ERASED_PII` (`0` raw bytes verified in `.sqlite`).
  - One unadmitted `phase = 'queued'` explicit-maintenance erasure request (`logical_state = 'unchanged_by_this_request'`).
  - Cleanly closed (`-wal` truncated to `0` bytes), SHA-256 pinned in `src/rust/crates/fathomdb-cli/tests/migrate_cli.rs`.
