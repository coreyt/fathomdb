use std::fmt::{Display, Formatter};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::{PRAGMA_USER_VERSION, SCHEMA_VERSION};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Migration {
    pub step_id: u32,
    pub sql: &'static str,
}

/// Schema step 38 SQL DDL: inline typed properties, declared property B-tree
/// indexes, batch commit timestamps, reserved 0.8.32 scope columns, schema-38
/// node/edge incident indexes, and `cpv` visibility coalescing triggers.
///
/// Exported as the single source of truth for [`MIGRATIONS`] step 38 and
/// explicit offline upgrade tooling.
pub const STEP_38_SQL: &str = concat!(
    "-- MIGRATION-ACCRETION-EXEMPTION: 0.8.31 Schema 38 inline typed properties, declared property B-tree indexes, batch commit timestamps, reserved 0.8.32 scope columns, schema-38 edge incident indexes, and cpv visibility coalescing triggers; additive shape only, no canonical or projection content migration.\n",
    "ALTER TABLE canonical_nodes ADD COLUMN properties TEXT;\n",
    "ALTER TABLE canonical_nodes ADD COLUMN scope TEXT NOT NULL DEFAULT '';\n",
    "ALTER TABLE canonical_edges ADD COLUMN properties TEXT;\n",
    "ALTER TABLE canonical_edges ADD COLUMN scope TEXT NOT NULL DEFAULT '';\n",
    "ALTER TABLE operational_mutations ADD COLUMN scope TEXT NOT NULL DEFAULT '';\n",
    "ALTER TABLE operational_state ADD COLUMN scope TEXT NOT NULL DEFAULT '';\n",
    "ALTER TABLE _fathomdb_projection_registry ADD COLUMN entity_class TEXT NOT NULL DEFAULT 'node' CHECK(entity_class IN ('node', 'edge'));\n",
    "ALTER TABLE _fathomdb_projection_registry ADD COLUMN vector_kinds TEXT;\n",
    "\n",
    "CREATE TABLE canonical_property_values(\n",
    "    entity_class TEXT NOT NULL CHECK(entity_class IN ('node', 'edge')),\n",
    "    write_cursor INTEGER NOT NULL CHECK(write_cursor > 0),\n",
    "    attr_name TEXT NOT NULL CHECK(length(attr_name) > 0),\n",
    "    value_type TEXT NOT NULL CHECK(value_type IN ('string', 'integer', 'float', 'boolean')),\n",
    "    text_val TEXT,\n",
    "    num_val NUMERIC,\n",
    "    bool_val INTEGER CHECK(bool_val IS NULL OR bool_val IN (0, 1)),\n",
    "    PRIMARY KEY(entity_class, write_cursor, attr_name),\n",
    "    CHECK(\n",
    "        (value_type = 'string' AND text_val IS NOT NULL AND num_val IS NULL AND bool_val IS NULL) OR\n",
    "        (value_type IN ('integer', 'float') AND text_val IS NULL AND num_val IS NOT NULL AND bool_val IS NULL) OR\n",
    "        (value_type = 'boolean' AND text_val IS NULL AND num_val IS NULL AND bool_val IS NOT NULL)\n",
    "    )\n",
    ") WITHOUT ROWID;\n",
    "CREATE INDEX canonical_property_values_text_idx\n",
    "    ON canonical_property_values(entity_class, attr_name, text_val, write_cursor)\n",
    "    WHERE text_val IS NOT NULL;\n",
    "CREATE INDEX canonical_property_values_num_idx\n",
    "    ON canonical_property_values(entity_class, attr_name, num_val, write_cursor)\n",
    "    WHERE num_val IS NOT NULL;\n",
    "CREATE INDEX canonical_property_values_bool_idx\n",
    "    ON canonical_property_values(entity_class, attr_name, bool_val, write_cursor)\n",
    "    WHERE bool_val IS NOT NULL;\n",
    "\n",
    "CREATE TABLE _fathomdb_commit_timestamps(\n",
    "    write_cursor INTEGER PRIMARY KEY CHECK(write_cursor > 0),\n",
    "    committed_at_ms INTEGER NOT NULL\n",
    ");\n",
    "CREATE INDEX _fathomdb_commit_timestamps_ms_idx\n",
    "    ON _fathomdb_commit_timestamps(committed_at_ms, write_cursor);\n",
    "\n",
    "CREATE INDEX canonical_nodes_logical_sup_idx\n",
    "    ON canonical_nodes(logical_id, superseded_at, write_cursor)\n",
    "    WHERE superseded_at IS NOT NULL;\n",
    "CREATE INDEX canonical_edges_from_active_idx\n",
    "    ON canonical_edges(from_id, kind) WHERE superseded_at IS NULL;\n",
    "CREATE INDEX canonical_edges_to_active_idx\n",
    "    ON canonical_edges(to_id, kind) WHERE superseded_at IS NULL;\n",
    "CREATE INDEX canonical_edges_from_sup_kind_idx\n",
    "    ON canonical_edges(from_id, superseded_at, kind)\n",
    "    WHERE superseded_at IS NOT NULL;\n",
    "CREATE INDEX canonical_edges_to_sup_kind_idx\n",
    "    ON canonical_edges(to_id, superseded_at, kind)\n",
    "    WHERE superseded_at IS NOT NULL;\n",
    visibility_coalescing_trigger_sql!("cpv", "ai", "INSERT", "canonical_property_values"),
    visibility_coalescing_trigger_sql!("cpv", "au", "UPDATE", "canonical_property_values"),
    visibility_coalescing_trigger_sql!("cpv", "ad", "DELETE", "canonical_property_values"),
);

