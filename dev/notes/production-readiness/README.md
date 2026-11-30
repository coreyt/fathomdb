---
title: FathomDB Production Readiness Program
status: ACTIVE
updated: 2026-11-28
---

# FathomDB Production Readiness Program

This directory holds the durable, repeatable **Production Database Feature Readiness** framework for FathomDB: the independently derived competitive rubric, the step-by-step runbook to re-run evaluations across releases, the living development checklist, and dated run snapshots with all intermediate subagent deliverables preserved.

## Living Documents

| Document | Purpose | Update Cadence |
| :--- | :--- | :--- |
| [PATH-TO-PRODUCTION-CHECKLIST.md](PATH-TO-PRODUCTION-CHECKLIST.md) | Actionable development checklist grouped by P0 (Tier 2), P1 (Tier 3), P2 (Tier 4), and Quick Wins. Check off items as PRs/slices land. | Continuously during development |
| [RUBRIC.md](RUBRIC.md) | Versioned 10-domain weighted rubric, 0–5 observable anchors, 10 Hard Gates (`HG-1..HG-10`), Readiness Tiers, and Audit Protocol. | Only when competitive baseline changes (bump rubric version) |
| [HOW-TO-RUN.md](HOW-TO-RUN.md) | Exact repeatable procedure, subagent prompts, empirical probe commands, and scoring/update workflow to re-run this review. | When probe suites or workflow steps change |
| [hot-backup-and-disk-reclamation-decisions.md](hot-backup-and-disk-reclamation-decisions.md) | Adopted policies for `VACUUM INTO` hot backup, Litestream navigation, and `auto_vacuum = INCREMENTAL` / `incremental_vacuum(N)` online disk reclamation. | As backup/compaction designs evolve |
| [vector-scaling-chunking-and-index-hold-note.md](vector-scaling-chunking-and-index-hold-note.md) | Session hold note capturing vector scale testing (`10k/100k/250k/500k` `< 100 ms` forecast), chunked-embedding re-evaluation, and SQLite vs. FathomDB-owned vector index decisions. | Revisit during current session |
| [Schema Management Requirements & ACs](../../design/schema-management/requirements-and-acceptance.md) | Formal `SM-REQ-01..12` and `SM-AC-01..15` governing schema evolution, multi-version `fathomdb migrate`, and `fathomdb.logical-export/v1`. | Maintained with schema changes |
| [Schema Management Architecture Design](../../design/schema-management/design.md) | Non-draft technical design note for FathomDB's standing schema/data migration practice (`Schema 37+ -> 1.0+`). | Maintained with schema changes |
| [Schema Management Adversarial Review (Carbon Medium)](schema-management-review-carbon-medium.md) | Independent `gemini-4-carbon-medium` adversarial review of schema management requirements and design (5 P0, 6 P1, 4 P2, remediations, and improvements). | Point-in-time review snapshot |
| [Low-Latency Observability Design Note](../../design/low-latency-observability.md) | Proposed design note for zero-overhead-when-disabled observability, FathomDB-specific high-signal metrics, and error/SDK polish (dedicated focus release; needs discussion before planning). | Needs discussion before planning |

## Longitudinal Score History

Add one row after each evaluation run in `runs/<YYYY-MM-DD>-v<version>/`:

| Date | Version | Commit | Rubric | Composite | Verdict Tier | Hard-Gate Caps | D1 | D2 | D3 | D4 | D5 | D6 | D7 | D8 | D9 | D10 | Snapshot |
| :--- | :--- | :--- | :---: | :---: | :--- | :--- | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :--- |
| 2026-11-28 | `0.8.30` | `2d0132a1b` | `v1.0` | **2.99** | **Tier 1** (Pre-Prod Beta) | `HG-3` (Tier 1); `HG-7..10` (Tier 2) | 3.7 | 2.4 | 3.3 | 3.5 | 2.7 | 1.8 | 2.8 | 3.3 | 2.8 | 3.3 | [2026-11-28-v0.8.30](runs/2026-11-28-v0.8.30/REPORT.md) |

## Dated Run Snapshots

- **[`runs/2026-11-28-v0.8.30/`](runs/2026-11-28-v0.8.30/REPORT.md)** — Baseline independent review on `0.8.30` (Format 37, commit `2d0132a1b`):
  - [00-competitive-rubric-deliverable.md](runs/2026-11-28-v0.8.30/00-competitive-rubric-deliverable.md) — Independent competitive landscape & rubric deliverable
  - [01-audit-domains-1-3-storage-schema-concurrency.md](runs/2026-11-28-v0.8.30/01-audit-domains-1-3-storage-schema-concurrency.md) — Subagent A: Domains 1–3 code & test audit
  - [02-audit-domains-4-6-query-scale-ops.md](runs/2026-11-28-v0.8.30/02-audit-domains-4-6-query-scale-ops.md) — Subagent B: Domains 4–6 code, benchmark & CLI audit
  - [03-audit-domains-7-10-governance-obs-dx-verify.md](runs/2026-11-28-v0.8.30/03-audit-domains-7-10-governance-obs-dx-verify.md) — Subagent C: Domains 7–10 security, DX & CI/supply-chain audit
  - [04-empirical-probes.md](runs/2026-11-28-v0.8.30/04-empirical-probes.md) — 17 live offline probe suites (233 passed, 0 failed)
  - [REPORT.md](runs/2026-11-28-v0.8.30/REPORT.md) — Final scored review & verdict
