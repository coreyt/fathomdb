//! Un-gated declarative multi-version schema migration chain runner.
//!
//! Shared by both the offline CLI (`fathomdb migrate`, via `operator::migrate`)
//! and opt-in SDK opens (`Engine.open(..., migrate=True, migrate_backup_dir=...)`,
//! `HITL-1`). Implements the 8-stage execution protocol from
//! `dev/design/schema-management/design.md` and `ADR-0.8.34 #104`.

#![allow(clippy::result_large_err)]

use std::fmt::{Display, Formatter};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fathomdb_schema::{StepMetadata, SCHEMA_VERSION, UPGRADE_STEPS};
use rusqlite::Connection;
use sha2::Digest;

use crate::dependency_closure;
use crate::erasure;
use crate::erasure_maintenance;
use crate::erasure_queue;
use crate::errors::{
    map_open_sqlite_error, CorruptionDetail, CorruptionKind, CorruptionLocator, EngineOpenError,
    OpenStage, RecoveryHint,
};
use crate::frozen_read;
#[cfg(feature = "operator")]
use crate::open::acquire_lock_without_metadata_mutation;
#[cfg(any(test, feature = "operator", feature = "migration-test-hooks"))]
use crate::open::canonical_database_path;
use crate::open::{
    admit_current_database, classify_wal_sidecar, open_regular_file_nofollow,
    probe_database_header, probe_open_integrity, read_only_sqlite_uri, reject_legacy_shape,
    sqlite_uri, validate_dependency_generation_on_open, ShmSnapshot, WalSidecarHeader,
};
use crate::physical_erasure;
use crate::projection_generation;
use crate::projection_registry;
use crate::{configure_runtime_for_open, register_sqlite_vec_extension};

#[cfg(any(test, feature = "migration-test-hooks"))]
use std::sync::Mutex;

const FLOOR_SCHEMA_VERSION: u32 = 37;

/// Preflight edge-endpoint counts observed before upgrade.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MigratePreflightReport {
    /// Active edges (`superseded_at IS NULL`) whose `from_id` or `to_id` has
    /// zero active (`state = 'active'`) matching-scope rows in `canonical_nodes`.
    pub dangling_edge_endpoints: u64,
    /// Active edges (`superseded_at IS NULL`) whose `from_id` or `to_id` has
    /// active matching-scope rows in `canonical_nodes`, none of which is
    /// currently non-superseded. Admitted when `dangling_edge_endpoints == 0`.
    pub superseded_edge_endpoints: u64,
}

/// Stable machine-readable error code for [`MigrateError`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MigrateErrorCode {
    /// Exclusive product lock is held or WAL checkpoint reported `busy != 0`.
    LockHeld,
    /// Database is already at the target schema version.
    AlreadyCurrent,
    /// Database `PRAGMA user_version` is unsupported for the requested upgrade.
    UnsupportedVersion,
    /// Unfinished physical erasure, active in-progress erasure request, or redaction debt exists.
    PendingErasure,
    /// One or more active edges reference a missing/inactive/cross-scope endpoint.
    DanglingEdges,
    /// Backup directory is invalid, colliding with DB parent, unwritable, or lacks free space.
    BackupDirInvalid,
    /// Source database is missing, empty, corrupt, or has a non-empty rollback journal / bad WAL.
    DatabaseInvalid,
    /// Schema DDL transaction failed and rolled back leaving the prior schema intact.
    RollbackFailedOrDdlAborted,
}

impl MigrateErrorCode {
    /// Canonical uppercase error code string for CLI/JSON diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LockHeld => "E_MIGRATE_LOCK_HELD",
            Self::AlreadyCurrent => "E_MIGRATE_ALREADY_CURRENT",
            Self::UnsupportedVersion => "E_MIGRATE_UNSUPPORTED_VERSION",
            Self::PendingErasure => "E_MIGRATE_PENDING_ERASURE",
            Self::DanglingEdges => "E_MIGRATE_DANGLING_EDGES",
            Self::BackupDirInvalid => "E_MIGRATE_BACKUP_DIR",
            Self::DatabaseInvalid => "E_MIGRATE_DATABASE_INVALID",
            Self::RollbackFailedOrDdlAborted => "E_MIGRATE_DDL_ABORTED",
        }
    }
}

/// One completed transition hop recorded during a migration run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrateStepRecord {
    pub from_version: u32,
    pub to_version: u32,
    pub step_id: String,
    pub step_checksum_sha256: String,
    pub duration_ms: u64,
    pub applied_at_ms: i64,
}

/// Structured refusal returned by [`MigrationChainRunner`] and legacy wrappers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrateError {
    pub code: MigrateErrorCode,
    pub message: String,
    pub seen_version: Option<u32>,
    pub preflight: Option<MigratePreflightReport>,
    pub backup_path: Option<PathBuf>,
    pub backup_sha256: Option<String>,
    pub completed_steps: Vec<MigrateStepRecord>,
    pub failed_step: Option<String>,
}

impl Display for MigrateError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for MigrateError {}

impl MigrateError {
    pub(crate) fn simple(code: MigrateErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            seen_version: None,
            preflight: None,
            backup_path: None,
            backup_sha256: None,
            completed_steps: Vec::new(),
            failed_step: None,
        }
    }
}

/// Read-only step entry emitted by `fathomdb migrate --plan`.
#[cfg(feature = "operator")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigratePlanStep {
    pub from_version: u32,
    pub to_version: u32,
    pub step_id: &'static str,
    pub tier: &'static str,
    pub step_checksum_sha256: &'static str,
    pub needs_projection_rebuild: bool,
}

/// Read-only plan returned by `fathomdb migrate --plan` / `--dry-run`.
#[cfg(feature = "operator")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigratePlanReport {
    pub db_path: PathBuf,
    pub from_version: u32,
    pub to_version: u32,
    pub already_current: bool,
    pub steps: Vec<MigratePlanStep>,
    pub preflight: MigratePreflightReport,
    pub projections_pending: bool,
    pub estimated_backup_bytes: u64,
    pub queued_erasure_requests: u64,
}

/// Options controlling [`run_migration_chain`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MigrateChainOptions {
    pub target_version: u32,
    pub allow_current: bool,
}

impl Default for MigrateChainOptions {
    fn default() -> Self {
        Self { target_version: SCHEMA_VERSION, allow_current: false }
    }
}

/// Core un-gated outcome of [`run_migration_chain`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrateChainOutcome {
    pub already_current: bool,
    pub from_version: u32,
    pub to_version: u32,
    pub db_path: PathBuf,
    pub backup_path: Option<PathBuf>,
    pub backup_sha256_path: Option<PathBuf>,
    pub backup_sha256: Option<String>,
    pub preflight: MigratePreflightReport,
    pub completed_steps: Vec<MigrateStepRecord>,
    pub projections_pending: bool,
    pub queued_erasure_requests: u64,
}

/// Outcome of `fathomdb migrate --restore <backup.sqlite> <db-path>`.
#[cfg(feature = "operator")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RestoreBackupReport {
    pub db_path: PathBuf,
    pub backup_path: PathBuf,
    pub backup_sha256: String,
    pub restored_schema_version: u32,
    pub removed_sidecars: Vec<String>,
}

/// One row from `_fathomdb_schema_migrations` (`fathomdb doctor migration-history`).
#[cfg(feature = "operator")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrationHistoryRow {
    pub to_version: u32,
    pub from_version: u32,
    pub step_id: String,
    pub step_checksum_sha256: String,
    pub applied_at_ms: i64,
    pub fathomdb_version: String,
    pub backup_sha256: Option<String>,
    pub duration_ms: u64,
    pub mode: String,
}

/// Per-run mutable context threaded through [`EngineMigrationStep`] callbacks.
pub(crate) struct MigrationContext {
    pub(crate) backup_sha256: String,
    pub(crate) buffered_pre40_rows: Vec<MigrateStepRecord>,
    pub(crate) projections_pending: bool,
}

/// Coalesces read-visibility trigger updates during bulk in-transaction
/// derived backfills (`37 -> 38`), bumping generation & nonces once on finish.
pub(crate) struct MigrationVisibilityCoalesceGuard<'a> {
    conn: &'a Connection,
    active: bool,
}

impl<'a> MigrationVisibilityCoalesceGuard<'a> {
    pub(crate) fn begin(conn: &'a Connection) -> Result<Self, String> {
        conn.execute(
            "UPDATE _fathomdb_read_visibility_state SET coalescing = 1 WHERE singleton = 1",
            [],
        )
        .map_err(|err| format!("failed to arm migration visibility coalescing: {err}"))?;
        Ok(Self { conn, active: true })
    }

    pub(crate) fn finish(mut self) -> Result<(), String> {
        self.active = false;
        let has_global_struct: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('_fathomdb_read_visibility_state') WHERE name = 'global_struct_gen')",
                [],
                |row| row.get(0),
            )
            .map_err(|err| format!("failed to inspect visibility state columns: {err}"))?;
        let sql = if has_global_struct {
            "UPDATE _fathomdb_read_visibility_state
             SET coalescing = 0,
                 generation = generation + 1,
                 global_struct_gen = global_struct_gen + 1,
                 state_nonce = lower(hex(randomblob(32))),
                 global_struct_nonce = lower(hex(randomblob(32)))
             WHERE singleton = 1"
        } else {
            "UPDATE _fathomdb_read_visibility_state
             SET coalescing = 0,
                 generation = generation + 1,
                 state_nonce = lower(hex(randomblob(32)))
             WHERE singleton = 1"
        };
        self.conn
            .execute(sql, [])
            .map_err(|err| format!("failed to finish migration visibility coalescing: {err}"))?;
        Ok(())
    }
}

impl Drop for MigrationVisibilityCoalesceGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.conn.execute(
                "UPDATE _fathomdb_read_visibility_state SET coalescing = 0 WHERE singleton = 1",
                [],
            );
        }
    }
}

/// Engine-side binding for one [`fathomdb_schema::StepMetadata`] upgrade edge.
pub(crate) struct EngineMigrationStep {
    pub(crate) meta: &'static StepMetadata,
    pub(crate) chain_preflight: fn(&Connection, u32) -> Result<(), MigrateError>,
    pub(crate) pre_apply_check: fn(&Connection) -> Result<(), MigrateError>,
    pub(crate) apply_pre_stamp: fn(&Connection, &mut MigrationContext) -> Result<(), String>,
    pub(crate) apply_post_stamp: fn(&Connection, &mut MigrationContext) -> Result<(), String>,
    pub(crate) verify_post: fn(&Connection) -> Result<(), String>,
}

fn noop_chain_preflight(_conn: &Connection, _seen: u32) -> Result<(), MigrateError> {
    Ok(())
}

fn noop_pre_apply_check(_conn: &Connection) -> Result<(), MigrateError> {
    Ok(())
}

fn noop_apply(_conn: &Connection, _ctx: &mut MigrationContext) -> Result<(), String> {
    Ok(())
}

fn noop_verify(_conn: &Connection) -> Result<(), String> {
    Ok(())
}

fn apply_38_pre_stamp(conn: &Connection, _ctx: &mut MigrationContext) -> Result<(), String> {
    let guard = MigrationVisibilityCoalesceGuard::begin(conn)?;
    projection_registry::backfill_canonical_property_values_for_schema_38(conn).map_err(|err| {
        format!("failed to backfill canonical_property_values for Schema 38: {err}")
    })?;
    guard.finish()
}

