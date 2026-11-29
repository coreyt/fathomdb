# AGENTS.md — FathomDB

Operating manual for AI coding agents (Antigravity/Gemini, Claude Code, Codex, Cursor, Aider, Copilot) working in this repo. Cross-vendor convention. This is the canonical agent-instruction file; **no `CLAUDE.md` is maintained** — harnesses read `AGENTS.md` natively.

Bullet form, prescriptive, ≤300 lines. Link out, do not inline.

## 0. System layers — where each rule fits

- **Invariants layer** — this file (front-loaded, cached, ≤300, bullets).
- **Index layer** — `dev/adr/ADR-0.6.0-decision-index.md`, `dev/interfaces/README.md`, `dev/design/README.md`, `dev/design/cross-cutting-change-checklist.md`. Linked, never inlined.
- **Retrieval layer** — grep / glob / read / LSP / tree-sitter map on demand. No local vector index.
- **Execution layer** — typed dev-loop verbs under `scripts/agent-*.sh` emit structured JSON. Tests are oracle.
- **Persistence layer** — the per-release board `dev/plans/runs/STATUS-<version>.md`, its single writer `dev/plans/release-state-<version>.json`, durable operational memory under `dev/agent-memory/`, the append-only JSONL ledgers, and ADR supersession. Compaction-safe. Concrete files: § 9.
- **Permission layer** — conduct tiers (§ 11; harness config is local, not tracked) + worktree-per-task + egress limits.
- **Topology layer** — main thread coordinates; specialist implementer (isolated worktree) + independent adversarial reviewer fan out at clean seams; single-agent for shared-state edits; **one writer per checkout** — concurrent file-mutating sessions/agents each get their own worktree, or are serialized.

### Cold-Start Task Router

| Task Type | First Stop | Contracts & Language Deltas | Primary Verification |
| --- | --- | --- | --- |
| Schema / table / migration | `dev/design/cross-cutting-change-checklist.md` (§1) | `dev/interfaces/wire.md`, `dev/design/migrations.md` | `cargo test -p fathomdb-schema` |
| Governed SDK op / option / error | `dev/design/cross-cutting-change-checklist.md` (§2) | `dev/interfaces/README.md` -> `dev/interfaces/contracts/` -> delta (`dev/interfaces/{rust,rust-sdk,python,typescript}.md`) | `scripts/check-sdk-surface-parity.py`, `scripts/check-governed-surface-pin.sh` |
| CLI / MCP / boundaries / release | `dev/design/cross-cutting-change-checklist.md` (§3–§7) | `dev/interfaces/{cli,mcp,mcp-tools}.md`, `dev/interfaces/README.md` | `scripts/agent-lint.sh`, `scripts/check-public-doc-truth.py` |

---

## 1. Invariants — read these first

- **Memory first.** Durable, cross-harness operational memory lives **in the repo** under `dev/agent-memory/` indexed by `dev/agent-memory/README.md`. Read the index and entries bearing on your change before planning; record new durable, product-generic FathomDB corrections there (never external consumer specifics). Claude Code's legacy out-of-repo `~/.claude/projects/<repo-path-slug>/memory/MEMORY.md` redirects here. Cite entries by real repo path — enforced by `scripts/check-agents-md-paths.py` in `scripts/agent-lint-md.sh`.
- **ADRs are authoritative.** Decisions live in `dev/adr/`. Index: `dev/adr/ADR-0.6.0-decision-index.md`. Do not contradict an accepted ADR; propose a successor instead.
- **TDD is mandatory.** Failing test first; red → green → refactor. Mechanical version bumps and renames are the only exception. Discipline: § 5.
- **Stale > missing.** A wrong comment, doc, or ADR is more harmful than its absence. If you cannot maintain something, delete it.
- **Public surface is contract.** Anything in `dev/interfaces/` or `pub` Rust APIs is a contract; changes need an ADR or interface-doc update in the same PR.
- **Quality analysis at release planning.** Before drafting each new release plan, read `dev/notes/fathomdb-quality-testing-roadmap.md`. Record which recommendations apply, which are deferred, and what new evidence changes the assessment. The analysis guides scope; it does not create automatic gates.
- **CUDA version review at release planning.** Each release plan runs `dev/design/cuda-version-support-review.md` (usage data → importance → actions) and records it; changes amend `dev/adr/ADR-0.8.28-cuda-version-support-policy.md` with owner ratification.

