//! FathomDB 0.8.18 Slice 0 U3 — cross-backend vector-equivalence CALIBRATION
//! harness (R-CAL-1..R-CAL-4).
//!
//! A MEASUREMENT INSTRUMENT (calibrate, do NOT enforce) that feeds the 0.8.18
//! #5 D4 tolerance floor (both components: the Phase-1 binary-code flip count
//! and the Phase-2 un-centered L2). It EXTENDS the 0.8.16 same-backend baseline
//! (`candle_onnx_equivalence.rs`) with:
//!
//!   * **R-CAL-1 — strict per-leg PROCESS isolation.** candle selects its
//!     device process-globally from `FATHOMDB_EMBED_DEVICE`, so in-process
//!     per-leg device switching is forbidden. Each `(vendor, device)` leg runs
//!     in its OWN subprocess (the test binary re-invokes itself, running only
//!     `calibration_leg_worker`, with `FATHOMDB_EMBED_DEVICE` set ONCE at child
//!     start). GPU calibration uses the strict `auto` policy: it records the
//!     effective CPU/CUDA outcome and measures GPU only when CUDA was selected.
//!     A forced `cuda:N` request instead fails when unavailable and is never
//!     converted into a CPU leg.
//!   * **R-CAL-2 — reproduce the 0.8.16 CPU baseline.** `Cls` pooling pinned on
//!     BOTH candle + ONNX; candle-CPU↔ONNX-CPU over the 45 probes **hard-asserts
//!     0 sign flips + cosine ≥ 0.99** (a real `assert!`, not printed output).
//!   * **R-CAL-3 — emit both #5 representations per leg-pair.** cosine / L2 /
//!     max-abs Δ / raw-sign flips / **mean-centered** flips (using a REAL
//!     engine-pinned `mean_vec` fixture — mean=0 is raw-sign ONLY, not a proxy)
//!     / P2 un-centered L2.
//!   * **R-CAL-4 — durable results regardless of outcome:** renders the
//!     record `dev/plans/runs/0.8.18-slice-0-cross-backend-calibration.md`.
//!     A run writes the committed file only with
//!     `FATHOMDB_WRITE_CALIBRATION_RECORD=1`; otherwise the render goes to
//!     `CARGO_TARGET_TMPDIR`, which later runs overwrite freely. A render
//!     without measured candle-CUDA rows refuses to replace a tracked record
//!     that has them.
//!
//! **Build/run discipline:** a build without `embed-cuda` runs the CPU legs
//! only and records the candle-CUDA rows PENDING. The candle-CUDA leg runs
//! under `--features …,embed-cuda` with `FATHOMDB_EMBED_DEVICE=auto` on a CUDA
//! host (the feature-complete gate builds that set); add
//! `FATHOMDB_WRITE_CALIBRATION_RECORD=1` to refresh the committed record.
//! ONNX runs on CPU only: ONNX Runtime GPU execution providers are not a
//! supported FathomDB configuration, so there is no ONNX GPU leg.
//!
//!   * **R-CAL-5 — `calibration_candle_cuda_leg_measures_on_gpu` (item-level
//!     `#[cfg(feature = "embed-cuda")]`, gate-only).** A host that DOES build
//!     `embed-cuda` (e.g. the feature-complete gate) must
//!     actually MEASURE the candle-CUDA leg, not silently record it PENDING:
//!     this test hard-fails (`live::require_live_or_skip` under
//!     `FATHOMDB_REQUIRE_LIVE=1`) when the `auto` policy does not select
//!     `cuda`, and otherwise asserts sane CPU↔CUDA and CUDA↔ONNX-CPU
//!     calibration bounds. `calibration_reports_p1_flips_and_p2_l2`'s own
//!     CUDA-leg fallback goes through the same live check when `embed-cuda`
//!     is compiled in (CPU-only builds keep the plain PENDING eprintln).
//!
//! ENV-GATED like the baseline: set `ORT_DYLIB_PATH`, `FATHOMDB_ONNX_MODEL_PATH`,
//! `FATHOMDB_ONNX_TOKENIZER_PATH` (and warm the candle HF cache) to run the ONNX
//! legs; unset ⇒ ONNX legs skip cleanly, candle-only paths still run.
//!
//! ```sh
//! # CPU legs; renders to CARGO_TARGET_TMPDIR:
//! cargo test -p fathomdb-embedder --features default-embedder,onnx-embedder \
//!     --test cross_backend_calibration -- --nocapture
//!
//! # Refresh the committed record, CUDA rows included (CUDA host):
//! FATHOMDB_WRITE_CALIBRATION_RECORD=1 FATHOMDB_EMBED_DEVICE=auto \
//!     cargo test -p fathomdb-embedder \
//!     --features default-embedder,onnx-embedder,embed-cuda \
//!     --test cross_backend_calibration -- --nocapture
//! ```
//!
//! Compiles to nothing unless BOTH features are on, so the default
//! `cargo clippy/check --workspace --all-targets` sees an empty test crate.
#![cfg(all(feature = "default-embedder", feature = "onnx-embedder"))]

#[path = "support/live.rs"]
mod live;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use fathomdb_embedder::{CandleBgeEmbedder, OrtBgeEmbedder, OrtPooling, Pooling};
use fathomdb_embedder_api::Embedder;

const PROBES: &str = include_str!("fixtures/candle_onnx_equivalence_probes.txt");
/// REAL engine-pinned mean_vec (little-endian f32[384]) produced by
/// `fathomdb-engine/tests/gen_cross_backend_mean_fixture.rs` (R-CAL-3). mean=0
/// is raw-sign ONLY and is NOT a valid proxy for the engine's centered
/// `embedding_bin`; this is the actual `_fathomdb_embedder_profiles.mean_vec`.
const PINNED_MEAN: &[u8] = include_bytes!("fixtures/cross_backend_pinned_mean.f32");
const DIM: usize = 384;

// ── probe + fixture parsing ─────────────────────────────────────────────

fn probes() -> Vec<String> {
    PROBES
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            !t.is_empty() && !t.starts_with('#')
        })
        .map(|l| l.to_string())
        .collect()
}