fn apply_38_post_stamp(conn: &Connection, _ctx: &mut MigrationContext) -> Result<(), String> {
    projection_generation::rehash_serving_declaration_for_schema_38(conn)
        .map_err(|err| format!("failed to refresh Schema 38 serving declaration digest: {err}"))
}

fn apply_39_pre_stamp(conn: &Connection, _ctx: &mut MigrationContext) -> Result<(), String> {
    if let Some(dim) = crate::vector_storage::vector_partition_dimension(conn)
        .map_err(|err| format!("failed to inspect Schema 38 vector_default shape: {err}"))?
    {
        crate::vector_storage::reconcile_vector_attr_columns(conn, dim).map_err(|err| {
            format!("failed to upgrade vector_default to 8-column Schema 39 layout: {err}")
        })?;
    }
    Ok(())
}

fn verify_40_post(conn: &Connection) -> Result<(), String> {
    let legacy_exists: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='_fathomdb_migrations'",
            [],
            |row| row.get(0),
        )
        .map_err(|err| format!("failed to verify _fathomdb_migrations removal: {err}"))?;
    if legacy_exists != 0 {
        return Err("_fathomdb_migrations still exists after Schema 40 upgrade".to_string());
    }
    let ledger_rows: i64 = conn
        .query_row("SELECT count(*) FROM _fathomdb_schema_migrations", [], |row| row.get(0))
        .map_err(|err| format!("failed to inspect _fathomdb_schema_migrations: {err}"))?;
    if ledger_rows == 0 {
        return Err("_fathomdb_schema_migrations has zero rows after Schema 40 upgrade".to_string());
    }
    Ok(())
}

/// Ordered engine handlers matching `fathomdb_schema::UPGRADE_STEPS` 1:1.
pub(crate) const ENGINE_STEPS: &[EngineMigrationStep] = &[
    EngineMigrationStep {
        meta: &UPGRADE_STEPS[0],
        chain_preflight: noop_chain_preflight,
        pre_apply_check: noop_pre_apply_check,
        apply_pre_stamp: apply_38_pre_stamp,
        apply_post_stamp: apply_38_post_stamp,
        verify_post: noop_verify,
    },
    EngineMigrationStep {
        meta: &UPGRADE_STEPS[1],
        chain_preflight: noop_chain_preflight,
        pre_apply_check: noop_pre_apply_check,
        apply_pre_stamp: apply_39_pre_stamp,
        apply_post_stamp: noop_apply,
        verify_post: noop_verify,
    },
    EngineMigrationStep {
        meta: &UPGRADE_STEPS[2],
        chain_preflight: noop_chain_preflight,
        pre_apply_check: noop_pre_apply_check,
        apply_pre_stamp: noop_apply,
        apply_post_stamp: noop_apply,
        verify_post: verify_40_post,
    },
];

// ---------------------------------------------------------------------------
// Test-only per-step fault injection hook
// ---------------------------------------------------------------------------

#[cfg(any(test, feature = "migration-test-hooks"))]
type MigrateFaultHook = Box<dyn FnOnce() -> Result<(), String> + Send>;

#[cfg(any(test, feature = "migration-test-hooks"))]
static MIGRATE_BEFORE_VERSION_STAMP_HOOKS: Mutex<Vec<(PathBuf, u32, MigrateFaultHook)>> =
    Mutex::new(Vec::new());

/// Arm a path- and target-version-scoped fault hook fired inside Stage 5
/// immediately before `PRAGMA user_version = <target_version>`.
#[cfg(any(test, feature = "migration-test-hooks"))]
#[cfg_attr(not(feature = "operator"), allow(dead_code))]
pub fn arm_migrate_before_version_stamp_hook_for_test(
    db_path: impl AsRef<Path>,
    target_version: u32,
    hook: impl FnOnce() -> Result<(), String> + Send + 'static,
) {
    let target = canonical_database_path(db_path.as_ref())
        .unwrap_or_else(|_| db_path.as_ref().to_path_buf());
    let mut hooks = MIGRATE_BEFORE_VERSION_STAMP_HOOKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    hooks.retain(|(existing, ver, _)| existing != &target || *ver != target_version);
    hooks.push((target, target_version, Box::new(hook)));
}