/// Schema step 39 SQL DDL (`S39-COMPOSITE`): caller-scope composite indexes on
/// `canonical_nodes`, `canonical_edges`, and `operational_mutations` (no node/edge
/// table rebuild per TC-11), plus composite `(scope, ...)` primary/unique keys and
/// restored triggers/indexes on `operational_state`, actuation receipts, provenance,
/// source dependencies, dependency closures, and erasure requests.
pub const STEP_39_SQL: &str = concat!(
    "-- MIGRATION-ACCRETION-EXEMPTION: Schema 39 (S39-COMPOSITE) caller-scope composite indexes and composite keys on operational, actuation, provenance, dependency, and erasure tables; preserves all canonical and control-plane rows without node or edge rebuild.\n",
    // 1. canonical_nodes composite (scope, ...) indexes (NO table recreate - TC-11 safe).
    "DROP INDEX IF EXISTS canonical_nodes_source_id_idx;\n",
    "DROP INDEX IF EXISTS canonical_nodes_logical_active_idx;\n",
    "DROP INDEX IF EXISTS canonical_nodes_kind_idx;\n",
    "DROP INDEX IF EXISTS canonical_nodes_state_active_idx;\n",
    "DROP INDEX IF EXISTS canonical_nodes_validity_idx;\n",
    "DROP INDEX IF EXISTS canonical_nodes_kind_cursor_page_idx;\n",
    "DROP INDEX IF EXISTS canonical_nodes_logical_sup_idx;\n",
    "CREATE INDEX canonical_nodes_scope_source_id_idx ON canonical_nodes(scope, source_id);\n",
    "CREATE UNIQUE INDEX canonical_nodes_scope_logical_active_idx ON canonical_nodes(scope, logical_id) WHERE superseded_at IS NULL;\n",
    "CREATE INDEX canonical_nodes_scope_kind_idx ON canonical_nodes(scope, kind);\n",
    "CREATE INDEX canonical_nodes_scope_state_active_idx ON canonical_nodes(scope, write_cursor) WHERE state = 'active' AND superseded_at IS NULL;\n",
    "CREATE INDEX canonical_nodes_scope_validity_idx ON canonical_nodes(scope, valid_from, valid_until) WHERE superseded_at IS NULL AND state = 'active';\n",
    "CREATE INDEX IF NOT EXISTS canonical_nodes_write_cursor_idx ON canonical_nodes(write_cursor);\n",
    "CREATE INDEX canonical_nodes_scope_cursor_idx ON canonical_nodes(scope, write_cursor);\n",
    "CREATE UNIQUE INDEX canonical_nodes_scope_kind_cursor_page_idx ON canonical_nodes(scope, kind, write_cursor) WHERE logical_id IS NOT NULL;\n",
    "CREATE INDEX canonical_nodes_scope_logical_sup_idx ON canonical_nodes(scope, logical_id, superseded_at, write_cursor) WHERE superseded_at IS NOT NULL;\n",
    "\n",
    // 2. canonical_edges composite (scope, ...) indexes (NO table recreate - TC-11 safe).
    "DROP INDEX IF EXISTS canonical_edges_source_id_idx;\n",
    "DROP INDEX IF EXISTS canonical_edges_logical_active_idx;\n",
    "DROP INDEX IF EXISTS canonical_edges_from_id_idx;\n",
    "DROP INDEX IF EXISTS canonical_edges_to_id_idx;\n",
    "DROP INDEX IF EXISTS canonical_edges_from_active_idx;\n",
    "DROP INDEX IF EXISTS canonical_edges_to_active_idx;\n",
    "DROP INDEX IF EXISTS canonical_edges_from_sup_kind_idx;\n",
    "DROP INDEX IF EXISTS canonical_edges_to_sup_kind_idx;\n",
    "CREATE INDEX canonical_edges_scope_source_id_idx ON canonical_edges(scope, source_id);\n",
    "CREATE UNIQUE INDEX canonical_edges_scope_logical_active_idx ON canonical_edges(scope, logical_id) WHERE superseded_at IS NULL;\n",
    "CREATE INDEX canonical_edges_scope_from_id_idx ON canonical_edges(scope, from_id);\n",
    "CREATE INDEX canonical_edges_scope_to_id_idx ON canonical_edges(scope, to_id);\n",
    "CREATE INDEX IF NOT EXISTS canonical_edges_write_cursor_idx ON canonical_edges(write_cursor);\n",
    "CREATE INDEX canonical_edges_scope_cursor_idx ON canonical_edges(scope, write_cursor);\n",
    "CREATE INDEX canonical_edges_scope_from_active_idx ON canonical_edges(scope, from_id, kind) WHERE superseded_at IS NULL;\n",
    "CREATE INDEX canonical_edges_scope_to_active_idx ON canonical_edges(scope, to_id, kind) WHERE superseded_at IS NULL;\n",
    "CREATE INDEX canonical_edges_scope_from_sup_kind_idx ON canonical_edges(scope, from_id, superseded_at, kind) WHERE superseded_at IS NOT NULL;\n",
    "CREATE INDEX canonical_edges_scope_to_sup_kind_idx ON canonical_edges(scope, to_id, superseded_at, kind) WHERE superseded_at IS NOT NULL;\n",
    "\n",
    // 3. operational_state recreate with PRIMARY KEY(scope, collection_name, record_key) + triggers.
    "CREATE TABLE _s39_os_tmp AS SELECT collection_name, record_key, payload_json, schema_id, write_cursor, scope FROM operational_state;\n",
    "DROP TABLE operational_state;\n",
    "CREATE TABLE operational_state(\n",
    "    collection_name TEXT NOT NULL,\n",
    "    record_key TEXT NOT NULL,\n",
    "    payload_json TEXT NOT NULL,\n",
    "    schema_id TEXT,\n",
    "    write_cursor INTEGER NOT NULL,\n",
    "    scope TEXT NOT NULL DEFAULT '',\n",
    "    PRIMARY KEY(scope, collection_name, record_key)\n",
    ");\n",
    "INSERT INTO operational_state(collection_name, record_key, payload_json, schema_id, write_cursor, scope)\n",
    "    SELECT collection_name, record_key, payload_json, schema_id, write_cursor, scope FROM _s39_os_tmp;\n",
    "DELETE FROM _s39_os_tmp;\n",
    "DROP TABLE _s39_os_tmp;\n",
    "CREATE INDEX operational_state_write_cursor_idx ON operational_state(write_cursor);\n",
    "CREATE UNIQUE INDEX operational_state_scope_collection_cursor_page_idx ON operational_state(scope, collection_name, write_cursor);\n",
    "\n",
    // 4. operational_mutations index swap (NO table recreate).
    "DROP INDEX IF EXISTS operational_mutations_collection_id_idx;\n",
    "CREATE INDEX operational_mutations_scope_collection_id_idx ON operational_mutations(scope, collection_name, id);\n",
    "CREATE INDEX IF NOT EXISTS operational_mutations_write_cursor_idx ON operational_mutations(write_cursor);\n",
    "\n",
    // 5. _fathomdb_actuation_receipts & _fathomdb_actuation_receipt_source_refs (child-first drop for FK).
    "CREATE TABLE _s39_act_refs_tmp AS SELECT operation_id, schema_version, ref_kind, ref_value FROM _fathomdb_actuation_receipt_source_refs;\n",
    "CREATE TABLE _s39_act_tmp AS SELECT operation_id, schema_version, request_sha256, operations_count, outcome, refused_operation_index, refused_field_path, reason_codes_json, affected_revision_ids_json, resulting_write_boundary, resulting_dependency_generation, pending_projection_write_cursors_json, closure_operation_ids_json, projection_generation_id FROM _fathomdb_actuation_receipts;\n",
    "DROP TABLE _fathomdb_actuation_receipt_source_refs;\n",
    "DROP TABLE _fathomdb_actuation_receipts;\n",
    "CREATE TABLE _fathomdb_actuation_receipts(\n",
    "    operation_id TEXT NOT NULL,\n",
    "    schema_version INTEGER NOT NULL CHECK(schema_version = 1),\n",
    "    request_sha256 TEXT,\n",
    "    operations_count INTEGER,\n",
    "    outcome TEXT NOT NULL CHECK(outcome IN ('committed','committed_closure_pending','refused','erased')),\n",
    "    refused_operation_index INTEGER,\n",
    "    refused_field_path TEXT,\n",
    "    reason_codes_json TEXT NOT NULL,\n",
    "    affected_revision_ids_json TEXT NOT NULL,\n",
    "    resulting_write_boundary INTEGER,\n",
    "    resulting_dependency_generation INTEGER,\n",
    "    pending_projection_write_cursors_json TEXT NOT NULL,\n",
    "    closure_operation_ids_json TEXT NOT NULL,\n",
    "    projection_generation_id TEXT,\n",
    "    scope TEXT NOT NULL DEFAULT '',\n",
    "    PRIMARY KEY(scope, operation_id),\n",
    "    CHECK((outcome = 'erased' AND request_sha256 IS NULL) OR (outcome != 'erased' AND request_sha256 IS NOT NULL AND length(request_sha256) = 64 AND request_sha256 NOT GLOB '*[^0-9a-f]*')),\n",
    "    CHECK((outcome = 'erased' AND operations_count IS NULL) OR (outcome != 'erased' AND operations_count BETWEEN 1 AND 128)),\n",
    "    CHECK(json_valid(reason_codes_json) AND json_type(reason_codes_json) = 'array'),\n",
    "    CHECK(json_valid(affected_revision_ids_json) AND json_type(affected_revision_ids_json) = 'array'),\n",
    "    CHECK(json_valid(pending_projection_write_cursors_json) AND json_type(pending_projection_write_cursors_json) = 'array'),\n",
    "    CHECK(json_valid(closure_operation_ids_json) AND json_type(closure_operation_ids_json) = 'array'),\n",
    "    CHECK(json_array_length(affected_revision_ids_json) <= 256),\n",
    "    CHECK(json_array_length(pending_projection_write_cursors_json) <= 128),\n",
    "    CHECK(json_array_length(closure_operation_ids_json) <= 128),\n",
    "    CHECK(\n",
    "        (outcome = 'refused' AND json_array_length(reason_codes_json) = 1 AND json_array_length(affected_revision_ids_json) = 0 AND json_array_length(pending_projection_write_cursors_json) = 0 AND json_array_length(closure_operation_ids_json) = 0 AND (refused_operation_index IS NULL OR (refused_operation_index >= 0 AND refused_operation_index < operations_count)) AND resulting_write_boundary IS NULL AND resulting_dependency_generation IS NULL) OR\n",
    "        (outcome IN ('committed','committed_closure_pending') AND json_array_length(reason_codes_json) = 0 AND refused_operation_index IS NULL AND refused_field_path IS NULL AND resulting_write_boundary IS NOT NULL AND resulting_write_boundary >= 0 AND (resulting_dependency_generation IS NULL OR resulting_dependency_generation > 0) AND ((outcome = 'committed' AND json_array_length(closure_operation_ids_json) = 0) OR (outcome = 'committed_closure_pending' AND json_array_length(closure_operation_ids_json) BETWEEN 1 AND 128))) OR\n",
    "        (outcome = 'erased' AND request_sha256 IS NULL AND operations_count IS NULL AND refused_operation_index IS NULL AND refused_field_path IS NULL AND json_array_length(reason_codes_json) = 0 AND json_array_length(affected_revision_ids_json) = 0 AND resulting_write_boundary IS NULL AND resulting_dependency_generation IS NULL AND json_array_length(pending_projection_write_cursors_json) = 0 AND json_array_length(closure_operation_ids_json) = 0)\n",
    "    )\n",
    ");\n",
    "INSERT INTO _fathomdb_actuation_receipts(operation_id, schema_version, request_sha256, operations_count, outcome, refused_operation_index, refused_field_path, reason_codes_json, affected_revision_ids_json, resulting_write_boundary, resulting_dependency_generation, pending_projection_write_cursors_json, closure_operation_ids_json, projection_generation_id, scope)\n",
    "    SELECT operation_id, schema_version, request_sha256, operations_count, outcome, refused_operation_index, refused_field_path, reason_codes_json, affected_revision_ids_json, resulting_write_boundary, resulting_dependency_generation, pending_projection_write_cursors_json, closure_operation_ids_json, projection_generation_id, '' FROM _s39_act_tmp;\n",
    "CREATE TABLE _fathomdb_actuation_receipt_source_refs(\n",
    "    operation_id TEXT NOT NULL,\n",
    "    schema_version INTEGER NOT NULL CHECK(schema_version = 1),\n",
    "    ref_kind TEXT NOT NULL CHECK(ref_kind IN ('source_id','source_revision_id','artifact_revision_id')),\n",
    "    ref_value TEXT NOT NULL,\n",
    "    scope TEXT NOT NULL DEFAULT '',\n",
    "    PRIMARY KEY(scope, operation_id, ref_kind, ref_value),\n",
    "    FOREIGN KEY(scope, operation_id) REFERENCES _fathomdb_actuation_receipts(scope, operation_id) ON DELETE CASCADE\n",
    ");\n",
    "INSERT INTO _fathomdb_actuation_receipt_source_refs(operation_id, schema_version, ref_kind, ref_value, scope)\n",
    "    SELECT operation_id, schema_version, ref_kind, ref_value, '' FROM _s39_act_refs_tmp;\n",
    "DELETE FROM _s39_act_refs_tmp;\n",
    "DROP TABLE _s39_act_refs_tmp;\n",
    "DELETE FROM _s39_act_tmp;\n",
    "DROP TABLE _s39_act_tmp;\n",
    "CREATE INDEX _fathomdb_actuation_receipt_refs_reverse ON _fathomdb_actuation_receipt_source_refs(scope, ref_kind, ref_value, operation_id);\n",
    "CREATE TRIGGER _fathomdb_actuation_ref_owner_before_insert BEFORE INSERT ON _fathomdb_actuation_receipt_source_refs WHEN NOT EXISTS (SELECT 1 FROM _fathomdb_actuation_receipts WHERE scope = NEW.scope AND operation_id = NEW.operation_id AND outcome != 'erased') BEGIN SELECT RAISE(ABORT, 'actuation receipt reference owner invalid'); END;\n",
    "\n",
    // 6. _fathomdb_artifact_revisions (composite PK, derive scope from matching node/edge if any, restore triggers & indexes).
    "CREATE TABLE _s39_ar_tmp AS SELECT schema_version, revision_id, artifact_class, write_cursor, artifact_role, completeness FROM _fathomdb_artifact_revisions;\n",
    "DROP TABLE _fathomdb_artifact_revisions;\n",
    "CREATE TABLE _fathomdb_artifact_revisions(\n",
    "    schema_version INTEGER NOT NULL CHECK(schema_version = 1),\n",
    "    revision_id TEXT NOT NULL,\n",
    "    artifact_class TEXT NOT NULL CHECK(artifact_class IN ('node', 'edge')),\n",
    "    write_cursor INTEGER NOT NULL,\n",
    "    artifact_role TEXT NOT NULL CHECK(artifact_role IN ('canonical_source', 'derived_semantic', 'legacy')),\n",
    "    completeness TEXT NOT NULL CHECK(completeness IN ('complete', 'migrated_incomplete')),\n",
    "    scope TEXT NOT NULL DEFAULT '',\n",
    "    PRIMARY KEY(scope, revision_id),\n",
    "    UNIQUE(scope, artifact_class, write_cursor)\n",
    ");\n",
    "INSERT INTO _fathomdb_artifact_revisions(schema_version, revision_id, artifact_class, write_cursor, artifact_role, completeness, scope)\n",
    "    SELECT schema_version, revision_id, artifact_class, write_cursor, artifact_role, completeness,\n",
    "           CASE\n",
    "               WHEN artifact_class = 'node' THEN COALESCE((SELECT scope FROM canonical_nodes WHERE write_cursor = _s39_ar_tmp.write_cursor), '')\n",
    "               WHEN artifact_class = 'edge' THEN COALESCE((SELECT scope FROM canonical_edges WHERE write_cursor = _s39_ar_tmp.write_cursor), '')\n",
    "               ELSE ''\n",
    "           END\n",
    "      FROM _s39_ar_tmp;\n",
    "DELETE FROM _s39_ar_tmp;\n",
    "DROP TABLE _s39_ar_tmp;\n",
    "CREATE INDEX _fathomdb_artifact_revisions_write_cursor_idx ON _fathomdb_artifact_revisions(write_cursor);\n",
    "CREATE INDEX _fathomdb_artifact_revisions_scope_write_cursor_idx ON _fathomdb_artifact_revisions(scope, write_cursor);\n",
    "\n",
    // 7. _fathomdb_source_versions (remove global source_revision_id UNIQUE, composite PK & UNIQUE(scope, source_revision_id)).
    "CREATE TABLE _s39_sv_tmp AS SELECT schema_version, source_id, source_version_id, source_revision_id FROM _fathomdb_source_versions;\n",
    "DROP TABLE _fathomdb_source_versions;\n",
    "CREATE TABLE _fathomdb_source_versions(\n",
    "    schema_version INTEGER NOT NULL CHECK(schema_version = 1),\n",
    "    source_id TEXT NOT NULL,\n",
    "    source_version_id TEXT NOT NULL,\n",
    "    source_revision_id TEXT NOT NULL,\n",
    "    scope TEXT NOT NULL DEFAULT '',\n",
    "    PRIMARY KEY(scope, source_id, source_version_id),\n",
    "    UNIQUE(scope, source_revision_id)\n",
    ");\n",
    "INSERT INTO _fathomdb_source_versions(schema_version, source_id, source_version_id, source_revision_id, scope)\n",
    "    SELECT schema_version, source_id, source_version_id, source_revision_id, '' FROM _s39_sv_tmp;\n",
    "DELETE FROM _s39_sv_tmp;\n",
    "DROP TABLE _s39_sv_tmp;\n",
    "\n",
    // 8. _fathomdb_source_links (composite PK(scope, artifact_revision_id), scoped source_derived index, triggers).
    "CREATE TABLE _s39_sl_tmp AS SELECT schema_version, artifact_revision_id, source_id, source_version_id, source_revision_id, locator_kind, start_byte, end_byte, hash_algorithm, hash_digest FROM _fathomdb_source_links;\n",
    "DROP TABLE _fathomdb_source_links;\n",
    "CREATE TABLE _fathomdb_source_links(\n",
    "    schema_version INTEGER NOT NULL CHECK(schema_version = 1),\n",
    "    artifact_revision_id TEXT NOT NULL,\n",
    "    source_id TEXT NOT NULL,\n",
    "    source_version_id TEXT NOT NULL,\n",
    "    source_revision_id TEXT NOT NULL,\n",
    "    locator_kind TEXT NOT NULL CHECK(locator_kind IN ('whole_body', 'utf8_bytes')),\n",
    "    start_byte INTEGER,\n",
    "    end_byte INTEGER,\n",
    "    hash_algorithm TEXT NOT NULL CHECK(hash_algorithm = 'sha256'),\n",
    "    hash_digest TEXT NOT NULL,\n",
    "    scope TEXT NOT NULL DEFAULT '',\n",
    "    PRIMARY KEY(scope, artifact_revision_id),\n",
    "    CHECK((locator_kind = 'whole_body' AND start_byte IS NULL AND end_byte IS NULL) OR (locator_kind = 'utf8_bytes' AND start_byte IS NOT NULL AND end_byte IS NOT NULL))\n",
    ");\n",
    "INSERT INTO _fathomdb_source_links(schema_version, artifact_revision_id, source_id, source_version_id, source_revision_id, locator_kind, start_byte, end_byte, hash_algorithm, hash_digest, scope)\n",
    "    SELECT schema_version, artifact_revision_id, source_id, source_version_id, source_revision_id, locator_kind, start_byte, end_byte, hash_algorithm, hash_digest,\n",
    "           COALESCE((SELECT scope FROM _fathomdb_artifact_revisions WHERE revision_id = _s39_sl_tmp.artifact_revision_id LIMIT 1), '')\n",
    "      FROM _s39_sl_tmp;\n",
    "DELETE FROM _s39_sl_tmp;\n",
    "DROP TABLE _s39_sl_tmp;\n",
    "CREATE INDEX _fathomdb_source_links_source_derived_idx ON _fathomdb_source_links(scope, source_revision_id, artifact_revision_id);\n",
    "\n",
    // 9. _fathomdb_source_dependencies (composite PK & UNIQUE(scope, derived_revision_id), scoped index, triggers).
    "CREATE TABLE _s39_sd_tmp AS SELECT schema_version, dependency_id, derived_revision_id, registered_dependency_generation FROM _fathomdb_source_dependencies;\n",
    "DROP TABLE _fathomdb_source_dependencies;\n",
    "CREATE TABLE _fathomdb_source_dependencies(\n",
    "    schema_version INTEGER NOT NULL CHECK(schema_version = 1),\n",
    "    dependency_id TEXT NOT NULL,\n",
    "    derived_revision_id TEXT NOT NULL,\n",
    "    registered_dependency_generation INTEGER NOT NULL CHECK(registered_dependency_generation > 0),\n",
    "    scope TEXT NOT NULL DEFAULT '',\n",
    "    PRIMARY KEY(scope, dependency_id),\n",
    "    UNIQUE(scope, derived_revision_id)\n",
    ");\n",
    "INSERT INTO _fathomdb_source_dependencies(schema_version, dependency_id, derived_revision_id, registered_dependency_generation, scope)\n",
    "    SELECT schema_version, dependency_id, derived_revision_id, registered_dependency_generation,\n",
    "           COALESCE((SELECT scope FROM _fathomdb_artifact_revisions WHERE revision_id = _s39_sd_tmp.derived_revision_id LIMIT 1), '')\n",
    "      FROM _s39_sd_tmp;\n",
    "DELETE FROM _s39_sd_tmp;\n",
    "DROP TABLE _s39_sd_tmp;\n",
    "CREATE INDEX _fathomdb_source_dependencies_scope_derived_idx ON _fathomdb_source_dependencies(scope, derived_revision_id);\n",
    "\n",
    // 10. _fathomdb_dependency_closures (composite PK, all 3 scoped closure indexes, triggers).
    "CREATE TABLE _s39_dc_tmp AS SELECT schema_version, closure_operation_id, root_kind, root_value, cause, effective_at_epoch_s, admitted_write_boundary, admitted_dependency_generation, closure_sequence, retry_fingerprint, phase, affected_count, blocker_code, structural_proof_write_boundary, proof_json FROM _fathomdb_dependency_closures;\n",
    "DROP TABLE _fathomdb_dependency_closures;\n",
    "CREATE TABLE _fathomdb_dependency_closures(\n",
    "    schema_version INTEGER NOT NULL CHECK(schema_version = 1),\n",
    "    closure_operation_id TEXT NOT NULL,\n",
    "    root_kind TEXT NOT NULL CHECK(root_kind IN ('source_revision','source_bucket')),\n",
    "    root_value TEXT NOT NULL,\n",
    "    cause TEXT NOT NULL CHECK(cause IN ('superseded','soft_deleted','purged','source_erased')),\n",
    "    effective_at_epoch_s INTEGER NOT NULL,\n",
    "    admitted_write_boundary INTEGER NOT NULL CHECK(admitted_write_boundary >= 0),\n",
    "    admitted_dependency_generation INTEGER NOT NULL CHECK(admitted_dependency_generation >= 0),\n",
    "    closure_sequence INTEGER NOT NULL UNIQUE CHECK(closure_sequence > 0),\n",
    "    retry_fingerprint TEXT NOT NULL CHECK(length(retry_fingerprint) = 64 AND retry_fingerprint = lower(retry_fingerprint) AND retry_fingerprint NOT GLOB '*[^0-9a-f]*'),\n",
    "    phase TEXT NOT NULL CHECK(phase IN ('proving','at_rest_pending','complete','incomplete')),\n",
    "    affected_count INTEGER NOT NULL CHECK(affected_count > 0),\n",
    "    blocker_code TEXT CHECK(blocker_code IN ('projection_state_unavailable','proof_unavailable','telemetry_redaction','wal_checkpoint')),\n",
    "    structural_proof_write_boundary INTEGER CHECK(structural_proof_write_boundary >= 0),\n",
    "    proof_json TEXT CHECK(proof_json IS NULL OR json_valid(proof_json)),\n",
    "    scope TEXT NOT NULL DEFAULT '',\n",
    "    PRIMARY KEY(scope, closure_operation_id),\n",
    "    CHECK(\n",
    "        (phase = 'complete' AND blocker_code IS NULL AND structural_proof_write_boundary IS NOT NULL AND proof_json IS NOT NULL) OR\n",
    "        (phase = 'incomplete' AND blocker_code IS NOT NULL AND ((cause IN ('purged','source_erased') AND structural_proof_write_boundary IS NOT NULL AND proof_json IS NOT NULL) OR (cause IN ('superseded','soft_deleted') AND structural_proof_write_boundary IS NULL AND proof_json IS NULL))) OR\n",
    "        (phase = 'proving' AND blocker_code IS NULL AND cause IN ('superseded','soft_deleted') AND structural_proof_write_boundary IS NULL AND proof_json IS NULL) OR\n",
    "        (phase = 'at_rest_pending' AND blocker_code IS NULL AND cause IN ('purged','source_erased') AND structural_proof_write_boundary IS NOT NULL AND proof_json IS NOT NULL)\n",
    "    )\n",
    ");\n",
    "INSERT INTO _fathomdb_dependency_closures(schema_version, closure_operation_id, root_kind, root_value, cause, effective_at_epoch_s, admitted_write_boundary, admitted_dependency_generation, closure_sequence, retry_fingerprint, phase, affected_count, blocker_code, structural_proof_write_boundary, proof_json, scope)\n",
    "    SELECT schema_version, closure_operation_id, root_kind, root_value, cause, effective_at_epoch_s, admitted_write_boundary, admitted_dependency_generation, closure_sequence, retry_fingerprint, phase, affected_count, blocker_code, structural_proof_write_boundary, proof_json, '' FROM _s39_dc_tmp;\n",
    "DELETE FROM _s39_dc_tmp;\n",
    "DROP TABLE _s39_dc_tmp;\n",
    "CREATE INDEX _fathomdb_dependency_closures_root ON _fathomdb_dependency_closures(scope, root_kind, root_value, phase);\n",
    "CREATE INDEX _fathomdb_dependency_closures_recovery ON _fathomdb_dependency_closures(scope, phase, closure_sequence);\n",
    "CREATE UNIQUE INDEX _fathomdb_dependency_closures_active_retry ON _fathomdb_dependency_closures(scope, retry_fingerprint) WHERE phase != 'complete';\n",
    "CREATE INDEX IF NOT EXISTS _fathomdb_dependency_closures_boundary_idx ON _fathomdb_dependency_closures(admitted_write_boundary);\n",
    "\n",
    // 11. _fathomdb_erasure_requests (recreate without global idempotency_key UNIQUE; copy explicit non-generated cols).
    "CREATE TABLE _s39_er_tmp AS SELECT ticket, idempotency_key, payload FROM _fathomdb_erasure_requests;\n",
    "DROP TABLE _fathomdb_erasure_requests;\n",
    "CREATE TABLE _fathomdb_erasure_requests(\n",
    "    ticket TEXT PRIMARY KEY NOT NULL,\n",
    "    idempotency_key TEXT NOT NULL,\n",
    "    payload TEXT NOT NULL CHECK(json_valid(payload)),\n",
    "    scope TEXT NOT NULL DEFAULT '',\n",
    "    phase TEXT GENERATED ALWAYS AS (json_extract(payload,'$.status.phase')) STORED NOT NULL CHECK(phase IN ('queued','executing','sanitizing','finalizing','complete','withdrawn_before_removal')),\n",
    "    UNIQUE(scope, idempotency_key),\n",
    "    CHECK(json_type(payload,'$.ticket')='text' AND json_extract(payload,'$.ticket') IS NOT NULL AND ticket=json_extract(payload,'$.ticket')),\n",
    "    CHECK(json_type(payload,'$.key')='text' AND json_extract(payload,'$.key') IS NOT NULL AND idempotency_key=json_extract(payload,'$.key'))\n",
    ");\n",
    "INSERT INTO _fathomdb_erasure_requests(ticket, idempotency_key, payload, scope)\n",
    "    SELECT ticket, idempotency_key, payload, '' FROM _s39_er_tmp;\n",
    "DELETE FROM _s39_er_tmp;\n",
    "DROP TABLE _s39_er_tmp;\n",
    "CREATE INDEX _fathomdb_erasure_requests_phase ON _fathomdb_erasure_requests(phase);\n",
    "CREATE INDEX _fathomdb_erasure_requests_scope_phase ON _fathomdb_erasure_requests(scope, phase);\n",
    "\n",
    // 12. _fathomdb_projection_registry recreate with PRIMARY KEY(entity_class, name) + triggers.
    "CREATE TABLE _s39_pr_tmp AS SELECT name, roles, fts_tokenizer, vector_embedder, vector_declared, source, entity_class, vector_kinds FROM _fathomdb_projection_registry;\n",
    "DROP TABLE _fathomdb_projection_registry;\n",
    "CREATE TABLE _fathomdb_projection_registry(\n",
    "    name TEXT NOT NULL,\n",
    "    roles TEXT NOT NULL,\n",
    "    fts_tokenizer TEXT,\n",
    "    vector_embedder TEXT,\n",
    "    vector_declared INTEGER NOT NULL DEFAULT 0,\n",
    "    source TEXT,\n",
    "    entity_class TEXT NOT NULL DEFAULT 'node' CHECK(entity_class IN ('node', 'edge')),\n",
    "    vector_kinds TEXT,\n",
    "    PRIMARY KEY(entity_class, name)\n",
    ");\n",
    "INSERT INTO _fathomdb_projection_registry(name, roles, fts_tokenizer, vector_embedder, vector_declared, source, entity_class, vector_kinds)\n",
    "    SELECT name, roles, fts_tokenizer, vector_embedder, vector_declared, source, entity_class, vector_kinds FROM _s39_pr_tmp;\n",
    "DELETE FROM _s39_pr_tmp;\n",
    "DROP TABLE _s39_pr_tmp;\n",
    "\n",
    // 13. _fathomdb_projection_terminal additive owner_kind column + Schema-38 backfill.
    "ALTER TABLE _fathomdb_projection_terminal ADD COLUMN owner_kind TEXT NOT NULL DEFAULT 'canonical' CHECK(owner_kind IN ('canonical', 'non_canonical'));\n",
    "UPDATE _fathomdb_projection_terminal\n",
    "   SET owner_kind = 'non_canonical'\n",
    " WHERE NOT EXISTS (SELECT 1 FROM _fathomdb_artifact_revisions WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)\n",
    "   AND NOT EXISTS (SELECT 1 FROM canonical_nodes WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)\n",
    "   AND NOT EXISTS (SELECT 1 FROM canonical_edges WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)\n",
    "   AND NOT EXISTS (SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)\n",
    "   AND NOT EXISTS (SELECT 1 FROM _fathomdb_vector_spans WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)\n",
    "   AND (\n",
    "       EXISTS (SELECT 1 FROM operational_mutations WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)\n",
    "       OR EXISTS (SELECT 1 FROM operational_state WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)\n",
    "       OR EXISTS (SELECT 1 FROM _fathomdb_commit_timestamps WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)\n",
    "       OR (\n",
    "           EXISTS (SELECT 1 FROM operational_collections WHERE name != 'projection_failures')\n",
    "           AND EXISTS (\n",
    "               SELECT 1 FROM _fathomdb_commit_timestamps ct\n",
    "                WHERE ct.write_cursor > _fathomdb_projection_terminal.write_cursor\n",
    "                  AND NOT EXISTS (SELECT 1 FROM _fathomdb_commit_timestamps ct2 WHERE ct2.write_cursor >= _fathomdb_projection_terminal.write_cursor AND ct2.write_cursor < ct.write_cursor)\n",
    "                  AND NOT EXISTS (SELECT 1 FROM canonical_nodes cn WHERE cn.write_cursor > _fathomdb_projection_terminal.write_cursor AND cn.write_cursor <= ct.write_cursor)\n",
    "                  AND NOT EXISTS (SELECT 1 FROM canonical_edges ce WHERE ce.write_cursor > _fathomdb_projection_terminal.write_cursor AND ce.write_cursor <= ct.write_cursor)\n",
    "                  AND NOT EXISTS (SELECT 1 FROM _fathomdb_artifact_revisions ar WHERE ar.write_cursor > _fathomdb_projection_terminal.write_cursor AND ar.write_cursor <= ct.write_cursor)\n",
    "           )\n",
    "       )\n",
    "   );\n",
    "\n",
    // 14. Partitioned frozen-read visibility watermarks (ADR-0.8.32 #103).
    "ALTER TABLE _fathomdb_read_visibility_state ADD COLUMN global_struct_gen INTEGER NOT NULL DEFAULT 0 CHECK(global_struct_gen BETWEEN 0 AND 9223372036854775807);\n",
    "ALTER TABLE _fathomdb_read_visibility_state ADD COLUMN global_struct_nonce TEXT NOT NULL DEFAULT '';\n",
    "UPDATE _fathomdb_read_visibility_state SET global_struct_nonce = lower(hex(randomblob(32))) WHERE singleton = 1;\n",
    "CREATE TABLE _fathomdb_scope_visibility_watermarks(\n",
    "    scope TEXT NOT NULL,\n",
    "    partition_kind TEXT NOT NULL,\n",
    "    add_generation INTEGER NOT NULL DEFAULT 0 CHECK(add_generation BETWEEN 0 AND 9223372036854775807),\n",
    "    max_cursor INTEGER NOT NULL DEFAULT 0 CHECK(max_cursor >= 0),\n",
    "    destructive_generation INTEGER NOT NULL DEFAULT 0 CHECK(destructive_generation BETWEEN 0 AND 9223372036854775807),\n",
    "    state_nonce TEXT NOT NULL CHECK(length(state_nonce) = 64),\n",
    "    PRIMARY KEY(scope, partition_kind)\n",
    ") WITHOUT ROWID;\n",
    // Class 1A..1E: 8 scope-bearing tables.
    s39_triggers_canonical_node!("cn", "canonical_nodes"),
    s39_triggers_canonical_edge!("ce", "canonical_edges"),
    s39_triggers_provenance!("ar", "_fathomdb_artifact_revisions"),
    s39_triggers_provenance!("sv", "_fathomdb_source_versions"),
    s39_triggers_provenance!("sl", "_fathomdb_source_links"),
    s39_triggers_dependency!("sd", "_fathomdb_source_dependencies"),
    s39_triggers_dependency!("dc", "_fathomdb_dependency_closures"),
    s39_triggers_op_state!("os", "operational_state"),
    // Class 2: 5 row-owned projection/property tables.
    s39_triggers_global_struct!("ca", "canonical_attributes"),
    s39_triggers_global_struct!("cpv", "canonical_property_values"),
    s39_triggers_global_struct!("vr", "_fathomdb_vector_rows"),
    s39_triggers_global_struct!("vs", "_fathomdb_vector_spans"),
    s39_triggers_global_struct!("pt", "_fathomdb_projection_terminal"),
    // Class 3: 7 global metadata tables.
    s39_triggers_global_struct!("oc", "operational_collections"),
    s39_triggers_global_struct!("pr", "_fathomdb_projection_registry"),
    s39_triggers_global_struct!("vk", "_fathomdb_vector_kinds"),
    s39_triggers_global_struct!("ep", "_fathomdb_embedder_profiles"),
    s39_triggers_global_struct!("pg", "_fathomdb_projection_generations"),
    s39_triggers_global_struct!("pc", "_fathomdb_projection_generation_current"),
    s39_triggers_global_struct!("ps", "_fathomdb_projection_state"),
);

