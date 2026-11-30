use super::manifest::{TableManifestEntry, VisibilityTriggerClass};

// Slice 35 keeps the 14-table x 3-operation trigger manifest readable while
// still materializing one static SQL string in `MIGRATIONS`. SQLite does not
// support dynamic DDL inside a migration transaction.
macro_rules! read_visibility_migration_sql {
    ($(($short:literal, $table:literal)),+ $(,)?) => {
        concat!(
            "-- MIGRATION-ACCRETION-EXEMPTION: Slice-35 content-free frozen-read identity/key plus read-visibility generation and real-table triggers; additive shape only, no canonical or projection backfill.\n",
            "INSERT INTO _fathomdb_open_state(key,value) VALUES('_fathomdb_database_id',lower(hex(randomblob(16))));\n",
            "INSERT INTO _fathomdb_open_state(key,value) VALUES('_fathomdb_read_context_key',lower(hex(randomblob(32))));\n",
            "CREATE TABLE _fathomdb_read_visibility_state(singleton INTEGER PRIMARY KEY CHECK(singleton=1),generation INTEGER NOT NULL CHECK(generation BETWEEN 0 AND 9223372036854775807));\n",
            "INSERT INTO _fathomdb_read_visibility_state(singleton,generation) VALUES(1,0);\n",
            $(
                "CREATE TRIGGER _fathomdb_read_visibility_", $short, "_ai AFTER INSERT ON ", $table,
                " BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END WHERE singleton=1; END;\n",
                "CREATE TRIGGER _fathomdb_read_visibility_", $short, "_au AFTER UPDATE ON ", $table,
                " BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END WHERE singleton=1; END;\n",
                "CREATE TRIGGER _fathomdb_read_visibility_", $short, "_ad AFTER DELETE ON ", $table,
                " BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END WHERE singleton=1; END;\n",
            )+
        )
    };
}

// Slice 45 upgrades the monotonic counter to an O(1), branch-sensitive state
// authority. Every visible-table mutation advances the checked counter and
// replaces the nonce in the same SQLite statement and transaction.
macro_rules! read_visibility_nonce_upgrade_sql {
    ($(($short:literal, $table:literal)),+ $(,)?) => {
        concat!(
            "ALTER TABLE _fathomdb_read_visibility_state ADD COLUMN state_nonce TEXT NOT NULL DEFAULT '';\n",
            "UPDATE _fathomdb_read_visibility_state SET state_nonce=lower(hex(randomblob(32))) WHERE singleton=1;\n",
            $(
                "DROP TRIGGER IF EXISTS _fathomdb_read_visibility_", $short, "_ai;\n",
                "DROP TRIGGER IF EXISTS _fathomdb_read_visibility_", $short, "_au;\n",
                "DROP TRIGGER IF EXISTS _fathomdb_read_visibility_", $short, "_ad;\n",
                "CREATE TRIGGER _fathomdb_read_visibility_", $short, "_ai AFTER INSERT ON ", $table,
                " BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END,state_nonce=lower(hex(randomblob(32))) WHERE singleton=1; END;\n",
                "CREATE TRIGGER _fathomdb_read_visibility_", $short, "_au AFTER UPDATE ON ", $table,
                " BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END,state_nonce=lower(hex(randomblob(32))) WHERE singleton=1; END;\n",
                "CREATE TRIGGER _fathomdb_read_visibility_", $short, "_ad AFTER DELETE ON ", $table,
                " BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END,state_nonce=lower(hex(randomblob(32))) WHERE singleton=1; END;\n",
            )+
            "CREATE TRIGGER _fathomdb_read_visibility_step33_cutover_guard BEFORE UPDATE ON _fathomdb_read_visibility_state WHEN OLD.generation=9223372036854775807 BEGIN SELECT RAISE(ABORT,'read visibility generation exhausted'); END;\n",
            "UPDATE _fathomdb_read_visibility_state SET generation=generation+1,state_nonce=lower(hex(randomblob(32))) WHERE singleton=1;\n",
            "DROP TRIGGER _fathomdb_read_visibility_step33_cutover_guard;"
        )
    };
}