#[cfg(any(test, feature = "migration-test-hooks"))]
fn fire_migrate_before_version_stamp_hook(
    canonical_path: &Path,
    target_version: u32,
) -> Result<(), String> {
    let hook = {
        let mut hooks = MIGRATE_BEFORE_VERSION_STAMP_HOOKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        hooks
            .iter()
            .position(|(p, ver, _)| p == canonical_path && *ver == target_version)
            .map(|idx| hooks.remove(idx).2)
    };
    if let Some(hook) = hook {
        hook()?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Read-only migration plan (`fathomdb migrate --plan` / `--dry-run`).
///
/// Acquires the hardened `.lock` without initializing or mutating it, restores
/// `-shm` and removes `.lock` (if created) before returning, and never writes
/// to the database or requires `--backup-dir`.
#[cfg(feature = "operator")]
pub fn plan_migration_chain(db_path: impl AsRef<Path>) -> Result<MigratePlanReport, MigrateError> {
    let target_version = SCHEMA_VERSION;
    let canonical_path = canonical_database_path(db_path.as_ref())
        .map_err(|err| map_open_error_for_migrate(err, target_version))?;
    validate_database_file(&canonical_path)
        .map_err(|err| map_open_error_for_migrate(err, target_version))?;

    let pending_lock = acquire_lock_without_metadata_mutation(&canonical_path)
        .map_err(|err| map_open_error_for_migrate(err, target_version))?;

    let result = (|| -> Result<MigratePlanReport, MigrateError> {
        validate_database_file(&canonical_path)
            .map_err(|err| map_open_error_for_migrate(err, target_version))?;
        reject_nonempty_journal(&canonical_path)?;
        configure_runtime_for_open().map_err(|err| {
            map_open_error_for_migrate(EngineOpenError::RuntimeConfiguration(err), target_version)
        })?;
        register_sqlite_vec_extension();

        let shm = ShmSnapshot::capture(&canonical_path)
            .map_err(|err| map_open_error_for_migrate(err, target_version))?;
        let preflight_res = run_stage2_readonly_preflights(&canonical_path, target_version, None);
        let _ = shm.restore();
        let stage2 = preflight_res?;

        let estimated_backup_bytes =
            std::fs::metadata(&canonical_path).map(|m| m.len()).unwrap_or(0);
        if stage2.seen_version == target_version {
            return Ok(MigratePlanReport {
                db_path: canonical_path.clone(),
                from_version: stage2.seen_version,
                to_version: target_version,
                already_current: true,
                steps: Vec::new(),
                preflight: stage2.preflight,
                projections_pending: false,
                estimated_backup_bytes,
                queued_erasure_requests: stage2.queued_erasure_requests,
            });
        }

        let chain = resolve_chain(stage2.seen_version, target_version)?;
        let projections_pending = chain.iter().any(|s| s.meta.needs_projection_rebuild);
        let steps = chain
            .iter()
            .map(|s| MigratePlanStep {
                from_version: s.meta.from_version,
                to_version: s.meta.to_version,
                step_id: s.meta.id,
                tier: s.meta.tier.as_str(),
                step_checksum_sha256: s.meta.step_checksum_sha256,
                needs_projection_rebuild: s.meta.needs_projection_rebuild,
            })
            .collect();

        Ok(MigratePlanReport {
            db_path: canonical_path.clone(),
            from_version: stage2.seen_version,
            to_version: target_version,
            already_current: false,
            steps,
            preflight: stage2.preflight,
            projections_pending,
            estimated_backup_bytes,
            queued_erasure_requests: stage2.queued_erasure_requests,
        })
    })();

    pending_lock.cleanup_if_created();
    result
}

/// Run the full 8-stage declarative migration chain against `db_path`,
/// invoking `post_verify` on the open RW connection after Stage 6 passes.
#[cfg(feature = "operator")]
pub(crate) fn run_migration_chain_with_verifier<V, T>(
    db_path: &Path,
    backup_dir: &Path,
    options: MigrateChainOptions,
    post_verify: V,
) -> Result<(MigrateChainOutcome, Option<T>), MigrateError>
where
    V: FnOnce(&Connection) -> Result<T, MigrateError>,
{
    run_migration_chain_with_policy_and_verifier(db_path, backup_dir, options, None, post_verify)
}

#[cfg(feature = "operator")]
fn run_migration_chain_with_policy_and_verifier<V, T>(
    db_path: &Path,
    backup_dir: &Path,
    options: MigrateChainOptions,
    requested_physical_erasure_policy: Option<crate::PhysicalErasurePolicy>,
    post_verify: V,
) -> Result<(MigrateChainOutcome, Option<T>), MigrateError>
where
    V: FnOnce(&Connection) -> Result<T, MigrateError>,
{
    let target_version = options.target_version;
    let canonical_path = canonical_database_path(db_path)
        .map_err(|err| map_open_error_for_migrate(err, target_version))?;
    validate_database_file(&canonical_path)
        .map_err(|err| map_open_error_for_migrate(err, target_version))?;

    // Stage 1: Acquire hardened .lock WITHOUT initializing/mutating it.
    let mut pending_lock = acquire_lock_without_metadata_mutation(&canonical_path)
        .map_err(|err| map_open_error_for_migrate(err, target_version))?;

    let result = run_migration_chain_with_policy_and_verifier_locked(
        &canonical_path,
        &mut pending_lock,
        backup_dir,
        options,
        requested_physical_erasure_policy,
        post_verify,
    );
    match result {
        Ok((outcome, verified)) => {
            if outcome.already_current {
                pending_lock.cleanup_if_created();
            }
            Ok((outcome, verified))
        }
        Err(err) => {
            pending_lock.cleanup_if_created();
            Err(err)
        }
    }
}

fn run_migration_chain_with_policy_and_verifier_locked<V, T>(
    canonical_path: &Path,
    pending_lock: &mut crate::open::PendingDatabaseLock,
    backup_dir: &Path,
    options: MigrateChainOptions,
    requested_physical_erasure_policy: Option<crate::PhysicalErasurePolicy>,
    post_verify: V,
) -> Result<(MigrateChainOutcome, Option<T>), MigrateError>
where
    V: FnOnce(&Connection) -> Result<T, MigrateError>,
{
    let target_version = options.target_version;

    // Run Stages 1–3 before initializing .lock so any refusal leaves .lock and -shm untouched.
    let stage2_res = (|| -> Result<(Stage2Preflight, ShmSnapshot), MigrateError> {
        validate_database_file(canonical_path)
            .map_err(|err| map_open_error_for_migrate(err, target_version))?;
        configure_runtime_for_open().map_err(|err| {
            map_open_error_for_migrate(EngineOpenError::RuntimeConfiguration(err), target_version)
        })?;
        register_sqlite_vec_extension();
        recover_hot_journal_under_lock(canonical_path, target_version)?;

        let shm = ShmSnapshot::capture(canonical_path)
            .map_err(|err| map_open_error_for_migrate(err, target_version))?;
        match run_stage2_readonly_preflights(
            canonical_path,
            target_version,
            requested_physical_erasure_policy,
        ) {
            Ok(stage2) => Ok((stage2, shm)),
            Err(err) => {
                let _ = shm.restore();
                Err(err)
            }
        }
    })();

    let (stage2, shm) = stage2_res?;

    if stage2.seen_version == target_version {
        let _ = shm.restore();
        if options.allow_current {
            return Ok((
                MigrateChainOutcome {
                    already_current: true,
                    from_version: stage2.seen_version,
                    to_version: target_version,
                    db_path: canonical_path.to_path_buf(),
                    backup_path: None,
                    backup_sha256_path: None,
                    backup_sha256: None,
                    preflight: stage2.preflight,
                    completed_steps: Vec::new(),
                    projections_pending: false,
                    queued_erasure_requests: stage2.queued_erasure_requests,
                },
                None,
            ));
        }
        return Err(MigrateError {
            code: MigrateErrorCode::AlreadyCurrent,
            message: format!("database is already at Schema {}", stage2.seen_version),
            seen_version: Some(stage2.seen_version),
            preflight: Some(stage2.preflight),
            backup_path: None,
            backup_sha256: None,
            completed_steps: Vec::new(),
            failed_step: None,
        });
    }

    let chain = match resolve_chain(stage2.seen_version, target_version) {
        Ok(chain) => chain,
        Err(err) => {
            let _ = shm.restore();
            return Err(err);
        }
    };

    // Stage 3: Validate --backup-dir (including parent-dir collision) before mutating DB/lock.
    let canon_backup_dir = match validate_and_prepare_backup_dir(backup_dir, canonical_path) {
        Ok(dir) => dir,
        Err(err) => {
            let _ = shm.restore();
            return Err(err);
        }
    };
    // We are entering the mutating WAL-truncate + free-space + backup phase;
    // keep the exclusive flock via `pending_lock`.
    drop(shm);

    let connection = open_hardened_rw_connection(canonical_path, target_version)?;
    if let Err(err) = checkpoint_truncate_quiescent(&connection, canonical_path, target_version) {
        drop(connection);
        return Err(err);
    }

    // Post-truncate free-space preflight (hard refusal on insufficient space).
    if let Err(err) = check_post_truncate_free_space(canonical_path, &canon_backup_dir) {
        drop(connection);
        return Err(err);
    }

    pending_lock
        .initialize_in_place()
        .map_err(|err| map_open_error_for_migrate(err, target_version))?;

    // Stage 4: Single atomic streaming pre-chain backup + SHA-256 receipt.
    let (backup_path, backup_sha256_path, backup_sha256) =
        write_verified_backup_atomic(canonical_path, &canon_backup_dir, stage2.seen_version)?;

    // Stage 5: Per-step atomic BEGIN IMMEDIATE execution loop.
    let mut ctx = MigrationContext {
        backup_sha256: backup_sha256.clone(),
        buffered_pre40_rows: Vec::new(),
        projections_pending: false,
    };
    let mut completed_steps: Vec<MigrateStepRecord> = Vec::with_capacity(chain.len());

    for step in chain {
        if let Err(mut err) = (step.pre_apply_check)(&connection) {
            drop(connection);
            err.seen_version = Some(stage2.seen_version);
            err.preflight = Some(stage2.preflight);
            err.backup_path = Some(backup_path);
            err.backup_sha256 = Some(backup_sha256);
            err.completed_steps = completed_steps;
            err.failed_step = Some(step.meta.id.to_string());
            return Err(err);
        }

        let step_started = Instant::now();
        if let Err(err) = connection.execute_batch("BEGIN IMMEDIATE") {
            drop(connection);
            return Err(MigrateError {
                code: MigrateErrorCode::RollbackFailedOrDdlAborted,
                message: format!(
                    "failed to begin Schema {} ({}) migration transaction: {err}",
                    step.meta.to_version, step.meta.id
                ),
                seen_version: Some(stage2.seen_version),
                preflight: Some(stage2.preflight),
                backup_path: Some(backup_path),
                backup_sha256: Some(backup_sha256),
                completed_steps,
                failed_step: Some(step.meta.id.to_string()),
            });
        }

        let step_res: Result<MigrateStepRecord, String> = (|| {
            if !step.meta.sql.is_empty() {
                connection.execute_batch(step.meta.sql).map_err(|err| {
                    format!(
                        "Schema {} ({}) DDL batch failed: {err}",
                        step.meta.to_version, step.meta.id
                    )
                })?;
            }
            (step.apply_pre_stamp)(&connection, &mut ctx)?;
            #[cfg(any(test, feature = "migration-test-hooks"))]
            fire_migrate_before_version_stamp_hook(canonical_path, step.meta.to_version)?;
            connection.pragma_update(None, "user_version", step.meta.to_version).map_err(
                |err| {
                    format!("failed to stamp PRAGMA user_version = {}: {err}", step.meta.to_version)
                },
            )?;
            (step.apply_post_stamp)(&connection, &mut ctx)?;

            let elapsed_ms = u64::try_from(step_started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let record = MigrateStepRecord {
                from_version: step.meta.from_version,
                to_version: step.meta.to_version,
                step_id: step.meta.id.to_string(),
                step_checksum_sha256: step.meta.step_checksum_sha256.to_string(),
                duration_ms: elapsed_ms,
                applied_at_ms: now_unix_ms(),
            };
            if step.meta.needs_projection_rebuild {
                ctx.projections_pending = true;
            }
            if step.meta.to_version < 40 {
                persist_pending_pre40_step(&connection, &record, &ctx.backup_sha256)?;
                ctx.buffered_pre40_rows.push(record.clone());
            } else {
                drain_pending_pre40_steps(&connection)?;
                for prior in &ctx.buffered_pre40_rows {
                    insert_offline_ledger_row_if_absent(&connection, prior, &ctx.backup_sha256)?;
                }
                ctx.buffered_pre40_rows.clear();
                insert_offline_ledger_row(&connection, &record, &ctx.backup_sha256)?;
            }
            Ok(record)
        })();

        match step_res {
            Ok(record) => {
                if let Err(err) = connection.execute_batch("COMMIT") {
                    let _ = connection.execute_batch("ROLLBACK");
                    let _ = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?))
                    });
                    drop(connection);
                    return Err(MigrateError {
                        code: MigrateErrorCode::RollbackFailedOrDdlAborted,
                        message: format!(
                            "Schema {} ({}) COMMIT failed and was rolled back: {err}",
                            step.meta.to_version, step.meta.id
                        ),
                        seen_version: Some(stage2.seen_version),
                        preflight: Some(stage2.preflight),
                        backup_path: Some(backup_path),
                        backup_sha256: Some(backup_sha256),
                        completed_steps,
                        failed_step: Some(step.meta.id.to_string()),
                    });
                }
                completed_steps.push(record);
            }
            Err(message) => {
                let _ = connection.execute_batch("ROLLBACK");
                let _ = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?))
                });
                drop(connection);
                return Err(MigrateError {
                    code: MigrateErrorCode::RollbackFailedOrDdlAborted,
                    message,
                    seen_version: Some(stage2.seen_version),
                    preflight: Some(stage2.preflight),
                    backup_path: Some(backup_path),
                    backup_sha256: Some(backup_sha256),
                    completed_steps,
                    failed_step: Some(step.meta.id.to_string()),
                });
            }
        }
    }

    // Stage 6: Post-chain WAL truncation, PRAGMA foreign_key_check, and schema invariants.
    if let Err(mut err) = checkpoint_truncate_quiescent(&connection, canonical_path, target_version)
    {
        drop(connection);
        err.seen_version = Some(stage2.seen_version);
        err.preflight = Some(stage2.preflight);
        err.backup_path = Some(backup_path);
        err.backup_sha256 = Some(backup_sha256);
        err.completed_steps = completed_steps;
        return Err(err);
    }
    check_foreign_key_violations(
        &connection,
        target_version,
        stage2.preflight,
        &backup_path,
        &backup_sha256,
        &completed_steps,
    )?;
    validate_schema_invariants(&connection, target_version).map_err(|err| MigrateError {
        code: MigrateErrorCode::DatabaseInvalid,
        message: format!("post-upgrade Schema {target_version} invariants failed: {err}"),
        seen_version: Some(target_version),
        preflight: Some(stage2.preflight),
        backup_path: Some(backup_path.clone()),
        backup_sha256: Some(backup_sha256.clone()),
        completed_steps: completed_steps.clone(),
        failed_step: None,
    })?;
    projection_generation::current_generation(&connection).map_err(|err| MigrateError {
        code: MigrateErrorCode::DatabaseInvalid,
        message: format!(
            "post-upgrade Schema {target_version} projection generation validation failed: {err}"
        ),
        seen_version: Some(target_version),
        preflight: Some(stage2.preflight),
        backup_path: Some(backup_path.clone()),
        backup_sha256: Some(backup_sha256.clone()),
        completed_steps: completed_steps.clone(),
        failed_step: None,
    })?;
    if let Some(last_step) = chain.last() {
        (last_step.verify_post)(&connection).map_err(|message| MigrateError {
            code: MigrateErrorCode::DatabaseInvalid,
            message,
            seen_version: Some(target_version),
            preflight: Some(stage2.preflight),
            backup_path: Some(backup_path.clone()),
            backup_sha256: Some(backup_sha256.clone()),
            completed_steps: completed_steps.clone(),
            failed_step: None,
        })?;
    }

    // Stage 7: Caller-supplied integrity verifier on open connection.
    let verified = post_verify(&connection).map_err(|mut err| {
        if err.backup_path.is_none() {
            err.backup_path = Some(backup_path.clone());
        }
        if err.backup_sha256.is_none() {
            err.backup_sha256 = Some(backup_sha256.clone());
        }
        if err.completed_steps.is_empty() {
            err.completed_steps = completed_steps.clone();
        }
        err
    })?;

    drop(connection);

    if target_version == SCHEMA_VERSION {
        admit_current_database(canonical_path).map_err(|err| MigrateError {
            code: MigrateErrorCode::DatabaseInvalid,
            message: format!("post-upgrade Schema {target_version} admission failed: {err}"),
            seen_version: Some(target_version),
            preflight: Some(stage2.preflight),
            backup_path: Some(backup_path.clone()),
            backup_sha256: Some(backup_sha256.clone()),
            completed_steps: completed_steps.clone(),
            failed_step: None,
        })?;
    }

    Ok((
        MigrateChainOutcome {
            already_current: false,
            from_version: stage2.seen_version,
            to_version: target_version,
            db_path: canonical_path.to_path_buf(),
            backup_path: Some(backup_path),
            backup_sha256_path: Some(backup_sha256_path),
            backup_sha256: Some(backup_sha256),
            preflight: stage2.preflight,
            completed_steps,
            projections_pending: ctx.projections_pending,
            queued_erasure_requests: stage2.queued_erasure_requests,
        },
        Some(verified),
    ))
}

