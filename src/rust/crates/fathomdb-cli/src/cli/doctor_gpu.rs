use std::{
    io::Read,
    path::Path,
    process::{Command as ProcessCommand, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::{json, Value};

use super::args::{DeviceDoctorArgs, GpuDoctorArgs, PlatformDoctorArgs, WarmCacheArgs};
use crate::exit_code;

pub(crate) fn run_doctor_gpu(args: DeviceDoctorArgs) -> i32 {
    if let Err(message) = args.pool.claim() {
        eprintln!("doctor gpu: {message}");
        return exit_code::UNRECOVERABLE;
    }
    let report = product_gpu_diagnostic();
    let (output, exit_code) = doctor_gpu_outcome(args, &report);
    print!("{output}");
    exit_code
}

/// Run the database-free Tegra/SBSA platform classifier.
pub(crate) fn run_doctor_platform(args: PlatformDoctorArgs) -> i32 {
    let report = classify_platform(&SystemPlatformProbe);
    print!("{}", platform_diagnostic_output(&report, args.json));
    report.exit_code()
}

pub(crate) const NVIDIA_SMI_CANDIDATES: [&str; 3] =
    ["/usr/bin/nvidia-smi", "/usr/sbin/nvidia-smi", "/usr/local/bin/nvidia-smi"];
pub(crate) const NVIDIA_SMI_TIMEOUT: Duration = Duration::from_millis(2_000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NvidiaSmiProbe {
    Output,
    Missing,
    Timeout,
    Nonzero,
}

pub(crate) trait PlatformProbe {
    fn is_aarch64(&self) -> bool;
    fn read_file(&self, path: &Path) -> Option<String>;
    fn acpi_tables_present(&self) -> bool;
    fn nvidia_smi(&self) -> (NvidiaSmiProbe, Option<String>);
}

pub(crate) struct SystemPlatformProbe;

impl PlatformProbe for SystemPlatformProbe {
    fn is_aarch64(&self) -> bool {
        std::env::consts::ARCH == "aarch64"
    }

    fn read_file(&self, path: &Path) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    fn acpi_tables_present(&self) -> bool {
        Path::new("/sys/firmware/acpi/tables").is_dir()
    }

    fn nvidia_smi(&self) -> (NvidiaSmiProbe, Option<String>) {
        let Some(path) = first_executable_candidate(&NVIDIA_SMI_CANDIDATES, executable) else {
            return (NvidiaSmiProbe::Missing, None);
        };
        let mut child = match ProcessCommand::new(path)
            .args(["--query-gpu=name", "--format=csv,noheader"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(_) => return (NvidiaSmiProbe::Nonzero, None),
        };
        let deadline = Instant::now() + NVIDIA_SMI_TIMEOUT;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (NvidiaSmiProbe::Timeout, None);
                }
                Err(_) => return (NvidiaSmiProbe::Nonzero, None),
            }
        };
        // The status is deliberately inspected before stdout. A failing probe
        // must never be inferred to be Thor/SBSA from empty output.
        if !status.success() {
            return (NvidiaSmiProbe::Nonzero, None);
        }
        let mut stdout = String::new();
        match child.stdout.take().and_then(|mut pipe| pipe.read_to_string(&mut stdout).ok()) {
            Some(_) => (NvidiaSmiProbe::Output, Some(stdout)),
            None => (NvidiaSmiProbe::Nonzero, None),
        }
    }
}

pub(crate) fn first_executable_candidate<'a>(
    candidates: &'a [&str],
    is_executable: impl Fn(&Path) -> bool,
) -> Option<&'a Path> {
    candidates.iter().map(Path::new).find(|path| is_executable(path))
}

