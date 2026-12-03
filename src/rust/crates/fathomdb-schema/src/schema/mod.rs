#[macro_use]
pub mod triggers;
pub mod manifest;
pub mod migrations;

pub use manifest::{
    is_fts5_shadow_table, is_vec0_shadow_table, TableExportClass, TableManifestEntry,
    VisibilityTriggerClass, BUILTIN_NON_VISIBILITY_TRIGGERS, CANONICAL_TABLES,
    FTS5_SHADOW_SUFFIXES, TABLE_MANIFEST, VEC0_NAMED_SHADOW_SUFFIXES,
    VEC0_NUMBERED_SHADOW_PREFIXES,
};
pub use migrations::{
    check_migration_accretion, check_migration_logical_id_pin, compute_step_checksum_sha256,
    lint_migrations, migrate, migrate_with_event_sink, migrate_with_options, migrate_with_steps,
    Migration, MigrationAccretionError, MigrationError, MigrationFailureReport,
    MigrationLogicalIdPinError, MigrationReport, MigrationStepReport, MigrationTier, StepMetadata,
    MIGRATIONS, RESERVED_WRITE_CURSOR_KEY, STEP_38_SQL, STEP_39_SQL, STEP_40_SQL, UPGRADE_STEPS,
};
pub use triggers::expected_visibility_trigger_sql;
