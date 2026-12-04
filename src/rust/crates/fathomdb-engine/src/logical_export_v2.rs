//! Streaming Schema-40 logical export & import (`fathomdb.logical-export/v2`, `PR-01`).
//!
//! Gated behind `#[cfg(any(test, feature = "test-hooks", feature = "operator", feature = "logical-export-v2"))]`
//! in `fathomdb-engine` and `#[cfg(feature = "operator")]` on the `fathomdb` facade.
//! Supports both flat directory containers and zero-dependency streaming POSIX USTAR
//! `.tar` archives with bounded streaming working memory (`<= 16 MiB` RSS overhead).

#![allow(clippy::result_large_err)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Formatter};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fathomdb_embedder_api::EmbedderIdentity;
use fathomdb_schema::{BUILTIN_NON_VISIBILITY_TRIGGERS, MIGRATIONS, SCHEMA_VERSION};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::connection_runtime::register_sqlite_vec_extension;
use crate::dependency::load_dependency_generation;
use crate::dependency_closure;
use crate::erasure::ERASURE_PENDING_REDACTION_COLLECTION;
use crate::erasure_maintenance;
use crate::errors::EngineOpenError;
use crate::export_manifest::audit_schema_39_sqlite_master;
use crate::index_projector::{project_canonical_edge_row, project_canonical_node_row};
use crate::logical_export::{
    ActuationReceiptExportRowV1, ActuationReceiptSourceRefExportRowV1, ArtifactRevisionExportRowV1,
    CanonicalEdgeExportRowV1, CanonicalNodeExportRowV1, CommitTimestampExportRowV1,
    DependencyClosureExportRowV1, OperationalCollectionExportRowV1, OperationalMutationExportRowV1,
    OperationalStateExportRowV1, ProjectionRegistryExportRowV1, SourceDependencyExportRowV1,
    SourceLinkExportRowV1, SourceVersionExportRowV1, VectorKindExportRowV1,
    LOGICAL_EXPORT_MAX_VECTOR_DIM,
};
use crate::mean::{
    identity_requires_mean_centering, subtract_mean, MeanAccumulator, MEAN_VEC_PIN_THRESHOLD,
};
use crate::open::{
    acquire_lock_without_metadata_mutation, canonical_database_path, classify_wal_sidecar,
    default_embedder_identity, lock_path, open_regular_file_nofollow, read_only_sqlite_uri,
    sqlite_uri, PendingDatabaseLock, ShmSnapshot, WalSidecarHeader,
};
use crate::physical_erasure;
use crate::projection_commit::{
    advance_projection_cursor, record_projection_terminal, store_projection_cursor,
    ProjectionTerminalOwnerKind,
};
use crate::projection_generation;
use crate::projection_registry::{
    load_projection_registry, vector_attr_insert_fragments, ProjectionPass,
};
use crate::projection_worker::connection_has_pending_projection_work;
use crate::properties::decode_properties_row_col;
use crate::temporal::current_epoch_seconds;
use crate::vector_spans;
use crate::vector_storage::{
    decode_vector_blob, encode_vector_blob, ensure_vector_partition, reconcile_vector_attr_columns,
    resolve_source_type_on, vector_eligibility_and_scope_for_cursor, vector_partition_dimension,
    DEFAULT_VECTOR_PARTITION, DEFAULT_VECTOR_PROFILE,
};
use crate::{PropertyMap, RowKind};

/// Canonical format discriminator for streaming `fathomdb.logical-export/v2` containers.
pub const LOGICAL_EXPORT_FORMAT_V2: &str = "fathomdb.logical-export/v2";

const STREAM_BUF_BYTES: usize = 64 * 1024;
const MAX_MANIFEST_BYTES: usize = 1024 * 1024; // 1 MiB
const MAX_NDJSON_LINE_BYTES: usize = 16 * 1024 * 1024; // 16 MiB
const USTAR_BLOCK_SIZE: usize = 512;
const USTAR_MAX_MEMBER_SIZE: u64 = 0o777_7777_7777; // 8 GiB - 1
const EXPECTED_EMBED_PROBE_COUNT: usize = 45;

const MANIFEST_FILE: &str = "manifest.json";
const FILE_CANONICAL_NODES: &str = "canonical_nodes.ndjson";
const FILE_CANONICAL_EDGES: &str = "canonical_edges.ndjson";
const FILE_OPERATIONAL_COLLECTIONS: &str = "operational_collections.ndjson";
const FILE_OPERATIONAL_MUTATIONS: &str = "operational_mutations.ndjson";
const FILE_OPERATIONAL_STATE: &str = "operational_state.ndjson";
const FILE_ARTIFACT_REVISIONS: &str = "artifact_revisions.ndjson";
const FILE_SOURCE_VERSIONS: &str = "source_versions.ndjson";
const FILE_SOURCE_LINKS: &str = "source_links.ndjson";
const FILE_SOURCE_DEPENDENCIES: &str = "source_dependencies.ndjson";
const FILE_PROJECTION_REGISTRY: &str = "projection_registry.ndjson";
const FILE_VECTOR_KINDS: &str = "vector_kinds.ndjson";
const FILE_COMMIT_TIMESTAMPS: &str = "commit_timestamps.ndjson";
const FILE_NON_CANONICAL_TERMINAL_CURSORS: &str = "non_canonical_terminal_cursors.ndjson";
const FILE_DEPENDENCY_CLOSURES: &str = "dependency_closures.ndjson";
const FILE_ACTUATION_RECEIPTS: &str = "actuation_receipts.ndjson";
const FILE_ACTUATION_RECEIPT_SOURCE_REFS: &str = "actuation_receipt_source_refs.ndjson";
const FILE_VECTORS_BIN: &str = "vectors.f32.bin";
const FILE_VECTOR_ROWS: &str = "vector_rows.ndjson";
const FILE_VECTOR_SPANS: &str = "vector_spans.ndjson";
const FILE_EMBED_PROBE: &str = "embed_probe.ndjson";

/// Container format selected for `fathomdb export` / `fathomdb import`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LogicalExportContainerKind {
    /// Flat directory of NDJSON/binary files plus `manifest.json`.
    Dir,
    /// Streaming POSIX USTAR `.tar` archive with `manifest.json` first.
    Tar,
}

impl LogicalExportContainerKind {
    /// Stable lowercase wire string (`"dir"` or `"tar"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dir => "dir",
            Self::Tar => "tar",
        }
    }
}

/// Target SQLite `PRAGMA auto_vacuum` mode for `fathomdb import`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ImportAutoVacuum {
    /// `PRAGMA auto_vacuum = INCREMENTAL` (`2`, default).
    #[default]
    Incremental,
    /// `PRAGMA auto_vacuum = NONE` (`0`).
    None,
}

impl ImportAutoVacuum {
    /// Stable lowercase wire string (`"incremental"` or `"none"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Incremental => "incremental",
            Self::None => "none",
        }
    }

    const fn pragma_value(self) -> &'static str {
        match self {
            Self::Incremental => "INCREMENTAL",
            Self::None => "NONE",
        }
    }
}

/// Machine-readable error classification for streaming `logical-export/v2`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LogicalExportV2ErrorCode {
    /// Database `.lock` is held or `wal_checkpoint(TRUNCATE)` reported `busy != 0` (exit 71).
    LockHeld,
    /// Active or queued physical erasure obligations block export (exit 70).
    PendingErasure,
    /// Source DB or archive schema version does not match current `SCHEMA_VERSION` (exit 70).
    UnsupportedSchemaVersion,
    /// Source/target DB is corrupt, missing, non-empty `-journal`, bad `-wal`, or symlink `.lock` (exit 70).
    DatabaseInvalid,
    /// Export `--out` or import `<NEW_DB_PATH>` (or sidecar/staging path) already exists (exit 66).
    TargetExists,
    /// Output or import path collides with source DB/parent/sidecars or archive directory (exit 66).
    PathCollision,
    /// Archive container, USTAR framing, `manifest.json`, NDJSON, or vector payload is malformed (exit 66).
    MalformedArchive,
    /// File SHA-256 or byte length does not match `manifest.json` (exit 66).
    ChecksumMismatch,
    /// Requested `--reuse-vectors` embedder identity mismatches archive or probe baseline (exit 66).
    EmbedderMismatch,
    /// Filesystem I/O error during container materialization or reading (exit 66).
    Io,
    /// SQLite storage error (exit 70).
    Storage,
}

impl LogicalExportV2ErrorCode {
    /// Stable uppercase diagnostic error code string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LockHeld => "E_LOGICAL_EXPORT_LOCK_HELD",
            Self::PendingErasure => "E_LOGICAL_EXPORT_PENDING_ERASURE",
            Self::UnsupportedSchemaVersion => "E_LOGICAL_EXPORT_UNSUPPORTED_SCHEMA",
            Self::DatabaseInvalid => "E_LOGICAL_EXPORT_DATABASE_INVALID",
            Self::TargetExists => "E_LOGICAL_EXPORT_TARGET_EXISTS",
            Self::PathCollision => "E_LOGICAL_EXPORT_PATH_COLLISION",
            Self::MalformedArchive => "E_LOGICAL_EXPORT_MALFORMED_ARCHIVE",
            Self::ChecksumMismatch => "E_LOGICAL_EXPORT_CHECKSUM_MISMATCH",
            Self::EmbedderMismatch => "E_LOGICAL_EXPORT_EMBEDDER_MISMATCH",
            Self::Io => "E_LOGICAL_EXPORT_IO",
            Self::Storage => "E_LOGICAL_EXPORT_STORAGE",
        }
    }
}

/// Typed refusal returned by [`export_logical_archive_v2`] and [`import_logical_archive_v2`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LogicalExportV2Error {
    pub code: LogicalExportV2ErrorCode,
    pub message: String,
}

impl LogicalExportV2Error {
    fn new(code: LogicalExportV2ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    fn io(context: &str, err: impl Display) -> Self {
        Self::new(LogicalExportV2ErrorCode::Io, format!("{context}: {err}"))
    }

    fn storage(context: &str, err: impl Display) -> Self {
        Self::new(LogicalExportV2ErrorCode::Storage, format!("{context}: {err}"))
    }

    fn import_sqlite(context: &str, err: rusqlite::Error) -> Self {
        let is_data_error = matches!(
            err.sqlite_error_code(),
            Some(
                rusqlite::ErrorCode::ConstraintViolation
                    | rusqlite::ErrorCode::TypeMismatch
                    | rusqlite::ErrorCode::ApiMisuse
            )
        ) || matches!(
            err,
            rusqlite::Error::InvalidColumnType(..) | rusqlite::Error::FromSqlConversionFailure(..)
        );
        let code = if is_data_error {
            LogicalExportV2ErrorCode::MalformedArchive
        } else {
            LogicalExportV2ErrorCode::Storage
        };
        Self::new(code, format!("{context}: {err}"))
    }
}

impl Display for LogicalExportV2Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for LogicalExportV2Error {}

/// Options controlling [`export_logical_archive_v2`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LogicalExportV2Options {
    /// Include uncentered `vectors.f32.bin`, `vector_rows.ndjson`, `vector_spans.ndjson`, and `embed_probe.ndjson`.
    pub include_vectors: bool,
    /// Include `_fathomdb_actuation_receipts` and `_fathomdb_actuation_receipt_source_refs`.
    pub include_audit: bool,
}

/// Options controlling [`import_logical_archive_v2`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LogicalImportV2Options {
    /// Reuse exported uncentered f32 vectors (requires `manifest.include_vectors == true`).
    pub reuse_vectors: bool,
    /// Target `PRAGMA auto_vacuum` mode (`Incremental` by default).
    pub auto_vacuum: ImportAutoVacuum,
    /// Optional embedder identity expected when `reuse_vectors == true`.
    pub expected_embedder: Option<EmbedderIdentity>,
}

/// Report emitted by [`export_logical_archive_v2`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LogicalExportV2Report {
    pub db_path: PathBuf,
    pub out_path: PathBuf,
    pub container_kind: LogicalExportContainerKind,
    pub format: String,
    pub source_schema_version: u32,
    pub include_vectors: bool,
    pub include_audit: bool,
    pub file_count: usize,
    pub total_bytes: u64,
    pub manifest_sha256: String,
}

/// Report emitted by [`import_logical_archive_v2`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LogicalImportV2Report {
    pub in_path: PathBuf,
    pub db_path: PathBuf,
    pub container_kind: LogicalExportContainerKind,
    pub format: String,
    pub target_schema_version: u32,
    pub auto_vacuum: ImportAutoVacuum,
    pub reused_vectors: bool,
    pub vector_count: u64,
    pub mean_vec_pinned: bool,
    pub projections_pending: bool,
    pub manifest_sha256: String,
}

/// Embedder identity serialized inside `manifest.json` (never includes `mean_vec`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestEmbedderIdentityV2 {
    pub profile: String,
    pub name: String,
    pub revision: String,
    pub dimension: u32,
}

/// One declared file entry in `manifest.json`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestFileEntryV2 {
    pub path: String,
    pub sha256: String,
    pub byte_len: u64,
    pub row_count: u64,
}

/// Top-level `manifest.json` schema for `fathomdb.logical-export/v2`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestV2 {
    pub format: String,
    pub source_schema_version: u32,
    pub fathomdb_version: String,
    pub embedder_identity: Option<ManifestEmbedderIdentityV2>,
    pub vector_dimension: Option<u32>,
    pub physical_erasure_policy: String,
    pub dependency_generation: u64,
    pub max_closure_sequence: u64,
    pub include_vectors: bool,
    pub include_audit: bool,
    pub files: Vec<ManifestFileEntryV2>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NonCanonicalTerminalCursorRowV2 {
    write_cursor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VectorRowExportV2 {
    rowid: i64,
    kind: String,
    write_cursor: u64,
    created_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VectorSpanExportV2 {
    vector_rowid: i64,
    write_cursor: u64,
    window_number: i64,
    byte_start: i64,
    byte_end: Option<i64>,
    body_length: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmbedProbeExportRowV2 {
    probe_ordinal: i64,
    probe_text: String,
    reference_vec: Vec<f32>,
    embedder_name: String,
    embedder_revision: String,
    dim: u32,
}

/// Decode and strictly validate a `manifest.json` byte slice (`<= 1 MiB`).
pub fn decode_manifest_v2(bytes: &[u8]) -> Result<ManifestV2, LogicalExportV2Error> {
    if bytes.is_empty() || bytes.len() > MAX_MANIFEST_BYTES {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("manifest.json byte length {} is outside valid bounds", bytes.len()),
        ));
    }
    let text = std::str::from_utf8(bytes).map_err(|err| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("manifest.json is not valid UTF-8: {err}"),
        )
    })?;
    let manifest: ManifestV2 = serde_json::from_str(text).map_err(|err| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("manifest.json JSON decode failed: {err}"),
        )
    })?;
    validate_manifest_v2(&manifest)?;
    Ok(manifest)
}

/// Verify an in-memory USTAR `.tar` archive payload (used by property tests and fuzz targets).
pub fn verify_ustar_archive_bytes(bytes: &[u8]) -> Result<ManifestV2, LogicalExportV2Error> {
    let mut cursor = io::Cursor::new(bytes);
    let (manifest, _manifest_sha, _offsets) = verify_ustar_pass1(&mut cursor)?;
    Ok(manifest)
}

fn validate_manifest_v2(m: &ManifestV2) -> Result<(), LogicalExportV2Error> {
    if m.format != LOGICAL_EXPORT_FORMAT_V2 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("expected format '{}', found '{}'", LOGICAL_EXPORT_FORMAT_V2, m.format),
        ));
    }
    if m.source_schema_version != SCHEMA_VERSION {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::UnsupportedSchemaVersion,
            format!(
                "expected source_schema_version {SCHEMA_VERSION}, found {}",
                m.source_schema_version
            ),
        ));
    }
    if m.fathomdb_version.is_empty() {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "manifest fathomdb_version must not be empty",
        ));
    }
    if !matches!(m.physical_erasure_policy.as_str(), "autonomous" | "explicit_maintenance") {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("invalid physical_erasure_policy '{}'", m.physical_erasure_policy),
        ));
    }
    if m.dependency_generation > i64::MAX as u64 || m.max_closure_sequence > i64::MAX as u64 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "dependency_generation or max_closure_sequence exceeds i64::MAX",
        ));
    }
    if !m.include_vectors && m.vector_dimension.is_some() {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "vector_dimension must be null when include_vectors is false",
        ));
    }
    if let Some(dim) = m.vector_dimension {
        if dim == 0 || dim > LOGICAL_EXPORT_MAX_VECTOR_DIM {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("vector_dimension {dim} is outside 1..={LOGICAL_EXPORT_MAX_VECTOR_DIM}"),
            ));
        }
    }
    if let Some(id) = &m.embedder_identity {
        if id.profile != DEFAULT_VECTOR_PROFILE
            || id.name.is_empty()
            || id.revision.is_empty()
            || id.dimension == 0
            || id.dimension > LOGICAL_EXPORT_MAX_VECTOR_DIM
        {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                "invalid manifest embedder_identity",
            ));
        }
        if let Some(dim) = m.vector_dimension {
            if dim != id.dimension {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    format!(
                        "manifest vector_dimension ({dim}) does not match embedder_identity.dimension ({})",
                        id.dimension
                    ),
                ));
            }
        }
    }

    let mut seen = BTreeSet::new();
    for entry in &m.files {
        validate_flat_archive_filename(&entry.path)?;
        if entry.path == MANIFEST_FILE {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                "manifest.json must not be listed inside manifest.files",
            ));
        }
        if !seen.insert(entry.path.as_str()) {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("duplicate file '{}' in manifest.files", entry.path),
            ));
        }
        if !is_lower_hex_64(&entry.sha256) {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("invalid sha256 for '{}' in manifest.files", entry.path),
            ));
        }
    }
    Ok(())
}

fn expected_archive_files(include_audit: bool, include_vectors: bool) -> Vec<&'static str> {
    let mut files = vec![
        FILE_CANONICAL_NODES,
        FILE_CANONICAL_EDGES,
        FILE_OPERATIONAL_COLLECTIONS,
        FILE_OPERATIONAL_MUTATIONS,
        FILE_OPERATIONAL_STATE,
        FILE_ARTIFACT_REVISIONS,
        FILE_SOURCE_VERSIONS,
        FILE_SOURCE_LINKS,
        FILE_SOURCE_DEPENDENCIES,
        FILE_PROJECTION_REGISTRY,
        FILE_VECTOR_KINDS,
        FILE_COMMIT_TIMESTAMPS,
        FILE_NON_CANONICAL_TERMINAL_CURSORS,
        FILE_DEPENDENCY_CLOSURES,
    ];
    if include_audit {
        files.push(FILE_ACTUATION_RECEIPTS);
        files.push(FILE_ACTUATION_RECEIPT_SOURCE_REFS);
    }
    if include_vectors {
        files.push(FILE_VECTORS_BIN);
        files.push(FILE_VECTOR_ROWS);
        files.push(FILE_VECTOR_SPANS);
        files.push(FILE_EMBED_PROBE);
    }
    files
}