#[cfg(unix)]
pub(crate) fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
pub(crate) fn executable(path: &Path) -> bool {
    path.is_file()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlatformClass {
    Tegra,
    Arm64Sbsa,
    GenericAarch64,
    NonAarch64,
    Unknown,
}

impl PlatformClass {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Tegra => "tegra",
            Self::Arm64Sbsa => "arm64_sbsa",
            Self::GenericAarch64 => "generic_aarch64",
            Self::NonAarch64 => "non_aarch64",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NvidiaSmiProbeReason {
    Missing,
    Timeout,
    Nonzero,
}

impl NvidiaSmiProbeReason {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "nvidia_smi_missing",
            Self::Timeout => "nvidia_smi_timeout",
            Self::Nonzero => "nvidia_smi_nonzero",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlatformReport {
    platform_class: PlatformClass,
    tegra_family: bool,
    sbsa_capable: Option<bool>,
    l4t_release: Option<String>,
    reason: Option<NvidiaSmiProbeReason>,
}

impl PlatformReport {
    pub(crate) const fn exit_code(&self) -> i32 {
        if matches!(self.platform_class, PlatformClass::Unknown) {
            exit_code::UNRECOVERABLE
        } else {
            exit_code::OK
        }
    }

    const fn is_affirmed_sbsa(&self) -> bool {
        matches!(self.sbsa_capable, Some(true))
    }
}

pub(crate) fn classify_platform(probe: &dyn PlatformProbe) -> PlatformReport {
    if !probe.is_aarch64() {
        return PlatformReport {
            platform_class: PlatformClass::NonAarch64,
            tegra_family: false,
            sbsa_capable: Some(false),
            l4t_release: None,
            reason: None,
        };
    }
    let compatible = probe.read_file(Path::new("/proc/device-tree/compatible"));
    let l4t = probe.read_file(Path::new("/etc/nv_tegra_release"));
    let tegra_family =
        compatible.as_deref().is_some_and(|value| value.contains("nvidia,tegra")) || l4t.is_some();
    let l4t_release = l4t.as_deref().and_then(parse_l4t_release);
    if !tegra_family {
        return PlatformReport {
            platform_class: if probe.acpi_tables_present() {
                PlatformClass::Arm64Sbsa
            } else {
                PlatformClass::GenericAarch64
            },
            tegra_family: false,
            sbsa_capable: Some(probe.acpi_tables_present()),
            l4t_release: None,
            reason: None,
        };
    }
    let (outcome, stdout) = probe.nvidia_smi();
    match outcome {
        NvidiaSmiProbe::Output => PlatformReport {
            platform_class: if stdout.as_deref().is_some_and(|value| value.contains("nvgpu")) {
                PlatformClass::Tegra
            } else {
                PlatformClass::Arm64Sbsa
            },
            tegra_family: true,
            sbsa_capable: Some(!stdout.as_deref().is_some_and(|value| value.contains("nvgpu"))),
            l4t_release,
            reason: None,
        },
        NvidiaSmiProbe::Missing | NvidiaSmiProbe::Timeout | NvidiaSmiProbe::Nonzero => {
            PlatformReport {
                platform_class: PlatformClass::Unknown,
                tegra_family: true,
                sbsa_capable: None,
                l4t_release,
                reason: Some(match outcome {
                    NvidiaSmiProbe::Missing => NvidiaSmiProbeReason::Missing,
                    NvidiaSmiProbe::Timeout => NvidiaSmiProbeReason::Timeout,
                    NvidiaSmiProbe::Nonzero => NvidiaSmiProbeReason::Nonzero,
                    NvidiaSmiProbe::Output => unreachable!(),
                }),
            }
        }
    }
}

pub(crate) fn parse_l4t_release(contents: &str) -> Option<String> {
    let release = contents.split("R").nth(1)?.split_whitespace().next()?;
    let revision = contents.split("REVISION:").nth(1)?.trim().split(',').next()?.trim();
    (release.bytes().all(|byte| byte.is_ascii_digit())
        && !release.is_empty()
        && !revision.is_empty()
        && revision.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.'))
    .then(|| format!("R{release}.{revision}"))
}

#[derive(Serialize)]
pub(crate) struct DoctorPlatformJson<'a> {
    schema_version: &'static str,
    platform_class: &'static str,
    tegra_family: bool,
    sbsa_capable: Option<bool>,
    l4t_release: Option<&'a str>,
    reason: Option<&'static str>,
}

pub(crate) fn platform_json(report: &PlatformReport) -> DoctorPlatformJson<'_> {
    DoctorPlatformJson {
        schema_version: "fathomdb.doctor.platform.v1",
        platform_class: report.platform_class.as_str(),
        tegra_family: report.tegra_family,
        sbsa_capable: report.sbsa_capable,
        l4t_release: report.l4t_release.as_deref(),
        reason: report.reason.map(NvidiaSmiProbeReason::as_str),
    }
}

pub(crate) fn platform_diagnostic_output(report: &PlatformReport, json_mode: bool) -> String {
    if json_mode {
        let mut output =
            serde_json::to_string(&platform_json(report)).expect("platform fields serialize");
        output.push('\n');
        return output;
    }
    format!(
        "doctor platform\nschema_version={}\nplatform_class={}\ntegra_family={}\nsbsa_capable={}\nl4t_release={}\nreason={}\n",
        "fathomdb.doctor.platform.v1",
        report.platform_class.as_str(),
        report.tegra_family,
        report.sbsa_capable.map_or("null".to_owned(), |value| value.to_string()),
        report.l4t_release.as_deref().unwrap_or("null"),
        report.reason.map_or("null", NvidiaSmiProbeReason::as_str),
    )
}

/// Run the cross-encoder-only diagnostic. It is deliberately a separate verb:
/// CUDA embedding evidence does not attest cross-encoder or SQLite execution.
pub(crate) fn run_doctor_reranker_gpu(args: DeviceDoctorArgs) -> i32 {
    if let Err(message) = args.pool.claim() {
        eprintln!("doctor reranker-gpu: {message}");
        return exit_code::UNRECOVERABLE;
    }
    #[cfg(feature = "default-reranker")]
    let (outcome, exit) = match fathomdb_embedder::resolve_default_reranker_device_from_env() {
        Ok(resolution) => {
            let effective_device = match &resolution.effective_device {
                fathomdb_embedder::EffectiveRerankerDevice::Cpu => "cpu".to_owned(),
                fathomdb_embedder::EffectiveRerankerDevice::Cuda(info) => {
                    format!("cuda:{}", info.ordinal)
                }
            };
            (
                json!({
                    "schema_version": "fathomdb.doctor.reranker-gpu.v1",
                    "subsystem": "reranker",
                    "policy": policy_name(resolution.requested_policy),
                    "cuda_compiled": resolution.cuda_compiled,
                    "effective_device": effective_device,
                    "devices": resolution.visible_cuda_devices.iter().map(|device| json!({
                        "visible_ordinal": device.visible_ordinal,
                        "uuid": device.uuid,
                        "name": device.name,
                        "compute_capability": device.compute_capability,
                    })).collect::<Vec<_>>(),
                    "reason": resolution.reason.map(|reason| reason.as_str()),
                    "selected_uuid": resolution.selected_cuda_uuid,
                }),
                0,
            )
        }
        Err(error) => (
            json!({
                "schema_version": "fathomdb.doctor.reranker-gpu.v1",
                "subsystem": "reranker",
                "error": {"kind": error.kind(), "ordinal": error.ordinal(), "message": error.to_string()},
            }),
            if error.ordinal().is_some() {
                exit_code::DOCTOR_FOUND_ISSUES
            } else {
                exit_code::UNRECOVERABLE
            },
        ),
    };
    #[cfg(not(feature = "default-reranker"))]
    let (outcome, exit) = (
        json!({
            "schema_version": "fathomdb.doctor.reranker-gpu.v1",
            "subsystem": "reranker",
            "error": {"kind": "reranker_not_compiled", "ordinal": null, "message": "this artifact was built without the default-reranker feature"},
        }),
        exit_code::UNRECOVERABLE,
    );
    if args.json {
        println!("{}", serde_json::to_string(&outcome).expect("diagnostic serializes"));
    } else {
        println!("{}", serde_json::to_string_pretty(&outcome).expect("diagnostic serializes"));
    }
    exit
}

pub(crate) const CUDA_ALLOCATOR_SCHEMA: &str = "fathomdb.doctor.cuda-allocator.v1";

/// Whether this binary compiled the Tegra private-pool driver part.
pub(crate) const TEGRA_POOL_BUILT: bool = cfg!(all(
    feature = "tegra-pool",
    target_os = "linux",
    target_arch = "aarch64",
    any(feature = "embed-cuda", feature = "rerank-cuda")
));

/// The process facts `doctor cuda-allocator` decides from; read before any
/// CUDA call.
pub(crate) struct CudaAllocatorInputs<'a> {
    pub(crate) built: bool,
    pub(crate) embed_cuda_compiled: bool,
    pub(crate) rerank_cuda_compiled: bool,
    pub(crate) embed_policy: Option<&'a str>,
    pub(crate) rerank_policy: Option<&'a str>,
    /// The pool configuration in force, fixed before any CUDA call.
    pub(crate) pool: fathomdb_embedder::PoolSettingsInForce,
}

/// Every CUDA action of `doctor cuda-allocator`, so the early returns can be
/// shown to make none.
pub(crate) trait CudaAllocatorProbe {
    fn run_early_init(&mut self) -> fathomdb_embedder::ModuleLoadInit;
    /// The CUDA device the SDK would build, or `None` when it resolves to CPU.
    fn resolve_device(&mut self) -> Result<Option<fathomdb_embedder::CudaDeviceInfo>, String>;
    fn context_state(
        &mut self,
        ordinal: usize,
    ) -> Option<fathomdb_embedder::CudaPrimaryContextState>;
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CudaAllocatorRecord {
    built: bool,
    module_load_init: fathomdb_embedder::ModuleLoadInit,
    pool: fathomdb_embedder::PoolSettingsInForce,
    report: Option<fathomdb_embedder::CudaAllocatorReport>,
    context_state: Option<fathomdb_embedder::CudaPrimaryContextState>,
}

pub(crate) fn diagnose_cuda_allocator(
    inputs: &CudaAllocatorInputs<'_>,
    platform: &dyn PlatformProbe,
    probe: &mut dyn CudaAllocatorProbe,
) -> Result<CudaAllocatorRecord, String> {
    let mut record = CudaAllocatorRecord {
        built: inputs.built,
        module_load_init: fathomdb_embedder::ModuleLoadInit::NotAtLoad,
        pool: inputs.pool,
        report: None,
        context_state: None,
    };
    // Same rule as the bindings' load hook: only an exact `cpu` policy, or no
    // CUDA component at all, rules CUDA out.
    let wants_cuda = fathomdb_embedder::early_cuda_init_wanted(
        inputs.embed_cuda_compiled,
        inputs.rerank_cuda_compiled,
        inputs.embed_policy,
        inputs.rerank_policy,
    );
    if !wants_cuda || classify_platform(platform).is_affirmed_sbsa() {
        return Ok(record);
    }
    record.module_load_init = probe.run_early_init();
    let Some(info) = probe.resolve_device()? else {
        return Ok(record);
    };
    record.context_state = probe.context_state(info.ordinal);
    record.report = info.cuda_allocator;
    Ok(record)
}

pub(crate) const fn cuda_allocator_exit_code(outcome: &Result<CudaAllocatorRecord, String>) -> i32 {
    match outcome {
        Ok(_) => exit_code::OK,
        Err(_) => exit_code::UNRECOVERABLE,
    }
}

#[derive(Serialize)]
pub(crate) struct DoctorCudaAllocatorJson {
    schema_version: &'static str,
    built: bool,
    module_load_init: &'static str,
    pool_mode: Option<&'static str>,
    pool_mode_source: Option<&'static str>,
    path: Option<&'static str>,
    reason: &'static str,
    pool_max_size_bytes: Option<u64>,
    pool_max_size_source: Option<&'static str>,
    release_threshold: Option<&'static str>,
    pool_release_threshold_source: Option<&'static str>,
    cuda_context_state: Option<CudaContextStateJson>,
}

#[derive(Serialize)]
pub(crate) struct CudaContextStateJson {
    state: &'static str,
    flags: u32,
}

pub(crate) fn cuda_allocator_json(record: &CudaAllocatorRecord) -> DoctorCudaAllocatorJson {
    let report = record.report.as_ref();
    let source = |source: Option<fathomdb_embedder::PoolSettingSource>| {
        source.map(fathomdb_embedder::PoolSettingSource::as_str)
    };
    DoctorCudaAllocatorJson {
        schema_version: CUDA_ALLOCATOR_SCHEMA,
        built: record.built,
        module_load_init: record.module_load_init.as_str(),
        pool_mode: record.pool.mode.map(fathomdb_embedder::PoolMode::as_str),
        pool_mode_source: source(record.pool.mode_source),
        path: report
            .and_then(|report| report.path)
            .map(fathomdb_embedder::CudaAllocatorPath::as_str),
        reason: report.map_or("not_applicable", |report| report.reason.as_str()),
        pool_max_size_bytes: report.and_then(|report| report.pool_max_size_bytes),
        pool_max_size_source: source(record.pool.max_size_source),
        release_threshold: report
            .and_then(|report| report.release_threshold)
            .map(fathomdb_embedder::ReleaseThreshold::as_str),
        pool_release_threshold_source: source(record.pool.release_threshold_source),
        cuda_context_state: record.context_state.map(|state| CudaContextStateJson {
            state: if state.active { "active" } else { "inactive" },
            flags: state.flags,
        }),
    }
}

pub(crate) fn cuda_allocator_output(record: &CudaAllocatorRecord, json_mode: bool) -> String {
    let json = cuda_allocator_json(record);
    if json_mode {
        let mut output = serde_json::to_string(&json).expect("cuda allocator fields serialize");
        output.push('\n');
        return output;
    }
    format!(
        "doctor cuda-allocator\nschema_version={}\nbuilt={}\nmodule_load_init={}\npool_mode={}\npool_mode_source={}\npath={}\nreason={}\npool_max_size_bytes={}\npool_max_size_source={}\nrelease_threshold={}\npool_release_threshold_source={}\ncuda_context_state={}\n",
        json.schema_version,
        json.built,
        json.module_load_init,
        json.pool_mode.unwrap_or("null"),
        json.pool_mode_source.unwrap_or("null"),
        json.path.unwrap_or("null"),
        json.reason,
        json.pool_max_size_bytes.map_or("null".to_owned(), |bytes| bytes.to_string()),
        json.pool_max_size_source.unwrap_or("null"),
        json.release_threshold.unwrap_or("null"),
        json.pool_release_threshold_source.unwrap_or("null"),
        json.cuda_context_state
            .map_or("null".to_owned(), |state| format!("{} flags={}", state.state, state.flags)),
    )
}

/// The real CUDA actions: the shared early-`cuInit` helper, then the device
/// probe the SDKs use, so this process makes the allocator decision itself.
pub(crate) struct SystemCudaAllocatorProbe;

impl CudaAllocatorProbe for SystemCudaAllocatorProbe {
    fn run_early_init(&mut self) -> fathomdb_embedder::ModuleLoadInit {
        #[cfg(all(
            target_os = "linux",
            target_arch = "aarch64",
            any(feature = "embed-cuda", feature = "rerank-cuda")
        ))]
        {
            fathomdb_embedder::run_module_load_early_init(
                cfg!(feature = "embed-cuda"),
                cfg!(feature = "rerank-cuda"),
            )
        }
        #[cfg(not(all(
            target_os = "linux",
            target_arch = "aarch64",
            any(feature = "embed-cuda", feature = "rerank-cuda")
        )))]
        {
            fathomdb_embedder::recorded_module_load_init()
        }
    }

    fn resolve_device(&mut self) -> Result<Option<fathomdb_embedder::CudaDeviceInfo>, String> {
        let embed_cpu = std::env::var("FATHOMDB_EMBED_DEVICE")
            .is_ok_and(|raw| matches!(raw.parse(), Ok(fathomdb_embedder::EmbedDevicePolicy::Cpu)));
        #[cfg(feature = "embed-cuda")]
        if !embed_cpu {
            return match fathomdb_embedder::resolve_default_embedder_device_from_env() {
                Ok(resolution) => Ok(match resolution.effective_device {
                    fathomdb_embedder::EffectiveEmbedDevice::Cuda(info) => Some(info),
                    fathomdb_embedder::EffectiveEmbedDevice::Cpu => None,
                }),
                Err(error) => Err(error.to_string()),
            };
        }
        let _ = embed_cpu;
        #[cfg(feature = "rerank-cuda")]
        {
            match fathomdb_embedder::resolve_default_reranker_device_from_env() {
                Ok(resolution) => Ok(match resolution.effective_device {
                    fathomdb_embedder::EffectiveRerankerDevice::Cuda(info) => Some(info),
                    fathomdb_embedder::EffectiveRerankerDevice::Cpu => None,
                }),
                Err(error) => Err(error.to_string()),
            }
        }
        #[cfg(not(feature = "rerank-cuda"))]
        {
            Ok(None)
        }
    }

    fn context_state(
        &mut self,
        ordinal: usize,
    ) -> Option<fathomdb_embedder::CudaPrimaryContextState> {
        fathomdb_embedder::cuda_context_state(ordinal)
    }
}

