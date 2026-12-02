use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Top-level CLI invocation.
#[derive(Debug, Parser)]
#[command(name = "fathomdb", version, about = "FathomDB operator CLI", long_about = None)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// Root command verbs.
///
/// Five roots per `dev/interfaces/cli.md` § Roots: `recover` for lossy
/// operator workflows, `doctor` for diagnostics, `migrate` for explicit
/// offline Schema 37..=39 -> 40 upgrades, and `export`/`import` for streaming
/// `fathomdb.logical-export/v2` containers.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Run a lossy / non-bit-preserving recovery workflow.
    Recover(RecoverArgs),
    /// Run an operator diagnostic verb.
    Doctor(DoctorArgs),
    /// Upgrade a quiescent Schema-37..=39 database offline to Schema 40.
    Migrate(MigrateArgs),
    /// Export a quiescent Schema-40 database to a streaming `fathomdb.logical-export/v2` container.
    Export(ExportArgs),
    /// Import a `fathomdb.logical-export/v2` container into a fresh Schema-40 database.
    Import(ImportArgs),
}

/// Target `PRAGMA auto_vacuum` mode for `fathomdb import`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum AutoVacuumArg {
    /// `PRAGMA auto_vacuum = INCREMENTAL` (default).
    #[default]
    Incremental,
    /// `PRAGMA auto_vacuum = NONE`.
    None,
}

/// Argument set for `fathomdb export --out <DIR_OR_TAR> [--include-vectors] [--include-audit] [--json] <DB_PATH>`.
#[derive(Debug, Args)]
pub struct ExportArgs {
    /// Destination directory or `.tar` archive path (must not already exist).
    #[arg(long, value_name = "DIR_OR_TAR")]
    pub out: PathBuf,

    /// Export uncentered `vectors.f32.bin`, row/span metadata, and content-free `_fathomdb_embed_probe` rows.
    #[arg(long = "include-vectors")]
    pub include_vectors: bool,

    /// Export opt-in actuation audit tables (`_fathomdb_actuation_receipts` and source refs).
    #[arg(long = "include-audit")]
    pub include_audit: bool,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the quiescent Schema-40 database file to export.
    pub db_path: PathBuf,
}

/// Argument set for `fathomdb import --in <DIR_OR_TAR> [--reuse-vectors] [--auto-vacuum incremental|none] [--json] <NEW_DB_PATH>`.
#[derive(Debug, Args)]
pub struct ImportArgs {
    /// Source directory or `.tar` archive path (`fathomdb.logical-export/v2`).
    #[arg(long = "in", value_name = "DIR_OR_TAR")]
    pub input: PathBuf,

    /// Reuse exported uncentered vectors instead of scheduling re-embedding on next open.
    #[arg(long = "reuse-vectors")]
    pub reuse_vectors: bool,

    /// Target `PRAGMA auto_vacuum` mode (`incremental` or `none`).
    #[arg(long = "auto-vacuum", value_enum, default_value_t = AutoVacuumArg::Incremental)]
    pub auto_vacuum: AutoVacuumArg,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Destination path for the fresh Schema-40 database (must not already exist).
    pub new_db_path: PathBuf,
}

/// Argument set for the `migrate` root command (`37..=39 -> 40` chained offline upgrade).
#[derive(Debug, Args)]
pub struct MigrateArgs {
    /// Directory where the pre-upgrade SHA-256-verified backup is written.
    /// Required unless `--plan` / `--dry-run` or `--restore` is given.
    #[arg(long = "backup-dir", value_name = "DIR", required_unless_present_any = ["plan", "restore"], conflicts_with_all = ["plan", "restore"])]
    pub backup_dir: Option<PathBuf>,

    /// Read-only plan showing the upgrade chain without mutating the database or `.lock`.
    #[arg(long, visible_alias = "dry-run", conflicts_with = "restore")]
    pub plan: bool,

    /// Exit 0 with `status: "already_current"` if the database is already at current schema.
    #[arg(long = "allow-current", conflicts_with = "restore")]
    pub allow_current: bool,