fn pinned_mean() -> Vec<f32> {
    assert_eq!(
        PINNED_MEAN.len(),
        DIM * 4,
        "pinned-mean fixture must be {} bytes (f32[384] LE)",
        DIM * 4
    );
    PINNED_MEAN.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn onnx_env() -> Option<(String, String)> {
    let dylib = std::env::var("ORT_DYLIB_PATH").ok()?;
    let model = std::env::var("FATHOMDB_ONNX_MODEL_PATH").ok()?;
    let tok = std::env::var("FATHOMDB_ONNX_TOKENIZER_PATH").ok()?;
    let _ = dylib; // presence-checked; consumed by `ort` load-dynamic at runtime.
    Some((model, tok))
}

// ── leg result (produced by a child process, consumed by the orchestrator) ─

struct LegResult {
    /// True when this leg is NOT a measured run on the requested device: either a
    /// clean skip (env unset / construction failed) OR a fallback (requested
    /// backend unavailable ⇒ effective ≠ requested). A fallback is a skip.
    skipped: bool,
    /// True specifically for the fallback sub-case (requested backend unavailable,
    /// silently downgraded) — distinct from a clean env-unset/construction skip.
    /// Vectors + the effective device are retained as DATA in this case.
    fallback: bool,
    reason: String,
    requested_device: String,
    effective_device: String,
    vectors: Vec<Vec<f32>>,
}

/// Backend token of a device label (`"cuda:0"` → `"cuda"`, `""`/`"cpu"` → `"cpu"`).
fn backend_of(label: &str) -> &str {
    let head = label.split(':').next().unwrap_or("cpu");
    if head.is_empty() {
        "cpu"
    } else {
        head
    }
}

/// Did a fixed-device leg actually run on its requested backend?
fn ran_on_requested(requested: &str, effective: &str) -> bool {
    backend_of(requested) == backend_of(effective)
}

// ── per-leg embedding step (R-CAL-1): ONE process = ONE device binding ─────

/// The per-leg embedding step. Dispatched by env: the orchestrator sets
/// `FATHOMDB_CAL_LEG` (vendor), `FATHOMDB_EMBED_DEVICE` (device, ONCE at process
/// start), and `FATHOMDB_CAL_OUT` (leg-output path) before spawning THIS test
/// in a fresh process. In a normal `cargo test` run `FATHOMDB_CAL_LEG` is unset,
/// so it returns immediately (a clean skip — it is only a worker).
#[test]
fn calibration_leg_worker() {
    let Ok(vendor) = std::env::var("FATHOMDB_CAL_LEG") else {
        // Not spawned as a leg: nothing to do (this is the orchestrator's tool).
        return;
    };
    let out = std::env::var("FATHOMDB_CAL_OUT").expect("FATHOMDB_CAL_OUT must be set for a leg");
    let requested = std::env::var("FATHOMDB_EMBED_DEVICE").unwrap_or_default();

    let set = probes();
    match vendor.as_str() {
        "candle" => {
            // Candle reads the strict embedding policy at construction
            // (process-global, already set by the parent). `auto` may select
            // CPU; forced CUDA is an open error rather than a CPU fallback.
            let emb = CandleBgeEmbedder::new()
                .expect("open CandleBgeEmbedder from the warm HF cache")
                .with_pooling(Pooling::Cls);
            let effective = emb.device_label();
            let vectors: Vec<Vec<f32>> =
                set.iter().map(|p| emb.embed(p).expect("candle embed")).collect();
            let note = fallback_note("candle", &requested, &effective);
            write_leg(&out, &LegOut::classify("candle", &requested, &effective, &vectors, &note));
        }
        "onnx" => {
            let Some((model, tok)) = onnx_env() else {
                write_leg(
                    &out,
                    &LegOut::skipped(
                        "onnx",
                        &requested,
                        "ONNX asset env unset (ORT_DYLIB_PATH / FATHOMDB_ONNX_MODEL_PATH / \
                         FATHOMDB_ONNX_TOKENIZER_PATH)",
                    ),
                );
                return;
            };
            // ONNX resolves its strict policy at construction. `auto` may
            // select CPU; forced CUDA is an open error. The effective provider
            // is captured via `effective_provider()`.
            match OrtBgeEmbedder::from_files(Path::new(&model), Path::new(&tok)) {
                Ok(emb) => {
                    let emb = emb.with_pooling(OrtPooling::Cls);
                    let effective = emb.effective_provider().to_string();
                    let vectors: Vec<Vec<f32>> =
                        set.iter().map(|p| emb.embed(p).expect("onnx embed")).collect();
                    let note = fallback_note("onnx", &requested, &effective);
                    write_leg(
                        &out,
                        &LegOut::classify("onnx", &requested, &effective, &vectors, &note),
                    );
                }
                Err(e) => {
                    write_leg(
                        &out,
                        &LegOut::skipped(
                            "onnx",
                            &requested,
                            &format!("OrtBgeEmbedder construction failed: {e:?}"),
                        ),
                    );
                }
            }
        }
        other => panic!("unknown FATHOMDB_CAL_LEG vendor {other:?} (expected candle|onnx)"),
    }
}

/// A leg's payload, serialized to JSON by hand (no serde derive needed).
struct LegOut<'a> {
    skipped: bool,
    fallback: bool,
    reason: &'a str,
    vendor: &'a str,
    requested: &'a str,
    effective: &'a str,
    vectors: &'a [Vec<f32>],
}

const NO_VECTORS: &[Vec<f32>] = &[];

/// Human-readable note for a fixed-device leg whose effective backend differs
/// from its request. Strict embedding no longer creates this case for forced
/// CUDA; `auto` is a valid policy outcome and is not classified as a fallback.
fn fallback_note(vendor: &str, requested: &str, effective: &str) -> String {
    format!(
        "{vendor} leg: fixed request `{requested}` did not select `{effective}`; \
         classified as a SKIP rather than a measured run on the requested device"
    )
}

impl<'a> LegOut<'a> {
    /// Classify a leg that PRODUCED vectors on `effective`. A genuine measured RUN
    /// requires the effective backend to match a fixed request. `auto` is always
    /// a valid construction outcome; its effective device tells the calibration
    /// whether a GPU measurement occurred.
    fn classify(
        vendor: &'a str,
        requested: &'a str,
        effective: &'a str,
        vectors: &'a [Vec<f32>],
        fallback_reason: &'a str,
    ) -> Self {
        if requested == "auto" || ran_on_requested(requested, effective) {
            LegOut {
                skipped: false,
                fallback: false,
                reason: "",
                vendor,
                requested,
                effective,
                vectors,
            }
        } else {
            // effective ≠ requested ⇒ fallback: a SKIP that retains the effective
            // device + vectors as DATA (never a clean `ran`).
            LegOut {
                skipped: true,
                fallback: true,
                reason: fallback_reason,
                vendor,
                requested,
                effective,
                vectors,
            }
        }
    }
    fn skipped(vendor: &'a str, requested: &'a str, reason: &'a str) -> Self {
        LegOut {
            skipped: true,
            fallback: false,
            reason,
            vendor,
            requested,
            effective: "n/a",
            vectors: NO_VECTORS,
        }
    }
}

fn write_leg(path: &str, leg: &LegOut<'_>) {
    // Vectors as JSON arrays of f64 (f32→f64 is exact; serde_json round-trips
    // f64 losslessly), so the orchestrator recovers the exact bytes.
    let mut vecs = String::from("[");
    for (i, v) in leg.vectors.iter().enumerate() {
        if i > 0 {
            vecs.push(',');
        }
        vecs.push('[');
        for (j, x) in v.iter().enumerate() {
            if j > 0 {
                vecs.push(',');
            }
            use std::fmt::Write as _;
            let _ = write!(vecs, "{}", f64::from(*x));
        }
        vecs.push(']');
    }
    vecs.push(']');
    let json = format!(
        "{{\"skipped\":{},\"fallback\":{},\"reason\":{:?},\"vendor\":{:?},\"requested_device\":{:?},\
         \"effective_device\":{:?},\"dim\":{},\"n\":{},\"vectors\":{}}}",
        leg.skipped,
        leg.fallback,
        leg.reason,
        leg.vendor,
        leg.requested,
        leg.effective,
        DIM,
        leg.vectors.len(),
        vecs,
    );
    std::fs::write(path, json).expect("write leg output");
}

// ── orchestrator: spawn one subprocess per leg (R-CAL-1) ───────────────────

static NONCE: AtomicU64 = AtomicU64::new(0);