/// Report the CUDA allocator decision this process makes, as an SDK process
/// would: early returns first (explicit `cpu`, affirmed ARM64 SBSA, no CUDA
/// feature), then the early `cuInit` helper, then the device probe.
pub(crate) fn run_doctor_cuda_allocator(args: DeviceDoctorArgs) -> i32 {
    // Before any CUDA call: the flag (else the environment) fixes the pool
    // configuration the probe's device build uses, as an SDK open does.
    if let Err(message) = args.pool.claim() {
        eprintln!("doctor cuda-allocator: {message}");
        return exit_code::UNRECOVERABLE;
    }
    let embed_policy = std::env::var("FATHOMDB_EMBED_DEVICE").ok();
    let rerank_policy = std::env::var(fathomdb_embedder::ENV_RERANK_DEVICE).ok();
    let inputs = CudaAllocatorInputs {
        built: TEGRA_POOL_BUILT,
        embed_cuda_compiled: cfg!(feature = "embed-cuda"),
        rerank_cuda_compiled: cfg!(feature = "rerank-cuda"),
        embed_policy: embed_policy.as_deref(),
        rerank_policy: rerank_policy.as_deref(),
        pool: fathomdb_embedder::pool_settings_in_force(),
    };
    let outcome =
        diagnose_cuda_allocator(&inputs, &SystemPlatformProbe, &mut SystemCudaAllocatorProbe);
    match &outcome {
        Ok(record) => print!("{}", cuda_allocator_output(record, args.json)),
        Err(message) => eprintln!("doctor cuda-allocator: {message}"),
    }
    cuda_allocator_exit_code(&outcome)
}

