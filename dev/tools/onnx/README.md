# ONNX embedder export tooling (FathomDB 0.8.16 Slice 10)

Reproducible, **offline** tooling that exports `BAAI/bge-small-en-v1.5` from the
pinned local Hugging Face cache to an ONNX graph for the CPU-qualified
`OrtBgeEmbedder` evaluation backend (`fathomdb-embedder`, feature
`onnx-embedder`). See the [ONNX backend ADR](../../adr/ADR-0.8.16-onnx-embedder-backend.md).

The exported `.onnx` is a **generated eval asset (~133 MB) and is NOT
committed** (gitignored `*.onnx`, default export path is under `~/.cache`). The
script + this README are the committed, reproducible tooling.

## What it exports

`export_bge_small_onnx.py` loads the PINNED weights (HF revision
`5c38ec7c405ec4b44b94cc5a9bb96e735b38267a` — the same commit / weights the
candle reference pins) from the local HF cache and exports a graph whose SOLE
output is `last_hidden_state` (shape `(batch, seq, 384)`). It does **not** pool:
the Rust `OrtBgeEmbedder` applies CLS pooling + L2-norm downstream, matching the
candle path exactly. Fixed opset (14) + eval mode + fixed seed + stable
initializer order → byte-deterministic output (`--verify` asserts this).

**No model network egress.** The weights are read `local_files_only=True` from
the on-host HF cache. R-ONNX-1 is a deterministic offline export per HITL
2026-07-08.

**Fail-closed on the pinned revision.** The script loads ONLY the snapshot for
the exact pinned commit
(`snapshots/5c38ec7c405ec4b44b94cc5a9bb96e735b38267a/`) and **refuses to fall
back** to any other locally-cached BGE snapshot. If the exact revision is
absent it aborts with a clear error (it does NOT download, and it does NOT
export arbitrary weights — that would silently produce a non-reference asset
and break the candle↔ONNX equivalence measurement, Slice 15). It also
independently resolves the source snapshot's commit hash from Hugging Face's
own cache index (`scan_cache_dir`) and asserts it equals the pinned revision,
naming expected-vs-found on mismatch. Both guards run BEFORE the heavy `torch`
import, so the missing-revision path is cheap and testable without torch.

To obtain the exact pinned revision **offline**, on a networked host run:

```sh
huggingface-cli download BAAI/bge-small-en-v1.5 \
    --revision 5c38ec7c405ec4b44b94cc5a9bb96e735b38267a
```

then copy `~/.cache/huggingface/hub/models--BAAI--bge-small-en-v1.5` onto the
export host. (Point the script at an alternate cache root with `HF_HUB_CACHE`.)

## Toolchain

Use a disposable owned CPython 3.12 environment on Linux x86_64. The
[export requirements](export-requirements.txt) pin the compatible CPU Torch
2.15.0+cpu, Transformers 5.24.1, NumPy 2.5.5, and ONNX 1.23.2 wheels by hash.
From the checkout root:

```sh
export_scratch="$(mktemp -d)"
python3.12 -m venv "$export_scratch/venv"
export_python="$export_scratch/venv/bin/python"
"$export_python" -m pip install --require-hashes --no-deps --only-binary=:all: \
    -r dev/tools/onnx/export-requirements.txt
"$export_python" -m pip check
```

Verify the exact trusted local snapshot revision and the model, config and
tokenizer hashes recorded in the Candle loader before using this toolchain.
Use only the pinned `model.safetensors` weights.

## Run

```sh
HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 "$export_python" \
    dev/tools/onnx/export_bge_small_onnx.py --out "$export_scratch/model.onnx" --verify
```

`--verify` exports twice and asserts that their SHA-256 digests match. Compare
the resulting graph with the accepted digest in the exporter requirements
and the tokenizer with the pinned Candle loader digest.

## ONNX Runtime native lib (Task B — offline, no download)

`ort` is built `default-features = false` + `load-dynamic`, so the ONNX Runtime
native lib is dlopen'd at RUNTIME via `ORT_DYLIB_PATH` — `cargo build`/`check`
never download or link a native binary. An **on-host** `libonnxruntime.so.1.26.0`
(bundled in the fathomdb `.venv` onnxruntime wheel) is ABI-compatible with
`ort =2.0.0-rc.10`; no download is needed:

```sh
ORT_DYLIB_PATH=/home/coreyt/projects/fathomdb/.venv/lib/python3.12/site-packages/onnxruntime/capi/libonnxruntime.so.1.26.0
```

## Run the R-ONNX-1 real-vector test (CPU same-backend baseline)

The test is env-gated (skips cleanly when the asset is absent, e.g. on CI):

```sh
export ORT_DYLIB_PATH=/home/coreyt/projects/fathomdb/.venv/lib/python3.12/site-packages/onnxruntime/capi/libonnxruntime.so.1.26.0
export FATHOMDB_ONNX_MODEL_PATH=~/.cache/fathomdb/embedders/onnx/bge-small-en-v1.5/model.onnx
export FATHOMDB_ONNX_TOKENIZER_PATH=~/.cache/huggingface/hub/models--BAAI--bge-small-en-v1.5/snapshots/5c38ec7c405ec4b44b94cc5a9bb96e735b38267a/tokenizer.json
cargo test -p fathomdb-embedder --features onnx-embedder ort_bge_embeds_384 -- --nocapture
```

It forces the ONNX **CPU** EP (the same-backend fidelity baseline per policy
`649a8d45`; GPU is a Slice-15 re-embed speed concern) and asserts a 384-dim,
finite, L2-normalized, deterministic vector via the `Embedder` trait, with the
identity revision self-describing the loaded asset digest.
