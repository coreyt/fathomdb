---
title: FathomDB 0.8.34 Prework Slice 1 — Library & Security Sweep
status: DRAFT
target_release: 0.8.34
date: 2026-11-29
---

# Slice 1 — Library & Security Sweep (`0.8.34`)

## 1. Local Baseline Audit (Read-Only)

- **`cargo audit --no-fetch`** (455 crates in `Cargo.lock`, 1,239 local advisories): **0 vulnerabilities**, **1 unmaintained warning**:
  - `paste 1.0.15` (`RUSTSEC-2024-0436`, unmaintained) — transitive via `tokenizers` (`0.20.4` & `0.23.2`), `pulp 0.22.2` / `gemm 0.19.0` (under `candle-core-fathomdb 0.13.0`), and `macro_rules_attribute 0.2.2`.
- **`npm audit --offline`** (root `package-lock.json` and `src/ts/package-lock.json`): **0 vulnerabilities** in both manifests.
- **`python3 scripts/check-pinned-override-rot.py --root .`**: **PASS** (`governed npm overrides, K9 kernels and exact fork sources pass local qualification`).
- **Missing local audit CLIs** (consistent with Slice 0): `cargo-deny` is not installed locally; `pip-audit` requires `.venv` provisioning.

## 2. Pinned Versions, Git/Fork Dependencies & Overrides Inventory

### 2.1 Rust Workspace (`Cargo.toml`, `.cargo/config.toml`, Crate Manifests, `Cargo.lock`)