pub(crate) const CUDA_LIBRARIES_SCHEMA: &str = "fathomdb.doctor.cuda-libraries.v1";

/// Every library `doctor cuda-libraries` reports, in output order.
pub(crate) const CUDA_LIBRARY_NAMES: [&str; 5] =
    ["driver", "cublas", "cublasLt", "curand", "nvrtc"];

#[derive(Serialize)]
pub(crate) struct DoctorCudaLibrariesJson<'a> {
    schema_version: &'static str,
    built: bool,
    built_major: Option<u32>,
    libraries: Vec<CudaLibraryJson<'a>>,
    refusal: Option<CudaLibraryRefusalJson<'a>>,
    maps: &'a [String],
}

#[derive(Serialize)]
pub(crate) struct CudaLibraryJson<'a> {
    library: &'static str,
    opened_as: Option<&'a str>,
    path: Option<&'a str>,
    version: Option<&'a str>,
    status: &'static str,
}

#[derive(Serialize)]
pub(crate) struct CudaLibraryRefusalJson<'a> {
    kind: &'static str,
    library: &'static str,
    reason: &'static str,
    path: Option<&'a str>,
    version: Option<&'a str>,
    required_major: u32,
    tried: Vec<CudaLibraryTriedJson<'a>>,
    missing_symbols: &'a [String],
    message: String,
}

