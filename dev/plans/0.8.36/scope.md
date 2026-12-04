---
title: FathomDB 0.8.36 release scope — standalone-to-grouped Rust test consolidation & TC-74 serial fallback retirement
status: PROPOSED
target_release: 0.8.36
date: 2026-12-04
---

# FathomDB `0.8.36` Release Scope

## Theme

Consolidate remaining standalone `fathomdb-engine/tests/*.rs` integration-test
binaries into thematic grouped crates following `cargo-nextest` per-test OS
process isolation and archive sharding adopted in `0.8.34` Slice 56
([Slice 56 plan](../0.8.34/slice-56/plan.md)), and complete any follow-on
retirement of the `TC-74` local `--serial` fallback and advisory
`rust-workspace-race-report` job once `>= 5` consecutive green sharded CI runs
accumulate on `main`.

## Context & Problem Statement

- In `0.8.33` (Slice 50), grouping `244` pure `fathomdb-engine` integration
  tests into `14` thematic crates cut engine test binaries from `323 -> 93`
  (`-71.2%`) and reduced cold engine-edit link overhead to `81.5s`.
- In `0.8.34` (Slice 56), `cargo-nextest` per-test OS process isolation,
  `.config/nextest.toml` `[test-groups]`, bootstrap pinning, and 4-way
  `cargo nextest archive` sharding moved CI `verify` under `< 20m` wall-clock.
- Two follow-on cleanups remain for `0.8.36`:
  1. **Standalone vs. grouped binary split (`79` standalone vs. `14` grouped):**
     With `cargo-nextest` isolating every `#[test]` in its own OS process,
     standalone `std::env` / `configure_runtime` / `VmRSS` test binaries can be
     consolidated into thematic grouped crates to further cut compile/link time.
  2. **Final `TC-74` serial fallback retirement:**
     Once `>= 5` consecutive green sharded `nextest` CI runs accumulate on
     `main` (per `dev/design/release.md`), switch local `agent-test.sh`
     `test-rust` from `--serial` to `--nextest` and retire the advisory
     `rust-workspace-race-report` job.

## Proposed Scope

1. **Consolidating remaining standalone `fathomdb-engine/tests/*.rs` binaries:**
   - Migrate eligible `std::env` / `configure_runtime` / `VmRSS` standalone
     test files into thematic grouped crates (preserving only genuinely
     external/process-harness binaries), shrinking workspace link targets while
     maintaining exact `#[test]` bijection (`scripts/check-test-target-coverage.py`).
2. **Retiring the `TC-74` local `--serial` fallback & `rust-workspace-race-report`:**
   - Verify `>= 5` consecutive green sharded `nextest` CI runs on `main`,
     switch local `scripts/agent-test.sh` `test-rust` to `--nextest` (keeping
     `--serial` as an explicit diagnostic flag), and retire the advisory
     `rust-workspace-race-report` CI job per `dev/design/release.md`.

## Non-Goals

- No public SDK, CLI, MCP, or Schema changes unless an explicit defect is
  uncovered during consolidation.
- No weakening of durability, WAL, frozen-read, or low-core concurrency tests.