## 2. Repo shape

- **Rust workspace** — 13 crates: 12 under `src/rust/crates/` (`fathomdb`, `fathomdb-sdk`, `fathomdb-cli`, `fathomdb-engine`, `fathomdb-query`, `fathomdb-schema`, `fathomdb-embedder`, `fathomdb-embedder-api`, `fathomdb-mcp` [MCP server], `fathomdb-napi`, `fathomdb-py`, `fathomdb-tc5-benchmark`) plus `fathomdb-inspector` under `src/inspector/`.
- **Python bindings** under `src/python/` (package: `fathomdb`) plus lockstep binary wheels under `src/python-cli/` (`fathomdb-cli`) and `src/python-mcp/` (`fathomdb-mcp`).
- **TypeScript bindings** under `src/ts/`.
- **Public docs** under `docs/` (MkDocs-built).
- **Internal engineering docs** under `dev/` — load-bearing: `dev/agent-memory/`, `dev/adr/`, `dev/interfaces/`, `dev/design/`, `dev/plans/` (boards, plans, prompts), `dev/steward/`. List `dev/` for the rest.
- **Worktrees:** Create release and feature worktrees under `/mnt/data/worktrees/<name>` (off `origin/main`), not on the root SSD. Linked worktrees point at the parent checkout's `.git/worktrees/`, so `git commit`/`git push` inside a sandbox requires write access to the parent `.git` metadata.

## 3. Build / test / lint commands

Use the typed dev-loop verbs (Phase 2). Each emits **concise output on pass, structured diagnostic on fail**, with full output spilled to `/tmp/fathomdb-agent-<verb>-<pid>.log` when capped.

| Verb      | Script                         | Purpose                                                           |
| --------- | ------------------------------ | ----------------------------------------------------------------- |
| build     | `./scripts/agent-build.sh`     | Compile workspace (Rust + Python install + TS build if installed) |
| lint      | `./scripts/agent-lint.sh`      | module boundaries + clippy + rustfmt + migration policy + ruff + actionlint + md + lychee |
| typecheck | `./scripts/agent-typecheck.sh` | cargo check + pyright + tsc --noEmit                              |
| test      | `./scripts/agent-test.sh`      | cargo test + pytest                                               |
| verify    | `./scripts/agent-verify.sh`    | full gate by default; `--scope=markdown` runs the Markdown gate   |

Markdown lint covers **every `**/*.md`** except the ignore list in `.markdownlint-cli2.jsonc` (build output, `dev/plans/runs/`, `dev/plans/prompts/`, `.claude/`, `docs/`). `docs/` is linted separately by `scripts/agent-lint-docs.sh`. `scripts/agent-lint-md.sh` also runs the plans/design/findings/anchor linters and `scripts/check-release-state-views.sh`. Auto-fix: **`npm run format:md` only** — it wraps `markdownlint-cli2 --fix` in the CommonMark-AST neutrality guard (`dev/tools/md_neutrality_guard.py`). ⛔ **Never run `prettier` on markdown, and never run `markdownlint-cli2 --fix` unguarded** — both are documented corruptors (prettier rewrites `*` → `_`; raw `--fix` mangles `#`-prefixed prose and schemeless hosts). See `dev/tools/md-fix-corruption-ledger.md`.