#[derive(Serialize)]
pub(crate) struct CudaLibraryTriedJson<'a> {
    name: &'a str,
    reason: &'a str,
}

pub(crate) fn cuda_libraries_json(
    diagnostic: Option<&fathomdb_embedder::CudaLibrariesDiagnostic>,
) -> DoctorCudaLibrariesJson<'_> {
    const NO_MAPS: &[String] = &[];
    let refusal = diagnostic.and_then(|diagnostic| diagnostic.refusal.as_ref());
    let libraries = CUDA_LIBRARY_NAMES
        .iter()
        .map(|&library| {
            let loaded = diagnostic.and_then(|diagnostic| {
                diagnostic.libraries.iter().find(|report| report.library == library)
            });
            if let Some(report) = loaded {
                CudaLibraryJson {
                    library,
                    opened_as: Some(&report.opened_as),
                    path: report.path.as_deref(),
                    version: report.version.as_deref(),
                    status: "loaded",
                }
            } else if let Some(refusal) = refusal.filter(|refusal| refusal.library == library) {
                CudaLibraryJson {
                    library,
                    opened_as: None,
                    path: refusal.path.as_deref(),
                    version: refusal.version.as_deref(),
                    status: "refused",
                }
            } else {
                CudaLibraryJson {
                    library,
                    opened_as: None,
                    path: None,
                    version: None,
                    status: "not_loaded",
                }
            }
        })
        .collect();
    DoctorCudaLibrariesJson {
        schema_version: CUDA_LIBRARIES_SCHEMA,
        built: diagnostic.is_some(),
        built_major: diagnostic.map(|diagnostic| diagnostic.built_major),
        libraries,
        refusal: refusal.map(|refusal| CudaLibraryRefusalJson {
            kind: refusal.kind(),
            library: refusal.library,
            reason: refusal.reason.as_str(),
            path: refusal.path.as_deref(),
            version: refusal.version.as_deref(),
            required_major: refusal.required_major,
            tried: refusal
                .tried
                .iter()
                .map(|(name, reason)| CudaLibraryTriedJson { name, reason })
                .collect(),
            missing_symbols: &refusal.missing_symbols,
            message: refusal.to_string(),
        }),
        maps: diagnostic.map_or(NO_MAPS, |diagnostic| diagnostic.maps.as_slice()),
    }
}

