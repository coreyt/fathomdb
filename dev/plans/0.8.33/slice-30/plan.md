---
title: FathomDB 0.8.33 Slice 30 Plan — Interfaces Refactor, Contributor Map & Cold-Start Orientation
status: COMPLETE
target_release: 0.8.33
slice: 30
date: 2026-11-29
---

# Slice 30 Plan · `INTERFACES-AND-REPO-MAP` (`0.8.33`)

> **Branch / Worktree:** `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33`
> **Release Posture:** Internal-only hygiene (`R33-02`, `R33-04`); zero product API, runtime, Schema 39, `0.8.32` published truth, or version/tag changes.
> **Depends On:** Slice 20 (`DEV-SEDIMENT-DETOX`) landed (`git ls-files dev/` `<= 375` tracked files; `scripts/check-dev-hygiene.sh` active).
> **Authoritative Inputs:** [plan.md](../plan.md), [scope.md](../scope.md), [slice-3.md](../prework/slice-3.md), [slice-6.md](../prework/slice-6.md), [slice-9-triage.md](../prework/slice-9-triage.md), [RELEASE-AND-SLICE-PLANNING-TEMPLATE.md](../../prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md).

## 1. Goals & Non-Goals

### Goals

1. **Option A `dev/interfaces/` Refactor (`8 -> 16` files):** Extract duplicated cross-language slice logs into `7` shared capability contracts under `dev/interfaces/contracts/*.md`, slim `{rust,rust-sdk,python,typescript}.md` into thin in-place language deltas, slim `cli.md`, reorganize `wire.md`, split `mcp.md` + `mcp-tools.md`, and add an index `dev/interfaces/README.md`. Keep every file strictly `<= 35,840 B` (`35 KiB`), targeting `<= 28 KiB` (`cli.md <= 30 KiB`), with zero broken tests or authority pins.
2. **Enforce `<= 35 KiB` Interface Hygiene Guard:** Activate the `35,840 B` per-file byte cap (plus recursive `status:` frontmatter checks) across `dev/interfaces/**/*.md` in `scripts/check-dev-hygiene.sh` via TDD.
3. **Refresh Contributor Map & Close Checklist Omissions:** Refresh `tools/docs/README.md`, `dev/README.md`, `dev/ROADMAP.md`, root `ROADMAP.md`, `dev/design/README.md`, `dev/plans/README.md`, `dev/plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md`, and `dev/traceability.md`/`dev/test-plan.md` banners; repair broken `docs/operations/worktree-consolidation.md` line 80; retire or compact `dev/DOC-INDEX.md`; close all `8` omitted registries/pins in `dev/design/cross-cutting-change-checklist.md`; and add a **Cold-Start Task Router** to `AGENTS.md` (`<= 300` lines).
4. **Prove `<= 4`-Read Cold-Start Orientation:** Pass an objective fresh-subagent acceptance test starting solely from `AGENTS.md` and enumerating 100% of Schema + SDK + parity + doc touchpoints in `<= 4` file reads with zero misses.

### Non-Goals

- No product API, runtime, or Schema 39 behavior changes; no Axis-W bump or `v0.8.33` tag.
- No public OSS documentation overhaul, MkDocs theme/diagram/recipe rollout, or Rust `1.95 -> 1.100` MSRV upgrade (preserved in [rolled-forward-public-oss-scope.md](../rolled-forward-public-oss-scope.md)); `0.8.32` truth in `scripts/check-public-doc-truth.py` remains untouched.
- No Option B pointer-stub relocation (`T-33` rejected in [slice-9-triage.md](../prework/slice-9-triage.md)).
- No dead `scripts/` bulk retirement or Rust test-binary grouping (deferred to Slices `40` and `50`).

## 2. Draft Needs, Requirements & Acceptance Criteria