/// Run a `(vendor, device)` leg in its OWN process (self-re-exec of the test
/// binary, running ONLY `calibration_leg_worker`), with `FATHOMDB_EMBED_DEVICE`
/// set ONCE at child start. Returns the parsed leg result.
fn run_leg(vendor: &str, device: &str) -> LegResult {
    let nonce = NONCE.fetch_add(1, Ordering::Relaxed);
    let safe_dev = device.replace([':', '/'], "_");
    let out: PathBuf = std::env::temp_dir()
        .join(format!("fathomdb_cal_leg_{vendor}_{safe_dev}_{}_{nonce}.json", std::process::id()));
    let exe = std::env::current_exe().expect("current test exe");
    let status = Command::new(exe)
        // Run ONLY the leg worker in the child.
        .args(["calibration_leg_worker", "--exact", "--nocapture", "--test-threads=1"])
        .env("FATHOMDB_CAL_LEG", vendor)
        .env("FATHOMDB_CAL_OUT", &out)
        .env("FATHOMDB_EMBED_DEVICE", device)
        .status()
        .expect("spawn calibration leg");
    assert!(status.success(), "leg {vendor}/{device} process exited with {status}");

    let raw = std::fs::read_to_string(&out)
        .unwrap_or_else(|e| panic!("read leg output {}: {e}", out.display()));
    let _ = std::fs::remove_file(&out);
    parse_leg(&raw)
}

fn parse_leg(raw: &str) -> LegResult {
    let v: serde_json::Value = serde_json::from_str(raw).expect("parse leg JSON");
    let vectors = v["vectors"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row.as_array()
                        .expect("vector row array")
                        .iter()
                        .map(|x| x.as_f64().expect("f64 component") as f32)
                        .collect::<Vec<f32>>()
                })
                .collect::<Vec<Vec<f32>>>()
        })
        .unwrap_or_default();
    LegResult {
        skipped: v["skipped"].as_bool().unwrap_or(true),
        fallback: v["fallback"].as_bool().unwrap_or(false),
        reason: v["reason"].as_str().unwrap_or("").to_string(),
        requested_device: v["requested_device"].as_str().unwrap_or("").to_string(),
        effective_device: v["effective_device"].as_str().unwrap_or("").to_string(),
        vectors,
    }
}

// ── comparison metrics (pure CPU, no embedder) ─────────────────────────────

struct PairMetrics {
    cosine_mean: f64,
    cosine_min: f64,
    l2_mean: f64,
    l2_max: f64,
    max_abs_delta: f64,
    /// Total raw-sign (m=0) flips over all probes × DIM bits.
    raw_flips_total: usize,
    /// Total mean-centered flips (sign(x − mean_vec)) over all probes × DIM bits.
    mean_centered_flips_total: usize,
    /// Phase-2 un-centered L2, aggregated (mean/max) — same value axis as `l2`.
    p2_l2_mean: f64,
    p2_l2_max: f64,
    n_probes: usize,
}

/// Compare two legs' vectors probe-by-probe. `mean` is the REAL pinned mean_vec.
fn compare_pair(a: &[Vec<f32>], b: &[Vec<f32>], mean: &[f32]) -> PairMetrics {
    assert_eq!(a.len(), b.len(), "leg vector counts must match");
    assert!(!a.is_empty(), "no vectors to compare");
    let mut cos = Vec::with_capacity(a.len());
    let mut l2 = Vec::with_capacity(a.len());
    let mut max_abs = 0.0_f64;
    let mut raw_flips = 0usize;
    let mut mc_flips = 0usize;
    for (va, vb) in a.iter().zip(b.iter()) {
        assert_eq!(va.len(), DIM);
        assert_eq!(vb.len(), DIM);
        let mut dot = 0.0_f64;
        let mut na = 0.0_f64;
        let mut nb = 0.0_f64;
        let mut sq = 0.0_f64;
        for i in 0..DIM {
            let (x, y, m) = (f64::from(va[i]), f64::from(vb[i]), f64::from(mean[i]));
            dot += x * y;
            na += x * x;
            nb += y * y;
            let d = x - y;
            sq += d * d;
            if d.abs() > max_abs {
                max_abs = d.abs();
            }
            // vec_quantize_binary = threshold-at-0 sign: bit set when >= 0.
            if (x >= 0.0) != (y >= 0.0) {
                raw_flips += 1;
            }
            if ((x - m) >= 0.0) != ((y - m) >= 0.0) {
                mc_flips += 1;
            }
        }
        let denom = (na.sqrt() * nb.sqrt()).max(1e-12);
        cos.push(dot / denom);
        l2.push(sq.sqrt());
    }
    let n = a.len();
    let cosine_mean = cos.iter().sum::<f64>() / n as f64;
    let cosine_min = cos.iter().cloned().fold(f64::INFINITY, f64::min);
    let l2_mean = l2.iter().sum::<f64>() / n as f64;
    let l2_max = l2.iter().cloned().fold(0.0_f64, f64::max);
    PairMetrics {
        cosine_mean,
        cosine_min,
        l2_mean,
        l2_max,
        max_abs_delta: max_abs,
        raw_flips_total: raw_flips,
        mean_centered_flips_total: mc_flips,
        // P2 = the un-centered L2 axis (same numbers as l2 here, named for D4).
        p2_l2_mean: l2_mean,
        p2_l2_max: l2_max,
        n_probes: n,
    }
}

/// Measured candle-CUDA leg-pairs (present only when the CUDA leg actually ran
/// on the GPU — i.e. an `embed-cuda` build on a CUDA host). Absent otherwise.
struct GpuPairs {
    effective: String,
    cpu_vs_cuda: PairMetrics,
    cuda_vs_onnx: PairMetrics,
}

/// One measured leg-pair row for the durable-doc table.
fn measured_row(label: &str, m: &PairMetrics) -> String {
    format!(
        "| {label} | {n} | {cos_mean:.9} | {cos_min:.9} | {l2_mean:.3e} | {l2_max:.3e} | \
         {maxabs:.3e} | **{raw} / {bits}** | **{mc} / {bits}** |",
        n = m.n_probes,
        cos_mean = m.cosine_mean,
        cos_min = m.cosine_min,
        l2_mean = m.l2_mean,
        l2_max = m.l2_max,
        maxabs = m.max_abs_delta,
        raw = m.raw_flips_total,
        mc = m.mean_centered_flips_total,
        bits = m.n_probes * DIM,
    )
}

// ── R-CAL-2: reproduce the 0.8.16 CPU baseline (HARD ASSERT) ───────────────

