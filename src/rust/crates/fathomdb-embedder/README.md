# fathomdb-embedder

Built-in embedder and reranker runtimes for **FathomDB**, a local-first embedded retrieval engine
built on SQLite.

This crate implements the [`fathomdb-embedder-api`](https://crates.io/crates/fathomdb-embedder-api)
`Embedder` trait, and carries the weight-loading, caching and integrity-checking machinery that
turns a pinned model name into a usable embedder.

## Is this the crate you want?

For application embedding through the Python/TypeScript-equivalent Rust surface,
use [`fathomdb-sdk`](https://crates.io/crates/fathomdb-sdk) with its
`default-embedder` feature and opt in at open. Lower-level consumers can use
[`fathomdb`](https://crates.io/crates/fathomdb) or
[`fathomdb-engine`](https://crates.io/crates/fathomdb-engine) with the same feature;
the engine pulls this crate in.

Depend on it directly if you want to construct an embedder yourself, or want the reranker without
the engine. Production engine admission before 1.x still accepts only the
pinned default or none; standalone construction does not enable injection.

## Status: pre-1.0, beta

The 0.8.x line is under active development. The public surface can change between minor releases.

## Defaults cost nothing

With no features enabled, this crate has **one dependency**
(`fathomdb-embedder-api`), pulls in no model runtime, and performs no
network access. Everything below is opt-in at build time.

## Features

| Feature | What it adds |
| --- | --- |
| `default-embedder` | `CandleBgeEmbedder` — the pinned default (`fathomdb-bge-small-en-v1.5`, 384 dimensions) on the qualified `candle-*-fathomdb` 0.13.0 fork runtime — plus `NomicEmbedder` (768 dimensions) and the `loader` module. |
| `onnx-embedder` | `OrtBgeEmbedder`, the same BGE model under ONNX Runtime, carrying its own distinct embedder identity (`fathomdb-bge-small-en-v1.5-onnx`). Useful where the candle stack is not viable. |
| `default-reranker` | `CandleTinyBertReranker` (`fathomdb-ms-marco-TinyBERT-L2-v2`) — cross-encoder scoring of `(query, passage)` pairs. |
| `embed-cuda` / `embed-metal` | Candle GPU build support. The public embedder policy currently selects CUDA only. |
| `rerank-cuda` / `rerank-metal` | GPU execution for the reranker. |

GPU features are build-time opt-ins. The embedder policy is selected at runtime
only through `FATHOMDB_EMBED_DEVICE`: `auto` (the default), `cpu`, or
`cuda:N`. On a CUDA-capable artifact, `auto` selects a compatible visible CUDA
device or records a typed CPU outcome; `cpu` never initializes CUDA; and
`cuda:N` fails rather than falling back. CPU-only artifacts report
`cuda_not_compiled` for `auto`. `FATHOMDB_RERANK_DEVICE` is separate: its
strict `auto|cpu|cuda:N` grammar and forced-CUDA error behavior apply only to the
reranker, never the embedder.

CUDA features imply `tegra-pool`: qualified AGX Orin builds use the private
pool, while generic AArch64 CPU artifacts do not acquire CUDA capability. CUDA
Python/Node builds on AArch64 can initialize the driver at import; select CPU
policies before import or use the documented early-init control. See the
[embedder guide](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/docs/embedder.md)
for pool configuration, fork/linkage requirements and import/fork limits.

## Cache ownership

The application SDKs expose explicit `release_models()` / `releaseModels()` for
the shared standalone CLS and cross-encoder caches. Engine-owned Mean providers
have a separate close lifecycle. Concurrent admitted model work makes explicit
release refuse without clearing either cache; healthy calls can later reload.
Release preserves terminal CUDA generation loss until process restart. See
[the lifecycle guide](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/docs/embedder.md#release-module-models).

## Weight loading

The `loader` module (under `default-embedder`) fetches pinned weights on first use, verifies them by
SHA-256, and caches them under `~/.cache/fathomdb/embedders/`. Subsequent loads are cache hits and
touch no network. Both outcomes are reported as structured `EmbedderEvent`s, which the engine
surfaces in its open report — so "did this open hit the network?" is an answerable question rather
than a guess.

## Install

```bash
cargo add fathomdb-embedder --features default-embedder
```

## License

MIT. See the `LICENSE` file shipped in this crate.

Source, issues and full documentation: <https://github.com/fathomadb/fathomdb>