    /// Verified rollback helper: verify `<BACKUP_SQLITE>.sha256`, unlink stale sidecars,
    /// and atomically restore `<BACKUP_SQLITE>` over `<DB_PATH>`.
    #[arg(long, value_name = "BACKUP_SQLITE", conflicts_with_all = ["plan", "backup_dir", "allow_current"])]
    pub restore: Option<PathBuf>,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the database file to upgrade, plan, or restore.
    pub db_path: PathBuf,
}

/// Wrapper carrying the doctor verb table beneath the `doctor` root.
#[derive(Debug, Args)]
pub struct DoctorArgs {
    #[command(subcommand)]
    pub command: DoctorCommand,
}

/// Argument set for the `recover` root command.
///
/// `--accept-data-loss` is declared on this parser only; doctor verbs reject
/// it as unknown.
#[derive(Debug, Args)]
pub struct RecoverArgs {
    /// Required acknowledgement that the workflow may discard data.
    #[arg(long)]
    pub accept_data_loss: bool,

    /// Truncate the SQLite WAL after replay.
    #[arg(long)]
    pub truncate_wal: bool,

    /// Complete owed physical erasures after offline proof and WAL truncation.
    #[arg(long)]
    pub complete_erasures: bool,

    /// Rebuild the `vec0` shadow tables from canonical state.
    #[arg(long)]
    pub rebuild_vec0: bool,

    /// Rebuild projection materializations.
    #[arg(long)]
    pub rebuild_projections: bool,

    /// Excise the named source row from the canonical store.
    #[arg(long)]
    pub excise_source: Option<String>,

    /// 0.8.20 Slice 5b (R-20-E7) — op-store collection holding the record to
    /// excise. Paired with `--excise-record-key`; both are required together.
    #[arg(long, requires = "excise_record_key")]
    pub excise_collection: Option<String>,

    /// 0.8.20 Slice 5b (R-20-E7) — record key to excise from
    /// `--excise-collection`. Erases every append-only-log version of the key
    /// plus its latest-state row.
    #[arg(long, requires = "excise_collection")]
    pub excise_record_key: Option<String>,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the database file to recover.
    pub db_path: PathBuf,
}

/// Doctor verb table per `dev/interfaces/cli.md` § Doctor verbs.
#[derive(Debug, Subcommand)]
pub enum DoctorCommand {
    /// Inspect the isolated embedder CUDA provider without opening an engine.
    #[command(
        long_about = "Inspect the isolated embedder CUDA provider without opening an engine.\n\nFor a confirmed classic Jetson/Tegra CUDA host, install the exact 0.8.27 build from the first-party index:\n\npython3 -m venv .venv\n. .venv/bin/activate\npython -m pip install --isolated --no-cache-dir --only-binary=:all: --index-url https://fathomadb.github.io/fathomdb/tegra/simple/ 'fathomdb==0.8.27+tegra'\n\nThis Pages route is detection-gated interim hosting. Unsupported targets have no supported Tegra CUDA route."
    )]
    Gpu(DeviceDoctorArgs),
    /// Classify Tegra, ARM64 SBSA, and generic AArch64 platforms without opening an engine.
    Platform(PlatformDoctorArgs),
    /// Inspect the isolated cross-encoder CUDA provider without loading a model.
    RerankerGpu(DeviceDoctorArgs),
    /// Report this process's CUDA allocator decision (the Tegra private pool)
    /// without opening an engine.
    CudaAllocator(DeviceDoctorArgs),
    /// Report the CUDA libraries this binary loads (driver, cuBLAS, cuRAND)
    /// and whether the device check refuses one, without opening an engine.
    CudaLibraries(GpuDoctorArgs),
    /// Run a structural integrity check against the database.
    CheckIntegrity(CheckIntegrityArgs),
    /// Run bounded integrity checks over dependency and serving-projection authority.
    DataPlaneIntegrity(DataPlaneIntegrityArgs),
    /// Materialize a safe export of the database.
    SafeExport(SafeExportArgs),
    /// Verify the embedder identity recorded in the database.
    VerifyEmbedder(VerifyEmbedderArgs),
    /// Trace the resolution chain for a given source reference.
    Trace(TraceArgs),
    /// Dump the canonical schema definition.
    DumpSchema(SimpleDoctorArgs),
    /// Dump per-table row counts.
    DumpRowCounts(SimpleDoctorArgs),
    /// Dump the response-cycle profile recorded by the engine.
    DumpProfile(SimpleDoctorArgs),
    /// EU-5b — fetch and verify the pinned default embedder weights so the
    /// next `Engine::open` with `EmbedderChoice::Default` runs against a
    /// warm cache without touching the network.
    WarmCache(WarmCacheArgs),
    /// 0.7.2 PR-2b — re-derive and re-pin the corpus mean from the current
    /// vectors, re-quantizing every row in one transaction. Always allowed
    /// (exempt from the automatic-path 200k cap).
    RecomputeMean(SimpleDoctorArgs),
    /// Slice 34 (F4-READ / reserved-gap-34) — read back op-store
    /// (`operational_mutations`) rows for one `append_only_log` collection
    /// over the existing `Engine::read_mutations` seam. A read-only operator
    /// diagnostic over the mutation log (the `dump-*` family, per
    /// `ADR-0.6.0-cli-scope`), NOT the rejected `search`/`get`/`list`
    /// application query surface. CLI-only; no SDK parity.
    DumpMutations(DumpMutationsArgs),
    /// 0.8.20 Slice 5d (R-20-E8) — read-only per-`source_id` census over the
    /// canonical tables. Reports which provenance buckets exist and, load-
    /// bearingly, how many rows are reachable by NO erasure verb (neither a
    /// `source_id` for `erase_source` nor a `logical_id` for `purge`). A
    /// non-zero un-erasable count exits `DOCTOR_FOUND_ISSUES` (65).
    /// CLI-only; no SDK parity.
    OrphanProvenance(SimpleDoctorArgs),
    /// Read-only lineage readout of `_fathomdb_schema_migrations` (`SM-REQ-08`).
    MigrationHistory(SimpleDoctorArgs),
    /// Read-only verification of a hot backup or safe-export snapshot (`PR-03`A).
    VerifyExport(VerifyExportArgs),
    /// Bounded offline incremental freelist compaction + passive WAL checkpoint (`PR-05`).
    Compact(CompactArgs),
}

