---
title: FathomDB 0.8.33 Slice 30 Status — Interfaces Refactor, Contributor Map & Cold-Start Orientation
status: COMPLETE
target_release: 0.8.33
slice: 30
date: 2026-11-29
---

# Slice 30 Status · `INTERFACES-AND-REPO-MAP` (`0.8.33`)

**State:** `COMPLETE` (ready for commit on `dev/0.8.33` in `/mnt/data/worktrees/release-0.8.33`)

## 1. Delivered Scope

- **Option A `dev/interfaces/` Refactor (`8 -> 16` files, `-80.0%` bytes):**
  - Extracted shared cross-language semantics into `7` locked capability contracts under `dev/interfaces/contracts/` (`open-config.md`, `write-actuate.md`, `projections.md`, `search-filter.md`, `graph-evidence.md`, `erasure-maintenance.md`, `errors.md`), indexed by `dev/interfaces/README.md`.
  - Slimmed `{rust,rust-sdk,python,typescript}.md` into thin in-place language deltas (fixing stale `29 -> 45` `GOVERNED_SURFACE_ALLOWLIST`, `48 -> 49` shared error classes, Python `EngineError` base & exact 8 `__init__.py` re-exports, and removing all `PROPOSED / NOT SIGNED` markers).
  - Slimmed `cli.md` (`13,759 B`, preserving verbatim 12-row `doctor gpu` matrix and all `14` normative strings), reorganized `wire.md` (`8,669 B`) by on-disk layout (`SCHEMA_VERSION = 39`, `36` tables), and split `mcp.md` (`11,097 B`) + `mcp-tools.md` (`13,186 B`, full `field_census.rs` path parity; synced `src/rust/crates/fathomdb-mcp/tests/field_census.rs:180`).
  - Total across all `16` files: **`120,039 B`** (down from `599,023 B`); max file **`13,759 B`** (`cli.md`, `22 KiB` below the `35,840 B` cap).
- **TDD `<= 35,840 B` + No-Symlink Interface Guard (`scripts/check-dev-hygiene.sh`):**
  - Added TDD RED -> GREEN arms in `scripts/tests/test_check_dev_hygiene.sh` covering nested `dev/interfaces/contracts/` missing `status:`, `35,841 B` oversized file, and committed symlink bypass (`34 passed, 0 failed`).
- **Contributor Map, Stale Doc Refresh & Checklist Closure:**
  - Closed all `8` omitted registries/pins and full 7-layer error taxonomy chain in `dev/design/cross-cutting-change-checklist.md`.
  - Added the **Cold-Start Task Router** and updated `dev/interfaces/` pointers in `AGENTS.md` (`191` lines, `<= 215` target / `<= 300` cap).
  - Refreshed `tools/docs/README.md`, `dev/README.md`, `dev/ROADMAP.md` (`152` lines), `ROADMAP.md`, `dev/design/README.md`, `dev/plans/README.md`, `dev/plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md`, `dev/traceability.md`, `dev/test-plan.md`, `docs/reference/{index,mcp}.md`; repaired `docs/operations/worktree-consolidation.md` (removed dead `worktree-semantic-triage.py` block); compacted `dev/DOC-INDEX.md` to `1,401 B` (`<= 2 KiB`) pending Slice 40 `repo-prune` retirement.
- **Zero-Deploy Boundaries Preserved:** Zero product API, runtime, Schema `39`, Axis-W (`0.8.32`), `governed-surface-pin.json`, or `check-public-doc-truth.py` truth changes.

## 2. Verification Receipts

| Gate / Proof | Result |
| --- | --- |
| `bash scripts/tests/test_check_dev_hygiene.sh` | `34 passed, 0 failed` (RED -> GREEN proven for `35,841 B`, nested `status:`, and symlink bypass) |
| `bash scripts/check-dev-hygiene.sh` | `ok`: `377` tracked `dev/` files (`< 400`), `7.43 MiB` (`<= 10 MiB`), `0` banned dirs/dumps |
| `./scripts/agent-lint-md.sh` & `./scripts/agent-lint-docs.sh` | PASS (`0` markdownlint issues) |
| `lychee --offline --config /dev/null --no-progress 'dev/interfaces/**/*.md' dev/design/README.md dev/design/cross-cutting-change-checklist.md dev/test-plan.md` | `183 Total, 183 OK, 0 Errors` |
| `python3 scripts/check-public-doc-truth.py` & `test_public_doc_truth.sh` | PASS (`0.8.32` target & newest published receipt preserved) |
| `python3 scripts/generate-public-docs.py --check` & `mkdocs build --strict` | PASS (`generated documentation: current`; `0.56 s` build) |
| `test_slice70_embedding_docs_contract.sh` & `pytest src/python/tests/test_interfaces_doc.py` | PASS (`4 passed`) |
| `test_check_agents_md_paths.py`, `test_check_design_lifecycle.sh`, `test_check_architecture_authority.sh`, `test_md_generators.sh` | ALL PASS |
| `agent-lint.sh`, `agent-typecheck.sh`, `cargo check --workspace --all-targets --locked` | ALL PASS |
| `cargo test -p fathomdb-mcp --test field_census` | `1 passed, 0 failed` |
| `check-release-smoke-sdk-compile.sh`, `check-module-boundaries.sh`, `check-sdk-surface-parity.py` | ALL PASS (`97` signed / `58` live) |
| `./scripts/agent-verify.sh --tier=fast` (unconfined) | PASS (`agent-security: 0 violations`; `169/169` fast suites passed, `skipped=0`, `excluded=0`) |
| Cold-Start `<= 4`-Read Proof (`S30-AC-06`, fresh subagent `fe5baa6b-e889-4db3-a637-d5ca69635631`) | PASS — **4 `read_file` calls** (`AGENTS.md`, `dev/design/cross-cutting-change-checklist.md`, `dev/interfaces/README.md`, `scripts/check-sdk-surface-parity.py`), `0` search/command tools, **100% recall (`0` misses)** |

## 3. Independent Adversarial Reviews (`TIER_DEEP`)

- **Plan Review (`3066c3ff-f799-4358-b959-e628bcd284c1`):** `VERDICT: APPROVE`
- **Diff Review (`d42d6dc3-77a8-4cde-bda1-19c43be2eaa1`):** `VERDICT: APPROVE` (all 4 `P1` and 3 `P2` accuracy/symlink findings resolved and independently re-verified)
