---
title: 0.6.0 Test Plan
date: 2026-05-01
target_release: 0.6.0
desc: AC id to test id to layer mapping for the 0.6.0 rewrite
blast_radius: acceptance.md; src/rust/crates/*/tests; src/python/tests; src/ts/tests; CI workflows
status: locked
---

# Test Plan

## Current applicability

The stable 0.6 rewrite identifiers below are retained traceability, not permission
for public migration or superseded identity/provider behavior. Current contracts
are owned by accepted [ADRs](adr/ADR-0.6.0-decision-index.md), maintained
[interfaces](interfaces/README.md) (shared capability contracts under
`interfaces/contracts/` and thin deltas including [rust.md](interfaces/rust.md)),
and the [active architecture](design/fathomdb-data-plane-architecture-v2.md).
Release `0.8.34` admits Schema `40` (with offline `fathomdb migrate` and opt-in
`Engine.open(..., migrate=True, migrate_backup_dir=...)` for explicitly
supported prior versions), `logical_id`-alone active identity, engine-enforced
caller `scope`, built-in-provider-or-none admission, hot `Engine.backup()`,
bounded `Engine.compact()`, streaming `fathomdb.logical-export/v2`, and
explicit maintenance as documented there. Current release-local needs and
requirements live in the [0.8.34 release plan](plans/0.8.34/plan.md).
Historical migration fixtures do not establish a general public upgrade path;
global acceptance IDs and thresholds are unchanged.

This file binds every `acceptance.md` criterion to an executable test identity,
layer, owner, fixture family, and scaffold location.

## ID convention

Every AC has exactly one primary test id by deterministic transform:

- `AC-001` -> `T-001`
- `AC-003a` -> `T-003a`
- `AC-048b` -> `T-048b`

Additional narrow tests may suffix the primary id, for example
`T-035a-open-wal-replay`, but the unsuffixed id remains the traceability
anchor. No test id is valid without an AC back-reference.

## Suite Map

| AC ids           | Layer                | Owning package                                        | Fixture family                                                                                                                            | Scaffold path                                                                                                                                                                                                                                                   |
| ---------------- | -------------------- | ----------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| AC-001..AC-010   | integration          | `fathomdb-engine` + bindings                          | lifecycle subscriber, diagnostics, counters, profiling, projection status                                                                 | `src/rust/crates/fathomdb-engine/tests/lifecycle_observability.rs`; binding mirrors under `src/python/tests/` and `src/ts/tests/`                                                                                                                               |
| AC-011a..AC-020, AC-081a/b | perf       | `fathomdb-engine`                                     | 1M chunk/vector corpora, seeded benchmark DB, deterministic embedder, read-mix generator, projection-freshness harness, drain-100 harness | `src/rust/crates/fathomdb-engine/tests/perf_gates.rs`                                                                                                                                                                                                           |
| AC-081c          | integration          | `fathomdb-engine`                                     | real-database reader-pool snapshot rendezvous                                                                                             | `src/rust/crates/fathomdb-engine/tests/reader_pool.rs`                                                                                                                                                                                                          |
| AC-021..AC-025   | integration          | `fathomdb-engine`                                     | concurrent reader/admin DDL, open/close fd accounting, second-open lock, pending-vector shutdown                                          | `src/rust/crates/fathomdb-engine/tests/lifecycle_reliability.rs`                                                                                                                                                                                                |
| AC-026..AC-028c  | integration          | `fathomdb-cli` + `fathomdb-engine`                    | WAL-only export, shadow corruption, recovery/excise source fixtures                                                                       | `src/rust/crates/fathomdb-cli/tests/recovery_cli.rs`                                                                                                                                                                                                            |
| AC-029..AC-033   | integration/soak     | `fathomdb-engine`                                     | frozen scheduler, deterministic drain jobs, provenance retention workload                                                                 | `src/rust/crates/fathomdb-engine/tests/projection_runtime.rs`                                                                                                                                                                                                   |
| AC-034a..AC-035c | soak                 | `fathomdb-engine`                                     | power-cut harness, OS-crash VM harness, 1GB recovery DB, open-path corruption matrix                                                      | `src/rust/crates/fathomdb-engine/tests/durability_soak.rs`                                                                                                                                                                                                      |
| AC-035d..AC-045  | integration/security | `fathomdb-cli`, Python, TypeScript                    | no-listen syscall capture, netns-deny-egress, FTS injection, safe-export manifest, doctor/recover CLI                                     | `src/rust/crates/fathomdb-cli/tests/operator_cli.rs`; `src/rust/crates/fathomdb-cli/tests/recovery_cli.rs`; `src/python/tests/test_no_recovery_surface.py`; `src/ts/tests/no-recovery-surface.test.ts`; `src/rust/crates/fathomdb/tests/no_recovery_surface.rs` |
| AC-046a..AC-050c | unit/integration     | `fathomdb-schema`, `fathomdb-engine`, release scripts | n-to-n+k migration DB, poison migration, 0.5 fixture, AST scanner, changelog/removal fixtures                                             | `src/rust/crates/fathomdb-schema/tests/migrations.rs`; `src/rust/crates/fathomdb-engine/tests/compatibility.rs`                                                                                                                                                 |
| AC-051a..AC-056  | integration/release  | release scripts + package managers                    | cargo/pip skew fixtures, co-tag/version files, registry-installed wheel smoke                                                             | `dev/release/tests/` and CI release workflow checks                                                                                                                                                                                                             |
| AC-057a..AC-060b | integration          | Rust facade, Python, TypeScript                       | public-surface introspection, cursor read/write fixture, typed error matrix, JSON Schema payloads                                         | `src/rust/crates/fathomdb/tests/public_surface.rs`; `src/python/tests/test_public_surface.py`; `src/ts/tests/public-surface.test.ts`                                                                                                                            |
| AC-061a..AC-063c | integration          | `fathomdb-engine` + `fathomdb-cli`                    | op-store append/latest collections, registry lifecycle, projection failure/restart/regenerate                                             | `src/rust/crates/fathomdb-engine/tests/op_store.rs`; `src/rust/crates/fathomdb-cli/tests/recovery_cli.rs`                                                                                                                                                       |
| AC-G1-\*, AC-FTS-tokenizer-floor | unit/functional | `fathomdb-engine`, Python, TypeScript | structured `SearchHit` shape (id/kind/body/score/branch), dedup-on-body + vector-first order, FTS5 tokenizer recall floor across the step-11 migration, **SDK functional-harness tier** (write → search → retrieve, structured hit shape end-to-end across the FFI, cross-binding equivalence) | `src/rust/crates/fathomdb-engine/tests/pr_g1_search_hits.rs`; `src/rust/crates/fathomdb-engine/tests/pr_g1_tokenizer_recall.rs`; `src/python/tests/test_functional_search.py`; `src/ts/tests/functional-search.test.ts` |
| AC-G0-\* (Slice 15, keystone) | unit/functional | `fathomdb-schema`, `fathomdb-engine`, Python, TypeScript | **G0 canonical-identity substrate** — step-12 migration pins (`logical_id`/`superseded_at` columns + partial-unique-active + folded G4/G5 indexes on both canonical tables; `user_version == 12`), accretion-exemption-marker mirror (additive `ALTER` passes the guard ONLY with the marker); engine identity tier — tombstone-then-insert supersession idempotence (one active per `logical_id`, separately for nodes/edges), **partial-unique NULL-safety** (many NULL-`logical_id` rows coexist active), two-active-same-key collision fires, superseded+active coexist, `WriteReceipt.row_cursors` 1:1 with the batch, legacy v11→v12 in-place upgrade with NULL back-fill; **SDK row_cursors + Py≡TS equivalence + supersession write case** | `src/rust/crates/fathomdb-schema/tests/migrations.rs`; `src/rust/crates/fathomdb-engine/tests/pr_g0_identity.rs`; `src/python/tests/test_functional_search.py`; `src/ts/tests/functional-search.test.ts` |
| G8/F10 (Slice 20; gap-tracked, no AC id) | unit/functional | `fathomdb-engine`, Python, TypeScript | **G8 dangling-edge flag-and-count** — `WriteReceipt.dangling_edge_endpoints`: one-missing-endpoint counts 1, same-batch later-inserted node NOT flagged (cross-row), edge→superseded node counts, default flag-and-count commits the batch, sum-over-both-endpoints (both-missing → 2), **per-endpoint EXISTS probe hits the step-12 partial index `canonical_nodes_logical_active_idx` (EXPLAIN QUERY PLAN, no SCAN)**, legacy NULL-`logical_id` baseline writes with a well-defined count; **SDK `dangling_edge_endpoints` + Py≡TS equivalence (clean 0, both-missing 2)** | `src/rust/crates/fathomdb-engine/tests/pr_g8_dangling_edges.rs`; `src/python/tests/test_functional_search.py`; `src/ts/tests/functional-search.test.ts` |
| AC-G9-\*, AC-G10-\*, AC-G12-recency (Slice 10) | unit/functional | `fathomdb-engine`, Python, TypeScript | **G9 RRF-fusion tier** — `fuse_rrf` formula (`Σ w/(30+rank)`), agreement-outranks-single-branch, vector-first tiebreak, dedup-on-body, `rerank_fused` identity stub, end-to-end determinism, vector-empty soft-fallback before branch collapse; **G10 filtered-KNN tier** — `SearchFilter` prunes in phase 1, **`filter=None` byte-identical-to-0.7.2 SQL pin**, aux-vs-`TEXT` regression, 3-way shape-sentinel back-fills `status` on a simulated Pack-1 DB, `status` empty-string sentinel prunes; **G12-recency tier** — off-by-default no-op / equal-RRF tie reorders by recency / clear-signal not overridden / reweight-latency gate; **SDK filter parity + cross-binding RRF order** | `src/rust/crates/fathomdb-engine/tests/pr_g9_rrf_fusion.rs`; `src/rust/crates/fathomdb-engine/tests/pr_g10_filtered_knn.rs`; `src/rust/crates/fathomdb-engine/tests/pr_g12_recency.rs`; `src/python/tests/test_functional_search.py`; `src/ts/tests/functional-search.test.ts` |

## Required Fixtures

The lock-blocking fixture set from `acceptance.md` is implemented once and
reused across suites:

- 1M chunk-row corpus with FTS5 + `vec0` indexes
- 1GB seeded DB
- open-path corruption matrix: WAL replay, header probe, schema probe,
  embedder-profile corruption
- power-cut and OS-crash harnesses
- shadow-table and page-corruption injection tools
- deterministic slow CTE, poison operation, mixed retrieval stress, read-mix,
  compressed provenance workload, vector/FTS 100-query suites
- AST scanner, removal-detect linter, cargo/pip skew fixtures, synthetic
  changelog fixtures, netns-deny-egress, and no-listen syscall capture

## Implementation Order

1. Replace scaffold property tests with failing tests for public surface,
   locking, cursor, and migration contracts.
2. Add CLI recovery/doctor tests before implementing CLI verbs.
3. Add durability/perf/soak harnesses behind explicit CI labels so normal
   `agent-verify` can stay fast while release gates still execute the full
   acceptance set.

   **Gate boundary — agent-verify vs check.sh AGENT_LONG=1:**
   - `scripts/agent-verify.sh` (fast local loop) runs lint → typecheck →
     unit/integration tests EXCLUDING long-run variants. It does NOT
     exercise: AC-021's 60 s spec-conforming window, AC-059b's
     ~1000-iteration cursor-race fixture
     (`cursor_read_after_write::projection_cursor_bounds_observed_row_count`),
     and AC-081a/b's implemented absolute sequential/eight-reader comparison
     (`perf_gates.rs::ac_081_absolute_read_performance`). `agent-verify` runs the AC-021 5 s
     smoke variant only; the smoke run
     does not satisfy AC-021's measurement protocol on its own.
   - `scripts/check.sh` with `AGENT_LONG=1` (full evidence gate) runs
     everything `agent-verify` runs PLUS the long-run variants: AC-021's
     60 s spec-conforming window, AC-059b's ~1000-iteration race
     fixture, and AC-081a/b's implemented sequential/eight-reader comparison. AC-059b has no smoke
     variant — its evidence comes exclusively from this gate.

   A reviewer reading just this section should be able to attribute each
   long-run AC's evidence to a single command.

4. Keep thresholds in `acceptance.md`; tests read or restate those parameters
   but do not invent new gates.

## Current Perf Attribution

- `src/rust/crates/fathomdb-engine/tests/perf_gates.rs` binds AC-011a/b,
  AC-017 and AC-018. AC-017/018 run under `scripts/agent-verify.sh`.
  AC-011a/b use their exact five-second warm-up and 60-second measurement only
  when `AGENT_LONG=1` and `FATHOMDB_TIER1_WRITE_PERF=1`; the canonical entry is
  `scripts/run-ac011-write-throughput.sh`, which requires Linux x86_64, at least
  eight online CPUs, at least 15 GiB visible RAM, the exact `windchill3` host,
  and a temporary directory resolved to a local `/dev/nvme*` device. It runs
  the two exact optimized, serial selectors separately and emits
  `AC011_NUMBERS`.
- AC-012 / AC-013 / AC-019 protocol-complete fixture harnesses landed
  in Pack D (Phase 9) at `tests/perf_gates.rs`. All three are
  `long_run_enabled()`-gated (early-return without `AGENT_LONG=1`) and
  evidenced exclusively by `scripts/check.sh` with `AGENT_LONG=1`.
  - **AC-012** seeder: deterministic seeded-LCG token stream over a
    1024-token vocabulary with Zipfian (s=1.0) frequency distribution;
    chunk bodies ≈ 500 B (55–75 tokens); held-out query token band
    indices [10%, 50%) of vocab — i.e. the 50th–90th percentile term-
    frequency band per ADR-0.6.0-text-query-latency-gates. Warmup pass
    discarded; second pass measured (P-PERF-SAMPLES = 1,000).
  - **AC-013** seeder: same chunk-body generator wired through a
    deterministic-but-varying 768-d embedder (`VaryingEmbedder`,
    FNV-1a hash projected to 6 sparse coordinates with unit-norm) so
    vec0 ANN search returns distinct k=10 neighbors. Held-out query
    body set drawn from the same distribution with a different LCG
    seed (mirrors ADR-0.6.0-retrieval-latency-gates "held-out slice").
  - **AC-013b** recall@10 floor (Pack 2 RED, 2026-05-27): reuses
    `seed_ac013_corpus` + `ac013_query_bodies` so latency and recall
    share a single corpus. Per query: re-embeds via `VaryingEmbedder`,
    runs `engine.search` for production top-10, runs the brute-force
    f32 ground-truth SQL (`SELECT rowid FROM vector_default WHERE
    embedding MATCH vec_f32(?1) ORDER BY distance LIMIT 10`) via a
    raw read-only `rusqlite::Connection` on the same DB path, looks
    up bodies through `canonical_nodes.write_cursor`, and reports
    `RECALL_NUMBERS` with mean recall@10 over `PERF_SAMPLES`. Floor
    HITL-locked at ≥ 0.90 (`dev/plans/0.7.0-HITL-recommendations.md`
    line 89; ADR-0.7.0-vector-binary-quant § 2). Pre-Pack-2-IMPL the
    production path is byte-equal to the ground-truth SQL so recall =
    1.0; the test exists as the canonical regression gate for the
    bit-KNN + f32 rerank rewrite in P2-IMPL.
  - **AC-019** workload: re-runs AC-013's protocol immediately
    preceding the stress pass (per acceptance.md AC-019 wording),
    captures `baseline_p99`, then runs `AC019_THREADS=8` concurrent
    reader threads × `AC019_QUERIES_PER_THREAD=250` mixed FTS5 +
    vector + canonical reads. Tail latency captured via a bounded
    32-bucket power-of-two `LatencyHistogram` (microseconds) per the
    plan's "no unbounded `Vec<Duration>`" instruction.
  - **Scale knobs.** Canonical scale is 1,000,000 chunk rows / 768-d
    vectors (ADR). The CI runner sets `AC_FULL_SCALE=1` to honor it;
    `AC012_CORPUS_N` / `AC013_CORPUS_N` env vars override per host
    (AC-007a/b runner-pin precedent). Default scale on this aarch64
    Tegra dev runner: AC-012 N=100,000; AC-013 N=50,000. Budgets
    pinned to ADR values; do not relax. **AC-013 budget re-pinned
    2026-05-27 (Pack 2 RED) to p50 ≤ 80 ms / p99 ≤ 300 ms — the
    HITL-locked target for the bit-KNN + f32 rerank reader rewrite
    in P2-IMPL. Canonical-CI N=1M measured 2048 / 2327 ms on the
    f32-brute-force path
    (`dev/plans/runs/0.7.0-PERF-EXP-W4.1-ac013-canonical-output.json`),
    so the new budget is RED at canonical scale until P2-IMPL lands.**
  - **Pack D dev-runner status (aarch64 Linux 5.15-tegra,
    2026-05-05).** AC-012 at default N=100,000: p50=29.7 ms, p99=85
    ms — p50 RED vs ADR 20 ms; p99 GREEN. AC-013 at N=10,000 (full
    AGENT_LONG run not feasible on this host): p50=33 ms, p99=48 ms
    — both GREEN against ADR 50 / 200 ms. AC-013 at N=50,000 not
    measured: vec0 single-row insertion path on this host took
    1,800 s wall-clock to seed 10,000 vectors (≈ 5.5 inserts/sec)
    — engine-surface scaling gap, FLAGGED for orchestrator and Pack 7. AC-019 inherits the AC-013 seed cost; not measured at N=50k.
    Canonical CI x86_64 tier-1 runner re-measurement is required to
    close the perf gates.
  - **Deferral.** AC-012 / AC-013 / AC-019 are **DEFERRED for 0.6.0**
    as of Pack D close (2026-05-05) — paralleling AC-020. Harnesses
    are protocol-complete and `AGENT_LONG`-gated; canonical-runner
    measurement + the vec0 bulk-seed engine-surface gap are early
    Pack 7 work per
    `dev/plans/0.6.0-Phase-9-Pack-7-canonical-perf-measurement.md`.
    0.6.0 ships with these three gates documented as DEFERRED, not
    weakened. Budgets stay pinned at ADR values.
- AC-020 was **DEFERRED for 0.6.0** as of Pack 6.G close (2026-05-04)
  and retired by seq-277 for 0.8.25. AC-081a/b now own absolute batch budgets;
  AC-081c separately owns deterministic reader independence.
  Its historical harness remains compiled but ignored; the active AC-081a/b
  harness is long-run-only and env-gated. The documented read
  mix is 50% vector-only semantic queries (`semantic-*`) and 50% hybrid
  queries (`hybrid-*`) over a pre-drained vector-indexed fixture, 50
  rounds per reader thread. Evidenced by `scripts/check.sh` with
  `AGENT_LONG=1`; `agent-verify.sh` executes only the early-return path
  and is not evidence for the AC.

  Latest measured medians (N=5, current `0.6.0-rewrite` tip, this host
  Linux 5.15-tegra ~3× slower in absolute ms than the Pack 5 reference
  machine): seq=563 ms, conc=161 ms, bound=105 ms, speedup=3.530×
  (required ≥ 5.0× packet rule / ≥ 5.33× test bound). AC-017 + AC-018
  stay green throughout. Best individual run on this host (G.1 run 5):
  seq=503 / conc=118 / speedup=4.263× — single-run only, not a gate.

  **Deferral rationale.** Pack 5 + Pack 6 + Pack 6.G falsified every
  canonical-SQLite lever measurable on the AC-020 read-only fixture
  (mutex track via B.1 / C.1; parse-cost track via E.1; pool-topology
  track via F.0 KEPT but does not close; allocator-arena via G.1
  LANDED INCONCLUSIVE; page-cache via G.3.5 SKIP_G4 — `cache_used` =
  3.35% / `delta_miss_rate` = 0.023% leaves no headroom; WAL atomics +
  checkpoint = 0% under stack-aware classification). Residual
  `page_cache` 6.29% conc share is from `pcache1` mutex acquires on
  every page-fetch (hit-path), which canonical SQLite cannot eliminate
  without `SQLITE_CONFIG_PCACHE2` custom allocator install. That,
  WAL2, reader/writer physical separation, and vendor-SQLite swap
  are all Pack 7 territory — see
  `dev/plans/0.6.0-Phase-9-Pack-5-performance-diagnostics.md` §13.

  These historical AC-020 results remain RED. They were not relabeled passing
  when seq-277 retired the ratio oracle; active 0.8.25 acceptance is AC-081a/b/c.

  Evidence trail:
  - `dev/notes/performance-whitepaper-notes.md` (§4 kept ledger
    incl. F.0 / G.1; §5 reverted ledger; §11 Pack 5 narrative;
    §12 Pack 6 + Pack 6.G synthesis).
  - `dev/plans/0.6.0-Phase-9-Pack-5-performance-diagnostics.md` (DoE
    plan, §12 audit trail, §13 Pack 7 proposed work).
  - `dev/plans/runs/F0-thread-affine-readers-output.json` (F.0
    topology + numbers).
  - `dev/plans/runs/G0-wal-checkpoint-telemetry-output.json` (stack-
    aware symbol classification).
  - `dev/plans/runs/G1-reader-lookaside-output.json` (lookaside
    LANDED INCONCLUSIVE).
  - `dev/plans/runs/G3_5-cache-pressure-telemetry-output.json`
    (page-cache lever falsified).
  - `dev/plans/runs/STATUS.md` (Pack 5 / 6 / 6.G close-state board).

## Component Scaffold Targets

The implementation module tree for `fathomdb-engine/src/` should be:

- `runtime/` for `Engine.open`, `Engine.close`, config, lock lifecycle, and
  open reports
- `writer/` and `reader/` for connection ownership and typed execution
- `migrations/`, `errors/`, `op_store/`, `embedder/`, `scheduler/`, `vector/`,
  `projections/`, `retrieval/`, and `lifecycle/` matching `architecture.md`
- `recovery/` only for engine helpers consumed by the CLI; no SDK recovery
  surface

The existing 0.6.0 scaffold crates (`fathomdb-cli`, `fathomdb-embedder-api`,
`fathomdb-embedder`, and `src/ts`) should be shaped in place rather than
created from scratch.

## 0.8.34 Operational Test Architecture & Coverage Matrix

The table below documents **what gets tested** and **how it gets tested** across
the `0.8.34` (Schema `40`) workspace, release artifacts, external-database exit
path, and `fathomdb-inspector`.

| Surface / Layer | What gets tested | How it gets tested (canonical commands & suites) | Execution tier |
| --- | --- | --- | --- |
| Rust engine, schema, CLI, SDK, MCP | Schema 38/39 -> 40 migrations (`dev/fixtures/golden-0.8.31-schema38.sqlite`, `golden-0.8.32-schema39.sqlite`), hot `Engine::backup()`, bounded `Engine::compact()`, `fathomdb.logical-export/v2` export/import, multi-DB combine safety invariants, retrieval/graph/provenance/erasure/MCP contracts, module boundaries, clippy, rustfmt, ruff, pyright, tsc, markdown/docs | `./scripts/agent-verify.sh` (fast local loop); `AGENT_LONG=1 ./scripts/check.sh` (full evidence gate adding AC-021 60 s window, AC-059b ~1000-iteration cursor race, AC-081a/b absolute read comparison, and `mkdocs build --strict`) | Local dev + `.github/workflows/ci.yml` |
| Concurrency & crash durability | Constrained-CPU / 2-core lock and reader contention; power-cut crash recovery under write/WAL/checkpoint load | `scripts/check-low-core-concurrency.sh`; `dm-flakey` KVM power-cut durability campaign | Local hardware / KVM release gate |
| Python & TypeScript bindings + installed-package consumer smokes | Real installed wheel/npm/crate consumer lifecycles: version pinning, native binary identity, Linux glibc floor, CLI co-install, two-process `write`/`reopen`, trace/explain/refusals, `Engine.backup()` (`.sha256` receipt + snapshot reopen), `Engine.compact(64)`, and conditional Schema 39 -> 40 `migrate=True` upgrade | `scripts/release/smoke/smoke-pypi-wheel.{sh,ps1}` (`registry-python.py` + `src/python/tests/smoke_slice55_installed.py`), `scripts/release/smoke/smoke-npm-package.{sh,ps1}` (`registry-node.mjs`), `scripts/release/smoke/smoke-crates-sdk.sh` (`registry-sdk.rs`), `scripts/release/smoke/smoke-cli-wheel-migrate.{sh,ps1}`; structural & compile checks via `scripts/tests/test_smoke_scripts.sh`, `scripts/tests/test_pypi_smoke_shell.sh`, `scripts/check-release-smoke-sdk-compile.sh`, `scripts/check-release-contract-truth.py`, `scripts/agent-lint-shell.sh` | Local pre-tag + `.github/workflows/release.yml` post-publish |
| Live PostgreSQL + `pgvector` exit parity | End-to-end `fathomdb export --include-vectors` -> manifest SHA-256 verification -> live PostgreSQL + `pgvector` load using the exact DDL and streaming NDJSON + `vectors.f32.bin` (`:.9g`) recipe from `docs/operations/postgres-exit-and-combine.md`; asserts exact parity on active/total counts, named & anonymous (`IS NULL`) lookups, typed JSONB `properties` predicates, and cosine `<=>` top-k vector ordering | `.venv/bin/python scripts/tests/test_postgres_pgvector_parity.py` (supports `FATHOMDB_TEST_PG_DSN` in an isolated temp schema or ephemeral rootless `podman`/`docker` `pgvector/pgvector:pg16` container); offline streaming & multi-DB combine suite in `src/python/tests/test_slice50_postgres_exit_and_combine.py` | Local container / DSN pre-tag gate + `pytest` |
| `fathomdb-inspector` (`src/inspector/`) | Read-only admission & preflight guards, session-worker isolation, records/graph/lexical/vector/scope/operational views, whole-DB hot backup & logical export v2 UI/API, UI comparison/UX helpers, and local release packaging | Rust integration/admission/backup/export: `cargo test -p fathomdb-inspector` (`src/inspector/tests/{cli,launch,worker}.rs`, `src/inspector/tests/integration/*.rs` incl. `admission.rs`, `preflight_guards.rs`, `backup_export.rs`); JS unit tests: `node --test src/inspector/tests/unit/comparison.mjs src/inspector/tests/unit/ux.mjs`; headless Playwright browser tests: `src/inspector/tests/browser/{api,ux,scope,backup-export}.mjs` (and full `src/inspector/tests/browser/` matrix); packaging tests: `python3 -m unittest discover -s src/inspector/tests/tools -p 'test_*.py'` (incl. `test_local_release.py`); local aggregate runner: `src/inspector/tools/local-ci.sh` | Local (`local-ci.sh`) + hosted `inspector-browser-smoke` job in `.github/workflows/ci.yml` |