// Fresh bootstrap only: older nonempty stores are refused before migration.
macro_rules! read_visibility_coalescing_upgrade_sql {
    ($(($short:literal, $table:literal)),+ $(,)?) => {
        concat!(
            "ALTER TABLE _fathomdb_read_visibility_state ADD COLUMN coalescing INTEGER NOT NULL DEFAULT 0 CHECK(typeof(coalescing)='integer' AND coalescing IN(0,1));\n",
            $(
                "DROP TRIGGER _fathomdb_read_visibility_", $short, "_ai;\n",
                "DROP TRIGGER _fathomdb_read_visibility_", $short, "_au;\n",
                "DROP TRIGGER _fathomdb_read_visibility_", $short, "_ad;\n",
                visibility_coalescing_trigger_sql!($short, "ai", "INSERT", $table),
                visibility_coalescing_trigger_sql!($short, "au", "UPDATE", $table),
                visibility_coalescing_trigger_sql!($short, "ad", "DELETE", $table),
            )+
        )
    };
}

macro_rules! visibility_coalescing_trigger_sql {
    ($short:literal, $suffix:literal, $operation:literal, $table:literal) => {
        concat!(
            "CREATE TRIGGER _fathomdb_read_visibility_", $short, "_", $suffix,
            " AFTER ", $operation, " ON ", $table,
            " WHEN NOT EXISTS(SELECT 1 FROM _fathomdb_read_visibility_state WHERE singleton=1 AND typeof(coalescing)='integer' AND coalescing=1)",
            " BEGIN SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM _fathomdb_read_visibility_state WHERE singleton=1 AND typeof(coalescing)='integer' AND coalescing=0) THEN RAISE(ABORT,'read visibility coalescing state unavailable') END;",
            " UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END,state_nonce=lower(hex(randomblob(32))) WHERE singleton=1; END;\n"
        )
    };
}

macro_rules! s39_row_add {
    ($scope:literal, $pk:literal, $cursor:literal) => {
        concat!("(", $scope, ",", $pk, ",1,", $cursor, ",0,lower(hex(randomblob(32))))")
    };
}

macro_rules! s39_row_dest {
    ($scope:literal, $pk:literal) => {
        concat!("(", $scope, ",", $pk, ",0,0,1,lower(hex(randomblob(32))))")
    };
}

macro_rules! s39_upsert_add_many {
    ($first:expr $(, $rest:expr)* $(,)?) => {
        concat!(
            " INSERT INTO _fathomdb_scope_visibility_watermarks(scope,partition_kind,add_generation,max_cursor,destructive_generation,state_nonce) VALUES ",
            $first,
            $(",", $rest,)*
            " ON CONFLICT(scope,partition_kind) DO UPDATE SET ",
            "add_generation=CASE WHEN add_generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE add_generation+1 END,",
            "max_cursor=MAX(max_cursor,excluded.max_cursor),",
            "state_nonce=lower(hex(randomblob(32)));"
        )
    };
}

macro_rules! s39_upsert_mixed_many {
    ($first:expr $(, $rest:expr)* $(,)?) => {
        concat!(
            " INSERT INTO _fathomdb_scope_visibility_watermarks(scope,partition_kind,add_generation,max_cursor,destructive_generation,state_nonce) VALUES ",
            $first,
            $(",", $rest,)*
            " ON CONFLICT(scope,partition_kind) DO UPDATE SET ",
            "add_generation=CASE WHEN excluded.add_generation=0 THEN add_generation WHEN add_generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE add_generation+excluded.add_generation END,",
            "max_cursor=MAX(max_cursor,excluded.max_cursor),",
            "destructive_generation=CASE WHEN excluded.destructive_generation=0 THEN destructive_generation WHEN destructive_generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE destructive_generation+excluded.destructive_generation END,",
            "state_nonce=lower(hex(randomblob(32)));"
        )
    };
}

macro_rules! s39_trigger_wrap {
    ($short:literal, $suffix:literal, $operation:literal, $table:literal, $body:expr) => {
        concat!(
            "DROP TRIGGER IF EXISTS _fathomdb_read_visibility_", $short, "_", $suffix, ";\n",
            "CREATE TRIGGER _fathomdb_read_visibility_", $short, "_", $suffix,
            " AFTER ", $operation, " ON ", $table,
            " WHEN NOT EXISTS(SELECT 1 FROM _fathomdb_read_visibility_state WHERE singleton=1 AND typeof(coalescing)='integer' AND coalescing=1)",
            " BEGIN SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM _fathomdb_read_visibility_state WHERE singleton=1 AND typeof(coalescing)='integer' AND coalescing=0) THEN RAISE(ABORT,'read visibility coalescing state unavailable') END;",
            $body,
            " END;\n"
        )
    };
}