fn validate_expected_file_set(m: &ManifestV2) -> Result<(), LogicalExportV2Error> {
    let expected: BTreeSet<&str> =
        expected_archive_files(m.include_audit, m.include_vectors).into_iter().collect();
    let actual: BTreeSet<&str> = m.files.iter().map(|f| f.path.as_str()).collect();
    if actual != expected {
        let missing: Vec<&str> = expected.difference(&actual).copied().collect();
        let extra: Vec<&str> = actual.difference(&expected).copied().collect();
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("manifest file set mismatch (missing={missing:?}, extra={extra:?})"),
        ));
    }
    if m.include_vectors {
        let vec_bin = m.files.iter().find(|f| f.path == FILE_VECTORS_BIN).expect("checked");
        let vec_rows = m.files.iter().find(|f| f.path == FILE_VECTOR_ROWS).expect("checked");
        let vec_spans = m.files.iter().find(|f| f.path == FILE_VECTOR_SPANS).expect("checked");
        let embed_probe = m.files.iter().find(|f| f.path == FILE_EMBED_PROBE).expect("checked");
        if embed_probe.row_count != 0 && embed_probe.row_count != EXPECTED_EMBED_PROBE_COUNT as u64
        {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!(
                    "embed_probe.ndjson row_count must be 0 or {EXPECTED_EMBED_PROBE_COUNT}, found {}",
                    embed_probe.row_count
                ),
            ));
        }
        if vec_bin.row_count != vec_rows.row_count || vec_bin.row_count != vec_spans.row_count {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!(
                    "vector file row_count mismatch (bin={}, rows={}, spans={})",
                    vec_bin.row_count, vec_rows.row_count, vec_spans.row_count
                ),
            ));
        }
        if vec_bin.row_count > 0 {
            let Some(dim) = m.vector_dimension else {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    "vector_dimension is required when include_vectors && vector_count > 0",
                ));
            };
            if m.embedder_identity.is_none() {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    "embedder_identity is required when include_vectors && vector_count > 0",
                ));
            }
            let expected_bytes =
                vec_bin.row_count.checked_mul(u64::from(dim)).and_then(|n| n.checked_mul(4));
            if expected_bytes != Some(vec_bin.byte_len) {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    format!(
                        "vectors.f32.bin byte_len {} != expected {:?}",
                        vec_bin.byte_len, expected_bytes
                    ),
                ));
            }
        } else if vec_bin.byte_len != 0 {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("vectors.f32.bin has row_count 0 but byte_len {}", vec_bin.byte_len),
            ));
        }
    }
    Ok(())
}

fn validate_flat_archive_filename(name: &str) -> Result<(), LogicalExportV2Error> {
    if name.is_empty()
        || name.len() > 100
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || !name.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("invalid archive entry filename {name:?}"),
        ));
    }
    Ok(())
}

fn is_lower_hex_64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

fn normalized_parent(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."))
}

fn normalize_nonexistent_target_path(
    path: &Path,
) -> Result<(PathBuf, PathBuf), LogicalExportV2Error> {
    let file_name = path.file_name().ok_or_else(|| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::PathCollision,
            format!("target path '{}' has no filename component", path.display()),
        )
    })?;
    let parent = normalized_parent(path);
    let canon_parent = fs::canonicalize(parent).map_err(|err| {
        LogicalExportV2Error::io(
            &format!("canonicalize parent directory '{}'", parent.display()),
            err,
        )
    })?;
    Ok((canon_parent.join(file_name), canon_parent))
}

fn sync_dir_best_effort(dir: &Path) -> Result<(), LogicalExportV2Error> {
    #[cfg(unix)]
    {
        let f = File::open(dir).map_err(|err| {
            LogicalExportV2Error::io(&format!("open dir '{}'", dir.display()), err)
        })?;
        f.sync_all().map_err(|err| {
            LogicalExportV2Error::io(&format!("fsync dir '{}'", dir.display()), err)
        })?;
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

fn immutable_uri(path: &Path) -> String {
    sqlite_uri(path, "immutable=1")
}

// ── Export lock guard (supports read-only directory fallback when !wal_nonempty) ──

fn is_readonly_or_permission_err(err: &io::Error) -> bool {
    if err.kind() == io::ErrorKind::PermissionDenied
        || err.kind() == io::ErrorKind::ReadOnlyFilesystem
    {
        return true;
    }
    #[cfg(unix)]
    {
        if matches!(err.raw_os_error(), Some(libc::EACCES | libc::EROFS | libc::EPERM)) {
            return true;
        }
    }
    false
}

enum ExportLockGuard {
    Writable(PendingDatabaseLock),
    ReadOnlyShared(Option<File>),
}

impl ExportLockGuard {
    fn is_read_only(&self) -> bool {
        matches!(self, Self::ReadOnlyShared(_))
    }

    fn release(self) {
        match self {
            Self::Writable(pending) => pending.cleanup_if_created(),
            Self::ReadOnlyShared(file) => drop(file),
        }
    }
}

/// Acquire the export lock BEFORE inspecting `-wal`/`-journal` so sidecar state
/// cannot race with a concurrent writer. Only falls back to read-only lock mode
/// when writable `.lock` creation/open genuinely fails with `PermissionDenied` or
/// `ReadOnlyFilesystem` (`EACCES`/`EROFS`).
fn acquire_export_lock(canonical_db: &Path) -> Result<ExportLockGuard, LogicalExportV2Error> {
    let lock_file_path = lock_path(canonical_db);
    // Reject symlinked or non-regular `.lock` upfront without following.
    match fs::symlink_metadata(&lock_file_path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    format!(
                        "database lock path '{}' is a symlink or non-regular file",
                        lock_file_path.display()
                    ),
                ));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!("cannot stat database lock path '{}': {err}", lock_file_path.display()),
            ));
        }
    }

    // First try standard writable non-mutating exclusive lock.
    match acquire_lock_without_metadata_mutation(canonical_db) {
        Ok(pending) => return Ok(ExportLockGuard::Writable(pending)),
        Err(EngineOpenError::DatabaseLocked { holder_pid }) => {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::LockHeld,
                format!("database lock is held by another process (holder_pid={holder_pid:?})"),
            ));
        }
        Err(_) => {}
    }

    // Only permit read-only fallback when the OS genuinely denies write access
    // (`PermissionDenied` / `ReadOnlyFilesystem`).
    let write_probe_err = match open_regular_file_nofollow(&lock_file_path, true, false) {
        Ok(_) => {
            // Writable open succeeded now (e.g., transient race): retry exclusive lock once.
            return match acquire_lock_without_metadata_mutation(canonical_db) {
                Ok(pending) => Ok(ExportLockGuard::Writable(pending)),
                Err(EngineOpenError::DatabaseLocked { holder_pid }) => {
                    Err(LogicalExportV2Error::new(
                        LogicalExportV2ErrorCode::LockHeld,
                        format!("database lock is held (holder_pid={holder_pid:?})"),
                    ))
                }
                Err(err) => Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    format!("cannot acquire database lock: {err}"),
                )),
            };
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            match open_regular_file_nofollow(&lock_file_path, true, true) {
                Ok(f) => {
                    drop(f);
                    let _ = fs::remove_file(&lock_file_path);
                    // Writable directory after transient `.lock` disappearance: retry once.
                    return match acquire_lock_without_metadata_mutation(canonical_db) {
                        Ok(pending) => Ok(ExportLockGuard::Writable(pending)),
                        Err(EngineOpenError::DatabaseLocked { holder_pid }) => {
                            Err(LogicalExportV2Error::new(
                                LogicalExportV2ErrorCode::LockHeld,
                                format!("database lock is held (holder_pid={holder_pid:?})"),
                            ))
                        }
                        Err(err) => Err(LogicalExportV2Error::new(
                            LogicalExportV2ErrorCode::DatabaseInvalid,
                            format!("database lock creation raced in a writable directory: {err}"),
                        )),
                    };
                }
                Err(create_err) => create_err,
            }
        }
        Err(err) => err,
    };

    if !is_readonly_or_permission_err(&write_probe_err) {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("cannot acquire database lock: {write_probe_err}"),
        ));
    }

    // Confirmed read-only directory / read-only `.lock`: acquire shared flock if `.lock` exists,
    // or admit absent `.lock` under `immutable=1` (caller will still refuse if `-wal` is non-empty).
    match open_regular_file_nofollow(&lock_file_path, false, false) {
        Ok(file) => match file.try_lock_shared() {
            Ok(()) => Ok(ExportLockGuard::ReadOnlyShared(Some(file))),
            Err(fs::TryLockError::WouldBlock) => Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::LockHeld,
                "database lock is held by an active writer",
            )),
            Err(err) => Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!("could not acquire shared read-only lock: {err}"),
            )),
        },
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            Ok(ExportLockGuard::ReadOnlyShared(None))
        }
        Err(err) => Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("cannot open database lock file read-only: {err}"),
        )),
    }
}

// ── Streaming SHA-256 writer ────────────────────────────────────────────────

struct HashingBufWriter {
    inner: BufWriter<File>,
    hasher: Sha256,
    bytes_written: u64,
}

impl HashingBufWriter {
    fn create_new(path: &Path) -> Result<Self, LogicalExportV2Error> {
        let file = open_regular_file_nofollow(path, true, true).map_err(|err| {
            LogicalExportV2Error::io(&format!("create '{}'", path.display()), err)
        })?;
        Ok(Self {
            inner: BufWriter::with_capacity(STREAM_BUF_BYTES, file),
            hasher: Sha256::new(),
            bytes_written: 0,
        })
    }

    fn write_all_bytes(&mut self, bytes: &[u8]) -> Result<(), LogicalExportV2Error> {
        self.inner
            .write_all(bytes)
            .map_err(|err| LogicalExportV2Error::io("write archive stream", err))?;
        self.hasher.update(bytes);
        self.bytes_written = self.bytes_written.saturating_add(bytes.len() as u64);
        Ok(())
    }

    fn write_json_line<T: Serialize>(&mut self, row: &T) -> Result<(), LogicalExportV2Error> {
        let line = serde_json::to_vec(row).map_err(|err| {
            LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("serialize NDJSON row: {err}"),
            )
        })?;
        if line.len() + 1 > MAX_NDJSON_LINE_BYTES {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!(
                    "serialized NDJSON row length {} exceeds {MAX_NDJSON_LINE_BYTES}-byte limit",
                    line.len() + 1
                ),
            ));
        }
        self.write_all_bytes(&line)?;
        self.write_all_bytes(b"\n")
    }

    fn finish(mut self) -> Result<(String, u64), LogicalExportV2Error> {
        self.inner.flush().map_err(|err| LogicalExportV2Error::io("flush archive file", err))?;
        let file = self
            .inner
            .into_inner()
            .map_err(|err| LogicalExportV2Error::io("unwrap archive file", err.error()))?;
        file.sync_all().map_err(|err| LogicalExportV2Error::io("fsync archive file", err))?;
        Ok((hex_encode(self.hasher.finalize().as_slice()), self.bytes_written))
    }
}

// ── Zero-dependency POSIX USTAR `.tar` writer & reader ──────────────────────

fn build_ustar_header(
    name: &str,
    size: u64,
) -> Result<[u8; USTAR_BLOCK_SIZE], LogicalExportV2Error> {
    validate_flat_archive_filename(name)?;
    if size > USTAR_MAX_MEMBER_SIZE {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("USTAR member '{name}' size {size} exceeds 8 GiB - 1 limit"),
        ));
    }
    let mut hdr = [0u8; USTAR_BLOCK_SIZE];
    hdr[0..name.len()].copy_from_slice(name.as_bytes());
    // mode: 0000644\0
    hdr[100..108].copy_from_slice(b"0000644\0");
    // uid / gid: 0000000\0
    hdr[108..116].copy_from_slice(b"0000000\0");
    hdr[116..124].copy_from_slice(b"0000000\0");
    // size: 11 octal digits + NUL
    let size_octal = format!("{size:011o}\0");
    hdr[124..136].copy_from_slice(size_octal.as_bytes());
    // mtime: deterministic 0
    hdr[136..148].copy_from_slice(b"00000000000\0");
    // checksum placeholder: 8 spaces
    hdr[148..156].copy_from_slice(b"        ");
    // typeflag: regular file '0'
    hdr[156] = b'0';
    // magic: "ustar\0" + version "00"
    hdr[257..263].copy_from_slice(b"ustar\0");
    hdr[263..265].copy_from_slice(b"00");
    // prefix [345..500] remains all zeros

    let checksum: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
    let chk_octal = format!("{checksum:06o}\0 ");
    hdr[148..156].copy_from_slice(chk_octal.as_bytes());
    Ok(hdr)
}

fn write_ustar_member(
    out: &mut BufWriter<File>,
    name: &str,
    src_path: &Path,
    expected_len: u64,
) -> Result<(), LogicalExportV2Error> {
    let hdr = build_ustar_header(name, expected_len)?;
    out.write_all(&hdr).map_err(|err| LogicalExportV2Error::io("write tar header", err))?;

    let mut src = File::open(src_path).map_err(|err| {
        LogicalExportV2Error::io(&format!("open staged file '{}'", src_path.display()), err)
    })?;
    let mut buf = [0u8; STREAM_BUF_BYTES];
    let mut copied: u64 = 0;
    loop {
        let n =
            src.read(&mut buf).map_err(|err| LogicalExportV2Error::io("read staged file", err))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|err| LogicalExportV2Error::io("write tar body", err))?;
        copied = copied.saturating_add(n as u64);
    }
    if copied != expected_len {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::Io,
            format!("staged file '{name}' length changed ({copied} != {expected_len})"),
        ));
    }
    let rem = (expected_len % USTAR_BLOCK_SIZE as u64) as usize;
    if rem != 0 {
        let pad = USTAR_BLOCK_SIZE - rem;
        let zeros = [0u8; USTAR_BLOCK_SIZE];
        out.write_all(&zeros[..pad])
            .map_err(|err| LogicalExportV2Error::io("write tar padding", err))?;
    }
    Ok(())
}

fn parse_strict_ustar_octal(field: &[u8], label: &str) -> Result<u64, LogicalExportV2Error> {
    if field.is_empty() || (field[0] & 0x80) != 0 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("USTAR {label} uses unsupported binary/base-256 encoding"),
        ));
    }
    let end = field.iter().position(|&b| b == 0).ok_or_else(|| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("USTAR {label} missing NUL terminator"),
        )
    })?;
    // Allow trailing NUL or ASCII space after the first NUL (POSIX checksum is "000000\0 "),
    // but reject any non-NUL/non-space garbage bytes.
    if field[end + 1..].iter().any(|&b| b != 0 && b != b' ') {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("USTAR {label} contains trailing garbage after NUL terminator"),
        ));
    }
    let trimmed = std::str::from_utf8(&field[..end])
        .map_err(|_| {
            LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("USTAR {label} is not ASCII"),
            )
        })?
        .trim_matches(' ');
    if trimmed.is_empty() || !trimmed.bytes().all(|b| matches!(b, b'0'..=b'7')) {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("USTAR {label} contains invalid octal digits"),
        ));
    }
    u64::from_str_radix(trimmed, 8).map_err(|_| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("USTAR {label} octal overflow"),
        )
    })
}

fn parse_ustar_header(hdr: &[u8; USTAR_BLOCK_SIZE]) -> Result<(String, u64), LogicalExportV2Error> {
    // Verify POSIX USTAR magic ("ustar\0") and version ("00").
    if &hdr[257..263] != b"ustar\0" || &hdr[263..265] != b"00" {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "USTAR header missing required 'ustar\\0' magic or '00' version",
        ));
    }

    // Verify unsigned header checksum (bytes 148..156 treated as spaces).
    let expected_chk = parse_strict_ustar_octal(&hdr[148..156], "checksum")?;
    let mut computed: u64 = 0;
    for (idx, &b) in hdr.iter().enumerate() {
        computed += if (148..156).contains(&idx) { u64::from(b' ') } else { u64::from(b) };
    }
    if computed != expected_chk {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("USTAR header checksum mismatch (computed={computed}, header={expected_chk})"),
        ));
    }

    // Reject any non-NUL byte in the 155-byte USTAR prefix (bytes 345..500).
    if hdr[345..500].iter().any(|&b| b != 0) {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "USTAR non-empty prefix field is forbidden",
        ));
    }

    // Accept only regular-file typeflags ('0' or '\0').
    let typeflag = hdr[156];
    if typeflag != b'0' && typeflag != 0 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("USTAR unsupported non-regular typeflag 0x{typeflag:02x}"),
        ));
    }

    // Parse flat ASCII filename from name[0..100] and reject non-NUL trailing garbage.
    let name_end = hdr[0..100].iter().position(|&b| b == 0).unwrap_or(100);
    if hdr[name_end..100].iter().any(|&b| b != 0) {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "USTAR entry name contains non-NUL trailing bytes",
        ));
    }
    let name = std::str::from_utf8(&hdr[0..name_end])
        .map_err(|_| {
            LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                "USTAR entry name is not valid UTF-8",
            )
        })?
        .to_string();
    validate_flat_archive_filename(&name)?;

    // Validate all remaining POSIX USTAR octal header fields strictly.
    let _ = parse_strict_ustar_octal(&hdr[100..108], "mode")?;
    let _ = parse_strict_ustar_octal(&hdr[108..116], "uid")?;
    let _ = parse_strict_ustar_octal(&hdr[116..124], "gid")?;
    let size = parse_strict_ustar_octal(&hdr[124..136], "size")?;
    let _ = parse_strict_ustar_octal(&hdr[136..148], "mtime")?;
    if size > USTAR_MAX_MEMBER_SIZE {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("USTAR entry '{name}' size {size} exceeds USTAR limit"),
        ));
    }
    Ok((name, size))
}

fn read_exact_or_eof<R: Read>(
    reader: &mut R,
    buf: &mut [u8; USTAR_BLOCK_SIZE],
) -> Result<bool, LogicalExportV2Error> {
    let mut filled = 0;
    while filled < USTAR_BLOCK_SIZE {
        let n = reader
            .read(&mut buf[filled..])
            .map_err(|err| LogicalExportV2Error::io("read tar block", err))?;
        if n == 0 {
            if filled == 0 {
                return Ok(false);
            }
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                "truncated USTAR 512-byte block",
            ));
        }
        filled += n;
    }
    Ok(true)
}

type UstarEntryOffsets = BTreeMap<String, (u64, u64)>;

/// Pass 1 over a USTAR `.tar` stream: validates `manifest.json` FIRST, verifies SHA-256 + `byte_len`
/// of every declared entry, enforces 512-byte zero padding and >= 2 all-zero EOF blocks with zero
/// non-zero trailing bytes, and returns `(ManifestV2, manifest_sha256, entry_offsets)`.
fn verify_ustar_pass1<R: Read + Seek>(
    reader: &mut R,
) -> Result<(ManifestV2, String, UstarEntryOffsets), LogicalExportV2Error> {
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|err| LogicalExportV2Error::io("seek tar start", err))?;
    let mut offset: u64 = 0;
    let mut hdr = [0u8; USTAR_BLOCK_SIZE];

    // Entry 0 MUST be manifest.json.
    if !read_exact_or_eof(reader, &mut hdr)? || hdr.iter().all(|&b| b == 0) {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "USTAR archive is empty or missing manifest.json",
        ));
    }
    offset += USTAR_BLOCK_SIZE as u64;
    let (first_name, first_size) = parse_ustar_header(&hdr)?;
    if first_name != MANIFEST_FILE {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("first USTAR entry must be '{MANIFEST_FILE}', found '{first_name}'"),
        ));
    }
    if first_size == 0 || first_size > MAX_MANIFEST_BYTES as u64 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("manifest.json size {first_size} is outside valid bounds"),
        ));
    }
    let mut manifest_bytes = vec![0u8; first_size as usize];
    reader.read_exact(&mut manifest_bytes).map_err(|_| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "truncated manifest.json body in USTAR archive",
        )
    })?;
    offset += first_size;
    consume_ustar_padding(reader, first_size, &mut offset)?;

    let manifest_sha256 = hex_encode(Sha256::digest(&manifest_bytes).as_slice());
    let manifest = decode_manifest_v2(&manifest_bytes)?;
    validate_expected_file_set(&manifest)?;

    let declared: BTreeMap<&str, &ManifestFileEntryV2> =
        manifest.files.iter().map(|e| (e.path.as_str(), e)).collect();
    let mut offsets: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut buf = [0u8; STREAM_BUF_BYTES];
    let mut saw_eof_blocks = 0usize;

    loop {
        if !read_exact_or_eof(reader, &mut hdr)? {
            break;
        }
        offset += USTAR_BLOCK_SIZE as u64;
        if hdr.iter().all(|&b| b == 0) {
            saw_eof_blocks += 1;
            continue;
        }
        if saw_eof_blocks > 0 {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                "non-zero trailing data after USTAR EOF block",
            ));
        }

        let (name, size) = parse_ustar_header(&hdr)?;
        if name == MANIFEST_FILE || offsets.contains_key(&name) {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("duplicate USTAR entry '{name}'"),
            ));
        }
        let Some(entry_meta) = declared.get(name.as_str()) else {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("undeclared USTAR entry '{name}'"),
            ));
        };
        if size != entry_meta.byte_len {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::ChecksumMismatch,
                format!("USTAR entry '{name}' byte_len {size} != manifest {}", entry_meta.byte_len),
            ));
        }

        let data_offset = offset;
        let mut remaining = size;
        let mut hasher = Sha256::new();
        while remaining > 0 {
            let want = remaining.min(buf.len() as u64) as usize;
            reader.read_exact(&mut buf[..want]).map_err(|_| {
                LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    format!("truncated USTAR body for '{name}'"),
                )
            })?;
            hasher.update(&buf[..want]);
            remaining -= want as u64;
            offset += want as u64;
        }
        consume_ustar_padding(reader, size, &mut offset)?;

        let actual_sha = hex_encode(hasher.finalize().as_slice());
        if actual_sha != entry_meta.sha256 {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::ChecksumMismatch,
                format!(
                    "SHA-256 mismatch for '{name}' (expected {}, got {actual_sha})",
                    entry_meta.sha256
                ),
            ));
        }
        offsets.insert(name, (data_offset, size));
    }

    if saw_eof_blocks < 2 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!(
                "USTAR archive missing 1024-byte EOF marker (found {saw_eof_blocks} zero blocks)"
            ),
        ));
    }
    if offsets.len() != manifest.files.len() {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!(
                "USTAR archive missing declared entries (found {}, expected {})",
                offsets.len(),
                manifest.files.len()
            ),
        ));
    }

    Ok((manifest, manifest_sha256, offsets))
}