pub(crate) fn cuda_libraries_output(
    diagnostic: Option<&fathomdb_embedder::CudaLibrariesDiagnostic>,
    json_mode: bool,
) -> String {
    let json = cuda_libraries_json(diagnostic);
    if json_mode {
        let mut output = serde_json::to_string(&json).expect("cuda library fields serialize");
        output.push('\n');
        return output;
    }
    let mut output = format!(
        "doctor cuda-libraries\nschema_version={}\nbuilt={}\nbuilt_major={}\n",
        json.schema_version,
        json.built,
        json.built_major.map_or("null".to_owned(), |major| major.to_string()),
    );
    for library in &json.libraries {
        output.push_str(&format!(
            "library={} status={} opened_as={} path={} version={}\n",
            library.library,
            library.status,
            library.opened_as.unwrap_or("null"),
            library.path.unwrap_or("null"),
            library.version.unwrap_or("null"),
        ));
    }
    match &json.refusal {
        Some(refusal) => {
            output.push_str(&format!("refusal={} {}\n", refusal.library, refusal.reason));
            output.push_str(&format!("message={}\n", refusal.message));
        }
        None => output.push_str("refusal=null\n"),
    }
    for path in json.maps {
        output.push_str(&format!("maps={path}\n"));
    }
    output
}

pub(crate) fn cuda_libraries_exit_code(
    diagnostic: Option<&fathomdb_embedder::CudaLibrariesDiagnostic>,
) -> i32 {
    if diagnostic.is_some_and(|diagnostic| diagnostic.refusal.is_some()) {
        exit_code::UNRECOVERABLE
    } else {
        exit_code::OK
    }
}

/// Load the CUDA driver, cuBLAS and cuRAND as a device probe would and
/// report each file; a refusal is reported (and exits 70), never hidden.
pub(crate) fn run_doctor_cuda_libraries(args: GpuDoctorArgs) -> i32 {
    #[cfg(any(feature = "embed-cuda", feature = "rerank-cuda"))]
    let diagnostic = Some(fathomdb_embedder::cuda_libraries_diagnostic());
    #[cfg(not(any(feature = "embed-cuda", feature = "rerank-cuda")))]
    let diagnostic: Option<fathomdb_embedder::CudaLibrariesDiagnostic> = None;
    print!("{}", cuda_libraries_output(diagnostic.as_ref(), args.json));
    cuda_libraries_exit_code(diagnostic.as_ref())
}

#[cfg(feature = "default-reranker")]
pub(crate) fn policy_name(policy: fathomdb_embedder::RerankerDevicePolicy) -> String {
    match policy {
        fathomdb_embedder::RerankerDevicePolicy::Auto => "auto".to_owned(),
        fathomdb_embedder::RerankerDevicePolicy::Cpu => "cpu".to_owned(),
        fathomdb_embedder::RerankerDevicePolicy::Cuda(ordinal) => format!("cuda:{ordinal}"),
    }
}

pub(crate) fn doctor_gpu_outcome(
    args: DeviceDoctorArgs,
    report: &fathomdb_embedder::DoctorGpuDiagnosticResult,
) -> (String, i32) {
    (doctor_gpu_diagnostic_output(report, args.json), report.exit_code())
}

