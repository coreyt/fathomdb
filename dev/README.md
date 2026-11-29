# Dev Docs Index

`dev/` is the internal engineering corpus for FathomDB. Keep requirements,
architecture, ADRs, subsystem designs, interface contracts, release plans, and
durable agent memory here.

Do not keep public product guides, public API reference prose, or MkDocs source
content here — those belong in `docs/`.

Agent operating rules and the **Cold-Start Task Router** live in
[`AGENTS.md`](../AGENTS.md) at the repository root.

## Where the live work is

Read these first when orienting on a release or cross-cutting change:

- [`agent-memory/README.md`](agent-memory/README.md) — durable, cross-harness
  operational memory indexed by topic (read before planning)
- [`design/cross-cutting-change-checklist.md`](design/cross-cutting-change-checklist.md)
  — operational checklist for schema, SDK surface, parity, error taxonomy, CLI,
  MCP, and generated-doc changes
- [`interfaces/README.md`](interfaces/README.md) — capability-to-contract router
  indexing `interfaces/contracts/*.md` and thin language/surface deltas
- [`ROADMAP.md`](ROADMAP.md) — consolidated release map, review checkpoints,
  unscheduled backlog, and parked work
- [`plans/README.md`](plans/README.md) — release planning layout and hygiene
  rules:
  - [`plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md`](plans/0.8.20-0.9.0-PROGRAM-SEQUENCING.md)
    — current program schedule of record
  - [`plans/prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md`](plans/prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md)
    — canonical cross-harness release and slice execution workflow
  - `plans/release-state-<version>.json` and `plans/runs/STATUS-<version>.md` —
    resolve the active board/state tuple with `python3 scripts/release-current.py`;
    never infer it from a directory listing
- `steward/` — append-only program decision ledger (`steward-ledger.jsonl`),
  accessed only via `agent-tools/ledgerwatch` and `agent-tools/ledgerwrite`
- `agent-tools/` — executables agents invoke directly (`ledgerwrite`,
  `ledgerwatch`, `codex-nostdin.sh`)

## Engineering reference

- [`design/fathomdb-data-plane-architecture-v2.md`](design/fathomdb-data-plane-architecture-v2.md)
  — active system and data-plane architecture (Schema 39, integrated workspace)
- [`architecture.md`](architecture.md) — retained superseded 0.6.0 architecture
  snapshot
- [ADR decision index](adr/ADR-0.6.0-decision-index.md) and the accepted ADRs
  under `adr/`
- [`design/README.md`](design/README.md) — live subsystem owner map (25
  maintained docs) and lifecycle catalog (`document-lifecycle.json` +
  `current-owner-authority.json`)
- [`interfaces/README.md`](interfaces/README.md) — shared capability contracts
  (`interfaces/contracts/*.md`) and language/surface deltas
  (`{rust,rust-sdk,python,typescript,cli,wire,mcp,mcp-tools}.md`)
- `release/` — internal release process helpers, checklists, and gate fixtures
- `notes/` — supporting engineering notes (including
  [`notes/fathomdb-quality-testing-roadmap.md`](notes/fathomdb-quality-testing-roadmap.md))
- `tools/` — repo engineering tooling (`md_neutrality_guard.py`, ONNX export
  toolchain, mermaid helpers)

## Measurement, fixtures, and ledgers

- `perf-history/` — performance baselines as JSON, keyed by AC and commit
- `performance-benchmarking/` — maintained benchmark protocols and harness docs
- `vector-bench-corpora/` — maintained vector benchmark corpus manifests
- `fixtures/` — shared small engineering test fixtures
- [`experiments-ledger.md`](experiments-ledger.md) — distilled experiment
  results of record (retired raw experiment trees live in Git history)
- [`todos-and-considerations-ledger-readme.md`](todos-and-considerations-ledger-readme.md)
  — append-only todos/considerations ledger discipline

## Top-level canonical specs

- [`ROADMAP.md`](ROADMAP.md) and [`hygiene-roadmap.md`](hygiene-roadmap.md)
- [`needs.md`](needs.md), [`requirements.md`](requirements.md),
  [`acceptance.md`](acceptance.md)
- [`test-plan.md`](test-plan.md) and [`traceability.md`](traceability.md)
- [`platform-capabilities.json`](platform-capabilities.json)

## Inspector product area

[Inspector engineering documentation](inspector/README.md) owns its needs,
requirements, acceptance,
[high-level design](inspector/design/high-level-design.md), reviews,
[backlog](inspector/BACKLOG.md), and [roadmap](inspector/ROADMAP.md). Inspector
`0.3.0` ships alongside FathomDB `0.8.32` with active-`scope` UI and integrated
workspace packaging. Public prose lives in `docs/inspector/` and application
source in `src/inspector/`. Inspector versioning is independent of the FathomDB
database release line.