#[test]
fn cpu_legs_reproduce_0816_baseline() {
    if onnx_env().is_none() {
        live::require_live_or_skip(
            "SKIP cpu_legs_reproduce_0816_baseline: ONNX asset env unset — set ORT_DYLIB_PATH + \
             FATHOMDB_ONNX_MODEL_PATH + FATHOMDB_ONNX_TOKENIZER_PATH (and warm the candle HF cache)"
        );
        return;
    }

    let candle = run_leg("candle", "cpu");
    let onnx = run_leg("onnx", "cpu");
    assert!(!candle.skipped, "candle-CPU leg must run, got skip: {}", candle.reason);
    assert!(!onnx.skipped, "onnx-CPU leg must run, got skip: {}", onnx.reason);
    assert_eq!(backend_of(&candle.effective_device), "cpu", "candle leg must be on CPU");
    assert_eq!(backend_of(&onnx.effective_device), "cpu", "onnx leg must be on CPU");
    assert_eq!(candle.vectors.len(), 45, "expected 45 probes");

    let mean = pinned_mean();
    let m = compare_pair(&candle.vectors, &onnx.vectors, &mean);

    eprintln!(
        "R-CAL-2 candle-CPU vs ONNX-CPU (CLS pinned both): probes={} cosine_mean={:.9} \
         cosine_min={:.9} sign_flips_total={} of {} bits max_abs_delta={:.3e} l2_mean={:.3e}",
        m.n_probes,
        m.cosine_mean,
        m.cosine_min,
        m.raw_flips_total,
        m.n_probes * DIM,
        m.max_abs_delta,
        m.l2_mean,
    );

    // HARD ASSERT (R-CAL-2): reproduce the 0.8.16 baseline (`70c2dad6`).
    assert_eq!(
        m.raw_flips_total,
        0,
        "candle-CPU↔ONNX-CPU must have 0 sign flips over {} bits (CLS pinned both); got {}",
        m.n_probes * DIM,
        m.raw_flips_total
    );
    assert!(
        m.cosine_mean >= 0.99,
        "mean cosine {:.9} < 0.99 with identical weights — SURFACE this",
        m.cosine_mean
    );
    assert!(m.cosine_min >= 0.99, "min cosine {:.9} < 0.99 — a probe diverged", m.cosine_min);
}

// ── R-CAL-1: unavailable backends skip cleanly; CPU legs run ───────────────

#[test]
fn harness_skips_unavailable_backends_cleanly() {
    // CPU candle leg ALWAYS runs (no ONNX env needed).
    let cpu = run_leg("candle", "cpu");
    assert!(!cpu.skipped, "candle-CPU leg must run");
    assert_eq!(backend_of(&cpu.effective_device), "cpu");
    assert_eq!(cpu.vectors.len(), 45, "CPU leg must produce 45 probe vectors");
    assert!(ran_on_requested("cpu", &cpu.effective_device));

    // Candle GPU leg. `auto` has two valid strict-policy outcomes: CPU when CUDA
    // is unavailable and CUDA when it is compatible. A forced `cuda:N` probe
    // would instead return an open error in a CPU-only build.
    let gpu = run_leg("candle", "auto");
    let gpu_backend = backend_of(&gpu.effective_device);
    assert!(
        gpu_backend == "cpu" || gpu_backend == "cuda",
        "candle cuda leg reported an incoherent effective backend: {}",
        gpu.effective_device
    );
    if gpu_backend == "cuda" {
        // Valid CUDA runtime: a measured RUN — never a failure, never a skip.
        assert!(
            !gpu.skipped && !gpu.fallback,
            "a candle auto leg that selected cuda must NOT be classified skip/fallback (effective={})",
            gpu.effective_device
        );
        assert_eq!(gpu.vectors.len(), 45, "a measured candle cuda leg must produce 45 vectors");
    } else {
        // No CUDA runtime: `auto` selected CPU. That is a valid measured CPU
        // outcome, not a silent fallback and not a GPU measurement.
        assert_eq!(
            gpu_backend, "cpu",
            "candle auto leg without a cuda runtime must report effective cpu, got {}",
            gpu.effective_device
        );
        assert!(
            !gpu.skipped && !gpu.fallback,
            "a candle auto CPU outcome must be a successful strict-policy result"
        );
    }

    // ONNX `auto` leg: only when the ONNX asset env is present. ONNX GPU
    // providers are unsupported, so the pinned CPU runtime resolves to CPU;
    // should a CUDA provider engage, `effective_provider()` must still report
    // it truthfully rather than as a skip or fallback.
    if onnx_env().is_some() {
        let ogpu = run_leg("onnx", "auto");
        if backend_of(&ogpu.effective_device) == "cuda" {
            // A CUDA EP genuinely engaged: a VALID RUN, not a failure.
            assert_eq!(
                backend_of(&ogpu.effective_device),
                "cuda",
                "ONNX auto leg selected CUDA but effective provider != cuda"
            );
            assert!(
                !ogpu.skipped && !ogpu.fallback,
                "an ONNX auto leg whose CUDA EP engaged must NOT be classified skip/fallback \
                 (effective={})",
                ogpu.effective_device
            );
        } else {
            // CPU is the valid `auto` outcome; construction errors remain skips
            // unless the gate provisioned the ONNX assets, where a construction
            // skip would hide a broken provider behind a passing test.
            if ogpu.skipped && ogpu.effective_device == "n/a" {
                live::require_live_or_skip(&format!(
                    "SKIP harness_skips_unavailable_backends_cleanly: ONNX auto leg could not be \
                     constructed: {}",
                    ogpu.reason
                ));
            }
            assert!(
                !ogpu.skipped || ogpu.effective_device == "n/a",
                "an ONNX auto CPU outcome must be a successful policy result; only construction \
                 failure is a skip, effective={}",
                ogpu.effective_device
            );
        }
    } else {
        live::require_live_or_skip(
            "SKIP harness_skips_unavailable_backends_cleanly ONNX leg: ONNX asset env unset — set \
             ORT_DYLIB_PATH + FATHOMDB_ONNX_MODEL_PATH + FATHOMDB_ONNX_TOKENIZER_PATH",
        );
    }
}

// ── R-CAL-3 + R-CAL-4: emit both #5 representations + durable doc ──────────

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..").canonicalize().expect("repo root")
}

/// R-CAL-3 assertions on the candle-CPU ↔ ONNX-CPU pair; returns ‖mean‖₂.
fn assert_cpu_baseline_components(mean: &[f32], m: &PairMetrics) -> f64 {
    // The mean-centering must be exercised with the REAL pinned mean (non-zero):
    // assert the fixture is actually a non-degenerate mean, so this is not a
    // vacuous m=0 raw-sign measurement mislabeled as centered.
    let mean_l2: f64 = mean.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>().sqrt();
    assert!(mean_l2 > 1e-3, "pinned mean fixture must be non-degenerate (‖mean‖₂={mean_l2:.6})");

    // Both D4 floor components are emitted (P1 flip counts + P2 L2). For the
    // CPU baseline both flip counts are 0 and P2 L2 is sub-1e-5.
    assert_eq!(m.raw_flips_total, 0, "CPU baseline raw flips must be 0");
    assert_eq!(m.mean_centered_flips_total, 0, "CPU baseline mean-centered flips must be 0");
    assert!(m.p2_l2_max < 1e-4, "CPU baseline P2 L2 max {:.3e} unexpectedly large", m.p2_l2_max);
    mean_l2
}

/// R-CAL-3 as a check: the calibration's CPU-baseline assertions, without
/// writing the durable record (`calibration_reports_p1_flips_and_p2_l2` does).
#[test]
fn calibration_cpu_baseline_components_hold() {
    if onnx_env().is_none() {
        live::require_live_or_skip(
            "SKIP calibration_cpu_baseline_components_hold: ONNX asset env unset — set \
             ORT_DYLIB_PATH + FATHOMDB_ONNX_MODEL_PATH + FATHOMDB_ONNX_TOKENIZER_PATH",
        );
        return;
    }

    let mean = pinned_mean();
    let candle_cpu = run_leg("candle", "cpu");
    let onnx_cpu = run_leg("onnx", "cpu");
    assert!(!candle_cpu.skipped && !onnx_cpu.skipped, "CPU legs must run for the calibration");
    let m = compare_pair(&candle_cpu.vectors, &onnx_cpu.vectors, &mean);
    assert_cpu_baseline_components(&mean, &m);
}

