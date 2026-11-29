---
title: FathomDB 0.8.36 release scope — cargo-nextest isolation & Rust test-suite parallelization
status: PROPOSED
target_release: 0.8.36
date: 2026-11-29
---

# FathomDB `0.8.36` Release Scope

## Theme

Evaluate and adopt **`cargo-nextest`** (per-test OS process isolation) across
the Rust workspace to eliminate the standalone-vs.-grouped integration test
split in `fathomdb-engine/tests/` and create a safe, verified path to retire
the `TC-74` serial `--test-threads=1` execution floor (`18m 18s` of warm
`agent-verify.sh` wall-clock).

## Context & Problem Statement

- In `0.8.33` (Slice 50), grouping `244` pure `fathomdb-engine` integration
  tests into `14` thematic crates cut engine test binaries from `323 -> 93`
  (`-71.2%`) and reduced cold engine-edit link overhead to `81.5s`, while
  non-Rust verification dropped to `7m 34s` warm (`--tier=fast` `2m 20s`).
- Two structural limitations remain:
  1. **Split mental model & isolation boundary (`79` standalone vs. `14` grouped):**
     Tests that mutate process-global state (`std::env`, `configure_runtime`,
     `VmRSS`, `flock`+spawn, global static counters) must remain standalone
     binaries under `cargo test` because all `#[test]` functions in one binary
     share one process.
  2. **Mandatory serial `TC-74` floor (`18m 18s` / `70.7%` of warm `agent-verify.sh`):**
     `scripts/test-rust-workspace.sh` runs workspace tests with
     `--test-threads=1` to avoid shared-process interference, keeping local
     full `agent-verify.sh` at `25m 52s` warm and hosted CI `verify` near its
     `60m` timeout (`~51m`).

## Proposed Scope

1. **`cargo-nextest` evaluation & qualification:**
   - Benchmark `cargo nextest run` vs. `cargo test -- --test-threads=1` locally
     and on hosted GitHub Actions runners (Linux, macOS, Windows), measuring
     wall-clock, peak RAM/CPU contention, and flake rate under repeated runs
     and `taskset -c 0,1` low-core concurrency.
   - Verify compatibility with `scripts/test-feature-complete.sh`,
     `scripts/test-feature-matrix.toml`, `scripts/test-skip-allowlist.toml`,
     and `scripts/check-test-target-coverage.py` (including exact `#[test]`
     bijection with zero silent skips).
   - Pin exact `cargo-nextest` version in `scripts/bootstrap.sh` and CI tool
     caches if adopted, with clean fallback behavior if unavailable.
2. **Consolidating remaining standalone `fathomdb-engine/tests/*.rs` binaries:**
   - Because `cargo-nextest` executes every `#[test]` in its own OS process,
     re-evaluate migrating eligible `std::env` / `configure_runtime` /
     `VmRSS` standalone test files into thematic grouped crates (preserving
     only genuinely external/process-harness binaries), shrinking workspace
     link targets further while removing cross-test global-state flakiness.
3. **Retiring the `TC-74` serial `--test-threads=1` bottleneck:**
   - Quantify whether per-process test isolation allows safe parallel Rust
     workspace test execution across `agent-verify.sh` and hosted CI `verify`,
     targeting `< 12 min` warm local `agent-verify.sh` and `< 25 min` hosted
     CI `verify` with zero durability/concurrency regressions.

## Non-Goals

- No public SDK, CLI, MCP, or Schema changes unless an explicit defect is
  uncovered during parallel qualification.
- No weakening of durability, WAL, frozen-read, or low-core concurrency tests.