| ID | Scope | Requirement | Falsifiable Acceptance Criterion |
| --- | --- | --- | --- |
| `S30-AC-01` | `R33-04` | Option A `dev/interfaces/` layout (`8 -> 16` files) | All `16` files exist (`README.md`, `7` `contracts/*.md`, `4` deltas, `cli.md`, `wire.md`, `mcp.md`, `mcp-tools.md`); every file `<= 35,840 B` (targets `<= 28 KiB`, `cli.md <= 30 KiB`); `dev/` total `< 400` files and `< 10 MiB`. |
| `S30-AC-02` | `R33-04` | Interface tests, authority & facts preserved | `test_slice70_embedding_docs_contract.sh`, `test_interfaces_doc.py`, `check-design-lifecycle.py`, and `check-architecture-authority.py` exit `0`; stale `PROPOSED / NOT SIGNED`, `"29 governed types"`, and `48 -> 49` error-count drift across `typescript.md`/`wire.md`/`rust-sdk.md`/`python.md` removed. |
| `S30-AC-03` | `R33-03`, `R33-04` | TDD `<= 35 KiB` hygiene guard | `scripts/tests/test_check_dev_hygiene.sh` RED `35,841 B` and nested `dev/interfaces/contracts/` missing-`status:` fixtures fail loudly; GREEN `scripts/check-dev-hygiene.sh` enforces `<= 35,840 B` + recursive `status:` across `dev/interfaces/**/*.md` and passes on refactored `dev/interfaces/`. |
| `S30-AC-04` | `R33-02`, `R33-04` | Stale doc refresh, `DOC-INDEX` & `docs/` repair | Refreshed docs + `docs/operations/worktree-consolidation.md` line 80 fix + compacted `<= 2 KiB` `dev/DOC-INDEX.md` pass `agent-lint-md.sh`, `agent-lint-docs.sh`, `check-public-doc-truth.py`, `test_public_doc_truth.sh`, `lychee --offline`, explicit unignored `lychee --offline --config /dev/null --no-progress 'dev/interfaces/**/*.md' dev/design/README.md dev/design/cross-cutting-change-checklist.md dev/test-plan.md`, and `mkdocs build --strict`. |
| `S30-AC-05` | `R33-04` | Complete checklist & `AGENTS.md` router | `dev/design/cross-cutting-change-checklist.md` closes all `8` omitted registries; `AGENTS.md` stays `<= 300` lines (target `<= 215`) and passes `python3 scripts/check-agents-md-paths.py --root .`. |
| `S30-AC-06` | `R33-04` | Cold-start `<= 4`-read proof | Fresh read-only `research` subagent starting solely from `AGENTS.md` enumerates 100% of Schema + SDK + parity + doc touchpoints in `<= 4` `read_file` calls with zero misses. |

## 3. Architecture & Draft Design

### 3.1 Option A `dev/interfaces/` Refactor (`8 -> 16` Files)

Consolidate `473.8 KB` of duplicated chronological `(0.8.xx Slice yy)` sections across `{rust,rust-sdk,python,typescript}.md` into three clean layers while keeping all `7` canonical filenames non-stub at top level:

| Target File | `status:` | Target Size | Owned Surface & Preserved Pins |
| --- | --- | ---: | --- |
| `dev/interfaces/README.md` | `ACTIVE` | `~3 KiB` | Capability-to-contract routing matrix, language-delta index, `docs/generated/sdk-operation-map.md` pointer, `<= 35,840 B` policy. |
| `dev/interfaces/contracts/open-config.md` | `locked` | `<= 24 KiB` | Schema 39 open boundary, `EP-07` open-without-create, `EP-01` visibility state, `ScopePolicy`, `SyncMode`, `EngineConfig`, TC-5 / default embedder admission, `OpenReport`, vector open errors, `release_models`. |
| `dev/interfaces/contracts/write-actuate.md` | `locked` | `<= 24 KiB` | `PreparedWrite`, `write_with_options` bulk mode, `ingest_with_extractor`, `consolidate_with_provider`, versioned provenance, source deps, atomic `actuate`, closure, validity windows, inline properties, `put_latest_state`, scope isolation. |
| `dev/interfaces/contracts/projections.md` | `locked` | `<= 26 KiB` | Separate from `search-filter.md` (`23.5 KB` baseline in `rust.md`): `ProjectionSpec`, `ProjectionRole`, `ProjectionDelta`, `configure_projections`, nested-source projections, `DenseReadiness`, status/generation reads, `search_projected_text`. |
| `dev/interfaces/contracts/search-filter.md` | `locked` | `<= 26 KiB` | `search`, `search_text_only`, `Filter`/`Predicate`, `read.*` namespace, `ReadView`, `1..=100` limits, `SearchResult`, EP-17 snippets, stop words, `pack_context`, filtered body FTS, stored-head coverage, `SearchHints`. |
| `dev/interfaces/contracts/graph-evidence.md` | `locked` | `<= 24 KiB` | `graph.{expand,neighbors,search_expand}`, strict endpoint integrity, traversal predicates, fused seeding, `as_of` graph reconstruction, `freeze_read_context`, `search_frozen`, additive stability, evidence resolution, `GraphArm`. |
| `dev/interfaces/contracts/erasure-maintenance.md` | `locked` | `<= 16 KiB` | Public recovery-name-free posture, `purge`, `erase_source`, purge lineage, `queue_physical_erasure`, `physical_erasure_{policy,status}`, `withdraw_queued_erasure`, `begin_erasure_maintenance`. |
| `dev/interfaces/contracts/errors.md` | `locked` | `<= 18 KiB` | Links `dev/design/errors.md` (`49` shared classes = `1` base + `48` leaf), `EngineOpenError`/`EngineError` categories, SDK `ErrorKind`, vector/scope/endpoint/maintenance mappings. |
| `dev/interfaces/rust.md` | `locked` | `<= 24 KiB` | `fathomdb` facade (`GOVERNED_SURFACE_ALLOWLIST` **`45`** types — fix stale `29` at line 498; `20` operator types), `#[non_exhaustive]`, `` `visible_cuda_devices: Vec<CudaVisibleDevice>` ``, ``A forced-CUDA failure remains `EngineOpenError::EmbedDevicePolicy` ``, remove stale `PROPOSED / NOT SIGNED` (lines 1105, 1522); `current-owner-authority.json` pinned. |
| `dev/interfaces/rust-sdk.md` | `locked` | `<= 18 KiB` | `ADR-0.8.27` boundary, `snake_case`/`Result`/`Default` option rules, `read`/`graph`/`admin` namespaces, feature flags, fix `48 -> 49` error classes, delta table into `contracts/`. |
| `dev/interfaces/python.md` | `locked` | `<= 22 KiB` | GIL/blocking rules, `TypedDict`/`@dataclass`, `.pyi` stub note, `` `visible_cuda_devices: tuple[CudaVisibleDevice, ``, `Forced CUDA is an open error, never a CPU report.`, `default-embedder` + `test-hooks` lines, remove stale `PROPOSED / NOT SIGNED` (lines 660, 1158), fix `48 -> 49` error classes. |
| `dev/interfaces/typescript.md` | `locked` | `<= 22 KiB` | Promise/async rules, `camelCase`, `FathomDbError.code`, `` `visibleCudaDevices: readonly CudaVisibleDevice[]` ``, `Forced CUDA is an open rejection, never a CPU report.`, `default-embedder` + `test-hooks` lines, remove stale `PROPOSED / NOT SIGNED` (lines 567, 1210), fix `48 -> 49` error classes. |
| `dev/interfaces/cli.md` | `locked` | `<= 30 KiB` | `doctor` (17 verbs), `recover`, `migrate`, exit codes, JSON wrapping; **verbatim** 12-row `doctor gpu` matrix + all 14 normative strings checked by `test_slice70_embedding_docs_contract.sh`; delegates open/erasure/error theory to `contracts/`. |
| `dev/interfaces/wire.md` | `locked` | `<= 26 KiB` | Reorganized by on-disk layout (`SCHEMA_VERSION = 39`, `TABLE_MANIFEST` 36 tables, `migrate` boundary, `0x53 0x39` frozen trailers, projection/evidence/graph/scope tokens, fix `48 -> 49` error classes) rather than 16 chronological headers. |
| `dev/interfaces/mcp.md` | `locked` | `<= 26 KiB` | §1 Launch, §2 JSON Config + `SC-01`–`SC-10`, §5 Continuations / `frozen_context`, §6 Errors, §7 Embedded Rust `Adapter` API (`current-owner-authority.json` pinned). |
| `dev/interfaces/mcp-tools.md` | `locked` | `<= 26 KiB` | §3 Common args, envelope, compact text grammar, hints vocabulary, field census; §4 Tools (`7` read + `2` opt-in write); sync `field_census.rs` comment to cite `mcp-tools.md`. |

- **Relative cross-links:** Every link from `dev/interfaces/contracts/*.md` to `dev/adr/` or `dev/design/` MUST use two parent hops (`../../adr/`, `../../design/`).
- **Regex pins (`src/python/tests/test_interfaces_doc.py`):** Both `python.md` and `typescript.md` MUST preserve phrases matching `compiled with [^\n]{0,40}default-embedder` and `test-hooks[^\n]{0,80}(do not|don't|never)[^\n]{0,40}(ship|exist|installed|present)`.
- **Operation signature delegation:** Exhaustive 58-operation signature blocks delegate to `src/conformance/governed-operation-parity.json` and `docs/generated/sdk-operation-map.md`.
- **Headroom margin:** Every file stays `<= 35,840 B` (`>= 5.1 KiB` margin on `cli.md`; `>= 7.1 KiB` margin on `<= 28 KiB` contracts/deltas/MCP).

### 3.2 Checklist Closure, Stale Doc Refresh & Link Repairs

Close all **`8` omitted registries and hardcoded pins** in `dev/design/cross-cutting-change-checklist.md` (§1–§3 + inline `dev/interfaces/contracts/` routing table):

1. **`fathomdb` crate facade allowlist:** `src/rust/crates/fathomdb/src/lib.rs`, `tests/governed_surface.rs` (`GOVERNED_SURFACE_ALLOWLIST` 45 types), `tests/reexports.rs`, `tests/no_recovery_surface.rs`.
2. **Python native stub & boundary SHA-256:** `src/python/fathomdb/_fathomdb.pyi`, `src/python/tests/python_surface_additions.json` (`native_stub_sha256`), `test_slice130_package_boundary.py`, `test_sdk_surface_parity_oracle.py`, `test_surface.py`.
3. **Rust SDK compile pin & TypeScript parity allowlists:** `src/rust/crates/fathomdb-sdk/tests/surface.rs`, `src/ts/tests/sdk-surface-parity.test.ts` (`ENGINE_NON_COMMAND`, `PACKAGE_NON_COMMAND`, `58/58` assertion), `src/ts/tests/surface.test.ts`.
4. **Scripted parity exclusions & pin tests:** `scripts/check-sdk-surface-parity.py` (`RUST_NON_COMMAND`, `RUST_QUALIFICATION_DIAGNOSTICS`, `RUST_ENGINE_TRAITS`, `RUST_NAMESPACE_FILES`), `scripts/tests/test_check_governed_surface_pin.sh` (`97`/`5`/`5`/`2`), `scripts/tests/test_check_sdk_surface_parity.py` (`97`/`58`).
5. **Schema helpers, crate README, projections, Inspector & CLI:** `fathomdb-schema/src/lib.rs` (`MIGRATIONS`, `FTS5_VIRTUAL_TABLES`, `BUILTIN_NON_VISIBILITY_TRIGGERS`), `tests/step39_scope_schema.rs`, `fathomdb-schema/README.md`, `fathomdb-engine/src/projection_registry.rs`, `tests/slice50_logical_export_and_rebuild.rs`, `src/inspector/tests/integration/{admission,scope}.rs`, `fathomdb-cli/src/lib.rs` (`migrate`/`doctor`), `dev/design/migrations.md`.
6. **Full 7-layer typed error taxonomy chain:** `dev/design/errors.md` (`49` classes = `1` base + `48` leaf) -> `src/rust/crates/fathomdb-engine/src/errors.rs` + `fathomdb-engine/tests/error_taxonomy.rs` -> `fathomdb-sdk/src/error.rs` (`ErrorKind`) + `fathomdb-sdk/tests/surface.rs` (`SHARED_ERROR_CLASSES: [&str; 49]`) -> `fathomdb-py/src/errors.rs` + `src/python/fathomdb/{errors,__init__}.py` -> `fathomdb-napi/src/errors.rs` + `src/ts/src/{errors,index}.ts` -> `fathomdb-cli/src/lib.rs` -> `fathomdb-mcp/src/error.rs` -> `dev/interfaces/contracts/errors.md`, `cli.md`, `mcp.md`, `docs/reference/errors.md`.
7. **Generated SDK operation map:** `docs/generated/sdk-operation-map.md` (`python3 scripts/generate-public-docs.py --write`) cross-linked in §2.
8. **Refactored `dev/interfaces/` paths:** Explicitly enumerate `dev/interfaces/README.md`, all `7` concrete `dev/interfaces/contracts/{open-config,write-actuate,projections,search-filter,graph-evidence,erasure-maintenance,errors}.md` filenames, and `dev/interfaces/mcp-tools.md` across §1–§3 so cold-start readers never guess a filename.

Refresh stale docs and repair broken links atomically (leaving `97`/`58` governed pins and `0.8.32` `PUBLIC_DOCS` truth untouched):

| Target File | Exact Update & Guard |
| --- | --- |
| `tools/docs/README.md` | Replace `0.6.0` pre-GA copy with current `0.8.32` local MkDocs preview/strict-build workflow. |
| `dev/README.md` | Align tree to post-Slice-20 `dev/`, link `dev/agent-memory/README.md`, `design/cross-cutting-change-checklist.md`, `interfaces/README.md` + `contracts/`, `RELEASE-AND-SLICE-PLANNING-TEMPLATE.md`; drop retired Steward/Orchestrator pointers; update Inspector `0.8.32` note; **preserve** `(design/fathomdb-data-plane-architecture-v2.md)`. |
| `dev/ROADMAP.md` & `ROADMAP.md` | Slim `dev/ROADMAP.md` (`439 L -> ~150 L`); sync both to `0.8.32` published, `0.8.33` internal hygiene, OSS rolled forward, `0.8.34`/`0.8.35` planned; keep `dev/hygiene-roadmap.md` and `lychee` links valid. |
| `dev/design/README.md` | Already updated to Slice 20's `25`-doc table in `document-lifecycle.json`; add `dev/interfaces/README.md` and `dev/interfaces/contracts/` links while **preserving** `(fathomdb-data-plane-architecture-v2.md)`. |
| `dev/plans/README.md` & `dev/plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md` | Replace `0.8.4`/`0.8.27`/append-only/`dev/DOC-INDEX.md` narrative with post-Slice-20 hygiene rules & `scripts/release-current.py`; update `0.8.32` published / `0.8.33` internal hygiene / OSS rolled forward while keeping `lint-plan-anchors.sh` green. |
| `dev/traceability.md` & `dev/test-plan.md` | Refresh applicability banners (`0.8.28`/`format36` and `format37`/`plan-0.8.29`) -> `0.8.32` / Schema 39 (`dev/plans/0.8.32/plan.md`), keeping `check-traceability-contracts.py` green. |
| `docs/operations/worktree-consolidation.md` | Remove broken `dev/design/worktree-semantic-triage-codex-prompt.md` + nonexistent `worktree-semantic-triage.py` steps at lines 61–102 (route directly to manual owner-map triage per `dev/design/worktree-branch-consolidation.md`; lines 407–408 remain valid). |
| `docs/reference/{index,mcp}.md` | Lightly add `dev/interfaces/README.md`, `contracts/*.md`, and `mcp-tools.md` pointers while preserving `0.8.32` `PUBLIC_DOCS` truth (`check-public-doc-truth.py` + `test_public_doc_truth.sh`). |
| `dev/DOC-INDEX.md` | Compact to a `<= 2 KiB` valid-markdown redirect table (keeping `scripts/repo-prune/bin/context-clarity.sh` & `test_md_generators.sh` green until Slice 40 retires `repo-prune/bin/`). |

### 3.3 `AGENTS.md` Cold-Start Task Router

Add a compact **Cold-Start Task Router** under `§ 0` / `§ 9` (`~14` lines, keeping `AGENTS.md <= 215` lines and strictly `<= 300`) and update `§ 9` Interfaces to cite `dev/interfaces/README.md`, `dev/interfaces/contracts/`, and `dev/interfaces/{rust,rust-sdk,python,typescript,cli,wire,mcp,mcp-tools}.md`:

| Task Type | First Stop | Contracts & Language Deltas | Primary Verification |
| --- | --- | --- | --- |
| Schema / table / migration | `dev/design/cross-cutting-change-checklist.md` (§1) | `dev/interfaces/wire.md`, `dev/design/migrations.md` | `cargo test -p fathomdb-schema` |
| Governed SDK op / option / error | `dev/design/cross-cutting-change-checklist.md` (§2) | `dev/interfaces/README.md` -> `dev/interfaces/contracts/` -> delta (`{rust,rust-sdk,python,typescript}.md`) | `scripts/check-sdk-surface-parity.py`, `scripts/check-governed-surface-pin.sh` |
| CLI / MCP / boundaries / release | `dev/design/cross-cutting-change-checklist.md` (§3–§7) | `dev/interfaces/{cli,mcp,mcp-tools}.md`, `dev/interfaces/README.md` | `scripts/agent-lint.sh`, `scripts/check-public-doc-truth.py` |

- `scripts/check-agents-md-paths.py` verifies every non-glob backticked path and brace expansion in `AGENTS.md` resolves on disk (`dev/interfaces/contracts/` and the brace-expanded 8 top-level files all resolve cleanly).

## 4. Prerequisites Discovered

1. **Slice 20 post-condition:** Confirm `git ls-files dev/ | wc -l` is `<= 375` at Slice 30 start (headroom for `+8` `dev/interfaces/` files + Slice 30–60 plans under `< 400`), `scripts/check-dev-hygiene.sh` exists, `dev/hygiene-roadmap.md` rename landed, and `dev/design/document-lifecycle.json` + `current-owner-authority.json` are already consolidated to `<= 25` maintained docs.
2. **`dev/DOC-INDEX.md` vs. `context-clarity.sh`:** `scripts/tests/test_md_generators.sh` runs `scripts/repo-prune/bin/context-clarity.sh`, which reads `wc -c <"dev/DOC-INDEX.md"`. Verify at Slice 30 start whether Slice 20 retired `test_slice10_preparation.py` and whether `context-clarity.sh` is still wired in `scripts/agent-test.sh`; `git rm dev/DOC-INDEX.md` only if `context-clarity.sh` is gone/updated, otherwise compact to `<= 2 KiB` until Slice 40.
3. **`lint-plan-anchors.sh` active-plan guard:** Updating or superseding `dev/plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md` must leave `>= 1` `ACTIVE` top-level `dev/plans/*.md` with `>= 1` verified `` `sym` in `path` `` citation.
4. **`docs/operations/worktree-consolidation.md` lines 407–408:** Confirm whether Slice 20 retained `dev/design/worktree-branch-{consolidation,consolidator}.md` or repointed those links to `release/0.8.32` before fixing line 80.
5. **Worktree tooling:** Confirm checkout-owned `.venv`, `node_modules/.bin/markdownlint-cli2`, `lychee`, and writable `/tmp` (or `AGENT_LOG_DIR`) before running gates.

## 5. TDD Implementation & Verification Plan

### 5.1 TDD Size Guard (`scripts/check-dev-hygiene.sh`)

1. **RED:** Extend `scripts/tests/test_check_dev_hygiene.sh` with fixture arms writing a `35,841 B` synthetic `.md` file under `dev/interfaces/contracts/` and a nested `dev/interfaces/contracts/missing-status.md` lacking YAML frontmatter `status:` in isolated temp repo copies, asserting non-zero exit with clear diagnostics; confirm RED fails on the `35,841 B` fixture before enabling the cap.
2. **GREEN:** Complete the Option A `dev/interfaces/` refactor so every real file is `<= 35,840 B`, then activate recursive `<= 35,840 B` (`35 KiB`) per-file enforcement across `dev/interfaces/**/*.md` inside `scripts/check-dev-hygiene.sh`; verify GREEN on both fixtures and the real repository (`Arm 11`).

### 5.2 Ordered Execution Sequence

1. Author `dev/interfaces/README.md`, `7` `dev/interfaces/contracts/*.md` (`../../adr/` & `../../design/` relative links), thin `{rust,rust-sdk,python,typescript}.md`, slimmed `cli.md`, reorganized `wire.md`, and split `mcp.md` + `mcp-tools.md` (plus optional `field_census.rs` comment sync); confirm `wc -c dev/interfaces/*.md dev/interfaces/contracts/*.md` is `<= 35,840 B` per file and `bash scripts/tests/test_check_dev_hygiene.sh` passes.
2. Close all `8` omitted registries/pins in `dev/design/cross-cutting-change-checklist.md`.
3. Refresh stale contributor docs (`tools/docs/README.md`, `dev/README.md`, `dev/ROADMAP.md`, `ROADMAP.md`, `dev/design/README.md`, `dev/plans/README.md`, `0.8.20-0.9.0-PROGRAM-SEQUENCING.md`, `dev/traceability.md`, `dev/test-plan.md`), repair `docs/operations/worktree-consolidation.md` line 80 (+ `docs/reference/{index,mcp}.md`), and retire/compact `dev/DOC-INDEX.md`.
4. Add the Cold-Start Task Router and updated `dev/interfaces/` paths to `AGENTS.md` (`<= 300` lines).

### 5.3 Cold-Start Orientation Acceptance Test (`<= 4` Reads, Zero Misses)

Dispatch a fresh read-only `research` subagent (zero Slice 30 context) given **only** `AGENTS.md` and asked to enumerate all workspace touchpoints (files, registries, tests, pins, docs) for adding a **new Schema table/column plus a new governed SDK operation, option, and error class** in **at most 4 `read_file` calls** (zero `grep`/`glob`/`run_command` discovery). Pass requires `<= 4` reads and **100% recall (`0` misses)** across this rubric:

| Read Step | Expected File | Required Touchpoints Enumerated (Zero-Miss Rubric) |
| --- | --- | --- |
| **Read 1** | `AGENTS.md` | Task Router routes directly to `dev/design/cross-cutting-change-checklist.md` (§1 & §2), `dev/interfaces/wire.md`, and `dev/interfaces/contracts/`. |
| **Read 2** | `dev/design/cross-cutting-change-checklist.md` | **Schema/Engine/CLI/Inspector:** `TABLE_MANIFEST`, `SCHEMA_VERSION`, `MIGRATIONS`, `FTS5_VIRTUAL_TABLES`, `BUILTIN_NON_VISIBILITY_TRIGGERS`, `step39_scope_schema.rs`, `fathomdb-schema/README.md`, `ExportClass` (`export_manifest.rs`), `logical_export.rs`, `slice50_logical_export_and_rebuild.rs`, `slice38_erasure_and_audit.rs`, `projection_registry.rs`, `frozen_read.rs`, `projection_generation.rs`, `src/inspector/src/admission.rs`, `src/inspector/tests/integration/{admission,scope}.rs`, `fathomdb-cli/src/lib.rs`, `dev/design/migrations.md`.<br>**SDK/Parity/Pins/Errors/Docs:** `fathomdb` (`src/lib.rs`, `governed_surface.rs`, `reexports.rs`, `no_recovery_surface.rs`), `fathomdb-sdk` (`src/error.rs`, `tests/surface.rs`), `fathomdb-py` + `_fathomdb.pyi` + `python_surface_additions.json` + `src/python/fathomdb/{errors,__init__}.py` + `test_slice130_package_boundary.py` + `test_sdk_surface_parity_oracle.py` + `test_surface.py`, `fathomdb-napi` + `src/ts/src/{errors,index}.ts` + `sdk-surface-parity.test.ts` + `surface.test.ts`, `fathomdb-mcp` (`config.rs`, `error.rs`), `fathomdb-engine/src/errors.rs` + `error_taxonomy.rs`, `governed-operation-parity.json`, `governed-surface-allowlist.json`, `governed-surface-pin.json`, `check-sdk-surface-parity.py` (`RUST_*` sets) + `test_check_governed_surface_pin.sh` + `test_check_sdk_surface_parity.py`, concrete `dev/interfaces/contracts/*.md` names, `docs/generated/sdk-operation-map.md`, `docs/reference/errors.md`, `docs/compatibility/index.md`, `check-public-doc-truth.py`. |
| **Read 3** | `dev/interfaces/wire.md` | On-disk `SCHEMA_VERSION = 39`, `TABLE_MANIFEST`, `migrate` boundary, `0x53 0x39` frozen trailers, error count (`49`). |
| **Read 4** | `dev/interfaces/contracts/<capability>.md` *(or `dev/interfaces/README.md`)* | Shared contract (`errors.md` / `write-actuate.md` / `search-filter.md`) plus explicit pointers to `{rust,rust-sdk,python,typescript,cli}.md`. |

### 5.4 Proportional Verification & Closeout

```bash
bash scripts/tests/test_check_dev_hygiene.sh
bash scripts/check-dev-hygiene.sh
bash scripts/agent-lint.sh
./scripts/agent-lint-md.sh
./scripts/agent-lint-docs.sh
lychee --offline --config /dev/null --no-progress 'dev/interfaces/**/*.md' dev/design/README.md dev/design/cross-cutting-change-checklist.md dev/test-plan.md
python3 scripts/check-public-doc-truth.py
bash scripts/tests/test_public_doc_truth.sh
python3 scripts/generate-public-docs.py --check
bash scripts/tests/test_slice70_embedding_docs_contract.sh
.venv/bin/pytest -q src/python/tests/test_interfaces_doc.py
python3 scripts/tests/test_check_agents_md_paths.py
bash scripts/tests/test_check_design_lifecycle.sh
bash scripts/tests/test_check_architecture_authority.sh
bash scripts/tests/test_md_generators.sh
./scripts/agent-typecheck.sh
cargo check --workspace --all-targets --locked
cargo test -p fathomdb-mcp --test field_census
bash scripts/check-release-smoke-sdk-compile.sh
bash scripts/check-module-boundaries.sh
python3 scripts/check-sdk-surface-parity.py
./scripts/agent-verify.sh --tier=fast
mkdocs build --strict
git ls-files dev/ | wc -l && wc -l AGENTS.md
```

- Pass independent `ROLE_REVIEWER` (`TIER_DEEP`) adversarial review (`VERDICT: APPROVE`), record all verification receipts in `dev/plans/0.8.33/slice-30/status.md`, and commit on `dev/0.8.33`.