fn consume_ustar_padding<R: Read>(
    reader: &mut R,
    size: u64,
    offset: &mut u64,
) -> Result<(), LogicalExportV2Error> {
    let rem = (size % USTAR_BLOCK_SIZE as u64) as usize;
    if rem == 0 {
        return Ok(());
    }
    let pad = USTAR_BLOCK_SIZE - rem;
    let mut pad_buf = [0u8; USTAR_BLOCK_SIZE];
    reader.read_exact(&mut pad_buf[..pad]).map_err(|_| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "truncated USTAR padding block",
        )
    })?;
    if pad_buf[..pad].iter().any(|&b| b != 0) {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "non-zero bytes in USTAR 512-byte padding",
        ));
    }
    *offset += pad as u64;
    Ok(())
}

// ── Container reader abstraction (pinned Arc<File> handles; zero Pass 1->2 TOCTOU) ──

struct PositionedSliceReader {
    file: Arc<File>,
    offset: u64,
    end: u64,
}

impl PositionedSliceReader {
    fn new(file: Arc<File>, start: u64, len: u64) -> Self {
        Self { file, offset: start, end: start.saturating_add(len) }
    }
}

impl Read for PositionedSliceReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.offset >= self.end {
            return Ok(0);
        }
        let max_len = (self.end - self.offset).min(buf.len() as u64) as usize;
        let slice = &mut buf[..max_len];
        #[cfg(unix)]
        let n = {
            use std::os::unix::fs::FileExt;
            self.file.read_at(slice, self.offset)?
        };
        #[cfg(windows)]
        let n = {
            use std::os::windows::fs::FileExt;
            self.file.seek_read(slice, self.offset)?
        };
        self.offset = self.offset.saturating_add(n as u64);
        Ok(n)
    }
}

enum VerifiedContainer {
    Dir {
        manifest: ManifestV2,
        manifest_sha256: String,
        files: BTreeMap<String, (Arc<File>, u64)>,
    },
    Tar {
        tar_file: Arc<File>,
        manifest: ManifestV2,
        manifest_sha256: String,
        offsets: UstarEntryOffsets,
    },
}

impl VerifiedContainer {
    fn manifest(&self) -> &ManifestV2 {
        match self {
            Self::Dir { manifest, .. } | Self::Tar { manifest, .. } => manifest,
        }
    }

    fn manifest_sha256(&self) -> &str {
        match self {
            Self::Dir { manifest_sha256, .. } | Self::Tar { manifest_sha256, .. } => {
                manifest_sha256
            }
        }
    }

    fn kind(&self) -> LogicalExportContainerKind {
        match self {
            Self::Dir { .. } => LogicalExportContainerKind::Dir,
            Self::Tar { .. } => LogicalExportContainerKind::Tar,
        }
    }

    fn open_stream(&self, name: &str) -> Result<Box<dyn BufRead>, LogicalExportV2Error> {
        match self {
            Self::Dir { files, .. } => {
                let (file, byte_len) = files.get(name).ok_or_else(|| {
                    LogicalExportV2Error::new(
                        LogicalExportV2ErrorCode::MalformedArchive,
                        format!("missing pinned file handle for '{name}'"),
                    )
                })?;
                Ok(Box::new(BufReader::with_capacity(
                    STREAM_BUF_BYTES,
                    PositionedSliceReader::new(Arc::clone(file), 0, *byte_len),
                )))
            }
            Self::Tar { tar_file, offsets, .. } => {
                let &(data_offset, byte_len) = offsets.get(name).ok_or_else(|| {
                    LogicalExportV2Error::new(
                        LogicalExportV2ErrorCode::MalformedArchive,
                        format!("missing USTAR offset for '{name}'"),
                    )
                })?;
                Ok(Box::new(BufReader::with_capacity(
                    STREAM_BUF_BYTES,
                    PositionedSliceReader::new(Arc::clone(tar_file), data_offset, byte_len),
                )))
            }
        }
    }
}

fn verify_container_pass1(in_path: &Path) -> Result<VerifiedContainer, LogicalExportV2Error> {
    let meta = fs::symlink_metadata(in_path).map_err(|err| {
        LogicalExportV2Error::io(&format!("stat input container '{}'", in_path.display()), err)
    })?;
    if meta.file_type().is_symlink() {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("input container '{}' must not be a symlink", in_path.display()),
        ));
    }

    if meta.is_file() || in_path.extension().and_then(|e| e.to_str()) == Some("tar") {
        if !meta.is_file() {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("tar input '{}' is not a regular file", in_path.display()),
            ));
        }
        let mut file = open_regular_file_nofollow(in_path, false, false).map_err(|err| {
            LogicalExportV2Error::io(&format!("open tar '{}'", in_path.display()), err)
        })?;
        let (manifest, manifest_sha256, offsets) = verify_ustar_pass1(&mut file)?;
        return Ok(VerifiedContainer::Tar {
            tar_file: Arc::new(file),
            manifest,
            manifest_sha256,
            offsets,
        });
    }

    if !meta.is_dir() {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!(
                "input container '{}' is neither a regular .tar nor a directory",
                in_path.display()
            ),
        ));
    }

    // Flat directory container Pass 1 verification.
    let manifest_path = in_path.join(MANIFEST_FILE);
    let manifest_file = open_regular_file_nofollow(&manifest_path, false, false).map_err(|_| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("missing or invalid '{}'", manifest_path.display()),
        )
    })?;
    let manifest_len = manifest_file
        .metadata()
        .map_err(|err| LogicalExportV2Error::io("stat manifest.json", err))?
        .len();
    if manifest_len == 0 || manifest_len > MAX_MANIFEST_BYTES as u64 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("manifest.json size {manifest_len} is outside valid bounds"),
        ));
    }
    let mut manifest_bytes = Vec::with_capacity(manifest_len as usize);
    manifest_file
        .take(MAX_MANIFEST_BYTES as u64 + 1)
        .read_to_end(&mut manifest_bytes)
        .map_err(|err| LogicalExportV2Error::io("read manifest.json", err))?;
    if manifest_bytes.len() > MAX_MANIFEST_BYTES {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("manifest.json grew beyond {MAX_MANIFEST_BYTES}-byte limit"),
        ));
    }
    let manifest_sha256 = hex_encode(Sha256::digest(&manifest_bytes).as_slice());
    let manifest = decode_manifest_v2(&manifest_bytes)?;
    validate_expected_file_set(&manifest)?;

    // Ensure zero undeclared files, symlinks, or subdirectories exist in the container dir.
    let declared: BTreeMap<&str, &ManifestFileEntryV2> =
        manifest.files.iter().map(|e| (e.path.as_str(), e)).collect();
    let mut pinned_files: BTreeMap<String, (Arc<File>, u64)> = BTreeMap::new();
    for entry_res in fs::read_dir(in_path)
        .map_err(|err| LogicalExportV2Error::io("read export directory", err))?
    {
        let entry = entry_res
            .map_err(|err| LogicalExportV2Error::io("read export directory entry", err))?;
        let fname = entry.file_name().to_string_lossy().to_string();
        let ftype = entry
            .file_type()
            .map_err(|err| LogicalExportV2Error::io("stat export directory entry", err))?;
        if ftype.is_symlink() || !ftype.is_file() {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("non-regular entry '{fname}' is forbidden in archive directory"),
            ));
        }
        if fname == MANIFEST_FILE {
            continue;
        }
        let Some(expected) = declared.get(fname.as_str()) else {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("undeclared file '{fname}' found in archive directory"),
            ));
        };
        let mut f = open_regular_file_nofollow(&entry.path(), false, false).map_err(|err| {
            LogicalExportV2Error::io(&format!("open '{}'", entry.path().display()), err)
        })?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; STREAM_BUF_BYTES];
        let mut total: u64 = 0;
        loop {
            let n = f.read(&mut buf).map_err(|err| LogicalExportV2Error::io("hash file", err))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            total = total.saturating_add(n as u64);
        }
        if total != expected.byte_len {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::ChecksumMismatch,
                format!("file '{fname}' byte_len {total} != manifest {}", expected.byte_len),
            ));
        }
        let actual_sha = hex_encode(hasher.finalize().as_slice());
        if actual_sha != expected.sha256 {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::ChecksumMismatch,
                format!(
                    "SHA-256 mismatch for '{fname}' (expected {}, got {actual_sha})",
                    expected.sha256
                ),
            ));
        }
        pinned_files.insert(fname, (Arc::new(f), total));
    }
    if pinned_files.len() != manifest.files.len() {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!(
                "archive directory missing declared files (found {}, expected {})",
                pinned_files.len(),
                manifest.files.len()
            ),
        ));
    }

    Ok(VerifiedContainer::Dir { manifest, manifest_sha256, files: pinned_files })
}

// ── Bounded NDJSON line reader ──────────────────────────────────────────────

fn stream_ndjson<T, F>(
    reader: &mut dyn BufRead,
    label: &str,
    expected_rows: u64,
    mut on_row: F,
) -> Result<u64, LogicalExportV2Error>
where
    T: DeserializeOwned,
    F: FnMut(T) -> Result<(), LogicalExportV2Error>,
{
    let mut line_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut count: u64 = 0;
    loop {
        line_buf.clear();
        let n = read_bounded_line(reader, &mut line_buf, MAX_NDJSON_LINE_BYTES, label)?;
        if n == 0 {
            break;
        }
        if line_buf.ends_with(b"\n") {
            line_buf.pop();
        } else {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("{label}: truncated NDJSON line (missing trailing newline)"),
            ));
        }
        let text = std::str::from_utf8(&line_buf).map_err(|err| {
            LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("{label}: invalid UTF-8 on line {}: {err}", count + 1),
            )
        })?;
        let row: T = serde_json::from_str(text).map_err(|err| {
            LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("{label}: JSON decode failed on line {}: {err}", count + 1),
            )
        })?;
        on_row(row)?;
        count = count.saturating_add(1);
    }
    if count != expected_rows {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("{label}: row count {count} != manifest row_count {expected_rows}"),
        ));
    }
    Ok(count)
}

fn read_bounded_line(
    reader: &mut dyn BufRead,
    buf: &mut Vec<u8>,
    max_bytes: usize,
    label: &str,
) -> Result<usize, LogicalExportV2Error> {
    let mut total = 0usize;
    loop {
        let available = reader
            .fill_buf()
            .map_err(|err| LogicalExportV2Error::io(&format!("read {label}"), err))?;
        if available.is_empty() {
            return Ok(total);
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if total + take > max_bytes {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    format!("{label}: NDJSON line exceeds {max_bytes}-byte limit"),
                ));
            }
            buf.extend_from_slice(&available[..take]);
            reader.consume(take);
            return Ok(total + take);
        }
        let avail_len = available.len();
        if total + avail_len > max_bytes {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("{label}: NDJSON line exceeds {max_bytes}-byte limit"),
            ));
        }
        buf.extend_from_slice(available);
        reader.consume(avail_len);
        total += avail_len;
    }
}

// ── Public Entry Point: export_logical_archive_v2 ───────────────────────────

/// Export a quiescent Schema-40 database into a streaming `fathomdb.logical-export/v2`
/// flat directory or POSIX USTAR `.tar` container.
pub fn export_logical_archive_v2(
    db_path: impl AsRef<Path>,
    out_path: impl AsRef<Path>,
    options: LogicalExportV2Options,
) -> Result<LogicalExportV2Report, LogicalExportV2Error> {
    let db_path = db_path.as_ref();
    let out_path = out_path.as_ref();

    // 1. Canonicalize <DB_PATH> and validate regular non-empty DB file.
    let canonical_db = canonical_database_path(db_path).map_err(|err| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("invalid source database '{}': {err}", db_path.display()),
        )
    })?;
    let db_meta = fs::metadata(&canonical_db).map_err(|err| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("cannot stat source database '{}': {err}", canonical_db.display()),
        )
    })?;
    if !db_meta.is_file() || db_meta.len() == 0 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!(
                "source database '{}' is missing, empty, or not a regular file",
                canonical_db.display()
            ),
        ));
    }

    // 2. Non-overwrite & path-collision refusal for --out (before touching any lock or DB).
    if fs::symlink_metadata(out_path).is_ok() {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::TargetExists,
            format!("export output '{}' already exists (refusing overwrite)", out_path.display()),
        ));
    }
    let (canon_out, _canon_out_parent) = normalize_nonexistent_target_path(out_path)?;
    let canon_db_parent = normalized_parent(&canonical_db);
    let forbidden_targets = [
        canonical_db.clone(),
        canon_db_parent.to_path_buf(),
        sidecar_path(&canonical_db, "-wal"),
        sidecar_path(&canonical_db, "-shm"),
        sidecar_path(&canonical_db, "-journal"),
        lock_path(&canonical_db),
    ];
    if forbidden_targets.iter().any(|p| p == &canon_out) {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::PathCollision,
            format!(
                "export output '{}' collides with source database or its directory/sidecars",
                out_path.display()
            ),
        ));
    }

    let container_kind = if out_path.extension().and_then(|e| e.to_str()) == Some("tar") {
        LogicalExportContainerKind::Tar
    } else {
        LogicalExportContainerKind::Dir
    };

    // Refuse pre-existing staging paths BEFORE acquiring `.lock` or opening SQLite so
    // an existing `<out>.part` or `<out>.stage.d` is never clobbered.
    let preflight_stage_dir = match container_kind {
        LogicalExportContainerKind::Dir => sidecar_path(&canon_out, ".part"),
        LogicalExportContainerKind::Tar => sidecar_path(&canon_out, ".stage.d"),
    };
    if fs::symlink_metadata(&preflight_stage_dir).is_ok() {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::TargetExists,
            format!(
                "export staging path '{}' already exists (refusing overwrite)",
                preflight_stage_dir.display()
            ),
        ));
    }
    if container_kind == LogicalExportContainerKind::Tar {
        let preflight_tar_part = sidecar_path(&canon_out, ".part");
        if fs::symlink_metadata(&preflight_tar_part).is_ok() {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::TargetExists,
                format!(
                    "export staging file '{}' already exists (refusing overwrite)",
                    preflight_tar_part.display()
                ),
            ));
        }
    }

    // 3. Acquire hardened lock FIRST (before inspecting -journal / -wal / -shm) to eliminate TOCTOU.
    let lock_guard = acquire_export_lock(&canonical_db)?;

    let sidecar_res = inspect_export_sidecars_under_lock(&canonical_db, lock_guard.is_read_only());
    let wal_nonempty = match sidecar_res {
        Ok(v) => v,
        Err(err) => {
            lock_guard.release();
            return Err(err);
        }
    };

    let shm_snapshot = if wal_nonempty {
        match ShmSnapshot::capture(&canonical_db) {
            Ok(snap) => Some(snap),
            Err(err) => {
                lock_guard.release();
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    format!("capture -shm snapshot: {err}"),
                ));
            }
        }
    } else {
        None
    };

    let result =
        export_under_lock(&canonical_db, &canon_out, container_kind, wal_nonempty, options);

    let shm_restore_res = shm_snapshot.map(ShmSnapshot::restore);
    lock_guard.release();

    match (result, shm_restore_res) {
        (Ok(_report), Some(Err(err))) => Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("restore -shm snapshot after export: {err}"),
        )),
        (Err(mut exp_err), Some(Err(shm_err))) => {
            exp_err.message.push_str(&format!("; also failed to restore -shm snapshot: {shm_err}"));
            Err(exp_err)
        }
        (res, _) => res,
    }
}

fn inspect_export_sidecars_under_lock(
    canonical_db: &Path,
    lock_is_read_only: bool,
) -> Result<bool, LogicalExportV2Error> {
    let shm_path = sidecar_path(canonical_db, "-shm");
    match fs::symlink_metadata(&shm_path) {
        Ok(smeta) => {
            if smeta.file_type().is_symlink() || !smeta.file_type().is_file() {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    "source database -shm is a symlink or non-regular file",
                ));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!("cannot stat source database -shm: {err}"),
            ));
        }
    }
    let journal_path = sidecar_path(canonical_db, "-journal");
    match fs::symlink_metadata(&journal_path) {
        Ok(jmeta) => {
            if jmeta.file_type().is_symlink() || !jmeta.file_type().is_file() {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    "source database -journal is a symlink or non-regular file",
                ));
            }
            if jmeta.len() > 0 {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    "source database has a non-empty rollback journal (-journal)",
                ));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!("cannot stat source database -journal: {err}"),
            ));
        }
    }

    let wal_path = sidecar_path(canonical_db, "-wal");
    let wal_nonempty = match fs::symlink_metadata(&wal_path) {
        Ok(wmeta) => {
            if wmeta.file_type().is_symlink() || !wmeta.file_type().is_file() {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    "source database -wal is a symlink or non-regular file",
                ));
            }
            if wmeta.len() > 0 {
                match classify_wal_sidecar(canonical_db) {
                    Ok(WalSidecarHeader::Valid) => true,
                    Ok(WalSidecarHeader::AbsentOrShort) => {
                        return Err(LogicalExportV2Error::new(
                            LogicalExportV2ErrorCode::DatabaseInvalid,
                            "source database has a truncated -wal header (< 32 bytes)",
                        ));
                    }
                    Ok(WalSidecarHeader::Malformed { .. }) | Err(_) => {
                        return Err(LogicalExportV2Error::new(
                            LogicalExportV2ErrorCode::DatabaseInvalid,
                            "source database has a malformed -wal header",
                        ));
                    }
                }
            } else {
                false
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => false,
        Err(err) => {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!("cannot stat source database -wal: {err}"),
            ));
        }
    };

    if wal_nonempty && lock_is_read_only {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            "cannot export database with non-empty -wal from a read-only directory without writable .lock",
        ));
    }
    Ok(wal_nonempty)
}

