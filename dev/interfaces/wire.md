---
title: Wire Format & On-Disk Layout
date: 2026-12-01
target_release: 0.8.34
desc: On-disk Schema 40 file layout, TABLE_MANIFEST, migrate boundary, frozen-read 0x53 0x39 trailers, and V1 wire token/envelope grammars
blast_radius: dev/design/fathomdb-data-plane-architecture-v2.md; dev/design/engine.md; dev/design/migrations.md
status: locked
---

# Wire Format & On-Disk Layout

FathomDB has no standalone IPC protocol; the public wire surface consists of the
on-disk SQLite file set, `PRAGMA user_version`, and the cross-SDK V1 JSON/token
envelopes. Layout and admission owners: [`engine.md`](../design/engine.md) and
[`migrations.md`](../design/migrations.md).

## 1. File set & Schema `40` compatibility boundary

On-disk files: `<db>.sqlite`, `<db>.sqlite-wal`, `<db>.sqlite.lock`, and
optional `<db>.sqlite-journal`. No secondary version manifest exists.

- **Sentinel:** SQLite `PRAGMA user_version` (`fathomdb_schema::SCHEMA_VERSION = 40`).
- **Fresh open:** Missing or zero-length path with `create_if_missing = true`
  bootstraps directly to Schema `40` with `PRAGMA auto_vacuum = INCREMENTAL`
  and records a `mode = 'bootstrap'` row in `_fathomdb_schema_migrations`.
- **Existing open:** Non-empty databases open by default **only** at effective
  committed `user_version == 40`; `<= 39`, `>= 41`, and non-empty version `0`
  fail closed with `IncompatibleSchemaVersion` before mutation.
- **Standing upgrade:** `fathomdb migrate` ([`cli.md`](cli.md)) and opt-in SDK
  `OpenOptions` / `Engine.open(..., migrate=true, migrate_backup_dir=...)`
  ([`ADR-0.8.34 #104`](../adr/ADR-0.8.34-standing-migration-and-day2-maintenance.md))
  upgrade quiescent committed Schema `37..=39` stores to Schema `40` in a single
  verified pre-chain backup.

## 2. Schema `40` (`S40-LEDGER`) & `TABLE_MANIFEST`

`fathomdb_schema::TABLE_MANIFEST` is the single declarative registry of **`36`
tables** (`31` regular + `5` virtual, classified by `TableExportClass`), paired
with `FTS5_SHADOW_SUFFIXES`, `VEC0_NAMED_SHADOW_SUFFIXES`,
`VEC0_NUMBERED_SHADOW_PREFIXES`, and `BUILTIN_NON_VISIBILITY_TRIGGERS`
(replacing `_fathomdb_migrations` with `WITHOUT ROWID`
`_fathomdb_schema_migrations` recording `bootstrap` and `offline_migrate`
transition lineage):

- **Scope-leading composite keys (`ADR-0.8.32 #100`):** Canonical
  (`canonical_nodes`, `canonical_edges`, `canonical_property_values`),
  provenance (`canonical_node_provenance`, `source_locators`), dependency &
  closure (`source_dependencies`, `dependency_closures`), actuation
  (`actuation_receipts`, `actuation_receipt_refs`), erasure
  (`_fathomdb_erasure_requests`, `_fathomdb_erasure_pending_closures`,
  `_fathomdb_erasure_pending_redactions`), and projection (`projection_mapping`,
  `_fathomdb_projection_pending`) tables key on `(scope, ...)`, defaulting
  single-scope stores to `scope = ""`.
- **8-column `vec0` & vector spans:** Shared `vector_default` uses 64-row chunks
  and 8 metadata/auxiliary columns including `scope TEXT`; `_fathomdb_vector_spans`
  records per-vector UTF-8 head coverage (`NULL` = unknown); `_fathomdb_vector_kinds`
  holds opt-in custom node vector-kind enrollment.