/// Argument set for the database-free `doctor gpu` diagnostic.
#[derive(Debug, Args)]
pub struct GpuDoctorArgs {
    /// Emit the normative machine-readable diagnostic object.
    #[arg(long)]
    pub json: bool,
}

/// Argument set for the database-free doctor verbs that build a CUDA device
/// (`gpu`, `reranker-gpu`, `cuda-allocator`): `--json` and the GPU memory
/// pool settings for this process.
#[derive(Debug, Args)]
pub struct DeviceDoctorArgs {
    /// Emit the normative machine-readable diagnostic object.
    #[arg(long)]
    pub json: bool,
    #[command(flatten)]
    pub pool: CudaPoolArg,
}

/// The GPU memory pool settings for this process, as an SDK open takes them
/// (0.8.28 Slice 31 § 15). Each flag wins over its `FATHOMDB_POOL_*`
/// environment variable.
#[derive(Clone, Copy, Debug, Default, Args)]
pub struct CudaPoolArg {
    /// GPU memory pool mode (`auto`, `on`, `off`); overrides FATHOMDB_POOL_MODE.
    #[arg(long, value_name = "auto|on|off", value_parser = parse_cuda_pool)]
    pub cuda_pool: Option<fathomdb_embedder::PoolMode>,
    /// GPU memory pool cap: bytes, `<n>G` or `<n>M`, at least 32 MiB;
    /// overrides FATHOMDB_POOL_MAXSIZE.
    #[arg(long, value_name = "bytes|<n>G|<n>M", value_parser = parse_cuda_pool_max_size)]
    pub cuda_pool_max_size: Option<u64>,
    /// GPU memory pool release threshold (`0`, `max`); overrides
    /// FATHOMDB_POOL_RELEASE_THRESHOLD.
    #[arg(long, value_name = "0|max", value_parser = parse_cuda_pool_release_threshold)]
    pub cuda_pool_release_threshold: Option<fathomdb_embedder::ReleaseThreshold>,
}