fn export_under_lock(
    canonical_db: &Path,
    canon_out: &Path,
    container_kind: LogicalExportContainerKind,
    wal_nonempty: bool,
    options: LogicalExportV2Options,
) -> Result<LogicalExportV2Report, LogicalExportV2Error> {
    register_sqlite_vec_extension();

    let mut conn = if wal_nonempty {
        Connection::open_with_flags(
            read_only_sqlite_uri(canonical_db),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
                | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
    } else {
        Connection::open_with_flags(
            immutable_uri(canonical_db),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
                | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
    }
    .map_err(|err| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("open source database read-only: {err}"),
        )
    })?;

    let _ = conn.pragma_update(None, "query_only", "ON");
    let _ = conn.pragma_update(None, "cache_size", -4096_i64);

    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(|err| LogicalExportV2Error::storage("begin export snapshot", err))?;

    // Pin snapshot & check SCHEMA_VERSION.
    let user_version: u32 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|err| LogicalExportV2Error::storage("read user_version", err))?;
    if user_version != SCHEMA_VERSION {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::UnsupportedSchemaVersion,
            format!("logical export v2 requires Schema {SCHEMA_VERSION}, found {user_version}"),
        ));
    }

    if let Err(unclassified) = audit_schema_39_sqlite_master(&tx) {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("unclassified tables in sqlite_master: {}", unclassified.join(", ")),
        ));
    }

    // Active erasure gates + HITL-3 `phase = 'queued'` refusal (NOT `has_diagnostics`!).
    check_export_v2_erasure_gates(&tx)?;

    let policy = erasure_maintenance::read_policy(&tx)
        .map_err(|err| LogicalExportV2Error::storage("read physical erasure policy", err))?;
    let dependency_generation = load_dependency_generation(&tx)
        .map_err(|err| LogicalExportV2Error::storage("read dependency generation", err))?;
    let max_closure_sequence = read_max_closure_sequence(&tx)?;

    // Create atomic staging directory before writing any output bytes.
    let stage_dir = match container_kind {
        LogicalExportContainerKind::Dir => sidecar_path(canon_out, ".part"),
        LogicalExportContainerKind::Tar => sidecar_path(canon_out, ".stage.d"),
    };
    fs::create_dir(&stage_dir).map_err(|err| {
        LogicalExportV2Error::io(&format!("create staging dir '{}'", stage_dir.display()), err)
    })?;

    let write_res = stream_export_into_stage(
        &tx,
        &stage_dir,
        policy.wire().to_string(),
        dependency_generation,
        max_closure_sequence,
        options,
    );

    let (manifest, manifest_sha256, total_bytes) = match write_res {
        Ok(v) => v,
        Err(err) => {
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(err);
        }
    };

    drop(tx);
    drop(conn);

    // Promote staged output atomically.
    let out_parent = normalized_parent(canon_out);
    match container_kind {
        LogicalExportContainerKind::Dir => {
            if let Err(err) = sync_dir_best_effort(&stage_dir) {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err(err);
            }
            if let Err(err) = fs::rename(&stage_dir, canon_out) {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err(LogicalExportV2Error::io("promote export directory", err));
            }
            let _ = sync_dir_best_effort(out_parent);
        }
        LogicalExportContainerKind::Tar => {
            let tar_part = sidecar_path(canon_out, ".part");
            let mut created_tar_part = false;
            let tar_res = (|| -> Result<(), LogicalExportV2Error> {
                let file = open_regular_file_nofollow(&tar_part, true, true).map_err(|err| {
                    if err.kind() == io::ErrorKind::AlreadyExists {
                        LogicalExportV2Error::new(
                            LogicalExportV2ErrorCode::TargetExists,
                            format!("staging file '{}' already exists", tar_part.display()),
                        )
                    } else {
                        LogicalExportV2Error::io(&format!("create '{}'", tar_part.display()), err)
                    }
                })?;
                created_tar_part = true;
                let mut writer = BufWriter::with_capacity(STREAM_BUF_BYTES, file);

                // Write manifest.json FIRST so Pass 1 can validate in a single forward scan.
                let manifest_path = stage_dir.join(MANIFEST_FILE);
                let manifest_len = fs::metadata(&manifest_path)
                    .map_err(|err| LogicalExportV2Error::io("stat staged manifest.json", err))?
                    .len();
                write_ustar_member(&mut writer, MANIFEST_FILE, &manifest_path, manifest_len)?;

                for entry in &manifest.files {
                    let src = stage_dir.join(&entry.path);
                    write_ustar_member(&mut writer, &entry.path, &src, entry.byte_len)?;
                }

                // Append two 512-byte all-zero EOF blocks.
                let eof = [0u8; USTAR_BLOCK_SIZE * 2];
                writer
                    .write_all(&eof)
                    .map_err(|err| LogicalExportV2Error::io("write tar EOF", err))?;
                writer.flush().map_err(|err| LogicalExportV2Error::io("flush tar", err))?;
                let inner = writer
                    .into_inner()
                    .map_err(|err| LogicalExportV2Error::io("unwrap tar", err.error()))?;
                inner.sync_all().map_err(|err| LogicalExportV2Error::io("fsync tar", err))?;
                drop(inner);

                fs::rename(&tar_part, canon_out)
                    .map_err(|err| LogicalExportV2Error::io("promote tar archive", err))?;
                let _ = sync_dir_best_effort(out_parent);
                Ok(())
            })();
            let _ = fs::remove_dir_all(&stage_dir);
            if let Err(err) = tar_res {
                if created_tar_part {
                    let _ = fs::remove_file(&tar_part);
                }
                return Err(err);
            }
        }
    }

    Ok(LogicalExportV2Report {
        db_path: canonical_db.to_path_buf(),
        out_path: canon_out.to_path_buf(),
        container_kind,
        format: LOGICAL_EXPORT_FORMAT_V2.to_string(),
        source_schema_version: SCHEMA_VERSION,
        include_vectors: options.include_vectors,
        include_audit: options.include_audit,
        file_count: manifest.files.len(),
        total_bytes,
        manifest_sha256,
    })
}

fn check_export_v2_erasure_gates(tx: &Connection) -> Result<(), LogicalExportV2Error> {
    let pending_closures = dependency_closure::pending_physical_closures(tx)
        .map_err(|err| LogicalExportV2Error::storage("inspect pending physical closures", err))?;
    let active_physical = physical_erasure::active(tx).map_err(|err| {
        LogicalExportV2Error::storage("inspect physical erasure active state", err)
    })?;
    // Refuse all non-terminal erasure requests, INCLUDING `phase = 'queued'` (HITL-3).
    let non_terminal_requests: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM _fathomdb_erasure_requests \
             WHERE phase NOT IN ('complete', 'withdrawn_before_removal')",
            [],
            |row| row.get(0),
        )
        .map_err(|err| LogicalExportV2Error::storage("inspect _fathomdb_erasure_requests", err))?;
    let pending_redactions: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM operational_mutations WHERE collection_name = ?1",
            [ERASURE_PENDING_REDACTION_COLLECTION],
            |row| row.get(0),
        )
        .map_err(|err| LogicalExportV2Error::storage("inspect pending redaction queue", err))?;

    if !pending_closures.is_empty()
        || active_physical
        || non_terminal_requests > 0
        || pending_redactions > 0
    {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::PendingErasure,
            format!(
                "refusing logical export v2 with pending or queued physical erasure obligations \
                 (pending_closures={}, active_physical={}, non_terminal_requests={}, pending_redactions={})",
                pending_closures.len(),
                active_physical,
                non_terminal_requests,
                pending_redactions,
            ),
        ));
    }
    Ok(())
}

fn read_max_closure_sequence(tx: &Connection) -> Result<u64, LogicalExportV2Error> {
    let state_val: Option<String> = tx
        .query_row(
            "SELECT value FROM _fathomdb_open_state WHERE key = '_fathomdb_closure_sequence'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| LogicalExportV2Error::storage("read _fathomdb_closure_sequence", err))?;
    let from_state: u64 = state_val.and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let from_table: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(closure_sequence), 0) FROM _fathomdb_dependency_closures",
            [],
            |row| row.get(0),
        )
        .map_err(|err| LogicalExportV2Error::storage("read max closure_sequence", err))?;
    Ok(from_state.max(from_table.max(0) as u64))
}

fn stream_query_ndjson<T, F>(
    tx: &Connection,
    stage_dir: &Path,
    filename: &str,
    sql: &str,
    mut mapper: F,
) -> Result<ManifestFileEntryV2, LogicalExportV2Error>
where
    T: Serialize,
    F: FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
{
    let mut writer = HashingBufWriter::create_new(&stage_dir.join(filename))?;
    let mut stmt = tx
        .prepare(sql)
        .map_err(|err| LogicalExportV2Error::storage(&format!("prepare export {filename}"), err))?;
    let mut rows = stmt
        .query([])
        .map_err(|err| LogicalExportV2Error::storage(&format!("query export {filename}"), err))?;
    let mut row_count: u64 = 0;
    while let Some(row) = rows
        .next()
        .map_err(|err| LogicalExportV2Error::storage(&format!("step export {filename}"), err))?
    {
        let item = mapper(row).map_err(|err| {
            LogicalExportV2Error::storage(&format!("decode row for {filename}"), err)
        })?;
        writer.write_json_line(&item)?;
        row_count = row_count.saturating_add(1);
    }
    let (sha256, byte_len) = writer.finish()?;
    Ok(ManifestFileEntryV2 { path: filename.to_string(), sha256, byte_len, row_count })
}

