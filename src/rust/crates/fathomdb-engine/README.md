# fathomdb-engine

The core of **FathomDB** — a local-first, embedded retrieval engine for application and agent
workloads. Storage, schema admission/bootstrap, ingest, projection maintenance and hybrid query live here.

> Rust applications sharing the Python/TypeScript surface should use
> [`fathomdb-sdk`](https://crates.io/crates/fathomdb-sdk). The
> [`fathomdb`](https://crates.io/crates/fathomdb) crate is the lower-level facade.
> Depend on `fathomdb-engine` directly for lower-level features or to build a binding.

## Status: pre-1.0, beta

The 0.8.x line is under active development. The public surface can change between minor releases,
and scale/stability guarantees are staged for 0.9.x and later.

## What it is

A single-file SQLite database (bundled `rusqlite`, plus the `sqlite-vec` extension) with an engine
process model layered on top:

- **Canonical rows are the source of truth.** Callers write nodes and edges; the engine owns every
  derived structure.
- **Projections are engine-owned and declarative.** `configure_projections` diffs a caller's
  declaration against the durable registry and backfills the difference. FTS5 and filterable
  projections build in the same transaction; vector and rankable targets are deferred to a
  background scheduler.
- **Retrieval is hybrid.** FTS5 lexical search and `sqlite-vec` dense retrieval are fused, with
  optional cross-encoder reranking, an optional graph-expansion arm, and a typed soft-fallback
  report when a branch cannot contribute.
- **Provenance is mandatory.** Every canonical row carries a `SourceId`, which is what makes
  `erase_source` able to erase it — including its FTS, vector and secondary-index shadows — at rest.
- **Records have a lifecycle.** `transition` and `purge` move and hard-erase governed nodes;
  `ReadView` selects existence and world-time validity for the read verbs.

Public open in `0.8.34` creates missing/empty databases at schema **40**
(`39` in `0.8.32`) with `PRAGMA auto_vacuum = INCREMENTAL` and defaults to
accepting only committed Schema **40** for nonempty stores (no default
automatic migration; symlink and reparse-point `.lock` sidecars are refused).
Committed Schema 37, 38, and 39 stores upgrade in one chain
(`37 -> 38 -> 39 -> 40`) via explicit offline `fathomdb migrate --backup-dir
<dir> <db-path>` in `fathomdb-cli` or opt-in
`Engine::open_with_choice_config_create_and_migrate` (`migrate = true` with an
explicit `migrate_backup_dir`, failing closed if omitted; in-place migrated
stores retain `PRAGMA auto_vacuum = NONE` until rebuilt via
`fathomdb export`/`import`). Runtime `Engine::backup` (hot `VACUUM INTO`
snapshot on a pooled reader connection without acquiring the writer mutex +
`<out>.sha256` sidecar) and `Engine::compact` (bounded `PRAGMA
incremental_vacuum` + passive WAL checkpoint) are un-gated on `Engine`.
Schema 40 retains opt-in `ScopePolicy` caller isolation (single-scope default
`scope = ""`) and partitioned frozen-read additive stability (`ADR #103`) so
disjoint-kind, disjoint-scope, and operational-store writes do not drift
unrelated frozen read contexts.

## Install

```bash
cargo add fathomdb-engine
```

## Cargo features

| Feature | Effect |
| --- | --- |
| `operator` | Un-gates the operator / migration / export-import / recovery seam (`rebuild_*`, `excise_source`, `dump_*`, `trace_source_ref`, `truncate_wal`, `verify_embedder`, `check_integrity`, `safe_export`, `verify_export_file`, `compact_offline`, `export_logical_archive_v2`, `import_logical_archive_v2`, `migrate_to_current`, `plan_migration_chain`, `read_migration_history`, `restore_migration_backup`, `recompute_mean`). A gate, not a behaviour switch. |
| `default-embedder` | Lets the engine materialise its pinned default embedder at open time. Weights are fetched on first use and cached under `~/.cache/fathomdb/embedders/`. Without the feature, asking for the default embedder returns a typed error rather than touching the network. |
| `default-reranker` | Enables the built-in cross-encoder reranker. |
| `embed-cuda` / `embed-metal` | GPU acceleration for embedding (opt in at build time, select at runtime with `FATHOMDB_EMBED_DEVICE`). |
| `rerank-cuda` / `rerank-metal` | GPU acceleration for the reranker (`FATHOMDB_RERANK_DEVICE`). |

Defaults are empty: a plain `cargo add fathomdb-engine` pulls no model runtime and performs no
network access.

## Related crates

| Crate | Role |
| --- | --- |
| [`fathomdb-sdk`](https://crates.io/crates/fathomdb-sdk) | Rust application SDK, peer of Python and TypeScript |
| [`fathomdb`](https://crates.io/crates/fathomdb) | Lower-level engine facade |
| [`fathomdb-schema`](https://crates.io/crates/fathomdb-schema) | Versioned migration registry |
| [`fathomdb-query`](https://crates.io/crates/fathomdb-query) | Query compilation and the JSON filter AST |
| [`fathomdb-embedder`](https://crates.io/crates/fathomdb-embedder) | Built-in embedder runtimes |
| [`fathomdb-embedder-api`](https://crates.io/crates/fathomdb-embedder-api) | The `Embedder` trait contract |

## License

MIT. See the `LICENSE` file shipped in this crate.

Source, issues and full documentation: <https://github.com/fathomadb/fathomdb>
