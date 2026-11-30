//! Operator/CLI facade over the un-gated [`crate::migration_runner`].
//!
//! Adds the operator-only 3-section [`IntegrityReport`] and [`PendingErasure`]
//! verification in Stage 7, and retains the `migrate_37_to_38` / `migrate_38_to_39`
//! compatibility wrappers alongside the standing multi-version [`migrate_to_current`],
//! [`plan_migration_chain`], [`restore_migration_backup`], and
//! [`read_migration_history`] entry points.

#![allow(clippy::result_large_err)]

use super::*;

#[cfg(any(test, feature = "migration-test-hooks"))]
pub use crate::migration_runner::arm_migrate_before_version_stamp_hook_for_test;
pub use crate::migration_runner::{
    plan_migration_chain, read_migration_history, restore_migration_backup, MigrateError,
    MigrateErrorCode, MigratePlanReport, MigratePlanStep, MigratePreflightReport,
    MigrateStepRecord, MigrationHistoryRow, RestoreBackupReport,
};
use crate::migration_runner::{run_migration_chain_with_verifier, MigrateChainOptions};

const SCHEMA_38: u32 = 38;
const SCHEMA_39: u32 = 39;

/// Outcome of an offline schema migration via [`migrate_to_current`],
/// [`migrate_37_to_38`], or [`migrate_38_to_39`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrateReport {
    pub already_current: bool,
    pub from_version: u32,
    pub to_version: u32,
    pub db_path: PathBuf,
    pub backup_path: PathBuf,
    pub backup_sha256_path: PathBuf,
    pub backup_sha256: String,
    pub preflight: MigratePreflightReport,
    pub completed_steps: Vec<MigrateStepRecord>,
    pub projections_pending: bool,
    pub queued_erasure_requests: u64,
    pub integrity: IntegrityReport,
    pub pending_erasures: Vec<PendingErasure>,
}

impl MigrateReport {
    /// True iff post-upgrade full integrity and pending-erasure checks are clean.
    #[must_use]
    pub fn integrity_clean(&self) -> bool {
        self.integrity.physical == Section::Clean
            && self.integrity.logical == Section::Clean
            && self.integrity.semantic == Section::Clean
            && self.pending_erasures.is_empty()
    }
}

/// Test-only path-scoped fault-injection hook invoked inside `37 -> 38`
/// immediately before `PRAGMA user_version = 38`.
#[cfg(any(test, feature = "migration-test-hooks"))]
pub fn arm_migrate_37_to_38_before_version_stamp_hook_for_test(
    db_path: impl AsRef<Path>,
    hook: impl FnOnce() -> Result<(), String> + Send + 'static,
) {
    arm_migrate_before_version_stamp_hook_for_test(db_path, SCHEMA_38, hook);
}

/// Test-only path-scoped fault-injection hook invoked inside `38 -> 39`
/// immediately before `PRAGMA user_version = 39`.
#[cfg(any(test, feature = "migration-test-hooks"))]
pub fn arm_migrate_38_to_39_before_version_stamp_hook_for_test(
    db_path: impl AsRef<Path>,
    hook: impl FnOnce() -> Result<(), String> + Send + 'static,
) {
    arm_migrate_before_version_stamp_hook_for_test(db_path, SCHEMA_39, hook);
}

fn run_operator_migrate(
    db_path: PathBuf,
    backup_dir: PathBuf,
    options: MigrateChainOptions,
) -> Result<MigrateReport, MigrateError> {
    let (outcome, verified) =
        run_migration_chain_with_verifier(&db_path, &backup_dir, options, |connection| {
            let integrity = IntegrityReport {
                physical: physical_section(connection, true),
                logical: logical_section(connection),
                semantic: semantic_section(connection),
            };
            let pending_erasures = collect_pending_erasures(connection).map_err(|err| {
                MigrateError::simple(
                    MigrateErrorCode::DatabaseInvalid,
                    format!("post-upgrade pending-erasure check failed: {err}"),
                )
            })?;
            Ok((integrity, pending_erasures))
        })?;

    let (integrity, pending_erasures) = verified.unwrap_or_else(|| {
        (
            IntegrityReport {
                physical: Section::Clean,
                logical: Section::Clean,
                semantic: Section::Clean,
            },
            Vec::new(),
        )
    });

    Ok(MigrateReport {
        already_current: outcome.already_current,
        from_version: outcome.from_version,
        to_version: outcome.to_version,
        db_path: outcome.db_path,
        backup_path: outcome.backup_path.unwrap_or_default(),
        backup_sha256_path: outcome.backup_sha256_path.unwrap_or_default(),
        backup_sha256: outcome.backup_sha256.unwrap_or_default(),
        preflight: outcome.preflight,
        completed_steps: outcome.completed_steps,
        projections_pending: outcome.projections_pending,
        queued_erasure_requests: outcome.queued_erasure_requests,
        integrity,
        pending_erasures,
    })
}

/// Offline, fail-closed multi-version upgrade from any supported floor
/// (`SCHEMA_VERSION >= 37`) to current [`SCHEMA_VERSION`] in a single backup.
pub fn migrate_to_current(
    db_path: impl Into<PathBuf>,
    backup_dir: impl Into<PathBuf>,
    allow_current: bool,
) -> Result<MigrateReport, MigrateError> {
    run_operator_migrate(
        db_path.into(),
        backup_dir.into(),
        MigrateChainOptions { target_version: SCHEMA_VERSION, allow_current },
    )
}

/// Offline, fail-closed upgrade of a quiescent Schema-37 database to Schema 38.
pub fn migrate_37_to_38(
    db_path: impl Into<PathBuf>,
    backup_dir: impl Into<PathBuf>,
) -> Result<MigrateReport, MigrateError> {
    run_operator_migrate(
        db_path.into(),
        backup_dir.into(),
        MigrateChainOptions { target_version: SCHEMA_38, allow_current: false },
    )
}

/// Offline, fail-closed upgrade of a quiescent Schema-38 database to Schema 39.
pub fn migrate_38_to_39(
    db_path: impl Into<PathBuf>,
    backup_dir: impl Into<PathBuf>,
) -> Result<MigrateReport, MigrateError> {
    run_operator_migrate(
        db_path.into(),
        backup_dir.into(),
        MigrateChainOptions { target_version: SCHEMA_39, allow_current: false },
    )
}

fn collect_pending_erasures(conn: &Connection) -> Result<Vec<PendingErasure>, EngineError> {
    let queue_pending: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM operational_mutations WHERE collection_name=?1",
            [erasure::ERASURE_PENDING_REDACTION_COLLECTION],
            |row| row.get(0),
        )
        .map_err(|_| EngineError::Storage)?;
    let mut rows = dependency_closure::pending_physical_closures(conn)?
        .into_iter()
        .map(|pending| PendingErasure {
            closure_id: pending.id.as_str().to_owned(),
            cause: pending.cause,
            phase: pending.phase,
            blocker: if queue_pending > 0 {
                Some("telemetry_redaction".to_string())
            } else {
                pending.blocker
            },
            sequence: pending.sequence,
        })
        .collect::<Vec<_>>();
    rows.extend(physical_erasure::diagnostics(conn)?);
    if queue_pending > 0 {
        for row in &mut rows {
            row.blocker = Some("telemetry_redaction".into());
        }
    }
    Ok(rows)
}