fn stream_export_into_stage(
    tx: &Connection,
    stage_dir: &Path,
    physical_erasure_policy: String,
    dependency_generation: u64,
    max_closure_sequence: u64,
    options: LogicalExportV2Options,
) -> Result<(ManifestV2, String, u64), LogicalExportV2Error> {
    let mut files = Vec::new();

    // 1..12: All 12 DurableAuthority tables.
    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_CANONICAL_NODES,
        "SELECT write_cursor, kind, body, source_id, logical_id, superseded_at, row_kind, \
                importance, state, reason, valid_from, valid_until, properties, scope \
         FROM canonical_nodes ORDER BY write_cursor ASC",
        |row| {
            Ok(CanonicalNodeExportRowV1 {
                write_cursor: row.get(0)?,
                kind: row.get(1)?,
                body: row.get(2)?,
                source_id: row.get(3)?,
                logical_id: row.get(4)?,
                superseded_at: row.get(5)?,
                row_kind: row.get(6)?,
                importance: row.get(7)?,
                state: row.get(8)?,
                reason: row.get(9)?,
                valid_from: row.get(10)?,
                valid_until: row.get(11)?,
                properties: row.get(12)?,
                scope: row.get(13)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_CANONICAL_EDGES,
        "SELECT write_cursor, kind, from_id, to_id, source_id, logical_id, superseded_at, \
                body, t_valid, t_invalid, confidence, extractor_model_id, temporal_fallback, \
                properties, scope \
         FROM canonical_edges ORDER BY write_cursor ASC",
        |row| {
            Ok(CanonicalEdgeExportRowV1 {
                write_cursor: row.get(0)?,
                kind: row.get(1)?,
                from_id: row.get(2)?,
                to_id: row.get(3)?,
                source_id: row.get(4)?,
                logical_id: row.get(5)?,
                superseded_at: row.get(6)?,
                body: row.get(7)?,
                t_valid: row.get(8)?,
                t_invalid: row.get(9)?,
                confidence: row.get(10)?,
                extractor_model_id: row.get(11)?,
                temporal_fallback: row.get(12)?,
                properties: row.get(13)?,
                scope: row.get(14)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_OPERATIONAL_COLLECTIONS,
        "SELECT name, kind, schema_json, retention_json, format_version, created_at \
         FROM operational_collections ORDER BY name ASC",
        |row| {
            Ok(OperationalCollectionExportRowV1 {
                name: row.get(0)?,
                kind: row.get(1)?,
                schema_json: row.get(2)?,
                retention_json: row.get(3)?,
                format_version: row.get(4)?,
                created_at: row.get(5)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_OPERATIONAL_MUTATIONS,
        "SELECT id, collection_name, record_key, op_kind, payload_json, schema_id, \
                write_cursor, scope \
         FROM operational_mutations ORDER BY id ASC",
        |row| {
            Ok(OperationalMutationExportRowV1 {
                id: row.get(0)?,
                collection_name: row.get(1)?,
                record_key: row.get(2)?,
                op_kind: row.get(3)?,
                payload_json: row.get(4)?,
                schema_id: row.get(5)?,
                write_cursor: row.get(6)?,
                scope: row.get(7)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_OPERATIONAL_STATE,
        "SELECT collection_name, record_key, payload_json, schema_id, write_cursor, scope \
         FROM operational_state ORDER BY scope ASC, collection_name ASC, record_key ASC",
        |row| {
            Ok(OperationalStateExportRowV1 {
                collection_name: row.get(0)?,
                record_key: row.get(1)?,
                payload_json: row.get(2)?,
                schema_id: row.get(3)?,
                write_cursor: row.get(4)?,
                scope: row.get(5)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_ARTIFACT_REVISIONS,
        "SELECT schema_version, revision_id, artifact_class, write_cursor, artifact_role, \
                completeness, scope \
         FROM _fathomdb_artifact_revisions ORDER BY scope ASC, revision_id ASC",
        |row| {
            Ok(ArtifactRevisionExportRowV1 {
                schema_version: row.get(0)?,
                revision_id: row.get(1)?,
                artifact_class: row.get(2)?,
                write_cursor: row.get(3)?,
                artifact_role: row.get(4)?,
                completeness: row.get(5)?,
                scope: row.get(6)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_SOURCE_VERSIONS,
        "SELECT schema_version, source_id, source_version_id, source_revision_id, scope \
         FROM _fathomdb_source_versions ORDER BY scope ASC, source_id ASC, source_version_id ASC",
        |row| {
            Ok(SourceVersionExportRowV1 {
                schema_version: row.get(0)?,
                source_id: row.get(1)?,
                source_version_id: row.get(2)?,
                source_revision_id: row.get(3)?,
                scope: row.get(4)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_SOURCE_LINKS,
        "SELECT schema_version, artifact_revision_id, source_id, source_version_id, \
                source_revision_id, locator_kind, start_byte, end_byte, hash_algorithm, \
                hash_digest, scope \
         FROM _fathomdb_source_links ORDER BY scope ASC, artifact_revision_id ASC",
        |row| {
            Ok(SourceLinkExportRowV1 {
                schema_version: row.get(0)?,
                artifact_revision_id: row.get(1)?,
                source_id: row.get(2)?,
                source_version_id: row.get(3)?,
                source_revision_id: row.get(4)?,
                locator_kind: row.get(5)?,
                start_byte: row.get(6)?,
                end_byte: row.get(7)?,
                hash_algorithm: row.get(8)?,
                hash_digest: row.get(9)?,
                scope: row.get(10)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_SOURCE_DEPENDENCIES,
        "SELECT schema_version, dependency_id, derived_revision_id, \
                registered_dependency_generation, scope \
         FROM _fathomdb_source_dependencies ORDER BY scope ASC, dependency_id ASC",
        |row| {
            Ok(SourceDependencyExportRowV1 {
                schema_version: row.get(0)?,
                dependency_id: row.get(1)?,
                derived_revision_id: row.get(2)?,
                registered_dependency_generation: row.get(3)?,
                scope: row.get(4)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_PROJECTION_REGISTRY,
        "SELECT name, roles, fts_tokenizer, vector_embedder, vector_declared, source, \
                entity_class, vector_kinds \
         FROM _fathomdb_projection_registry ORDER BY entity_class ASC, name ASC",
        |row| {
            Ok(ProjectionRegistryExportRowV1 {
                name: row.get(0)?,
                roles: row.get(1)?,
                fts_tokenizer: row.get(2)?,
                vector_embedder: row.get(3)?,
                vector_declared: row.get(4)?,
                source: row.get(5)?,
                entity_class: row.get(6)?,
                vector_kinds: row.get(7)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_VECTOR_KINDS,
        "SELECT kind, profile, created_at FROM _fathomdb_vector_kinds ORDER BY kind ASC",
        |row| {
            Ok(VectorKindExportRowV1 {
                kind: row.get(0)?,
                profile: row.get(1)?,
                created_at: row.get(2)?,
            })
        },
    )?);

    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_COMMIT_TIMESTAMPS,
        "SELECT write_cursor, committed_at_ms FROM _fathomdb_commit_timestamps ORDER BY write_cursor ASC",
        |row| {
            Ok(CommitTimestampExportRowV1 {
                write_cursor: row.get(0)?,
                committed_at_ms: row.get(1)?,
            })
        },
    )?);

    // Mandatory runtime non-canonical (and excised-canonical) terminal cursors so
    // `advance_projection_cursor` never stalls on gaps left by erased canonical rows.
    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_NON_CANONICAL_TERMINAL_CURSORS,
        "SELECT write_cursor FROM _fathomdb_projection_terminal \
         WHERE owner_kind = 'non_canonical' \
            OR (NOT EXISTS (SELECT 1 FROM canonical_nodes WHERE write_cursor = _fathomdb_projection_terminal.write_cursor) \
                AND NOT EXISTS (SELECT 1 FROM canonical_edges WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)) \
         ORDER BY write_cursor ASC",
        |row| Ok(NonCanonicalTerminalCursorRowV2 { write_cursor: row.get(0)? }),
    )?);

    // Mandatory dependency closures (never audit-gated).
    files.push(stream_query_ndjson(
        tx,
        stage_dir,
        FILE_DEPENDENCY_CLOSURES,
        "SELECT schema_version, closure_operation_id, root_kind, root_value, cause, \
                effective_at_epoch_s, admitted_write_boundary, admitted_dependency_generation, \
                closure_sequence, retry_fingerprint, phase, affected_count, blocker_code, \
                structural_proof_write_boundary, proof_json, scope \
         FROM _fathomdb_dependency_closures ORDER BY closure_sequence ASC",
        |row| {
            Ok(DependencyClosureExportRowV1 {
                schema_version: row.get(0)?,
                closure_operation_id: row.get(1)?,
                root_kind: row.get(2)?,
                root_value: row.get(3)?,
                cause: row.get(4)?,
                effective_at_epoch_s: row.get(5)?,
                admitted_write_boundary: row.get(6)?,
                admitted_dependency_generation: row.get(7)?,
                closure_sequence: row.get(8)?,
                retry_fingerprint: row.get(9)?,
                phase: row.get(10)?,
                affected_count: row.get(11)?,
                blocker_code: row.get(12)?,
                structural_proof_write_boundary: row.get(13)?,
                proof_json: row.get(14)?,
                scope: row.get(15)?,
            })
        },
    )?);

    // Opt-in audit tables.
    if options.include_audit {
        files.push(stream_query_ndjson(
            tx,
            stage_dir,
            FILE_ACTUATION_RECEIPTS,
            "SELECT operation_id, schema_version, request_sha256, operations_count, outcome, \
                    refused_operation_index, refused_field_path, reason_codes_json, \
                    affected_revision_ids_json, resulting_write_boundary, \
                    resulting_dependency_generation, pending_projection_write_cursors_json, \
                    closure_operation_ids_json, projection_generation_id, scope \
             FROM _fathomdb_actuation_receipts ORDER BY scope ASC, operation_id ASC",
            |row| {
                Ok(ActuationReceiptExportRowV1 {
                    operation_id: row.get(0)?,
                    schema_version: row.get(1)?,
                    request_sha256: row.get(2)?,
                    operations_count: row.get(3)?,
                    outcome: row.get(4)?,
                    refused_operation_index: row.get(5)?,
                    refused_field_path: row.get(6)?,
                    reason_codes_json: row.get(7)?,
                    affected_revision_ids_json: row.get(8)?,
                    resulting_write_boundary: row.get(9)?,
                    resulting_dependency_generation: row.get(10)?,
                    pending_projection_write_cursors_json: row.get(11)?,
                    closure_operation_ids_json: row.get(12)?,
                    projection_generation_id: row.get(13)?,
                    scope: row.get(14)?,
                })
            },
        )?);

        files.push(stream_query_ndjson(
            tx,
            stage_dir,
            FILE_ACTUATION_RECEIPT_SOURCE_REFS,
            "SELECT operation_id, schema_version, ref_kind, ref_value, scope \
             FROM _fathomdb_actuation_receipt_source_refs \
             ORDER BY scope ASC, operation_id ASC, ref_kind ASC, ref_value ASC",
            |row| {
                Ok(ActuationReceiptSourceRefExportRowV1 {
                    operation_id: row.get(0)?,
                    schema_version: row.get(1)?,
                    ref_kind: row.get(2)?,
                    ref_value: row.get(3)?,
                    scope: row.get(4)?,
                })
            },
        )?);
    }

    // Read embedder profile (strictly omitting mean_vec).
    let embedder_identity: Option<ManifestEmbedderIdentityV2> = tx
        .query_row(
            "SELECT profile, name, revision, dimension FROM _fathomdb_embedder_profiles WHERE profile = ?1",
            [DEFAULT_VECTOR_PROFILE],
            |row| {
                Ok(ManifestEmbedderIdentityV2 {
                    profile: row.get(0)?,
                    name: row.get(1)?,
                    revision: row.get(2)?,
                    dimension: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(|err| LogicalExportV2Error::storage("query _fathomdb_embedder_profiles", err))?;

    let mut vector_dimension: Option<u32> = None;

    // Opt-in vectors.
    if options.include_vectors {
        let (vec_bin_entry, vec_rows_entry, vec_spans_entry, probe_entry, dim_opt) =
            stream_export_vectors(tx, stage_dir, embedder_identity.as_ref())?;
        vector_dimension = dim_opt;
        files.push(vec_bin_entry);
        files.push(vec_rows_entry);
        files.push(vec_spans_entry);
        files.push(probe_entry);
    }

    let total_bytes: u64 = files.iter().map(|f| f.byte_len).sum();
    let manifest = ManifestV2 {
        format: LOGICAL_EXPORT_FORMAT_V2.to_string(),
        source_schema_version: SCHEMA_VERSION,
        fathomdb_version: env!("CARGO_PKG_VERSION").to_string(),
        embedder_identity,
        vector_dimension,
        physical_erasure_policy,
        dependency_generation,
        max_closure_sequence,
        include_vectors: options.include_vectors,
        include_audit: options.include_audit,
        files,
    };
    validate_manifest_v2(&manifest)?;
    validate_expected_file_set(&manifest)?;

    let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|err| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("serialize manifest.json: {err}"),
        )
    })?;
    let mut mf_writer = HashingBufWriter::create_new(&stage_dir.join(MANIFEST_FILE))?;
    mf_writer.write_all_bytes(&manifest_bytes)?;
    mf_writer.write_all_bytes(b"\n")?;
    let (manifest_sha256, manifest_byte_len) = mf_writer.finish()?;

    Ok((manifest, manifest_sha256, total_bytes.saturating_add(manifest_byte_len)))
}

fn stream_export_vectors(
    tx: &Connection,
    stage_dir: &Path,
    embedder: Option<&ManifestEmbedderIdentityV2>,
) -> Result<
    (
        ManifestFileEntryV2,
        ManifestFileEntryV2,
        ManifestFileEntryV2,
        ManifestFileEntryV2,
        Option<u32>,
    ),
    LogicalExportV2Error,
> {
    let mut bin_writer = HashingBufWriter::create_new(&stage_dir.join(FILE_VECTORS_BIN))?;
    let mut rows_writer = HashingBufWriter::create_new(&stage_dir.join(FILE_VECTOR_ROWS))?;
    let mut spans_writer = HashingBufWriter::create_new(&stage_dir.join(FILE_VECTOR_SPANS))?;

    let vec_exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [DEFAULT_VECTOR_PARTITION],
            |row| row.get(0),
        )
        .map_err(|err| LogicalExportV2Error::storage("check vector_default existence", err))?;

    let mut vector_count: u64 = 0;
    let mut exported_dim: Option<u32> = None;

    if !vec_exists {
        let vr_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM _fathomdb_vector_rows", [], |r| r.get(0))
            .map_err(|err| LogicalExportV2Error::storage("count _fathomdb_vector_rows", err))?;
        let vs_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM _fathomdb_vector_spans", [], |r| r.get(0))
            .map_err(|err| LogicalExportV2Error::storage("count _fathomdb_vector_spans", err))?;
        if vr_count != 0 || vs_count != 0 {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!(
                    "vector_default is absent while vector sidecars are non-empty (rows={vr_count}, spans={vs_count})"
                ),
            ));
        }
    } else {
        let vr_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM _fathomdb_vector_rows", [], |r| r.get(0))
            .map_err(|err| LogicalExportV2Error::storage("count _fathomdb_vector_rows", err))?;
        let vs_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM _fathomdb_vector_spans", [], |r| r.get(0))
            .map_err(|err| LogicalExportV2Error::storage("count _fathomdb_vector_spans", err))?;
        let vd_count: i64 = tx
            .query_row(&format!("SELECT COUNT(*) FROM {DEFAULT_VECTOR_PARTITION}"), [], |r| {
                r.get(0)
            })
            .map_err(|err| LogicalExportV2Error::storage("count vector_default", err))?;
        if vr_count != vs_count || vr_count != vd_count {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!(
                    "inconsistent vector tuple counts (rows={vr_count}, spans={vs_count}, vec0={vd_count})"
                ),
            ));
        }

        if vr_count > 0 {
            let dim = embedder.map(|e| e.dimension).ok_or_else(|| {
                LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    "vectors exist without default _fathomdb_embedder_profiles row",
                )
            })?;
            let expected_blob_len = (dim as usize).saturating_mul(4);
            exported_dim = Some(dim);

            let mut stmt = tx
                .prepare(&format!(
                    "SELECT vr.rowid, vr.write_cursor, vr.kind, vd.created_at, \
                            vs.window_number, vs.byte_start, vs.byte_end, vs.body_length, vd.embedding \
                     FROM _fathomdb_vector_rows vr \
                     JOIN _fathomdb_vector_spans vs ON vs.vector_rowid = vr.rowid AND vs.write_cursor = vr.write_cursor \
                     JOIN {DEFAULT_VECTOR_PARTITION} vd ON vd.rowid = vr.rowid \
                     ORDER BY vr.rowid ASC"
                ))
                .map_err(|err| LogicalExportV2Error::storage("prepare export vectors join", err))?;
            let mut rows = stmt
                .query([])
                .map_err(|err| LogicalExportV2Error::storage("query export vectors", err))?;
            while let Some(row) = rows
                .next()
                .map_err(|err| LogicalExportV2Error::storage("step export vectors", err))?
            {
                let rowid: i64 = row
                    .get(0)
                    .map_err(|err| LogicalExportV2Error::storage("read vector rowid", err))?;
                let write_cursor: u64 = row.get(1).map_err(|err| {
                    LogicalExportV2Error::storage("read vector write_cursor", err)
                })?;
                let kind: String = row
                    .get(2)
                    .map_err(|err| LogicalExportV2Error::storage("read vector kind", err))?;
                let created_at: i64 = row
                    .get(3)
                    .map_err(|err| LogicalExportV2Error::storage("read vector created_at", err))?;
                let window_number: i64 = row.get(4).map_err(|err| {
                    LogicalExportV2Error::storage("read vector window_number", err)
                })?;
                let byte_start: i64 = row
                    .get(5)
                    .map_err(|err| LogicalExportV2Error::storage("read vector byte_start", err))?;
                let byte_end: Option<i64> = row
                    .get(6)
                    .map_err(|err| LogicalExportV2Error::storage("read vector byte_end", err))?;
                let body_length: i64 = row
                    .get(7)
                    .map_err(|err| LogicalExportV2Error::storage("read vector body_length", err))?;
                let blob: Vec<u8> = row.get(8).map_err(|err| {
                    LogicalExportV2Error::storage("read vector embedding blob", err)
                })?;
                if blob.len() != expected_blob_len {
                    return Err(LogicalExportV2Error::new(
                        LogicalExportV2ErrorCode::DatabaseInvalid,
                        format!(
                            "vector rowid {rowid} blob length {} != expected {expected_blob_len}",
                            blob.len()
                        ),
                    ));
                }
                let floats = decode_vector_blob(&blob);
                if floats.iter().any(|v| !v.is_finite()) {
                    return Err(LogicalExportV2Error::new(
                        LogicalExportV2ErrorCode::DatabaseInvalid,
                        format!("vector rowid {rowid} contains non-finite float"),
                    ));
                }
                bin_writer.write_all_bytes(&blob)?;
                rows_writer.write_json_line(&VectorRowExportV2 {
                    rowid,
                    kind,
                    write_cursor,
                    created_at,
                })?;
                spans_writer.write_json_line(&VectorSpanExportV2 {
                    vector_rowid: rowid,
                    write_cursor,
                    window_number,
                    byte_start,
                    byte_end,
                    body_length,
                })?;
                vector_count = vector_count.saturating_add(1);
            }
            if vector_count as i64 != vr_count {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    format!("vector join returned {vector_count} rows, expected {vr_count}"),
                ));
            }
        }
    }

    let (bin_sha, bin_len) = bin_writer.finish()?;
    let (rows_sha, rows_len) = rows_writer.finish()?;
    let (spans_sha, spans_len) = spans_writer.finish()?;

    // Export content-free `_fathomdb_embed_probe` rows (0 or 45 rows), validating blob length & finiteness.
    let mut probe_writer = HashingBufWriter::create_new(&stage_dir.join(FILE_EMBED_PROBE))?;
    let mut probe_count: u64 = 0;
    {
        let mut stmt = tx
            .prepare(
                "SELECT probe_ordinal, probe_text, reference_vec, embedder_name, embedder_revision, dim \
                 FROM _fathomdb_embed_probe ORDER BY probe_ordinal ASC",
            )
            .map_err(|err| LogicalExportV2Error::storage("prepare export _fathomdb_embed_probe", err))?;
        let mut rows = stmt.query([]).map_err(|err| {
            LogicalExportV2Error::storage("query export _fathomdb_embed_probe", err)
        })?;
        while let Some(row) = rows.next().map_err(|err| {
            LogicalExportV2Error::storage("step export _fathomdb_embed_probe", err)
        })? {
            let probe_ordinal: i64 = row
                .get(0)
                .map_err(|err| LogicalExportV2Error::storage("read probe_ordinal", err))?;
            let probe_text: String =
                row.get(1).map_err(|err| LogicalExportV2Error::storage("read probe_text", err))?;
            let blob: Vec<u8> = row
                .get(2)
                .map_err(|err| LogicalExportV2Error::storage("read probe reference_vec", err))?;
            let embedder_name: String = row
                .get(3)
                .map_err(|err| LogicalExportV2Error::storage("read probe embedder_name", err))?;
            let embedder_revision: String = row.get(4).map_err(|err| {
                LogicalExportV2Error::storage("read probe embedder_revision", err)
            })?;
            let dim: u32 =
                row.get(5).map_err(|err| LogicalExportV2Error::storage("read probe dim", err))?;
            if dim == 0
                || dim > LOGICAL_EXPORT_MAX_VECTOR_DIM
                || blob.len() != (dim as usize).saturating_mul(4)
            {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    format!(
                        "_fathomdb_embed_probe row {probe_ordinal} has invalid dim={dim} or blob len={}",
                        blob.len()
                    ),
                ));
            }
            let reference_vec = decode_vector_blob(&blob);
            if reference_vec.iter().any(|v| !v.is_finite()) {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::DatabaseInvalid,
                    format!("_fathomdb_embed_probe row {probe_ordinal} contains non-finite float"),
                ));
            }
            probe_writer.write_json_line(&EmbedProbeExportRowV2 {
                probe_ordinal,
                probe_text,
                reference_vec,
                embedder_name,
                embedder_revision,
                dim,
            })?;
            probe_count = probe_count.saturating_add(1);
        }
    }
    let (probe_sha, probe_len) = probe_writer.finish()?;
    let probe_entry = ManifestFileEntryV2 {
        path: FILE_EMBED_PROBE.to_string(),
        sha256: probe_sha,
        byte_len: probe_len,
        row_count: probe_count,
    };

    Ok((
        ManifestFileEntryV2 {
            path: FILE_VECTORS_BIN.to_string(),
            sha256: bin_sha,
            byte_len: bin_len,
            row_count: vector_count,
        },
        ManifestFileEntryV2 {
            path: FILE_VECTOR_ROWS.to_string(),
            sha256: rows_sha,
            byte_len: rows_len,
            row_count: vector_count,
        },
        ManifestFileEntryV2 {
            path: FILE_VECTOR_SPANS.to_string(),
            sha256: spans_sha,
            byte_len: spans_len,
            row_count: vector_count,
        },
        probe_entry,
        exported_dim,
    ))
}

// ── Public Entry Point: import_logical_archive_v2 ───────────────────────────

/// Import a validated `fathomdb.logical-export/v2` directory or `.tar` container into a
/// fresh, non-existent Schema-40 SQLite database via atomic `.import.part` staging.
pub fn import_logical_archive_v2(
    in_path: impl AsRef<Path>,
    new_db_path: impl AsRef<Path>,
    options: LogicalImportV2Options,
) -> Result<LogicalImportV2Report, LogicalExportV2Error> {
    let in_path = in_path.as_ref();
    let new_db_path = new_db_path.as_ref();

    // 1. Normalize <NEW_DB_PATH> and enforce strict non-overwrite & sidecar hygiene.
    let (canon_new_db, canon_new_parent) = normalize_nonexistent_target_path(new_db_path)?;
    let part_path = sidecar_path(&canon_new_db, ".import.part");
    for check in [
        canon_new_db.clone(),
        sidecar_path(&canon_new_db, "-wal"),
        sidecar_path(&canon_new_db, "-shm"),
        sidecar_path(&canon_new_db, "-journal"),
        part_path.clone(),
        sidecar_path(&part_path, "-wal"),
        sidecar_path(&part_path, "-shm"),
        sidecar_path(&part_path, "-journal"),
    ] {
        if fs::symlink_metadata(&check).is_ok() {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::TargetExists,
                format!("import target or sidecar '{}' already exists", check.display()),
            ));
        }
    }

    // Refuse symlinked `.lock` upfront.
    let target_lock_path = lock_path(&canon_new_db);
    if let Ok(meta) = fs::symlink_metadata(&target_lock_path) {
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!(
                    "target lock path '{}' is a symlink or non-regular file",
                    target_lock_path.display()
                ),
            ));
        }
    }

    // Verify input container in Pass 1 BEFORE acquiring/mutating staging DB.
    let container = verify_container_pass1(in_path)?;

    // In Dir mode, refuse writing target DB into the archive directory itself.
    if container.kind() == LogicalExportContainerKind::Dir {
        if let Ok(canon_in) = fs::canonicalize(in_path) {
            if canon_new_parent == canon_in {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::PathCollision,
                    "import target directory collides with input archive directory",
                ));
            }
        }
    }

    // Validate `--reuse-vectors` preconditions before touching disk.
    let manifest = container.manifest();
    if options.reuse_vectors && !manifest.include_vectors {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "--reuse-vectors requested, but archive was exported with include_vectors = false",
        ));
    }
    if options.reuse_vectors {
        if let Some(expected) = &options.expected_embedder {
            let Some(actual) = &manifest.embedder_identity else {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::EmbedderMismatch,
                    "archive has no embedder_identity to match expected_embedder",
                ));
            };
            if actual.name != expected.name
                || actual.revision != expected.revision
                || actual.dimension != expected.dimension
            {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::EmbedderMismatch,
                    format!(
                        "embedder identity mismatch: archive has {}@{} (dim={}), expected {}@{} (dim={})",
                        actual.name,
                        actual.revision,
                        actual.dimension,
                        expected.name,
                        expected.revision,
                        expected.dimension
                    ),
                ));
            }
        }
    }

    // 2. Acquire un-initialized PendingDatabaseLock on <NEW_DB_PATH>.
    let pending_lock =
        acquire_lock_without_metadata_mutation(&canon_new_db).map_err(|err| match err {
            EngineOpenError::DatabaseLocked { holder_pid } => LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::LockHeld,
                format!("target database lock is held (holder_pid={holder_pid:?})"),
            ),
            other => LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!("cannot acquire target database lock: {other}"),
            ),
        })?;

    // 3. Stage the entire target DB into `<NEW_DB_PATH>.import.part`.
    let stage_res = build_and_verify_staged_db(&container, &part_path, &options);
    let (vector_count, mean_vec_pinned, projections_pending) = match stage_res {
        Ok(stats) => stats,
        Err(err) => {
            cleanup_part_files(&part_path);
            pending_lock.cleanup_if_created();
            return Err(err);
        }
    };

    // 4. Atomically promote `<NEW_DB_PATH>.import.part -> <NEW_DB_PATH>` BEFORE initializing `.lock`.
    if let Err(err) = fs::rename(&part_path, &canon_new_db) {
        cleanup_part_files(&part_path);
        pending_lock.cleanup_if_created();
        return Err(LogicalExportV2Error::io("promote staged database", err));
    }
    let _ = sync_dir_best_effort(&canon_new_parent);

    // 5. Initialize `.lock` AFTER rename succeeds so offline `doctor data-plane-integrity` passes.
    let _lock_file = pending_lock.initialize().map_err(|err| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("initialize target database lock after promote: {err}"),
        )
    })?;

    Ok(LogicalImportV2Report {
        in_path: in_path.to_path_buf(),
        db_path: canon_new_db,
        container_kind: container.kind(),
        format: LOGICAL_EXPORT_FORMAT_V2.to_string(),
        target_schema_version: SCHEMA_VERSION,
        auto_vacuum: options.auto_vacuum,
        reused_vectors: options.reuse_vectors,
        vector_count,
        mean_vec_pinned,
        projections_pending,
        manifest_sha256: container.manifest_sha256().to_string(),
    })
}

fn cleanup_part_files(part_path: &Path) {
    let _ = fs::remove_file(part_path);
    let _ = fs::remove_file(sidecar_path(part_path, "-wal"));
    let _ = fs::remove_file(sidecar_path(part_path, "-shm"));
    let _ = fs::remove_file(sidecar_path(part_path, "-journal"));
}