macro_rules! s39_update_global {
    () => {
        " UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END,state_nonce=lower(hex(randomblob(32))) WHERE singleton=1;"
    };
}

macro_rules! s39_update_global_struct {
    () => {
        " UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END,state_nonce=lower(hex(randomblob(32))),global_struct_gen=CASE WHEN global_struct_gen=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE global_struct_gen+1 END,global_struct_nonce=lower(hex(randomblob(32))) WHERE singleton=1;"
    };
}

macro_rules! s39_body_canonical_node_ai {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_add_many!(
                s39_row_add!("NEW.scope", "'node:'||NEW.kind", "MAX(0,NEW.write_cursor)"),
                s39_row_add!("NEW.scope", "'node_all'", "MAX(0,NEW.write_cursor)")
            )
        )
    };
}

macro_rules! s39_body_canonical_node_au {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_mixed_many!(
                s39_row_dest!("OLD.scope", "'scope_destructive'"),
                s39_row_dest!("NEW.scope", "'scope_destructive'"),
                s39_row_add!("OLD.scope", "'node:'||OLD.kind", "MAX(0,OLD.write_cursor)"),
                s39_row_add!("NEW.scope", "'node:'||NEW.kind", "MAX(0,NEW.write_cursor)"),
                s39_row_add!("OLD.scope", "'node_all'", "MAX(0,OLD.write_cursor)"),
                s39_row_add!("NEW.scope", "'node_all'", "MAX(0,NEW.write_cursor)")
            )
        )
    };
}

macro_rules! s39_body_canonical_node_ad {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_mixed_many!(
                s39_row_dest!("OLD.scope", "'scope_destructive'"),
                s39_row_add!("OLD.scope", "'node:'||OLD.kind", "0"),
                s39_row_add!("OLD.scope", "'node_all'", "0")
            )
        )
    };
}

macro_rules! s39_body_canonical_edge_ai {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_add_many!(
                s39_row_add!("NEW.scope", "'edge:'||NEW.kind", "MAX(0,NEW.write_cursor)"),
                s39_row_add!("NEW.scope", "'edge_any'", "MAX(0,NEW.write_cursor)")
            )
        )
    };
}

macro_rules! s39_body_canonical_edge_au {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_mixed_many!(
                s39_row_dest!("OLD.scope", "'scope_destructive'"),
                s39_row_dest!("NEW.scope", "'scope_destructive'"),
                s39_row_add!("OLD.scope", "'edge:'||OLD.kind", "MAX(0,OLD.write_cursor)"),
                s39_row_add!("NEW.scope", "'edge:'||NEW.kind", "MAX(0,NEW.write_cursor)"),
                s39_row_add!("OLD.scope", "'edge_any'", "MAX(0,OLD.write_cursor)"),
                s39_row_add!("NEW.scope", "'edge_any'", "MAX(0,NEW.write_cursor)")
            )
        )
    };
}

macro_rules! s39_body_canonical_edge_ad {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_mixed_many!(
                s39_row_dest!("OLD.scope", "'scope_destructive'"),
                s39_row_add!("OLD.scope", "'edge:'||OLD.kind", "0"),
                s39_row_add!("OLD.scope", "'edge_any'", "0")
            )
        )
    };
}

macro_rules! s39_body_provenance_ai {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_mixed_many!(
                s39_row_dest!("NEW.scope", "'scope_destructive'"),
                s39_row_add!("NEW.scope", "'node_all'", "0"),
                s39_row_add!("NEW.scope", "'edge_any'", "0")
            )
        )
    };
}

macro_rules! s39_body_provenance_au {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_mixed_many!(
                s39_row_dest!("OLD.scope", "'scope_destructive'"),
                s39_row_dest!("NEW.scope", "'scope_destructive'"),
                s39_row_add!("OLD.scope", "'node_all'", "0"),
                s39_row_add!("NEW.scope", "'node_all'", "0"),
                s39_row_add!("OLD.scope", "'edge_any'", "0"),
                s39_row_add!("NEW.scope", "'edge_any'", "0")
            )
        )
    };
}