/// Schema step 40 SQL DDL: retires unpopulated legacy `_fathomdb_migrations`
/// and creates the append-only `_fathomdb_schema_migrations` audit ledger.
///
/// Exported as the single source of truth for [`MIGRATIONS`] step 40 and
/// explicit offline upgrade tooling.
pub const STEP_40_SQL: &str = "\
DROP TABLE IF EXISTS _fathomdb_migrations;

CREATE TABLE _fathomdb_schema_migrations (
    to_version           INTEGER PRIMARY KEY CHECK (to_version > from_version),
    from_version         INTEGER NOT NULL CHECK (from_version >= 0),
    step_id              TEXT    NOT NULL CHECK (length(step_id) > 0),
    step_checksum_sha256 TEXT    NOT NULL CHECK (length(step_checksum_sha256) = 64 AND step_checksum_sha256 = lower(step_checksum_sha256) AND step_checksum_sha256 NOT GLOB '*[^0-9a-f]*'),
    applied_at_ms        INTEGER NOT NULL CHECK (applied_at_ms >= 0),
    fathomdb_version     TEXT    NOT NULL CHECK (length(fathomdb_version) > 0),
    backup_sha256        TEXT    CHECK (
        (mode = 'bootstrap' AND backup_sha256 IS NULL) OR
        (mode = 'offline_migrate' AND backup_sha256 IS NOT NULL AND length(backup_sha256) = 64 AND backup_sha256 = lower(backup_sha256) AND backup_sha256 NOT GLOB '*[^0-9a-f]*')
    ),
    duration_ms          INTEGER NOT NULL CHECK (duration_ms >= 0),
    mode                 TEXT    NOT NULL CHECK (mode IN ('bootstrap', 'offline_migrate'))
) WITHOUT ROWID;

UPDATE _fathomdb_projection_terminal
   SET owner_kind = 'non_canonical'
 WHERE owner_kind = 'canonical'
   AND write_cursor < COALESCE((SELECT MIN(write_cursor) FROM _fathomdb_commit_timestamps), 9223372036854775807)
   AND NOT EXISTS (SELECT 1 FROM _fathomdb_artifact_revisions WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM canonical_nodes WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM canonical_edges WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM _fathomdb_vector_spans WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM search_index WHERE rowid = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM search_index_v2 WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM search_index_edges WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM canonical_attributes WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM property_search_index WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM canonical_property_values WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM operational_mutations WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND NOT EXISTS (SELECT 1 FROM operational_state WHERE write_cursor = _fathomdb_projection_terminal.write_cursor)
   AND (
       SELECT COUNT(*)
         FROM _fathomdb_projection_terminal cand
        WHERE cand.owner_kind = 'canonical'
          AND cand.write_cursor < COALESCE((SELECT MIN(write_cursor) FROM _fathomdb_commit_timestamps), 9223372036854775807)
          AND NOT EXISTS (SELECT 1 FROM _fathomdb_artifact_revisions WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM canonical_nodes WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM canonical_edges WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM _fathomdb_vector_spans WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM search_index WHERE rowid = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM search_index_v2 WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM search_index_edges WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM canonical_attributes WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM property_search_index WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM canonical_property_values WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM operational_mutations WHERE write_cursor = cand.write_cursor)
          AND NOT EXISTS (SELECT 1 FROM operational_state WHERE write_cursor = cand.write_cursor)
   ) <= (
       (SELECT COUNT(*) FROM operational_collections WHERE name != 'projection_failures')
       + COALESCE((
           SELECT SUM(
               COALESCE(CAST(json_extract(payload_json, '$.records_excised') AS INTEGER), 0)
               + COALESCE(CAST(json_extract(payload_json, '$.state_rows_excised') AS INTEGER), 0)
           )
             FROM operational_mutations
            WHERE collection_name = 'excise_record_audit'
       ), 0)
   );
";

/// Three-tier schema change classification for declarative upgrade steps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MigrationTier {
    /// Canonical DDL (expand-and-contract) applied inside one `BEGIN IMMEDIATE`.
    TierA,
    /// Derived indexes, triggers, or projection metadata evolution.
    TierB,
}

impl MigrationTier {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TierA => "tier_a",
            Self::TierB => "tier_b",
        }
    }
}

/// Pure leaf-crate metadata for one standing forward upgrade edge `V -> V+1`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StepMetadata {
    pub from_version: u32,
    pub to_version: u32,
    pub id: &'static str,
    pub tier: MigrationTier,
    pub sql: &'static str,
    pub rust_apply_version_tag: &'static str,
    pub step_checksum_sha256: &'static str,
    pub needs_projection_rebuild: bool,
}