fn build_and_verify_staged_db(
    container: &VerifiedContainer,
    part_path: &Path,
    options: &LogicalImportV2Options,
) -> Result<(u64, bool, bool), LogicalExportV2Error> {
    register_sqlite_vec_extension();

    // Create 0-byte staging file with O_NOFOLLOW | create_new.
    let created_part = open_regular_file_nofollow(part_path, true, true).map_err(|err| {
        LogicalExportV2Error::io(&format!("create staging file '{}'", part_path.display()), err)
    })?;
    drop(created_part);

    let mut conn = Connection::open_with_flags(
        sqlite_uri(part_path, "mode=rw"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|err| LogicalExportV2Error::storage("open staged database", err))?;

    // Hardened PRAGMAs — `auto_vacuum` strictly BEFORE `journal_mode = WAL` and DDL.
    conn.pragma_update(None, "busy_timeout", 0_i64)
        .map_err(|err| LogicalExportV2Error::storage("set busy_timeout", err))?;
    conn.pragma_update(None, "secure_delete", "ON")
        .map_err(|err| LogicalExportV2Error::storage("set secure_delete", err))?;
    conn.pragma_update(None, "auto_vacuum", options.auto_vacuum.pragma_value())
        .map_err(|err| LogicalExportV2Error::storage("set auto_vacuum", err))?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|err| LogicalExportV2Error::storage("set journal_mode=WAL", err))?;
    conn.pragma_update(None, "synchronous", "FULL")
        .map_err(|err| LogicalExportV2Error::storage("set synchronous=FULL", err))?;
    conn.pragma_update(None, "cache_size", -512_i64)
        .map_err(|err| LogicalExportV2Error::storage("set cache_size", err))?;
    conn.pragma_update(None, "temp_store", "FILE")
        .map_err(|err| LogicalExportV2Error::storage("set temp_store=FILE", err))?;
    conn.pragma_update(None, "mmap_size", 0_i64)
        .map_err(|err| LogicalExportV2Error::storage("set mmap_size=0", err))?;

    // Fresh Schema-40 bootstrap with explicit auto_vacuum control (`migrate_with_options`,
    // inserting atomic `'bootstrap'` row into `_fathomdb_schema_migrations`).
    let auto_vacuum_incremental = options.auto_vacuum == ImportAutoVacuum::Incremental;
    fathomdb_schema::migrate_with_options(&conn, MIGRATIONS, auto_vacuum_incremental, |_| {})
        .map_err(|err| LogicalExportV2Error::storage("bootstrap Schema 40", err))?;

    // Switch private staging DB to DELETE journal during bulk load + FTS5 rebuild so SQLite
    // never allocates multi-MiB WAL-index (`-shm`) hash tables on large imports; restored to
    // WAL mode immediately before stage-final verification and atomic promote.
    conn.pragma_update(None, "journal_mode", "DELETE")
        .map_err(|err| LogicalExportV2Error::storage("set staging journal_mode=DELETE", err))?;

    let manifest = container.manifest();
    let row_count_of = |name: &str| -> u64 {
        manifest.files.iter().find(|f| f.path == name).map_or(0, |f| f.row_count)
    };

    // Phase 1a: Registry, vector_kinds, operational_collections.
    {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|err| {
            LogicalExportV2Error::storage("begin import phase 1a transaction", err)
        })?;
        import_projection_registry(&tx, container, row_count_of(FILE_PROJECTION_REGISTRY))?;
        import_vector_kinds(&tx, container, row_count_of(FILE_VECTOR_KINDS))?;
        import_operational_collections(&tx, container, row_count_of(FILE_OPERATIONAL_COLLECTIONS))?;
        tx.commit().map_err(|err| {
            LogicalExportV2Error::storage("commit import phase 1a transaction", err)
        })?;
    }

    // Phase 1b: Stream-insert canonical_nodes in bounded micro-transactions (`<= 1 MiB` body
    // bytes per commit + `PRAGMA shrink_memory`) so SQLite never accumulates multi-MiB dirty
    // page or journal state on large-body stores.
    import_canonical_nodes(&mut conn, container, row_count_of(FILE_CANONICAL_NODES))?;

    // Phase 1c: Remaining DurableAuthority tables + mandatory dependency closures.
    let max_imported_closure = {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|err| {
            LogicalExportV2Error::storage("begin import phase 1c transaction", err)
        })?;
        import_canonical_edges(&tx, container, row_count_of(FILE_CANONICAL_EDGES))?;
        import_operational_mutations(&tx, container, row_count_of(FILE_OPERATIONAL_MUTATIONS))?;
        import_operational_state(&tx, container, row_count_of(FILE_OPERATIONAL_STATE))?;
        import_artifact_revisions(&tx, container, row_count_of(FILE_ARTIFACT_REVISIONS))?;
        import_source_versions(&tx, container, row_count_of(FILE_SOURCE_VERSIONS))?;
        import_source_links(&tx, container, row_count_of(FILE_SOURCE_LINKS))?;
        import_source_dependencies(
            &tx,
            container,
            row_count_of(FILE_SOURCE_DEPENDENCIES),
            manifest.dependency_generation,
        )?;
        import_commit_timestamps(&tx, container, row_count_of(FILE_COMMIT_TIMESTAMPS))?;

        let max_closure =
            import_dependency_closures(&tx, container, row_count_of(FILE_DEPENDENCY_CLOSURES))?;
        tx.commit().map_err(|err| {
            LogicalExportV2Error::storage("commit import phase 1c transaction", err)
        })?;
        max_closure
    };
    let _ = conn.execute_batch("PRAGMA shrink_memory;");

    // Phase 2: Stream-rebuild derived FTS5 / attribute / property projections in bounded
    // micro-transactions so FTS5 flushes inverted-index segments to disk instead of buffering
    // the entire corpus in RAM.
    rebuild_derived_projections_streaming(&mut conn)?;
    let _ = conn.execute_batch("PRAGMA shrink_memory;");

    // Phase 3: Non-canonical terminal cursors, vectors, open_state, generation, audit, visibility.
    let (vector_count, mean_vec_pinned, projections_pending) = {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|err| {
            LogicalExportV2Error::storage("begin import phase 3 transaction", err)
        })?;

        // 4. Record non_canonical terminal cursors (from exported file + op_mutations/op_state/commit_timestamps
        //    not owned by canonical_nodes/canonical_edges, checked via SQL).
        import_non_canonical_terminal_cursors(
            &tx,
            container,
            row_count_of(FILE_NON_CANONICAL_TERMINAL_CURSORS),
        )?;

        // 5. Handle vectors (either default profile seed or `--reuse-vectors`).
        let (vec_count, pinned) = import_vectors_streaming(&tx, container, options)?;

        // 6. Synchronize `_fathomdb_open_state` (fresh tokens, policy, generation, closure sequence,
        //    required Inspector markers, omitting `vector_equivalence_verified_fingerprint`).
        let effective_max_closure = manifest.max_closure_sequence.max(max_imported_closure);
        synchronize_open_state_v2(&tx, manifest, effective_max_closure)?;

        // 7. Recompute projection cursor watermark across any erased/purged cursor gaps:
        //    every non-pending cursor below the first live canonical node lacking a terminal
        //    entry is already projected (or physically erased), so start at `first_pending - 1`
        //    (or `MAX(_fathomdb_projection_terminal.write_cursor)` when zero canonical nodes
        //    remain pending) and run `advance_projection_cursor`.
        let first_pending_canonical: Option<i64> = tx
            .query_row(
                "SELECT MIN(write_cursor) FROM (\
                     SELECT write_cursor FROM canonical_nodes \
                     WHERE write_cursor NOT IN (SELECT write_cursor FROM _fathomdb_projection_terminal) \
                     UNION ALL \
                     SELECT write_cursor FROM canonical_edges \
                     WHERE write_cursor NOT IN (SELECT write_cursor FROM _fathomdb_projection_terminal)\
                 )",
                [],
                |r| r.get(0),
            )
            .map_err(|err| {
                LogicalExportV2Error::storage("query first pending canonical cursor", err)
            })?;
        let base_cursor: u64 = match first_pending_canonical {
            Some(c) if c > 0 => (c - 1) as u64,
            _ => tx
                .query_row(
                    "SELECT COALESCE(MAX(write_cursor), 0) FROM _fathomdb_projection_terminal",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .map_err(|err| {
                    LogicalExportV2Error::storage("query max terminal projection cursor", err)
                })?
                .max(0) as u64,
        };
        store_projection_cursor(&tx, base_cursor)
            .map_err(|err| LogicalExportV2Error::storage("store base projection cursor", err))?;
        let _projection_cursor_after = advance_projection_cursor(&tx)
            .map_err(|err| LogicalExportV2Error::storage("advance projection cursor", err))?;
        let pending = connection_has_pending_projection_work(&tx)
            .map_err(|err| LogicalExportV2Error::storage("check pending projection work", err))?;

        // 8. Mark FTS sanitation clean & install serving projection generation.
        physical_erasure::mark_clean_in_tx(&tx)
            .map_err(|err| LogicalExportV2Error::storage("mark FTS sanitation clean", err))?;
        let serving_gen = projection_generation::install_restored_generation(&tx)
            .map_err(|err| LogicalExportV2Error::storage("install restored generation", err))?;

        // 9. Insert opt-in actuation receipts AFTER serving generation exists.
        if manifest.include_audit {
            import_actuation_receipts(
                &tx,
                container,
                row_count_of(FILE_ACTUATION_RECEIPTS),
                serving_gen.as_str(),
            )?;
            import_actuation_receipt_source_refs(
                &tx,
                container,
                row_count_of(FILE_ACTUATION_RECEIPT_SOURCE_REFS),
            )?;
        }

        // 10. Refresh visibility nonces (`coalescing = 0`, 64-char lower-hex).
        synchronize_visibility_state_v2(&tx)?;

        tx.commit().map_err(|err| {
            LogicalExportV2Error::storage("commit import phase 3 transaction", err)
        })?;
        (vec_count, pinned, pending)
    };

    // Restore canonical WAL journal mode before stage-final verification and promotion.
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|err| LogicalExportV2Error::storage("restore journal_mode=WAL", err))?;
    let _ = conn.execute_batch("PRAGMA shrink_memory;");

    // 11. Stage-final verification BEFORE closing and promoting `.import.part`.
    verify_staged_database_before_promote(&conn, part_path, options.auto_vacuum)?;
    drop(conn);

    // Unlink WAL/SHM sidecars of `.import.part` and fsync `.import.part`.
    let _ = fs::remove_file(sidecar_path(part_path, "-wal"));
    let _ = fs::remove_file(sidecar_path(part_path, "-shm"));
    // Open with write access (required by Windows FlushFileBuffers / File::sync_all)
    // and nofollow so a swapped symlink cannot be synced.
    let part_file = crate::open::open_regular_file_nofollow(part_path, true, false)
        .map_err(|err| LogicalExportV2Error::io("open staged db for fsync", err))?;
    part_file.sync_all().map_err(|err| LogicalExportV2Error::io("fsync staged db", err))?;

    Ok((vector_count, mean_vec_pinned, projections_pending))
}

fn verify_staged_database_before_promote(
    conn: &Connection,
    part_path: &Path,
    expected_auto_vacuum: ImportAutoVacuum,
) -> Result<(), LogicalExportV2Error> {
    let expected_av_code: i64 = match expected_auto_vacuum {
        ImportAutoVacuum::Incremental => 2,
        ImportAutoVacuum::None => 0,
    };
    let actual_av_code: i64 = conn
        .pragma_query_value(None, "auto_vacuum", |r| r.get(0))
        .map_err(|err| LogicalExportV2Error::storage("read PRAGMA auto_vacuum", err))?;
    if actual_av_code != expected_av_code {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("staged DB PRAGMA auto_vacuum={actual_av_code} != expected {expected_av_code}"),
        ));
    }

    vector_spans::validate(conn, None).map_err(|err| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("staged DB failed vector_spans validation: {err}"),
        )
    })?;
    let (busy, _log, _checkpointed): (i64, i64, i64) = conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|err| LogicalExportV2Error::storage("wal_checkpoint(TRUNCATE)", err))?;
    if busy != 0 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::LockHeld,
            format!("wal_checkpoint(TRUNCATE) reported busy={busy}"),
        ));
    }
    let part_wal = sidecar_path(part_path, "-wal");
    if let Ok(meta) = fs::symlink_metadata(&part_wal) {
        if meta.len() != 0 {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::Storage,
                format!("staged -wal was not truncated to 0 bytes (len={})", meta.len()),
            ));
        }
    }

    let fk_count: i64 = {
        let mut stmt = conn
            .prepare("PRAGMA foreign_key_check")
            .map_err(|err| LogicalExportV2Error::storage("prepare foreign_key_check", err))?;
        let mut rows = stmt
            .query([])
            .map_err(|err| LogicalExportV2Error::storage("run foreign_key_check", err))?;
        let mut count = 0;
        while rows
            .next()
            .map_err(|err| LogicalExportV2Error::storage("step foreign_key_check", err))?
            .is_some()
        {
            count += 1;
        }
        count
    };
    if fk_count != 0 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("PRAGMA foreign_key_check returned {fk_count} violation(s)"),
        ));
    }

    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(|err| LogicalExportV2Error::storage("PRAGMA integrity_check", err))?;
    if integrity != "ok" {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("PRAGMA integrity_check failed: {integrity}"),
        ));
    }

    if let Err(unclassified) = audit_schema_39_sqlite_master(conn) {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            format!("staged DB has unclassified tables: {}", unclassified.join(", ")),
        ));
    }

    for trigger in BUILTIN_NON_VISIBILITY_TRIGGERS {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'trigger' AND name = ?1)",
                [trigger],
                |r| r.get(0),
            )
            .map_err(|err| LogicalExportV2Error::storage("check built-in trigger", err))?;
        if !exists {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::DatabaseInvalid,
                format!("staged DB missing built-in trigger '{trigger}'"),
            ));
        }
    }

    let (nonce, gnonce, coalescing): (String, String, i64) = conn
        .query_row(
            "SELECT state_nonce, global_struct_nonce, coalescing \
             FROM _fathomdb_read_visibility_state WHERE singleton = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|err| {
            LogicalExportV2Error::storage("verify _fathomdb_read_visibility_state", err)
        })?;
    if !is_lower_hex_64(&nonce) || !is_lower_hex_64(&gnonce) || coalescing != 0 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::DatabaseInvalid,
            "staged DB failed read-visibility state validation",
        ));
    }
    Ok(())
}

// ── Streaming table importers ───────────────────────────────────────────────