/// Un-gated SDK opt-in migration entry point (`HITL-1`).
///
/// Runs the full 8-stage `MigrationChainRunner` to `SCHEMA_VERSION` with
/// `allow_current = true` and `PRAGMA integrity_check` verification while
/// holding the caller's `PendingDatabaseLock` (zero lock gap before `Engine::open`).
pub(crate) fn run_sdk_opt_in_migration_locked(
    canonical_db_path: &Path,
    pending_lock: &mut crate::open::PendingDatabaseLock,
    backup_dir: &Path,
    requested_physical_erasure_policy: Option<crate::PhysicalErasurePolicy>,
) -> Result<MigrateChainOutcome, MigrateError> {
    let (outcome, _) = run_migration_chain_with_policy_and_verifier_locked(
        canonical_db_path,
        pending_lock,
        backup_dir,
        MigrateChainOptions { target_version: SCHEMA_VERSION, allow_current: true },
        requested_physical_erasure_policy,
        |conn| {
            let mut stmt = conn.prepare("PRAGMA integrity_check").map_err(|err| {
                MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    format!("post-upgrade PRAGMA integrity_check failed: {err}"),
                )
            })?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|err| {
                    MigrateError::simple(
                        MigrateErrorCode::DatabaseInvalid,
                        format!("post-upgrade PRAGMA integrity_check failed: {err}"),
                    )
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|err| {
                    MigrateError::simple(
                        MigrateErrorCode::DatabaseInvalid,
                        format!("post-upgrade PRAGMA integrity_check failed: {err}"),
                    )
                })?;
            if rows.len() != 1 || rows[0] != "ok" {
                return Err(MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    format!("post-upgrade PRAGMA integrity_check reported issues: {rows:?}"),
                ));
            }
            check_no_unfinished_erasures(conn, SCHEMA_VERSION)?;
            Ok(())
        },
    )?;
    Ok(outcome)
}

/// Verified rollback helper (`fathomdb migrate --restore <backup.sqlite> <db-path>`).
///
/// Acquires the hardened `.lock`, verifies `<backup.sqlite>` against its
/// companion `<backup.sqlite>.sha256` receipt, unlinks stale `-wal`/`-shm`/`-journal`
/// sidecars, streams `<backup.sqlite>` into `<db>.restore.part` -> `fsync` ->
/// atomic rename over `<db>`, `fsync`s the parent directory, and validates
/// `PRAGMA integrity_check == "ok"` read-only.
#[cfg(feature = "operator")]
pub fn restore_migration_backup(
    db_path: impl AsRef<Path>,
    backup_sqlite: impl AsRef<Path>,
) -> Result<RestoreBackupReport, MigrateError> {
    let canonical_db = canonical_database_path(db_path.as_ref())
        .map_err(|err| map_open_error_for_migrate(err, SCHEMA_VERSION))?;
    let backup_path = backup_sqlite.as_ref().canonicalize().map_err(|err| {
        MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!("backup file '{}' is not accessible: {err}", backup_sqlite.as_ref().display()),
        )
    })?;
    if !backup_path.is_file() {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!("backup path '{}' is not a regular file", backup_path.display()),
        ));
    }
    if backup_path == canonical_db {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            "backup file must not equal the target database path",
        ));
    }

    let mut sha_os = backup_path.as_os_str().to_os_string();
    sha_os.push(".sha256");
    let sha_path = PathBuf::from(sha_os);
    const MAX_SHA256_RECEIPT_BYTES: u64 = 16 * 1024;
    let receipt_text = (|| -> Result<String, MigrateError> {
        let sha_file = open_regular_file_nofollow(&sha_path, false, false).map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                format!("missing or unreadable SHA-256 receipt '{}': {err}", sha_path.display()),
            )
        })?;
        let mut buf = Vec::new();
        sha_file.take(MAX_SHA256_RECEIPT_BYTES + 1).read_to_end(&mut buf).map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                format!("failed to read SHA-256 receipt '{}': {err}", sha_path.display()),
            )
        })?;
        if buf.len() as u64 > MAX_SHA256_RECEIPT_BYTES {
            return Err(MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                format!(
                    "SHA-256 receipt '{}' exceeds {} bytes",
                    sha_path.display(),
                    MAX_SHA256_RECEIPT_BYTES
                ),
            ));
        }
        String::from_utf8(buf).map_err(|_| {
            MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                format!("SHA-256 receipt '{}' is not valid UTF-8", sha_path.display()),
            )
        })
    })()?;
    let expected_sha = receipt_text.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if expected_sha.len() != 64 || !expected_sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!("malformed SHA-256 receipt '{}'", sha_path.display()),
        ));
    }
    let actual_sha = sha256_path(&backup_path).map_err(|err| {
        MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!("failed to hash backup '{}': {err}", backup_path.display()),
        )
    })?;
    if actual_sha != expected_sha {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!(
                "backup SHA-256 mismatch (receipt={expected_sha}, actual={actual_sha}); refusing restore"
            ),
        ));
    }

    let pending_lock = acquire_lock_without_metadata_mutation(&canonical_db)
        .map_err(|err| map_open_error_for_migrate(err, SCHEMA_VERSION))?;

    let mut part_os = canonical_db.as_os_str().to_os_string();
    part_os.push(".restore.part");
    let part_path = PathBuf::from(part_os);
    let _ = std::fs::remove_file(&part_path);

    let stage_and_verify = (|| -> Result<u32, MigrateError> {
        let copy_res: std::io::Result<()> = (|| {
            let mut src = open_regular_file_nofollow(&backup_path, false, false)?;
            let mut dst = open_regular_file_nofollow(&part_path, true, true)?;
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = src.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                dst.write_all(&buf[..n])?;
            }
            dst.sync_all()?;
            Ok(())
        })();
        if let Err(err) = copy_res {
            return Err(MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("failed to stage restored database '{}': {err}", part_path.display()),
            ));
        }

        configure_runtime_for_open().map_err(|err| {
            map_open_error_for_migrate(EngineOpenError::RuntimeConfiguration(err), SCHEMA_VERSION)
        })?;
        register_sqlite_vec_extension();

        let ro = Connection::open_with_flags(
            immutable_uri(&part_path),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
                | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
        .map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("staged backup failed to open read-only: {err}"),
            )
        })?;
        let integrity: String =
            ro.query_row("PRAGMA integrity_check", [], |row| row.get(0)).map_err(|err| {
                MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    format!("staged backup integrity_check failed: {err}"),
                )
            })?;
        if integrity != "ok" {
            return Err(MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("staged backup integrity_check reported: {integrity}"),
            ));
        }
        let restored_schema_version: u32 =
            ro.pragma_query_value(None, "user_version", |row| row.get(0)).map_err(|err| {
                MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    format!("could not read staged backup user_version: {err}"),
                )
            })?;
        if restored_schema_version == 0 {
            return Err(MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                "staged backup has user_version 0 (not a valid FathomDB database)",
            ));
        }
        Ok(restored_schema_version)
    })();

    let restored_schema_version = match stage_and_verify {
        Ok(ver) => ver,
        Err(err) => {
            let _ = std::fs::remove_file(&part_path);
            pending_lock.cleanup_if_created();
            return Err(err);
        }
    };

    let _lock =
        pending_lock.initialize().map_err(|err| map_open_error_for_migrate(err, SCHEMA_VERSION))?;

    // Unlink stale sidecars under `.lock` BEFORE atomically renaming the verified
    // backup over `canonical_db` so a crash after rename can never replay a stale
    // `-wal` or `-journal` against the restored database file.
    let mut removed_sidecars = Vec::new();
    for suffix in ["-wal", "-shm", "-journal"] {
        let sidecar = sidecar_path(&canonical_db, suffix);
        if std::fs::symlink_metadata(&sidecar).is_ok() {
            std::fs::remove_file(&sidecar).map_err(|err| {
                let _ = std::fs::remove_file(&part_path);
                MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    format!("failed to remove stale sidecar '{}': {err}", sidecar.display()),
                )
            })?;
            removed_sidecars.push(suffix.to_string());
        }
    }

    std::fs::rename(&part_path, &canonical_db).map_err(|err| {
        let _ = std::fs::remove_file(&part_path);
        MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            format!("failed to atomically replace database '{}': {err}", canonical_db.display()),
        )
    })?;

    #[cfg(unix)]
    if let Some(parent) = canonical_db.parent() {
        if let Ok(dir_handle) = File::open(parent) {
            let _ = dir_handle.sync_all();
        }
    }

    Ok(RestoreBackupReport {
        db_path: canonical_db,
        backup_path,
        backup_sha256: actual_sha,
        restored_schema_version,
        removed_sidecars,
    })
}

/// Read-only inspection of `_fathomdb_schema_migrations` (`fathomdb doctor migration-history`).
#[cfg(feature = "operator")]
pub fn read_migration_history(
    db_path: impl AsRef<Path>,
) -> Result<(u32, Vec<MigrationHistoryRow>), MigrateError> {
    let canonical_db = canonical_database_path(db_path.as_ref())
        .map_err(|err| map_open_error_for_migrate(err, SCHEMA_VERSION))?;
    validate_database_file(&canonical_db)
        .map_err(|err| map_open_error_for_migrate(err, SCHEMA_VERSION))?;
    configure_runtime_for_open().map_err(|err| {
        map_open_error_for_migrate(EngineOpenError::RuntimeConfiguration(err), SCHEMA_VERSION)
    })?;
    register_sqlite_vec_extension();

    // Only use non-immutable read-only WAL mode when a non-empty `-wal` exists;
    // quiescent DBs (absent or 0-byte `-wal`) open `immutable=1` so read-only
    // directories work and `-shm` is never created. Never rewrite `-shm` via
    // `ShmSnapshot` here because `doctor migration-history` may inspect a live DB.
    let wal_nonempty =
        std::fs::metadata(sidecar_path(&canonical_db, "-wal")).is_ok_and(|meta| meta.len() > 0);
    let ro = if wal_nonempty {
        Connection::open_with_flags(
            read_only_sqlite_uri(&canonical_db),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
                | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
    } else {
        Connection::open_with_flags(
            immutable_uri(&canonical_db),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
                | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
    }
    .map_err(|err| {
        MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            format!("failed to open database read-only for migration-history: {err}"),
        )
    })?;
    if wal_nonempty {
        let _ = ro.busy_timeout(std::time::Duration::from_millis(5_000));
    }
    let _ = ro.pragma_update(None, "query_only", "ON");
    let uv: u32 = ro.pragma_query_value(None, "user_version", |row| row.get(0)).map_err(|err| {
        MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            format!("failed to read PRAGMA user_version: {err}"),
        )
    })?;
    let has_table: bool = ro
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='_fathomdb_schema_migrations')",
            [],
            |row| row.get(0),
        )
        .map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("failed to inspect sqlite_master: {err}"),
            )
        })?;
    if !has_table {
        return Ok((uv, Vec::new()));
    }
    let mut stmt = ro
        .prepare(
            "SELECT to_version, from_version, step_id, step_checksum_sha256,
                    applied_at_ms, fathomdb_version, backup_sha256, duration_ms, mode
             FROM _fathomdb_schema_migrations
             ORDER BY to_version ASC",
        )
        .map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("failed to query _fathomdb_schema_migrations: {err}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| {
            let duration_i64: i64 = row.get(7)?;
            Ok(MigrationHistoryRow {
                to_version: row.get(0)?,
                from_version: row.get(1)?,
                step_id: row.get(2)?,
                step_checksum_sha256: row.get(3)?,
                applied_at_ms: row.get(4)?,
                fathomdb_version: row.get(5)?,
                backup_sha256: row.get(6)?,
                duration_ms: u64::try_from(duration_i64).unwrap_or(0),
                mode: row.get(8)?,
            })
        })
        .map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("failed to read _fathomdb_schema_migrations rows: {err}"),
            )
        })?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("failed to decode _fathomdb_schema_migrations rows: {err}"),
            )
        })?;
    Ok((uv, rows))
}

// ---------------------------------------------------------------------------
// Internal stage helpers
// ---------------------------------------------------------------------------

struct Stage2Preflight {
    seen_version: u32,
    preflight: MigratePreflightReport,
    queued_erasure_requests: u64,
}

