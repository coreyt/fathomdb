---
title: FathomDB 0.8.33 Closeout — Internal-Only Repository & Workstation Hygiene Release
status: COMPLETE
target_release: 0.8.33
date: 2026-11-29
---

# FathomDB `0.8.33` Closeout (Internal-Only, Non-Deployed)

**Release Class:** Internal-only repository and workstation hygiene release (zero external deployment).
**Base:** `origin/main` `aa16bb6b0` (`0.8.32` retrospective).
**Delivered Product Boundary:** Axis-W remains `0.8.32` (Axis-E `0.8.0`, `fathomdb-inspector` `0.3.0`, Schema `39`, Rust MSRV `1.95.0`). Zero `v0.8.33*` tag, zero crates.io / PyPI / npm / GitHub Release / Tegra Pages / Docs Pages publication, zero public product API or runtime behavior changes.

---

## 1. Slice Execution Summary (`Slices 10–60`)

| Slice | Codename | Commit(s) | Key Outcome |
| --- | --- | --- | --- |
| **Prework (`0–9`)** | Audits, Triage & Gate 1/2 Rulings | `5073245e4` | Measured `0.8.32` baseline (`11,521` `dev/` files / `408.21 MB`, `1,134` `scripts/` files, `252` suites, `43.1 min` `agent-verify.sh`, `323` engine test binaries, `44` Dependabot alerts) and recorded owner rulings `G1-01`–`G1-06`. |
| **10** | `WORKSTATION-AND-ROOT-CLEANUP` | `4880aeeda` | Verified SHA-256 archive of both `.wake/` dirs (`70` files -> `/home/coreyt/projects/fathomdb/.wake-archive/`, `.gitignore`d); reclaimed `+9 GiB` `df -h` on `/` and `+3 GiB` on `/mnt/data`; removed `22/22` empty FathomDB Codex stubs; deleted `4` stray root files and empty `test/`; preserved all golden, VM, `cudarc-reset`, `fathomdb-forks`, `production-readiness`, `data/0.8.26`, and `eu-0/` data assets. |
| **20** | `DEV-SEDIMENT-DETOX` | `9ee94e3ed`, `2b750478b` | Pruned tracked `dev/` `11,521 -> 368` files (`7.96 MiB`), `dev/design/` `29 -> 25` maintained docs; refactored `scripts/check-design-refs.sh` (`G1-01`); retired `261` historical scripts/tests & `scope_schema_experiment.rs`; upgraded & re-qualified offline ONNX exporter pins (`43` alerts, `G1-05`) and dismissed root `#77` (`katex`, `tolerable_risk`); landed TDD-tested `scripts/check-dev-hygiene.sh` wired into `scripts/agent-lint.sh`. |
| **30** | `INTERFACES-AND-REPO-MAP` | `c17923670` | Option A `dev/interfaces/` refactor (`8 -> 16` files, `599 KB -> 120 KB`, max `13.8 KB <= 35 KiB` enforced); closed all `8` omitted registries in `dev/design/cross-cutting-change-checklist.md`; added Cold-Start Task Router to `AGENTS.md`; passed independent `<= 4`-read orientation proof (`4/4` reads, `100%` recall); refreshed `12` stale internal docs. |
| **40** | `SCRIPTS-AND-VERIFY-OPTIMIZATION` | `209ad5080`, `59940c667` | Retired `41` dead `scripts/` files + `dev/DOC-INDEX.md`; relocated `3` `dev/tools/slice*` helpers (`0` left) + `scripts/slice130_soak.py`; consolidated `agent-test.sh` `190 -> 64` registered suites (`252 -> 64` cumulative from Slice 0; `54` fast / `10` heavy, `188/191` directly reachable under hardened `check-agent-test-tier-totality.sh` with `3` bare-metal/local-only allowlisted); added `AGENT_FAST_JOBS=8` worker pool + single-process `windows_wal_attribution_ci_job.py` (`186.7s -> 1.62s`), parallel `agent-lint-shell.sh` (`63s -> 3.2s`), isolated `test_md_generators.sh` (`52s -> 0.77s`), fast `test-slice30-m-cli` (`210s -> 32.4s`), `-Dwarnings` target isolation, and `.github/workflows/ci.yml` tool caches; restored `3` pruned `0.8.{2,3,4}` preregistration fixtures into `src/python/tests/fixtures/`. |
| **50** | `RUST-TEST-BINARY-GROUPING` | `c877cbe38`, `9e86f79e3` | Grouped `244` pure `fathomdb-engine/tests/*.rs` binaries into `14` thematic `tests/<group>/main.rs` crates (`323 -> 93` engine binaries [`-71.2%`], `456 -> 226` workspace targets [`-50.4%`]) while keeping all `79` external-caller/process-isolation targets standalone; converted `explanation_finalization_hooks` to `thread_local!` (TDD RED -> GREEN); proved **100% 1-to-1 `#[test]` bijection** across all `15` non-CUDA matrix feature sets (`0` missing/extra/duplicate/newly-ignored); verified unconfined clean-tree full `agent-verify.sh` (`64/64` PASS, `0` skipped/excluded) at `25m 52.1s` warm (`-40.0%`), `32m 09.5s` cold (`-25.4%`), `2m 20s` `--tier=fast`, `7m 34.4s` non-`test-rust` warm, `81.5s` cold engine-edit link delta. |
| **60** | `INTERNAL-QUALIFICATION-AND-CLOSEOUT` | Closeout commit (`[skip ci]`) | Completed unconfined host qualification (`fathomdb-inspector` `80/80`, `check-low-core-concurrency.sh --require-taskset`, `T1`–`T3` NOT FIRED, `0.8.32` doc/contract truth, `mkdocs build --strict`, `gitleaks`, `check-dev-hygiene.sh` worktree + primary dry-run), retargeted `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` to `0.8.34` (`seq: 388`), updated `dev/agent-memory/release-and-packaging-traps.md`, passed independent `TIER_DEEP` full-release review (`ce00e89a`, `VERDICT: APPROVE`), and routed for nonpublishing `[skip ci]` + `release/0.8.33` manual `ci.yml` integration to `main` (zero Pages/registry deploy). |

