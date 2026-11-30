---
title: FathomDB 0.8.34 Prework Slice 6 — Stale Documentation Forensics
status: DRAFT
target_release: 0.8.34
date: 2026-11-30
---

# Prework Slice 6 — Stale Documentation Forensics (`0.8.34`)

Read-only audit executed on `/mnt/data/worktrees/fathomdb-0.8.34` (`HEAD` `b454b9534ec6b80a7aa09d36d0bd41c7761848aa`, `dev/0.8.34`).

---

## 1. Specific Questions Check

### Q1. Does `docs/operations/` still reference `worktree-consolidation.md` or outdated migration/no-migration rules from `ADR-0.8.26`?

**Yes — both:**

- **`worktree-consolidation.md` in public `docs/`:**
  - `docs/operations/worktree-consolidation.md` (`365` lines) documents the internal repository git tool `scripts/worktree-consolidator.py` as public operator documentation, and links out to `dev/design/worktree-branch-consolidation.md` and `dev/design/worktree-branch-consolidator.md` (lines `364–365`, both classified `"class": "proposal"` in `dev/design/document-lifecycle.json:275–290`; `worktree-branch-consolidator.md:161` further references non-existent `dev/design/worktree-consolidator-retirement-proofs-design.md`).
  - Publicly linked from `docs/operations/index.md:25–27`, `docs/index.md:69–70`, and `mkdocs.yml:40`. (`dev/notes/production-readiness/PATH-TO-PRODUCTION-CHECKLIST.md:146–147,183` already logged `QW-08` to move it out of `docs/operations/` into `dev/`.)
  - Similarly, `docs/operations/tegra-pages-publication.md` is an internal release-engineering publication runbook (`0.8.32`-pinned) living in public `docs/operations/`.
- **Outdated `0.8.32` / Schema `39` / pre-`0.8.34` migration & ops posture in `docs/operations/`:**
  - `docs/operations/index.md:3–15,38–45,104–162`: Scoped to `0.8.32` (Schema `39`), retains the unqualified single-scope/single-agent default, documents only offline `fathomdb doctor safe-export` + manual `recover --rebuild-projections` + `--rebuild-vec0` for backup/restore (no in-process `Engine::backup` via `VACUUM INTO`, no `auto_vacuum = INCREMENTAL` / `Engine::compact` / `doctor compact`, no `--resume` / `--unbounded` `doctor data-plane-integrity`, no streaming `fathomdb export` / `import` `v2`, and no Postgres+`pgvector` exit or multi-DB combine guides).
  - `docs/operations/integrity-inspection.md:10–22,62–81` and `docs/operations/erasure.md:188,227–233`: Pin `0.8.32` / Schema `39` exact-version admission and only `38 -> 39` / chained `37 -> 38 -> 39` `fathomdb migrate`, stating *"earlier stores are refused with no automatic migration or in-place opt-in"* (`erasure.md:231–232`) — predating `0.8.34`'s standing `37+ -> 40` chain, `--plan` / `--allow-current` / `--restore`, and `fathomdb export`/`import`.

### Q2. Does `AGENTS.md` § 10 ("No data migrations") conflict with `0.8.34`'s versioned migration contract?

**Yes — directly:**

- `AGENTS.md:166` (§ 10 Forbidden patterns) states:
  > **No data migrations** in managed-vec projection releases — schema additions are additive ALTERs, never `INSERT…SELECT` across legacy tables. Enforced by `scripts/agent-lint-migrations.sh` in the lint verb (`dev/design/migrations.md`).
- That blanket rule blocks tested, versioned Tier A/Tier B schema/data migrations and conflicts with `0.8.34` (`R34-01` in `dev/plans/0.8.34/plan.md:44`, `dev/plans/0.8.34/scope.md:28–30`, and `dev/design/schema-management/design.md:40–50,260–271`).
- In addition, `scripts/agent-lint-migrations.sh` -> `scripts/agent-lint-migrations.py:12` currently scans `src/rust/crates/fathomdb-schema/migrations/*.sql` (`11` legacy `001..013.sql` files that are disconnected from the live Rust `MIGRATIONS` / `STEP_*_SQL` constants in `src/rust/crates/fathomdb-schema/src/lib.rs`, as noted in `src/rust/crates/fathomdb-schema/tests/slice25_logical_id_pin.rs:558`).
- Updating `AGENTS.md` § 10 must happen alongside the `0.8.34` partial-supersession ADR (`supersedes_in_part: dev/adr/ADR-0.8.26-breaking-v1-contract-and-fresh-database-boundary.md`), `dev/design/migrations.md`, `dev/design/schema-management/design.md`, and the Rust-backed `agent-lint-migrations` replacement (`dev/design/schema-management/design.md` § 7.2).