#[test]
fn calibration_reports_p1_flips_and_p2_l2() {
    if onnx_env().is_none() {
        live::require_live_or_skip(
            "SKIP calibration_reports_p1_flips_and_p2_l2: ONNX asset env unset — the durable doc \
             is written by a run WITH the ONNX assets provisioned (see module docs)",
        );
        return;
    }

    let mean = pinned_mean();
    let candle_cpu = run_leg("candle", "cpu");
    let onnx_cpu = run_leg("onnx", "cpu");
    assert!(!candle_cpu.skipped && !onnx_cpu.skipped, "CPU legs must run for the calibration");

    // Leg-pair 1 (the measured CPU baseline): candle-CPU ↔ ONNX-CPU.
    let m = compare_pair(&candle_cpu.vectors, &onnx_cpu.vectors, &mean);

    // R-CAL-3: BOTH representations present + sane. For the CPU baseline the raw
    // and mean-centered flip counts are both expected 0 (the ~1e-7 f32 round-off
    // never crosses a threshold), and P2 L2 is tiny.
    eprintln!(
        "R-CAL-3 candle-CPU↔ONNX-CPU: cosine_mean={:.9} l2_mean={:.3e} l2_max={:.3e} \
         max_abs_delta={:.3e} raw_flips={} mean_centered_flips={} p2_l2_mean={:.3e}",
        m.cosine_mean,
        m.l2_mean,
        m.l2_max,
        m.max_abs_delta,
        m.raw_flips_total,
        m.mean_centered_flips_total,
        m.p2_l2_mean,
    );
    let mean_l2 = assert_cpu_baseline_components(&mean, &m);

    // R-CAL-4 candle-CUDA refresh: attempt the auto policy through the SAME
    // harness. Without `embed-cuda` it resolves to CPU; with `embed-cuda` it
    // may select GPU and BOTH candle-CUDA leg-pairs are measured + written into
    // the doc. This is a CALIBRATION read, never a gate: no assertion is placed
    // on the GPU deltas.
    let candle_cuda = run_leg("candle", "auto");
    let cuda_ran = !candle_cuda.skipped && backend_of(&candle_cuda.effective_device) == "cuda";
    let gpu = if cuda_ran {
        let cpu_vs_cuda = compare_pair(&candle_cpu.vectors, &candle_cuda.vectors, &mean);
        let cuda_vs_onnx = compare_pair(&candle_cuda.vectors, &onnx_cpu.vectors, &mean);
        eprintln!(
            "R-CAL-4 candle-CUDA leg MEASURED on {}: CPU↔CUDA raw_flips={} mc_flips={} p2_l2_max={:.3e}; \
             CUDA↔ONNX-CPU raw_flips={} mc_flips={} p2_l2_max={:.3e}",
            candle_cuda.effective_device,
            cpu_vs_cuda.raw_flips_total,
            cpu_vs_cuda.mean_centered_flips_total,
            cpu_vs_cuda.p2_l2_max,
            cuda_vs_onnx.raw_flips_total,
            cuda_vs_onnx.mean_centered_flips_total,
            cuda_vs_onnx.p2_l2_max,
        );
        Some(GpuPairs {
            effective: candle_cuda.effective_device.clone(),
            cpu_vs_cuda,
            cuda_vs_onnx,
        })
    } else {
        // R-CAL-5: on a host that built `embed-cuda` the `auto` policy is
        // expected to select `cuda` (the gate runs on two CUDA-visible RTX
        // 3090s); a fallback there must be loud, not a silent PENDING record.
        // A build without `embed-cuda` cannot reach this arm
        // under that feature at all (see `#[cfg]` below), so its PENDING
        // eprintln is unchanged.
        #[cfg(feature = "embed-cuda")]
        live::require_live_or_skip(&format!(
            "SKIP calibration_reports_p1_flips_and_p2_l2 candle-CUDA leg: embed-cuda is built but \
             the auto policy selected {:?} instead of cuda (skipped={}) — GPU must be measured on \
             this host, not silently recorded PENDING",
            candle_cuda.effective_device, candle_cuda.skipped
        ));
        eprintln!(
            "R-CAL-4 candle-CUDA leg gated-to-skip (effective={}) — recorded PENDING (run with `embed-cuda` on a CUDA host)",
            candle_cuda.effective_device
        );
        None
    };

    // `write_durable_doc`, with the opt-in unset, targets the same literal
    // scratch path `calibration_default_run_write_path_never_touches_tracked_record`
    // and `calibration_record_default_run_writes_scratch_and_leaves_tracked_record`
    // use — guard against a concurrent test-thread race on that shared file.
    let _guard = lock_default_scratch_record();
    write_durable_doc(&candle_cpu, &onnx_cpu, &m, mean_l2, gpu.as_ref());
}

// ── R-CAL-5: the candle-CUDA leg must be MEASURED, not silently PENDING ────

