# Default Embedder

FathomDB can embed your documents for you with a built-in, in-process embedder,
so you do not have to wire up an embedding model yourself. It is **opt-in**: a
fresh engine has no embedder configured and vector writes fail with
`EmbedderNotConfiguredError` until you enable the pinned default provider.
Caller-supplied engine providers are unsupported before 1.x in all SDKs.

> Release 0.8.34 (publication pending; newest published release: `0.8.32`), including its matching Tegra Pages route.
> Vector fidelity measures agreement with the same model's exact-f32 neighbors,
> not answer relevance. See [qualification limits](#caveats-and-limitations).

## What it is

| | |
|---|---|
| Model | `BAAI/bge-small-en-v1.5` |
| Dimensions | 384 |
| Runtime | `candle-transformers` BERT, pure-Rust, in process (no Python, no sidecar) |
| Pipeline | WordPiece tokenization (max 512 tokens) → mean-pool → L2-normalize → mean-centering → sign-bit quantization → bit-KNN (K=192) → f32 rerank → top-10 |

Documents longer than 512 tokens are truncated to the model's context window.

Projection status exposes stored mapped-head coverage: exact known/unknown and
truncated counts, known/unrepresented byte totals and unreduced known-only
fractions, or explicit cache_cold/state_changed without stale numbers. This
includes retained mapped history; it is not current-view coverage or physical
vector health. Unknown endpoints remain unknown. The stored profile dimension
is numeric; aggregate counters use exact Python ints and TypeScript decimal
strings. Existing full validation seeds the committed cache; status reads do
not force a corpus scan or model call.

Requested search snippets can expose scored_bytes (Python/Rust) or scoredBytes
(TypeScript), the exact original stored head endpoint for that returned record's
actual vector participation. Zero is known; absence/None makes no extent claim.
Offsets include original stored role-marker bytes. Text-only, nonparticipant
and standalone snippet paths do not acquire an endpoint. Chunking, calibrated
verdicts and automatic advice are separate decisions.

## Enabling it

The default embedder is gated behind a build feature so users who never use it
pay no dependency or binary-size cost. Install the embedder-enabled
distribution, then opt in at `open`.

### Python

```python
from fathomdb import Engine

engine = Engine.open("mydb.sqlite", use_default_embedder=True)
report = engine.open_report()
print(report.default_embedder.name)   # "fathomdb-bge-small-en-v1.5"
```

The published Python wheel already includes the default embedder; there is no
`default-embedder` extra to install. Install the package normally:

```bash
python -m pip install fathomdb==0.8.34
```

### TypeScript

```ts
import { Engine } from "fathomdb";

const engine = await Engine.open("mydb.sqlite", { useDefaultEmbedder: true });
console.log(engine.openReport().defaultEmbedder.name); // "fathomdb-bge-small-en-v1.5"
```

The embedder-enabled native binary is larger; see your platform package notes.

### Default OFF

If you do not pass the flag, the engine opens normally but has no embedder, and
vector writes raise `EmbedderNotConfiguredError`. This is unchanged from earlier
releases. Production engine opens in every SDK select only the pinned built-in provider
or none. Standalone trait implementations do not enable engine injection.

## First use: weight download

The model weights are **not** bundled. The first time you open an engine with
the default embedder, FathomDB downloads the pinned weight files (~133 MB total)
from a fixed Hugging Face URL set, caches them under your platform cache
directory, and verifies every file by sha256 before loading. Subsequent opens
read from the cache and do no network I/O.

This first-use download is the single, narrowly-scoped exception to FathomDB's
"no implicit network access" rule, and it is **visible**: the open report records
what happened.

```python
report = engine.open_report()
print(report.embedder_download_ms)   # Some(ms) on a cold cache, None when warm
for ev in report.embedder_events:    # per-file url, bytes, sha256, cache path
    print(ev)
```

Notes:

- **Offline / pre-warming.** Warm the cache ahead of time (e.g. in CI or an
  air-gapped build step) so the first real open does no network I/O. A cold
  cache with no network will fail the open with a clear loader error rather than
  hanging silently.
- **`HF_TOKEN`.** If set, it is sent as a bearer token for token-gated mirrors.
  The public `bge-small-en-v1.5` does not require one. No other credential
  source is consulted, and the token is never persisted.
- **Integrity.** A file whose sha256 does not match the pinned value is removed
  and the open fails; there is no trust-on-first-use.

## Mean-centering

Real embeddings cluster on a narrow cone of the vector space, which hurts
sign-bit quantization. FathomDB corrects for this by subtracting a per-workspace
**corpus-mean vector** before the sign-bit step (the full-precision rerank stays
un-centered). The mean is computed once, from the first 256 vectors you ingest,
pinned in the workspace, and not silently recomputed thereafter.

A consequence worth knowing: if the **first 256 documents** you ingest are not
representative of the rest of your corpus (for example, you load one topic
first and pivot later), the pinned mean can be skewed and retrieval quality may
suffer. The remedy is to reindex; an automatic reindex/refresh path is planned
for a later release.

## GPU acceleration (opt-in)

CUDA is an opt-in **artifact capability**, not an end-user rebuild step. A
supported CUDA-capable artifact contains both CPU and CUDA paths; CPU-only
artifacts remain usable without an NVIDIA driver. GPU acceleration is most
valuable for bulk embedding (initial ingest, re-indexing, offline evaluation).

Scope note: when an engine resolves `FATHOMDB_EMBED_DEVICE` to CUDA (whether
`auto` on a CUDA-capable artifact or forced `cuda:N`), that device is used for
**all** embedding the engine instance performs — both ingest **and** per-query
embedding of the query string. What stays **CPU-only / 1-bit (Hamming) /
deterministic regardless** is the *retrieval* machinery: the stored sign-bit
vector index, the Hamming scan over it, and RRF fusion. Because query embedding
follows the selected backend, you should query a workspace with the **same
backend that built its index** (see the cross-backend discipline below) — that is
the point of the env knob, not a footgun.

The artifact builder enables CUDA support once. Users then select its runtime
policy without recompiling:

1. **Artifact build capability.** The release/package builder selects the
   backend at build time:
   - `embed-cuda` — NVIDIA CUDA (needs the CUDA toolkit, e.g. 12.6).
   - `embed-metal` — retained build support; the public Slice 70 selection
     policy currently does not expose a Metal request.
   Application users of a supported CUDA-capable package do **not** rebuild it.
   For local Python development, use the checkout-owned noneditable wheel path:

   ```bash
   bash scripts/setup-python-owned.sh --provision \
     --features pyo3/extension-module,embed-cuda,rerank-cuda \
     --compatibility linux
   ```

   This host-local recipe requires the CUDA toolkit/linker environment and
   creates no portable release artifact. Each worktree owns its `.venv` and
   build output; never use another checkout's environment.
2. **The `FATHOMDB_EMBED_DEVICE` environment variable** selects the device at
   runtime: `auto` · `cpu` · `cuda:N` (GPU N). The unset/default policy is `auto` only on a CUDA-capable artifact;
   it is resolved once, when the engine opens, and the result is exposed in `OpenReport`.
   `auto` probes CUDA and records a typed CPU result when CUDA is unavailable;
   a CPU-only artifact records `cuda_not_compiled`; `cpu` never probes CUDA; and
   `cuda:N` is forced and raises a typed open error if it cannot be used. Bare `cuda`, `metal`,
   whitespace/case variants, and other spellings are configuration errors —
   embedding never silently changes a forced GPU request into CPU execution.

The device is **not** part of the embedder identity. Python and TypeScript expose
the resolved open-time evidence as `embedder_device_resolution` /
`embedderDeviceResolution`; selection remains the environment variable rather
than a new binding-specific setting. `FATHOMDB_RERANK_DEVICE` independently
selects the optional cross-encoder with the same exact `auto` · `cpu` ·
`cuda:N` grammar. A forced `cuda:N` reranker request fails typed rather than
running CE on CPU.

### CUDA library and GPU requirements

The CUDA artifacts are built with CUDA 12.6 and need:

- **An NVIDIA driver of 560.28.03 or later** (the CUDA 12.6 minimum). A
  newer driver, CUDA 13 drivers included, runs them.
- **A GPU of compute capability 7.5 or later on x86_64** (Turing: GeForce
  RTX 20 and GTX 16 series, Quadro RTX and T series, Tesla T4, and every
  later GPU). The Jetson artifacts target the AGX Orin. A GPU below the
  floor is refused with `cuda_incompatible` before FathomDB builds a device
  on it. `auto` tries only the first visible GPU, so on a host with an older
  GPU at index 0 set `CUDA_VISIBLE_DEVICES` to a supported one.
- **CUDA 12 cuBLAS and cuRAND libraries** (CUDA 12.x; tested with cuBLAS
  12.1 to 12.9). A CUDA toolkit provides them, as do the PyPI wheels. If
  one is missing, reports another major, or lacks a function FathomDB uses,
  FathomDB refuses it before any GPU work with the typed kind
  `cuda_library_unavailable` (reason `missing`, `wrong_major` or
  `missing_symbol`): a forced `cuda:N` fails with the library, file,
  version and remedy, and `auto` runs on CPU with that reason. The process
  writes one `fathomdb-cuda-libraries {json}` line to stderr. The remedy,
  which also covers a host with only CUDA 13 libraries:

  ```sh
  pip install nvidia-cublas-cu12 nvidia-curand-cu12
  export LD_LIBRARY_PATH="$(python3 -c 'import nvidia.cublas as m; print(m.__path__[0])')/lib:$(python3 -c 'import nvidia.curand as m; print(m.__path__[0])')/lib:$LD_LIBRARY_PATH"
  ```

  The CUDA library loader does not search Python's site-packages on Linux,
  so both directories must be on `LD_LIBRARY_PATH`.

`fathomdb doctor cuda-libraries` shows which files a process loads and why
one is refused ([CLI reference](reference/cli.md)); the open report's CUDA
device facts list them too (`cuda_libraries` in Rust and Python,
`cudaLibraries` in TypeScript).

FathomDB-built artifacts (the wheels, npm packages and CLI) link the CUDA
runtime statically, so their CPU mode loads on a host without `libcudart`.
The published `candle-kernels-fathomdb` 0.13.0 fork also owns static CUDART
linkage for independent Rust CUDA consumers. Source builds need the CUDA toolkit,
including its static runtime archive; set `CUDA_PATH` to that toolkit and make
`nvcc` and the required linker libraries available. CUDA driver discovery stays
dynamic and starts only when the selected runtime path needs CUDA. cuBLAS and
cuRAND remain runtime requirements for CUDA execution.

### Embedding and cross-encoder on one GPU

`FATHOMDB_EMBED_DEVICE=cuda:0` and `FATHOMDB_RERANK_DEVICE=cuda:0` may select
the same GPU in one process. They create independent Candle model instances;
there is no resource manager, device reservation, or hard Candle memory cap.
GPU utilization and memory observations are sampled device-wide values, not a
per-request allocation or performance guarantee. The vector index, bit-KNN,
exact-f32 database rerank, FTS, RRF fusion, graph, and storage remain CPU-only
regardless of where embedding or CE runs.

### Opt-in GPU allocation evidence

An explicit `FATHOMDB_EMBED_DEVICE=cuda:0` request together with
`FATHOMDB_GPU_ALLOCATION_WITNESS=1` asks the built-in default embedder open path
for a `fathomdb.tegra-gpu-allocation-witness/v2` record. Discrete devices use
`global_free` with the device-wide model/control observations and sole-consumer
precondition. Integrated Tegra devices require `private_pool_used`: checked
completion on the held context, at least 64 MiB of live model USED growth, and
a touched 64 MiB control in that same pool that returns exactly to its baseline.
The record also retains device/process/context identity and a real 384-dimensional
forward result. Global free-memory readings remain truthful diagnostics on the
private method; a negative global delta does not replace its private-pool proof.
An integrated device without the required private pool refuses the requested
witness; this does not add a new ordinary-open pool policy or a fallback method.
See the [Tegra publication contract](operations/tegra-pages-publication.md#current-allocation-witness-contract).

### Node.js on Jetson: load fathomdb first

This applies to a Node.js addon built with CUDA (`embed-cuda` or
`rerank-cuda`) on an NVIDIA Jetson running Linux AArch64. That includes the
`fathomdb-linux-arm64-gnu-tegra` package for a confirmed classic Jetson Orin. It is installed as an exact-version tarball from the
Tegra Pages site, at the same version as `fathomdb`, after
checking its published SHA-256; see
[TypeScript install](install/typescript.md#classic-jetson-orin-with-cuda).
The generic Linux AArch64 npm package is CPU-only and does not need any of
this. Python's Tegra wheel starts CUDA at import instead; see "Jetson: private
CUDA memory pool" below.

The Tegra Node addon build includes `tegra-pool`, creating a private
pool at first CUDA device use when its Tegra checks pass. The generic arm64 npm package remains
CPU-only.

Starting CUDA at import is an AArch64-only exception: the Linux x86_64 npm
package never probes the CUDA driver at import. A missing driver never fails
the import on either.

On a Jetson, the CUDA driver must reserve one large range of the process's
virtual address space when it starts. On the Jetson AGX Orin 64 GB that range
is about 61 GiB. Node.js scatters its JavaScript heap across the same region
as the heap grows. Once an application holds roughly 70 MiB or more of
JavaScript data, CUDA may be unable to start at all. The FathomDB addon
therefore starts CUDA as soon as Node loads it, which secures that first
reservation, so later heap growth can no longer stop CUDA from starting.
CUDA's default memory pool can still need further address space later; see
"Steady embeddings can be slower" below.

**What to do:** load fathomdb before your application builds large in-memory
data. Either make it the first import of your entry module:

```ts
import { Engine } from "fathomdb"; // first import of the entry module
```

or start Node.js with it preloaded, which runs before any application code:

```bash
node --import fathomdb app.js
# or
NODE_OPTIONS=--import=fathomdb node app.js
```

**What to expect:**

- The process's virtual size (`VSZ`, `VmSize`) grows by about 61 GiB right
  after the import. This is reserved address space, not RAM. Resident memory
  grows by about 1–3 MiB. The import takes about 12 ms longer, or about 120 ms
  longer when the GPU has been idle.
- CUDA starts once per process. Loading fathomdb first inside a
  `worker_threads` worker works the same way.
- When every component that the addon was built to run on CUDA is set to
  `cpu` at the time fathomdb is loaded, the addon does not start CUDA at all.
  That means `FATHOMDB_EMBED_DEVICE` if its embedder was built with CUDA, and
  `FATHOMDB_RERANK_DEVICE` if its cross-encoder was built with CUDA.
- `FATHOMDB_CUDA_EARLY_INIT=off` turns early start-up off. Use it only if
  you must not reserve the address space before opening an engine. A large
  heap can then stop CUDA from starting again.
- With no visible GPU, the import still succeeds silently, and `auto` uses
  the CPU.

**Symptom of a late import.** If `cuInit` fails after the heap grew before
fathomdb was loaded, a forced `cuda:N` open fails with `EmbedDevicePolicyError`
(`FDB_EMBED_DEVICE_POLICY`, kind `cuda_probe_failed`), or
`RerankerDevicePolicyError` for the cross-encoder. The message may continue
with `cuInit returned CUDA_ERROR_OUT_OF_MEMORY` and name both remedies when
the latest probe of that component still records that failure. Concurrent
probes of the same component can replace this best-effort hint; the error
code, kind and forced-CUDA refusal remain stable. Under
`auto` the engine uses the CPU instead, and
`openReport().embedderDeviceResolution.reason` is `cuda_probe_failed` for
the failed embedder probe.

**Why a late import can still fail.** Loading fathomdb only helps if the
address space still has room. In measurements on the AGX Orin 64 GB, a heap
of about 74 MiB before the first CUDA use made CUDA fail to start in about
half of the processes, and a heap of about 160 MiB or more in all of them.
Freeing data or forcing garbage collection did not help. Load fathomdb
earlier instead of retrying.

**Steady embeddings can be slower.** CUDA's default memory pool on the
Jetson needs a further contiguous range of about 20 GiB. When the process
layout cannot provide it, FathomDB falls back to synchronous GPU allocation.
Steady-state embeddings are then about 1.8–2.8 times slower: about 25 ms
against 9–15 ms per embedding on the AGX Orin 64 GB. Loading fathomdb first
does not prevent this, and most Node.js processes in the measurements took
this path. Results are correct either way.

These measurements come from one Jetson AGX Orin 64 GB (L4T R36, CUDA 12.6).
Other Jetson models are unmeasured. So are non-Tegra AArch64 Linux CUDA hosts
such as Grace Hopper, GB10 and SBSA servers, which also build this behaviour.
These non-Tegra ARM+GPU configurations are not known-working CUDA environments
and are excluded from 0.8.34 qualification; no GPU support claim is implied.

### Jetson: private CUDA memory pool

Since 0.8.28, FathomDB on the Jetson AGX Orin 64 GB has its own CUDA
memory pool, capped at 3 GiB, that hands freed memory back to the system at
once. Every allocation that fits succeeds, and the memory is returned when
the work ends, without the slower synchronous path described above.

Every FathomDB build with CUDA on AArch64 Linux includes the pool:
`embed-cuda` and `rerank-cuda` imply the `tegra-pool` Cargo feature, and
naming `tegra-pool` as well is accepted and redundant. That covers the Tegra
Python wheel (`fathomdb==<version>+tegra`), the Tegra Node package and a Rust
project built with `embed-cuda`. x86_64 builds compile none of it. Other
Jetsons and other AArch64 CUDA hosts keep the earlier behaviour unless the
pool mode is `on` and they pass the remaining checks.

- **Python starts CUDA at import.** The Tegra wheel starts the CUDA driver
  once when `fathomdb` is imported, under the same rules as the Node addon
  above (skipped when every CUDA-capable policy is `cpu`, or with
  `FATHOMDB_CUDA_EARLY_INIT=off`). In Python and Node the pool is used
  only if that start-up ran.
- **Rust needs no extra call.** A Rust process has no import hook. The pool
  accepts the CUDA start-up that FathomDB's own device check makes when an
  engine opens with CUDA, so a Rust program gets the pool without calling
  anything (its report shows `module_load_init` `not_at_load` with reason
  `private_pool`). `FATHOMDB_CUDA_EARLY_INIT` has no effect in Rust; turn
  the pool off with `cuda_pool = off`.
- **Other AArch64 hosts start CUDA at import too.** On an AArch64 Linux host
  that is not a Jetson (Grace, Graviton, SBSA servers), a Python extension
  built from source with CUDA also starts CUDA at import, so the `fork` rule
  below applies there as well. Node already behaves this way. No published
  artifact targets these hosts.
- **`fork` breaks CUDA in children.** After `import fathomdb`, a
  `multiprocessing` child created with the `fork` start method cannot use
  CUDA. Use `spawn` or `forkserver` (the Linux default from Python 3.14), or
  set `FATHOMDB_CUDA_EARLY_INIT=off` before import if the application must
  defer CUDA initialization; that disables this early-init path.
- **Settings.** Each is an open setting in every SDK (Rust `EngineConfig`,
  Python `EngineConfig` or keyword, TypeScript `engineConfig`) and a flag
  on `fathomdb doctor gpu`, `reranker-gpu` and `cuda-allocator`. Its
  environment variable applies only when no open sets it:
  - `cuda_pool` (`cudaPool`, `--cuda-pool`): `auto` (default), `on`, or
    `off` (the earlier behaviour); fallback `FATHOMDB_POOL_MODE`;
  - `cuda_pool_max_size` (`cudaPoolMaxSize`, `--cuda-pool-max-size`): the
    cap in bytes, at least 32 MiB (the CLI flag and the environment also
    take `<n>G` or `<n>M`); fallback `FATHOMDB_POOL_MAXSIZE`;
  - `cuda_pool_release_threshold` (`cudaPoolReleaseThreshold`,
    `--cuda-pool-release-threshold`): `0` or `max`; fallback
    `FATHOMDB_POOL_RELEASE_THRESHOLD`. With `0` (the default), freed GPU
    memory returns to the system automatically; FathomDB never holds freed
    memory. With `max`, freed GPU memory stays reserved for reuse while
    any FathomDB model is open in the process, and is returned when the
    last one closes. "Closes" means the model is dropped, which can be
    shortly after `close` returns.

  A malformed environment value turns the pool off; it never stops the
  process. `cuda_pool = off` turns the pool off; it does not stop the Node
  and Python import-time CUDA start-up, which `FATHOMDB_CUDA_EARLY_INIT`
  controls.
- **One pool configuration per process.** The GPU pool settings
  (`cuda_pool`, `cuda_pool_max_size`, `cuda_pool_release_threshold`) are
  fixed once per process: by the first open that passes any of them, or, if
  none does, by the `FATHOMDB_POOL_*` environment variables (or their
  defaults) at the first GPU use. A later open that sets one of them to a
  different value fails with an invalid-argument error naming the setting
  and the value in force. Closing every engine does not reset them. Opens
  that omit them never fail this way. An open that sets any of them fixes the
  configuration on every platform, including machines where the pool never
  engages (x86, discrete GPUs, CPU-only engines). Whether an open that omits
  them fixes the configuration depends on whether it builds a GPU device; set
  the same values on every open, or on none.

  In practice: pick one set of values per process, or leave them unset. A
  test suite that runs in one process (for example a single pytest run)
  must not open engines with different pool settings; run such cases in
  separate processes.

  A `cuda_pool_max_size` larger than the GPU's memory cannot be checked
  until the pool is created; the pool is then turned off, and the allocator
  report's reason is `invalid_setting`.
- **Usable size.** On JetPack 6 a capped pool serves about a third of its
  cap, so the 3 GiB default serves about 1 GiB (FathomDB's peak measured on
  the Orin was 288 MiB), and `FATHOMDB_POOL_MAXSIZE` buys about a third of
  its value. A cap near total device memory is not recommended.
- **When the pool is full**, the request fails with
  `CudaPoolExhaustedError`, and the next request runs normally.
- **Module models have explicit lifetime.** Standalone `embed_batch_cls` /
  `embedBatchCls`, module-level `rerank`, and the engine rerank path share
  process caches. They retain model ownership until
  [explicit release](#release-module-models) or process exit. Under `max`,
  the pool keeps its reservation while an owner remains. Engine-owned Mean
  providers have a separate close lifecycle.
- **Do not reset the GPU context underneath FathomDB.** Detected generation
  loss raises `CudaContextLostError` and emits one
  `fathomdb-cuda-context-lost` line per process. Further CUDA construction,
  embedding, and cached reranking on that device refuse until process restart.
  Close and explicit release relinquish Rust ownership, workers, and locks;
  lost native handles/allocations can remain as a frozen live set until restart.
  Opaque native host bytes have no established hard bound, and successful close
  does not certify residue reclamation. Selected completed-construction loss
  and teardown cases are qualified; reset during inference and same-process
  CUDA recovery remain unsupported.

`fathomdb doctor cuda-allocator` shows which allocator a process gets and
why ([CLI reference](reference/cli.md)). Each SDK's open report carries the
same decision on the CUDA device facts: `cuda_allocator` in Rust and Python,
`cudaAllocator` in TypeScript.

## Release module models

Use explicit release when a long-lived process has finished standalone CLS or
cross-encoder work and wants to drop the cached models. It releases both caches
before success, including the cross-encoder cache used by engine reranking.
It does not close an Engine or release its engine-owned Mean provider.

| SDK | Call | Busy outcome |
| --- | --- | --- |
| Python | `fathomdb.release_models()` | `OverloadedError` |
| TypeScript | `await releaseModels()` | rejected Promise with `OverloadedError` |
| Rust SDK | `fathomdb_sdk::release_models()?` | `ErrorKind::Overloaded` |

First let your admitted model calls finish, then release:

```python
from fathomdb import embed_batch_cls, release_models

vectors = embed_batch_cls(["one document"])
release_models()
# A later healthy call reloads on demand.
again = embed_batch_cls(["one document"])
release_models()
```

```ts
import { embedBatchCls, releaseModels } from "fathomdb";

const vectors = await embedBatchCls(["one document"]);
await releaseModels();
const again = await embedBatchCls(["one document"]);
await releaseModels();
```

Concurrent loading, cache waits, inference, or another release causes immediate
refusal, without clearing either cache or disturbing admitted work. New module
model work also refuses while native teardown runs. Wait for those calls and
retry; release does not wait for active inference. Python performs native model
work and destruction outside the GIL. Empty and repeated calls succeed without
model construction, downloads, or CUDA initialization.

Healthy reload is supported. Release clears healthy unavailable/policy
memoization, but does not reset process pool settings or erase terminal CUDA
loss. Detected loss still requires process restart. Automatic idle release and
same-process CUDA recovery are not provided.

## Measured speedup

Re-embedding a 2,000-document corpus, single-stream, on one RTX 3090 vs CPU
(`cargo run --release --example gpu_speedup`):

| Path | CPU | CUDA (`cuda:0`) | Speedup |
|------|-----|-----------------|---------|
| per-document `embed()` | 17.8 docs/s | 276.8 docs/s | **15.6×** |
| batched `embed_batch()` | 8.8 docs/s | 821.8 docs/s | **93×** |

Bulk re-embed end-to-end (CPU per-doc → CUDA batched) is **~46×**. On CPU,
batching is *slower* than per-document calls (padding overhead with no
parallelism to amortize it); on GPU, batching wins decisively. A 27-hour CPU
re-embed becomes minutes.

## Cross-backend discipline

Stored vectors are valid only for the exact embedding function that produced
them — model, revision, **and backend numerics**. `EmbedderIdentity`
(name/revision/dim) is the cheap pre-filter: it catches a model/revision/dim
mismatch but **not** numeric divergence between two backends sharing one
identity.

The engine checks stored identity/dimension before numerical verification. For
built-in-provider stores it compares pinned probes with the stored baseline when
verification is needed. Actual divergence refuses **open**, returning no Engine,
with `VectorEquivalenceMismatchError`; provider/probe failure or invalid output
raises `VectorVerificationError` instead. There is no attached `dense_disabled`
mode and no automatic provider-free retry.

An unchanged persistent fingerprint reuses prior acceptance with zero probe
embeds. It binds identity, pinned mean, probes, floors and baseline, but excludes
device/runtime/library/driver facts. Same-identity backend drift therefore may
reuse acceptance without a fresh check. Markers are not tamper evidence; keep
build-and-read backend provenance consistent rather than treating a marker as
cross-backend certification.

A caller can deliberately reopen with no provider for mutable canonical, text,
lifecycle and erasure access, subject to the ordinary validation rules. This is
not verification, a read-only quarantine or automatic dense repair. In particular,
a no-provider rebuild can invalidate dense state without a usable provider.
See [errors](reference/errors.md) for typed failures and operational limits.

## Caveats and limitations

- **Vector fidelity (historical 0.8.30 baseline).** The historical 0.8.30 Orin
  TC5 direct-vector baseline measurement reports
  recall@10 **0.958** (95% CI **0.938–0.974**) across 100 frozen query ordinals,
  7,666 eligible rows, K=192 and an exact-f32 top-10 reference. It measures
  quantization fidelity for the same model. FTS, fusion, graph and cross-encoder
  routes did not run in those measurements; this is not answer relevance or a
  general retrieval-quality guarantee. The evidence was assembled after scoped
  executor recoveries; the original wrapper failures remain recorded in the
  [historical 0.8.30 qualification status](https://github.com/fathomadb/fathomdb/blob/release/0.8.30/dev/plans/0.8.30/features/slice-70/status.md).
- **Memory measurements are bounded.** The paired Orin Node 25 default-heap
  comparison covered ten minutes per ON/OFF arm. The diagnostic ON RSS-slope
  assessment passed while OFF growth failed; the original protocol result
  remains UNMEASURED. Neither establishes a general shipping plateau, an
  hour-scale bound, or a cause for opaque host RSS growth.
- **Retrieval latency grows with corpus size.** There is no ANN index — the
  vector arm is a full scan. See
  [compatibility § performance posture](compatibility/index.md).
- **Topic-drift mean** (see above): pinned on the first 256 docs; reindex to
  refresh.
- **Caller-supplied engine embedders** are unsupported before 1.x across Rust,
  Python and TypeScript; production selects the built-in default or none.

## Upgrading an existing workspace

A workspace that was previously opened **without** the default embedder recorded
a `fathomdb-noop` embedder identity. Re-opening it with the default embedder
fails closed with an identity mismatch — this is intentional: vector identity
belongs to the embedder, and silently re-embedding under a new model would
corrupt retrieval. To adopt the default embedder (or switch embedder models) on
existing data, export the canonical store with `fathomdb export` and import it
into a fresh store with `fathomdb import` (`fathomdb.logical-export/v2`), which
validates the target embedder probe and re-embeds cleanly without destructive
in-place swaps. See the [CLI reference](reference/cli.md).

## See also

- `OpenReport` fields: [Python](install/python.md), [TypeScript](install/typescript.md)
- Vector identity rationale: [Embedder Identity](positions/embedder-identity.md)