fn resolve_chain(
    seen_version: u32,
    target_version: u32,
) -> Result<&'static [EngineMigrationStep], MigrateError> {
    if seen_version < FLOOR_SCHEMA_VERSION || seen_version > target_version {
        return Err(MigrateError {
            code: MigrateErrorCode::UnsupportedVersion,
            message: format!(
                "offline migrate supports Schema {FLOOR_SCHEMA_VERSION}..={target_version}; found user_version {seen_version}"
            ),
            seen_version: Some(seen_version),
            preflight: None,
            backup_path: None,
            backup_sha256: None,
            completed_steps: Vec::new(),
            failed_step: None,
        });
    }
    let start_idx = ENGINE_STEPS
        .iter()
        .position(|s| s.meta.from_version == seen_version)
        .ok_or_else(|| MigrateError {
            code: MigrateErrorCode::UnsupportedVersion,
            message: format!("no migration step starts at Schema {seen_version}"),
            seen_version: Some(seen_version),
            preflight: None,
            backup_path: None,
            backup_sha256: None,
            completed_steps: Vec::new(),
            failed_step: None,
        })?;
    let end_idx = ENGINE_STEPS
        .iter()
        .position(|s| s.meta.to_version == target_version)
        .ok_or_else(|| MigrateError {
            code: MigrateErrorCode::UnsupportedVersion,
            message: format!("no migration step ends at Schema {target_version}"),
            seen_version: Some(seen_version),
            preflight: None,
            backup_path: None,
            backup_sha256: None,
            completed_steps: Vec::new(),
            failed_step: None,
        })?;
    if start_idx > end_idx {
        return Err(MigrateError {
            code: MigrateErrorCode::UnsupportedVersion,
            message: format!(
                "offline migrate is forward-only; cannot migrate Schema {seen_version} -> {target_version}"
            ),
            seen_version: Some(seen_version),
            preflight: None,
            backup_path: None,
            backup_sha256: None,
            completed_steps: Vec::new(),
            failed_step: None,
        });
    }
    Ok(&ENGINE_STEPS[start_idx..=end_idx])
}

fn run_stage2_readonly_preflights(
    canonical_path: &Path,
    target_version: u32,
    requested_physical_erasure_policy: Option<crate::PhysicalErasurePolicy>,
) -> Result<Stage2Preflight, MigrateError> {
    // Immutable probe on main database file first.
    {
        let immutable = Connection::open_with_flags(
            immutable_uri(canonical_path),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
                | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
        .map_err(|error| {
            map_open_error_for_migrate(
                map_open_sqlite_error(error, OpenStage::HeaderProbe),
                target_version,
            )
        })?;
        immutable.pragma_update(None, "query_only", "ON").map_err(|error| {
            map_open_error_for_migrate(
                map_open_sqlite_error(error, OpenStage::SchemaProbe),
                target_version,
            )
        })?;
        probe_database_header(&immutable)
            .map_err(|err| map_open_error_for_migrate(err, target_version))?;
        probe_open_integrity(&immutable)
            .map_err(|err| map_open_error_for_migrate(err, target_version))?;
        reject_legacy_shape(&immutable)
            .map_err(|err| map_open_error_for_migrate(err, target_version))?;
    }

    // Refuse malformed or short non-empty WAL sidecar.
    let wal_header = classify_wal_sidecar(canonical_path)
        .map_err(|err| map_open_error_for_migrate(err, target_version))?;
    let malformed_wal = matches!(wal_header, WalSidecarHeader::Malformed { .. });
    let wal_short_nonempty = match std::fs::symlink_metadata(sidecar_path(canonical_path, "-wal")) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() {
                return Err(MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    "database WAL sidecar must be a regular file",
                ));
            }
            metadata.len() > 0 && metadata.len() < 32
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => {
            return Err(MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                "database WAL sidecar is not accessible",
            ));
        }
    };
    if malformed_wal || wal_short_nonempty {
        return Err(MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            "malformed WAL sidecar blocks migration; run `fathomdb recover` first",
        ));
    }

    // WAL-aware read-only snapshot for strict schema admission, erasure debt, and edge preflight.
    let ro = Connection::open_with_flags(
        read_only_sqlite_uri(canonical_path),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|error| {
        map_open_error_for_migrate(
            map_open_sqlite_error(error, OpenStage::WalReplay),
            target_version,
        )
    })?;
    ro.pragma_update(None, "query_only", "ON").map_err(|error| {
        map_open_error_for_migrate(
            map_open_sqlite_error(error, OpenStage::SchemaProbe),
            target_version,
        )
    })?;
    probe_database_header(&ro).map_err(|err| map_open_error_for_migrate(err, target_version))?;
    probe_open_integrity(&ro).map_err(|err| map_open_error_for_migrate(err, target_version))?;
    reject_legacy_shape(&ro).map_err(|err| map_open_error_for_migrate(err, target_version))?;

    let seen = ro.pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0)).map_err(
        |error| {
            map_open_error_for_migrate(
                map_open_sqlite_error(error, OpenStage::SchemaProbe),
                target_version,
            )
        },
    )?;

    if seen >= 36 {
        if let Some(requested_policy) = requested_physical_erasure_policy {
            let effective = erasure_maintenance::read_policy(&ro).map_err(|_| {
                MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    "physical erasure policy row is missing or corrupt",
                )
            })?;
            if requested_policy != effective {
                return Err(MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    "PHYSICAL_ERASURE_POLICY_MISMATCH: requested physical_erasure_policy does not match database policy",
                ));
            }
        }
    }

    if seen == target_version {
        let queued = count_queued_erasure_requests(&ro).unwrap_or(0);
        return Ok(Stage2Preflight {
            seen_version: seen,
            preflight: MigratePreflightReport {
                dangling_edge_endpoints: 0,
                superseded_edge_endpoints: 0,
            },
            queued_erasure_requests: queued,
        });
    }

    let chain = resolve_chain(seen, target_version)?;

    validate_schema_invariants(&ro, seen)
        .map_err(|err| map_open_error_for_migrate(err, target_version))?;
    projection_generation::current_generation(&ro).map_err(|err| {
        MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            format!("pre-upgrade Schema {seen} projection generation validation failed: {err}"),
        )
    })?;

    // Global fail-closed erasure debt check (HITL-3: preserves phase='queued').
    let queued_erasure_requests = check_no_unfinished_erasures(&ro, seen)?;

    // Global edge-endpoint parity preflight (matching Stage 7 collect_operator_edge_endpoint_findings).
    let preflight = count_edge_endpoint_preflight(&ro, seen)?;
    if preflight.dangling_edge_endpoints > 0 {
        return Err(MigrateError {
            code: MigrateErrorCode::DanglingEdges,
            message: format!(
                "refusing upgrade: found {} genuinely dangling active edge endpoint(s) (and {} superseded-only endpoint(s)); resolve dangling edges before migrating to Schema {target_version}",
                preflight.dangling_edge_endpoints, preflight.superseded_edge_endpoints
            ),
            seen_version: Some(seen),
            preflight: Some(preflight),
            backup_path: None,
            backup_sha256: None,
            completed_steps: Vec::new(),
            failed_step: None,
        });
    }

    for step in chain {
        (step.chain_preflight)(&ro, seen)?;
    }

    Ok(Stage2Preflight { seen_version: seen, preflight, queued_erasure_requests })
}

fn count_queued_erasure_requests(conn: &Connection) -> rusqlite::Result<u64> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM _fathomdb_erasure_requests WHERE phase = 'queued'",
        [],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(count).unwrap_or(0))
}

fn check_no_unfinished_erasures(conn: &Connection, from_version: u32) -> Result<u64, MigrateError> {
    let pending_closures = dependency_closure::pending_physical_closures(conn).map_err(|_| {
        MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            "could not inspect pending physical dependency closures",
        )
    })?;
    let physical_debt_count = physical_erasure::count_physical_debt(conn).map_err(|_| {
        MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            "could not inspect physical erasure diagnostics",
        )
    })?;
    // HITL-3: unadmitted `phase = 'queued'` explicit-maintenance requests are
    // preserved intact across migration; only in-progress phases refuse upgrade.
    let active_requests: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM _fathomdb_erasure_requests \
             WHERE phase IN ('executing', 'sanitizing', 'finalizing')",
            [],
            |row| row.get(0),
        )
        .map_err(|_| {
            MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                "could not inspect _fathomdb_erasure_requests",
            )
        })?;
    let pending_redactions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM operational_mutations WHERE collection_name = ?1",
            [erasure::ERASURE_PENDING_REDACTION_COLLECTION],
            |row| row.get(0),
        )
        .map_err(|_| {
            MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                "could not inspect telemetry redaction obligations",
            )
        })?;

    if !pending_closures.is_empty()
        || physical_debt_count > 0
        || active_requests > 0
        || pending_redactions > 0
    {
        return Err(MigrateError {
            code: MigrateErrorCode::PendingErasure,
            message: format!(
                "refusing upgrade with unfinished erasure obligations (pending_closures={}, physical_debt={}, active_requests={}, pending_redactions={}); complete physical debt using the source release's `fathomdb recover --accept-data-loss --complete-erasures` (or attach the original telemetry sink on the source Engine for redaction debt) before running `migrate`",
                pending_closures.len(),
                physical_debt_count,
                active_requests,
                pending_redactions
            ),
            seen_version: Some(from_version),
            preflight: None,
            backup_path: None,
            backup_sha256: None,
            completed_steps: Vec::new(),
            failed_step: None,
        });
    }
    Ok(count_queued_erasure_requests(conn).unwrap_or(0))
}

