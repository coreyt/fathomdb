---
title: Inspector backlog
date: 2026-11-23
product: FathomDB Inspector
status: ACTIVE
desc: Canonical Inspector-only worklist for survey examples and follow-up opportunities
---

# Inspector backlog

This is the canonical Inspector backlog, including the examples and
recommendations accepted for backlog capture on 2026-11-18. The
[ROADMAP](ROADMAP.md) owns release commitments and promotion conditions;
[requirements](requirements.md), [acceptance](acceptance.md),
Slice 30 (FathomDB `0.8.32` /
Schema `39` active-`scope` UI),
Slice 60 (`0.3.0` / FathomDB
`0.8.31` / Schema `38`), and the
adopted 0.2.0 scope remain authoritative for required
work; the original v0.1 plan preserves draft allocation/history. The
survey owns the broader findings
and evidence limits. These entries are actionable follow-ups, not a second
requirements or roadmap register.

B01–B04 were scoped into `0.2.0`, delivered and carried forward through
`0.2.1`, `0.3.0`, and `0.8.32` (adding Schema `39` `TABLE_MANIFEST`-backed
admission, active-`scope` UI subordinate to `D-01`, hosted
`inspector-browser-smoke` Playwright CI, outside-`body` `properties`,
historical `as_of` graph exploration subordinate to 8-flag `D-01` erasure
non-disclosure, `--scoped` default `local-ci.sh`, bounded `P7-02` timeouts,
retained `D4 = B` Ubuntu 24.04 qualification, and `build-inspector` GitHub
Release artifact delivery). **Deferred RM candidate**
develops an existing roadmap candidate. **New unscheduled candidate** has no
assigned release and needs an explicit scope decision before delivery.
B05–B10 remain deferred/unscheduled.

Existing coordinated views, outside-`body` `properties` / `scope` display,
historical `as_of` graph exploration, metric-faithful neighborhoods, directed
graph interaction, in-session comparison, and actual retrieval evidence remain
required regardless of this backlog.

## Worklist