- **Typed inline properties & operational store:** Nullable `properties` columns
  store sorted-key flat primitive JSON (`Str | Int(i64) | finite Float | Bool`;
  `-0.0 -> 0.0`, `NULL` when omitted/empty) indexed in `WITHOUT ROWID`
  `canonical_property_values(entity_class, write_cursor, attr_name, value_type, text_val, num_val, bool_val)`
  with 3 partial typed indexes. `operational_collections` seeds
  `projection_failures`; `operational_mutations` and `operational_state` carry
  `scope`.
- **Projection & generation tables:** `_fathomdb_projection_registry` keys on
  `PRIMARY KEY(entity_class, name)`; projection generation IDs follow grammar
  `pgen1:<32-lower-hex>`.
- **Visibility state & 60 triggers (`ADR-0.8.32 #103`):**
  `_fathomdb_read_visibility_state` holds `coalescing`, `generation`,
  `state_nonce`, `global_struct_gen`, and `global_struct_nonce` (64 lower hex).
  `_fathomdb_scope_visibility_watermarks` (`PRIMARY KEY(scope, partition_kind) WITHOUT ROWID`)
  tracks per-partition monotonic watermarks across `node:<kind>`, `node_all`,
  `edge:<kind>`, `edge_any`, `vector_ready:<kind>`, `vector_ready_all`,
  `op_log:<collection>`, `op_state`, `scope_destructive`, and `scope_dependency`.
  All `60` visibility triggers across `20` tables (`8` scope-bearing, `5`
  row-owned, `7` global metadata) remain active for uncoalesced (`coalescing = 0`)
  writes.
- **Erasure & provider metadata:** Persisted physical-erasure policy (`Autonomous`
  | `ExplicitMaintenance`) and RootDebt journal are distinct from queued
  `_fathomdb_erasure_requests` ([`explicit-maintenance-erasure/production-design.md`](../design/explicit-maintenance-erasure/production-design.md)).
  Built-in provider admission pins BGE/Mean or explicit `None` with persisted
  TC-68 verification markers ([`contracts/open-config.md`](contracts/open-config.md)).

## 3. V1 JSON wire conventions & envelopes

Across cross-SDK V1 JSON objects (`schemaVersion: 1`):

- Field names are `camelCase`, enum values are `lower_snake_case`, and new `u64`
  values (`maxWorkUnits`, `workUnits`, `writeCursor`, `asOfWriteCursor`,
  projection cursors/counts) serialize as canonical unsigned base-10 decimal
  strings (no leading zeros). Signed `i64` values (`asOfEpochMs`, inline `Int`
  properties outside `±(2^53 - 1)`) stay exact 64-bit integers (`bigint` in TS).
- Requests are recursively closed (unknown keys fail closed); responses ignore
  additive fields while rejecting unknown closed enums/unions.
- Typed error envelopes carry closed `reason` and non-disclosing RFC 6901
  `fieldPath`: `FDB_FROZEN_READ`, `FDB_PROJECTION_GENERATION`, `FDB_PAGE`,
  `FDB_EVIDENCE`, `FDB_DEPENDENCY_TRACE`, `FDB_GRAPH_EXPANSION`,
  `FDB_EMBEDDER_REQUIRED`, `FDB_SCOPE_VIOLATION`, and
  `FDB_DATA_PLANE_INTEGRITY`.
- Shared error taxonomy carries **`49` shared error classes** (`1` base + `48`
  concrete leaf classes; [`contracts/errors.md`](contracts/errors.md)).

## 4. Token grammars & partitioned frozen-read trailers