| Dependency | Pin / Override | Exact Location(s) | `Cargo.lock` Resolved | Why Pinned (Recorded Rationale) |
| :--- | :--- | :--- | :--- | :--- |
| `cudarc-fathomdb` | `=0.21.0` + `[patch.crates-io]` git rev `3509cd6b...` (HTTPS mirror via `.cargo/config.toml`) | `Cargo.toml:80`, `.cargo/config.toml:1-8`, `src/rust/crates/fathomdb-embedder/Cargo.toml:37`, `experiments/sdk_drivers/rust/Cargo.toml:32` | `0.21.0` (`git+file://.../cudarc?rev=3509cd6b...`) | Slice 60 qualified CUDA cohort + Tegra private CUDA memory pool primitive (`ADR-0.8.25`, `scripts/pinned-override-rot.json:12,38-42`). Governed by `check-pinned-override-rot.py`. |
| `candle-{core,nn,transformers}-fathomdb` | `=0.13.0` + `[patch.crates-io]` git rev `952edb7d...` (HTTPS mirror via `.cargo/config.toml`) | `Cargo.toml:81-83`, `.cargo/config.toml:10-17`, `src/rust/crates/fathomdb-embedder/Cargo.toml:33-35`, `experiments/sdk_drivers/rust/Cargo.toml:33-35` | `0.13.0` (`git+file://.../candle-fathomdb?rev=952edb7d...`) | Qualified owner-fork Candle trio matching `cudarc 0.21.0` and static CUDART / PTX policy (`ADR-0.8.25`, `scripts/pinned-override-rot.json:12,44-60`). |
| `candle-kernels-fathomdb` | `[patch.crates-io]` + `[patch."file://.../candle-fathomdb"]` git rev `952edb7d...` | `Cargo.toml:79,85-86`, `experiments/sdk_drivers/rust/Cargo.toml:31,37-38` | `0.13.0` (`git+https://github.com/coreyt/candle-fathomdb.git?rev=952edb7d...`) | Owns static CUDART (K4/K6), declared-header invalidation, and bounded native/PTX treatment (`scripts/pinned-override-rot.json:16-32`). |
| `sqlite-vec` | `=0.1.9` | `src/rust/crates/fathomdb-engine/Cargo.toml:26`, `src/rust/crates/fathomdb-schema/Cargo.toml:31`, `src/inspector/Cargo.toml:23` | `0.1.9` (crates.io) | Exact pin for `vec0` virtual-table ABI, `scope`/`kind` metadata pushdown (`ADR-0.8.32`), and cross-OS native build matrix stability (`644e2816d`). Sole-maintainer risk accepted in `ADR-0.6.0-sqlite-vec-acceptance.md`. |
| `rusqlite` | `"0.41"` (caret, `bundled`, `fallible_uint`) | `fathomdb-engine/Cargo.toml:19`, `fathomdb-schema/Cargo.toml:18`, `fathomdb-cli/Cargo.toml:62`, `fathomdb-sdk/Cargo.toml:40`, `fathomdb-mcp/Cargo.toml:62`, `fathomdb-tc5-benchmark/Cargo.toml:28`, `src/inspector/Cargo.toml:17` | `rusqlite 0.41.1`, `libsqlite3-sys 0.39.1` (crates.io) | Not exact-pinned; prior vendored `third_party/libsqlite3-sys-0.38.1` patch is already retired (no `third_party/` directory remains). |
| `ort` | `=2.0.0-rc.10` (`load-dynamic`, optional `onnx-embedder`) | `src/rust/crates/fathomdb-embedder/Cargo.toml:46` | `ort 2.0.0-rc.10`, `ort-sys 2.0.0-rc.10` (crates.io) | Opt-in eval-only ONNX CPU backend (`ADR-0.8.16`). Owner-approved pin (`2026-07-08`) because `rc.12` had an `ort`/`ort-sys` VitisAI mismatch (`Cargo.toml:42-43`); stable `2.0` bump tracked as TC-9. |
| `dunce` | `=1.0.5` (`cfg(windows)` only) | `src/rust/crates/fathomdb-engine/Cargo.toml:30` | `1.0.5` (crates.io) | Strips Windows `\\?\` UNC prefixes so local SQLite WAL/lock files stay on safe paths (`9d3e418f4`). |
| `rmcp` | `=3.5.1` | `src/rust/crates/fathomdb-mcp/Cargo.toml:25,59` | `3.5.1` (crates.io) | Exact pin from MCP crate scaffold (`9566d6fc6`) to keep MCP server/client wire & macro surface deterministic. |
| `httpmock` | `=0.8.3` (dev-dependency only) | `src/rust/crates/fathomdb-embedder/Cargo.toml:142` | `0.8.3` (crates.io) | Pinned to approved Rust security floor (`60a252a6e`). |

**Notable minor version duplications in `Cargo.lock` (non-blocking, worth noting before `cargo deny` `[bans]`):**

- `tokenizers`: `0.20.4` (direct in `src/rust/crates/fathomdb-embedder/Cargo.toml:38`) alongside `0.23.2` (transitive via `candle-core-fathomdb 0.13.0`).
- `sha2`: `0.10.9` (`src/rust/crates/fathomdb-mcp/Cargo.toml:29`) alongside `0.11.0` (all other workspace crates).
- `thiserror`: `1.0.69` (`src/rust/crates/fathomdb-embedder/Cargo.toml:25`) alongside `2.0.18` (`src/rust/crates/fathomdb-mcp/Cargo.toml:30`).

### 2.2 Python (`src/python/pyproject.toml`, `src/python-{cli,mcp}/pyproject.toml`)

- `maturin>=1.9,<2` (`src/python/pyproject.toml:11,33,57`, `src/python-cli/pyproject.toml:2`, `src/python-mcp/pyproject.toml:2`): Measured PEP-639 `license-files = ["LICENSE"]` floor (`1.7.8`/`1.8.0` fail with TOML parse error; `1.9.0+` pass).
- `ruff==0.15.17` (`src/python/pyproject.toml:37,57`) and `pyright==1.1.410` (`src/python/pyproject.toml:41,57`): Exact clean-clone reproducibility pins enforced by runtime guards and contract tests (`pyproject.toml:34-41`).
- `fathomdb-cli==0.8.32`, `fathomdb-mcp==0.8.32` (`src/python/pyproject.toml:31-32`): Axis W lockstep optional-dependency pins.
- Runtime `dependencies = []` across all three Python packages (`src/python/pyproject.toml:28`, `src/python-cli/pyproject.toml:22`, `src/python-mcp/pyproject.toml:22`).

### 2.3 Node / TypeScript (Root `package.json`, `src/ts/package.json`)

- Root `package.json`: `"packageManager": "npm@11.20.0"` (`package.json:3`), `"markdownlint-cli2": "^0.24.2"` (`package.json:12`), **zero `overrides`** (`scripts/pinned-override-rot.json:15`).
- `src/ts/package.json`: `"packageManager": "npm@11.20.0"` (`src/ts/package.json:4`), `"engines": { "node": ">=25 <27" }` (`src/ts/package.json:5-7` — excludes Node 22/24 LTS, tracked under `PR-10`), `devDependencies`: `@napi-rs/cli ^2.18.4`, `@types/node ^26.1.0`, `typescript ^6.0.3` (`src/ts/package.json:33-37`), zero runtime `dependencies` (platform `optionalDependencies` injected at publish time).

## 3. `PR-07` Readiness Audit (Supply-Chain Audits & Dependabot)

`PR-07` (`dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md:82-85`) is a **Tier-2 / HG-10 unblocker** requiring scheduled + PR CI jobs for `cargo deny check`, `cargo audit`, `npm audit --audit-level=high`, and `pip-audit`, plus Dependabot security-updates-only or documented weekly automated advisory triage.

1. **`deny.toml` (`deny.toml:1-9`) is severely under-configured:**
   - Currently contains only `[graph] targets = []`, `[advisories] version = 2; yanked = "deny"`, and `[licenses] allow = ["Apache-2.0", "MIT", "Unicode-3.0"]`.
   - **Gaps that will fail immediately on `cargo deny check`:**
     - Missing `[sources]` section (`unknown-git = "deny"`, `allow-git = [...]`) — the workspace uses 2 owner git mirrors (`https://github.com/coreyt/cudarc.git`, `https://github.com/coreyt/candle-fathomdb.git` + `file://` local patches).
     - Missing `[bans]` policy (e.g., `multiple-versions = "warn"`, `wildcards = "deny"`).
     - Missing `[advisories]` unmaintained handling for transitive `RUSTSEC-2024-0436` (`paste 1.0.15`), which will otherwise surface as a warning/failure depending on `cargo deny` defaults.
     - `[licenses].allow` only lists 3 SPDX IDs (`Apache-2.0`, `MIT`, `Unicode-3.0`); a 455-crate Rust graph almost certainly includes `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `MPL-2.0`, `BSL-1.0`, `CDLA-Permissive-2.0`, etc., requiring an actual `cargo deny check licenses` audit before gating.
2. **`.github/workflows/ci.yml` has zero dependency-audit wiring:**
   - Grep across `.github/workflows/` and `scripts/` confirms **zero invocations** of `cargo deny`, `cargo audit`, `npm audit`, or `pip-audit`.
   - Existing security jobs in `.github/workflows/ci.yml` cover only `gitleaks` (`ci.yml:35`, `continue-on-error: true`), `security` (`ci.yml:678`, `AC-036/037/038/050a/050c`), and `pinned-override-rot` (`ci.yml:1680`).
   - Also note `ci.yml` has no `schedule:` trigger yet (`ci.yml:3-13` only triggers on `push`, `pull_request`, `workflow_dispatch`); `PR-07` requires scheduled + PR advisory runs (either a `schedule:` workflow or dedicated `security-audit.yml` + PR job in `ci.yml`).
3. **`.github/dependabot.yml` (`.github/dependabot.yml:1-66`) is fully paused:**
   - Covers all 5 shipped/tracked ecosystems (`pip /src/python`, `cargo /`, `npm /src/ts`, `npm /`, `github-actions /`), while deliberately excluding `/python` eval env and fixtures.
   - All 5 entries carry `open-pull-requests-limit: 0` (`.github/dependabot.yml:35,41,47,58,64`). Originally paused for `v0.8.20` registry recovery (completed, `seq-239`), carried onto `main` `2026-08-04` by HITL decision. Re-enabling security-updates-only or switching to a scheduled advisory-triage workflow requires an explicit HITL ruling.

## 4. Rust Toolchain / MSRV Audit (`1.95.0` vs. Rolled-Forward `1.100.0`)

- **Current pins:**
  - `Cargo.toml:45`: `rust-version = "1.95"`
  - `rust-toolchain.toml:2`: `channel = "1.95.0"`
  - `.github/workflows/{ci,release,perf-canonical,promote-npm-release,aarch64-release-preflight}.yml`: hardcoded `toolchain: "1.95.0"` (plus `lychee` cache key in `ci.yml:360`).
  - `Swatinem/rust-cache`: pinned at `v2.9.1` (`c19371144df3bb44fab255c43d04cbc2ab54d1c4`) across **14 sites** in `.github/workflows/{ci,release,perf-canonical}.yml`.
  - Release Dockerfiles, contracts, and tests: `scripts/release/Dockerfile.{cuda,napi}-manylinux` (`:9`/`:10`), `scripts/release/{cuda,napi}-artifact-contract.sh` (`:100,:104` / `:14,:19`), `scripts/check-cuda-release-contract.py:94,907,941`, `scripts/cudarc-fathomdb-lock-set.json`, and 5 test scripts (`scripts/tests/test_{runtime_release_alignment,cuda_preflight_hardening,tegra_napi_build_contract,cuda_provisioning_contract}.sh`, `test_native_artifact_receipts.py`).
- **Rolled-forward `1.95.0 -> 1.100.0` (LLVM `22.1 -> 23.1`) requirements** (`dev/plans/0.8.33/rolled-forward-public-oss-scope.md:116-127`):
  - Requires Cargo `1.100.0` intermediate build-dir v2 fixes in `scripts/release/smoke/smoke-source-archive.sh:32,36-37,47` (`target/debug/libfathomdb_sdk.rlib` & `target/debug/deps`), bumping `Swatinem/rust-cache` to `>= v2.9.2` across 14 sites, fixing `clippy::chunks_exact_to_as_chunks` (19 sites), Edition 2021 `!` never-type fallback & `linker-messages` checks across all feature matrices (`onnx-embedder`, `embed-cuda,rerank-cuda,tegra-pool`, PyO3, N-API), and updating self-hosted runners (`windchill3`, Jetson Orin).
- **Assessment:** High cross-cutting blast radius (workflows, Dockerfiles, self-hosted runners, CUDA/N-API/PyO3 matrices) that is orthogonal to `0.8.34`'s core Schema 40 migration + Day-2 operations (`PR-03..PR-07`) + personal-agent enablement scope. Recommend postponing to an isolated early slice of `0.8.35` (or a standalone pre-`0.8.35` PR) rather than tangling it with `0.8.34`.

## 5. Proposals for Slice 9 Triage

1. **S1-P1 — Harden `deny.toml` and wire `PR-07` supply-chain audits (`cargo deny`, `cargo audit`, `npm audit`, `pip-audit`) into CI + scheduled workflow.**
   - Complete `deny.toml` (`[sources]` allowlist for owner `cudarc`/`candle-fathomdb` git mirrors, audited `[licenses]` allowlist, `[bans]` policy, and documented `[advisories]` handling for transitive `RUSTSEC-2024-0436` `paste 1.0.15`), add PR + weekly scheduled CI audit jobs, and resolve the Dependabot posture (HITL choice: security-updates-only vs. weekly scheduled audit workflow).
   - **Understood:** H | **Risk:** L | **Effort:** M | **Recommendation:** `include` *(Tier-2 / HG-10 unblocker `PR-07`)*
2. **S1-P2 — Keep all Rust/Python/npm fork & exact dependency pins unchanged in `0.8.34` (`cudarc-fathomdb`, `candle-*-fathomdb`, `sqlite-vec`, `ort`, `dunce`, `rmcp`, `httpmock`, `ruff`, `pyright`, `maturin`).**
   - Every pin has a documented compatibility/qualification/security rationale and passes local offline audits (`0` CVEs across Cargo and npm; `check-pinned-override-rot.py` green). Avoid gratuitous dependency churn during a `Full`-ceremony schema-migration release.
   - **Understood:** H | **Risk:** L | **Effort:** S | **Recommendation:** `include` *(status-quo hold)*
3. **S1-P3 — Postpone Rust toolchain / MSRV upgrade (`1.95.0 -> 1.100.0`, LLVM `22.1 -> 23.1`) out of `0.8.34`.**
   - Touches 14 `Swatinem/rust-cache` sites, `smoke-source-archive.sh`, 19 clippy sites, Dockerfiles, 5 contract test suites, and both self-hosted runners (`windchill3`, Jetson Orin). Isolate in `0.8.35` Slice 10 (or standalone PR) to keep `0.8.34` focused on Schema 40 + `PR-03..PR-07`.
   - **Understood:** H | **Risk:** M | **Effort:** L | **Recommendation:** `postpone`
4. **S1-P4 — Deduplicate minor Rust version skew (`sha2 0.10 -> 0.11` in `fathomdb-mcp`, `thiserror 1 -> 2` in `fathomdb-embedder`, evaluate `tokenizers 0.20 -> 0.23` alignment with `candle-core-fathomdb`).**
   - Clean hygiene follow-up to reduce `Cargo.lock` bloat and `cargo deny` `[bans]` noise, but not security-blocking (`0` CVEs). Defer unless `cargo deny` `[bans]` work in `PR-07` makes `sha2`/`thiserror` alignment trivial.
   - **Understood:** M | **Risk:** L | **Effort:** S | **Recommendation:** `postpone`