pub(crate) fn product_gpu_diagnostic() -> fathomdb_embedder::DoctorGpuDiagnosticResult {
    let raw = std::env::var("FATHOMDB_EMBED_DEVICE").unwrap_or_else(|_| "auto".to_owned());
    if let Ok(policy) = raw.parse::<fathomdb_embedder::EmbedDevicePolicy>() {
        // Explicit CPU's defining property is that no CUDA or Tier-2 platform
        // activity occurs, so retain the existing direct diagnostic path.
        if !matches!(policy, fathomdb_embedder::EmbedDevicePolicy::Cpu) {
            let platform = classify_platform(&SystemPlatformProbe);
            if let Some(report) =
                platform_gpu_override(&raw, cfg!(feature = "embed-cuda"), &platform)
            {
                return report;
            }
        }
    }
    #[cfg(feature = "default-embedder")]
    {
        fathomdb_embedder::diagnose_default_embedder_gpu_from_env()
    }
    #[cfg(not(feature = "default-embedder"))]
    {
        struct CpuOnlyProvider;

        impl fathomdb_embedder::CudaProvider for CpuOnlyProvider {
            fn enumerate_visible_cuda_devices(
                &mut self,
            ) -> Result<Vec<fathomdb_embedder::CudaVisibleDevice>, fathomdb_embedder::CudaProbeError>
            {
                unreachable!("CPU-only diagnostic never calls the CUDA provider")
            }

            fn probe_cuda(
                &mut self,
                _ordinal: usize,
            ) -> Result<fathomdb_embedder::CudaDeviceInfo, fathomdb_embedder::CudaProbeError>
            {
                unreachable!("CPU-only diagnostic never calls the CUDA provider")
            }
        }

        match raw.parse() {
            Ok(policy) => fathomdb_embedder::diagnose_gpu(policy, false, &mut CpuOnlyProvider),
            Err(_) => fathomdb_embedder::DoctorGpuDiagnosticResult::from_invalid_policy(raw, false),
        }
    }
}

pub(crate) fn platform_gpu_override(
    raw_policy: &str,
    cuda_compiled: bool,
    platform: &PlatformReport,
) -> Option<fathomdb_embedder::DoctorGpuDiagnosticResult> {
    if !platform.is_affirmed_sbsa() {
        return None;
    }
    let policy = raw_policy.parse::<fathomdb_embedder::EmbedDevicePolicy>().ok()?;
    let effective_device = match policy {
        fathomdb_embedder::EmbedDevicePolicy::Auto => {
            Some(fathomdb_embedder::EffectiveEmbedDevice::Cpu)
        }
        fathomdb_embedder::EmbedDevicePolicy::Cuda(_) => None,
        fathomdb_embedder::EmbedDevicePolicy::Cpu => return None,
    };
    Some(fathomdb_embedder::DoctorGpuDiagnosticResult {
        policy: raw_policy.to_owned(),
        cuda_compiled,
        status: fathomdb_embedder::DoctorGpuStatus::CudaIncompatible,
        effective_device,
        devices: Vec::new(),
        selected_uuid: None,
        reason: Some(fathomdb_embedder::DeviceResolutionReason::Arm64SbsaUnsupported),
    })
}

/// Serialize the stable `doctor gpu --json` result.
#[must_use]
pub fn doctor_gpu_diagnostic_json(report: &fathomdb_embedder::DoctorGpuDiagnosticResult) -> Value {
    serde_json::to_value(doctor_gpu_json(report)).expect("doctor gpu fields are serializable")
}

#[derive(Serialize)]
pub(crate) struct DoctorGpuJson<'a> {
    schema_version: &'static str,
    policy: &'a str,
    cuda_compiled: bool,
    status: &'static str,
    effective_device: Option<String>,
    devices: Vec<DoctorGpuDeviceJson<'a>>,
    reason: Option<&'static str>,
    selected_uuid: Option<&'a str>,
}

#[derive(Serialize)]
pub(crate) struct DoctorGpuDeviceJson<'a> {
    visible_ordinal: usize,
    uuid: &'a str,
    name: &'a str,
    compute_capability: Option<&'a str>,
}

pub(crate) fn doctor_gpu_json(
    report: &fathomdb_embedder::DoctorGpuDiagnosticResult,
) -> DoctorGpuJson<'_> {
    DoctorGpuJson {
        schema_version: "fathomdb.doctor.gpu.v1",
        policy: &report.policy,
        cuda_compiled: report.cuda_compiled,
        status: report.status.as_str(),
        effective_device: report.effective_device(),
        devices: report
            .devices
            .iter()
            .map(|device| DoctorGpuDeviceJson {
                visible_ordinal: device.visible_ordinal,
                uuid: &device.uuid,
                name: &device.name,
                compute_capability: device.compute_capability.as_deref(),
            })
            .collect(),
        reason: report.reason.map(|reason| reason.as_str()),
        selected_uuid: report.selected_uuid.as_deref(),
    }
}