### Q3. What stale items in `dev/plans/0.8.33/rolled-forward-public-oss-scope.md` are still open vs already fixed?

| Scope Item (`0.8.33` rolled-forward doc) | Status | Evidence in Current Checkout |
| --- | --- | --- |
| **§1 Stray root files removal** (`0.8.23-release-todo.md`, `CORPUS-01-*`, `plan-slice-85-*`) | **Fixed** | Absent from repo root (`0.8.33` Slice 10, `4880aeeda`). |
| **§1 Streamline `dev/`** (`< 400` files, `< 10 MB`; `≤ 25` maintained `dev/design/` docs; `dev/interfaces/` capability refactor; `check-dev-hygiene.sh`; `≤ 4`-read Cold-Start Router) | **Mostly Fixed** | `scripts/check-dev-hygiene.sh` passes (`372` tracked `dev/` files, `7.25 MiB`); `dev/design/` has `25` maintained docs; `dev/interfaces/` refactored into `contracts/*.md` + thin language/surface files (`<= 14 KB` each); `AGENTS.md:17–23` + `dev/design/cross-cutting-change-checklist.md` updated. **Remaining gaps:** historical `dev/plans/runs/STATUS-0.8.{20..32}.md` (`12` files) retained; `dev/hygeine-roadmap.md` filename typo fixed to `dev/hygiene-roadmap.md`, but its *contents* remain stale from `2026-10-09` (`0.8.28` risk table). |
| **§1 Standard public OSS root files** (`CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, GitHub issue/PR templates, compelling root `README.md`) | **Open** | None of `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `.github/ISSUE_TEMPLATE*`, or `.github/PULL_REQUEST_TEMPLATE*` exist; `README.md` is still the `0.8.32` technical summary. |
| **§2 Rich auto-documentation pipeline** (`generate-public-docs.py` for rustdoc/Python/TS/CLI `--help`/MCP schemas + CI freshness) | **Open** | `scripts/generate-public-docs.py` still generates only the two name-only tables (`docs/generated/sdk-operation-map.md`, `docs/generated/contributor-map.md`) with hardcoded `0.8.32` GitHub URLs (`line 18`). |
| **§2 `mkdocs.yml` theme + search + Mermaid/SVG rendering** | **Open** | `mkdocs.yml:6–7` still uses plain `theme: name: mkdocs` with no Mermaid/diagram renderer. |
| **§3 Engine internals public docs** (`docs/architecture/` replacing raw GitHub links into `dev/design/`) | **Open** | `docs/architecture/` does not exist; `docs/` still links directly to `dev/design/`, `dev/interfaces/`, `dev/notes/`, and `dev/plans/`. |
| **§4 SDK docs** (`fathomdb-cli` PyPI, CUDA/CE, `use_graph_arm`, mixed-`source_id` atomicity; legacy `ingest_with_extractor` framing; package-local agent docs) | **Mixed** | `fathomdb-cli` PyPI, CUDA/CE, `use_graph_arm` seeding, and mixed-`source_id` atomicity are already documented in `docs/install/python.md`, `docs/reference/{cli,python-api,typescript-api,rust-api,rust-sdk}.md`, `docs/compatibility/index.md`. **Still open:** `docs/guides/extractor-provenance.md` does not label `ingest_with_extractor` as legacy/non-provenanced or guide governed agents to `Engine.actuate` + `WriteProvenanceV1`; package-local agent docs remain open. |
| **§4 MCP docs** (`docs/mcp/`, host setup for Claude Desktop/Cursor/Hermes/OpenClaw, token budgets, troubleshooting) | **Mixed** | `docs/guides/mcp-server.md` and `docs/reference/mcp.md` already cover read+write tools, `SC-01`–`SC-10`, frozen evidence, and error classes. **Still open:** no `docs/mcp/` host setup guides (Claude Desktop, Cursor, Hermes, OpenClaw), no token-budget/troubleshooting guide, and single-agent default guidance unrelaxed. |
| **§4 Inspector docs** (integrate `docs/inspector/` into `mkdocs.yml` covering `0.8.31`/`0.8.32` `properties`, history, `scope`) | **Mostly Fixed (1 contradiction)** | Integrated in `mkdocs.yml:64–76`; `index.md`, `ROADMAP.md`, `getting-started/index.md`, `reference/index.md`, `operations/index.md` cover `0.8.32` / Schema `39`, **but `docs/inspector/releases/0.3.0.md` still says `0.8.31` / Schema `38`** (see § 2.2). |
| **§5 Value prop, visual diagrams, CI-executed `docs/recipes/`** | **Open** | Zero diagrams in `docs/`; `docs/recipes/` does not exist; `docs/use-cases.md` is prose-only without CI-executed recipes. |
| **§6 Rust MSRV `1.95.0 -> 1.100.0` + `rust-cache` `v2.9.2`** | **Open** | `rust-toolchain.toml` is `1.95.0`; `.github/workflows/{ci,release,perf-canonical}.yml` still use `Swatinem/rust-cache` `v2.9.1` (`14` sites). |
| **§6 Revisit single-agent default direction (`ADR-0.8.32 #102`)** | **Open** | `README.md:40–43`, `docs/operations/index.md:5–15`, `docs/use-cases.md:10–20`, `docs/concepts/index.md:100–119`, `docs/guides/mcp-server.md:13–21` still state single-scope/single-agent default. |
| **§6 Audit `fathomdb` npm Trusted Publisher (`promote-npm-latest` `E403`)** | **Open** | Deferred to `0.8.34` (logged in `dev/plans/0.8.34/prework/slice-0.md` `S0-P4`). |

---

## 2. Full Stale-Content Audit by Surface

### 2.1 End-User Docs (`README.md`, `docs/`, `docs/operations/`, `docs/compatibility/`, `docs/guides/`, `mkdocs.yml`)

- **Version & Schema `39` baseline (expected flip at `0.8.34` lock):** `README.md`, `docs/index.md`, `docs/getting-started/{index,quickstart}.md`, `docs/install/{python,typescript,rust}.md`, `docs/compatibility/index.md`, `docs/concepts/index.md`, `docs/operations/{index,integrity-inspection,erasure,tegra-pages-publication}.md`, `docs/use-cases.md`, `docs/embedder.md`, `docs/guides/mcp-server.md`, and `scripts/check-public-doc-truth.py` (`RELEASE_SCHEMAS`, line `64`, and `"no public automatic migration"` check at line `317`) are all pinned to `0.8.32` / Schema `39`.
- **Operations (`docs/operations/`):**
  - `docs/operations/worktree-consolidation.md` (plus links in `docs/operations/index.md:25`, `docs/index.md:69`, `mkdocs.yml:40`) is an internal git maintenance runbook misplaced in public operator docs.
  - `docs/operations/index.md` lacks `0.8.34` Day-2 operations (`Engine::backup`, `auto_vacuum = INCREMENTAL` / `Engine::compact` / `doctor compact`, streaming `fathomdb export`/`import` `v2`, resumable/unbounded `doctor data-plane-integrity`, Postgres+`pgvector` exit, and multi-DB combine).
- **Compatibility (`docs/compatibility/index.md`):**
  - Lines `144–155,204,209–213` document only Schema `39` + `37/38 -> 39` `fathomdb migrate` (must update for Schema `40`, `37..39 -> 40`, `--plan`/`--restore`, and `fathomdb export`/`import` `v2`).
  - Lines `219,228` link/cite internal `dev/plans/runs/STATUS-0.8.32.md` and `dev/test-plan.md`.
- **Embedder (`docs/embedder.md`) & Release Notes (`docs/release-notes/`):**
  - `docs/embedder.md:568–573` states there is *"no in-place swap"* to adopt the default embedder and recommends *"wipe-and-rewrite"*; in `0.8.34`, `fathomdb export` + `fathomdb import` (re-embedding on import) supersedes wipe-and-rewrite as the lossless Tier C path.
  - `docs/embedder.md:552`, `docs/release-notes/0.8.28.md:70`, and `docs/release-notes/0.8.30.md:91` link to `dev/plans/0.8.{28,30}/features/slice-{95,70}/status.md` (`blob/release/0.8.*`), which were pruned from `main` in `0.8.33`.
- **Guides (`docs/guides/`) & Consumer Gaps:**
  - `docs/guides/extractor-provenance.md` does not mark `ingest_with_extractor` as legacy/non-provenanced vs `Engine.actuate` + `WriteProvenanceV1`.
  - Unscheduled consumer doc note in `dev/ROADMAP.md:131–134` (warning that opening stdlib `sqlite3` in-process alongside an open FathomDB `Engine` is unsafe due to distinct SQLite library copies) has zero coverage in `docs/`.
  - `docs/positions/embedder-identity.md` (`5` lines) and `docs/positions/tokenizer-policy.md` (`5` lines) are empty placeholders pointing back to `dev/`.
- **`mkdocs.yml`:** Plain `mkdocs` theme (`lines 6–7`), exposes `worktree-consolidation.md` (`line 40`), no `architecture/` or `recipes/` nav.

### 2.2 Developer / Consumer Docs (`docs/reference/`, `docs/install/`, `docs/inspector/`, `dev/interfaces/`)

- **Directory structure note:** `docs/{python,typescript,rust,mcp,cli}/` directories do not exist; consumer docs live under `docs/reference/`, `docs/install/`, `docs/guides/mcp-server.md`, and `docs/inspector/`.
- **Direct internal contradiction in `docs/inspector/`:**
  - `docs/inspector/releases/0.3.0.md:3,17–23,82,90–91` states Inspector `0.3.0` targets **FathomDB `0.8.31` (compiled schema `38`)** and refuses Schema `37`, directly contradicting `docs/inspector/index.md:3,8`, `docs/inspector/ROADMAP.md:3,12–14`, `docs/inspector/getting-started/index.md:3,12–14`, `docs/inspector/reference/index.md:3,16,50–54`, and `docs/inspector/operations/index.md:4–5` (which all state Inspector `0.3.0` targets **FathomDB `0.8.32` / schema `39`**, refusing Schema `38` and older).
- **Consumer References (`docs/reference/*.md`, `docs/generated/*.md`):**
  - `docs/reference/cli.md:17–19,129–132,321–360` and `docs/reference/errors.md:72–73` cover only `0.8.32` `migrate` (`37/38 -> 39`) and omit `0.8.34` additions (`migrate --plan`/`--allow-current`/`--restore`, `export`/`import`, `doctor compact`, `doctor migration-history`, resumable/unbounded `doctor data-plane-integrity`).
  - `docs/reference/{python-api,typescript-api,rust-api,cli,config,errors}.md` link directly into `dev/interfaces/`, `dev/design/`, and `dev/notes/12-TX-parity-matrix.md` (`typescript-api.md:14`).
  - `scripts/generate-public-docs.py:18` hardcodes `release/0.8.32` in generated GitHub URLs.
- **Internal Interface Specs (`dev/interfaces/`):**
  - Cleanly structured (`<= 14 KB`, `check-dev-hygiene.sh` passing), currently locked at `0.8.32` / `SCHEMA_VERSION = 39`.
  - `dev/interfaces/cli.md`, `dev/interfaces/wire.md`, `dev/interfaces/contracts/open-config.md`, `dev/interfaces/README.md`, and `dev/interfaces/{rust,rust-sdk,python,typescript}.md` will need synchronized updates in `0.8.34` for Schema `40` (`_fathomdb_schema_migrations`, `DROP TABLE _fathomdb_migrations`, `auto_vacuum = INCREMENTAL`), `fathomdb migrate` v2 flags, `fathomdb export`/`import` (`v2`), `Engine::backup`/`compact`, and `doctor compact`/`migration-history`.

### 2.3 Contributor Docs (`AGENTS.md`, `dev/ROADMAP.md`, `dev/design/README.md`, `dev/design/migrations.md`, `dev/design/cross-cutting-change-checklist.md`, and sibling `dev/design/*.md`)

- **`AGENTS.md`:**
  - `line 166` (§ 10 `"No data migrations"`): conflicts with `0.8.34`'s versioned migration contract (see Q2).
  - `line 21` (Cold-Start Task Router): points Schema/migration tasks to `dev/design/migrations.md` only; should include `dev/design/schema-management/design.md` once promoted in `0.8.34`.
- **`dev/ROADMAP.md` & `dev/hygiene-roadmap.md`:**
  - `dev/ROADMAP.md` is current (`updated: 2026-11-29`).
  - `dev/hygiene-roadmap.md` (`updated: 2026-10-09`) is stale: still schedules `D28-09`–`D28-12` as `"0.8.28 planned scope"` (`lines 29–35`) and references Slice `135` host archives (`lines 42–45`).
- **`dev/design/README.md`, `document-lifecycle.json`, & `current-owner-authority.json`:**
  - `dev/design/README.md:42` summarizes `migrations.md` as `"Schema versioning and fresh-database boundary policy"`.
  - `dev/design/document-lifecycle.json:248–264` still classifies `dev/design/schema-management/{design,requirements-and-acceptance}.md` as `"class": "proposal"` (`future:0.8.34`).
  - `dev/design/current-owner-authority.json:54,168` binds `dev/design/engine.md` and `dev/design/migrations.md` to `dev/adr/ADR-0.8.26-breaking-v1-contract-and-fresh-database-boundary.md` as `semantic_authority` (requires updating once the `0.8.34` migration ADR supersedes it in part).
- **`dev/design/migrations.md`:**
  - `lines 16–43` lock to Schema `39` / `0.8.32` fresh-bootstrap boundary; `lines 160–182` describe the `.sql`-file accretion guard against `001..013.sql`, which does not reflect the live Rust `MIGRATIONS` / `UPGRADE_STEPS` architecture (`dev/design/schema-management/design.md` § 7.2).
- **`dev/design/cross-cutting-change-checklist.md`:**
  - `lines 34–72` hardcode Schema `39` (`36` tables), `fathomdb.logical-export/v1`, and unsplit `fathomdb-cli/src/lib.rs` / `fathomdb-schema/src/lib.rs` paths (all change in `0.8.34` Slice 10).
- **Other `dev/design/*.md` & `dev/adr/*.md` staleness:**
  - `dev/design/bindings.md:12,25,63`: Claims `Current profile (0.8.28)`, `schema-37 fresh-database admission rule`, and `44 live canonical operations` (live count is `58`, schema is `39` -> `40`).
  - `dev/design/recovery.md:44`: Claims `15` doctor commands (omits `cuda-allocator` and `cuda-libraries`; actual count is `17` per `dev/interfaces/cli.md:56`).
  - `dev/design/actuation.md:13,108`: References `ADR-0.8.26` fresh-database boundary.
  - **Broken relative links from `0.8.33` pruning:** `46` broken relative markdown links remain across `dev/design/` (`12` links in `cuda-version-support-review.md`, `explicit-maintenance-erasure/{contract,production-design}.md`, `fathomdb-data-plane-architecture-v2.md`, `gpu-eval-activities-policy.md`, `mcp-adapter/requirements.md`) and `dev/adr/` (`34` links pointing to pruned `../plans/0.8.{25,27,28,29,32}/features/...` and missing `../design/...` files).

---

## 3. Proposals for `0.8.34` Triage

- **S6-P1 — Supersede `ADR-0.8.26` no-migration clause, rewrite `AGENTS.md` § 10 + `dev/design/migrations.md` + `cross-cutting-change-checklist.md`, and promote `dev/design/schema-management/`**
  - Update `AGENTS.md:21,166`, `dev/design/migrations.md`, `dev/design/README.md:42`, `dev/design/cross-cutting-change-checklist.md`, `dev/design/{document-lifecycle,current-owner-authority}.json`, and `scripts/agent-lint-migrations.{sh,py}` (retiring stale `migrations/001..013.sql`) in lockstep with the `0.8.34` migration ADR and Schema `40` splits (`R34-01`, `R34-07`).
  - Understood: **H** | Risk: **M** | Effort: **M** | Recommendation: **`include`** (required by `0.8.34` Slices 0 & 10)

- **S6-P2 — Relocate `docs/operations/worktree-consolidation.md` out of public `docs/` (`QW-08`)**
  - Move `docs/operations/worktree-consolidation.md` into `dev/` (e.g., `dev/tools/` or `dev/design/`), remove it from `mkdocs.yml:40`, `docs/operations/index.md:25`, and `docs/index.md:69`, and fix the dead reference in `dev/design/worktree-branch-consolidator.md:161`.
  - Understood: **H** | Risk: **L** | Effort: **S** | Recommendation: **`include`** (clean public-surface hygiene)

- **S6-P3 — Fix internal `0.8.31`/Schema `38` contradiction in `docs/inspector/releases/0.3.0.md` and update Inspector `0.8.34` Schema `40` docs**
  - Reconcile `docs/inspector/releases/0.3.0.md` against `docs/inspector/index.md` / `ROADMAP.md` (`0.8.32` / Schema `39`), then bump Inspector admission docs to Schema `40` (`_fathomdb_schema_migrations`) when `0.8.34` lands.
  - Understood: **H** | Risk: **L** | Effort: **S** | Recommendation: **`include`**

- **S6-P4 — Update `docs/operations/`, `docs/compatibility/`, `docs/reference/{cli,errors}.md`, `docs/embedder.md`, and `scripts/check-public-doc-truth.py` for `0.8.34` (Schema `40`, `migrate`, `export`/`import`, hot backup/compact, Postgres exit, `sqlite3` in-process warning)**
  - Replace Schema `39` / "wipe-and-rewrite" (`docs/embedder.md:568–573`) / old `migrate` guidance with the `0.8.34` Schema `40` multi-version chain (`37+ -> 40`), `--plan`/`--allow-current`/`--restore`, streaming `export`/`import`, `Engine::backup`, `auto_vacuum = INCREMENTAL` / `compact`, Postgres+`pgvector` exit + multi-DB combine recipes, and the `dev/ROADMAP.md:131–134` stdlib `sqlite3` in-process hazard note; update `scripts/check-public-doc-truth.py` (`RELEASE_SCHEMAS`, `"no public automatic migration"` guard) when `0.8.34` locks.
  - Understood: **H** | Risk: **M** | Effort: **M** | Recommendation: **`include`** (required by `0.8.34` scope/plan `R34-07`, Slice 50)

- **S6-P5 — Fix stale `dev/design/{bindings,recovery}.md`, `dev/hygiene-roadmap.md`, and `dev/`/`docs/` broken links (`46` internal + `3` `docs/` GH links)**
  - Refresh `dev/design/bindings.md` (`0.8.28`/`schema-37`/`44 ops` -> `0.8.34`/`schema-40`/`58 ops`), add `cuda-allocator` & `cuda-libraries` to `dev/design/recovery.md` (`15` -> `17` doctor verbs), mark `dev/hygiene-roadmap.md` historical or refresh it, and fix/remove the `46` broken relative links in `dev/design/` + `dev/adr/` and the `3` pruned `dev/plans/.../status.md` links in `docs/embedder.md` & `docs/release-notes/0.8.{28,30}.md`.
  - Understood: **H** | Risk: **L** | Effort: **M** | Recommendation: **`include`**

- **S6-P6 — Scope `docs/guides/extractor-provenance.md` + `docs/recipes/` (Hermes, OpenClaw, generic local agents) in `0.8.34`, while deferring full OSS site overhaul (`mkdocs.yml` theme, `docs/architecture/`, `CONTRIBUTING.md`, full auto-doc pipeline)**
  - In `0.8.34` Slice 30, add the `0.8.34`-scoped personal-agent recipes (`docs/recipes/` or `examples/` per HITL #2) and update `docs/guides/extractor-provenance.md` to mark `ingest_with_extractor` as legacy/non-provenanced vs `Engine.actuate` + `WriteProvenanceV1`. Defer the broad public OSS documentation overhaul from `0.8.33`'s rolled-forward scope (`mkdocs.yml` Material/theme + Mermaid rendering, `docs/architecture/`, `CONTRIBUTING.md`/`SECURITY.md`/`CODE_OF_CONDUCT.md`, rustdoc/typedoc/CLI/MCP auto-doc generator expansion, and expanding `docs/positions/{embedder-identity,tokenizer-policy}.md`) to its dedicated public-OSS release so `0.8.34` stays focused on migration and personal-agent enablement.
  - Understood: **H** | Risk: **M** | Effort: **L** | Recommendation: **`include` (agent recipes + extractor guide) / `postpone` (full OSS site & auto-doc overhaul)**