Run checks that match the changed files. For non-code-only edits, including
documentation, plans, and release-state metadata, run the relevant scoped
validators; do not run the full `./scripts/agent-verify.sh` solely because
these files changed. Markdown changes use `./scripts/agent-lint-md.sh`; public
`docs/` changes also use `./scripts/agent-lint-docs.sh`. Release-state changes
use `./scripts/check-release-state-views.sh`. Validate other non-code files
with their applicable checks. Run the full `./scripts/agent-verify.sh` for
source, test, or executable-script changes and when an explicit release gate
requires it. A scoped pass is not a full-workspace green claim. AC-036 in the
full gate uses `strace` and needs a ptrace-capable executor; if a sandbox denies
`PTRACE_TRACEME`, rerun the unchanged strict gate unconfined.
Full verification preflights a checkout-owned `.venv` with pip and pinned
developer tools. Run it from the target checkout; never borrow another
checkout's virtual environment. If a worktree lacks its own setup, report the
preflight failure rather than running later tests under system Python.

The broader CI gate is `./scripts/check.sh` (adds mkdocs build); the agent-loop gate is `scripts/agent-verify.sh`. Long-run test variants (e.g. AC-021 60 s window, AC-059b ~1000-iteration cursor-race fixture) are exercised only via `scripts/check.sh` with `AGENT_LONG=1`; `scripts/agent-verify.sh` skips them for runtime budget.

### One-time setup