/// Gate-only (`embed-cuda` compiled in): the `auto` policy must select `cuda`
/// on a host that built the CUDA backend (the feature-complete gate runs on
/// two CUDA-visible RTX 3090s), and the two resulting leg-pairs must be sane.
/// Writes no record — `calibration_reports_p1_flips_and_p2_l2` (its ONNX-gated
/// sibling) is the harness's one durable-doc writer.
#[cfg(feature = "embed-cuda")]
#[test]
fn calibration_candle_cuda_leg_measures_on_gpu() {
    if onnx_env().is_none() {
        live::require_live_or_skip(
            "SKIP calibration_candle_cuda_leg_measures_on_gpu: ONNX asset env unset — set \
             ORT_DYLIB_PATH + FATHOMDB_ONNX_MODEL_PATH + FATHOMDB_ONNX_TOKENIZER_PATH",
        );
        return;
    }

    let mean = pinned_mean();
    let candle_cpu = run_leg("candle", "cpu");
    let onnx_cpu = run_leg("onnx", "cpu");
    assert!(!candle_cpu.skipped && !onnx_cpu.skipped, "CPU legs must run for the calibration");

    let candle_cuda = run_leg("candle", "auto");
    if candle_cuda.skipped || backend_of(&candle_cuda.effective_device) != "cuda" {
        // A host that built `embed-cuda` (this test only compiles there) but
        // whose `auto` policy did not select `cuda` is not covering the GPU
        // leg — the user requires it measured, not silently skipped.
        live::require_live_or_skip(&format!(
            "SKIP calibration_candle_cuda_leg_measures_on_gpu: embed-cuda is built but the auto \
             policy selected {:?} instead of cuda (skipped={}) — GPU must be measured on this \
             host, not silently skipped",
            candle_cuda.effective_device, candle_cuda.skipped
        ));
        return;
    }
    assert!(
        !candle_cuda.skipped && !candle_cuda.fallback,
        "a measured candle CUDA leg must not be classified skip/fallback (effective={})",
        candle_cuda.effective_device
    );
    assert_eq!(candle_cuda.vectors.len(), 45, "a measured candle CUDA leg must produce 45 vectors");

    let cpu_vs_cuda = compare_pair(&candle_cpu.vectors, &candle_cuda.vectors, &mean);
    let cuda_vs_onnx = compare_pair(&candle_cuda.vectors, &onnx_cpu.vectors, &mean);

    eprintln!(
        "R-CAL-4 candle-CUDA leg MEASURED on {}: CPU↔CUDA cosine_mean={:.9} cosine_min={:.9} \
         l2_mean={:.3e} l2_max={:.3e} raw_flips={} mc_flips={}; CUDA↔ONNX-CPU cosine_mean={:.9} \
         cosine_min={:.9} l2_mean={:.3e} l2_max={:.3e} raw_flips={} mc_flips={}",
        candle_cuda.effective_device,
        cpu_vs_cuda.cosine_mean,
        cpu_vs_cuda.cosine_min,
        cpu_vs_cuda.p2_l2_mean,
        cpu_vs_cuda.p2_l2_max,
        cpu_vs_cuda.raw_flips_total,
        cpu_vs_cuda.mean_centered_flips_total,
        cuda_vs_onnx.cosine_mean,
        cuda_vs_onnx.cosine_min,
        cuda_vs_onnx.p2_l2_mean,
        cuda_vs_onnx.p2_l2_max,
        cuda_vs_onnx.raw_flips_total,
        cuda_vs_onnx.mean_centered_flips_total,
    );

    // Bounds rationale: both pairs share the SAME pinned BAAI/bge-small-en-v1.5
    // weights and CLS pooling; CPU↔CUDA differs only in numeric backend (the
    // CPU gemm kernel vs cuBLAS on the same candle model), and CUDA↔ONNX-CPU is
    // the same cross-vendor comparison R-CAL-2 hard-asserts >= 0.99 cosine for
    // on CPU. This is a CALIBRATION read (not the durable doc's assertion-free
    // measurement), so it checks the metrics are real numbers and close to the
    // R-CAL-2 baseline, without inventing a tighter oracle than anything
    // measured so far: 0.95 is generously below the ~1.0 either pair is
    // expected at, while still catching a genuinely broken CUDA path.
    for (label, m) in [("CPU\u{2194}CUDA", &cpu_vs_cuda), ("CUDA\u{2194}ONNX-CPU", &cuda_vs_onnx)] {
        assert!(
            m.cosine_mean.is_finite(),
            "{label} cosine_mean must be finite, got {}",
            m.cosine_mean
        );
        assert!(
            m.cosine_min.is_finite(),
            "{label} cosine_min must be finite, got {}",
            m.cosine_min
        );
        assert!(
            m.p2_l2_mean.is_finite() && m.p2_l2_max.is_finite(),
            "{label} P2 L2 must be finite, got mean={} max={}",
            m.p2_l2_mean,
            m.p2_l2_max
        );
        assert!(
            m.cosine_mean >= 0.95,
            "{label} cosine_mean {:.9} is far from 1 for a same-weights cross-backend/vendor pair",
            m.cosine_mean
        );
    }
}

const RECORD_NAME: &str = "0.8.18-slice-0-cross-backend-calibration.md";

fn tracked_record_path() -> PathBuf {
    repo_root().join("tests/fixtures").join(RECORD_NAME)
}

/// `FATHOMDB_WRITE_CALIBRATION_RECORD=1` is the only value that lets a run
/// replace the committed record; anything else renders to scratch.
fn record_write_opted_in(value: Option<&str>) -> bool {
    value == Some("1")
}

/// Where a run with `FATHOMDB_WRITE_CALIBRATION_RECORD` set to `value` renders.
fn destination_from_env(value: Option<&str>) -> PathBuf {
    record_destination(record_write_opted_in(value))
}

fn record_destination(opted_in: bool) -> PathBuf {
    if opted_in {
        tracked_record_path()
    } else {
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(RECORD_NAME)
    }
}

fn cuda_rows_measured(doc: &str) -> bool {
    doc.contains("**candle-CUDA legs: MEASURED")
}

/// The CUDA rows can only be measured on a host that builds `embed-cuda`, so a
/// render from any other host must never replace the tracked record's measured
/// rows with pending ones.
fn check_no_cuda_downgrade(existing: Option<&str>, rendered: &str) -> Result<(), String> {
    match existing {
        Some(existing) if cuda_rows_measured(existing) && !cuda_rows_measured(rendered) => {
            Err("the existing record has MEASURED candle-CUDA rows and this render has none \
                 (run on a host with `embed-cuda` and CUDA to refresh them)"
                .to_string())
        }
        _ => Ok(()),
    }
}

/// Only the tracked record is guarded: a scratch render is disposable, and a
/// documented CUDA refresh without the opt-in leaves MEASURED rows there that
/// later CPU-only runs must still replace.
fn guards_cuda_rows(path: &Path) -> bool {
    path == tracked_record_path()
}

fn persist_durable_doc(path: &Path, doc: &str) {
    write_record(path, doc, guards_cuda_rows(path));
}

fn write_record(path: &Path, doc: &str, refuse_cuda_downgrade: bool) {
    if refuse_cuda_downgrade {
        let existing = std::fs::read_to_string(path).ok();
        if let Err(refusal) = check_no_cuda_downgrade(existing.as_deref(), doc) {
            panic!("refusing to write {}: {refusal}", path.display());
        }
    }
    std::fs::write(path, doc)
        .unwrap_or_else(|e| panic!("write durable doc {}: {e}", path.display()));
    eprintln!("R-CAL-4 wrote durable results doc: {}", path.display());
}

/// R-CAL-4: write the durable results doc (mirrors the Slice-15 doc's shape).
fn write_durable_doc(
    candle: &LegResult,
    onnx: &LegResult,
    m: &PairMetrics,
    mean_l2: f64,
    gpu: Option<&GpuPairs>,
) {
    let doc = render_durable_doc(candle, onnx, m, mean_l2, gpu);
    let value = std::env::var("FATHOMDB_WRITE_CALIBRATION_RECORD").ok();
    persist_durable_doc(&destination_from_env(value.as_deref()), &doc);
}