/// Edge-endpoint parity preflight matching Stage 7 `collect_operator_edge_endpoint_findings`:
/// Stage-7-exact edge-endpoint parity: matches `collect_operator_edge_endpoint_findings`
/// (`data_plane_integrity.rs`). Admits either a current active node (`superseded_at IS NULL
/// AND state = 'active'`) OR a genuine historical superseded-only active node (no
/// `superseded_at IS NULL` row and at least one `superseded_at IS NOT NULL AND state = 'active'`
/// row), scoped by `n.scope = ep.scope` for `seen_version >= 38`.
fn count_edge_endpoint_preflight(
    conn: &Connection,
    seen_version: u32,
) -> Result<MigratePreflightReport, MigrateError> {
    let sql = if seen_version >= 38 {
        "SELECT
            COALESCE(SUM(CASE
                WHEN NOT (
                    EXISTS (
                        SELECT 1 FROM canonical_nodes n
                        WHERE n.logical_id = ep.endpoint_id
                          AND n.scope = ep.scope
                          AND n.superseded_at IS NULL
                          AND n.state = 'active'
                    )
                    OR (
                        NOT EXISTS (
                            SELECT 1 FROM canonical_nodes n
                            WHERE n.logical_id = ep.endpoint_id
                              AND n.scope = ep.scope
                              AND n.superseded_at IS NULL
                        )
                        AND EXISTS (
                            SELECT 1 FROM canonical_nodes n
                            WHERE n.logical_id = ep.endpoint_id
                              AND n.scope = ep.scope
                              AND n.superseded_at IS NOT NULL
                              AND n.state = 'active'
                        )
                    )
                ) THEN 1 ELSE 0
            END), 0) AS dangling_count,
            COALESCE(SUM(CASE
                WHEN NOT EXISTS (
                    SELECT 1 FROM canonical_nodes n
                    WHERE n.logical_id = ep.endpoint_id
                      AND n.scope = ep.scope
                      AND n.superseded_at IS NULL
                ) AND EXISTS (
                    SELECT 1 FROM canonical_nodes n
                    WHERE n.logical_id = ep.endpoint_id
                      AND n.scope = ep.scope
                      AND n.superseded_at IS NOT NULL
                      AND n.state = 'active'
                ) THEN 1 ELSE 0
            END), 0) AS superseded_count
         FROM (
            SELECT from_id AS endpoint_id, scope FROM canonical_edges WHERE superseded_at IS NULL
            UNION ALL
            SELECT to_id AS endpoint_id, scope FROM canonical_edges WHERE superseded_at IS NULL
         ) ep"
    } else {
        "SELECT
            COALESCE(SUM(CASE
                WHEN NOT (
                    EXISTS (
                        SELECT 1 FROM canonical_nodes n
                        WHERE n.logical_id = ep.endpoint_id
                          AND n.superseded_at IS NULL
                          AND n.state = 'active'
                    )
                    OR (
                        NOT EXISTS (
                            SELECT 1 FROM canonical_nodes n
                            WHERE n.logical_id = ep.endpoint_id
                              AND n.superseded_at IS NULL
                        )
                        AND EXISTS (
                            SELECT 1 FROM canonical_nodes n
                            WHERE n.logical_id = ep.endpoint_id
                              AND n.superseded_at IS NOT NULL
                              AND n.state = 'active'
                        )
                    )
                ) THEN 1 ELSE 0
            END), 0) AS dangling_count,
            COALESCE(SUM(CASE
                WHEN NOT EXISTS (
                    SELECT 1 FROM canonical_nodes n
                    WHERE n.logical_id = ep.endpoint_id
                      AND n.superseded_at IS NULL
                ) AND EXISTS (
                    SELECT 1 FROM canonical_nodes n
                    WHERE n.logical_id = ep.endpoint_id
                      AND n.superseded_at IS NOT NULL
                      AND n.state = 'active'
                ) THEN 1 ELSE 0
            END), 0) AS superseded_count
         FROM (
            SELECT from_id AS endpoint_id FROM canonical_edges WHERE superseded_at IS NULL
            UNION ALL
            SELECT to_id AS endpoint_id FROM canonical_edges WHERE superseded_at IS NULL
         ) ep"
    };
    let (dangling, superseded): (i64, i64) =
        conn.query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?))).map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("failed to run read-only edge endpoint preflight: {err}"),
            )
        })?;
    Ok(MigratePreflightReport {
        dangling_edge_endpoints: u64::try_from(dangling).unwrap_or(0),
        superseded_edge_endpoints: u64::try_from(superseded).unwrap_or(0),
    })
}

fn validate_and_prepare_backup_dir(
    backup_dir_requested: &Path,
    canonical_db: &Path,
) -> Result<PathBuf, MigrateError> {
    if backup_dir_requested.as_os_str().is_empty() {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            "backup directory path must not be empty",
        ));
    }
    if let Ok(meta) = std::fs::metadata(backup_dir_requested) {
        if !meta.is_dir() {
            return Err(MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                format!(
                    "backup path '{}' exists and is not a directory",
                    backup_dir_requested.display()
                ),
            ));
        }
    } else {
        std::fs::create_dir_all(backup_dir_requested).map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                format!(
                    "failed to create backup directory '{}': {err}",
                    backup_dir_requested.display()
                ),
            )
        })?;
    }
    let canon_dir = backup_dir_requested.canonicalize().map_err(|err| {
        MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!(
                "backup directory '{}' is not accessible: {err}",
                backup_dir_requested.display()
            ),
        )
    })?;
    if !canon_dir.is_dir() {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!("backup path '{}' is not a directory", canon_dir.display()),
        ));
    }
    if canon_dir == canonical_db {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            "backup directory must not equal the live database path",
        ));
    }
    if canonical_db.parent() == Some(canon_dir.as_path()) {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            "backup directory must not equal the live database's parent directory",
        ));
    }
    Ok(canon_dir)
}

fn open_hardened_rw_connection(
    canonical_path: &Path,
    target_version: u32,
) -> Result<Connection, MigrateError> {
    let conn = Connection::open_with_flags(
        sqlite_uri(canonical_path, "mode=rw"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|error| {
        map_open_error_for_migrate(
            map_open_sqlite_error(error, OpenStage::WalReplay),
            target_version,
        )
    })?;
    conn.busy_timeout(Duration::ZERO).map_err(|error| {
        map_open_error_for_migrate(
            map_open_sqlite_error(error, OpenStage::WalReplay),
            target_version,
        )
    })?;
    conn.pragma_update(None, "secure_delete", "ON").map_err(|error| {
        map_open_error_for_migrate(
            map_open_sqlite_error(error, OpenStage::WalReplay),
            target_version,
        )
    })?;
    conn.pragma_update(None, "synchronous", "FULL").map_err(|error| {
        map_open_error_for_migrate(
            map_open_sqlite_error(error, OpenStage::WalReplay),
            target_version,
        )
    })?;
    conn.pragma_update(None, "foreign_keys", "OFF").map_err(|error| {
        map_open_error_for_migrate(
            map_open_sqlite_error(error, OpenStage::WalReplay),
            target_version,
        )
    })?;
    Ok(conn)
}

fn checkpoint_truncate_quiescent(
    conn: &Connection,
    db_path: &Path,
    target_version: u32,
) -> Result<(), MigrateError> {
    let (busy, _log_frames, _checkpointed_frames): (i64, i64, i64) = conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(|error| {
            map_open_error_for_migrate(
                map_open_sqlite_error(error, OpenStage::WalReplay),
                target_version,
            )
        })?;
    if busy != 0 {
        return Err(MigrateError::simple(
            MigrateErrorCode::LockHeld,
            format!("WAL checkpoint(TRUNCATE) reported busy={busy}; database is not quiescent"),
        ));
    }
    match std::fs::metadata(sidecar_path(db_path, "-wal")) {
        Ok(meta) if meta.len() > 0 => {
            return Err(MigrateError::simple(
                MigrateErrorCode::LockHeld,
                "WAL sidecar remains non-empty after TRUNCATE checkpoint",
            ));
        }
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("could not verify WAL sidecar after checkpoint: {err}"),
            ));
        }
    }
    Ok(())
}

fn check_post_truncate_free_space(
    canonical_db: &Path,
    canon_backup_dir: &Path,
) -> Result<(), MigrateError> {
    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::MetadataExt;

        let db_bytes = std::fs::metadata(canonical_db).map(|m| m.len()).unwrap_or(0);
        if db_bytes == 0 {
            return Ok(());
        }
        let db_parent = canonical_db.parent().unwrap_or_else(|| Path::new("."));
        let avail_bytes = |dir: &Path| -> Result<u64, MigrateError> {
            let cstr = CString::new(dir.as_os_str().as_bytes()).map_err(|_| {
                MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!("path contains interior NUL byte: '{}'", dir.display()),
                )
            })?;
            let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
            let rc = unsafe { libc::statvfs(cstr.as_ptr(), &mut stat) };
            if rc != 0 {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "failed to query filesystem free space for '{}': {}",
                        dir.display(),
                        std::io::Error::last_os_error()
                    ),
                ));
            }
            Ok((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
        };
        let same_fs = match (std::fs::metadata(db_parent), std::fs::metadata(canon_backup_dir)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev(),
            _ => false,
        };
        if same_fs {
            let required = (db_bytes.saturating_mul(22)) / 10;
            let avail = avail_bytes(canon_backup_dir)?;
            if avail < required {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "insufficient free space on shared filesystem: need >= {required} bytes (2.2x DB size), available {avail} bytes"
                    ),
                ));
            }
        } else {
            let required = (db_bytes.saturating_mul(12)) / 10;
            let backup_avail = avail_bytes(canon_backup_dir)?;
            if backup_avail < required {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "insufficient free space in backup directory: need >= {required} bytes (1.2x DB size), available {backup_avail} bytes"
                    ),
                ));
            }
            let db_avail = avail_bytes(db_parent)?;
            if db_avail < required {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "insufficient free space on database filesystem: need >= {required} bytes (1.2x DB size), available {db_avail} bytes"
                    ),
                ));
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let db_bytes = std::fs::metadata(canonical_db).map(|m| m.len()).unwrap_or(0);
        let db_parent = canonical_db.parent().unwrap_or_else(|| Path::new("."));
        let avail_bytes = |dir: &Path| -> Result<u64, MigrateError> {
            let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            let mut free_bytes_available: u64 = 0;
            let ok = unsafe {
                GetDiskFreeSpaceExW(
                    wide.as_ptr(),
                    &mut free_bytes_available,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "failed to query filesystem free space for '{}': {}",
                        dir.display(),
                        std::io::Error::last_os_error()
                    ),
                ));
            }
            Ok(free_bytes_available)
        };
        let same_volume = db_parent.components().next() == canon_backup_dir.components().next();
        if same_volume {
            let required = (db_bytes.saturating_mul(22)) / 10;
            let avail = avail_bytes(canon_backup_dir)?;
            if avail < required {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "insufficient free space on shared volume: need >= {required} bytes (2.2x DB size), available {avail} bytes"
                    ),
                ));
            }
        } else {
            let required = (db_bytes.saturating_mul(12)) / 10;
            let backup_avail = avail_bytes(canon_backup_dir)?;
            if backup_avail < required {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "insufficient free space in backup directory: need >= {required} bytes (1.2x DB size), available {backup_avail} bytes"
                    ),
                ));
            }
            let db_avail = avail_bytes(db_parent)?;
            if db_avail < required {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "insufficient free space on database volume: need >= {required} bytes (1.2x DB size), available {db_avail} bytes"
                    ),
                ));
            }
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (canonical_db, canon_backup_dir);
    }
    Ok(())
}