/// Canonical lowercase 64-hex SHA-256 over `id || "\0" || sql || "\0" || rust_apply_version_tag`.
#[must_use]
pub fn compute_step_checksum_sha256(id: &str, sql: &str, rust_apply_version_tag: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(id.as_bytes());
    hasher.update([0u8]);
    hasher.update(sql.as_bytes());
    hasher.update([0u8]);
    hasher.update(rust_apply_version_tag.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Standing upgrade edges from the supported floor (`37`) to [`SCHEMA_VERSION`].
pub const UPGRADE_STEPS: &[StepMetadata] = &[
    StepMetadata {
        from_version: 37,
        to_version: 38,
        id: "S38-PROP-GRAPH",
        tier: MigrationTier::TierB,
        sql: STEP_38_SQL,
        rust_apply_version_tag: "engine-s38-v1",
        step_checksum_sha256: "0551baf8c4b88d0ab36a8509fac6a43c7a3d8c8c53abfd9079ab540887653b08",
        needs_projection_rebuild: false,
    },
    StepMetadata {
        from_version: 38,
        to_version: 39,
        id: "S39-COMPOSITE",
        tier: MigrationTier::TierB,
        sql: STEP_39_SQL,
        rust_apply_version_tag: "engine-s39-v1",
        step_checksum_sha256: "d62e44120755e7e93ac58830ea089555ce91735afd90b5fc2543a011259bb2b0",
        needs_projection_rebuild: false,
    },
    StepMetadata {
        from_version: 39,
        to_version: 40,
        id: "S40-LEDGER",
        tier: MigrationTier::TierA,
        sql: STEP_40_SQL,
        rust_apply_version_tag: "engine-s40-v1",
        step_checksum_sha256: "1914446b832334dd9ee8169876e6ea8d44041d1901db3686df9d429d0188d93d",
        needs_projection_rebuild: false,
    },
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrationStepReport {
    pub step_id: u32,
    pub duration_ms: Option<u64>,
    pub failed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrationReport {
    pub schema_version_before: u32,
    pub schema_version_after: u32,
    pub migration_steps: Vec<MigrationStepReport>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrationFailureReport {
    pub schema_version_before: u32,
    pub schema_version_current: u32,
    pub migration_steps: Vec<MigrationStepReport>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MigrationError {
    IncompatibleSchemaVersion { seen: u32, supported: u32 },
    MigrationError(MigrationFailureReport),
    Storage { message: &'static str },
}

impl Display for MigrationError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IncompatibleSchemaVersion { seen, supported } => {
                write!(f, "database schema version {seen} is incompatible with supported version {supported}")
            }
            Self::MigrationError(report) => write!(
                f,
                "schema migration failed at step {}",
                report.migration_steps.last().map_or(0, |step| step.step_id)
            ),
            Self::Storage { message } => write!(f, "schema storage error: {message}"),
        }
    }
}

impl std::error::Error for MigrationError {}

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        step_id: 1,
        sql: "CREATE TABLE IF NOT EXISTS _fathomdb_schema_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL)",
    },
    Migration {
        step_id: 2,
        sql: "CREATE TABLE IF NOT EXISTS _fathomdb_migrations(step_id INTEGER PRIMARY KEY, applied_at_ms INTEGER NOT NULL);
              CREATE TABLE IF NOT EXISTS canonical_nodes(write_cursor INTEGER NOT NULL, kind TEXT NOT NULL, body TEXT NOT NULL);
              CREATE TABLE IF NOT EXISTS canonical_edges(write_cursor INTEGER NOT NULL, kind TEXT NOT NULL, from_id TEXT NOT NULL, to_id TEXT NOT NULL);",
    },
    Migration {
        step_id: 3,
        sql: "CREATE TABLE IF NOT EXISTS _fathomdb_embedder_profiles(profile TEXT PRIMARY KEY, name TEXT NOT NULL, revision TEXT NOT NULL, dimension INTEGER NOT NULL)",
    },
    Migration {
        step_id: 4,
        sql: "CREATE TABLE IF NOT EXISTS operational_collections(
                  name TEXT PRIMARY KEY,
                  kind TEXT NOT NULL CHECK(kind IN ('append_only_log', 'latest_state')),
                  schema_json TEXT NOT NULL,
                  retention_json TEXT NOT NULL,
                  format_version INTEGER NOT NULL,
                  created_at INTEGER NOT NULL
              );
              CREATE TABLE IF NOT EXISTS operational_mutations(
                  id INTEGER PRIMARY KEY AUTOINCREMENT,
                  collection_name TEXT NOT NULL,
                  record_key TEXT NOT NULL,
                  op_kind TEXT NOT NULL CHECK(op_kind = 'append'),
                  payload_json TEXT NOT NULL,
                  schema_id TEXT,
                  write_cursor INTEGER NOT NULL
              );
              CREATE TABLE IF NOT EXISTS operational_state(
                  collection_name TEXT NOT NULL,
                  record_key TEXT NOT NULL,
                  payload_json TEXT NOT NULL,
                  schema_id TEXT,
                  write_cursor INTEGER NOT NULL,
                  PRIMARY KEY(collection_name, record_key)
              );
              CREATE TABLE IF NOT EXISTS _fathomdb_open_state(key TEXT PRIMARY KEY, value TEXT NOT NULL);
              INSERT OR IGNORE INTO operational_collections(
                  name, kind, schema_json, retention_json, format_version, created_at
              ) VALUES (
                  'projection_failures',
                  'append_only_log',
                  '{\"type\":\"object\"}',
                  '{}',
                  1,
                  0
              );",
    },
    Migration {
        step_id: 5,
        sql: "CREATE VIRTUAL TABLE IF NOT EXISTS search_index USING fts5(
                  body,
                  kind UNINDEXED,
                  write_cursor UNINDEXED
              );",
    },
    Migration {
        step_id: 6,
        sql: "CREATE TABLE IF NOT EXISTS _fathomdb_projection_state(
                  kind TEXT PRIMARY KEY,
                  last_enqueued_cursor INTEGER NOT NULL DEFAULT 0,
                  updated_at INTEGER NOT NULL DEFAULT 0
              );
              CREATE TABLE IF NOT EXISTS _fathomdb_vector_kinds(
                  kind TEXT PRIMARY KEY,
                  profile TEXT NOT NULL,
                  created_at INTEGER NOT NULL DEFAULT 0
              );
              CREATE TABLE IF NOT EXISTS _fathomdb_vector_rows(
                  rowid INTEGER PRIMARY KEY,
                  kind TEXT NOT NULL,
                  write_cursor INTEGER NOT NULL
              );",
    },
    Migration {
        step_id: 7,
        sql: "CREATE TABLE IF NOT EXISTS _fathomdb_projection_terminal(
                  write_cursor INTEGER PRIMARY KEY,
                  state TEXT NOT NULL CHECK(state IN ('failed', 'up_to_date'))
              );",
    },
    // Phase 9 Pack B — REQ-026 / AC-028a/b/c / AC-042 recovery seam.
    // `source_id` is nullable; existing canonical rows back-fill to NULL,
    // so reads from older callers stay schema-stable. REQ-045 accretion
    // offset is documented in `migrations/008_source_id.sql` as inherently
    // impossible for this slice (every existing canonical column is
    // load-bearing for replay / projections / recovery locators); the
    // next schema-touching pack carries the offset budget for two adds.
    Migration {
        step_id: 8,
        sql: "ALTER TABLE canonical_nodes ADD COLUMN source_id TEXT;
              ALTER TABLE canonical_edges ADD COLUMN source_id TEXT;
              CREATE INDEX IF NOT EXISTS canonical_nodes_source_id_idx
                  ON canonical_nodes(source_id);
              CREATE INDEX IF NOT EXISTS canonical_edges_source_id_idx
                  ON canonical_edges(source_id);",
    },
    // Historical registry preflight retained for fresh bootstrap. Public open
    // refuses non-current stores before this registry can run on their content.
    Migration {
        step_id: 9,
        sql: "CREATE TEMP TABLE _vec0_migration_assertion(
                  check_passes INTEGER NOT NULL CHECK(check_passes = 1)
              );
              INSERT INTO _vec0_migration_assertion(check_passes)
                  SELECT CASE WHEN EXISTS (
                      SELECT 1 FROM _fathomdb_vector_rows
                      WHERE kind NOT IN ('email','article','paper','meeting','note','todo','doc')
                  ) THEN 0 ELSE 1 END;
              DROP TABLE _vec0_migration_assertion;",
    },
    // 0.7.1 EU-5a2 — mean-centering schema column.
    // Per `dev/design/embedder.md` §0.2: nullable BLOB holding the
    // pinned per-workspace mean vector for the default profile. Byte
    // length, when non-NULL, MUST equal `4 * dimension` (f32 little-endian).
    // Pure additive ALTER; SQLite stores NULL for the pre-existing row.
    // Lifecycle (compute-once-on-first-ingest threshold-pin) is in the
    // engine crate, not the schema layer.
    Migration {
        step_id: 10,
        sql: "ALTER TABLE _fathomdb_embedder_profiles ADD COLUMN mean_vec BLOB",
    },
    // 0.8.0 Slice 5 (G1) — global FTS5 tokenizer-default upgrade.
    // Per `dev/plans/0.8.0-implementation.md` § "Slice 5" and the design
    // memo `dev/design/0.8.0-slice-5-G1-design.md`. Migrations are
    // forward-only and immutable, and FTS5 has no `ALTER … tokenize`, so the
    // tokenizer default is upgraded by dropping and recreating the
    // `search_index` virtual table rather than editing the step-5 DDL (which
    // would change the tokenizer for new DBs only). The drop+recreate leaves
    // the FTS index empty on a migrated DB; the engine re-tokenizes from the
    // canonical source rows immediately after this step lands (open path,
    // `reproject_search_index_after_tokenizer_upgrade`) — projection-only, no
    // source-record migration. `DROP TABLE` already satisfies the accretion
    // guard's `names_removal` branch; the exemption marker is carried to
    // document intent and match the established pattern.
    Migration {
        step_id: 11,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: tokenizer-default upgrade (drop+recreate FTS5 projection; no source-record migration)
              DROP TABLE IF EXISTS search_index;
              CREATE VIRTUAL TABLE search_index USING fts5(
                  body,
                  kind UNINDEXED,
                  write_cursor UNINDEXED,
                  tokenize = 'porter unicode61 remove_diacritics 2'
              );",
    },
    // 0.8.0 Slice 15 (G0 KEYSTONE) — transaction-time canonical-identity
    // substrate. Per `dev/adr/ADR-0.8.0-canonical-identity-substrate.md`
    // (SIGNED 2026-06-03) and `dev/design/slice-15-g0-design.md`. Two additive
    // nullable columns on BOTH canonical tables: `logical_id TEXT` (stable
    // cross-re-ingestion identity; NULL = legacy/own-identity row) and
    // `superseded_at INTEGER` (transaction-time tombstone; NULL = active row).
    // A partial UNIQUE INDEX `(logical_id) WHERE superseded_at IS NULL` per table
    // enforces one active version per logical id — scoped to `logical_id` ALONE
    // (Decision 5, HITL-SIGNED 2026-06-05; `kind` is payload/classification on
    // nodes and relationship-type on edges, NEVER an identity-scope component).
    // NULL-safe, so the many legacy NULL-logical_id rows never collide (SQLite
    // treats each NULL as distinct; load-bearing). The folded G4/G5 read indexes
    // (`canonical_nodes(kind)`, `canonical_edges(from_id)/(to_id)`) ride this one
    // accretion offset budget. Pure additive ALTER (no DROP) → the exemption
    // marker is REQUIRED (the accretion guard rejects ADD COLUMN without it);
    // legacy rows read NULL with no data migration / re-open (in-place ALTER).
    // Step-12 amended IN PLACE (Slice 31, no SCHEMA_VERSION bump): already-migrated
    // local v12 DBs keep the old compound index until rebuilt (HITL: disposable).
    Migration {
        step_id: 12,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: G0 transaction-time identity substrate
              ALTER TABLE canonical_nodes ADD COLUMN logical_id TEXT;
              ALTER TABLE canonical_nodes ADD COLUMN superseded_at INTEGER;
              ALTER TABLE canonical_edges ADD COLUMN logical_id TEXT;
              ALTER TABLE canonical_edges ADD COLUMN superseded_at INTEGER;
              CREATE UNIQUE INDEX IF NOT EXISTS canonical_nodes_logical_active_idx
                  ON canonical_nodes(logical_id) WHERE superseded_at IS NULL;
              CREATE UNIQUE INDEX IF NOT EXISTS canonical_edges_logical_active_idx
                  ON canonical_edges(logical_id) WHERE superseded_at IS NULL;
              CREATE INDEX IF NOT EXISTS canonical_nodes_kind_idx
                  ON canonical_nodes(kind);
              CREATE INDEX IF NOT EXISTS canonical_edges_from_id_idx
                  ON canonical_edges(from_id);
              CREATE INDEX IF NOT EXISTS canonical_edges_to_id_idx
                  ON canonical_edges(to_id);",
    },
    // 0.8.0 Slice 33 (G3 / F4-READ) — op-store paginated read-back hardening.
    // Per `dev/design/slice-33-cursor-hardening-design.md`. The governed
    // `read.collection` / `read.mutations` SELECT is
    // `WHERE collection_name = ?1 AND id > ?2 ORDER BY id LIMIT ?3`. Without an
    // index on `collection_name`, SQLite rides the `id` PRIMARY KEY (EXPLAIN:
    // `SEARCH … USING INTEGER PRIMARY KEY (rowid>?)`), scanning the id-ordered
    // log and filtering `collection_name` row-by-row — O(rows-scanned) for a
    // small collection inside a large multi-collection log. The composite
    // `(collection_name, id)` index makes the plan index-driven (EXPLAIN:
    // `SEARCH … USING INDEX operational_mutations_collection_id_idx
    // (collection_name=? AND id>?)`): the leading equality on `collection_name`
    // fixes the prefix, the trailing `id` serves BOTH the after-id cursor range
    // and `ORDER BY id` with no temp B-tree — O(page). Pure additive
    // `CREATE INDEX` (no table/column add, no DROP, no table reshape), so the
    // accretion guard does not flag it and no exemption marker is required.
    Migration {
        step_id: 13,
        sql: "CREATE INDEX IF NOT EXISTS operational_mutations_collection_id_idx
                  ON operational_mutations(collection_name, id);",
    },
    // 0.8.1 Slice 15 (G11) — fact-on-edge enrichment + edge projectability.
    // Per `dev/adr/ADR-0.8.1-graph-substrate-g11-migration.md` (HITL-SIGNED
    // 2026-06-13). Five additive nullable columns on `canonical_edges`:
    //   `body`              — the fact/relationship text for FTS + vector projection
    //   `t_valid`           — event valid-time; NULL = "still valid"
    //   `t_invalid`         — event invalid-time; NULL = "still valid"
    //     (SUPERSEDED BY STEP 23 / TC-33: both were ISO-8601 TEXT here and are
    //     now INTEGER epoch seconds with a `typeof` CHECK. The "NULL = still
    //     valid" semantic is UNCHANGED and load-bearing — see step 23 for why
    //     `NOT NULL` would be the wrong structural spelling.)
    //   `confidence`        — extraction confidence ∈ [0.0, 1.0] from the harness
    //   `extractor_model_id`— opaque model id from BYO-LLM harness `ready.model`
    // All five are nullable; pre-G11 rows read NULL (no data migration required).
    // Also creates `search_index_edges` FTS5 virtual table for edge-body FTS
    // projection (Option B: separate table, no modification to the existing
    // `search_index` path). MIGRATION-ACCRETION-EXEMPTION required for ADD COLUMN.
    Migration {
        step_id: 14,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: G11 edge enrichment (5 additive nullable columns + edge FTS table)
              ALTER TABLE canonical_edges ADD COLUMN body TEXT;
              ALTER TABLE canonical_edges ADD COLUMN t_valid TEXT;
              ALTER TABLE canonical_edges ADD COLUMN t_invalid TEXT;
              ALTER TABLE canonical_edges ADD COLUMN confidence REAL;
              ALTER TABLE canonical_edges ADD COLUMN extractor_model_id TEXT;
              CREATE VIRTUAL TABLE IF NOT EXISTS search_index_edges USING fts5(
                  body,
                  kind UNINDEXED,
                  write_cursor UNINDEXED,
                  tokenize = 'porter unicode61 remove_diacritics 2'
              );",
    },
    // 0.8.1 Slice 30 (R3) SCHEMA-GATE-1 — temporal_fallback provenance flag.
    // HITL-SIGNED 2026-06-13: approved additive schema bump.
    // Edges whose `t_valid` was defaulted to `created_at` by the ELPS extractor
    // (not text-grounded) carry this flag so the graph-arm BFS can exclude them
    // from temporal queries. NULL = not a fallback (pre-column rows and edges
    // written without the flag are treated as NOT temporal_fallback — safe default
    // since they were written before provenance tracking existed or via a direct
    // write where the caller owns the t_valid).
    // MIGRATION-ACCRETION-EXEMPTION required for ADD COLUMN.
    Migration {
        step_id: 15,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: R3 temporal_fallback provenance flag (additive nullable BOOLEAN column)
              ALTER TABLE canonical_edges ADD COLUMN temporal_fallback INTEGER;",
    },
    // 0.8.14 Slice 5 (EXP-S KEYSTONE) — kind-tagged coexisting-index substrate.
    // Per `dev/adr/ADR-0.8.14-exp-s-kind-tagged-coexisting-index-substrate.md` D1
    // (RATIFIED 2026-07-03) and `dev/plans/plan-0.8.14.md` §2 (R-SUB-1/R-SUB-3).
    // Adds `row_kind` — a SEPARATE structural-role axis on `canonical_nodes`,
    // orthogonal to the doc-type `kind` (email/article/paper/meeting/note/todo/
    // doc/edge_fact). Vocabulary: `leaf` (normal record — the DEFAULT, which
    // preserves current behavior for every existing/normal row), `coverage`
    // (coverage/summary rows), `graph` (graph structural rows). D1 is explicit:
    // this must NOT overload the doc-type `kind` vocabulary or touch its three
    // hard-locked sites (engine `resolve_source_type` / `KIND_TO_SOURCE_TYPE_CASE_SQL`
    // / this crate's migration-9 preflight CHECK). NOT NULL DEFAULT 'leaf' is a
    // constant default, so pre-existing rows back-fill to `leaf` in-place (no data
    // migration / re-open) and the migration is forward-only. Additive ADD COLUMN
    // (no DROP) → the accretion guard REQUIRES the exemption marker. No vec0
    // embedding/quant/pooling change (ADR §D6): this step does NOT rewrite vec0
    // rows, so the eu7 fidelity gate stays a documented no-op at Slice 20.
    Migration {
        step_id: 16,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: EXP-S row_kind structural-role tag (additive NOT NULL DEFAULT 'leaf' column; separate axis from doc-type kind)
              ALTER TABLE canonical_nodes ADD COLUMN row_kind TEXT NOT NULL DEFAULT 'leaf';",
    },
    // 0.8.14 Slice 10 (F5 — fielded FTS / BM25F) — multi-column FTS5 index.
    // Per `dev/adr/ADR-0.8.1-deferred-f5-fielded-fts-bm25f.md` §3.1 and
    // `dev/adr/ADR-0.8.14-exp-s-kind-tagged-coexisting-index-substrate.md` §D4
    // (RATIFIED 2026-07-03; F5 co-lands by the §D8 HITL override) and
    // `dev/plans/plan-0.8.14.md` §2 (R-F5-1 / R-SUB-3). Creates a NEW FTS5 virtual
    // table `search_index_v2` over the doc-type node fields `kind` / `body` /
    // `status`, so a BM25F query can weight each field independently
    // (`bm25(search_index_v2, W_kind, W_body, W_status)`), riding the EXP-S
    // substrate. This is ADDITIVE and coexists with the single-column body-only
    // `search_index` (which is RETAINED, byte-unchanged — the existing RRF/lexical
    // query path keeps using it, so its determinism pins are untouched): the new
    // table is a second coexisting index in the "one store, many indexes"
    // substrate, exactly like `search_index_edges` (step 14, Option B). FTS5 has
    // no in-place column-add, so BM25F requires a new virtual table + an O(N)
    // re-index; the co-land with step 16 means an old DB pays ONE re-index window
    // (`SCHEMA_VERSION` 15 -> 17 in one open). The `status` field is derived from
    // the JSON body's `$.status`, guarded by `json_valid` so non-JSON bodies
    // index an empty status; this is F5's own `$.status`-derived field, NOT
    // the value the shipped G10 SearchFilter reads (G10 reads vec0 `status`,
    // still the empty sentinel). The
    // `write_cursor` UNINDEXED column mirrors `search_index` for the
    // canonical-row join (rowid==write_cursor identity is preserved by the
    // engine write path; the vec0 corpus is NOT touched, so the eu7 fidelity gate
    // stays a documented no-op at Slice 20 — ADR-0.8.14 §D6). `CREATE VIRTUAL
    // TABLE` does not trip the accretion guard (it fires only on `CREATE TABLE` /
    // `ADD COLUMN`), but the exemption marker is carried to document the additive
    // re-index intent and match the step-11/step-14 virtual-table precedent.
    Migration {
        step_id: 17,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: F5 fielded FTS (new multi-column search_index_v2 FTS5 table + O(N) re-index; search_index retained)
              CREATE VIRTUAL TABLE IF NOT EXISTS search_index_v2 USING fts5(
                  kind,
                  body,
                  status,
                  write_cursor UNINDEXED,
                  tokenize = 'porter unicode61 remove_diacritics 2'
              );
              INSERT INTO search_index_v2(kind, body, status, write_cursor)
                  SELECT
                      kind,
                      body,
                      CASE WHEN json_valid(body)
                           THEN COALESCE(json_extract(body, '$.status'), '')
                           ELSE '' END,
                      write_cursor
                  FROM canonical_nodes;",
    },
    // 0.8.16 Slice 5 (F9 KEYSTONE) — node-level importance ranking scalar.
    // Per `dev/adr/ADR-0.8.16-f9-importance-confidence-ranking.md` §2.1
    // (SIGNED 2026-07-08) and `dev/plans/plan-0.8.16.md` §2 (R-F9-1/R-F9-4).
    // Adds `importance REAL` on `canonical_nodes` — a caller-supplied ranking
    // scalar, symmetric with the existing genuine-NULL `canonical_edges.confidence`
    // (step-14). 3-way sentinel (frozen): `NULL` = never assigned (graceful-absent,
    // ranks NEUTRAL — the OPP-12 Q6a graceful-absent state, load-bearing for
    // R-F9-4); `0.0` = explicit floor/de-weight; `(0.0, 1.0]` = explicit importance.
    // Nullable, so pre-existing rows read NULL in-place (no data migration / re-open):
    // the graceful-absent default preserves current ranking for every existing row.
    // Additive `ADD COLUMN` (no DROP) → the accretion guard REQUIRES the exemption
    // marker. This step does NOT rewrite vec0 / vector rows (ADR §4 eu7 no-op basis):
    // it adds a scalar column only, so the eu7 fidelity gate stays a documented no-op.
    Migration {
        step_id: 18,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: F9 importance ranking scalar (additive nullable REAL; 3-way sentinel, NULL=graceful-absent)
              ALTER TABLE canonical_nodes ADD COLUMN importance REAL;",
    },
    // 0.8.18 Slice 5 (#5 vector-equivalence probe KEYSTONE) — the
    // `_fathomdb_embed_probe` self-check substrate. Per
    // `dev/adr/ADR-0.8.18-vector-equivalence-self-check.md` (SIGNED 2026-07-09)
    // and `dev/design/0.8.18-slice-0-vector-equivalence-publish-design.md` §U1
    // (R-VEQ-1). Creates a new internal table holding the 45 committed
    // equivalence probes, each with its **UN-centered f32 reference vector**
    // (`4 * dim` little-endian bytes) and the embedder identity that produced it.
    // The engine populates the 45 rows at first vector-kind registration (open
    // path, adjacent to `ensure_vector_partition`); this migration only creates
    // the empty table. **Store f32 ONLY — the Phase-1 mean-centered bits are
    // NEVER persisted** (they are recomputed at check time from the un-centered
    // reference + the live pinned `mean_vec`, U1-d). This step does NOT rewrite
    // vec0 / vector rows (eu7 no-op basis): it creates a fresh sidecar table only,
    // so the eu7 fidelity gate stays a documented no-op. `CREATE TABLE` adds
    // schema (no DROP) → the accretion guard REQUIRES the exemption marker.
    Migration {
        step_id: 19,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: #5 vector-equivalence probe substrate (new internal _fathomdb_embed_probe table; UN-centered f32 references only, NEVER persists P1 bits)
              CREATE TABLE IF NOT EXISTS _fathomdb_embed_probe(
                  probe_ordinal INTEGER PRIMARY KEY,
                  probe_text TEXT NOT NULL,
                  reference_vec BLOB NOT NULL,
                  embedder_name TEXT NOT NULL,
                  embedder_revision TEXT NOT NULL,
                  dim INTEGER NOT NULL
              );",
    },
    // 0.8.19 Slice 5 (OPP-12 record-lifecycle Phase-1 KEYSTONE) — the existence
    // axis. Per `dev/design/0.8.19-slice-0-opp12-phase1-design.md` §5 (the ONE
    // 19→20 migration) and `dev/plans/plan-0.8.19.md` §2 (R-EX-1/R-MIG-1). Adds
    // the two existence columns on `canonical_nodes`:
    //   `state`  — the `LifecycleState` enum, stored as TEXT. `NOT NULL DEFAULT
    //              'active'` so EVERY pre-existing row back-fills to `active`
    //              in-place (no data migration / re-open); the shipped corpus is
    //              wholly `active`, so the new default-read exclusion
    //              (`AND state = 'active'` co-located with `superseded_at IS NULL`
    //              at each retrieval site) is a documented NO-OP on it (eu7 no-op
    //              basis, design §9).
    //   `reason` — nullable advisory cause for the CURRENT state (quarantine cause
    //              for `pending`; delete cause for the delete-family). Engine never
    //              interprets it.
    // Plus `canonical_nodes_state_active_idx` — a PARTIAL index over active rows
    // keyed by `write_cursor` (the dominant retrieval/join key), serving the
    // active-only default-read hot path.
    // Scoped per F-23 ruling 1a: existence columns ONLY — NO surrogate-`logical_id`
    // backfill (anonymous rows keep `logical_id = NULL`; surrogate minting is
    // Phase-2/0.8.20). One migration per release (I-6). This step does NOT rewrite
    // vec0 / vector rows (eu7 no-op basis). Additive `ADD COLUMN` (no DROP) → the
    // accretion guard REQUIRES the exemption marker.
    Migration {
        step_id: 20,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: OPP-12 Phase-1 existence axis (state NOT NULL DEFAULT 'active' + nullable reason on canonical_nodes + active-only partial index; no surrogate backfill — F-23 ruling 1a)
              ALTER TABLE canonical_nodes ADD COLUMN state TEXT NOT NULL DEFAULT 'active';
              ALTER TABLE canonical_nodes ADD COLUMN reason TEXT;
              CREATE INDEX IF NOT EXISTS canonical_nodes_state_active_idx
                  ON canonical_nodes(write_cursor) WHERE state = 'active';",
    },
    // Step 21 (0.8.20 Slice 5c) — legacy provenance backfill, per
    // `dev/design/0.8.20-slice0-erasure-design.md` §4 work item 7 and
    // `dev/plans/plan-0.8.20.md` R-20-E8.
    //
    // Erasure runs through provenance: `excise_source` addresses rows BY
    // `source_id`, so a stored row with `source_id IS NULL` is reachable by no
    // erasure call at all — it is un-erasable. Pre-0.8.20 the public write type
    // carried `source_id: Option<String>` and a `None` landed NULL, so shipped
    // databases hold such rows. R-20-E3 closes the write path going forward
    // (`SourceId` makes the absence inexpressible); this step repairs the rows
    // already on disk by stamping them with the reserved
    // `_legacy:pre-0.8.20`, after which an operator can erase them.
    //
    // THE GATE IS EXACT, LOAD-BEARING AND **NODE-ONLY**: on `canonical_nodes`
    // the predicate is `WHERE source_id IS NULL AND logical_id IS NULL`; on
    // `canonical_edges` it is `WHERE source_id IS NULL` alone. The asymmetry is
    // deliberate, and the reason is that the gate's rationale holds for one
    // table and not the other.
    //
    // The rationale comes from the TC-11 pin (CLOSED): a GOVERNED row — one
    // carrying a `logical_id` — is addressable in its own right, because `purge`
    // reaches it BY `logical_id`. Stamping it with a shared `_legacy:`
    // provenance would make it collateral of an
    // `excise_source('_legacy:pre-0.8.20')` call aimed at anonymous rows, which
    // is precisely the over-erasure the pin forbids. That argument is sound FOR
    // NODES: governed nodes keep NULL `source_id` by design, and that is not a
    // gap.
    //
    // It is FALSE FOR EDGES. `purge` resolves its lifecycle target exclusively
    // through `canonical_nodes` (`SELECT state FROM canonical_nodes WHERE
    // logical_id = ?1 AND superseded_at IS NULL`) and then erases edges by
    // ENDPOINT (`from_id`/`to_id`) — it never resolves an edge by edge
    // `logical_id`. An edge `logical_id` is only a SUPERSESSION identity; it
    // confers no purge-addressability whatsoever. Applying the node gate to
    // edges therefore left legacy edges with `source_id IS NULL AND logical_id
    // IS NOT NULL` skipped by this backfill (⇒ unreachable by
    // `excise_source`/`erase_source`) AND not purge-addressable (⇒ unreachable
    // by `purge`), so they were erasable by NO verb and could only disappear
    // incidentally when a connected node happened to be purged. That defeats
    // R-20-E8, whose entire purpose is that legacy NULL-provenance rows become
    // erasable. (codex §9 P1; `legacy_backfill_covers_governed_edges`.)
    //
    // Back-filling an edge's `source_id` does NOT touch the TC-11 pin: the pin
    // forbids populating `logical_id` on an existing row and forbids re-deriving
    // a stored row's id-space, and this writes neither.
    //
    // The pin's enforcing invariant is also respected: this statement READS
    // `logical_id` as its predicate and NEVER writes one. No row transitions
    // `logical_id` NULL -> NOT NULL, and no stored row's id-space is re-derived
    // (`s21_backfill_populates_no_logical_id` asserts both).
    //
    // Rows that already carry provenance are untouched (`source_id IS NULL`
    // half of the predicate), so caller-supplied ids are never overwritten.
    //
    // No accretion exemption marker: this is a pure data `UPDATE` with no
    // `CREATE TABLE` / `ADD COLUMN`, so the guard does not fire (cf. step 13).
    // One migration per release (I-6).
    Migration {
        step_id: 21,
        sql: "UPDATE canonical_nodes
                 SET source_id = '_legacy:pre-0.8.20'
               WHERE source_id IS NULL AND logical_id IS NULL;
              UPDATE canonical_edges
                 SET source_id = '_legacy:pre-0.8.20'
               WHERE source_id IS NULL;",
    },
    // Step 22 (0.8.20 Slice 10b) — R-20-NV node validity window, per
    // `dev/plans/plan-0.8.20.md` §3 (R-20-NV). Adds the two world-time validity
    // columns on `canonical_nodes`:
    //   `valid_from`  — inclusive lower bound of the window.
    //   `valid_until` — EXCLUSIVE upper bound of the window.
    // The interval is HALF-OPEN: `[valid_from, valid_until)`. A node is valid at
    // instant `t` iff `(valid_from IS NULL OR valid_from <= t) AND (valid_until
    // IS NULL OR valid_until > t)`. NULL means UNBOUNDED on that side, so
    // NULL/NULL is "valid for all time". This convention is stated once here and
    // is the same one `ReadView::valid_as_of` compiles to at every read site.
    //
    // **UNITS: INTEGER epoch SECONDS (UTC).** At the time this step shipped it
    // DELIBERATELY DIVERGED from `canonical_edges.t_valid`/`t_invalid` (step 14),
    // which were then ISO-8601 TEXT compared through `datetime(...)`. The
    // divergence was intentional and flagged rather than silently resolved:
    //   (a) the release contract for R-20-NV specifies INTEGER windows;
    //   (b) INTEGER windows are directly comparable/indexable with no `datetime()`
    //       conversion per row, so the validity conjunct stays sargable against
    //       `canonical_nodes_validity_idx`;
    //   (c) the node-validity instant is a BOUND PARAMETER (`:now` seam), never a
    //       `datetime('now')` SQL literal, so node validity is deterministically
    //       testable — whereas the EDGE path then still inlined `datetime('now')`.
    //
    // **RESOLVED by step 23 (TC-33, HITL-RATIFIED 2026-07-21).** The divergence
    // this step escalated is now CLOSED: the edge columns are INTEGER epoch
    // seconds too, and the edge read sites bind the same `:now` seam described in
    // (c). Reason (c)'s "the shipped EDGE path still inlines `datetime('now')`"
    // and the step-22 SQL comment's "which are unchanged" are both HISTORICAL as
    // of step 23 — the migration SQL string is left verbatim because applied SQL
    // text is not rewritten, and this Rust comment carries the correction.
    //
    // Existing rows get NULL/NULL on both columns (SQLite `ADD COLUMN` with no
    // DEFAULT back-fills NULL in place, no table rewrite), i.e. unbounded ⇒
    // always valid ⇒ EVERY pre-existing row's default-view visibility is
    // UNCHANGED (asserted by `s22_preexisting_rows_stay_visible_in_default_view`
    // and, at the engine level, by the R-20-NV suite). This step does NOT rewrite
    // vec0 / vector rows (eu7 no-op basis).
    //
    // Crash-safety + idempotence come from the runner, exactly as for step 20:
    // `apply_one` wraps the batch AND the `PRAGMA user_version` bump in a single
    // `BEGIN IMMEDIATE`/`COMMIT`, so a crash mid-step rolls back to 21 and the
    // step re-runs whole; and `migrate_with_event_sink` only applies steps with
    // `step_id > user_version`, so a completed step never re-runs (which matters
    // because `ALTER TABLE ... ADD COLUMN` has no `IF NOT EXISTS` form).
    // One migration per release (I-6). Additive `ADD COLUMN` (no DROP) → the
    // accretion guard REQUIRES the exemption marker.
    Migration {
        step_id: 22,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: R-20-NV node validity window (valid_from/valid_until INTEGER epoch-seconds on canonical_nodes; NULL = unbounded; half-open [valid_from, valid_until); deliberately INTEGER, diverging from the ISO-8601 TEXT canonical_edges.t_valid/t_invalid, which are unchanged)
              ALTER TABLE canonical_nodes ADD COLUMN valid_from INTEGER;
              ALTER TABLE canonical_nodes ADD COLUMN valid_until INTEGER;
              CREATE INDEX IF NOT EXISTS canonical_nodes_validity_idx
                  ON canonical_nodes(valid_from, valid_until)
                  WHERE superseded_at IS NULL AND state = 'active';",
    },
    // 0.8.20 Slice 15c (TC-33) — edge temporal representation → INTEGER epoch
    // seconds, closing the divergence step 22 deliberately flagged above.
    // HITL-RATIFIED 2026-07-21 (`dev/plans/plan-0.8.20.md` §9 decision 3):
    // `t_valid`/`t_invalid` are INTEGER epoch seconds in STORAGE and on the
    // GOVERNED SDK SURFACE; the BYO-LLM EXTRACTOR boundary keeps ISO-8601 and is
    // normalised engine-side with HARD REJECTION.
    //
    // **Why the CHECKs, and why NOT `NOT NULL`.** The failure mode this step
    // exists to remove is FAIL-OPEN. A NULL `t_invalid` means "still valid", so
    // an unparseable timestamp that coerces to NULL silently RESURRECTS an
    // invalidated edge. Under the old TEXT column the junk failed CLOSED by
    // accident (`datetime('junk')` → NULL ⇒ the disjunct is falsy ⇒ the row
    // vanished from every read); moving to INTEGER would INVERT that polarity
    // unless junk is made unstorable. So the invariant is STRUCTURAL — a
    // `typeof(...)` CHECK — not merely upheld by call sites (cf. TC-28, an
    // invariant held only by call sites; not repeated here).
    // `NOT NULL` would be WRONG: NULL legitimately means "still valid" and that
    // shipped semantic must survive. `typeof(x) = 'integer'` makes junk
    // unstorable while preserving NULL-means-still-valid.
    //
    // **NO DATA MIGRATION (HITL 2026-07-21).** SQLite cannot change a column's
    // type in place, and cannot add a CHECK via `ALTER TABLE`, so both INTEGER
    // affinity and the structural CHECKs require RECREATING the table. Per the
    // ruling this is a PLAIN RECREATE: existing `canonical_edges` rows DO NOT
    // SURVIVE. Nothing is staged, converted, backfilled, or re-inserted, and no
    // stored ISO-8601 value is converted. FathomDB is pre-1.0 beta and 0.8.20 is
    // a coordinated breaking pair — users do not carry data across it.
    //
    // **Two consequences that DO need handling** (neither is a data migration —
    // one clears derived state, the other preserves a monotonic counter):
    //
    //   1. `search_index_edges` is edge-derived and would be left holding FTS
    //      rows for edges that no longer exist. Every reader JOINs it back to
    //      `canonical_edges` so orphans are inert, but they are dead weight and
    //      are cleared here.
    //   1b. The VECTOR projection of the dropped edges is ALSO row-owned and
    //      must be removed — it is NOT inert (fix-6, codex §9 P1). It has two
    //      halves (see the engine's `ROW_OWNED_PROJECTIONS`, class `Vector`):
    //        - `_fathomdb_vector_rows` — the sidecar/registry table (created by
    //          migration step 6, so it ALWAYS exists here). Its dropped-edge
    //          rows are deleted BELOW, scoped to edge cursors read from
    //          `canonical_edges` while it still exists (it also holds NODE
    //          sidecar rows, which MUST survive — so this is a scoped DELETE,
    //          not a truncate like `search_index_edges`).
    //        - `vector_default` — the vec0 virtual table that actually feeds
    //          KNN candidate selection. It is created by the ENGINE's dim-aware
    //          `ensure_vector_partition` AFTER `migrate` returns, so on a fresh
    //          DB (and in the schema crate's own migration tests) it does not
    //          exist yet and referencing it in this SQL would fail the step. Its
    //          orphaned edge rows are therefore pruned by the ENGINE right after
    //          `ensure_vector_partition`, matched against the sidecar this step
    //          clears. These orphans are NOT "made harmless by (2)": (2) only
    //          stops cursor REUSE; an orphaned `vector_default` row (whose
    //          `canonical_edges` row is gone) still occupies a top-K KNN
    //          candidate slot and is then discarded at hydration, silently
    //          returning too few vector results on an upgraded DB.
    //   2. `load_next_cursor` takes MAX(write_cursor) across canonical_nodes /
    //      canonical_edges / operational_mutations / operational_state. Dropping
    //      the edge rows can LOWER that high-water mark, so freshly allocated
    //      cursors would REUSE values that stale `_fathomdb_projection_terminal`
    //      / `_fathomdb_vector_rows` / vec0 rows still key on — silently marking
    //      a brand-new row as already-projected, so it never gets indexed. The
    //      old maximum is therefore RESERVED into `_fathomdb_open_state` and
    //      `load_next_cursor` folds it in. This preserves NO user data; it keeps
    //      an identifier counter monotonic.
    //      The `HAVING` is load-bearing: a bare aggregate over an EMPTY
    //      `canonical_edges` still returns one row, whose `MAX` is NULL, which
    //      violates `_fathomdb_open_state.value NOT NULL` — i.e. without it the
    //      step fails on EVERY fresh database.
    //   3. `write_cursor` is a SINGLE global sequence shared across nodes AND
    //      edges, and `advance_projection_cursor` (engine) walks the readiness
    //      watermark forward ONE value at a time, ONLY while the next cursor has
    //      a `_fathomdb_projection_terminal` row. A body-bearing edge whose
    //      vector projection had NOT completed at upgrade has NO terminal row; if
    //      step 23 dropped it we would leave a cursor value with no terminal and
    //      no owning row, so the projection cursor STALLS PERMANENTLY at that gap
    //      — and because the sequence is shared this also freezes advancement
    //      past SURVIVING node projections (every upgraded DB's `wait_for_idle` /
    //      search-freshness wedges). So BEFORE the DROP — while `canonical_edges`
    //      still exists to read — a terminal is recorded for every edge cursor
    //      that lacks one. This is projection-cursor STATE bookkeeping, NOT data
    //      preservation: the edge rows still do not survive; we only reconcile
    //      the engine's cursor state machine so it does not dangle on cursors
    //      whose rows we correctly dropped. It is COMPLEMENTARY to (2): (2) stops
    //      cursor REUSE below the old high-water mark; (3) stops cursor STALL on
    //      the dropped cursors themselves. Both are needed.
    //      The state token is `'up_to_date'`, NOT `'superseded'`. The terminal
    //      table (step 7) carries `CHECK(state IN ('failed','up_to_date'))` and
    //      the writer is `INSERT OR IGNORE`; under SQLite, `OR IGNORE` SKIPS a
    //      CHECK-violating row and returns no error, so a `'superseded'` backfill
    //      would be SILENTLY DROPPED and the cursor would still stall (a vacuous
    //      green). `'up_to_date'` is the CHECK-valid, non-`'failed'` terminal
    //      that honestly means "nothing left to project here" for a deleted row,
    //      and `INSERT OR IGNORE` leaves any already-present terminal untouched
    //      (the write_cursor PRIMARY KEY conflict is ignored).
    //
    // The recreate restores the full step-1→22 column set IN ORDER (positional
    // `row.get(i)` sites depend on it) and all four indexes, which `DROP TABLE`
    // removes with the table.
    //
    // Crash-safety/idempotence are the runner's, as for steps 20/22: `apply_one`
    // wraps the batch AND the `PRAGMA user_version` bump in one `BEGIN
    // IMMEDIATE`, so a crash mid-step rolls back to 22 and the step re-runs
    // whole. `check_migration_accretion` does not fire (the SQL names both
    // `CREATE TABLE` and `DROP TABLE`), but the exemption marker is carried for
    // documentation, matching the convention of the surrounding steps.
    Migration {
        step_id: 23,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: TC-33 edge temporal representation → INTEGER epoch seconds (recreate canonical_edges with INTEGER t_valid/t_invalid + typeof CHECKs so junk is UNSTORABLE; NULL still means \"still valid\"). NO DATA MIGRATION (HITL 2026-07-21): existing edge rows do NOT survive and no stored ISO-8601 value is converted.
              INSERT OR REPLACE INTO _fathomdb_open_state(key, value)
                  SELECT 'tc33_reserved_write_cursor',
                         CAST(MAX(write_cursor) AS TEXT)
                  FROM canonical_edges
                  HAVING MAX(write_cursor) IS NOT NULL;
              DELETE FROM search_index_edges;
              -- fix-4 (TC-33): mark every edge cursor terminal BEFORE the DROP so
              -- the SHARED projection cursor can walk past rows this recreate
              -- removes; a pending edge (no terminal) would otherwise strand the
              -- cursor and freeze surviving node projections too. 'up_to_date' is
              -- the CHECK-valid token ('superseded' would be swallowed by
              -- OR IGNORE). Complementary to the reserved-high-water fix above.
              INSERT OR IGNORE INTO _fathomdb_projection_terminal(write_cursor, state)
                  SELECT write_cursor, 'up_to_date' FROM canonical_edges;
              -- fix-6 (TC-33): delete the dropped edges' VECTOR sidecar rows
              -- BEFORE the DROP, while canonical_edges still lists the edge
              -- cursors. Scoped to edge cursors — _fathomdb_vector_rows also
              -- holds NODE sidecar rows, which must survive. The vec0 table
              -- vector_default is engine-created (dim-aware) and may not exist
              -- here, so the engine prunes it to match right after
              -- ensure_vector_partition. This is the third row-owned-projection
              -- facet step 23 clears for every dropped edge (with the reserved
              -- high-water mark and the terminal backfill above). NO DATA
              -- MIGRATION: it deletes derived rows for already-dropped edges.
              DELETE FROM _fathomdb_vector_rows
                  WHERE write_cursor IN (SELECT write_cursor FROM canonical_edges);
              DROP TABLE canonical_edges;
              CREATE TABLE canonical_edges(
                  write_cursor INTEGER NOT NULL,
                  kind TEXT NOT NULL,
                  from_id TEXT NOT NULL,
                  to_id TEXT NOT NULL,
                  source_id TEXT,
                  logical_id TEXT,
                  superseded_at INTEGER,
                  body TEXT,
                  t_valid INTEGER CHECK (t_valid IS NULL OR typeof(t_valid) = 'integer'),
                  t_invalid INTEGER CHECK (t_invalid IS NULL OR typeof(t_invalid) = 'integer'),
                  confidence REAL,
                  extractor_model_id TEXT,
                  temporal_fallback INTEGER
              );
              CREATE INDEX IF NOT EXISTS canonical_edges_source_id_idx
                  ON canonical_edges(source_id);
              CREATE UNIQUE INDEX IF NOT EXISTS canonical_edges_logical_active_idx
                  ON canonical_edges(logical_id) WHERE superseded_at IS NULL;
              CREATE INDEX IF NOT EXISTS canonical_edges_from_id_idx
                  ON canonical_edges(from_id);
              CREATE INDEX IF NOT EXISTS canonical_edges_to_id_idx
                  ON canonical_edges(to_id);",
    },
    // 0.8.20 Slice 15d (R-20-PR / R-20-EAV) — the projection-registry EAV +
    // property-FTS substrate the declarative `configure_projections` verb
    // projects into. NET-NEW: before this step there is NO attribute/EAV store
    // and NO property-FTS (only `body`-FTS `search_index`/`search_index_v2` +
    // vector). Three tables:
    //
    //   1. `_fathomdb_projection_registry` — the DURABLE record of every declared
    //      `ProjectionSpec` (Q5: the engine `ProjectionSpec` is a DERIVED cache
    //      re-driven idempotently on boot; this table is what boot re-derive
    //      reads). `roles` is a JSON array of `ProjectionRole` (set semantics —
    //      dedup/membership, no order dependence). `fts_tokenizer` is non-NULL
    //      iff a `searchable→FTS` sub-target was declared; `vector_embedder` +
    //      `vector_declared` record the `searchable→vector` sub-object which is
    //      STORED here but NOT built in 15d (Slice 20 R-20-DR attaches
    //      `dense_readiness` onto exactly this `vector` sub-object — additive).
    //
    //   2. `canonical_attributes` — the EAV attribute store. A ROW-OWNED,
    //      rebuild-durable projection: each row is 1:1 with the owning canonical
    //      node's `write_cursor`, holds one declared attribute value at rest, and
    //      MUST die with that node (registered in `ROW_OWNED_PROJECTIONS` so
    //      `purge`/`excise_source` reach it — an unregistered content-storing
    //      table re-opens the Slice-5 `search_index_v2` leak class). The values
    //      are derived from the node `body` JSON (`$.<name>`), so the store is
    //      re-derivable from canonical state (CQRS drift answer). `filterable`
    //      queries hit the `(attr_name, attr_value)` composite index (cheap
    //      equality/range, same-transaction).
    //
    //   3. `property_search_index` — the property-FTS5 shadow of the attribute
    //      values (`searchable→FTS`, same-transaction). Also ROW-OWNED (keyed by
    //      `write_cursor UNINDEXED`, same shape as `search_index_edges`). Default
    //      tokenizer matches `body`-FTS (`porter unicode61 remove_diacritics 2`);
    //      a per-attr custom tokenizer is the ≥0.9.x multi-field FTS work and is
    //      recorded in the registry but not honoured here (graceful-graft later).
    //
    // NO DATA MIGRATION (HITL 2026-07-21): these steps define the new shape only.
    // Nothing is backfilled at migrate time — `configure_projections` backfills
    // per-declaration, and boot re-derive re-applies the persisted registry.
    //
    // Additive `CREATE TABLE` (no DROP) → the accretion guard REQUIRES the
    // exemption marker. Crash-safety/idempotence are the runner's: `apply_one`
    // wraps the batch + the `user_version` bump in one `BEGIN IMMEDIATE`.
    Migration {
        step_id: 24,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: R-20-PR/R-20-EAV projection-registry EAV + property-FTS substrate (net-new _fathomdb_projection_registry durable derived-cache + canonical_attributes row-owned EAV projection + property_search_index FTS5 property-FTS). NO DATA MIGRATION (HITL 2026-07-21): shape only, no backfill.
              CREATE TABLE _fathomdb_projection_registry(
                  name TEXT PRIMARY KEY,
                  roles TEXT NOT NULL,
                  fts_tokenizer TEXT,
                  vector_embedder TEXT,
                  vector_declared INTEGER NOT NULL DEFAULT 0
              );
              CREATE TABLE canonical_attributes(
                  write_cursor INTEGER NOT NULL,
                  attr_name TEXT NOT NULL,
                  attr_value TEXT
              );
              CREATE INDEX canonical_attributes_name_value_idx
                  ON canonical_attributes(attr_name, attr_value);
              CREATE INDEX canonical_attributes_cursor_idx
                  ON canonical_attributes(write_cursor);
              CREATE VIRTUAL TABLE property_search_index USING fts5(
                  attr_value,
                  attr_name UNINDEXED,
                  write_cursor UNINDEXED,
                  tokenize = 'porter unicode61 remove_diacritics 2'
              );",
    },
    // 0.8.21 Slice 45 — an additive durable encoding of the optional literal
    // nested-member source path for a projection declaration. `NULL` preserves
    // the legacy direct top-level lookup by projection name; a JSON array stores
    // every path segment exactly. Shape only: no canonical body rewrite and no
    // projection backfill happens during migration.
    Migration {
        step_id: 25,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: Slice-45 nested projection source declaration; additive registry column only, no data migration or canonical-body rewrite.
              ALTER TABLE _fathomdb_projection_registry ADD COLUMN source TEXT;",
    },
    // 0.8.22 Slice 19 — the FTS hydration paths join canonical rows by
    // `write_cursor`. The node partial active-state index cannot cover the
    // body-FTS LEFT JOIN's full state predicate, which retains `state IS NULL`
    // rows; edges had no cursor index at all.
    // These unconditional, non-unique B-trees preserve retrieval semantics and
    // are index-only, so the migration-accretion guard needs no exemption.
    Migration {
        step_id: 26,
        sql: "CREATE INDEX IF NOT EXISTS canonical_nodes_write_cursor_idx ON canonical_nodes(write_cursor);
              CREATE INDEX IF NOT EXISTS canonical_edges_write_cursor_idx ON canonical_edges(write_cursor);",
    },
    // 0.8.25 Slice 15 — immutable artifact revisions and exact single-source
    // provenance. Shape only: legacy canonical rows are deliberately not
    // backfilled and therefore cannot falsely claim complete provenance.
    Migration {
        step_id: 27,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: Slice-15 immutable revision/source-version/source-link registries; additive shape only, no legacy backfill or canonical-content rewrite.
              CREATE TABLE _fathomdb_artifact_revisions(
                  schema_version INTEGER NOT NULL CHECK(schema_version = 1),
                  revision_id TEXT PRIMARY KEY,
                  artifact_class TEXT NOT NULL CHECK(artifact_class IN ('node', 'edge')),
                  write_cursor INTEGER NOT NULL,
                  artifact_role TEXT NOT NULL
                      CHECK(artifact_role IN ('canonical_source', 'derived_semantic', 'legacy')),
                  completeness TEXT NOT NULL
                      CHECK(completeness IN ('complete', 'migrated_incomplete')),
                  UNIQUE(artifact_class, write_cursor)
              );
              CREATE TABLE _fathomdb_source_versions(
                  schema_version INTEGER NOT NULL CHECK(schema_version = 1),
                  source_id TEXT NOT NULL,
                  source_version_id TEXT NOT NULL,
                  source_revision_id TEXT NOT NULL UNIQUE,
                  PRIMARY KEY(source_id, source_version_id)
              );
              CREATE TABLE _fathomdb_source_links(
                  schema_version INTEGER NOT NULL CHECK(schema_version = 1),
                  artifact_revision_id TEXT PRIMARY KEY,
                  source_id TEXT NOT NULL,
                  source_version_id TEXT NOT NULL,
                  source_revision_id TEXT NOT NULL,
                  locator_kind TEXT NOT NULL CHECK(locator_kind IN ('whole_body', 'utf8_bytes')),
                  start_byte INTEGER,
                  end_byte INTEGER,
                  hash_algorithm TEXT NOT NULL CHECK(hash_algorithm = 'sha256'),
                  hash_digest TEXT NOT NULL,
                  CHECK(
                      (locator_kind = 'whole_body' AND start_byte IS NULL AND end_byte IS NULL)
                      OR
                      (locator_kind = 'utf8_bytes' AND start_byte IS NOT NULL AND end_byte IS NOT NULL)
                  )
              );",
    },
    // 0.8.25 Slice 20 — caller-named dependency registration over the
    // authoritative Slice 15 source-link relation. Shape only: registrations
    // are opt-in and existing source links are deliberately not backfilled.
    Migration {
        step_id: 28,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: Slice-20 dependency registry and independent generation; additive shape only, no source-link backfill or canonical-content rewrite.
              CREATE TABLE _fathomdb_source_dependencies(
                  schema_version INTEGER NOT NULL CHECK(schema_version = 1),
                  dependency_id TEXT PRIMARY KEY,
                  derived_revision_id TEXT NOT NULL UNIQUE,
                  registered_dependency_generation INTEGER NOT NULL
                      CHECK(registered_dependency_generation > 0)
              );
              CREATE INDEX _fathomdb_source_links_source_derived_idx
                  ON _fathomdb_source_links(source_revision_id, artifact_revision_id);
              INSERT INTO _fathomdb_open_state(key, value)
                  VALUES('_fathomdb_dependency_generation', '0');",
    },
    // 0.8.25 Slice 25 — terminal bounded actuation receipts and their
    // content-free reverse provenance index. Shape only: callers opt in to the
    // new API and no historical write is assigned a synthetic receipt.
    Migration {
        step_id: 29,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: Slice-25 terminal actuation receipts and reverse source-reference index; additive shape only, no historical receipt synthesis or canonical-content rewrite.
              CREATE TABLE _fathomdb_actuation_receipts(
                  operation_id TEXT PRIMARY KEY,
                  schema_version INTEGER NOT NULL CHECK(schema_version = 1),
                  request_sha256 TEXT,
                  operations_count INTEGER,
                  outcome TEXT NOT NULL CHECK(outcome IN (
                      'committed','committed_closure_pending','refused','erased'
                  )),
                  refused_operation_index INTEGER,
                  refused_field_path TEXT,
                  reason_codes_json TEXT NOT NULL,
                  affected_revision_ids_json TEXT NOT NULL,
                  resulting_write_boundary INTEGER,
                  resulting_dependency_generation INTEGER,
                  pending_projection_write_cursors_json TEXT NOT NULL,
                  closure_operation_ids_json TEXT NOT NULL,
                  CHECK(
                      (outcome = 'erased' AND request_sha256 IS NULL) OR
                      (outcome != 'erased' AND request_sha256 IS NOT NULL AND
                       length(request_sha256) = 64 AND
                       request_sha256 NOT GLOB '*[^0-9a-f]*')
                  ),
                  CHECK(
                      (outcome = 'erased' AND operations_count IS NULL) OR
                      (outcome != 'erased' AND operations_count BETWEEN 1 AND 128)
                  ),
                  CHECK(json_valid(reason_codes_json) AND json_type(reason_codes_json) = 'array'),
                  CHECK(json_valid(affected_revision_ids_json) AND json_type(affected_revision_ids_json) = 'array'),
                  CHECK(json_valid(pending_projection_write_cursors_json) AND json_type(pending_projection_write_cursors_json) = 'array'),
                  CHECK(json_valid(closure_operation_ids_json) AND json_type(closure_operation_ids_json) = 'array'),
                  CHECK(json_array_length(affected_revision_ids_json) <= 256),
                  CHECK(json_array_length(pending_projection_write_cursors_json) <= 128),
                  CHECK(json_array_length(closure_operation_ids_json) <= 128),
                  CHECK(
                      (outcome = 'refused' AND
                       json_array_length(reason_codes_json) = 1 AND
                       json_array_length(affected_revision_ids_json) = 0 AND
                       json_array_length(pending_projection_write_cursors_json) = 0 AND
                       json_array_length(closure_operation_ids_json) = 0 AND
                       (refused_operation_index IS NULL OR
                        (refused_operation_index >= 0 AND
                         refused_operation_index < operations_count)) AND
                       resulting_write_boundary IS NULL AND
                       resulting_dependency_generation IS NULL) OR
                      (outcome IN ('committed','committed_closure_pending') AND
                       json_array_length(reason_codes_json) = 0 AND
                       refused_operation_index IS NULL AND
                       refused_field_path IS NULL AND
                       resulting_write_boundary IS NOT NULL AND
                       resulting_write_boundary >= 0 AND
                       (resulting_dependency_generation IS NULL OR
                        resulting_dependency_generation > 0) AND
                       ((outcome = 'committed' AND
                         json_array_length(closure_operation_ids_json) = 0) OR
                        (outcome = 'committed_closure_pending' AND
                         json_array_length(closure_operation_ids_json) BETWEEN 1 AND 128))) OR
                      (outcome = 'erased' AND request_sha256 IS NULL AND
                       operations_count IS NULL AND
                       refused_operation_index IS NULL AND
                       refused_field_path IS NULL AND
                       json_array_length(reason_codes_json) = 0 AND
                       json_array_length(affected_revision_ids_json) = 0 AND
                       resulting_write_boundary IS NULL AND
                       resulting_dependency_generation IS NULL AND
                       json_array_length(pending_projection_write_cursors_json) = 0 AND
                       json_array_length(closure_operation_ids_json) = 0)
                  )
              );
              CREATE TABLE _fathomdb_actuation_receipt_source_refs(
                  operation_id TEXT NOT NULL,
                  schema_version INTEGER NOT NULL CHECK(schema_version = 1),
                  ref_kind TEXT NOT NULL CHECK(ref_kind IN (
                      'source_id','source_revision_id','artifact_revision_id'
                  )),
                  ref_value TEXT NOT NULL,
                  PRIMARY KEY(operation_id, ref_kind, ref_value)
              );
              CREATE INDEX _fathomdb_actuation_receipt_refs_reverse
                  ON _fathomdb_actuation_receipt_source_refs(
                      ref_kind, ref_value, operation_id
                  );
              CREATE TRIGGER _fathomdb_actuation_ref_owner_before_insert
                  BEFORE INSERT ON _fathomdb_actuation_receipt_source_refs
                  WHEN NOT EXISTS (
                      SELECT 1 FROM _fathomdb_actuation_receipts
                      WHERE operation_id = NEW.operation_id AND outcome != 'erased'
                  )
                  BEGIN
                      SELECT RAISE(ABORT, 'actuation receipt reference owner invalid');
              END;",
    },
    // 0.8.25 Slice 30 — content-free direct-dependency lifecycle closure
    // records. Shape only: existing dependencies remain valid and no closure
    // is synthesized for historical lifecycle events.
    Migration {
        step_id: 30,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: Slice-30 dependency closure state and checked sequence; additive shape only, no canonical-content rewrite or historical closure synthesis.
              INSERT INTO _fathomdb_open_state(key, value)
                  VALUES('_fathomdb_closure_sequence', '0');
              CREATE TABLE _fathomdb_dependency_closures(
                  schema_version INTEGER NOT NULL CHECK(schema_version = 1),
                  closure_operation_id TEXT PRIMARY KEY,
                  root_kind TEXT NOT NULL CHECK(root_kind IN (
                      'source_revision','source_bucket'
                  )),
                  root_value TEXT NOT NULL,
                  cause TEXT NOT NULL CHECK(cause IN (
                      'superseded','soft_deleted','purged','source_erased'
                  )),
                  effective_at_epoch_s INTEGER NOT NULL,
                  admitted_write_boundary INTEGER NOT NULL
                      CHECK(admitted_write_boundary >= 0),
                  admitted_dependency_generation INTEGER NOT NULL
                      CHECK(admitted_dependency_generation >= 0),
                  closure_sequence INTEGER NOT NULL UNIQUE
                      CHECK(closure_sequence > 0),
                  retry_fingerprint TEXT NOT NULL CHECK(
                      length(retry_fingerprint) = 64 AND
                      retry_fingerprint = lower(retry_fingerprint) AND
                      retry_fingerprint NOT GLOB '*[^0-9a-f]*'
                  ),
                  phase TEXT NOT NULL CHECK(phase IN (
                      'proving','at_rest_pending','complete','incomplete'
                  )),
                  affected_count INTEGER NOT NULL CHECK(affected_count > 0),
                  blocker_code TEXT CHECK(blocker_code IN (
                      'projection_state_unavailable','proof_unavailable',
                      'telemetry_redaction','wal_checkpoint'
                  )),
                  structural_proof_write_boundary INTEGER
                      CHECK(structural_proof_write_boundary >= 0),
                  proof_json TEXT CHECK(
                      proof_json IS NULL OR json_valid(proof_json)
                  ),
                  CHECK(
                      (phase = 'complete' AND blocker_code IS NULL AND
                       structural_proof_write_boundary IS NOT NULL AND
                       proof_json IS NOT NULL) OR
                      (phase = 'incomplete' AND blocker_code IS NOT NULL AND
                       ((cause IN ('purged','source_erased') AND
                         structural_proof_write_boundary IS NOT NULL AND
                         proof_json IS NOT NULL) OR
                        (cause IN ('superseded','soft_deleted') AND
                         structural_proof_write_boundary IS NULL AND
                         proof_json IS NULL))) OR
                      (phase = 'proving' AND blocker_code IS NULL AND
                       cause IN ('superseded','soft_deleted') AND
                       structural_proof_write_boundary IS NULL AND
                       proof_json IS NULL) OR
                      (phase = 'at_rest_pending' AND blocker_code IS NULL AND
                       cause IN ('purged','source_erased') AND
                       structural_proof_write_boundary IS NOT NULL AND
                       proof_json IS NOT NULL)
                  )
              );
              CREATE INDEX _fathomdb_dependency_closures_root
                  ON _fathomdb_dependency_closures(
                      root_kind, root_value, phase
                  );
              CREATE INDEX _fathomdb_dependency_closures_recovery
                  ON _fathomdb_dependency_closures(
                      phase, closure_sequence
                  );
              CREATE UNIQUE INDEX _fathomdb_dependency_closures_active_retry
                  ON _fathomdb_dependency_closures(retry_fingerprint)
                  WHERE phase != 'complete';",
    },
    // 0.8.25 Slice 35 — database-local frozen-read identity and the checked
    // generation covering every real table that owns search-visible state.
    // FTS5/vec0 virtual tables cannot carry triggers; their production writes
    // are transactionally coupled to one of these real owner/terminal tables.
    Migration {
        step_id: 31,
        sql: read_visibility_migration_sql!(
            ("cn", "canonical_nodes"),
            ("ce", "canonical_edges"),
            ("ar", "_fathomdb_artifact_revisions"),
            ("sv", "_fathomdb_source_versions"),
            ("sl", "_fathomdb_source_links"),
            ("sd", "_fathomdb_source_dependencies"),
            ("dc", "_fathomdb_dependency_closures"),
            ("pr", "_fathomdb_projection_registry"),
            ("ca", "canonical_attributes"),
            ("ps", "_fathomdb_projection_state"),
            ("pt", "_fathomdb_projection_terminal"),
            ("vk", "_fathomdb_vector_kinds"),
            ("vr", "_fathomdb_vector_rows"),
            ("ep", "_fathomdb_embedder_profiles"),
        ),
    },
    // 0.8.25 Slice 40 — identity and readiness authority for the one in-place
    // physical serving projection set. Additive shape only: existing records
    // and projection bytes are deliberately not assigned or rewritten here.
    Migration {
        step_id: 32,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: Slice-40 projection-generation identity, receipt correlation, and frozen-visibility triggers; additive shape only, no canonical or projection content migration.
              CREATE TABLE _fathomdb_projection_generations(
                  schema_version INTEGER NOT NULL CHECK(schema_version = 1),
                  generation_id TEXT PRIMARY KEY,
                  declaration_sha256 TEXT NOT NULL,
                  transition_boundary INTEGER NOT NULL CHECK(transition_boundary >= 0),
                  role TEXT NOT NULL CHECK(role IN ('serving','retired')),
                  origin TEXT NOT NULL CHECK(origin IN (
                      'fresh','legacy_unverified','configuration','rebuild'
                  )),
                  retired_boundary INTEGER CHECK(
                      retired_boundary IS NULL OR
                      (retired_boundary >= 0 AND retired_boundary >= transition_boundary)
                  ),
                  CHECK(
                      (role='serving' AND retired_boundary IS NULL) OR
                      (role='retired' AND retired_boundary IS NOT NULL)
                  )
              );
              CREATE UNIQUE INDEX _fathomdb_projection_one_serving
                  ON _fathomdb_projection_generations((1)) WHERE role='serving';
              CREATE TABLE _fathomdb_projection_generation_current(
                  singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
                  generation_id TEXT NOT NULL UNIQUE
                      REFERENCES _fathomdb_projection_generations(generation_id)
              );
              ALTER TABLE _fathomdb_actuation_receipts
                  ADD COLUMN projection_generation_id TEXT;
              CREATE TRIGGER _fathomdb_projection_generation_immutable
              BEFORE UPDATE ON _fathomdb_projection_generations
              WHEN OLD.role='retired'
                OR NEW.generation_id != OLD.generation_id
                OR NEW.schema_version != OLD.schema_version
                OR NEW.declaration_sha256 != OLD.declaration_sha256
                OR NEW.transition_boundary != OLD.transition_boundary
                OR NEW.origin != OLD.origin
                OR OLD.role != 'serving'
                OR NEW.role != 'retired'
                OR NEW.retired_boundary IS NULL
              BEGIN SELECT RAISE(ABORT, 'projection generation is immutable'); END;
              CREATE TRIGGER _fathomdb_projection_generation_retain
              BEFORE DELETE ON _fathomdb_projection_generations
              BEGIN SELECT RAISE(ABORT, 'projection generation history is retained'); END;
              CREATE TRIGGER _fathomdb_read_visibility_pg_ai
              AFTER INSERT ON _fathomdb_projection_generations
              BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE
                  WHEN generation=9223372036854775807
                  THEN RAISE(ABORT,'read visibility generation exhausted')
                  ELSE generation+1 END WHERE singleton=1; END;
              CREATE TRIGGER _fathomdb_read_visibility_pg_au
              AFTER UPDATE ON _fathomdb_projection_generations
              BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE
                  WHEN generation=9223372036854775807
                  THEN RAISE(ABORT,'read visibility generation exhausted')
                  ELSE generation+1 END WHERE singleton=1; END;
              CREATE TRIGGER _fathomdb_read_visibility_pg_ad
              AFTER DELETE ON _fathomdb_projection_generations
              BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE
                  WHEN generation=9223372036854775807
                  THEN RAISE(ABORT,'read visibility generation exhausted')
                  ELSE generation+1 END WHERE singleton=1; END;
              CREATE TRIGGER _fathomdb_read_visibility_pc_ai
              AFTER INSERT ON _fathomdb_projection_generation_current
              BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE
                  WHEN generation=9223372036854775807
                  THEN RAISE(ABORT,'read visibility generation exhausted')
                  ELSE generation+1 END WHERE singleton=1; END;
              CREATE TRIGGER _fathomdb_read_visibility_pc_au
              AFTER UPDATE ON _fathomdb_projection_generation_current
              BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE
                  WHEN generation=9223372036854775807
                  THEN RAISE(ABORT,'read visibility generation exhausted')
                  ELSE generation+1 END WHERE singleton=1; END;
              CREATE TRIGGER _fathomdb_read_visibility_pc_ad
              AFTER DELETE ON _fathomdb_projection_generation_current
              BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE
                  WHEN generation=9223372036854775807
                  THEN RAISE(ABORT,'read visibility generation exhausted')
                  ELSE generation+1 END WHERE singleton=1; END;",
    },
    // 0.8.25 Slice 45 — total keyset ordering for canonical and operational
    // state pages, plus frozen-read visibility for the operational authority.
    Migration {
        step_id: 33,
        sql: concat!("-- MIGRATION-ACCRETION-EXEMPTION: Slice-45 unique page indexes and O(1) branch-sensitive frozen visibility; additive shape only, no canonical or projection content migration.
              CREATE UNIQUE INDEX canonical_nodes_kind_cursor_page_idx
                  ON canonical_nodes(kind, write_cursor)
                  WHERE logical_id IS NOT NULL;
              CREATE UNIQUE INDEX operational_state_collection_cursor_page_idx
                  ON operational_state(collection_name, write_cursor);
              CREATE INDEX operational_state_write_cursor_idx
                  ON operational_state(write_cursor);
              CREATE INDEX _fathomdb_artifact_revisions_write_cursor_idx
                  ON _fathomdb_artifact_revisions(write_cursor);\n",
              read_visibility_nonce_upgrade_sql!(
                  ("cn", "canonical_nodes"),
                  ("ce", "canonical_edges"),
                  ("ar", "_fathomdb_artifact_revisions"),
                  ("sv", "_fathomdb_source_versions"),
                  ("sl", "_fathomdb_source_links"),
                  ("sd", "_fathomdb_source_dependencies"),
                  ("dc", "_fathomdb_dependency_closures"),
                  ("pr", "_fathomdb_projection_registry"),
                  ("ca", "canonical_attributes"),
                  ("ps", "_fathomdb_projection_state"),
                  ("pt", "_fathomdb_projection_terminal"),
                  ("vk", "_fathomdb_vector_kinds"),
                  ("vr", "_fathomdb_vector_rows"),
                  ("ep", "_fathomdb_embedder_profiles"),
                  ("pg", "_fathomdb_projection_generations"),
                  ("pc", "_fathomdb_projection_generation_current"),
                  ("oc", "operational_collections"),
                  ("os", "operational_state"),
              )
        ),
    },
    Migration {
        step_id: 34,
        sql: "-- MIGRATION-ACCRETION-EXEMPTION: 0.8.26 fresh-database-only release sentinel; content-free marker only, no historical row, schema, or projection change.\nSELECT 1;",
    },
    Migration {
        step_id: 35,
        sql: concat!("-- MIGRATION-ACCRETION-EXEMPTION: fresh-format-35 vector coverage; prior stores are refused before migration. No stored content is migrated.
              CREATE INDEX _fathomdb_vector_rows_cursor_idx ON _fathomdb_vector_rows(write_cursor);
              CREATE TABLE _fathomdb_vector_spans(
                  vector_rowid INTEGER PRIMARY KEY,
                  write_cursor INTEGER NOT NULL CHECK(write_cursor>0),
                  window_number INTEGER NOT NULL CHECK(window_number>=0),
                  byte_start INTEGER NOT NULL CHECK(byte_start>=0),
                  byte_end INTEGER,
                  body_length INTEGER NOT NULL CHECK(body_length>=0),
                  UNIQUE(write_cursor,window_number),
                  CHECK(byte_start<=body_length),
                  CHECK(byte_end IS NULL OR (byte_start<=byte_end AND byte_end<=body_length))
              );
              CREATE TRIGGER _fathomdb_vector_spans_mapping_delete
              AFTER DELETE ON _fathomdb_vector_rows
              BEGIN DELETE FROM _fathomdb_vector_spans WHERE vector_rowid=OLD.rowid; END;\n",
              "CREATE TRIGGER _fathomdb_read_visibility_vs_ai AFTER INSERT ON _fathomdb_vector_spans BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END,state_nonce=lower(hex(randomblob(32))) WHERE singleton=1; END;\nCREATE TRIGGER _fathomdb_read_visibility_vs_au AFTER UPDATE ON _fathomdb_vector_spans BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END,state_nonce=lower(hex(randomblob(32))) WHERE singleton=1; END;\nCREATE TRIGGER _fathomdb_read_visibility_vs_ad AFTER DELETE ON _fathomdb_vector_spans BEGIN UPDATE _fathomdb_read_visibility_state SET generation=CASE WHEN generation=9223372036854775807 THEN RAISE(ABORT,'read visibility generation exhausted') ELSE generation+1 END,state_nonce=lower(hex(randomblob(32))) WHERE singleton=1; END;\n"
        ),
    },
    Migration {
        step_id: 36,
        sql: "CREATE TABLE _fathomdb_erasure_requests(
                  ticket TEXT PRIMARY KEY NOT NULL,
                  idempotency_key TEXT UNIQUE NOT NULL,
                  payload TEXT NOT NULL CHECK(json_valid(payload)),
                  phase TEXT GENERATED ALWAYS AS (json_extract(payload,'$.status.phase')) STORED NOT NULL
                    CHECK(phase IN ('queued','executing','sanitizing','finalizing','complete','withdrawn_before_removal')),
                  CHECK(json_type(payload,'$.ticket')='text' AND json_extract(payload,'$.ticket') IS NOT NULL AND ticket=json_extract(payload,'$.ticket')),
                  CHECK(json_type(payload,'$.key')='text' AND json_extract(payload,'$.key') IS NOT NULL AND idempotency_key=json_extract(payload,'$.key'))
              );
              CREATE INDEX _fathomdb_erasure_requests_phase ON _fathomdb_erasure_requests(phase);
              INSERT INTO _fathomdb_open_state(key,value) VALUES('_fathomdb_physical_erasure_policy','autonomous');
              INSERT INTO _fathomdb_open_state(key,value) VALUES('_fathomdb_erasure_store',lower(hex(randomblob(16))));",
    },
    Migration {
        step_id: 37,
        sql: read_visibility_coalescing_upgrade_sql!(
            ("cn", "canonical_nodes"),
            ("ce", "canonical_edges"),
            ("ar", "_fathomdb_artifact_revisions"),
            ("sv", "_fathomdb_source_versions"),
            ("sl", "_fathomdb_source_links"),
            ("sd", "_fathomdb_source_dependencies"),
            ("dc", "_fathomdb_dependency_closures"),
            ("pr", "_fathomdb_projection_registry"),
            ("ca", "canonical_attributes"),
            ("ps", "_fathomdb_projection_state"),
            ("pt", "_fathomdb_projection_terminal"),
            ("vk", "_fathomdb_vector_kinds"),
            ("vr", "_fathomdb_vector_rows"),
            ("ep", "_fathomdb_embedder_profiles"),
            ("pg", "_fathomdb_projection_generations"),
            ("pc", "_fathomdb_projection_generation_current"),
            ("oc", "operational_collections"),
            ("os", "operational_state"),
            ("vs", "_fathomdb_vector_spans"),
        ),
    },
    Migration { step_id: 38, sql: STEP_38_SQL },
    Migration { step_id: 39, sql: STEP_39_SQL },
    Migration { step_id: 40, sql: STEP_40_SQL },
];