fn render_durable_doc(
    candle: &LegResult,
    onnx: &LegResult,
    m: &PairMetrics,
    mean_l2: f64,
    gpu: Option<&GpuPairs>,
) -> String {
    // candle-CUDA rows: measured when the GPU leg ran (`embed-cuda` build), else pending.
    let (cpu_vs_cuda_row, cuda_vs_onnx_row, gpu_status) = match gpu {
        Some(g) => (
            measured_row("candle-CPU ↔ candle-CUDA", &g.cpu_vs_cuda),
            measured_row("candle-CUDA ↔ ONNX-CPU", &g.cuda_vs_onnx),
            format!("MEASURED on `{}`", g.effective),
        ),
        None => (
            "| candle-CPU ↔ candle-CUDA | — | pending (`embed-cuda`, \
             `FATHOMDB_EMBED_DEVICE=auto`) | | | | | | |"
                .to_string(),
            "| candle-CUDA ↔ ONNX-CPU | — | pending (`embed-cuda`) | | | | | | |".to_string(),
            "PENDING (this build has no `embed-cuda`; CPU legs only)".to_string(),
        ),
    };
    format!(
        r#"# 0.8.18 Slice 0 U3 — cross-backend vector-equivalence CALIBRATION (R-CAL-1..R-CAL-4)

Status: **MEASURED + RECORDED** (calibration instrument — measures, does NOT
enforce). Feeds the 0.8.18 #5 **D4 tolerance floor** (both components: the
Phase-1 binary-code flip count + the Phase-2 un-centered L2). Distinct from the
shipped U1 #5 open-time check. Design: `dev/design/0.8.18-slice-0-vector-equivalence-publish-design.md` §U3.

This file is emitted by the harness
`src/rust/crates/fathomdb-embedder/tests/cross_backend_calibration.rs`
(`calibration_reports_p1_flips_and_p2_l2`).

## Architecture (R-CAL-1 — strict per-leg PROCESS isolation)

candle selects its device process-globally from `FATHOMDB_EMBED_DEVICE`, so
in-process per-leg device switching is forbidden. Each `(vendor, device)` leg
runs in its OWN subprocess (the test binary re-invokes itself running only
`calibration_leg_worker`, `FATHOMDB_EMBED_DEVICE` set ONCE at child start). A
leg records its REQUESTED and EFFECTIVE device. GPU calibration requests `auto`:
CPU is then a valid typed outcome when CUDA is unavailable, while a CUDA effective
device is the measured GPU leg (candle via `device_label()`, ONNX via the additive
`effective_provider()` accessor). A forced `cuda:N` request fails rather than
becoming a CPU leg.

## Backend matrix

| Role | Embedder | Feature | Pooling | Requested | Effective |
| --- | --- | --- | --- | --- | --- |
| Reference | `CandleBgeEmbedder` | `default-embedder` | CLS | {c_req} | {c_eff} |
| Under test | `OrtBgeEmbedder` | `onnx-embedder` | CLS | {o_req} | {o_eff} |

Both backends load the SAME pinned `BAAI/bge-small-en-v1.5` weights
(HF revision `5c38ec7c405ec4b44b94cc5a9bb96e735b38267a`, dim 384), **CLS pooling
pinned on BOTH** (`CandleBgeEmbedder::new()` defaults to `Mean` — overridden to
`Cls` to match the 0.8.16 baseline `70c2dad6`).

## Probe set + pinned-mean fixture

- Probes: `tests/fixtures/candle_onnx_equivalence_probes.txt` — the fixed,
  order-stable **45-probe** set (shared with the 0.8.16 baseline).
- Pinned mean (R-CAL-3): `tests/fixtures/cross_backend_pinned_mean.f32` — a
  **REAL** engine-pinned `_fathomdb_embedder_profiles.mean_vec` (little-endian
  f32[384]) produced by ingesting 300 docs through a throwaway engine DB past
  the 256-row `MEAN_VEC_PIN_THRESHOLD` (generator
  `fathomdb-engine/tests/gen_cross_backend_mean_fixture.rs`). `‖mean‖₂ = {mean_l2:.6}`
  (non-degenerate). **mean=0 is raw-sign ONLY** and is reported separately as
  such; the mean-centered column uses THIS real mean.

## Measured leg-pairs

Each cell reports the two D4 floor components: **P1** binary-code flip counts
(raw sign, m=0; and mean-centered `sign(x − mean_vec)`) and **P2** the
un-centered L2 (`vec_distance_l2`).

| Leg-pair | probes | cosine mean | cosine min | P2 L2 mean | P2 L2 max | max-abs Δ | **P1 raw-sign flips** | **P1 mean-centered flips** |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| candle-CPU ↔ ONNX-CPU | {n} | {cos_mean:.9} | {cos_min:.9} | {l2_mean:.3e} | {l2_max:.3e} | {maxabs:.3e} | **{raw} / {bits}** | **{mc} / {bits}** |
{cpu_vs_cuda_row}
{cuda_vs_onnx_row}

**candle-CUDA legs: {gpu_status}.**

## Reading

The candle-CPU ↔ ONNX-CPU baseline reproduces `70c2dad6`: **{raw} sign flips of
{bits} bits** (raw) and **{mc} of {bits}** (mean-centered against the real pinned
mean), cosine ≈ {cos_mean:.6} (min {cos_min:.6}), with only benign f32 round-off
(P2 L2 ≤ {l2_max:.2e}, max-abs Δ ≤ {maxabs:.2e}) — far below the magnitude that
could push a component across a quantization threshold and flip a bit. Both P1
flip counts and the P2 L2 are emitted so the 0.8.18 #5 **D4 floor** can be set on
BOTH components after the GPU legs land.

## GPU legs

The candle-CUDA legs are measured by a build with `embed-cuda` on a CUDA host
(the feature-complete gate builds that set); a build without it records them
PENDING. ONNX runs on CPU only: ONNX Runtime GPU execution providers are not a
supported FathomDB configuration, so there is no ONNX GPU leg.

```sh
# Refresh this record (nvcc on PATH, CUDA_PATH set, ONNX asset env set). Without
# FATHOMDB_WRITE_CALIBRATION_RECORD=1 the render goes to CARGO_TARGET_TMPDIR:
FATHOMDB_WRITE_CALIBRATION_RECORD=1 FATHOMDB_EMBED_DEVICE=auto \
    cargo test -p fathomdb-embedder \
    --features default-embedder,onnx-embedder,embed-cuda \
    --test cross_backend_calibration -- --nocapture
```
"#,
        c_req = candle.requested_device,
        c_eff = candle.effective_device,
        o_req = onnx.requested_device,
        o_eff = onnx.effective_device,
        n = m.n_probes,
        cos_mean = m.cosine_mean,
        cos_min = m.cosine_min,
        l2_mean = m.l2_mean,
        l2_max = m.l2_max,
        maxabs = m.max_abs_delta,
        raw = m.raw_flips_total,
        mc = m.mean_centered_flips_total,
        bits = m.n_probes * DIM,
        mean_l2 = mean_l2,
        cpu_vs_cuda_row = cpu_vs_cuda_row,
        cuda_vs_onnx_row = cuda_vs_onnx_row,
        gpu_status = gpu_status,
    )
}

// ── durable-record destination + no-downgrade guard ─────────────────────────

fn synthetic_leg(device: &str) -> LegResult {
    LegResult {
        skipped: false,
        fallback: false,
        reason: String::new(),
        requested_device: device.to_string(),
        effective_device: device.to_string(),
        vectors: vec![vec![0.5; DIM]],
    }
}

fn synthetic_render(gpu_measured: bool) -> String {
    let mean = pinned_mean();
    let leg = synthetic_leg("cpu");
    let m = compare_pair(&leg.vectors, &leg.vectors, &mean);
    let gpu = gpu_measured.then(|| GpuPairs {
        effective: "cuda:0".to_string(),
        cpu_vs_cuda: compare_pair(&leg.vectors, &leg.vectors, &mean),
        cuda_vs_onnx: compare_pair(&leg.vectors, &leg.vectors, &mean),
    });
    render_durable_doc(&leg, &leg, &m, 1.0, gpu.as_ref())
}

/// Guards tests that write to the literal DEFAULT scratch destination
/// (`record_destination(false)` / `destination_from_env(None)` ==
/// `CARGO_TARGET_TMPDIR`/`RECORD_NAME`) — that path is a production choice,
/// not a test-chosen unique name (unlike `scratch_file`), so two such tests
/// running concurrently (the default `cargo test` thread pool) would race on
/// the same file.
static DEFAULT_SCRATCH_RECORD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_default_scratch_record() -> std::sync::MutexGuard<'static, ()> {
    DEFAULT_SCRATCH_RECORD_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn scratch_file(name: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "{}-{}-{name}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn calibration_record_write_needs_exact_opt_in() {
    assert!(!record_write_opted_in(None));
    assert!(!record_write_opted_in(Some("")));
    assert!(!record_write_opted_in(Some("0")));
    assert!(!record_write_opted_in(Some("true")));
    assert!(record_write_opted_in(Some("1")));
    assert_eq!(record_destination(true), tracked_record_path());
}