fn import_projection_registry(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_PROJECTION_REGISTRY)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_projection_registry(\
                name, roles, fts_tokenizer, vector_embedder, vector_declared, source, \
                entity_class, vector_kinds\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .map_err(|err| {
            LogicalExportV2Error::storage("prepare _fathomdb_projection_registry", err)
        })?;
    stream_ndjson::<ProjectionRegistryExportRowV1, _>(
        reader.as_mut(),
        FILE_PROJECTION_REGISTRY,
        expected,
        |r| {
            stmt.execute(params![
                r.name,
                r.roles,
                r.fts_tokenizer,
                r.vector_embedder,
                r.vector_declared,
                r.source,
                r.entity_class,
                r.vector_kinds,
            ])
            .map_err(|err| {
                LogicalExportV2Error::import_sqlite("insert _fathomdb_projection_registry", err)
            })?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_vector_kinds(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_VECTOR_KINDS)?;
    let mut stmt = tx
        .prepare("INSERT INTO _fathomdb_vector_kinds(kind, profile, created_at) VALUES(?1, ?2, ?3)")
        .map_err(|err| LogicalExportV2Error::storage("prepare _fathomdb_vector_kinds", err))?;
    stream_ndjson::<VectorKindExportRowV1, _>(reader.as_mut(), FILE_VECTOR_KINDS, expected, |r| {
        stmt.execute(params![r.kind, r.profile, r.created_at]).map_err(|err| {
            LogicalExportV2Error::import_sqlite("insert _fathomdb_vector_kinds", err)
        })?;
        Ok(())
    })?;
    Ok(())
}

fn import_operational_collections(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_OPERATIONAL_COLLECTIONS)?;
    let mut stmt = tx
        .prepare(
            "INSERT OR REPLACE INTO operational_collections(\
                name, kind, schema_json, retention_json, format_version, created_at\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .map_err(|err| LogicalExportV2Error::storage("prepare operational_collections", err))?;
    stream_ndjson::<OperationalCollectionExportRowV1, _>(
        reader.as_mut(),
        FILE_OPERATIONAL_COLLECTIONS,
        expected,
        |r| {
            stmt.execute(params![
                r.name,
                r.kind,
                r.schema_json,
                r.retention_json,
                r.format_version,
                r.created_at,
            ])
            .map_err(|err| {
                LogicalExportV2Error::import_sqlite("insert operational_collections", err)
            })?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_canonical_nodes(
    conn: &mut Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    const MAX_BATCH_BYTES: usize = 1024 * 1024;
    const MAX_BATCH_ROWS: usize = 64;

    let mut reader = container.open_stream(FILE_CANONICAL_NODES)?;
    conn.execute_batch("BEGIN IMMEDIATE")
        .map_err(|err| LogicalExportV2Error::storage("begin canonical_nodes batch", err))?;
    let mut batch_rows = 0usize;
    let mut batch_bytes = 0usize;
    let res = stream_ndjson::<CanonicalNodeExportRowV1, _>(
        reader.as_mut(),
        FILE_CANONICAL_NODES,
        expected,
        |r| {
            if r.write_cursor <= 0 || r.importance.is_some_and(|v| !v.is_finite()) {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    "invalid canonical_nodes write_cursor or non-finite importance",
                ));
            }
            let body_len = r.body.len();
            {
                let mut stmt = conn
                    .prepare_cached(
                        "INSERT INTO canonical_nodes(\
                            write_cursor, kind, body, source_id, logical_id, superseded_at, row_kind, \
                            importance, state, reason, valid_from, valid_until, properties, scope\
                         ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                    )
                    .map_err(|err| LogicalExportV2Error::storage("prepare canonical_nodes", err))?;
                stmt.execute(params![
                    r.write_cursor,
                    r.kind,
                    r.body,
                    r.source_id,
                    r.logical_id,
                    r.superseded_at,
                    r.row_kind,
                    r.importance,
                    r.state,
                    r.reason,
                    r.valid_from,
                    r.valid_until,
                    r.properties,
                    r.scope,
                ])
                .map_err(|err| {
                    LogicalExportV2Error::import_sqlite("insert canonical_nodes", err)
                })?;
            }
            batch_rows += 1;
            batch_bytes = batch_bytes.saturating_add(body_len);
            if batch_rows >= MAX_BATCH_ROWS || batch_bytes >= MAX_BATCH_BYTES {
                conn.execute_batch("COMMIT; PRAGMA shrink_memory; BEGIN IMMEDIATE").map_err(
                    |err| LogicalExportV2Error::storage("rotate canonical_nodes batch", err),
                )?;
                batch_rows = 0;
                batch_bytes = 0;
            }
            Ok(())
        },
    );
    match res {
        Ok(_) => {
            conn.execute_batch("COMMIT; PRAGMA shrink_memory;")
                .map_err(|err| LogicalExportV2Error::storage("commit canonical_nodes", err))?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

fn import_canonical_edges(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_CANONICAL_EDGES)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO canonical_edges(\
                write_cursor, kind, from_id, to_id, source_id, logical_id, superseded_at, \
                body, t_valid, t_invalid, confidence, extractor_model_id, temporal_fallback, \
                properties, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        )
        .map_err(|err| LogicalExportV2Error::storage("prepare canonical_edges", err))?;
    stream_ndjson::<CanonicalEdgeExportRowV1, _>(
        reader.as_mut(),
        FILE_CANONICAL_EDGES,
        expected,
        |r| {
            if r.write_cursor <= 0 || r.confidence.is_some_and(|v| !v.is_finite()) {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    "invalid canonical_edges write_cursor or non-finite confidence",
                ));
            }
            stmt.execute(params![
                r.write_cursor,
                r.kind,
                r.from_id,
                r.to_id,
                r.source_id,
                r.logical_id,
                r.superseded_at,
                r.body,
                r.t_valid,
                r.t_invalid,
                r.confidence,
                r.extractor_model_id,
                r.temporal_fallback,
                r.properties,
                r.scope,
            ])
            .map_err(|err| LogicalExportV2Error::import_sqlite("insert canonical_edges", err))?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_operational_mutations(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_OPERATIONAL_MUTATIONS)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO operational_mutations(\
                id, collection_name, record_key, op_kind, payload_json, schema_id, \
                write_cursor, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .map_err(|err| LogicalExportV2Error::storage("prepare operational_mutations", err))?;
    stream_ndjson::<OperationalMutationExportRowV1, _>(
        reader.as_mut(),
        FILE_OPERATIONAL_MUTATIONS,
        expected,
        |r| {
            if r.collection_name == ERASURE_PENDING_REDACTION_COLLECTION {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::PendingErasure,
                    "archive contains pending telemetry redaction mutations",
                ));
            }
            if r.id <= 0 || r.write_cursor <= 0 {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    "operational_mutations id and write_cursor must be positive",
                ));
            }
            stmt.execute(params![
                r.id,
                r.collection_name,
                r.record_key,
                r.op_kind,
                r.payload_json,
                r.schema_id,
                r.write_cursor,
                r.scope,
            ])
            .map_err(|err| {
                LogicalExportV2Error::import_sqlite("insert operational_mutations", err)
            })?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_operational_state(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_OPERATIONAL_STATE)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO operational_state(\
                collection_name, record_key, payload_json, schema_id, write_cursor, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .map_err(|err| LogicalExportV2Error::storage("prepare operational_state", err))?;
    stream_ndjson::<OperationalStateExportRowV1, _>(
        reader.as_mut(),
        FILE_OPERATIONAL_STATE,
        expected,
        |r| {
            if r.write_cursor <= 0 {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    "operational_state.write_cursor must be positive",
                ));
            }
            stmt.execute(params![
                r.collection_name,
                r.record_key,
                r.payload_json,
                r.schema_id,
                r.write_cursor,
                r.scope,
            ])
            .map_err(|err| LogicalExportV2Error::import_sqlite("insert operational_state", err))?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_artifact_revisions(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_ARTIFACT_REVISIONS)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_artifact_revisions(\
                schema_version, revision_id, artifact_class, write_cursor, artifact_role, \
                completeness, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .map_err(|err| {
            LogicalExportV2Error::storage("prepare _fathomdb_artifact_revisions", err)
        })?;
    stream_ndjson::<ArtifactRevisionExportRowV1, _>(
        reader.as_mut(),
        FILE_ARTIFACT_REVISIONS,
        expected,
        |r| {
            stmt.execute(params![
                r.schema_version,
                r.revision_id,
                r.artifact_class,
                r.write_cursor,
                r.artifact_role,
                r.completeness,
                r.scope,
            ])
            .map_err(|err| {
                LogicalExportV2Error::import_sqlite("insert _fathomdb_artifact_revisions", err)
            })?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_source_versions(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_SOURCE_VERSIONS)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_source_versions(\
                schema_version, source_id, source_version_id, source_revision_id, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5)",
        )
        .map_err(|err| LogicalExportV2Error::storage("prepare _fathomdb_source_versions", err))?;
    stream_ndjson::<SourceVersionExportRowV1, _>(
        reader.as_mut(),
        FILE_SOURCE_VERSIONS,
        expected,
        |r| {
            stmt.execute(params![
                r.schema_version,
                r.source_id,
                r.source_version_id,
                r.source_revision_id,
                r.scope,
            ])
            .map_err(|err| {
                LogicalExportV2Error::import_sqlite("insert _fathomdb_source_versions", err)
            })?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_source_links(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_SOURCE_LINKS)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_source_links(\
                schema_version, artifact_revision_id, source_id, source_version_id, \
                source_revision_id, locator_kind, start_byte, end_byte, hash_algorithm, \
                hash_digest, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .map_err(|err| LogicalExportV2Error::storage("prepare _fathomdb_source_links", err))?;
    stream_ndjson::<SourceLinkExportRowV1, _>(reader.as_mut(), FILE_SOURCE_LINKS, expected, |r| {
        stmt.execute(params![
            r.schema_version,
            r.artifact_revision_id,
            r.source_id,
            r.source_version_id,
            r.source_revision_id,
            r.locator_kind,
            r.start_byte,
            r.end_byte,
            r.hash_algorithm,
            r.hash_digest,
            r.scope,
        ])
        .map_err(|err| LogicalExportV2Error::import_sqlite("insert _fathomdb_source_links", err))?;
        Ok(())
    })?;
    Ok(())
}

fn import_source_dependencies(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
    dependency_generation: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_SOURCE_DEPENDENCIES)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_source_dependencies(\
                schema_version, dependency_id, derived_revision_id, \
                registered_dependency_generation, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5)",
        )
        .map_err(|err| {
            LogicalExportV2Error::storage("prepare _fathomdb_source_dependencies", err)
        })?;
    stream_ndjson::<SourceDependencyExportRowV1, _>(
        reader.as_mut(),
        FILE_SOURCE_DEPENDENCIES,
        expected,
        |r| {
            if r.registered_dependency_generation <= 0
                || (r.registered_dependency_generation as u64) > dependency_generation
            {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    "source_dependencies.registered_dependency_generation exceeds manifest dependency_generation",
                ));
            }
            stmt.execute(params![
                r.schema_version,
                r.dependency_id,
                r.derived_revision_id,
                r.registered_dependency_generation,
                r.scope,
            ])
            .map_err(|err| {
                LogicalExportV2Error::import_sqlite("insert _fathomdb_source_dependencies", err)
            })?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_commit_timestamps(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_COMMIT_TIMESTAMPS)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_commit_timestamps(write_cursor, committed_at_ms) VALUES(?1, ?2)",
        )
        .map_err(|err| LogicalExportV2Error::storage("prepare _fathomdb_commit_timestamps", err))?;
    stream_ndjson::<CommitTimestampExportRowV1, _>(
        reader.as_mut(),
        FILE_COMMIT_TIMESTAMPS,
        expected,
        |r| {
            if r.write_cursor <= 0 {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    "_fathomdb_commit_timestamps.write_cursor must be positive",
                ));
            }
            stmt.execute(params![r.write_cursor, r.committed_at_ms]).map_err(|err| {
                LogicalExportV2Error::import_sqlite("insert _fathomdb_commit_timestamps", err)
            })?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_dependency_closures(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<u64, LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_DEPENDENCY_CLOSURES)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_dependency_closures(\
                schema_version, closure_operation_id, root_kind, root_value, cause, \
                effective_at_epoch_s, admitted_write_boundary, admitted_dependency_generation, \
                closure_sequence, retry_fingerprint, phase, affected_count, blocker_code, \
                structural_proof_write_boundary, proof_json, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        )
        .map_err(|err| {
            LogicalExportV2Error::storage("prepare _fathomdb_dependency_closures", err)
        })?;
    let mut max_seq: u64 = 0;
    stream_ndjson::<DependencyClosureExportRowV1, _>(
        reader.as_mut(),
        FILE_DEPENDENCY_CLOSURES,
        expected,
        |r| {
            if matches!(r.cause.as_str(), "purged" | "source_erased") && r.phase != "complete" {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::PendingErasure,
                    "archive contains non-complete physical dependency closure",
                ));
            }
            max_seq = max_seq.max(r.closure_sequence.max(0) as u64);
            stmt.execute(params![
                r.schema_version,
                r.closure_operation_id,
                r.root_kind,
                r.root_value,
                r.cause,
                r.effective_at_epoch_s,
                r.admitted_write_boundary,
                r.admitted_dependency_generation,
                r.closure_sequence,
                r.retry_fingerprint,
                r.phase,
                r.affected_count,
                r.blocker_code,
                r.structural_proof_write_boundary,
                r.proof_json,
                r.scope,
            ])
            .map_err(|err| {
                LogicalExportV2Error::import_sqlite("insert _fathomdb_dependency_closures", err)
            })?;
            Ok(())
        },
    )?;
    Ok(max_seq)
}

fn import_actuation_receipts(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
    serving_generation_id: &str,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_ACTUATION_RECEIPTS)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_actuation_receipts(\
                operation_id, schema_version, request_sha256, operations_count, outcome, \
                refused_operation_index, refused_field_path, reason_codes_json, \
                affected_revision_ids_json, resulting_write_boundary, \
                resulting_dependency_generation, pending_projection_write_cursors_json, \
                closure_operation_ids_json, projection_generation_id, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        )
        .map_err(|err| {
            LogicalExportV2Error::storage("prepare _fathomdb_actuation_receipts", err)
        })?;
    stream_ndjson::<ActuationReceiptExportRowV1, _>(
        reader.as_mut(),
        FILE_ACTUATION_RECEIPTS,
        expected,
        |r| {
            let rebound_gen = r.projection_generation_id.as_ref().map(|_| serving_generation_id);
            stmt.execute(params![
                r.operation_id,
                r.schema_version,
                r.request_sha256,
                r.operations_count,
                r.outcome,
                r.refused_operation_index,
                r.refused_field_path,
                r.reason_codes_json,
                r.affected_revision_ids_json,
                r.resulting_write_boundary,
                r.resulting_dependency_generation,
                r.pending_projection_write_cursors_json,
                r.closure_operation_ids_json,
                rebound_gen,
                r.scope,
            ])
            .map_err(|err| {
                LogicalExportV2Error::import_sqlite("insert _fathomdb_actuation_receipts", err)
            })?;
            Ok(())
        },
    )?;
    Ok(())
}

fn import_actuation_receipt_source_refs(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_ACTUATION_RECEIPT_SOURCE_REFS)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_actuation_receipt_source_refs(\
                operation_id, schema_version, ref_kind, ref_value, scope\
             ) VALUES(?1, ?2, ?3, ?4, ?5)",
        )
        .map_err(|err| {
            LogicalExportV2Error::storage("prepare _fathomdb_actuation_receipt_source_refs", err)
        })?;
    stream_ndjson::<ActuationReceiptSourceRefExportRowV1, _>(
        reader.as_mut(),
        FILE_ACTUATION_RECEIPT_SOURCE_REFS,
        expected,
        |r| {
            stmt.execute(params![
                r.operation_id,
                r.schema_version,
                r.ref_kind,
                r.ref_value,
                r.scope,
            ])
            .map_err(|err| {
                LogicalExportV2Error::import_sqlite(
                    "insert _fathomdb_actuation_receipt_source_refs",
                    err,
                )
            })?;
            Ok(())
        },
    )?;
    Ok(())
}

/// Stream-rebuild FTS5 / attribute / property projections directly from SQLite cursors
/// using `LIMIT 1` keyset streaming and bounded micro-transactions (`<= 16` rows or `<= 1 MiB`
/// body bytes per commit) so both row memory and FTS5 inverted-index segments stay strictly
/// bounded under `16 MiB` RSS even when canonical rows contain multi-hundred-KiB bodies.
fn rebuild_derived_projections_streaming(
    conn: &mut Connection,
) -> Result<(), LogicalExportV2Error> {
    const MAX_BATCH_ROWS: usize = 16;
    const MAX_BATCH_BYTES: usize = 1024 * 1024;

    let registry = load_projection_registry(conn).map_err(|err| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!("load projection registry from imported archive: {err}"),
        )
    })?;
    let now_epoch = current_epoch_seconds();

    let mut last_node_cursor: i64 = 0;
    loop {
        let mut batch_rows = 0usize;
        let mut batch_bytes = 0usize;
        let mut done = false;
        {
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|err| LogicalExportV2Error::storage("begin node projection batch", err))?;
            while batch_rows < MAX_BATCH_ROWS && batch_bytes < MAX_BATCH_BYTES {
                let next_node: Option<(u64, String, String, RowKind, bool, Option<PropertyMap>)> = {
                    let mut stmt = tx
                        .prepare_cached(
                            "SELECT write_cursor, kind, body, row_kind, superseded_at, state, properties \
                             FROM canonical_nodes \
                             WHERE write_cursor > ?1 \
                             ORDER BY write_cursor ASC LIMIT 1",
                        )
                        .map_err(|err| {
                            LogicalExportV2Error::storage("prepare node projection step", err)
                        })?;
                    let mut rows = stmt.query([last_node_cursor]).map_err(|err| {
                        LogicalExportV2Error::storage("query node projection step", err)
                    })?;
                    if let Some(row) = rows
                        .next()
                        .map_err(|err| LogicalExportV2Error::storage("step node projection", err))?
                    {
                        let cursor: i64 = row
                            .get(0)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("cursor", e))?;
                        let kind: String = row
                            .get(1)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("kind", e))?;
                        let body: String = row
                            .get(2)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("body", e))?;
                        let rk_str: String = row
                            .get(3)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("row_kind", e))?;
                        let row_kind = match rk_str.as_str() {
                            "leaf" => RowKind::Leaf,
                            "coverage" => RowKind::Coverage,
                            "graph" => RowKind::Graph,
                            _ => {
                                return Err(LogicalExportV2Error::new(
                                    LogicalExportV2ErrorCode::MalformedArchive,
                                    format!("invalid canonical_nodes.row_kind '{rk_str}'"),
                                ));
                            }
                        };
                        let superseded_at: Option<i64> = row
                            .get(4)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("superseded_at", e))?;
                        let state: String = row
                            .get(5)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("state", e))?;
                        let properties = decode_properties_row_col(row, 6).map_err(|e| {
                            LogicalExportV2Error::new(
                                LogicalExportV2ErrorCode::MalformedArchive,
                                format!("decode node properties: {e}"),
                            )
                        })?;
                        let attr_projected = superseded_at.is_none() && state == "active";
                        last_node_cursor = cursor;
                        Some((cursor as u64, kind, body, row_kind, attr_projected, properties))
                    } else {
                        None
                    }
                };
                let Some((cursor, kind, body, row_kind, attr_projected, properties)) = next_node
                else {
                    done = true;
                    break;
                };
                batch_rows += 1;
                batch_bytes = batch_bytes.saturating_add(body.len());
                let eligible =
                    dependency_closure::projection_owner_is_eligible_at(&tx, cursor, now_epoch)
                        .map_err(|err| {
                            LogicalExportV2Error::storage("check node projection eligibility", err)
                        })?;
                if !eligible {
                    continue;
                }
                project_canonical_node_row(
                    &tx,
                    cursor,
                    &kind,
                    &body,
                    row_kind,
                    ProjectionPass::Write,
                    attr_projected,
                    properties.as_ref(),
                    Some(&registry),
                    None,
                    None,
                    None,
                    None,
                )
                .map_err(|err| {
                    LogicalExportV2Error::import_sqlite("project canonical node", err)
                })?;
            }
            tx.commit().map_err(|err| {
                LogicalExportV2Error::storage("commit node projection batch", err)
            })?;
        }
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA shrink_memory;");
        if done {
            break;
        }
    }

    struct EdgeRebuildRow {
        cursor: u64,
        kind: String,
        body: Option<String>,
        superseded_at: Option<i64>,
        properties: Option<PropertyMap>,
    }
    let mut last_edge_cursor: i64 = 0;
    loop {
        let mut batch_rows = 0usize;
        let mut batch_bytes = 0usize;
        let mut done = false;
        {
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|err| LogicalExportV2Error::storage("begin edge projection batch", err))?;
            while batch_rows < MAX_BATCH_ROWS && batch_bytes < MAX_BATCH_BYTES {
                let next_edge: Option<EdgeRebuildRow> = {
                    let mut stmt = tx
                        .prepare_cached(
                            "SELECT write_cursor, kind, body, superseded_at, properties \
                             FROM canonical_edges \
                             WHERE write_cursor > ?1 \
                             ORDER BY write_cursor ASC LIMIT 1",
                        )
                        .map_err(|err| {
                            LogicalExportV2Error::storage("prepare edge projection step", err)
                        })?;
                    let mut rows = stmt.query([last_edge_cursor]).map_err(|err| {
                        LogicalExportV2Error::storage("query edge projection step", err)
                    })?;
                    if let Some(row) = rows
                        .next()
                        .map_err(|err| LogicalExportV2Error::storage("step edge projection", err))?
                    {
                        let cursor: i64 = row
                            .get(0)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("cursor", e))?;
                        let kind: String = row
                            .get(1)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("kind", e))?;
                        let body: Option<String> = row
                            .get(2)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("body", e))?;
                        let superseded_at: Option<i64> = row
                            .get(3)
                            .map_err(|e| LogicalExportV2Error::import_sqlite("superseded_at", e))?;
                        let properties = decode_properties_row_col(row, 4).map_err(|e| {
                            LogicalExportV2Error::new(
                                LogicalExportV2ErrorCode::MalformedArchive,
                                format!("decode edge properties: {e}"),
                            )
                        })?;
                        last_edge_cursor = cursor;
                        Some(EdgeRebuildRow {
                            cursor: cursor as u64,
                            kind,
                            body,
                            superseded_at,
                            properties,
                        })
                    } else {
                        None
                    }
                };
                let Some(row) = next_edge else {
                    done = true;
                    break;
                };
                batch_rows += 1;
                batch_bytes = batch_bytes.saturating_add(row.body.as_ref().map_or(0, String::len));
                let eligible =
                    dependency_closure::projection_owner_is_eligible_at(&tx, row.cursor, now_epoch)
                        .map_err(|err| {
                            LogicalExportV2Error::storage("check edge projection eligibility", err)
                        })?;
                if !eligible {
                    continue;
                }
                project_canonical_edge_row(
                    &tx,
                    row.cursor,
                    &row.kind,
                    row.body.as_deref(),
                    ProjectionPass::Write,
                    row.properties.as_ref(),
                    row.superseded_at.is_none(),
                    Some(&registry),
                    None,
                    None,
                )
                .map_err(|err| {
                    LogicalExportV2Error::import_sqlite("project canonical edge", err)
                })?;
            }
            tx.commit().map_err(|err| {
                LogicalExportV2Error::storage("commit edge projection batch", err)
            })?;
        }
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA shrink_memory;");
        if done {
            break;
        }
    }

    Ok(())
}

fn cursor_is_canonical(tx: &Connection, write_cursor: i64) -> Result<bool, LogicalExportV2Error> {
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(\
                SELECT 1 FROM canonical_nodes WHERE write_cursor = ?1 \
                UNION ALL \
                SELECT 1 FROM canonical_edges WHERE write_cursor = ?1\
             )",
            [write_cursor],
            |r| r.get(0),
        )
        .map_err(|err| LogicalExportV2Error::storage("check canonical cursor ownership", err))?;
    Ok(exists)
}

fn import_non_canonical_terminal_cursors(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
) -> Result<(), LogicalExportV2Error> {
    let mut reader = container.open_stream(FILE_NON_CANONICAL_TERMINAL_CURSORS)?;
    stream_ndjson::<NonCanonicalTerminalCursorRowV2, _>(
        reader.as_mut(),
        FILE_NON_CANONICAL_TERMINAL_CURSORS,
        expected,
        |r| {
            if r.write_cursor <= 0 {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    "non_canonical_terminal_cursors.write_cursor must be positive",
                ));
            }
            if !cursor_is_canonical(tx, r.write_cursor)? {
                record_projection_terminal(
                    tx,
                    r.write_cursor as u64,
                    "up_to_date",
                    ProjectionTerminalOwnerKind::NonCanonical,
                )
                .map_err(|err| {
                    LogicalExportV2Error::storage("record non_canonical terminal cursor", err)
                })?;
            }
            Ok(())
        },
    )?;

    // Also record non-canonical write cursors from operational_mutations, operational_state,
    // and _fathomdb_commit_timestamps via SQL (zero BTreeSet in RAM).
    for sql in [
        "SELECT DISTINCT write_cursor FROM operational_mutations \
         WHERE write_cursor NOT IN (SELECT write_cursor FROM canonical_nodes) \
           AND write_cursor NOT IN (SELECT write_cursor FROM canonical_edges) \
         ORDER BY write_cursor ASC",
        "SELECT DISTINCT write_cursor FROM operational_state \
         WHERE write_cursor NOT IN (SELECT write_cursor FROM canonical_nodes) \
           AND write_cursor NOT IN (SELECT write_cursor FROM canonical_edges) \
         ORDER BY write_cursor ASC",
        "SELECT DISTINCT write_cursor FROM _fathomdb_commit_timestamps \
         WHERE write_cursor NOT IN (SELECT write_cursor FROM canonical_nodes) \
           AND write_cursor NOT IN (SELECT write_cursor FROM canonical_edges) \
         ORDER BY write_cursor ASC",
    ] {
        let mut stmt = tx.prepare(sql).map_err(|err| {
            LogicalExportV2Error::storage("prepare non-canonical cursor scan", err)
        })?;
        let mut rows = stmt
            .query([])
            .map_err(|err| LogicalExportV2Error::storage("query non-canonical cursors", err))?;
        while let Some(row) = rows
            .next()
            .map_err(|err| LogicalExportV2Error::storage("step non-canonical cursors", err))?
        {
            let cursor: i64 =
                row.get(0).map_err(|err| LogicalExportV2Error::storage("read cursor", err))?;
            if cursor > 0 {
                record_projection_terminal(
                    tx,
                    cursor as u64,
                    "up_to_date",
                    ProjectionTerminalOwnerKind::NonCanonical,
                )
                .map_err(|err| {
                    LogicalExportV2Error::storage("record derived non_canonical terminal", err)
                })?;
            }
        }
    }
    Ok(())
}