---

## 2. Reconciled Variances & Rolled-Forward Scope

- **`R33-07` / `G1-06` measured timing & binary-count variance:**
  - *Binary count (`93` vs. `~30` draft):* Preserving zero cross-module process-global races (`19` `std::env` mutators, `16` `configure_runtime` callers, `9` irreducible feature singletons, and `35` external/process-isolation targets covering C1, security, `/proc/self`, `VmRSS`, close-reopen `flock`/spawn, process-global static counters/traces, and subreaper/GDB hooks) required `79` standalone targets + `14` grouped crates = `93` engine binaries (`-71.2%`; workspace `456 -> 226`, `-50.4%`).
  - *Wall-clock (`25m 52.1s` warm / `32m 09.5s` cold vs. `< 15 min` draft):* Engine link bloat is eliminated (`test-rust` cold-vs-warm rebuild delta is only `81.5s`, `--tier=fast` runs in `2m 20s` warm / `2m 54s` cold, and all `63` non-`test-rust` suites plus lint/typecheck/security finish in `7m 34.4s` warm). The remaining `18m 17.6s` (`70.7%` of warm wall-clock) is mandatory TC-74 serial `--test-threads=1` Rust test execution (`scripts/test-rust-workspace.sh`), which `0.8.33` explicitly preserved per Non-Goals. Further reduction below `18m` requires retiring TC-74 serial execution in a future release.
- **Rolled-forward public OSS release scope:** Preserved verbatim in [rolled-forward-public-oss-scope.md](./rolled-forward-public-oss-scope.md) (zero diff vs. seed commit `f38f33493`), including public docs overhaul, Rust `1.95.0 -> 1.100.0` MSRV upgrade, and the `v0.8.32` `promote-npm-latest` OIDC audit (`dev/agent-memory/release-and-packaging-traps.md`).
- **Standing ledger follow-up:** `TC-2a9f89fa-5302-44b7-a14e-97b9d9cbde90` retargeted to `0.8.34` (`dev/todos-and-considerations-ledger.jsonl` `seq: 388`); `T1`–`T3` verified NOT FIRED.
- **Permanent anti-regrowth guards active on `main`:** `scripts/check-dev-hygiene.sh` (switched post-closeout to non-blocking loud-warn mode with multi-release advisory thresholds: `<= 750` tracked `dev/` files, `<= 25 MiB`, `<= 50 KiB` per `dev/interfaces/**/*.md`, plus structural warnings on banned `dev/plans/` dumps, untracked `dev/**/target`, and `dev/interfaces/` frontmatter/symlinks), hardened `scripts/check-agent-test-tier-totality.sh`, and `scripts/check-test-target-coverage.py` (including grouped engine test process-global isolation checks).