/// `_fathomdb_open_state` key under which step 23 reserved the pre-TC-33
/// `canonical_edges` write-cursor high-water mark.
///
/// Step 23 recreates `canonical_edges` (no data migration), which can LOWER the
/// `MAX(write_cursor)` the engine's cursor allocator derives from the canonical
/// tables. Reusing a cursor would collide with stale projection shadow rows that
/// still key on it, silently marking a new row as already-projected. The engine
/// folds this reserved value into its allocation so cursors stay monotonic.
pub const RESERVED_WRITE_CURSOR_KEY: &str = "tc33_reserved_write_cursor";

pub fn migrate(conn: &Connection) -> Result<MigrationReport, MigrationError> {
    migrate_with_steps(conn, MIGRATIONS)
}

pub fn migrate_with_steps(
    conn: &Connection,
    migrations: &[Migration],
) -> Result<MigrationReport, MigrationError> {
    migrate_with_event_sink(conn, migrations, |_| {})
}

pub fn migrate_with_event_sink(
    conn: &Connection,
    migrations: &[Migration],
    emit: impl FnMut(&MigrationStepReport),
) -> Result<MigrationReport, MigrationError> {
    migrate_with_options(conn, migrations, true, emit)
}

/// Apply `migrations` with explicit control over fresh-database
/// `PRAGMA auto_vacuum = INCREMENTAL` bootstrap (used by `fathomdb import`).
pub fn migrate_with_options(
    conn: &Connection,
    migrations: &[Migration],
    auto_vacuum_incremental: bool,
    mut emit: impl FnMut(&MigrationStepReport),
) -> Result<MigrationReport, MigrationError> {
    let before = user_version(conn)?;
    if before > SCHEMA_VERSION {
        return Err(MigrationError::IncompatibleSchemaVersion {
            seen: before,
            supported: SCHEMA_VERSION,
        });
    }

    let bootstrap_started = Instant::now();
    let schema_empty = schema_is_empty(conn)?;
    if before == 0 && schema_empty && auto_vacuum_incremental {
        conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")
            .map_err(|_| MigrationError::Storage { message: "could not set PRAGMA auto_vacuum" })?;
    }

    let mut current = before;
    let mut reports = Vec::new();

    let last_step_id = migrations.last().map(|m| m.step_id).unwrap_or(0);
    for migration in migrations.iter().filter(|migration| migration.step_id > before) {
        if migration.step_id != current.saturating_add(1) {
            return Err(MigrationError::Storage {
                message: "migration registry is not contiguous",
            });
        }

        let started = Instant::now();
        let record_bootstrap =
            before == 0 && migration.step_id == last_step_id && last_step_id >= 40;
        if let Err(_err) = apply_one(
            conn,
            migration,
            if record_bootstrap { Some(bootstrap_started) } else { None },
        ) {
            reports.push(MigrationStepReport {
                step_id: migration.step_id,
                duration_ms: Some(duration_ms(started)),
                failed: true,
            });
            emit(reports.last().expect("failed step report was just pushed"));
            let schema_version_current = user_version(conn).unwrap_or(current);
            return Err(MigrationError::MigrationError(MigrationFailureReport {
                schema_version_before: before,
                schema_version_current,
                migration_steps: reports,
            }));
        }

        current = migration.step_id;
        reports.push(MigrationStepReport {
            step_id: migration.step_id,
            duration_ms: Some(duration_ms(started)),
            failed: false,
        });
        emit(reports.last().expect("successful step report was just pushed"));
    }

    let after = user_version(conn)?;

    Ok(MigrationReport {
        schema_version_before: before,
        schema_version_after: after,
        migration_steps: reports,
    })
}