fn import_vectors_streaming(
    tx: &Connection,
    container: &VerifiedContainer,
    options: &LogicalImportV2Options,
) -> Result<(u64, bool), LogicalExportV2Error> {
    tx.execute("DELETE FROM _fathomdb_embed_probe", [])
        .map_err(|err| LogicalExportV2Error::storage("clear _fathomdb_embed_probe", err))?;

    let manifest = container.manifest();

    // Case 1: default (no `--reuse-vectors`). Seed default embedder profile & empty vector_default.
    if !options.reuse_vectors {
        let def = default_embedder_identity();
        tx.execute(
            "INSERT OR REPLACE INTO _fathomdb_embedder_profiles(profile, name, revision, dimension, mean_vec) \
             VALUES(?1, ?2, ?3, ?4, NULL)",
            params![DEFAULT_VECTOR_PROFILE, def.name, def.revision, def.dimension],
        )
        .map_err(|err| LogicalExportV2Error::storage("seed default embedder profile", err))?;
        ensure_vector_partition(tx, def.dimension)
            .map_err(|err| LogicalExportV2Error::storage("ensure vector_default", err))?;
        reconcile_vector_attr_columns(tx, def.dimension)
            .map_err(|err| LogicalExportV2Error::storage("reconcile vector attr columns", err))?;
        return Ok((0, false));
    }

    // Case 2: `--reuse-vectors`.
    let vec_count =
        manifest.files.iter().find(|f| f.path == FILE_VECTORS_BIN).map_or(0, |f| f.row_count);
    let probe_count =
        manifest.files.iter().find(|f| f.path == FILE_EMBED_PROBE).map_or(0, |f| f.row_count);

    if vec_count == 0 {
        let identity = match &manifest.embedder_identity {
            Some(id) => EmbedderIdentity::new(id.name.clone(), id.revision.clone(), id.dimension),
            None => default_embedder_identity(),
        };
        tx.execute(
            "INSERT OR REPLACE INTO _fathomdb_embedder_profiles(profile, name, revision, dimension, mean_vec) \
             VALUES(?1, ?2, ?3, ?4, NULL)",
            params![DEFAULT_VECTOR_PROFILE, identity.name, identity.revision, identity.dimension],
        )
        .map_err(|err| LogicalExportV2Error::storage("seed empty-vector embedder profile", err))?;
        ensure_vector_partition(tx, identity.dimension)
            .map_err(|err| LogicalExportV2Error::storage("ensure vector_default", err))?;
        reconcile_vector_attr_columns(tx, identity.dimension)
            .map_err(|err| LogicalExportV2Error::storage("reconcile vector attr columns", err))?;
        if probe_count > 0 {
            import_embed_probes(tx, container, probe_count, &identity)?;
        }
        return Ok((0, false));
    }

    let id_meta = manifest.embedder_identity.as_ref().ok_or_else(|| {
        LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            "missing embedder_identity for non-empty vectors",
        )
    })?;
    let identity =
        EmbedderIdentity::new(id_meta.name.clone(), id_meta.revision.clone(), id_meta.dimension);
    let dim = identity.dimension as usize;
    let bytes_per_vec = dim * 4;

    // Pass A: stream vectors.f32.bin to validate all finite floats & compute online MeanAccumulator.
    let should_pin_mean =
        identity_requires_mean_centering(&identity) && vec_count >= MEAN_VEC_PIN_THRESHOLD;
    let mut acc = if should_pin_mean { Some(MeanAccumulator::new(dim)) } else { None };
    {
        let mut bin_reader = container.open_stream(FILE_VECTORS_BIN)?;
        let mut vec_buf = vec![0u8; bytes_per_vec];
        for idx in 0..vec_count {
            bin_reader.read_exact(&mut vec_buf).map_err(|_| {
                LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    format!("truncated vectors.f32.bin at vector {idx}"),
                )
            })?;
            let floats = decode_vector_blob(&vec_buf);
            if floats.iter().any(|v| !v.is_finite()) {
                return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::MalformedArchive,
                    format!("vectors.f32.bin contains non-finite float at vector {idx}"),
                ));
            }
            if let Some(a) = acc.as_mut() {
                a.add(&floats);
            }
        }
    }
    let derived_mean: Option<Vec<f32>> = acc.map(|a| a.materialize());
    let mean_blob: Option<Vec<u8>> = derived_mean.as_deref().map(encode_vector_blob);

    tx.execute(
        "INSERT OR REPLACE INTO _fathomdb_embedder_profiles(profile, name, revision, dimension, mean_vec) \
         VALUES(?1, ?2, ?3, ?4, ?5)",
        params![DEFAULT_VECTOR_PROFILE, identity.name, identity.revision, identity.dimension, mean_blob],
    )
    .map_err(|err| LogicalExportV2Error::storage("write _fathomdb_embedder_profiles", err))?;

    if let Some(existing_dim) = vector_partition_dimension(tx)
        .map_err(|err| LogicalExportV2Error::storage("inspect vector_default dim", err))?
    {
        if existing_dim != identity.dimension {
            tx.execute_batch(&format!("DROP TABLE {DEFAULT_VECTOR_PARTITION};")).map_err(
                |err| LogicalExportV2Error::storage("drop mismatched vector_default", err),
            )?;
        }
    }
    ensure_vector_partition(tx, identity.dimension)
        .map_err(|err| LogicalExportV2Error::storage("ensure vector_default", err))?;
    reconcile_vector_attr_columns(tx, identity.dimension)
        .map_err(|err| LogicalExportV2Error::storage("reconcile vector attr columns", err))?;

    // Pass B: lockstep stream of vectors.f32.bin + vector_rows.ndjson + vector_spans.ndjson.
    let mut bin_reader = container.open_stream(FILE_VECTORS_BIN)?;
    let mut rows_reader = container.open_stream(FILE_VECTOR_ROWS)?;
    let mut spans_reader = container.open_stream(FILE_VECTOR_SPANS)?;

    let mut vec_buf = vec![0u8; bytes_per_vec];
    let mut row_line = Vec::with_capacity(512);
    let mut span_line = Vec::with_capacity(512);
    let mut prev_rowid: Option<i64> = None;

    let mut node_owner_stmt = tx
        .prepare(
            "SELECT kind, row_kind, body, properties FROM canonical_nodes WHERE write_cursor = ?1",
        )
        .map_err(|err| LogicalExportV2Error::storage("prepare vector node owner lookup", err))?;
    let mut edge_owner_stmt = tx
        .prepare("SELECT body, properties FROM canonical_edges WHERE write_cursor = ?1")
        .map_err(|err| LogicalExportV2Error::storage("prepare vector edge owner lookup", err))?;
    let now_epoch = current_epoch_seconds();

    for idx in 0..vec_count {
        bin_reader.read_exact(&mut vec_buf).map_err(|_| {
            LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("truncated vectors.f32.bin on Pass B at vector {idx}"),
            )
        })?;
        row_line.clear();
        let rn = read_bounded_line(
            rows_reader.as_mut(),
            &mut row_line,
            MAX_NDJSON_LINE_BYTES,
            FILE_VECTOR_ROWS,
        )?;
        if rn == 0 || !row_line.ends_with(b"\n") {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("vector_rows.ndjson ended prematurely at index {idx}"),
            ));
        }
        row_line.pop();
        let vr: VectorRowExportV2 = serde_json::from_slice(&row_line).map_err(|err| {
            LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("vector_rows.ndjson decode error at index {idx}: {err}"),
            )
        })?;

        span_line.clear();
        let sn = read_bounded_line(
            spans_reader.as_mut(),
            &mut span_line,
            MAX_NDJSON_LINE_BYTES,
            FILE_VECTOR_SPANS,
        )?;
        if sn == 0 || !span_line.ends_with(b"\n") {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("vector_spans.ndjson ended prematurely at index {idx}"),
            ));
        }
        span_line.pop();
        let vs: VectorSpanExportV2 = serde_json::from_slice(&span_line).map_err(|err| {
            LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("vector_spans.ndjson decode error at index {idx}: {err}"),
            )
        })?;

        if vr.rowid <= 0
            || vr.write_cursor == 0
            || vr.write_cursor > i64::MAX as u64
            || vr.rowid != vr.write_cursor as i64
            || vs.vector_rowid != vr.rowid
            || vs.write_cursor != vr.write_cursor
            || prev_rowid.is_some_and(|p| vr.rowid <= p)
        {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("vector row/span alignment or ordering violation at rowid {}", vr.rowid),
            ));
        }
        prev_rowid = Some(vr.rowid);

        let source_type = resolve_source_type_on(tx, &vr.kind).map_err(|_| {
            LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("vector kind '{}' is not enrolled in _fathomdb_vector_kinds", vr.kind),
            )
        })?;

        let (owner_body, owner_props): (String, Option<PropertyMap>) = if source_type == "edge_fact"
        {
            let edge_opt: Option<(Option<String>, Option<PropertyMap>)> = edge_owner_stmt
                .query_row([vr.write_cursor as i64], |row| {
                    Ok((row.get::<_, Option<String>>(0)?, decode_properties_row_col(row, 1)?))
                })
                .optional()
                .map_err(|err| LogicalExportV2Error::storage("query vector edge owner", err))?;
            match edge_opt {
                Some((Some(body), props)) => (body, props),
                _ => {
                    return Err(LogicalExportV2Error::new(
                        LogicalExportV2ErrorCode::MalformedArchive,
                        format!(
                            "edge vector row {} references missing or body-less canonical_edges write_cursor {}",
                            vr.rowid, vr.write_cursor
                        ),
                    ));
                }
            }
        } else {
            let node_opt: Option<(String, String, String, Option<PropertyMap>)> = node_owner_stmt
                .query_row([vr.write_cursor as i64], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        decode_properties_row_col(row, 3)?,
                    ))
                })
                .optional()
                .map_err(|err| LogicalExportV2Error::storage("query vector node owner", err))?;
            match node_opt {
                Some((kind, row_kind, body, props)) if kind == vr.kind && row_kind != "graph" => {
                    (body, props)
                }
                _ => {
                    return Err(LogicalExportV2Error::new(
                        LogicalExportV2ErrorCode::MalformedArchive,
                        format!(
                            "node vector row {} does not match eligible non-graph canonical_nodes owner at write_cursor {}",
                            vr.rowid, vr.write_cursor
                        ),
                    ));
                }
            }
        };

        let eligible =
            dependency_closure::projection_owner_is_eligible_at(tx, vr.write_cursor, now_epoch)
                .map_err(|err| {
                    LogicalExportV2Error::storage("check vector owner eligibility", err)
                })?;
        if !eligible {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!(
                    "vector row {} references closure-ineligible write_cursor {}",
                    vr.rowid, vr.write_cursor
                ),
            ));
        }

        if vs.window_number != 0
            || vs.byte_start != 0
            || vs.body_length != owner_body.len() as i64
            || vs.byte_end.is_some_and(|end| {
                end < vs.byte_start
                    || end > vs.body_length
                    || !owner_body.is_char_boundary(end as usize)
            })
        {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!("invalid vector span bounds or UTF-8 boundary at rowid {}", vr.rowid),
            ));
        }
        let (lifecycle, valid_from, valid_until, scope) =
            vector_eligibility_and_scope_for_cursor(tx, vr.write_cursor as i64)
                .map_err(|err| LogicalExportV2Error::storage("compute vector eligibility", err))?;
        let (cols_sql, ph_sql, attr_vals) =
            vector_attr_insert_fragments(tx, &owner_body, owner_props.as_ref(), 11).map_err(
                |err| LogicalExportV2Error::storage("extract vector attr fragments", err),
            )?;

        let floats = decode_vector_blob(&vec_buf);
        let bin_input_blob = match &derived_mean {
            Some(mean) => encode_vector_blob(&subtract_mean(&floats, mean)),
            None => vec_buf.clone(),
        };

        tx.execute(
            "INSERT INTO _fathomdb_vector_rows(rowid, kind, write_cursor) VALUES(?1, ?2, ?3)",
            params![vr.rowid, vr.kind, vr.write_cursor],
        )
        .map_err(|err| LogicalExportV2Error::import_sqlite("insert _fathomdb_vector_rows", err))?;

        tx.execute(
            "INSERT INTO _fathomdb_vector_spans(vector_rowid, write_cursor, window_number, byte_start, byte_end, body_length) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                vs.vector_rowid,
                vs.write_cursor,
                vs.window_number,
                vs.byte_start,
                vs.byte_end,
                vs.body_length,
            ],
        )
        .map_err(|err| LogicalExportV2Error::import_sqlite("insert _fathomdb_vector_spans", err))?;

        let sql = format!(
            "INSERT INTO {DEFAULT_VECTOR_PARTITION}(\
                rowid, embedding, embedding_bin, source_type, kind, created_at, status, lifecycle, valid_from, valid_until, scope{cols_sql}\
             ) VALUES(?1, ?2, vec_quantize_binary(?3), ?4, ?5, ?6, '', ?7, ?8, ?9, ?10{ph_sql})"
        );
        let mut binds: Vec<rusqlite::types::Value> = vec![
            rusqlite::types::Value::Integer(vr.rowid),
            rusqlite::types::Value::Blob(vec_buf.clone()),
            rusqlite::types::Value::Blob(bin_input_blob),
            rusqlite::types::Value::Text(source_type.to_string()),
            rusqlite::types::Value::Text(vr.kind.clone()),
            rusqlite::types::Value::Integer(vr.created_at),
            rusqlite::types::Value::Integer(lifecycle),
            rusqlite::types::Value::Integer(valid_from),
            rusqlite::types::Value::Integer(valid_until),
            rusqlite::types::Value::Text(scope),
        ];
        binds.extend(attr_vals);
        tx.execute(&sql, rusqlite::params_from_iter(binds.iter()))
            .map_err(|err| LogicalExportV2Error::import_sqlite("insert vector_default", err))?;

        record_projection_terminal(
            tx,
            vr.write_cursor,
            "up_to_date",
            ProjectionTerminalOwnerKind::Canonical,
        )
        .map_err(|err| LogicalExportV2Error::storage("record vector projection terminal", err))?;

        tx.execute(
            "INSERT INTO _fathomdb_projection_state(kind, last_enqueued_cursor, updated_at) \
             VALUES(?1, ?2, 0) \
             ON CONFLICT(kind) DO UPDATE SET last_enqueued_cursor = MAX(last_enqueued_cursor, excluded.last_enqueued_cursor)",
            params![vr.kind, vr.write_cursor],
        )
        .map_err(|err| LogicalExportV2Error::storage("update _fathomdb_projection_state", err))?;
    }

    // Import validated `_fathomdb_embed_probe` rows (0 or 45 contiguous rows matching identity).
    if probe_count > 0 {
        import_embed_probes(tx, container, probe_count, &identity)?;
    }

    Ok((vec_count, should_pin_mean))
}

fn import_embed_probes(
    tx: &Connection,
    container: &VerifiedContainer,
    expected: u64,
    identity: &EmbedderIdentity,
) -> Result<(), LogicalExportV2Error> {
    if expected != EXPECTED_EMBED_PROBE_COUNT as u64 {
        return Err(LogicalExportV2Error::new(
            LogicalExportV2ErrorCode::MalformedArchive,
            format!(
                "embed_probe.ndjson must contain 0 or {EXPECTED_EMBED_PROBE_COUNT} rows, found {expected}"
            ),
        ));
    }
    let mut reader = container.open_stream(FILE_EMBED_PROBE)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO _fathomdb_embed_probe(\
                probe_ordinal, probe_text, reference_vec, embedder_name, embedder_revision, dim\
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .map_err(|err| LogicalExportV2Error::storage("prepare _fathomdb_embed_probe", err))?;
    let mut next_ordinal: i64 = 0;
    stream_ndjson::<EmbedProbeExportRowV2, _>(reader.as_mut(), FILE_EMBED_PROBE, expected, |r| {
        if r.probe_ordinal != next_ordinal {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!(
                    "embed_probe ordinal mismatch: expected {next_ordinal}, found {}",
                    r.probe_ordinal
                ),
            ));
        }
        if r.embedder_name != identity.name
            || r.embedder_revision != identity.revision
            || r.dim != identity.dimension
        {
            return Err(LogicalExportV2Error::new(
                    LogicalExportV2ErrorCode::EmbedderMismatch,
                    format!(
                        "embed_probe row {} identity {}@{} (dim={}) does not match manifest {}@{} (dim={})",
                        r.probe_ordinal,
                        r.embedder_name,
                        r.embedder_revision,
                        r.dim,
                        identity.name,
                        identity.revision,
                        identity.dimension
                    ),
                ));
        }
        if r.reference_vec.len() != identity.dimension as usize
            || r.reference_vec.iter().any(|v| !v.is_finite())
        {
            return Err(LogicalExportV2Error::new(
                LogicalExportV2ErrorCode::MalformedArchive,
                format!(
                    "embed_probe row {} has invalid or non-finite reference_vec",
                    r.probe_ordinal
                ),
            ));
        }
        let blob = encode_vector_blob(&r.reference_vec);
        stmt.execute(params![
            r.probe_ordinal,
            r.probe_text,
            blob,
            r.embedder_name,
            r.embedder_revision,
            r.dim,
        ])
        .map_err(|err| LogicalExportV2Error::import_sqlite("insert _fathomdb_embed_probe", err))?;
        next_ordinal += 1;
        Ok(())
    })?;
    Ok(())
}

fn synchronize_open_state_v2(
    tx: &Connection,
    manifest: &ManifestV2,
    max_closure_sequence: u64,
) -> Result<(), LogicalExportV2Error> {
    let upsert = |key: &str, value: &str| -> Result<(), LogicalExportV2Error> {
        tx.execute(
            "INSERT INTO _fathomdb_open_state(key, value) VALUES(?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|err| LogicalExportV2Error::storage("upsert _fathomdb_open_state", err))?;
        Ok(())
    };

    upsert("_fathomdb_physical_erasure_policy", &manifest.physical_erasure_policy)?;
    upsert("_fathomdb_dependency_generation", &manifest.dependency_generation.to_string())?;
    upsert("_fathomdb_closure_sequence", &max_closure_sequence.to_string())?;
    upsert("search_index_tokenizer_reproject_complete", "1")?;
    upsert("tc33_edge_vector_prune_complete", "1")?;

    // Explicitly remove any cached TC-68 verdict so next Engine::open verifies probes.
    tx.execute(
        "DELETE FROM _fathomdb_open_state WHERE key = 'vector_equivalence_verified_fingerprint'",
        [],
    )
    .map_err(|err| LogicalExportV2Error::storage("clear TC-68 verdict cache", err))?;

    // Always mint fresh target-DB identity/context keys (invalidating all prior tokens).
    for (key, random_bytes) in [
        ("_fathomdb_database_id", 16_i64),
        ("_fathomdb_read_context_key", 32_i64),
        ("_fathomdb_erasure_store", 16_i64),
    ] {
        tx.execute(
            "INSERT INTO _fathomdb_open_state(key, value) VALUES(?1, lower(hex(randomblob(?2)))) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, random_bytes],
        )
        .map_err(|err| LogicalExportV2Error::storage("mint fresh identity key", err))?;
    }
    Ok(())
}

fn synchronize_visibility_state_v2(tx: &Connection) -> Result<(), LogicalExportV2Error> {
    tx.execute(
        "UPDATE _fathomdb_read_visibility_state \
         SET generation = MAX(generation, 1), \
             state_nonce = lower(hex(randomblob(32))), \
             coalescing = 0, \
             global_struct_gen = MAX(global_struct_gen, 1), \
             global_struct_nonce = lower(hex(randomblob(32))) \
         WHERE singleton = 1",
        [],
    )
    .map_err(|err| {
        LogicalExportV2Error::storage("synchronize _fathomdb_read_visibility_state", err)
    })?;
    tx.execute(
        "UPDATE _fathomdb_scope_visibility_watermarks SET state_nonce = lower(hex(randomblob(32)))",
        [],
    )
    .map_err(|err| {
        LogicalExportV2Error::storage("synchronize _fathomdb_scope_visibility_watermarks", err)
    })?;
    Ok(())
}