macro_rules! s39_body_provenance_ad {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_mixed_many!(
                s39_row_dest!("OLD.scope", "'scope_destructive'"),
                s39_row_add!("OLD.scope", "'node_all'", "0"),
                s39_row_add!("OLD.scope", "'edge_any'", "0")
            )
        )
    };
}

macro_rules! s39_body_dependency_ai {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_add_many!(s39_row_add!("NEW.scope", "'scope_dependency'", "0"))
        )
    };
}

macro_rules! s39_body_dependency_au {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_mixed_many!(
                s39_row_add!("OLD.scope", "'scope_dependency'", "0"),
                s39_row_add!("NEW.scope", "'scope_dependency'", "0"),
                s39_row_dest!("OLD.scope", "'scope_destructive'"),
                s39_row_dest!("NEW.scope", "'scope_destructive'")
            )
        )
    };
}

macro_rules! s39_body_dependency_ad {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_mixed_many!(
                s39_row_add!("OLD.scope", "'scope_dependency'", "0"),
                s39_row_dest!("OLD.scope", "'scope_destructive'")
            )
        )
    };
}

macro_rules! s39_body_op_state_ai {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_add_many!(s39_row_add!(
                "NEW.scope",
                "'op_state'",
                "MAX(0,NEW.write_cursor)"
            ))
        )
    };
}

macro_rules! s39_body_op_state_au {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_add_many!(
                s39_row_add!("OLD.scope", "'op_state'", "MAX(0,OLD.write_cursor)"),
                s39_row_add!("NEW.scope", "'op_state'", "MAX(0,NEW.write_cursor)")
            )
        )
    };
}

macro_rules! s39_body_op_state_ad {
    () => {
        concat!(
            s39_update_global!(),
            s39_upsert_add_many!(s39_row_add!("OLD.scope", "'op_state'", "0"))
        )
    };
}

macro_rules! s39_triggers_canonical_node {
    ($short:literal, $table:literal) => {
        concat!(
            s39_trigger_wrap!($short, "ai", "INSERT", $table, s39_body_canonical_node_ai!()),
            s39_trigger_wrap!($short, "au", "UPDATE", $table, s39_body_canonical_node_au!()),
            s39_trigger_wrap!($short, "ad", "DELETE", $table, s39_body_canonical_node_ad!())
        )
    };
}

macro_rules! s39_triggers_canonical_edge {
    ($short:literal, $table:literal) => {
        concat!(
            s39_trigger_wrap!($short, "ai", "INSERT", $table, s39_body_canonical_edge_ai!()),
            s39_trigger_wrap!($short, "au", "UPDATE", $table, s39_body_canonical_edge_au!()),
            s39_trigger_wrap!($short, "ad", "DELETE", $table, s39_body_canonical_edge_ad!())
        )
    };
}

macro_rules! s39_triggers_provenance {
    ($short:literal, $table:literal) => {
        concat!(
            s39_trigger_wrap!($short, "ai", "INSERT", $table, s39_body_provenance_ai!()),
            s39_trigger_wrap!($short, "au", "UPDATE", $table, s39_body_provenance_au!()),
            s39_trigger_wrap!($short, "ad", "DELETE", $table, s39_body_provenance_ad!())
        )
    };
}

macro_rules! s39_triggers_dependency {
    ($short:literal, $table:literal) => {
        concat!(
            s39_trigger_wrap!($short, "ai", "INSERT", $table, s39_body_dependency_ai!()),
            s39_trigger_wrap!($short, "au", "UPDATE", $table, s39_body_dependency_au!()),
            s39_trigger_wrap!($short, "ad", "DELETE", $table, s39_body_dependency_ad!())
        )
    };
}

macro_rules! s39_triggers_op_state {
    ($short:literal, $table:literal) => {
        concat!(
            s39_trigger_wrap!($short, "ai", "INSERT", $table, s39_body_op_state_ai!()),
            s39_trigger_wrap!($short, "au", "UPDATE", $table, s39_body_op_state_au!()),
            s39_trigger_wrap!($short, "ad", "DELETE", $table, s39_body_op_state_ad!())
        )
    };
}

macro_rules! s39_triggers_global_struct {
    ($short:literal, $table:literal) => {
        concat!(
            s39_trigger_wrap!($short, "ai", "INSERT", $table, s39_update_global_struct!()),
            s39_trigger_wrap!($short, "au", "UPDATE", $table, s39_update_global_struct!()),
            s39_trigger_wrap!($short, "ad", "DELETE", $table, s39_update_global_struct!())
        )
    };
}