| Token / Object | Bound & wire grammar | Authenticated binding |
| --- | --- | --- |
| `FrozenReadContextV1` | `<= 1,024 B` (`492 B` unscoped / `556 B` scoped on Schema 39/40); opaque DB-local HMAC token with trailing 34 B `[0x53, 0x39]` `SurfaceTags` (`op_state_tag`, `node_all_tag`, `projection_readiness_tag`, `edge_kind_tag`) | DB ID, SHA-256 of canonicalized `ScopePolicy` (`fathomdb-scope-policy-v1\x00`), `effectiveValidAt`, `ReadContextV1.eligibility`, `SERVING_DOMAIN_V4` universal digest (`global_struct`, `current_generation`, `scope_destructive`), partitioned node/dependency watermarks |
| `PageV1.nextCursor` | `<= 2,048 B` opaque cursor (`FDB_PAGE`) | DB ID, operation, selector, frozen-context digest, limit, ordering version, last `writeCursor` |
| Ranked evidence (`fdbev1.`) | `<= 2,048 B` content-free HMAC token (`FDB_EVIDENCE`) | DB ID, frozen `context_digest`, artifact revision, provenance, projection origin, retrieval contribution |
| Graph evidence (`fdbgev1.`) | Exact `704` chars: `fdbgev1.` + `696` lower hex (`nonce[16] \|\| ciphertext[300] \|\| mac[32]`); `payload[7]` = `0` (current) or `1` (`as_of`) | DB ID, frozen context, target + terminal-edge revisions, canonical `edgePredicates`/`targetPredicates`, prefix-free `as_of` tags (`2u8 + u64` / `3u8 + i64`) |

- **Partitioned additive stability (`ADR-0.8.32 #103`):** Disjoint-`kind`
  additive writes, `AppendOnlyLog`/`LatestState` writes (against canonical/search/
  evidence/graph surfaces), disjoint-scope mutations, and disjoint `(scope, kind)`
  projection commits preserve frozen contexts; same-partition writes, destructive
  or dependency mutations in `scope`, global structural changes, and uncoalesced
  SQL fail closed. FTS5 `bm25()` raw scores reflect live corpus statistics while
  eligibility, membership, order keys, and evidence bytes stay strictly frozen.
- **Evidence resolution & `resolve_evidence_many`:** `EvidenceResolveManyRequestV1`
  accepts `1..=50` refs and returns per-slot `{ status: "resolved", resolved }`
  or `{ status: "refused", reason, fieldPath: "/evidenceRefs/{i}" }`, preserving
  order and duplicates; drifted post-decode `Edge`/`GraphArm` slots refuse
  per-slot while unaffected node-only slots resolve. Artifact-scoped
  `propertyPredicates` clear on source authorization (`traceDependency` stays
  symmetric); `GraphArm` `SearchHit.sourceId` reports the traversed edge while
  `ResolvedEvidenceV1.sourceId` resolves the returned node's canonical source.
- **Explanation & hints wire:** `Explanation.correlationId` is non-empty on
  every explained search; `PerHitExplain` carries `structural`, optional
  `vectorCosine` (`[-1.0, 1.0]` when `vectorRank != null`, else `null`),
  `graphSeedSource` (`fused_top_k | edge_fts | entity_fts | null`), and
  `graphHopDepth`. `EvidenceSearchRequestV1.hints` (default `false`) enables
  closed-enum `SearchResult.hints` with zero record content.
- **Streaming logical export container (`fathomdb.logical-export/v2`, `0.8.34` Slice 30):**
  Flat directory or strict POSIX USTAR `.tar` archive (`manifest.json` first, `<= 1 MiB`,
  `#[serde(deny_unknown_fields)]`, 155-byte USTAR `prefix` zeroed/rejected, regular-file
  typeflags `'0'`/`'\0'` only, strict octal sizes `<= 8 GiB - 1`, verified 512-byte zero
  padding and 1024-byte EOF with zero trailing bytes). Declares SHA-256, `byte_len`, and
  `row_count` for all 12 `DurableAuthority` NDJSON files, `non_canonical_terminal_cursors.ndjson`,
  and mandatory `dependency_closures.ndjson`, plus opt-in `--include-audit` (`actuation_receipts.ndjson`,
  `actuation_receipt_source_refs.ndjson`) and opt-in `--include-vectors` (packed little-endian
  uncentered `vectors.f32.bin`, `vector_rows.ndjson`, `vector_spans.ndjson`, and content-free
  `embed_probe.ndjson`; strictly omits `embedding_bin` and `mean_vec`).