| ID / status | Category | Desired interaction / concrete example | Completion check | Existing owner / precedent |
| --- | --- | --- | --- | --- |
| INSP-B01 / DELIVERED 0.2.0 (retained 0.3.0) | Scoped 0.2.0 carry-forward | Keep the selected person's canonical ID, revision and read context visible across document, lexical, vector, stored-relation and provenance panes. Selection resolves/highlights the same verified identity in other views; Back restores the originating request/selection. Keep derived canonical records distinct. | Exercise pointer and keyboard navigation in both directions; equal names/text and retained revisions never merge; zero/multiple origins stay unresolved or offer exact choices. Physical index copies do not create new canonical identity. | INS-04/05/09 in [requirements](requirements.md); [acceptance](acceptance.md#ins-09--structure-appropriate-views); Slice 60. [Neo4j linked selection](https://neo4j.com/docs/browser/operations/result-frames/), [Arango document/graph workflow](https://docs.arango.ai/arangodb/stable/components/web-interface/graphs/), [Surrealist person/knows example](https://surrealdb.com/blog/visualising-your-data-with-surrealists-graph-view). |
| INSP-B02 / DELIVERED 0.2.0 (retained 0.3.0) | Scoped 0.2.0 carry-forward | Make the person investigation a concrete end-to-end fixture/task: biography and metadata, indexed text, lexical query, similar people through the selected supported head window/profile; within-source multiple-window positive is deferred by S9-010, actual known relations with edge content, origins/readiness/lifecycle and a return to the original record. Include equal names, revisions and unknown linkage. | Map the scenario to existing F-01/02/04/07 and T-03; independently seed intended identities/adjacency and check lexical evidence/distances. Perform the actual cross-view task with keyboard and pointer; do not generate golden answers from implementation output. | [F-07 and T-03](acceptance.md), shared verification plan, Slices 30/40/50/60. Examples from B01 plus [Weaviate object search](https://docs.weaviate.io/cloud/tools/explorer-tool). This captures a test/task example, not a tutoring feature. |
| INSP-B03 / DELIVERED 0.2.0 (retained 0.3.0) | Scoped 0.2.0 carry-forward | Provide direct supported keyword, semantic/hybrid and Find similar interactions from a record/result, with actual inputs, filters, model/profile, limits and request context visible. Offer controls only for parameters the selected Engine route actually supports. | Run each supported route against an independent fixture; distinguish unavailable/empty/error/cancel. Preserve original evidence on navigation. Label lexical score, fused rank and vector distance separately; expose no fictional alpha slider or no-code mode merely because a competitor has one. | INS-04.3, INS-05.4–05.5, INS-09.2–09.3 in [acceptance](acceptance.md); Slice 30, Slice 40. [Weaviate modes/Find similar](https://docs.weaviate.io/cloud/tools/explorer-tool). |
| INSP-B04 / DELIVERED 0.2.0 (extended 0.3.0 with `as_of`) | Scoped 0.2.0 new increment | Add an explicit cross-method result comparison: membership, per-method rank/metric and original requests, filters, seeds and observation contexts side by side. | Under comparable declared query scopes, show returned/capped/unsupported/unknown separately. Do not assign absent ranks, infer exclusion causes or normalize unrelated metrics onto one scale. Verify changed filters and observations cannot masquerade as one matched experiment. | Builds on existing INS-05 correlation, without making its required context optional. [OpenSearch comparison](https://docs.opensearch.org/latest/search-plugins/search-relevance/compare-search-results/), [Workbench](https://docs.opensearch.org/latest/search-plugins/search-relevance/using-search-relevance-workbench/). Two-observation comparison is now specified in INS-05.7–05.10 and matrix M40. |
| INSP-B05 / OPEN | Deferred RM candidate | Save named queries, history, bookmarks and investigation workspaces so a user can resume a person investigation. | Define privacy/storage lifetime and explicit saved-versus-live observations; test changed revisions, expired sessions, withheld content and unavailable targets without silent substitution. Preserve supported query options on restore. | [RM-09](ROADMAP.md#beyond-v01--candidates-no-version-or-delivery-date-assigned). [Compass history/favorites](https://www.mongodb.com/docs/compass/query/recent/), [Arango saved queries](https://docs.arango.ai/arangodb/stable/components/web-interface/queries/). |
| INSP-B06 / OPEN | Deferred RM candidate | Export/share selected records or query results with their exact scope, values and available request context, beyond the existing narrow retained-erasure export. | Specify format/type fidelity, policy evaluation at delivery, truncation and destination behavior; test policy refusal, partial failure and cancel without reporting a complete export. No broader access follows from an export action. | [RM-09](ROADMAP.md#beyond-v01--candidates-no-version-or-delivery-date-assigned). [Compass filtered/pipeline export](https://www.mongodb.com/docs/compass/import-export/). Existing D-01 conditional export remains required and unchanged. |
| INSP-B07 / OPEN | Deferred RM candidate | Add richer bounded filters/facets, field/schema inspection and distributions that help narrow a large person collection or inspect missing metadata. | Distinguish exhaustive counts from samples and scoped results; label population, filters and limits. Check sparse/missing/null fields, cancellation and sampled fields omitted from inference. Define each new predicate rather than implying generic query support. | [RM-03/RM-08](ROADMAP.md#beyond-v01--candidates-no-version-or-delivery-date-assigned). [Kibana Discover](https://www.elastic.co/docs/explore-analyze/discover/discover-get-started), [Compass inspection](https://www.mongodb.com/docs/compass/create-agg-pipeline/). Existing browse filters/scoped counts are not deferred. |
| INSP-B08 / OPEN | Deferred RM candidate | Compare deeper vector stages/populations, or optionally explore sampled dimensional maps and similarity links, while retaining the required numeric neighborhood as the factual reference. | Qualify same-model exact/approximate comparisons and source-window cardinality. Label transformations, samples and candidate scope; demonstrate that map geometry is not exact distance and similarity links are not stored known relations. Keep ANN fidelity separate from relevance. | [RM-01/RM-11](ROADMAP.md#beyond-v01--candidates-no-version-or-delivery-date-assigned); basic neighborhood stays in Slice 40. [Qdrant exact/search quality and similarity graph](https://qdrant.tech/blog/qdrant-1.11.x/), [Attu neighbor expansion](https://milvus.io/docs/quickstart_with_attu.md). |
| INSP-B09 / OPEN | New unscheduled candidate | Investigate deeper query/graph diagnostics or retrieval-quality experiments when a concrete user task needs more than the required route, readiness and observed-result facts. Examples: available execution-plan/timing evidence or judged retrieval comparisons. | First inventory existing supported Engine evidence and bound its collection. Qualify a diagnostic against an independent cause/oracle; label unsupported evidence. No copied ranking implementation, new Engine API, arbitrary query endpoint, repair/admin action or graph-analytics subsystem is implicitly authorized. | Existing INS-08 evidence stays required; broader analysis relates to [RM-10](ROADMAP.md#beyond-v01--candidates-no-version-or-delivery-date-assigned). [Arango query diagnostics](https://docs.arango.ai/arangodb/stable/components/web-interface/queries/), [Neo4j plans](https://neo4j.com/docs/browser/operations/result-frames/), [OpenSearch experiments](https://docs.opensearch.org/latest/search-plugins/search-relevance/using-search-relevance-workbench/). |
| INSP-B10 / OPEN | Deferred RM candidate; remote/platform additions unscheduled | Assess attachment to a live application, initially nonempty WAL/journal and historical formats as separate supported cases. Remote access and additional platforms need their own future support decisions. | For each selected case, define admission, consistency, effects, stale-reference behavior and failure handling; validate a declared compatibility corpus/target. No product-lock bypass, Engine integration commission or generic plugin framework follows from capture. | [RM-04/RM-05/RM-06](ROADMAP.md#beyond-v01--candidates-no-version-or-delivery-date-assigned); current support/effects. Current external writers must stop; remote and extra platforms are not scheduled. |

## Invariants for refinement and promotion

- Inspector presents facts and controls, not lessons or generated narratives. New items remain Inspector-only; Engine/MCP/SDK/schema work needs separate authorization.
- Keep lexical matches, vector similarity, stored relationships, representation associations and source provenance distinct. Authored-once content may have multiple physical index representations; a missing origin is never inferred from matching text or names.
- D-01 disclosure applies across views, saved state and export. Physical deletion remains correct; retained-erasure access applies only if legitimate readable content exists. No retention, reconstruction, delay or queue creation is implied.
- Inspection-only controls do not promise immutable bytes or an effect-free attach; qualified Engine startup/lifecycle remains allowed. No CRUD/admin scope is added.
- Close a work item only with its concrete interaction/check and relevant existing acceptance evidence. For deferred/new candidates, first satisfy ROADMAP promotion conditions and explicitly assign scope; backlog capture alone does neither.
