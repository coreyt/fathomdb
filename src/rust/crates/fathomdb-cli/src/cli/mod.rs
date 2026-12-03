pub mod args;
pub(crate) mod doctor;
pub(crate) mod doctor_gpu;
pub(crate) mod export;
pub(crate) mod migrate;
pub(crate) mod output;
pub(crate) mod recover;

#[cfg(test)]
pub(crate) use args::parse_cuda_pool_max_size;
pub use args::{
    effective_dump_limit, AutoVacuumArg, CheckIntegrityArgs, Cli, Command, CompactArgs,
    CudaPoolArg, DataPlaneIntegrityArgs, DeviceDoctorArgs, DoctorArgs, DoctorCommand,
    DumpMutationsArgs, ExportArgs, GpuDoctorArgs, ImportArgs, MigrateArgs, PlatformDoctorArgs,
    RecoverArgs, SafeExportArgs, SimpleDoctorArgs, TraceArgs, VerifyEmbedderArgs, VerifyExportArgs,
    WarmCacheArgs,
};
pub use doctor_gpu::doctor_gpu_diagnostic_json;