fn schema_is_empty(conn: &Connection) -> Result<bool, MigrationError> {
    let count: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type IN ('table', 'index', 'trigger', 'view')",
            [],
            |row| row.get(0),
        )
        .map_err(|_| MigrationError::Storage { message: "could not inspect sqlite_master" })?;
    Ok(count == 0)
}

fn table_exists_raw(conn: &Connection, table: &str) -> rusqlite::Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

fn record_bootstrap_ledger_row_in_tx(
    conn: &Connection,
    to_version: u32,
    total_duration_ms: u64,
) -> rusqlite::Result<()> {
    let applied_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let duration_i64 = i64::try_from(total_duration_ms).unwrap_or(i64::MAX);
    let checksum = compute_step_checksum_sha256("BOOTSTRAP", "", env!("CARGO_PKG_VERSION"));
    conn.execute(
        "INSERT OR IGNORE INTO _fathomdb_schema_migrations (
             to_version, from_version, step_id, step_checksum_sha256,
             applied_at_ms, fathomdb_version, backup_sha256, duration_ms, mode
         ) VALUES (?1, 0, 'BOOTSTRAP', ?2, ?3, ?4, NULL, ?5, 'bootstrap')",
        rusqlite::params![
            to_version,
            checksum,
            applied_at_ms,
            env!("CARGO_PKG_VERSION"),
            duration_i64,
        ],
    )?;
    Ok(())
}