/// Single-source expected `CREATE TRIGGER` SQL for a manifest visibility trigger
/// at `schema_version` (`31..=39`).
///
/// Guarantees [`STEP_39_SQL`] and `frozen_read::validate_on_open` stay strictly
/// synchronized across all 20 trigger-bearing tables.
#[must_use]
pub fn expected_visibility_trigger_sql(
    entry: &TableManifestEntry,
    suffix: &str,
    operation: &str,
    schema_version: u32,
) -> String {
    let short = entry.visibility_trigger_prefix.expect("entry must have visibility_trigger_prefix");
    let table = entry.name;
    let name = format!("_fathomdb_read_visibility_{short}_{suffix}");
    if schema_version < 39 {
        let branch_state =
            if schema_version >= 33 { ",state_nonce=lower(hex(randomblob(32)))" } else { "" };
        let gate = if schema_version >= 37 {
            " WHEN NOT EXISTS(SELECT 1 FROM _fathomdb_read_visibility_state WHERE singleton=1 AND typeof(coalescing)='integer' AND coalescing=1)"
        } else {
            ""
        };
        let admission = if schema_version >= 37 {
            "SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM _fathomdb_read_visibility_state WHERE singleton=1 AND typeof(coalescing)='integer' AND coalescing=0) THEN RAISE(ABORT,'read visibility coalescing state unavailable') END; "
        } else {
            ""
        };
        return format!(
            "CREATE TRIGGER {name} AFTER {operation} ON {table}{gate} BEGIN {admission}UPDATE \
             _fathomdb_read_visibility_state SET generation=CASE WHEN \
             generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation \
             exhausted') ELSE generation+1 END{branch_state} WHERE singleton=1; END"
        );
    }

    let class = entry.visibility_trigger_class.expect("entry must have visibility_trigger_class");
    let body = match (class, suffix) {
        (VisibilityTriggerClass::ScopedCanonicalNode, "ai") => s39_body_canonical_node_ai!(),
        (VisibilityTriggerClass::ScopedCanonicalNode, "au") => s39_body_canonical_node_au!(),
        (VisibilityTriggerClass::ScopedCanonicalNode, "ad") => s39_body_canonical_node_ad!(),
        (VisibilityTriggerClass::ScopedCanonicalEdge, "ai") => s39_body_canonical_edge_ai!(),
        (VisibilityTriggerClass::ScopedCanonicalEdge, "au") => s39_body_canonical_edge_au!(),
        (VisibilityTriggerClass::ScopedCanonicalEdge, "ad") => s39_body_canonical_edge_ad!(),
        (VisibilityTriggerClass::ScopedProvenance, "ai") => s39_body_provenance_ai!(),
        (VisibilityTriggerClass::ScopedProvenance, "au") => s39_body_provenance_au!(),
        (VisibilityTriggerClass::ScopedProvenance, "ad") => s39_body_provenance_ad!(),
        (VisibilityTriggerClass::ScopedDependency, "ai") => s39_body_dependency_ai!(),
        (VisibilityTriggerClass::ScopedDependency, "au") => s39_body_dependency_au!(),
        (VisibilityTriggerClass::ScopedDependency, "ad") => s39_body_dependency_ad!(),
        (VisibilityTriggerClass::ScopedOperationalState, "ai") => s39_body_op_state_ai!(),
        (VisibilityTriggerClass::ScopedOperationalState, "au") => s39_body_op_state_au!(),
        (VisibilityTriggerClass::ScopedOperationalState, "ad") => s39_body_op_state_ad!(),
        (VisibilityTriggerClass::GlobalStruct, _) => s39_update_global_struct!(),
        _ => unreachable!("unexpected visibility trigger suffix {suffix}"),
    };
    format!(
        "CREATE TRIGGER {name} AFTER {operation} ON {table} \
         WHEN NOT EXISTS(SELECT 1 FROM _fathomdb_read_visibility_state WHERE singleton=1 AND typeof(coalescing)='integer' AND coalescing=1) \
         BEGIN SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM _fathomdb_read_visibility_state WHERE singleton=1 AND typeof(coalescing)='integer' AND coalescing=0) THEN RAISE(ABORT,'read visibility coalescing state unavailable') END;{body} END"
    )
}