- Rust toolchain: stable per `rust-version` in `Cargo.toml`. clippy + rustfmt come with rustup defaults.
- Python dev tooling: `bash scripts/setup-python-owned.sh --provision` — installs `pytest`, `hypothesis`, `ruff`, `pyright`. Without the selected Ruff 0.15.17, Python lint fails loudly; Python typecheck/test steps still emit a skip notice and pass without exercising.
- TypeScript: `cd src/ts && npm install` if you intend to touch TS. Without this, TS verbs skip.
- Markdown tooling: `npm ci` at repo root — installs `markdownlint-cli2` (and `js-yaml` for lint scripts; Prettier is not installed and § 3 bans it on `.md`). `cargo install --locked lychee` for link checking (one-time). All wired up by `./scripts/bootstrap.sh`.
- **AArch64 / Jetson (Ubuntu 22.04, L4T R36):** the OS-shipped `python3` is 3.10,
  which lacks stdlib `tomllib` — several release/CI gates (license consistency,
  pinned-override-rot) require Python ≥3.11. `scripts/bootstrap.sh` selects a
  ≥3.11 interpreter automatically for `.venv` (bare `python3.13`/`3.12`/`3.11`
  on PATH, or `uv python find` if [uv](https://docs.astral.sh/uv/) is
  installed — sudo-free: `uv python install 3.12`); it fails closed with an
  actionable message if neither exists. It does *not* install `uv` itself.
  Those two gates additionally carry a `tomli` fallback (`[dev]` extra) for
  contexts that invoke bare `python3` directly, outside `.venv`.

## 4. Verification ordering

Run in latency order; short-circuit on first failure:

1. **lint** (clippy / ruff) — fastest signal, catches most style + correctness issues
2. **typecheck** (cargo check / pyright / tsc) — catches type errors before tests run them
3. **unit tests** (`scripts/agent-test.sh`)
4. **integration tests** — opt-in, gated by feature/env flag; not part of `agent-verify`

Do not paraphrase, summarize, or shorten compiler diagnostics — pass them through unaltered. Rust diagnostics in particular are best-in-class; Anthropic's RustAssistant numbers depend on them being unaltered.

## 5. Test discipline

- **Failing test first.** Write the failing test, commit it (or stage it visible to the reviewer), then implement.
- **Test files are read-only during fix-to-spec.** Do not edit a test to make a failing build pass; fix the code.
- **Property-based tests required** for codec / projection / recovery / round-trip layers. Rust: `proptest` (dev-dep on `fathomdb-schema`, `fathomdb-engine`, `fathomdb-query`). Python: `hypothesis` (in `[dev]` and `[test]` optional deps; install via `scripts/setup-python-owned.sh --provision`). Scaffolds: `src/rust/crates/<crate>/tests/property_template.rs` and `src/python/tests/test_property_template.py` — replace the trivial property with real round-trip / invariant assertions when domain types land.
- **No agent-generated oracles.** Tests must encode human intent; do not regenerate snapshot or golden tests autonomously.
- **Retry budget.** If you hit the same failure mode twice, stop. Re-read the failing test, the relevant ADR, and the relevant memory entry (§ 1). Do not loop a third time without re-thinking; if necessary, `/clear` and reset.

## 6. Comment policy

- **Public-API docstrings:** required for `pub` Rust items, top-level Python functions/classes, exported TS symbols. Document contract: inputs, outputs, errors, panics, invariants.
- **Internal helpers:** no docstrings unless behavior is non-obvious. Names should carry the meaning.
- **Inline comments:** why / invariants / hazards only. Never restate what code does. Never reference the current task or PR.
- **Stale comment > delete.** If a comment no longer matches the code, delete it; do not "update later."

## 7. Subagent rules

- **Canonical release & slice workflow:** Follow `dev/plans/prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md` with direct native subagent delegation for your active harness/model pairing (Antigravity/Gemini, Claude Code, Codex). The legacy Steward and Release Orchestrator workflows and skills (`/steward`, `/orchestrate`, `/orch`, `fathomdb-steward`, `fathomdb-orchestrate`) are retired and removed — do **not** route work through Steward/Orchestrator wrappers or spawn `orchestrator`, `sealed-orchestrator`, or `steward`.
- **Main thread coordinates.** Do not nest orchestrator subagents; the main thread coordinates work directly and delegates research, planning, implementation, review, and verification to specialist subagents.
- **Act first within agent-appropriate scope.** Before asking the user about repo state, CI runs, GitHub runners/environments, reachable build hosts, or published registry metadata, inspect them directly with read-only or authorized tools (§ 11). Escalate only true human gates: interactive auth/2FA, HITL architectural/scope rulings, destructive or privileged (`sudo`) host ops, and irreversible `v*` tag publication.
- **Reviews:** Every plan, design, and slice diff passes an independent read-only adversarial review before landing (per `dev/plans/prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md` Section 0). When an external reviewer is unavailable or rate-limited, fall back to an independent adversarial review subagent rather than stalling (`dev/agent-memory/execution-and-review-traps.md`).
- **Subagents win for fan-out.** Parallel research, format-strict review, output isolation. Examples: searching across crates, auditing a diff, generating an ADR draft.
- **Subagents lose for shared-state edits.** A multi-agent edit pipeline drops tacit context at every handoff. Single-agent for any edit on shared mutable state.
- **Worktrees** are the unit of isolation. Concurrent file-mutating subagents always operate in separate git worktrees under `/mnt/data/worktrees/`; never edit in another active writer's worktree.
- **One writer per checkout — NEVER share a checkout across concurrent file-mutating sessions or subagents.** Two writers in one working tree race on `HEAD`/branch-switch/uncommitted edits — commits land on the wrong branch and one writer's edits surface on another's. Each concurrent writer MUST have its own git worktree (cut off `origin/main`); if you can't isolate, **serialize** (run one, let it finish + verify, then the next). Read-only subagents (audit, search, review) MAY share a checkout and run concurrently. After any concurrent run, verify-from-git and push **explicit branch refs** (HEAD-independent), never relying on current HEAD. (incident 2026-06-29)
- **Valid agent types: enumerate, do not recall.** Check your active harness's native subagent types (or `.claude/agents/` when using Claude Code, ignoring deprecated `orchestrator`/`sealed-orchestrator`/`steward`). Never guess or invent an agent type.

## 8. Iteration discipline

- **Cap retry-budget at ~2 same-issue corrections.** Beyond that, stop, externalize the plan to the live release board (`dev/plans/runs/STATUS-<version>.md`) or a `dev/plans/` plan file, `/clear`, restart with the plan in front of you.
- **Watchdog, ETA & shared-host benchmarks.** Never let a subagent or long local run wait silently >15 minutes without checking progress and giving an ETA. On shared hosts, never stall indefinitely waiting for an idle CPU — use interleaved paired runs / CPU-time controls or confirm running on the current load floor (`dev/agent-memory/execution-and-review-traps.md`).
- **Clear HITL decisions.** When requesting a human decision, keep the prompt concise, provide concrete options, and state a clear recommendation with justification.
- **Compact-aware.** Anything that must survive compaction goes on disk: ADRs, the release board, `dev/plans/release-state-*.json`, `dev/agent-memory/`, the ledgers, and plan files (§ 9). Do not rely on chat to remember.
- **Front-load invariants, end-load tasks.** When prompting yourself or constructing context, put rules near the top, the immediate task near the bottom (lost-in-the-middle).

## 9. Pointers

- **Decisions:** `dev/adr/ADR-0.6.0-decision-index.md`
- **Design owners & checklist:** `dev/design/README.md` · `dev/design/cross-cutting-change-checklist.md`
- **Interfaces:** `dev/interfaces/README.md` · `dev/interfaces/contracts/` · `dev/interfaces/{rust,rust-sdk,python,typescript,cli,wire,mcp,mcp-tools}.md`
- **Release & slice planning template (canonical):** `dev/plans/prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md` (cross-harness release scaffolding, prework, slice planning, and Slices 20+ execution; supersedes deprecated `PLAN-TEMPLATE.md` and `0.8.0-SLICE-TEMPLATE.md`)
- **Preflight gate:** `scripts/preflight.sh` (run before every worktree spawn — stale-base + dep-CLOSED + disk)
- **Plans:** `dev/plans/`
- **Research:** `dev/notes/context-research-agentic-best-practices.md` (the best-practices synthesis this file operationalizes)
- **Quality planning:** `dev/notes/fathomdb-quality-testing-roadmap.md` (testing maturity, SQLite-method fit, and release-line recommendations; consult for every new release plan)
- **Durable agent memory:** `dev/agent-memory/README.md` (repo-tracked cross-harness operational memory index; § 1).

### Release state — where the current release actually lives

- **Board of record:** `dev/plans/runs/STATUS-<version>.md` — one per release; slice ladder, what landed at which sha, current state, immediate next action. **Find the live one with `scripts/release-current.py`** — its tracked state/board tuple names the live release. ⛔ Do not infer currency by listing `dev/plans/runs/`; it contains historical boards too. Update at every slice close; verify state from git, never from narration.
- **Single writer per release:** `dev/plans/release-state-<version>.json` — machine-readable ladder, `next_slice`, acceptance + publish gate, ruled/unruled decisions. Historical state files remain tracked; `scripts/release-current.py` selects the one live state. Each state owns generated regions in its board and master plan — HTML comments beginning `BEGIN GENERATED release-state:` — enforced by `scripts/check-release-state-views.sh`. **Edit the JSON, never the generated blocks.** ⛔ That marker is written INCOMPLETE on purpose: the checker hard-fails on any orphan occurrence in any tracked `.md`, so spelling it out here would red the gate. Do not "complete" it, and never paste a real marker into a file the state file does not declare.
- **Ledgers (append-only JSONL):** `dev/steward/steward-ledger.jsonl` (program decisions, `seq-N`) · `dev/todos-and-considerations-ledger.jsonl`. Read/write only via the `ledgerwatch` / `ledgerwrite` tools under `dev/agent-tools/` — never hand-edit.
- **Workflow entry points:** HITL decision enumeration remains available via `.claude/commands/decisions.md` (`/decisions` in Claude Code) and `.codex/skills/fathomdb-decisions/` (Codex). The legacy `/steward`, `/orchestrate`, `/orch`, `fathomdb-steward`, and `fathomdb-orchestrate` launchers/skills have been removed.

## 10. Forbidden patterns

Hard-won from prior incidents. Violations are correctness bugs, not style preferences.

- **No mocking the database.** Integration tests hit a real database. (prior incident)
- **No skipping hooks.** Never `--no-verify`, never `--no-gpg-sign` unless explicitly approved.
- **No backwards-compatibility shims** in pre-1.0 rewrites.
- **No data migrations** in managed-vec projection releases — schema additions are additive ALTERs, never `INSERT…SELECT` across legacy tables. Enforced by `scripts/agent-lint-migrations.sh` in the lint verb (`dev/design/migrations.md`).
- **No `c_char` hardcoded as `i8` or `u8`** at C interop boundaries — always `std::os::raw::c_char`. It is `i8` on x86_64/Darwin and `u8` on aarch64 Linux; hardcoding breaks one target, and only the cross-platform CI matrix catches it.
- **No `pip install` + manual `cargo build` + `cp`** for Python native modules — use `scripts/setup-python-owned.sh --provision` for an owned noneditable wheel. Packaging contract: `dev/design/bindings.md`. Never run `pip install -e` or `maturin develop` from a worktree (`dev/agent-memory/release-and-packaging-traps.md`).
- **No `yaml.safe_load` as workflow validator** — use `actionlint`; it is wired as the canonical validator in `scripts/agent-lint.sh` and `.github/workflows/release.yml`. `yaml.safe_load` passes schema-invalid syntax GitHub silently rejects.
- **No "fix in 0.7"** for reliability bugs. Net-negative LoC on reliability releases.
- **No "green CI = done" or blind tagging for releases** — wait for cross-OS `ci.yml` on `main`, verify Trusted/Pending Publishers for any newly added package before tagging, use `scripts/release/configure-tag-cuda-route.sh` instead of hand-crafted runner-group `PATCH` calls, never run `git fetch --depth=1` in a full repo/worktree, and verify live registry installs + GitHub Release + Docs Pages before declaring done (`dev/design/release.md`, `dev/agent-memory/release-and-packaging-traps.md`).
- **No shared checkout across concurrent writers.** Never run more than one file-mutating session/subagent in the same working tree at once — worktree-isolate each writer (off `origin/main`) or serialize them (§ 7; `dev/agent-memory/execution-and-review-traps.md`).
- **Vector identity belongs to the embedder** — vector configs never carry identity strings. `dev/adr/ADR-0.6.0-vector-identity-embedder-owned.md` (accepted; decision-index row 11).

## 11. Permission model (cross-harness conduct tiers)

No tracked file enforces permissions: local harness settings (such as gitignored `.claude/settings.json` / `.claude/settings.local.json`) control prompts and allow/deny lists per operator. The conduct below holds across Antigravity/Gemini, Claude Code, Codex, and other harnesses:

- **read-only** (no confirmation): `Read`, `Grep`, `Glob`, the agent-loop verbs, read-only git/cargo/uv/gh/registry inspection.
- **workspace-write** (no confirmation): `Edit`, `Write` within the repo or your worktree; `git add`, `git commit`, `git restore`.
- **push** (no per-push confirmation, owner 2026-10-11): branch pushes to this repo and to the owner's forks `coreyt/cudarc` and `coreyt/candle-fathomdb`. Never force-push. A `v*` tag push fires the real multi-registry publish (§ 10). Never push to any external consumer or other repository, and never to upstream third-party repositories.
- **escalated** (surface to the user first): destructive ops (`rm`, `mv`, `git reset --hard`, `git clean`); privileged host changes (`sudo`, `/etc/hosts`); interactive authentication; network beyond the package registries and the repositories above (`curl`, `wget`).

If the agent needs an op outside this model, surface it to the user; do not look for workarounds.

## 12. Working with this file

- This file should stay ≤300 lines. If it grows, link out to a scoped doc and reference it.
- Per-crate `AGENTS.md` files are **not maintained** until each crate has non-scaffold content. Stale > missing.
- Update this file in the same PR as any change that invalidates one of its rules.
- **Every path this file cites must resolve.** Enforced mechanically by `scripts/check-agents-md-paths.py` in `scripts/agent-lint-md.sh`. Prefer pointing at a **directory to enumerate** over transcribing a list that will rot (§ 7, agent types).