#[test]
fn calibration_record_default_run_writes_scratch_and_leaves_tracked_record() {
    let _guard = lock_default_scratch_record();
    let tracked = tracked_record_path();
    let before = std::fs::read(&tracked).expect("read tracked calibration record");
    let dest = record_destination(false);
    // Checked before any write, so a wrong destination never reaches the record.
    assert_ne!(dest, tracked, "a default run must not target the tracked record");
    assert!(
        dest.starts_with(env!("CARGO_TARGET_TMPDIR")),
        "a default run must write under CARGO_TARGET_TMPDIR, got {}",
        dest.display()
    );
    let doc = synthetic_render(false);
    persist_durable_doc(&dest, &doc);
    assert_eq!(std::fs::read_to_string(&dest).expect("read scratch record"), doc);
    assert_eq!(
        std::fs::read(&tracked).expect("re-read tracked calibration record"),
        before,
        "a default run changed the tracked record"
    );
}

#[test]
fn calibration_record_refuses_pending_cuda_rows_over_measured() {
    let measured = synthetic_render(true);
    let pending = synthetic_render(false);
    assert!(check_no_cuda_downgrade(None, &pending).is_ok());
    assert!(check_no_cuda_downgrade(Some(&pending), &pending).is_ok());
    assert!(check_no_cuda_downgrade(Some(&pending), &measured).is_ok());
    assert!(check_no_cuda_downgrade(Some(&measured), &measured).is_ok());
    assert!(check_no_cuda_downgrade(Some(&measured), &pending).is_err());

    // The committed record carries MEASURED CUDA rows; a CPU-only render must
    // not replace them. Exercised on a copy so the tracked file is never at risk.
    let committed =
        std::fs::read_to_string(tracked_record_path()).expect("read tracked calibration record");
    assert!(check_no_cuda_downgrade(Some(&committed), &pending).is_err());
    assert!(guards_cuda_rows(&tracked_record_path()), "the tracked record must be guarded");
    let copy = scratch_file("committed-record-copy.md");
    std::fs::write(&copy, &committed).expect("write record copy");
    let refused = std::panic::catch_unwind(|| write_record(&copy, &pending, true));
    let after = std::fs::read_to_string(&copy).expect("re-read record copy");
    std::fs::remove_file(&copy).expect("remove record copy");
    assert!(refused.is_err(), "persisting a PENDING render over MEASURED rows must panic");
    assert_eq!(after, committed);
}

#[test]
fn calibration_scratch_render_overwrites_measured_cuda_rows() {
    // A documented CUDA refresh without the opt-in leaves MEASURED rows in the
    // scratch render; later CPU-only runs must still be able to replace it.
    let measured = synthetic_render(true);
    let pending = synthetic_render(false);
    let scratch = scratch_file("measured-scratch-render.md");
    assert!(!guards_cuda_rows(&scratch), "a scratch render must not be guarded");
    std::fs::write(&scratch, &measured).expect("write measured scratch render");
    let written = std::panic::catch_unwind(|| persist_durable_doc(&scratch, &pending));
    let after = std::fs::read_to_string(&scratch).expect("re-read scratch render");
    std::fs::remove_file(&scratch).expect("remove scratch render");
    assert!(written.is_ok(), "a PENDING render must overwrite a MEASURED scratch render");
    assert_eq!(after, pending);
}

#[test]
fn calibration_record_destination_follows_exact_opt_in() {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join(RECORD_NAME);
    for value in [None, Some(""), Some("0"), Some("1 "), Some(" 1"), Some("true")] {
        assert_eq!(destination_from_env(value), scratch, "value {value:?} must render to scratch");
    }
    assert_eq!(destination_from_env(Some("1")), tracked_record_path());
}

/// Code review FIX-7 R-1: `calibration_record_default_run_writes_scratch_and_leaves_tracked_record`
/// and `calibration_record_destination_follows_exact_opt_in` each pin one half
/// of the default write path (`record_destination`/`destination_from_env`), not
/// `write_durable_doc` itself — the ONE entry point the only caller
/// (`calibration_reports_p1_flips_and_p2_l2`, ONNX-gated) actually invokes. A
/// mutation making `write_durable_doc` always target `tracked_record_path()`
/// is today caught only because the tracked record holds MEASURED CUDA rows,
/// so `guards_cuda_rows`'s no-downgrade check panics first; a PENDING record,
/// or a bypassed guard, would let the mutation through unnoticed.
///
/// This drives `write_durable_doc` directly (no ONNX needed — its inputs are
/// plain structs), with synthetic CUDA-row measuredness matched to whatever
/// the TRACKED record currently holds. Matching that state means the
/// no-downgrade guard never fires either way, so it is the byte comparison
/// below — not a guard panic — that decides pass/fail, catching the mutation
/// whether the tracked record is MEASURED or PENDING, and whether or not the
/// guard itself is intact.
#[test]
fn calibration_default_run_write_path_never_touches_tracked_record() {
    let _guard = lock_default_scratch_record();
    if let Ok(v) = std::env::var("FATHOMDB_WRITE_CALIBRATION_RECORD") {
        assert_ne!(
            v, "1",
            "refusing to run with FATHOMDB_WRITE_CALIBRATION_RECORD=1 already set in the \
             process env — this test must observe the default (opt-in-unset) write path"
        );
    }

    let tracked = tracked_record_path();
    let before = std::fs::read(&tracked).expect("read tracked calibration record");
    let before_text =
        String::from_utf8(before.clone()).expect("tracked calibration record must be UTF-8");
    // Match the render's CUDA-row measuredness to the tracked record's current
    // state so `guards_cuda_rows`'s no-downgrade check cannot short-circuit
    // this test with a panic before the write path is exercised.
    let existing_measured = cuda_rows_measured(&before_text);

    let mean = pinned_mean();
    let leg = synthetic_leg("cpu");
    let m = compare_pair(&leg.vectors, &leg.vectors, &mean);
    let gpu = existing_measured.then(|| GpuPairs {
        effective: "cuda:0".to_string(),
        cpu_vs_cuda: compare_pair(&leg.vectors, &leg.vectors, &mean),
        cuda_vs_onnx: compare_pair(&leg.vectors, &leg.vectors, &mean),
    });

    let scratch_dest = destination_from_env(None);
    assert_ne!(
        scratch_dest, tracked,
        "sanity: the default (opt-in-unset) destination must not be the tracked path"
    );
    let _ = std::fs::remove_file(&scratch_dest);

    // The SAME entry point `calibration_reports_p1_flips_and_p2_l2` calls in
    // production, with the opt-in env var not set to "1" (verified above).
    write_durable_doc(&leg, &leg, &m, 1.0, gpu.as_ref());

    let after = std::fs::read(&tracked).expect("re-read tracked calibration record");
    if after != before {
        // A mutation reached the tracked file — restore it before failing so
        // this test can never itself corrupt the committed record.
        std::fs::write(&tracked, &before).expect("restore tracked calibration record");
        panic!(
            "write_durable_doc modified the TRACKED calibration record on a default \
             (opt-in-unset) run — original bytes restored before failing"
        );
    }

    let scratch_doc =
        std::fs::read_to_string(&scratch_dest).expect("the default write path must write scratch");
    assert!(!scratch_doc.is_empty(), "the scratch render must be non-empty");
    let _ = std::fs::remove_file(&scratch_dest);
}