/// Stage 4: Single atomic streaming 64 KiB backup via `.part` -> `fsync` ->
/// SHA-256 verify -> atomic rename -> `.sha256.part` -> `fsync` -> rename.
fn write_verified_backup_atomic(
    canonical_db: &Path,
    backup_dir: &Path,
    from_version: u32,
) -> Result<(PathBuf, PathBuf, String), MigrateError> {
    let stem = canonical_db
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("database");
    let utc = format_utc_compact(SystemTime::now());
    let pid = std::process::id();

    let (backup_path, part_path, mut part_file) =
        allocate_unique_backup_part(backup_dir, canonical_db, stem, from_version, &utc, pid)?;

    let source_sha_res: std::io::Result<String> = (|| {
        let mut src = File::open(canonical_db)?;
        let mut hasher = sha2::Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            part_file.write_all(&buf[..n])?;
        }
        part_file.sync_all()?;
        Ok(hex_encode(hasher.finalize().as_slice()))
    })();
    drop(part_file);

    let source_sha256 = match source_sha_res {
        Ok(sha) => sha,
        Err(err) => {
            let _ = std::fs::remove_file(&part_path);
            return Err(MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                format!("failed to write pre-upgrade backup '{}': {err}", part_path.display()),
            ));
        }
    };

    let backup_sha256 = sha256_path(&part_path).map_err(|err| {
        let _ = std::fs::remove_file(&part_path);
        MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!("failed to re-read backup for SHA-256 verification: {err}"),
        )
    })?;
    if backup_sha256 != source_sha256 {
        let _ = std::fs::remove_file(&part_path);
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!(
                "backup SHA-256 verification mismatch (source={source_sha256}, backup={backup_sha256})"
            ),
        ));
    }

    std::fs::rename(&part_path, &backup_path).map_err(|err| {
        let _ = std::fs::remove_file(&part_path);
        MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!("failed to atomically finalize backup '{}': {err}", backup_path.display()),
        )
    })?;

    let mut sha_os = backup_path.as_os_str().to_os_string();
    sha_os.push(".sha256");
    let backup_sha256_path = PathBuf::from(sha_os);
    let mut sha_part_os = backup_sha256_path.as_os_str().to_os_string();
    sha_part_os.push(".part");
    let sha_part_path = PathBuf::from(sha_part_os);

    let backup_name = backup_path.file_name().and_then(|n| n.to_str()).unwrap_or("backup.sqlite");
    let receipt = format!("{backup_sha256}  {backup_name}\n");
    let write_sha_res: std::io::Result<()> = (|| {
        let mut sha_file = open_regular_file_nofollow(&sha_part_path, true, true)?;
        sha_file.write_all(receipt.as_bytes())?;
        sha_file.sync_all()?;
        drop(sha_file);
        std::fs::rename(&sha_part_path, &backup_sha256_path)?;
        Ok(())
    })();
    if let Err(err) = write_sha_res {
        let _ = std::fs::remove_file(&sha_part_path);
        let _ = std::fs::remove_file(&backup_path);
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!("failed to write SHA-256 receipt '{}': {err}", backup_sha256_path.display()),
        ));
    }

    #[cfg(unix)]
    if let Ok(dir_handle) = File::open(backup_dir) {
        let _ = dir_handle.sync_all();
    }

    Ok((backup_path, backup_sha256_path, backup_sha256))
}

fn allocate_unique_backup_part(
    backup_dir: &Path,
    canonical_db: &Path,
    stem: &str,
    from_version: u32,
    utc: &str,
    pid: u32,
) -> Result<(PathBuf, PathBuf, File), MigrateError> {
    for attempt in 0u32..1_000 {
        let filename = if attempt == 0 {
            format!("{stem}.schema{from_version}.{utc}-{pid}.sqlite")
        } else {
            format!("{stem}.schema{from_version}.{utc}-{pid}-{attempt}.sqlite")
        };
        let final_path = backup_dir.join(&filename);
        if final_path == canonical_db {
            return Err(MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                "computed backup path collides with the live database path",
            ));
        }
        if final_path.exists() {
            continue;
        }
        let mut part_os = final_path.as_os_str().to_os_string();
        part_os.push(".part");
        let part_path = PathBuf::from(part_os);
        match open_regular_file_nofollow(&part_path, true, true) {
            Ok(file) => return Ok((final_path, part_path, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "failed to create backup staging file '{}': {err}",
                        part_path.display()
                    ),
                ));
            }
        }
    }
    Err(MigrateError::simple(
        MigrateErrorCode::BackupDirInvalid,
        "could not allocate a unique backup filename in backup directory",
    ))
}

const PENDING_MIGRATION_STEP_KEY_PREFIX: &str = "_fathomdb_pending_migration_step_";

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedPendingStep {
    from_version: u32,
    to_version: u32,
    step_id: String,
    step_checksum_sha256: String,
    duration_ms: u64,
    applied_at_ms: i64,
    backup_sha256: String,
}

fn persist_pending_pre40_step(
    conn: &Connection,
    record: &MigrateStepRecord,
    backup_sha256: &str,
) -> Result<(), String> {
    let key = format!("{PENDING_MIGRATION_STEP_KEY_PREFIX}{}", record.to_version);
    let payload = serde_json::to_string(&PersistedPendingStep {
        from_version: record.from_version,
        to_version: record.to_version,
        step_id: record.step_id.clone(),
        step_checksum_sha256: record.step_checksum_sha256.clone(),
        duration_ms: record.duration_ms,
        applied_at_ms: record.applied_at_ms,
        backup_sha256: backup_sha256.to_string(),
    })
    .map_err(|err| format!("failed to serialize pending pre-40 step {}: {err}", record.step_id))?;
    conn.execute(
        "INSERT OR REPLACE INTO _fathomdb_open_state(key, value) VALUES (?1, ?2)",
        rusqlite::params![key, payload],
    )
    .map_err(|err| format!("failed to persist pending pre-40 step {}: {err}", record.step_id))?;
    Ok(())
}

fn drain_pending_pre40_steps(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare(
            "SELECT key, value FROM _fathomdb_open_state
             WHERE substr(key, 1, ?1) = ?2
             ORDER BY key ASC",
        )
        .map_err(|err| format!("failed to query pending pre-40 migration steps: {err}"))?;
    let prefix_len = PENDING_MIGRATION_STEP_KEY_PREFIX.len() as i64;
    let rows = stmt
        .query_map(rusqlite::params![prefix_len, PENDING_MIGRATION_STEP_KEY_PREFIX], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| format!("failed to iterate pending pre-40 migration steps: {err}"))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|err| format!("failed to read pending pre-40 migration steps: {err}"))?;
    drop(stmt);

    let mut parsed: Vec<PersistedPendingStep> = Vec::with_capacity(rows.len());
    for (key, raw) in rows {
        let step: PersistedPendingStep = serde_json::from_str(&raw).map_err(|err| {
            format!("corrupt pending pre-40 migration step record '{key}': {err}")
        })?;
        parsed.push(step);
    }
    parsed.sort_by_key(|step| step.to_version);
    for step in parsed {
        let record = MigrateStepRecord {
            from_version: step.from_version,
            to_version: step.to_version,
            step_id: step.step_id,
            step_checksum_sha256: step.step_checksum_sha256,
            duration_ms: step.duration_ms,
            applied_at_ms: step.applied_at_ms,
        };
        insert_offline_ledger_row_if_absent(conn, &record, &step.backup_sha256)?;
    }
    conn.execute(
        "DELETE FROM _fathomdb_open_state WHERE substr(key, 1, ?1) = ?2",
        rusqlite::params![prefix_len, PENDING_MIGRATION_STEP_KEY_PREFIX],
    )
    .map_err(|err| format!("failed to clear pending pre-40 migration steps: {err}"))?;
    Ok(())
}

fn insert_offline_ledger_row_if_absent(
    conn: &Connection,
    record: &MigrateStepRecord,
    backup_sha256: &str,
) -> Result<(), String> {
    let duration_i64 = i64::try_from(record.duration_ms).unwrap_or(i64::MAX);
    conn.execute(
        "INSERT OR IGNORE INTO _fathomdb_schema_migrations (
             to_version, from_version, step_id, step_checksum_sha256,
             applied_at_ms, fathomdb_version, backup_sha256, duration_ms, mode
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'offline_migrate')",
        rusqlite::params![
            record.to_version,
            record.from_version,
            record.step_id,
            record.step_checksum_sha256,
            record.applied_at_ms,
            env!("CARGO_PKG_VERSION"),
            backup_sha256,
            duration_i64,
        ],
    )
    .map_err(|err| {
        format!("failed to insert _fathomdb_schema_migrations row for {}: {err}", record.step_id)
    })?;
    Ok(())
}

fn insert_offline_ledger_row(
    conn: &Connection,
    record: &MigrateStepRecord,
    backup_sha256: &str,
) -> Result<(), String> {
    let duration_i64 = i64::try_from(record.duration_ms).unwrap_or(i64::MAX);
    conn.execute(
        "INSERT INTO _fathomdb_schema_migrations (
             to_version, from_version, step_id, step_checksum_sha256,
             applied_at_ms, fathomdb_version, backup_sha256, duration_ms, mode
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'offline_migrate')",
        rusqlite::params![
            record.to_version,
            record.from_version,
            record.step_id,
            record.step_checksum_sha256,
            record.applied_at_ms,
            env!("CARGO_PKG_VERSION"),
            backup_sha256,
            duration_i64,
        ],
    )
    .map_err(|err| {
        format!("failed to insert _fathomdb_schema_migrations row for {}: {err}", record.step_id)
    })?;
    Ok(())
}

fn check_foreign_key_violations(
    conn: &Connection,
    target_version: u32,
    preflight: MigratePreflightReport,
    backup_path: &Path,
    backup_sha256: &str,
    completed_steps: &[MigrateStepRecord],
) -> Result<(), MigrateError> {
    let mut stmt = conn.prepare("PRAGMA foreign_key_check").map_err(|err| MigrateError {
        code: MigrateErrorCode::DatabaseInvalid,
        message: format!("failed to prepare PRAGMA foreign_key_check: {err}"),
        seen_version: Some(target_version),
        preflight: Some(preflight),
        backup_path: Some(backup_path.to_path_buf()),
        backup_sha256: Some(backup_sha256.to_string()),
        completed_steps: completed_steps.to_vec(),
        failed_step: None,
    })?;
    let mut rows = stmt.query([]).map_err(|err| MigrateError {
        code: MigrateErrorCode::DatabaseInvalid,
        message: format!("failed to run PRAGMA foreign_key_check: {err}"),
        seen_version: Some(target_version),
        preflight: Some(preflight),
        backup_path: Some(backup_path.to_path_buf()),
        backup_sha256: Some(backup_sha256.to_string()),
        completed_steps: completed_steps.to_vec(),
        failed_step: None,
    })?;
    if rows
        .next()
        .map_err(|err| {
            MigrateError::simple(
                MigrateErrorCode::DatabaseInvalid,
                format!("foreign_key_check read error: {err}"),
            )
        })?
        .is_some()
    {
        return Err(MigrateError {
            code: MigrateErrorCode::DatabaseInvalid,
            message: format!("PRAGMA foreign_key_check reported violations after Schema {target_version} upgrade"),
            seen_version: Some(target_version),
            preflight: Some(preflight),
            backup_path: Some(backup_path.to_path_buf()),
            backup_sha256: Some(backup_sha256.to_string()),
            completed_steps: completed_steps.to_vec(),
            failed_step: None,
        });
    }
    Ok(())
}

fn validate_database_file(path: &Path) -> Result<(), EngineOpenError> {
    let metadata = std::fs::metadata(path).map_err(|_| EngineOpenError::Io {
        message: "migration requires an existing database file".to_string(),
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(EngineOpenError::Io {
            message: "migration requires a non-empty regular database file".to_string(),
        });
    }
    Ok(())
}

#[cfg(feature = "operator")]
fn reject_nonempty_journal(canonical_path: &Path) -> Result<(), MigrateError> {
    match std::fs::symlink_metadata(sidecar_path(canonical_path, "-journal")) {
        Ok(metadata) if !metadata.file_type().is_file() => Err(MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            "database rollback journal must be a regular file",
        )),
        Ok(metadata) if metadata.len() > 0 => Err(MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            "non-empty rollback journal blocks offline migration",
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            "database rollback journal is not accessible",
        )),
    }
}