fn apply_one(
    conn: &Connection,
    migration: &Migration,
    bootstrap_started: Option<Instant>,
) -> rusqlite::Result<()> {
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| {
        conn.execute_batch(migration.sql)?;
        if let Some(started) = bootstrap_started {
            if table_exists_raw(conn, "_fathomdb_schema_migrations")? {
                record_bootstrap_ledger_row_in_tx(conn, migration.step_id, duration_ms(started))?;
            }
        }
        conn.pragma_update(None, PRAGMA_USER_VERSION, migration.step_id)?;
        Ok(())
    })();

    match result {
        Ok(()) => conn.execute_batch("COMMIT"),
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

fn user_version(conn: &Connection) -> Result<u32, MigrationError> {
    conn.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
        .map_err(|_| MigrationError::Storage { message: "could not read schema version" })
}

fn duration_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrationAccretionError {
    pub offender: String,
}

impl Display for MigrationAccretionError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "migration accretion guard rejected {}", self.offender)
    }
}

impl std::error::Error for MigrationAccretionError {}

/// 0.8.20 Slice 25 (R-20-SUR) — rejection from the TC-11 `logical_id` pin.
///
/// Carries the offending migration's `name` (as `MigrationAccretionError` does)
/// PLUS the normalised offending `statement`, because a migration step is a
/// batch: naming the file alone would leave an author hunting for which of a
/// dozen statements tripped the guard.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrationLogicalIdPinError {
    /// The migration step / file name handed to the guard.
    pub offender: String,
    /// The single offending statement, comment-stripped, string-literal-elided,
    /// uppercased and whitespace-collapsed (the guard's normalised view).
    pub statement: String,
}

impl Display for MigrationLogicalIdPinError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "TC-11 logical_id pin rejected {}: a migration may never populate `logical_id` on an \
             existing canonical row — offending statement: {}",
            self.offender, self.statement
        )
    }
}

impl std::error::Error for MigrationLogicalIdPinError {}

/// The two canonical tables that carry the identity column the pin protects.
/// Uppercase because the guard compares against a normalised (uppercased) view.
const PINNED_IDENTITY_TABLES: [&str; 2] = ["CANONICAL_NODES", "CANONICAL_EDGES"];

/// The protected column, uppercased for the same reason.
const PINNED_IDENTITY_COLUMN: &str = "LOGICAL_ID";

/// 0.8.20 Slice 25 (R-20-SUR) — the **TC-11 pin's static migration guard**, and
/// the sibling of [`check_migration_accretion`].
///
/// # What it enforces
///
/// TC-11 pin A (HITL-ratified 2026-07-12; `dev/plans/plan-0.8.20.md` §2.1) rules
/// that anonymous / doc-seeded nodes stay `h:<content-hash>` **permanently** —
/// the anonymous-surrogate leg is CANCELLED, not deferred — and that enforcement
/// is "**no new column**": the record IS `canonical_nodes.logical_id`'s
/// null-ness. The invariant is therefore a PROHIBITION:
///
/// > No migration, backfill, or verb shall ever populate `logical_id` on an
/// > existing canonical row, and a stored row's id-space is NEVER re-derived.
///
/// This function is the migration half of that prohibition, checked STATICALLY —
/// before the SQL can ever run. Supplying a `logical_id` at WRITE time is what
/// makes a record governed; a migration is not a write time.
///
/// # Rejected shapes
///
/// On `canonical_nodes` / `canonical_edges` only:
///
/// - `UPDATE … SET … logical_id …` — the direct forward-mint;
/// - `INSERT`/`REPLACE … INTO …` that names `logical_id`, i.e. a recreate-and-copy
///   backfill (`SELECT COALESCE(logical_id, mint(…))`);
/// - `INSERT`/`REPLACE … INTO …` with NO explicit column list — it writes every
///   column, `logical_id` among them, without naming it;
/// - `ALTER TABLE … ADD COLUMN logical_id … DEFAULT …` — a default populates
///   every EXISTING row in one statement;
/// - `ALTER TABLE … RENAME … logical_id` — a rename turns an already-populated
///   column INTO the identity column with no write at all;
/// - `CREATE TRIGGER … logical_id …` — a deferred `UPDATE`;
/// - `CREATE TABLE …(… logical_id … DEFAULT …)` — same reasoning as `ADD COLUMN`;
/// - ANY of the write shapes above behind a leading `WITH … AS (…)` /
///   `WITH RECURSIVE …` CTE clause, which SQLite allows in FRONT of `UPDATE`,
///   `INSERT` and `DELETE` — see the keyword-independent catch-all below.
///
/// # Accepted shapes (the ladder already ships all four)
///
/// - DECLARING the column (`ALTER TABLE canonical_nodes ADD COLUMN logical_id
///   TEXT`, step 12) — declaration is not population;
/// - INDEXING it (`CREATE UNIQUE INDEX … ON canonical_nodes(logical_id) WHERE
///   superseded_at IS NULL`, steps 12/23);
/// - READING it as a PREDICATE (`WHERE source_id IS NULL AND logical_id IS
///   NULL`, step 21 — which writes only `source_id`);
/// - RE-DECLARING it in a `CREATE TABLE` recreate (step 23's TC-33 edge
///   recreate, which deliberately copies no rows).
///
/// # Deliberately conservative
///
/// The guard refuses any statement that WRITES INTO `logical_id` on a canonical
/// table, including a copy that would merely PRESERVE the value through a
/// table-recreate. Distinguishing "preserving copy" from "minting copy" needs
/// positional matching of an insert column list against a `SELECT` expression
/// list — fragile, and trivially gamed by the exact class of change the pin
/// exists to stop. A future recreate must follow step 23's shipped precedent
/// (declare the column; do not copy rows through it), or come back through the
/// HITL to change the pin itself.
///
/// Conservatism also decides the SCHEMA-QUALIFIED case: `main.canonical_nodes`,
/// `temp.canonical_nodes` and every quoted spelling of either half normalise to
/// the bare table name before the comparison, so qualifying the table is not an
/// escape. `main.canonical_nodes_old` is NOT the pinned table — the qualifier is
/// stripped, never widened into a substring match.
///
/// SQLite's `UPDATE OR <conflict-action> …` prefix is not an escape either. All
/// five actions (`ROLLBACK` / `ABORT` / `FAIL` / `IGNORE` / `REPLACE`, verified
/// against SQLite 3.45.1) sit BETWEEN the keyword and the table name, so the
/// clause is skipped — token-exactly, so a table genuinely named `or_ledger`
/// still reads as the table — before the comparison. The `INSERT`/`REPLACE` arm
/// anchors on ` INTO `, which the conflict clause precedes, so it never had the
/// hole.
///
/// The reverse error — over-rejection — is a real cost too, so table names are
/// matched by TOKEN, never by substring, on EVERY arm including the trigger one.
/// A `CREATE TRIGGER … ON canonical_nodes_backup` targets a different table and
/// is accepted; a trigger whose BODY writes `logical_id` on a real canonical
/// table is still rejected, because the trigger arm scans the whole fragment
/// (which, by the `;` split, carries the head AND the first body statement) for
/// a pinned table token, and later body statements are their own fragments.
///
/// Conservatism is also why the arms above are not the whole guard. Each of them
/// anchors on the statement's LEADING keyword, and SQLite's grammar puts an
/// optional `WITH …` CTE clause in front of `UPDATE` / `INSERT` / `DELETE`, so
/// `WITH x AS (SELECT 1) UPDATE canonical_nodes SET logical_id = …` (valid, and
/// verified running against SQLite 3.45.1) would match no arm at all. Rather
/// than teach the guard to skip balanced parentheses — a SQL parser by another
/// name — a keyword-INDEPENDENT catch-all runs FIRST and refuses any statement
/// that writes `logical_id` in an ASSIGNMENT position on a pinned table:
/// a ` SET ` clause naming the column while some token names a canonical table,
/// or an ` INTO ` target that IS a canonical table (naming the column, or
/// omitting the column list). Read positions — a `WHERE` predicate, an index
/// column list, a column declaration — are untouched, which is precisely what
/// keeps the four shipped accepts green. See
/// [`writes_pinned_identity_anywhere`], whose assignment half deliberately
/// over-rejects: after an arbitrary prefix the update TARGET cannot be located
/// without parsing, so merely MENTIONING a canonical table anywhere in a
/// statement that assigns `logical_id` is refused.
///
/// # No exemption escape hatch — deliberately
///
/// [`check_migration_accretion`] honours a `-- MIGRATION-ACCRETION-EXEMPTION: `
/// marker because accretion is a BUDGET an author may knowingly spend. The TC-11
/// pin is not a budget; it is TERMINAL-FOREVER. An escape hatch would defeat it,
/// so there is none: a marked offender is rejected identically to an unmarked
/// one. Changing the pin is an HITL decision, not a comment.
///
/// # Known limits (stated, not hidden)
///
/// This is a lexical guard, not a SQL parser. It normalises away comments and
/// string literals, unwraps `"…"` / `[…]` / `` `…` `` quoted identifiers, and
/// tightens whitespace around `.` so a schema qualifier is one token (SQLite
/// accepts `main . canonical_nodes`; verified against SQLite 3.45) — then it
/// splits on `;`. A `CREATE TRIGGER` body therefore splits into fragments: the
/// FIRST body statement stays glued to the `CREATE TRIGGER …` head (the split
/// point is the `;` that ends it) and is judged with the head by the trigger
/// arm's whole-fragment token scan; every LATER body statement is its own
/// fragment and is judged independently by the `UPDATE` / `INSERT` arms. It
/// cannot see through dynamically-built SQL, which migrations do not use
/// (`MIGRATIONS` holds `&'static str` literals).
///
/// A leading `WITH …` CTE is NOT among the limits — the keyword-independent
/// catch-all above closes that family. What remains open, stated plainly rather
/// than papered over, is **cross-statement table identity**: the guard judges
/// each `;`-separated statement ALONE and holds no model of which name refers to
/// which table over the course of a step. A migration that renames the pinned
/// table out of the way, writes `logical_id` under the new name, and renames it
/// back —
///
/// ```sql
/// ALTER TABLE canonical_nodes RENAME TO tmp_x;
/// UPDATE tmp_x SET logical_id = 'minted' WHERE logical_id IS NULL;
/// ALTER TABLE tmp_x RENAME TO canonical_nodes;
/// ```
///
/// — is therefore ACCEPTED, as is its sibling (`CREATE TABLE … AS SELECT …
/// 'minted' AS logical_id FROM canonical_nodes`, `DROP`, `RENAME TO
/// canonical_nodes`). Closing it means tracking table identity across
/// statements, which is a different guard, not a wider arm; it is recorded here
/// (and in the slice's reviewer record) as a KNOWN residual rather than silently
/// implied to be covered. Note that the second half of the TC-11 prohibition —
/// the runtime write path — is enforced elsewhere, so this guard being lexical
/// is not the pin's only defence.
pub fn check_migration_logical_id_pin(
    name: &str,
    sql: &str,
) -> Result<(), MigrationLogicalIdPinError> {
    for statement in normalized_statements(sql) {
        if statement_violates_logical_id_pin(&statement) {
            return Err(MigrationLogicalIdPinError { offender: name.to_string(), statement });
        }
    }
    Ok(())
}

/// Split `sql` into per-statement NORMALISED views: comments removed, string
/// literals elided to `''`, quoted identifiers unwrapped to bare ones,
/// uppercased, whitespace collapsed to single spaces.
///
/// Scanning is strictly left-to-right so precedence is correct: a `--` inside a
/// string literal is data, and a `'` inside a comment is prose.
fn normalized_statements(sql: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = sql.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        match c {
            // Line comment: drop to end of line (the newline becomes whitespace).
            '-' if chars.get(i + 1) == Some(&'-') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            // Block comment: drop to the closing delimiter.
            '/' if chars.get(i + 1) == Some(&'*') => {
                i += 2;
                while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
                current.push(' ');
            }
            // String literal: elide the contents (they can never be an
            // identifier). `''` inside a literal is an escaped quote.
            '\'' => {
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        if chars.get(i + 1) == Some(&'\'') {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                current.push_str("''");
            }
            // Quoted identifiers: UNWRAP them, so `"logical_id"` / `[logical_id]`
            // / `` `logical_id` `` are the same identifier to the guard that they
            // are to SQLite.
            '"' | '`' | '[' => {
                let close = if c == '[' { ']' } else { c };
                i += 1;
                while i < chars.len() && chars[i] != close {
                    current.push(chars[i].to_ascii_uppercase());
                    i += 1;
                }
                i += 1;
            }
            ';' => {
                statements.push(normalize_statement(&current));
                current.clear();
                i += 1;
            }
            _ => {
                current.push(c.to_ascii_uppercase());
                i += 1;
            }
        }
    }
    statements.push(normalize_statement(&current));
    statements.retain(|s| !s.is_empty());
    statements
}