impl CudaPoolArg {
    /// Fixes this process's pool configuration before any CUDA device build.
    pub(crate) fn claim(self) -> Result<(), String> {
        fathomdb_embedder::claim_pool_config(&fathomdb_embedder::CudaPoolRequest {
            mode: self.cuda_pool,
            max_size: self.cuda_pool_max_size,
            release_threshold: self.cuda_pool_release_threshold,
        })
        .map_err(|conflict| conflict.to_string())
    }
}

pub(crate) fn parse_cuda_pool(raw: &str) -> Result<fathomdb_embedder::PoolMode, String> {
    raw.parse().map_err(|error: fathomdb_embedder::UnknownPoolMode| error.to_string())
}

pub(crate) fn parse_cuda_pool_max_size(raw: &str) -> Result<u64, String> {
    let bytes = fathomdb_embedder::parse_pool_max_size_bytes(raw)
        .ok_or_else(|| format!("expected a byte count, <n>G or <n>M; got {raw:?}"))?;
    if bytes < fathomdb_embedder::CUDA_POOL_MAX_SIZE_MIN {
        return Err(format!(
            "must be at least {} bytes (32 MiB); got {bytes}",
            fathomdb_embedder::CUDA_POOL_MAX_SIZE_MIN
        ));
    }
    Ok(bytes)
}

pub(crate) fn parse_cuda_pool_release_threshold(
    raw: &str,
) -> Result<fathomdb_embedder::ReleaseThreshold, String> {
    match raw {
        "0" => Ok(fathomdb_embedder::ReleaseThreshold::Zero),
        "max" => Ok(fathomdb_embedder::ReleaseThreshold::Max),
        other => Err(format!("expected 0 or max; got {other:?}")),
    }
}

/// Argument set for the database-free `doctor platform` diagnostic.
#[derive(Debug, Args)]
pub struct PlatformDoctorArgs {
    /// Emit the normative machine-readable platform record.
    #[arg(long)]
    pub json: bool,
}

/// EU-5b — `fathomdb doctor warm-cache` argument set.
#[derive(Debug, Args)]
pub struct WarmCacheArgs {
    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

/// Shared args for doctor verbs whose only options are `--json` and a
/// required `<db_path>` positional. `cli.md` § Output posture: `--json` is
/// the normative machine-readable contract on every verb.
#[derive(Debug, Args)]
pub struct SimpleDoctorArgs {
    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the database file to inspect.
    pub db_path: PathBuf,
}

/// Default `--limit` page size for `doctor dump-mutations` when the operator
/// omits it. A sane page that bounds output; the engine still clamps the
/// effective SQL `LIMIT` to `READ_COLLECTION_MAX_LIMIT` (~1M), so no read is
/// ever unbounded. See `dev/design/slice-34-cli-op-store-readback-design.md`.
pub(crate) const DUMP_MUTATIONS_DEFAULT_LIMIT: usize = 1000;

/// CLI-side mirror of the engine's `read_collection`/`read_mutations` page cap
/// (`READ_COLLECTION_MAX_LIMIT`, ~1M — private to `fathomdb-engine`). The CLI
/// clamps `--limit` to the SAME value via [`effective_dump_limit`] so the
/// `next_after_id` "full page ⇒ maybe more" decision compares `rows.len()`
/// against the EFFECTIVE limit the engine actually honors. Without this mirror,
/// a `--limit` above the engine cap would make a full capped page
/// (`rows.len() == cap < requested`) look exhausted → `next_after_id: null` →
/// pagination would silently stop while rows remain. Keep in lockstep with
/// `fathomdb-engine`'s `READ_COLLECTION_MAX_LIMIT`.
pub(crate) const DUMP_MUTATIONS_MAX_LIMIT: usize = 1_000_000;

/// Resolve the effective `doctor dump-mutations` page limit: the operator's
/// `--limit` (or the default when omitted), clamped to the engine page cap
/// [`DUMP_MUTATIONS_MAX_LIMIT`]. Pure + total so the clamp is unit-pinned
/// without seeding a >1M-row log (`tests/parser.rs`).
#[must_use]
pub fn effective_dump_limit(requested: Option<usize>) -> usize {
    requested.unwrap_or(DUMP_MUTATIONS_DEFAULT_LIMIT).min(DUMP_MUTATIONS_MAX_LIMIT)
}

/// Slice 34 — argument set for `doctor dump-mutations <collection>
/// [--after-id <n>] [--limit <n>] [--json] <db_path>`. A read-only operator
/// diagnostic that pages the op-store mutation log over the existing
/// `Engine::read_mutations` seam.
#[derive(Debug, Args)]
pub struct DumpMutationsArgs {
    /// The `append_only_log` collection whose appended rows to read back.
    pub collection: String,