/// Under the exclusive `.lock`, validate `-journal` is a regular file (never a
/// symlink or FIFO) and, when a non-empty hot rollback journal is present from
/// an interrupted `journal_mode=DELETE` migration/write, replay it cleanly via
/// SQLite's own rollback recovery before Stage 2 read-only preflights.
fn recover_hot_journal_under_lock(
    canonical_path: &Path,
    target_version: u32,
) -> Result<(), MigrateError> {
    let journal_path = sidecar_path(canonical_path, "-journal");
    match std::fs::symlink_metadata(&journal_path) {
        Ok(metadata) if !metadata.file_type().is_file() => Err(MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            "database rollback journal must be a regular file",
        )),
        Ok(metadata) if metadata.len() > 0 => {
            let conn = open_hardened_rw_connection(canonical_path, target_version)?;
            // Trigger SQLite hot-journal rollback recovery on read, and if a
            // zeroed-header or PERSIST-mode journal file remains, let SQLite
            // finalize/delete it via a no-op IMMEDIATE transaction.
            let qc: String =
                conn.query_row("PRAGMA quick_check(1)", [], |row| row.get(0)).map_err(|err| {
                    MigrateError::simple(
                        MigrateErrorCode::DatabaseInvalid,
                        format!("hot rollback journal recovery failed PRAGMA quick_check: {err}"),
                    )
                })?;
            if qc != "ok" {
                drop(conn);
                return Err(MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    format!("hot rollback journal recovery reported PRAGMA quick_check='{qc}'"),
                ));
            }
            if std::fs::symlink_metadata(&journal_path).is_ok_and(|m| m.len() > 0) {
                let _ = conn.execute_batch("BEGIN IMMEDIATE; ROLLBACK;");
            }
            drop(conn);
            if let Ok(post_meta) = std::fs::symlink_metadata(&journal_path) {
                if !post_meta.file_type().is_file() || post_meta.len() > 0 {
                    return Err(MigrateError::simple(
                        MigrateErrorCode::DatabaseInvalid,
                        "non-empty rollback journal remained after recovery",
                    ));
                }
            }
            Ok(())
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(MigrateError::simple(
            MigrateErrorCode::DatabaseInvalid,
            "database rollback journal is not accessible",
        )),
    }
}

fn validate_schema_invariants(
    connection: &Connection,
    schema_version: u32,
) -> Result<(), EngineOpenError> {
    if schema_version >= 36 {
        erasure_maintenance::read_policy(connection)
            .map_err(|_| schema_corruption("_fathomdb_open_state"))?;
        erasure_queue::validate(connection)
            .map_err(|_| schema_corruption("_fathomdb_erasure_requests"))?;
    }
    validate_dependency_generation_on_open(connection, schema_version)?;
    frozen_read::validate_on_open(connection, schema_version)
        .map_err(|_| schema_corruption("_fathomdb_read_visibility_state"))?;
    dependency_closure::validate_closure_state_on_open(connection, schema_version)?;
    physical_erasure::validate_state(connection)
        .map_err(|_| schema_corruption("_fathomdb_open_state"))?;
    if schema_version >= 39 {
        let vec_exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='vector_default')",
                [],
                |row| row.get(0),
            )
            .map_err(|_| schema_corruption("vector_default"))?;
        if vec_exists
            && !crate::vector_storage::vector_partition_has_scope_column(connection)
                .map_err(|_| schema_corruption("vector_default"))?
        {
            return Err(schema_corruption("vector_default"));
        }
    }
    if schema_version >= SCHEMA_VERSION {
        // SM-REQ-10 Stage 6: audit sqlite_master against TABLE_MANIFEST (rejects
        // unclassified/stray `_tmp` tables) and verify all required tables &
        // built-in non-visibility triggers exist.
        let audited = crate::export_manifest::audit_schema_39_sqlite_master(connection)
            .map_err(|_| schema_corruption("sqlite_master"))?;
        for entry in fathomdb_schema::TABLE_MANIFEST {
            // `vector_default` is lazily materialized when an embedder is used.
            if entry.name == "vector_default" {
                continue;
            }
            if !audited.contains_key(entry.name) {
                return Err(schema_corruption(entry.name));
            }
        }
        for trigger_name in fathomdb_schema::BUILTIN_NON_VISIBILITY_TRIGGERS {
            let exists: bool = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='trigger' AND name=?1)",
                    [*trigger_name],
                    |row| row.get(0),
                )
                .map_err(|_| schema_corruption("sqlite_master"))?;
            if !exists {
                return Err(schema_corruption("sqlite_master"));
            }
        }
    }
    Ok(())
}

fn schema_corruption(table: &'static str) -> EngineOpenError {
    EngineOpenError::Corruption(CorruptionDetail {
        kind: CorruptionKind::SchemaInconsistent,
        stage: OpenStage::SchemaProbe,
        locator: CorruptionLocator::TableRow { table, rowid: 0 },
        recovery_hint: RecoveryHint {
            code: "E_CORRUPT_SCHEMA",
            doc_anchor: "design/recovery.md#schema-inconsistent",
        },
    })
}

fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut sidecar = path.as_os_str().to_os_string();
    sidecar.push(suffix);
    PathBuf::from(sidecar)
}

fn immutable_uri(path: &Path) -> String {
    sqlite_uri(path, "immutable=1")
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn sha256_path(path: &Path) -> std::io::Result<String> {
    let mut file = open_regular_file_nofollow(path, false, false)?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_encode(hasher.finalize().as_slice()))
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Format a [`SystemTime`] as compact UTC `YYYYMMDDTHHMMSSZ` (Howard Hinnant civil-from-days).
fn format_utc_compact(now: SystemTime) -> String {
    let secs = now.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

fn map_open_error_for_migrate(err: EngineOpenError, target_version: u32) -> MigrateError {
    match err {
        EngineOpenError::DatabaseLocked { holder_pid } => MigrateError::simple(
            MigrateErrorCode::LockHeld,
            match holder_pid {
                Some(pid) => format!("database lock is held by pid {pid}"),
                None => "database lock is held by another process".to_string(),
            },
        ),
        EngineOpenError::IncompatibleSchemaVersion { seen, .. } if seen == target_version => {
            MigrateError {
                code: MigrateErrorCode::AlreadyCurrent,
                message: format!("database is already at Schema {target_version}"),
                seen_version: Some(seen),
                preflight: None,
                backup_path: None,
                backup_sha256: None,
                completed_steps: Vec::new(),
                failed_step: None,
            }
        }
        EngineOpenError::IncompatibleSchemaVersion { seen, .. } => MigrateError {
            code: MigrateErrorCode::UnsupportedVersion,
            message: format!(
                "offline migrate supports Schema {FLOOR_SCHEMA_VERSION}..={target_version}; found user_version {seen}"
            ),
            seen_version: Some(seen),
            preflight: None,
            backup_path: None,
            backup_sha256: None,
            completed_steps: Vec::new(),
            failed_step: None,
        },
        other => MigrateError::simple(MigrateErrorCode::DatabaseInvalid, other.to_string()),
    }
}

/// Read-only backup-dir validation for SDK opt-in `Engine.open(..., migrate=true)`
/// so invalid backup dirs (existing regular file, DB parent collision) fail closed
/// even on fresh or already-current Schema-40 stores without creating directories.
pub(crate) fn preflight_backup_dir_for_sdk_open(
    db_path: &Path,
    backup_dir: &Path,
) -> Result<(), MigrateError> {
    if backup_dir.as_os_str().is_empty() {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            "migrate=true requires an explicit non-empty migrate_backup_dir",
        ));
    }
    match std::fs::symlink_metadata(backup_dir) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let target_meta = std::fs::metadata(backup_dir).map_err(|_| {
                MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!(
                        "backup path '{}' is a dangling or inaccessible symlink",
                        backup_dir.display()
                    ),
                )
            })?;
            if !target_meta.is_dir() {
                return Err(MigrateError::simple(
                    MigrateErrorCode::BackupDirInvalid,
                    format!("backup path '{}' exists and is not a directory", backup_dir.display()),
                ));
            }
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                format!("backup path '{}' exists and is not a directory", backup_dir.display()),
            ));
        }
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => {
            return Err(MigrateError::simple(
                MigrateErrorCode::BackupDirInvalid,
                format!("backup path '{}' is not accessible", backup_dir.display()),
            ));
        }
    }
    let resolved_db = std::fs::canonicalize(db_path).unwrap_or_else(|_| db_path.to_path_buf());
    let db_parent = resolved_db
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canon_db_parent =
        std::fs::canonicalize(db_parent).unwrap_or_else(|_| db_parent.to_path_buf());
    let canon_backup =
        std::fs::canonicalize(backup_dir).unwrap_or_else(|_| backup_dir.to_path_buf());
    if canon_backup == canon_db_parent {
        return Err(MigrateError::simple(
            MigrateErrorCode::BackupDirInvalid,
            format!(
                "migrate_backup_dir '{}' must not equal the database parent directory '{}'",
                canon_backup.display(),
                canon_db_parent.display()
            ),
        ));
    }
    Ok(())
}

/// Map a [`MigrateError`] into an [`EngineOpenError`] for opt-in SDK opens (`HITL-1`).
pub(crate) fn map_migrate_error_to_open_error(err: MigrateError) -> EngineOpenError {
    match err.code {
        MigrateErrorCode::LockHeld => {
            let holder_pid = err
                .message
                .strip_prefix("database lock is held by pid ")
                .and_then(|s| s.parse::<u32>().ok());
            EngineOpenError::DatabaseLocked { holder_pid }
        }
        MigrateErrorCode::UnsupportedVersion => EngineOpenError::IncompatibleSchemaVersion {
            seen: err.seen_version.unwrap_or(0),
            supported: SCHEMA_VERSION,
        },
        MigrateErrorCode::RollbackFailedOrDdlAborted => {
            if let Some(ref step) = err.failed_step {
                let before = err.seen_version.unwrap_or(0);
                let current = err.completed_steps.last().map(|s| s.to_version).unwrap_or(before);
                let step_id = ENGINE_STEPS
                    .iter()
                    .find(|s| s.meta.id == step.as_str())
                    .map(|s| s.meta.to_version)
                    .unwrap_or(current.saturating_add(1));
                EngineOpenError::MigrationError {
                    schema_version_before: before,
                    schema_version_current: current,
                    step_id,
                }
            } else {
                EngineOpenError::Io { message: err.to_string() }
            }
        }
        MigrateErrorCode::DatabaseInvalid
            if err.message.starts_with("PHYSICAL_ERASURE_POLICY_MISMATCH:") =>
        {
            EngineOpenError::EngineConfiguration(
                crate::EngineConfigurationError::PhysicalErasurePolicyMismatch,
            )
        }
        MigrateErrorCode::BackupDirInvalid
        | MigrateErrorCode::PendingErasure
        | MigrateErrorCode::DanglingEdges
        | MigrateErrorCode::AlreadyCurrent
        | MigrateErrorCode::DatabaseInvalid => EngineOpenError::Io { message: err.to_string() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_steps_bijection_with_schema_upgrade_steps() {
        assert_eq!(
            ENGINE_STEPS.len(),
            UPGRADE_STEPS.len(),
            "ENGINE_STEPS and fathomdb_schema::UPGRADE_STEPS must be 1:1"
        );
        for (engine_step, schema_step) in ENGINE_STEPS.iter().zip(UPGRADE_STEPS.iter()) {
            assert_eq!(engine_step.meta.from_version, schema_step.from_version);
            assert_eq!(engine_step.meta.to_version, schema_step.to_version);
            assert_eq!(engine_step.meta.id, schema_step.id);
            assert_eq!(engine_step.meta.step_checksum_sha256, schema_step.step_checksum_sha256);
        }
        assert_eq!(
            ENGINE_STEPS.last().expect("non-empty ENGINE_STEPS").meta.to_version,
            SCHEMA_VERSION
        );
    }
}
