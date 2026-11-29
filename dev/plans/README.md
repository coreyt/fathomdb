---
status: ACTIVE
---

# Plans

`dev/plans/` holds active release plans, machine-readable release states,
status boards, and canonical release-planning prompts.

## Layout

- [`0.8.20-0.9.0-PROGRAM-SEQUENCING.md`](0.8.20-0.9.0-PROGRAM-SEQUENCING.md) —
  current program schedule of record (`0.8.6-0.8.16-PROGRAM-SEQUENCING.md` is
  retained historical sequencing evidence).
- `<version>/` — per-release directory (`0.8.30/`, `0.8.31/`, `0.8.32/`,
  `0.8.33/`, `0.8.34/`, `0.8.35/`, `0.8.36/`, `0.9.0/`) holding the release
  `plan.md`, `scope.md`, slice plans, and closeout summary.
- `release-state-<version>.json` — single-writer machine state per release;
  enforced against generated Markdown regions by
  `scripts/check-release-state-views.sh`.
- `runs/STATUS-<version>.md` — per-release status board.
- `prompts/` — reusable templates and role contracts, headed by the canonical
  [`prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md`](prompts/RELEASE-AND-SLICE-PLANNING-TEMPLATE.md).
- `plan-0.8.<N>.md` — retained historical master plans (`0.8.20`–`0.8.29`).

## Current authority

Do not infer the live release from a directory listing or a static table.
Always run:

```bash
python3 scripts/release-current.py
```

Read the `state`, `board`, and `plan` paths it emits. A draft plan directory is
not a live release until it is explicitly commissioned.

## Hygiene and retention policy (`0.8.33+`)

As of `0.8.33`, `dev/` hygiene is monitored by `scripts/check-dev-hygiene.sh`
(non-blocking loud warnings in `scripts/agent-lint.sh` and CI, tuned with
multi-release headroom so warnings fire on genuine sediment spikes rather than
normal release work — see inline threshold rationales in
`scripts/check-dev-hygiene.sh`):

- Advisory ceilings: `<= 750` tracked files under `dev/` (~2× post-`0.8.33`
  baseline), `<= 25 MiB` total tracked `dev/` size (>3× baseline), and
  `<= 50 KiB` per `dev/interfaces/**/*.md` file (~3.6× baseline).
- High-signal structural warnings: banned raw dump suffixes under `dev/plans/`
  (`.bin`, `.whl`, `.sqlite*`, `.jsonl`, `.log`, `.csv`, `.html`, `Cargo.lock`,
  etc.), untracked `dev/**/target` Cargo build directories, and symlinks or
  missing YAML `status:` frontmatter under `dev/interfaces/`.
- Completed releases retain their release `plan.md`, `release-state-<version>.json`,
  `runs/STATUS-<version>.md`, and `CLOSEOUT.md` (where present).
- Transient scratch logs, raw agent review dumps, per-run JSON outputs, and
  unbounded per-slice evidence archives do **not** stay tracked in `dev/plans/`;
  pre-`0.8.33` historical dumps remain recoverable from Git history (`v0.8.32`
  and earlier tags).
- Distilled experiment results live in [`../experiments-ledger.md`](../experiments-ledger.md).
- Forward-looking unscheduled backlog lives in [`../ROADMAP.md`](../ROADMAP.md)
  and `0.9.0/backlog.md`.
- Cold-start orientation starts at [`../../AGENTS.md`](../../AGENTS.md) and
  [`../design/cross-cutting-change-checklist.md`](../design/cross-cutting-change-checklist.md).

## Release line summary

| Release line | Disposition | Retained records |
| --- | --- | --- |
| `0.6.0`–`0.8.19` | Shipped / retired | Git history + [`../experiments-ledger.md`](../experiments-ledger.md) |
| `0.8.20`–`0.8.29` | Shipped / closed | `plan-0.8.<N>.md`, `release-state-0.8.<N>.json`, `runs/STATUS-0.8.<N>.md` |
| `0.8.30`–`0.8.32` | Shipped / published | `<version>/plan.md`, `release-state-<version>.json`, `runs/STATUS-<version>.md` |
| `0.8.33` | Internal-only hygiene (complete) | [`0.8.33/CLOSEOUT.md`](0.8.33/CLOSEOUT.md), [`0.8.33/plan.md`](0.8.33/plan.md), [`0.8.33/scope.md`](0.8.33/scope.md) (no tag or publish) |
| `0.8.34`–`0.8.36`, `0.9.0` | Planned / proposed / backlog | [`0.8.34/plan.md`](0.8.34/plan.md), [`0.8.35/plan.md`](0.8.35/plan.md), [`0.8.36/scope.md`](0.8.36/scope.md), [`0.9.0/backlog.md`](0.9.0/backlog.md) |