pub(crate) fn doctor_gpu_diagnostic_output(
    report: &fathomdb_embedder::DoctorGpuDiagnosticResult,
    json_mode: bool,
) -> String {
    if json_mode {
        let mut output =
            serde_json::to_string(&doctor_gpu_json(report)).expect("doctor gpu fields serialize");
        output.push('\n');
        return output;
    }

    let mut output = format!(
        "doctor gpu\npolicy={}\ncuda_compiled={}\nstatus={}\neffective_device={}\nreason={}\ndevices={}\n",
        serde_json::to_string(&report.policy).expect("policy string serializes"),
        report.cuda_compiled,
        report.status.as_str(),
        report.effective_device().as_deref().unwrap_or("null"),
        report.reason.map_or("null", |reason| reason.as_str()),
        report.devices.len(),
    );
    for device in &report.devices {
        let device = DoctorGpuDeviceJson {
            visible_ordinal: device.visible_ordinal,
            uuid: &device.uuid,
            name: &device.name,
            compute_capability: device.compute_capability.as_deref(),
        };
        output.push_str("device=");
        output.push_str(&serde_json::to_string(&device).expect("doctor gpu device serializes"));
        output.push('\n');
    }
    output.push_str("selected_uuid=");
    output.push_str(report.selected_uuid.as_deref().unwrap_or("null"));
    output.push('\n');
    output
}

/// EU-5b — invoke the default-embedder loader directly (no engine open)
/// so users + CI can warm the on-disk cache before the first
/// `Engine::open` triggers a download.
pub(crate) fn run_doctor_warm_cache(args: WarmCacheArgs) -> i32 {
    #[cfg(feature = "default-embedder")]
    {
        match fathomdb_embedder::loader::load_pinned_default_embedder() {
            Ok(weights) => {
                if args.json {
                    let payload = json!({
                        "verb": "warm-cache",
                        "status": "ok",
                        "config_json": weights.config_json_path.to_string_lossy(),
                        "tokenizer_json": weights.tokenizer_json_path.to_string_lossy(),
                        "model_safetensors": weights.model_safetensors_path.to_string_lossy(),
                        "bytes_downloaded": weights.bytes_downloaded,
                        "events": weights
                            .events
                            .iter()
                            .map(warm_cache_event_json)
                            .collect::<Vec<_>>(),
                    });
                    println!("{payload}");
                } else {
                    let kind = if weights.bytes_downloaded > 0 { "cold" } else { "warm" };
                    println!("warm-cache: ok ({kind})");
                    println!("  config.json:       {}", weights.config_json_path.display());
                    println!("  tokenizer.json:    {}", weights.tokenizer_json_path.display());
                    println!("  model.safetensors: {}", weights.model_safetensors_path.display());
                    println!("  bytes downloaded:  {}", weights.bytes_downloaded);
                    println!("  events:            {}", weights.events.len());
                }
                exit_code::OK
            }
            Err(err) => {
                if args.json {
                    let payload = json!({
                        "verb": "warm-cache",
                        "status": "error",
                        "code": "EmbedderLoadError",
                        "detail": err.to_string(),
                    });
                    println!("{payload}");
                } else {
                    eprintln!("warm-cache: error: {err}");
                }
                exit_code::UNRECOVERABLE
            }
        }
    }
    #[cfg(not(feature = "default-embedder"))]
    {
        let detail = "fathomdb CLI was built without the `default-embedder` feature; rebuild with --features default-embedder";
        if args.json {
            let payload = json!({
                "verb": "warm-cache",
                "status": "error",
                "code": "DefaultEmbedderFeatureDisabled",
                "detail": detail,
            });
            println!("{payload}");
        } else {
            eprintln!("warm-cache: error: {detail}");
        }
        exit_code::UNRECOVERABLE
    }
}

#[cfg(feature = "default-embedder")]
pub(crate) fn warm_cache_event_json(ev: &fathomdb_embedder::EmbedderEvent) -> Value {
    use fathomdb_embedder::EmbedderEvent;
    match ev {
        EmbedderEvent::DefaultEmbedderDownload {
            file,
            url,
            bytes,
            sha256,
            cache_path,
            duration_ms,
        } => json!({
            "kind": "download",
            "file": file,
            "url": url,
            "bytes": bytes,
            "sha256": sha256,
            "cache_path": cache_path.to_string_lossy(),
            "duration_ms": duration_ms,
        }),
        EmbedderEvent::DefaultEmbedderCacheHit { file, sha256, cache_path } => json!({
            "kind": "cache_hit",
            "file": file,
            "sha256": sha256,
            "cache_path": cache_path.to_string_lossy(),
        }),
        EmbedderEvent::MeanVecPinned { dim, doc_count } => json!({
            "kind": "mean_vec_pinned",
            "dim": dim,
            "doc_count": doc_count,
        }),
        EmbedderEvent::MeanVecRecomputed { dim, doc_count, trigger } => json!({
            "kind": "mean_vec_recomputed",
            "dim": dim,
            "doc_count": doc_count,
            "trigger": trigger.as_str(),
        }),
    }
}