/// The per-statement tail of the normalisation: collapse whitespace, then
/// tighten qualified names so a schema qualifier is ONE token.
fn normalize_statement(raw: &str) -> String {
    tighten_qualified_names(&collapse_whitespace(raw))
}

fn collapse_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Remove whitespace around `.` so `main . canonical_nodes` normalises to
/// `MAIN.CANONICAL_NODES`.
///
/// SQLite's tokenizer accepts whitespace around the qualifier dot (verified
/// against SQLite 3.45: `UPDATE main . t SET …` parses and targets `main.t`),
/// while the token extractors below cut at whitespace — so without this the
/// spaced spelling would extract the bare token `MAIN` and slip the pin.
/// Comments are already stripped and string literals already elided to `''` by
/// this point, so no `.` that survives here is data.
fn tighten_qualified_names(statement: &str) -> String {
    if !statement.contains('.') {
        return statement.to_string();
    }
    statement.split('.').map(str::trim).collect::<Vec<_>>().join(".")
}

/// Does one NORMALISED statement write into `logical_id` on a canonical table?
fn statement_violates_logical_id_pin(statement: &str) -> bool {
    let names_column = statement.contains(PINNED_IDENTITY_COLUMN);

    // FIRST, and independent of the leading keyword: the keyword-anchored arms
    // below all begin `statement.starts_with(…)`, and SQLite's grammar allows a
    // `WITH …` CTE clause in FRONT of UPDATE / INSERT / DELETE — so
    // `WITH x AS (SELECT 1) UPDATE canonical_nodes SET logical_id = …` runs the
    // forbidden backfill while starting with none of them. This catch-all closes
    // that whole family without a paren-matching CTE parser, and runs BEFORE the
    // arms because several of them `return false` early (a non-pinned UPDATE
    // target, say), which would otherwise shadow it.
    if writes_pinned_identity_anywhere(statement, names_column) {
        return true;
    }

    // A trigger is a deferred write; one that so much as mentions the identity
    // column AND names a canonical table — as its ON-target, or anywhere in the
    // first body statement, which the `;` split glues onto the head — is refused
    // whole. Later body statements split into their own fragments, which the
    // UPDATE / INSERT arms below catch independently.
    if statement.starts_with("CREATE") && statement.contains(" TRIGGER ") && names_column {
        return mentions_pinned_table(statement);
    }

    if statement.starts_with("UPDATE") {
        let Some(table) = update_target_table(statement) else { return false };
        if !is_pinned_table(&table) {
            return false;
        }
        // Only the SET clause assigns. Reading `logical_id` in a WHERE predicate
        // (step 21) is explicitly legitimate.
        return set_clause(statement).is_some_and(|clause| clause.contains(PINNED_IDENTITY_COLUMN));
    }

    if statement.starts_with("INSERT") || statement.starts_with("REPLACE") {
        let Some((table, rest)) = table_after_into(statement) else { return false };
        if !is_pinned_table(&table) {
            return false;
        }
        // Naming the column anywhere in an insert into a canonical table is a
        // backfill; a MISSING column list writes every column, identity included.
        return names_column || !rest.trim_start().starts_with('(');
    }

    if statement.starts_with("ALTER") {
        let Some(table) = token_after(statement, "ALTER TABLE ") else { return false };
        if !is_pinned_table(&table) || !names_column {
            return false;
        }
        // Declaring the column bare is how step 12 shipped it. A DEFAULT
        // populates every existing row; a RENAME conscripts a populated one.
        return statement.contains("DEFAULT") || statement.contains("RENAME");
    }

    if statement.starts_with("CREATE") && statement.contains(" TABLE ") {
        let Some(table) = token_after(statement, " TABLE ") else { return false };
        // A recreate may DECLARE the column (step 23 does); it may not default it.
        return is_pinned_table(&table) && names_column && statement.contains("DEFAULT");
    }

    false
}

/// The keyword-INDEPENDENT catch-all: does `statement` write `logical_id` on a
/// pinned table ANYWHERE, whatever it starts with?
///
/// Every other arm anchors on the leading keyword, so any prefix that displaces
/// it — SQLite's optional `WITH …` / `WITH RECURSIVE …` CTE clause is the one
/// that actually exists, and it is legal in front of `UPDATE`, `INSERT` and
/// `DELETE` — slips them all. Parsing CTE parentheses to find the real head
/// keyword would be a SQL parser; the pin is TERMINAL-FOREVER and its stated
/// stance is that over-rejection is a cost worth paying and under-rejection is
/// not, so this fires on WRITE POSITION instead of on statement shape:
///
/// - an assignment: the ` SET ` clause (up to `WHERE` / `FROM` / `RETURNING`)
///   names `logical_id`, and SOME token of the statement is a pinned table;
/// - an insert target: the table after ` INTO ` is pinned, and the statement
///   either names `logical_id` or omits the column list (which writes every
///   column, identity included) — the same rule the `INSERT` arm applies.
///
/// READ positions are deliberately untouched, which is exactly what keeps the
/// four shipped accepts green: a `WHERE … logical_id IS NULL` predicate (step
/// 21, which writes only `source_id`), an index column list (steps 12/23), a
/// bare `ADD COLUMN logical_id TEXT` declaration (step 12) and a `CREATE TABLE`
/// re-declaration (step 23) all name the column without assigning to it. The
/// insert half checks the TARGET table, not mere mention, so step 23's
/// `INSERT … INTO _fathomdb_open_state … SELECT … FROM canonical_edges` — which
/// reads a pinned table — stays accepted.
///
/// The assignment half is deliberately coarser than the `UPDATE` arm: it asks
/// only whether a pinned table is MENTIONED, because after an arbitrary prefix
/// the update target cannot be located token-wise without parsing. So
/// `WITH x AS (SELECT 1 FROM canonical_nodes) UPDATE other SET logical_id = …`
/// is refused too. That is over-rejection by design, and cheap to work around
/// honestly (don't name a canonical table in the CTE); the reverse mistake is
/// not recoverable.
fn writes_pinned_identity_anywhere(statement: &str, names_column: bool) -> bool {
    if names_column
        && mentions_pinned_table(statement)
        && set_clause(statement).is_some_and(|clause| clause.contains(PINNED_IDENTITY_COLUMN))
    {
        return true;
    }
    table_after_into(statement).is_some_and(|(table, rest)| {
        is_pinned_table(&table) && (names_column || !rest.trim_start().starts_with('('))
    })
}

/// The bare table name from a possibly schema-qualified token.
///
/// SQLite resolves `main.canonical_nodes` (or `temp.canonical_nodes`, or any
/// quoted spelling of either half — the normaliser has already unwrapped those)
/// to the SAME pinned table as the bare name, so the qualifier is stripped
/// before the comparison. SQLite permits at most ONE qualifier, so the part
/// after the dot is the table name. This is a STRIP, not a widening to a
/// substring match: `main.canonical_nodes_old` is still a different table.
fn bare_table_name(token: &str) -> &str {
    token.rsplit_once('.').map_or(token, |(_, table)| table)
}

fn is_pinned_table(token: &str) -> bool {
    PINNED_IDENTITY_TABLES.contains(&bare_table_name(token))
}

/// Does any IDENTIFIER TOKEN of `statement` name a pinned canonical table?
///
/// Token-based, never a substring: `canonical_nodes_backup` is a DIFFERENT
/// table, and a `contains` test would conscript every lookalike name into the
/// pin — rejecting legitimate backup/recreate scaffolding. The statement is cut
/// on every character that cannot appear in an identifier, keeping `.` so a
/// schema qualifier stays one token for [`is_pinned_table`] to strip.
///
/// Used by the trigger arm, whose target table can sit anywhere in the head
/// (`… ON <table> …`), and which — because the `;` split glues the FIRST body
/// statement onto the head — must also see a table named inside that body.
fn mentions_pinned_table(statement: &str) -> bool {
    statement
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .any(is_pinned_table)
}

/// SQLite's five `UPDATE OR <conflict-action>` / `INSERT OR <conflict-action>`
/// spellings (verified against SQLite 3.45.1).
const SQLITE_CONFLICT_ACTIONS: [&str; 5] = ["ROLLBACK", "ABORT", "FAIL", "IGNORE", "REPLACE"];

/// The target table of an `UPDATE`, skipping SQLite's optional conflict clause.
///
/// `UPDATE OR REPLACE canonical_nodes SET logical_id = …` is a valid, running
/// backfill; the conflict action sits BETWEEN the keyword and the table name, so
/// taking the first token after `UPDATE ` yields `OR` and the pin is bypassed.
/// The skip is token-EXACT (the action must be a whole token followed by a
/// space), so a table actually named `or_ledger` is still read as the table.
///
/// The `INSERT`/`REPLACE` arm needs no equivalent: it anchors on ` INTO `, which
/// the conflict clause precedes (`INSERT OR IGNORE INTO canonical_nodes …`).
fn update_target_table(statement: &str) -> Option<String> {
    let mut rest = statement.strip_prefix("UPDATE ")?;
    if let Some(after_or) = rest.strip_prefix("OR ") {
        if let Some(after_action) = SQLITE_CONFLICT_ACTIONS
            .iter()
            .find_map(|action| after_or.strip_prefix(*action)?.strip_prefix(' '))
        {
            rest = after_action;
        }
    }
    first_token(rest)
}

/// The first identifier token after `marker`, cut at whitespace or `(`.
fn token_after(statement: &str, marker: &str) -> Option<String> {
    first_token(statement.split_once(marker)?.1)
}

/// The leading identifier token of `rest`, cut at whitespace, `(` or `,`.
fn first_token(rest: &str) -> Option<String> {
    let token: String =
        rest.chars().take_while(|c| !c.is_whitespace() && *c != '(' && *c != ',').collect();
    (!token.is_empty()).then_some(token)
}

/// `(table, remainder-after-the-table-name)` for an `INSERT`/`REPLACE … INTO …`.
fn table_after_into(statement: &str) -> Option<(String, String)> {
    let rest = statement.split_once(" INTO ")?.1;
    let table: String =
        rest.chars().take_while(|c| !c.is_whitespace() && *c != '(' && *c != ',').collect();
    (!table.is_empty()).then(|| (table.clone(), rest[table.len()..].to_string()))
}

/// The assignment half of an `UPDATE`: everything between ` SET ` and the first
/// clause keyword that ends it.
fn set_clause(statement: &str) -> Option<&str> {
    let after_set = statement.split_once(" SET ")?.1;
    let end = [" WHERE ", " FROM ", " RETURNING "]
        .iter()
        .filter_map(|kw| after_set.find(kw))
        .min()
        .unwrap_or(after_set.len());
    Some(&after_set[..end])
}

pub fn check_migration_accretion(name: &str, sql: &str) -> Result<(), MigrationAccretionError> {
    // Strip comments and string literals via `normalized_statements` so
    // `-- DROP TABLE fake;` in a comment cannot bypass the accretion guard.
    let stmts = normalized_statements(sql);
    let adds_schema =
        stmts.iter().any(|stmt| stmt.contains("CREATE TABLE") || stmt.contains("ADD COLUMN"));
    let names_removal =
        stmts.iter().any(|stmt| stmt.contains("DROP TABLE") || stmt.contains("DROP COLUMN"));
    let has_exemption = sql.contains("-- MIGRATION-ACCRETION-EXEMPTION: ");

    if adds_schema && !names_removal && !has_exemption {
        return Err(MigrationAccretionError { offender: name.to_string() });
    }

    Ok(())
}

/// First migration step where the accretion guard is enforced in `lint_migrations`
/// (historical shipped steps `<= 37` are immutable and grandfathered; every step
/// `>= 38` in `MIGRATIONS` and every entry in `UPGRADE_STEPS` is strictly checked).
const ACCRETION_GUARD_START_STEP: u32 = 38;

/// Steps `<= 39` are grandfathered for `INSERT...SELECT` in `SM-AC-15`;
/// steps `> 39` require explicit `-- MIGRATION-INSERT-SELECT-ALLOW: <reason>`.
const INSERT_SELECT_GRANDFATHER_MAX_STEP: u32 = 39;

/// Comprehensive Rust-backed migration linter (`SM-AC-15`).
///
/// Enforces:
/// (a) step contiguity (`1..=SCHEMA_VERSION` and `UPGRADE_STEPS` contiguity
///     ending at `SCHEMA_VERSION`), non-vacuous `step_checksum_sha256`, and
///     exact SQL equality between `MIGRATIONS[to_version - 1]` and `UPGRADE_STEPS`;
/// (b) `TC-11` `check_migration_logical_id_pin` across every migration and step;
/// (c) accretion/exemption discipline on steps `>= 38` (using comment-stripped SQL);
/// (d) explicit `-- MIGRATION-INSERT-SELECT-ALLOW:` allowlisting on any
///     `INSERT/REPLACE ... SELECT` in steps `> 39`.
pub fn lint_migrations(
    migrations: &[Migration],
    upgrade_steps: &[StepMetadata],
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();

    if migrations.is_empty() {
        errors.push("MIGRATIONS must not be empty".to_string());
    } else {
        for (idx, m) in migrations.iter().enumerate() {
            let expected = u32::try_from(idx + 1).unwrap_or(u32::MAX);
            let label = format!("MIGRATIONS[step {}]", m.step_id);
            if m.step_id != expected {
                errors.push(format!(
                    "{label}: non-contiguous step_id (expected {expected}, got {})",
                    m.step_id
                ));
            }
            if let Err(err) = check_migration_logical_id_pin(&label, m.sql) {
                errors.push(format!("{label}: {err}"));
            }
            if m.step_id >= ACCRETION_GUARD_START_STEP {
                if let Err(err) = check_migration_accretion(&label, m.sql) {
                    errors.push(format!("{label}: {err}"));
                }
            }
            if m.step_id > INSERT_SELECT_GRANDFATHER_MAX_STEP
                && sql_has_unallowlisted_insert_select(m.sql)
            {
                errors.push(format!(
                    "{label}: INSERT...SELECT in step > {INSERT_SELECT_GRANDFATHER_MAX_STEP} requires explicit `-- MIGRATION-INSERT-SELECT-ALLOW:` annotation"
                ));
            }
        }
        if let Some(last) = migrations.last() {
            if last.step_id != SCHEMA_VERSION {
                errors.push(format!(
                    "MIGRATIONS ends at step {} but SCHEMA_VERSION is {SCHEMA_VERSION}",
                    last.step_id
                ));
            }
        }
    }

    if upgrade_steps.is_empty() {
        errors.push("UPGRADE_STEPS must not be empty".to_string());
    } else {
        for (idx, step) in upgrade_steps.iter().enumerate() {
            let label = format!(
                "UPGRADE_STEPS[{} -> {} ({})]",
                step.from_version, step.to_version, step.id
            );
            if step.id.trim().is_empty() {
                errors.push(format!("{label}: id must not be empty"));
            }
            if step.to_version != step.from_version.saturating_add(1) {
                errors.push(format!("{label}: to_version must equal from_version + 1"));
            }
            if idx > 0 {
                let prev = &upgrade_steps[idx - 1];
                if prev.to_version != step.from_version {
                    errors.push(format!(
                        "{label}: gap after previous step {} -> {}",
                        prev.from_version, prev.to_version
                    ));
                }
            }
            if step.sql.trim().is_empty() && step.rust_apply_version_tag.trim().is_empty() {
                errors.push(format!(
                    "{label}: rust_apply_version_tag is required when sql is empty (non-vacuous checksum)"
                ));
            }
            let expected_sha =
                compute_step_checksum_sha256(step.id, step.sql, step.rust_apply_version_tag);
            if step.step_checksum_sha256 != expected_sha {
                errors.push(format!(
                    "{label}: step_checksum_sha256 mismatch (pinned={}, computed={expected_sha})",
                    step.step_checksum_sha256
                ));
            }
            if let Some(m) = migrations.iter().find(|m| m.step_id == step.to_version) {
                if m.sql != step.sql {
                    errors.push(format!(
                        "{label}: UPGRADE_STEPS sql diverges from MIGRATIONS[step {}]",
                        step.to_version
                    ));
                }
            }
            if let Err(err) = check_migration_logical_id_pin(&label, step.sql) {
                errors.push(format!("{label}: {err}"));
            }
            if let Err(err) = check_migration_accretion(&label, step.sql) {
                errors.push(format!("{label}: {err}"));
            }
            if step.to_version > INSERT_SELECT_GRANDFATHER_MAX_STEP
                && sql_has_unallowlisted_insert_select(step.sql)
            {
                errors.push(format!(
                    "{label}: INSERT...SELECT in step > {INSERT_SELECT_GRANDFATHER_MAX_STEP} requires explicit `-- MIGRATION-INSERT-SELECT-ALLOW:` annotation"
                ));
            }
        }
        if let Some(last) = upgrade_steps.last() {
            if last.to_version != SCHEMA_VERSION {
                errors.push(format!(
                    "UPGRADE_STEPS ends at {} but SCHEMA_VERSION is {SCHEMA_VERSION}",
                    last.to_version
                ));
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Split raw SQL into statement slices without splitting on `;` inside line
/// comments (`-- ...`), block comments (`/* ... */`), or single/double-quoted
/// literals.
fn split_raw_sql_statements(sql: &str) -> Vec<&str> {
    let bytes = sql.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'-' if i + 1 < bytes.len() && bytes[i + 1] == b'-' => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            b'\'' | b'"' | b'`' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == quote {
                        if i + 1 < bytes.len() && bytes[i + 1] == quote {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            b'[' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                i = (i + 1).min(bytes.len());
            }
            b';' => {
                out.push(&sql[start..i]);
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < bytes.len() {
        out.push(&sql[start..]);
    }
    out
}

fn contains_sql_keyword(stmt: &str, keyword: &str) -> bool {
    let bytes = stmt.as_bytes();
    let kw = keyword.as_bytes();
    if kw.len() > bytes.len() {
        return false;
    }
    for i in 0..=bytes.len() - kw.len() {
        if &bytes[i..i + kw.len()] == kw {
            let left_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let right_idx = i + kw.len();
            let right_ok = right_idx == bytes.len()
                || !(bytes[right_idx].is_ascii_alphanumeric() || bytes[right_idx] == b'_');
            if left_ok && right_ok {
                return true;
            }
        }
    }
    false
}

fn sql_has_unallowlisted_insert_select(sql: &str) -> bool {
    for raw_stmt in split_raw_sql_statements(sql) {
        if raw_stmt.contains("-- MIGRATION-INSERT-SELECT-ALLOW:") {
            continue;
        }
        for stmt in normalized_statements(raw_stmt) {
            let is_write = stmt.starts_with("INSERT")
                || stmt.starts_with("REPLACE")
                || (stmt.starts_with("WITH")
                    && (contains_sql_keyword(&stmt, "INSERT")
                        || contains_sql_keyword(&stmt, "REPLACE")))
                || (stmt.starts_with("CREATE TRIGGER")
                    && (contains_sql_keyword(&stmt, "INSERT")
                        || contains_sql_keyword(&stmt, "REPLACE")));
            if is_write && contains_sql_keyword(&stmt, "SELECT") {
                return true;
            }
        }
    }
    false
}