    /// Exclusive cursor: return only rows with `id` strictly greater than this
    /// value. A negative value is normalized to the start of the log; a value
    /// past the last id yields an empty page.
    #[arg(long = "after-id")]
    pub after_id: Option<i64>,

    /// Maximum rows in this page (default 1000). The engine clamps the
    /// effective SQL `LIMIT` to the ~1M cap, so the read is never unbounded.
    #[arg(long)]
    pub limit: Option<usize>,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the database file to inspect.
    pub db_path: PathBuf,
}

/// Per-verb argument set for `doctor check-integrity`.
#[derive(Debug, Args)]
pub struct CheckIntegrityArgs {
    /// Run the full per-page integrity sweep (`PRAGMA integrity_check`).
    #[arg(long)]
    pub full: bool,

    /// Format human output.
    #[arg(long)]
    pub pretty: bool,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the database file to inspect.
    pub db_path: PathBuf,
}

/// Per-verb argument set for `doctor verify-export <PATH> [--json]`.
#[derive(Debug, Args)]
pub struct VerifyExportArgs {
    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the exported snapshot file to verify.
    pub export_path: PathBuf,
}

/// Per-verb argument set for `doctor compact [--max-pages N] [--json] <DB>`.
#[derive(Debug, Args)]
pub struct CompactArgs {
    /// Maximum freelist pages to reclaim via `PRAGMA incremental_vacuum(N)`.
    #[arg(long = "max-pages", default_value_t = 4096)]
    pub max_pages: u32,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the quiescent database file to compact.
    pub db_path: PathBuf,
}

/// Per-verb arguments for `doctor data-plane-integrity`.
#[derive(Debug, Args)]
pub struct DataPlaneIntegrityArgs {
    /// Check to run; repeat to select more than one. Omission selects all.
    #[arg(long = "check")]
    pub checks: Vec<String>,

    /// Aggregate authority-row classification ceiling (default 10000).
    #[arg(long = "max-work")]
    pub max_work_units: Option<u32>,

    /// Maximum content-free findings returned.
    #[arg(long = "max-findings", default_value_t = 100)]
    pub max_findings: u32,

    /// Opaque continuation token returned by a previous bounded step.
    #[arg(long = "resume", value_name = "CURSOR")]
    pub resume: Option<String>,

    /// Run an offline full-store streaming audit with no 10k work-unit cap.
    #[arg(long = "unbounded", conflicts_with_all = ["resume", "max_work_units"])]
    pub unbounded: bool,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the database file to inspect.
    pub db_path: PathBuf,
}

/// Per-verb argument set for `doctor safe-export`.
#[derive(Debug, Args)]
pub struct SafeExportArgs {
    /// Destination path for the exported artifact.
    pub out: PathBuf,

    /// Optional manifest sidecar describing the exported artifact.
    #[arg(long)]
    pub manifest: Option<PathBuf>,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the database file to export.
    pub db_path: PathBuf,
}

/// Per-verb argument set for `doctor verify-embedder`. `cli.md`
/// (amended 2026-05-15) locks the invocation as
/// `verify-embedder --identity <s> --dimension <n> <db_path>`.
#[derive(Debug, Args)]
pub struct VerifyEmbedderArgs {
    /// Stored-embedder identity string the operator expects (typically
    /// `<name>:<revision>`).
    #[arg(long)]
    pub identity: String,

    /// Stored-embedder dimension the operator expects.
    #[arg(long)]
    pub dimension: u32,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the database file to inspect.
    pub db_path: PathBuf,
}

/// Per-verb argument set for `doctor trace`.
#[derive(Debug, Args)]
pub struct TraceArgs {
    /// Source reference to trace.
    #[arg(long = "source-ref")]
    pub source_ref: String,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,

    /// Path to the database file to inspect.
    pub db_path: PathBuf,
}
