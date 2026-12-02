use std::fmt::{Display, Formatter};

#[cfg(feature = "operator")]
use std::collections::{BTreeMap, BTreeSet};

#[cfg(feature = "operator")]
use rusqlite::types::ValueRef;
#[cfg(feature = "operator")]
use rusqlite::{Connection, OptionalExtension};

#[cfg(feature = "operator")]
use sha2::{Digest, Sha256};

#[cfg(feature = "operator")]
use crate::write_commit::load_next_cursor;
#[cfg(feature = "operator")]
use crate::write_commit::{next_active_node_scope, other_active_node_scope_exists};
#[cfg(feature = "operator")]
use crate::{current_epoch_seconds, Engine, EngineError};

#[cfg(feature = "operator")]
mod streaming;

const SCHEMA_VERSION: u32 = 1;
const MAX_WORK_UNITS: u32 = 10_000;
const MAX_FINDINGS: u32 = 100;
#[cfg(feature = "operator")]
const FIRST_SQLITE_ROWID: i64 = i64::MIN;

#[cfg(feature = "operator")]
const NODE_BODY_OWNER_QUERY: &str =
    "SELECT n.write_cursor,r.revision_id,n.body,n.kind FROM canonical_nodes n \
     INDEXED BY canonical_nodes_write_cursor_idx \
     LEFT JOIN _fathomdb_artifact_revisions r \
       ON r.scope=n.scope AND r.artifact_class='node' AND r.write_cursor=n.write_cursor \
     WHERE n.write_cursor>?1 ORDER BY n.write_cursor LIMIT ?2";
#[cfg(feature = "operator")]
const EDGE_BODY_OWNER_QUERY: &str =
    "SELECT e.write_cursor,r.revision_id,e.body,e.kind,e.superseded_at,e.t_invalid,e.properties \
     FROM canonical_edges e \
     INDEXED BY canonical_edges_write_cursor_idx \
     LEFT JOIN _fathomdb_artifact_revisions r \
       ON r.scope=e.scope AND r.artifact_class='edge' AND r.write_cursor=e.write_cursor \
     WHERE e.write_cursor>?1 ORDER BY e.write_cursor LIMIT ?2";
#[cfg(feature = "operator")]
const EDGE_ENDPOINT_OWNER_QUERY: &str =
    "SELECT e.write_cursor,e.scope,e.from_id,e.to_id,e.superseded_at \
     FROM canonical_edges e \
     INDEXED BY canonical_edges_write_cursor_idx \
     WHERE e.write_cursor>?1 ORDER BY e.write_cursor LIMIT ?2";
#[cfg(feature = "operator")]
const SEARCH_V1_MEMBER_QUERY: &str = "SELECT rowid,write_cursor,body,kind FROM search_index \
     WHERE rowid>=?1 ORDER BY rowid LIMIT ?2";
#[cfg(feature = "operator")]
const SEARCH_V2_MEMBER_QUERY: &str = "SELECT rowid,write_cursor,body,kind FROM search_index_v2 \
     WHERE rowid>=?1 ORDER BY rowid LIMIT ?2";
#[cfg(feature = "operator")]
const EDGE_SEARCH_MEMBER_QUERY: &str =
    "SELECT rowid,write_cursor,body,kind FROM search_index_edges \
     WHERE rowid>=?1 ORDER BY rowid LIMIT ?2";
#[cfg(feature = "operator")]
const ATTRIBUTE_MEMBER_QUERY: &str =
    "SELECT rowid,write_cursor,attr_name,attr_value FROM canonical_attributes \
     WHERE rowid>=?1 ORDER BY rowid LIMIT ?2";
#[cfg(feature = "operator")]
const PROPERTY_MEMBER_QUERY: &str =
    "SELECT rowid,write_cursor,attr_name,attr_value FROM property_search_index \
     WHERE rowid>=?1 ORDER BY rowid LIMIT ?2";
#[cfg(feature = "operator")]
const PROPERTY_VALUE_MEMBER_QUERY: &str =
    "SELECT entity_class,write_cursor,attr_name,value_type,text_val,num_val,bool_val \
     FROM canonical_property_values WHERE entity_class>=?1 \
     ORDER BY entity_class,write_cursor,attr_name LIMIT ?2";
#[cfg(feature = "operator")]
const ATTRIBUTE_OWNER_QUERY: &str =
    "SELECT n.write_cursor,r.revision_id,n.body,n.properties,n.state,n.superseded_at \
     FROM canonical_nodes n \
     INDEXED BY canonical_nodes_write_cursor_idx \
     LEFT JOIN _fathomdb_artifact_revisions r \
       ON r.scope=n.scope AND r.artifact_class='node' AND r.write_cursor=n.write_cursor \
     WHERE n.write_cursor>?1 ORDER BY n.write_cursor LIMIT ?2";
#[cfg(feature = "operator")]
const DENSE_TERMINAL_MEMBER_QUERY: &str =
    "SELECT rowid,write_cursor FROM _fathomdb_projection_terminal \
     WHERE rowid>=?1 ORDER BY rowid LIMIT ?2";
#[cfg(feature = "operator")]
const DENSE_SIDECAR_MEMBER_QUERY: &str = "SELECT rowid,write_cursor FROM _fathomdb_vector_rows \
     WHERE rowid>=?1 ORDER BY rowid LIMIT ?2";
#[cfg(feature = "operator")]
const DENSE_SPAN_MEMBER_QUERY: &str = "SELECT vector_rowid,write_cursor FROM _fathomdb_vector_spans WHERE vector_rowid>=?1 ORDER BY vector_rowid LIMIT ?2";
#[cfg(feature = "operator")]
const DENSE_VECTOR_MEMBER_QUERY: &str =
    "SELECT rowid,rowid FROM vector_default WHERE rowid>=?1 LIMIT ?2";
#[cfg(feature = "operator")]
const CURRENT_GENERATION_QUERY: &str =
    "SELECT c.generation_id,g.schema_version,g.role,g.retired_boundary,g.transition_boundary,\
            g.declaration_sha256 \
     FROM _fathomdb_projection_generation_current c \
     CROSS JOIN _fathomdb_projection_generations g ON g.generation_id=c.generation_id \
     WHERE c.singleton>?1 LIMIT ?2";
#[cfg(feature = "operator")]
const RECEIPT_GUARD_QUERY: &str = "SELECT rowid, \
            typeof(operation_id)='text' \
              AND length(CAST(operation_id AS BLOB)) BETWEEN 1 AND 128 \
              AND operation_id NOT GLOB '_fdb:*' \
              AND substr(operation_id,1,1) GLOB '[A-Za-z0-9]' \
              AND operation_id NOT GLOB '*[^A-Za-z0-9._:-]*', \
            typeof(schema_version)='integer' AND schema_version=1, \
            typeof(operations_count) IN ('integer','null'), \
            typeof(outcome)='text' AND length(outcome)<=25 \
              AND outcome IN ('committed','committed_closure_pending','refused','erased'), \
            typeof(resulting_write_boundary) IN ('integer','null'), \
            typeof(pending_projection_write_cursors_json)='text' \
              AND length(pending_projection_write_cursors_json)<=2945 \
              AND json_valid(pending_projection_write_cursors_json) \
              AND json_type(pending_projection_write_cursors_json)='array' \
              AND json_array_length(pending_projection_write_cursors_json)<=128, \
            typeof(projection_generation_id) IN ('text','null') \
              AND (projection_generation_id IS NULL OR \
                   (length(projection_generation_id)=38 \
                    AND projection_generation_id GLOB 'pgen1:[0-9a-f]*')), \
            CASE WHEN json_valid(pending_projection_write_cursors_json) \
                 AND json_type(pending_projection_write_cursors_json)='array' \
                 THEN json_array_length(pending_projection_write_cursors_json) END \
     FROM _fathomdb_actuation_receipts WHERE rowid>=?1 \
     ORDER BY rowid LIMIT ?2";

#[cfg(feature = "operator")]
#[derive(Clone, Debug, Eq, PartialEq)]
enum NullableValue<T> {
    Null,
    Value(T),
    Invalid,
}

#[cfg(feature = "operator")]
fn integer_value(row: &rusqlite::Row<'_>, index: usize) -> Option<i64> {
    match row.get_ref(index).ok()? {
        ValueRef::Integer(value) => Some(value),
        _ => None,
    }
}

#[cfg(feature = "operator")]
fn text_value(row: &rusqlite::Row<'_>, index: usize) -> Option<String> {
    match row.get_ref(index).ok()? {
        ValueRef::Text(value) => std::str::from_utf8(value).ok().map(ToOwned::to_owned),
        _ => None,
    }
}

#[cfg(feature = "operator")]
fn nullable_integer_value(row: &rusqlite::Row<'_>, index: usize) -> NullableValue<i64> {
    match row.get_ref(index) {
        Ok(ValueRef::Null) => NullableValue::Null,
        Ok(ValueRef::Integer(value)) => NullableValue::Value(value),
        _ => NullableValue::Invalid,
    }
}

#[cfg(feature = "operator")]
fn nullable_text_value(row: &rusqlite::Row<'_>, index: usize) -> NullableValue<String> {
    match row.get_ref(index) {
        Ok(ValueRef::Null) => NullableValue::Null,
        Ok(ValueRef::Text(value)) => std::str::from_utf8(value)
            .ok()
            .map(|value| NullableValue::Value(value.to_owned()))
            .unwrap_or(NullableValue::Invalid),
        _ => NullableValue::Invalid,
    }
}

#[cfg(all(feature = "operator", feature = "test-hooks"))]
pub(crate) fn candidate_queries_for_test() -> [&'static str; 15] {
    [
        NODE_BODY_OWNER_QUERY,
        EDGE_BODY_OWNER_QUERY,
        EDGE_ENDPOINT_OWNER_QUERY,
        SEARCH_V1_MEMBER_QUERY,
        SEARCH_V2_MEMBER_QUERY,
        EDGE_SEARCH_MEMBER_QUERY,
        ATTRIBUTE_MEMBER_QUERY,
        PROPERTY_MEMBER_QUERY,
        PROPERTY_VALUE_MEMBER_QUERY,
        DENSE_TERMINAL_MEMBER_QUERY,
        DENSE_SIDECAR_MEMBER_QUERY,
        DENSE_VECTOR_MEMBER_QUERY,
        DENSE_SPAN_MEMBER_QUERY,
        CURRENT_GENERATION_QUERY,
        RECEIPT_GUARD_QUERY,
    ]
}

#[cfg(feature = "operator")]
fn property_value_row_matches(
    expected: &crate::PropertyValue,
    value_type: Option<&str>,
    text_val: Option<&str>,
    num_val: &rusqlite::types::Value,
    bool_val: Option<i64>,
) -> bool {
    match expected {
        crate::PropertyValue::String(s) => {
            value_type == Some("string")
                && text_val == Some(s.as_str())
                && matches!(num_val, rusqlite::types::Value::Null)
                && bool_val.is_none()
        }
        crate::PropertyValue::Int(i) => {
            value_type == Some("integer")
                && text_val.is_none()
                && *num_val == rusqlite::types::Value::Integer(*i)
                && bool_val.is_none()
        }
        crate::PropertyValue::Float(f) => {
            let Some(norm) = crate::properties::normalize_finite_f64(*f) else {
                return false;
            };
            let num_matches = match num_val {
                rusqlite::types::Value::Real(r) => *r == norm,
                rusqlite::types::Value::Integer(i) => (*i as f64) == norm,
                _ => false,
            };
            value_type == Some("float") && text_val.is_none() && num_matches && bool_val.is_none()
        }
        crate::PropertyValue::Bool(b) => {
            value_type == Some("boolean")
                && text_val.is_none()
                && matches!(num_val, rusqlite::types::Value::Null)
                && bool_val == Some(i64::from(*b))
        }
    }
}

#[cfg(feature = "operator")]
struct StoredSourceLink {
    schema: Option<i64>,
    source_id: Option<String>,
    version_id: Option<String>,
    source_revision: Option<String>,
    locator: Option<String>,
    start: NullableValue<i64>,
    end: NullableValue<i64>,
    algorithm: Option<String>,
    digest: Option<String>,
}

#[cfg(feature = "operator")]
struct StoredArtifactOwner {
    schema: Option<i64>,
    class: Option<String>,
    role: Option<String>,
    completeness: Option<String>,
    cursor: Option<i64>,
}

#[cfg(feature = "operator")]
struct StoredCanonicalNode {
    source_id: Option<String>,
    body: Option<String>,
}

#[cfg(feature = "operator")]
fn load_artifact_owner(
    connection: &Connection,
    scope: &str,
    revision_id: &str,
) -> Result<Option<StoredArtifactOwner>, EngineError> {
    connection
        .query_row(
            "SELECT schema_version,artifact_class,artifact_role,completeness,write_cursor \
             FROM _fathomdb_artifact_revisions WHERE scope=?1 AND revision_id=?2",
            rusqlite::params![scope, revision_id],
            |row| {
                Ok(StoredArtifactOwner {
                    schema: integer_value(row, 0),
                    class: text_value(row, 1),
                    role: text_value(row, 2),
                    completeness: text_value(row, 3),
                    cursor: integer_value(row, 4),
                })
            },
        )
        .optional()
        .map_err(|_| EngineError::Storage)
}

#[cfg(feature = "operator")]
fn load_canonical_node(
    connection: &Connection,
    scope: &str,
    cursor: i64,
) -> Result<Option<StoredCanonicalNode>, EngineError> {
    connection
        .query_row(
            "SELECT source_id,body FROM canonical_nodes WHERE write_cursor=?1 AND scope=?2",
            rusqlite::params![cursor, scope],
            |row| {
                Ok(StoredCanonicalNode { source_id: text_value(row, 0), body: text_value(row, 1) })
            },
        )
        .optional()
        .map_err(|_| EngineError::Storage)
}

#[cfg(feature = "operator")]
fn load_canonical_self_link(
    connection: &Connection,
    scope: &str,
    source_revision: &str,
) -> Result<Option<[Option<String>; 4]>, EngineError> {
    connection
        .query_row(
            "SELECT source_id,source_version_id,hash_algorithm,hash_digest \
             FROM _fathomdb_source_links \
             WHERE scope=?1 AND artifact_revision_id=?2 AND source_revision_id=?2 \
             AND schema_version=1 \
             AND locator_kind='whole_body' AND start_byte IS NULL \
             AND end_byte IS NULL",
            rusqlite::params![scope, source_revision],
            |row| {
                Ok([text_value(row, 0), text_value(row, 1), text_value(row, 2), text_value(row, 3)])
            },
        )
        .optional()
        .map_err(|_| EngineError::Storage)
}

/// Closed set of operator integrity checks.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum DataPlaneIntegrityCheckV1 {
    DependencyChain,
    ActiveSearchableOrphans,
    ProjectionGeneration,
    MutationReadiness,
    EdgeEndpointIntegrity,
}

impl DataPlaneIntegrityCheckV1 {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DependencyChain => "dependency_chain",
            Self::ActiveSearchableOrphans => "active_searchable_orphans",
            Self::ProjectionGeneration => "projection_generation",
            Self::MutationReadiness => "mutation_readiness",
            Self::EdgeEndpointIntegrity => "edge_endpoint_integrity",
        }
    }
}

/// Fixed-severity integrity finding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DataPlaneIntegritySeverityV1 {
    Error,
    Critical,
}

impl DataPlaneIntegritySeverityV1 {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Critical => "critical",
        }
    }
}

/// Stable finding code returned without canonical payload content.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(clippy::enum_variant_names)]
pub enum DataPlaneIntegrityFindingCodeV1 {
    DependencyRowInvalid,
    DependencyDerivedOwnerMissing,
    DependencyDerivedRoleInvalid,
    DependencySourceLinkMissing,
    DependencySourceLinkMismatch,
    DependencySourceOwnerMissing,
    DependencySourceRoleInvalid,
    DependencySourceVersionMismatch,
    DependencySourceSelfLinkMismatch,
    DependencyGenerationMismatch,
    NodeBodyFtsMissing,
    NodeBodyFtsV2Missing,
    EdgeBodyFtsMissing,
    CanonicalAttributeMissing,
    PropertyFtsMissing,
    SearchProjectionOwnerMissing,
    SearchProjectionOutsideMembership,
    SearchProjectionIdentityMismatch,
    DenseProjectionOwnerMissing,
    DenseProjectionPartial,
    DenseProjectionIdentityMismatch,
    DenseProjectionOutsideMembership,
    ProjectionGenerationCorrupt,
    ProjectionMemberCorrupt,
    MutationReceiptCorrupt,
    MutationReadinessUnavailable,
    MutationReadinessCorrupt,
    DanglingEdgeEndpoint,
    CrossScopeEdgeEndpoint,
}

impl DataPlaneIntegrityFindingCodeV1 {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DependencyRowInvalid => "dependency_row_invalid",
            Self::DependencyDerivedOwnerMissing => "dependency_derived_owner_missing",
            Self::DependencyDerivedRoleInvalid => "dependency_derived_role_invalid",
            Self::DependencySourceLinkMissing => "dependency_source_link_missing",
            Self::DependencySourceLinkMismatch => "dependency_source_link_mismatch",
            Self::DependencySourceOwnerMissing => "dependency_source_owner_missing",
            Self::DependencySourceRoleInvalid => "dependency_source_role_invalid",
            Self::DependencySourceVersionMismatch => "dependency_source_version_mismatch",
            Self::DependencySourceSelfLinkMismatch => "dependency_source_self_link_mismatch",
            Self::DependencyGenerationMismatch => "dependency_generation_mismatch",
            Self::NodeBodyFtsMissing => "node_body_fts_missing",
            Self::NodeBodyFtsV2Missing => "node_body_fts_v2_missing",
            Self::EdgeBodyFtsMissing => "edge_body_fts_missing",
            Self::CanonicalAttributeMissing => "canonical_attribute_missing",
            Self::PropertyFtsMissing => "property_fts_missing",
            Self::SearchProjectionOwnerMissing => "search_projection_owner_missing",
            Self::SearchProjectionOutsideMembership => "search_projection_outside_membership",
            Self::SearchProjectionIdentityMismatch => "search_projection_identity_mismatch",
            Self::DenseProjectionOwnerMissing => "dense_projection_owner_missing",
            Self::DenseProjectionPartial => "dense_projection_partial",
            Self::DenseProjectionIdentityMismatch => "dense_projection_identity_mismatch",
            Self::DenseProjectionOutsideMembership => "dense_projection_outside_membership",
            Self::ProjectionGenerationCorrupt => "projection_generation_corrupt",
            Self::ProjectionMemberCorrupt => "projection_member_corrupt",
            Self::MutationReceiptCorrupt => "mutation_receipt_corrupt",
            Self::MutationReadinessUnavailable => "mutation_readiness_unavailable",
            Self::MutationReadinessCorrupt => "mutation_readiness_corrupt",
            Self::DanglingEdgeEndpoint => "dangling_edge_endpoint",
            Self::CrossScopeEdgeEndpoint => "cross_scope_edge_endpoint",
        }
    }
}

/// Content-free evidence for one integrity violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataPlaneIntegrityFindingV1 {
    pub schema_version: u32,
    pub code: DataPlaneIntegrityFindingCodeV1,
    pub severity: DataPlaneIntegritySeverityV1,
    pub artifact_revision_ids: Vec<String>,
    pub dependency_id: Option<String>,
    pub projection_generation_id: Option<String>,
    pub operation_id: Option<String>,
    pub write_cursor: Option<u64>,
}

/// Database-local boundary shared by every requested integrity check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataPlaneIntegrityBoundaryV1 {
    pub schema_version: u32,
    pub effective_at_epoch_s: i64,
    pub observed_write_boundary: u64,
    pub dependency_generation: u64,
    pub projection_generation_id: String,
}

/// Bounded accounting for one check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataPlaneIntegrityCheckCountV1 {
    pub schema_version: u32,
    pub check: DataPlaneIntegrityCheckV1,
    pub checked_count: u32,
    pub finding_count: u32,
}

/// Complete or partial bounded operator integrity report.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataPlaneIntegrityResultV1 {
    pub schema_version: u32,
    pub read_boundary: DataPlaneIntegrityBoundaryV1,
    pub check_counts: Vec<DataPlaneIntegrityCheckCountV1>,
    pub checked_count: u32,
    pub findings: Vec<DataPlaneIntegrityFindingV1>,
    pub complete: bool,
    pub next_cursor: Option<String>,
}

/// Validated request for bounded, resumable, or offline unbounded operator integrity checks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataPlaneIntegrityRequestV1 {
    pub schema_version: u32,
    pub checks: Vec<DataPlaneIntegrityCheckV1>,
    pub max_work_units: u32,
    pub max_findings: u32,
    pub resume_cursor: Option<String>,
    pub unbounded: bool,
}

impl DataPlaneIntegrityRequestV1 {
    pub fn new(
        mut checks: Vec<DataPlaneIntegrityCheckV1>,
        max_work_units: u32,
        max_findings: u32,
    ) -> Result<Self, DataPlaneIntegrityErrorV1> {
        if checks.is_empty() {
            return Err(DataPlaneIntegrityErrorV1::new(
                DataPlaneIntegrityErrorReasonV1::ChecksEmpty,
                "/checks",
            ));
        }
        let mut seen = BTreeSet::new();
        for (index, check) in checks.iter().copied().enumerate() {
            if !seen.insert(check) {
                return Err(DataPlaneIntegrityErrorV1::new(
                    DataPlaneIntegrityErrorReasonV1::DuplicateCheck,
                    format!("/checks/{index}"),
                ));
            }
        }
        if !(1..=MAX_WORK_UNITS).contains(&max_work_units) {
            return Err(DataPlaneIntegrityErrorV1::new(
                DataPlaneIntegrityErrorReasonV1::IntegrityLimitInvalid,
                "/maxWorkUnits",
            ));
        }
        if !(1..=MAX_FINDINGS).contains(&max_findings) {
            return Err(DataPlaneIntegrityErrorV1::new(
                DataPlaneIntegrityErrorReasonV1::IntegrityLimitInvalid,
                "/maxFindings",
            ));
        }
        checks.sort_unstable();
        Ok(Self {
            schema_version: SCHEMA_VERSION,
            checks,
            max_work_units,
            max_findings,
            resume_cursor: None,
            unbounded: false,
        })
    }

    pub fn all(max_work_units: u32, max_findings: u32) -> Result<Self, DataPlaneIntegrityErrorV1> {
        Self::new(
            vec![
                DataPlaneIntegrityCheckV1::DependencyChain,
                DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
                DataPlaneIntegrityCheckV1::ProjectionGeneration,
                DataPlaneIntegrityCheckV1::MutationReadiness,
                DataPlaneIntegrityCheckV1::EdgeEndpointIntegrity,
            ],
            max_work_units,
            max_findings,
        )
    }

    /// Attach an opaque continuation cursor returned by a previous bounded step.
    #[must_use]
    pub fn with_resume_cursor(mut self, cursor: impl Into<String>) -> Self {
        self.resume_cursor = Some(cursor.into());
        self
    }

    /// Request offline full-store streaming verification with no 10k work-unit cap.
    #[must_use]
    pub fn with_unbounded(mut self, unbounded: bool) -> Self {
        self.unbounded = unbounded;
        self
    }
}

/// Closed reason for a data-plane-integrity refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DataPlaneIntegrityErrorReasonV1 {
    UnsupportedSchemaVersion,
    UnknownField,
    ChecksEmpty,
    DuplicateCheck,
    IntegrityCheckInvalid,
    IntegrityLimitInvalid,
    IntegrityBoundExceeded,
    IntegrityCorrupt,
    InspectionUnavailable,
    InspectionLockMissing,
    InspectionNotQuiescent,
    RuntimeConfiguration,
    DatabaseSchemaMismatch,
    CursorMalformed,
    SnapshotDrifted,
}

impl DataPlaneIntegrityErrorReasonV1 {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedSchemaVersion => "unsupported_schema_version",
            Self::UnknownField => "unknown_field",
            Self::ChecksEmpty => "checks_empty",
            Self::DuplicateCheck => "duplicate_check",
            Self::IntegrityCheckInvalid => "integrity_check_invalid",
            Self::IntegrityLimitInvalid => "integrity_limit_invalid",
            Self::IntegrityBoundExceeded => "integrity_bound_exceeded",
            Self::IntegrityCorrupt => "integrity_corrupt",
            Self::InspectionUnavailable => "inspection_unavailable",
            Self::InspectionLockMissing => "inspection_lock_missing",
            Self::InspectionNotQuiescent => "inspection_not_quiescent",
            Self::RuntimeConfiguration => "runtime_configuration",
            Self::DatabaseSchemaMismatch => "database_schema_mismatch",
            Self::CursorMalformed => "cursor_malformed",
            Self::SnapshotDrifted => "snapshot_drifted",
        }
    }
}

/// Typed, privacy-safe operator integrity error.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataPlaneIntegrityErrorV1 {
    pub schema_version: u32,
    pub reason: DataPlaneIntegrityErrorReasonV1,
    pub field_path: String,
}

impl DataPlaneIntegrityErrorV1 {
    pub(crate) fn new(reason: DataPlaneIntegrityErrorReasonV1, path: impl Into<String>) -> Self {
        Self { schema_version: SCHEMA_VERSION, reason, field_path: path.into() }
    }
}

impl Display for DataPlaneIntegrityErrorV1 {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} at {}", self.reason.as_str(), self.field_path)
    }
}

impl std::error::Error for DataPlaneIntegrityErrorV1 {}

#[cfg(feature = "operator")]
fn bound_error() -> EngineError {
    DataPlaneIntegrityErrorV1::new(
        DataPlaneIntegrityErrorReasonV1::IntegrityBoundExceeded,
        "/maxWorkUnits",
    )
    .into()
}

#[cfg(feature = "operator")]
fn finding_bound_error() -> EngineError {
    DataPlaneIntegrityErrorV1::new(
        DataPlaneIntegrityErrorReasonV1::IntegrityBoundExceeded,
        "/maxFindings",
    )
    .into()
}

#[cfg(feature = "operator")]
fn push_finding(
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
    mut finding: DataPlaneIntegrityFindingV1,
    max_findings: u32,
) -> Result<(), EngineError> {
    if findings.len() >= max_findings as usize {
        return Err(finding_bound_error());
    }
    finding.artifact_revision_ids.retain(|value| crate::valid_caller_identity(value));
    finding.dependency_id =
        finding.dependency_id.filter(|value| crate::valid_caller_identity(value));
    finding.projection_generation_id =
        finding.projection_generation_id.filter(|value| valid_generation_id(value));
    finding.operation_id = finding.operation_id.filter(|value| crate::valid_caller_identity(value));
    findings.push(finding);
    Ok(())
}

#[cfg(feature = "operator")]
fn finding(
    code: DataPlaneIntegrityFindingCodeV1,
    severity: DataPlaneIntegritySeverityV1,
) -> DataPlaneIntegrityFindingV1 {
    DataPlaneIntegrityFindingV1 {
        schema_version: SCHEMA_VERSION,
        code,
        severity,
        artifact_revision_ids: Vec::new(),
        dependency_id: None,
        projection_generation_id: None,
        operation_id: None,
        write_cursor: None,
    }
}

#[cfg(feature = "operator")]
fn valid_generation_id(value: &str) -> bool {
    value.len() == 38
        && value.starts_with("pgen1:")
        && value[6..].bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(feature = "operator")]
fn canonical_u64(value: &str) -> Option<u64> {
    if value.is_empty()
        || !value.bytes().all(|byte| byte.is_ascii_digit())
        || (value.len() > 1 && value.starts_with('0'))
    {
        return None;
    }
    value.parse().ok()
}

#[cfg(feature = "operator")]
fn integrity_dependency_generation(connection: &Connection) -> Result<Option<u64>, EngineError> {
    connection
        .query_row(
            "SELECT value FROM _fathomdb_open_state \
             WHERE key='_fathomdb_dependency_generation'",
            [],
            |row| {
                Ok(text_value(row, 0)
                    .and_then(|value| canonical_u64(&value))
                    .filter(|value| *value <= i64::MAX as u64))
            },
        )
        .optional()
        .map(|value| value.flatten())
        .map_err(|_| EngineError::Storage)
}

#[cfg(feature = "operator")]
#[allow(clippy::type_complexity)]
fn dependency_findings_resumable(
    connection: &Connection,
    ci: u32,
    resume_pos: Option<&crate::data_plane_integrity_cursor::CursorPosition>,
    max_findings: u32,
    budget: &mut crate::data_plane_integrity_cursor::StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<u32, crate::data_plane_integrity_cursor::StepAbort> {
    use crate::data_plane_integrity_cursor::{CursorPosition, StepAbort};
    let start = budget.checked;
    let start_sp = resume_pos.map_or(0, |p| p.sp);
    let mut last_rowid = resume_pos.map_or(0_i64, |p| p.li);
    let mut has_cursor = resume_pos.is_some_and(|p| p.sp >= 1 && p.si > 0);

    let generation = integrity_dependency_generation(connection)?;
    if start_sp == 0 {
        budget.take(CursorPosition { ci, sp: 0, ..CursorPosition::default() })?;
        if generation.is_none() {
            let item = finding(
                DataPlaneIntegrityFindingCodeV1::DependencyGenerationMismatch,
                DataPlaneIntegritySeverityV1::Critical,
            );
            push_finding(findings, item, max_findings).map_err(StepAbort::Error)?;
        }
    }
    loop {
        let next_row: Option<(
            i64,
            Option<i64>,
            Option<String>,
            Option<String>,
            Option<i64>,
            Option<String>,
        )> = if !has_cursor {
            connection
                .prepare_cached(
                    "SELECT rowid,schema_version,dependency_id,derived_revision_id,\
                            registered_dependency_generation,scope \
                     FROM _fathomdb_source_dependencies \
                     ORDER BY scope, dependency_id, rowid LIMIT 1",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        integer_value(row, 1),
                        text_value(row, 2),
                        text_value(row, 3),
                        integer_value(row, 4),
                        text_value(row, 5),
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?
        } else {
            connection
                .prepare_cached(
                    "SELECT d.rowid,d.schema_version,d.dependency_id,d.derived_revision_id,\
                            d.registered_dependency_generation,d.scope \
                     FROM _fathomdb_source_dependencies d \
                     JOIN _fathomdb_source_dependencies prev ON prev.rowid = ?1 \
                     WHERE (d.scope > prev.scope) \
                        OR (d.scope IS prev.scope AND d.dependency_id > prev.dependency_id) \
                        OR (d.scope IS prev.scope AND d.dependency_id IS prev.dependency_id AND d.rowid > prev.rowid) \
                        OR (d.scope IS NOT NULL AND prev.scope IS NULL) \
                        OR (d.scope IS prev.scope AND d.dependency_id IS NOT NULL AND prev.dependency_id IS NULL) \
                     ORDER BY d.scope, d.dependency_id, d.rowid LIMIT 1",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([last_rowid], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        integer_value(row, 1),
                        text_value(row, 2),
                        text_value(row, 3),
                        integer_value(row, 4),
                        text_value(row, 5),
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?
        };
        let Some((rowid, schema, dep_id_raw, derived_raw, registered_generation, dep_scope)) =
            next_row
        else {
            break;
        };
        budget.take(CursorPosition {
            ci,
            sp: 1,
            li: last_rowid,
            si: u32::from(has_cursor),
            ..CursorPosition::default()
        })?;
        last_rowid = rowid;
        has_cursor = true;

        let dependency_id = dep_id_raw.filter(|value| crate::valid_caller_identity(value));
        let derived_revision = derived_raw.filter(|value| crate::valid_caller_identity(value));
        if schema != Some(1)
            || dependency_id.is_none()
            || derived_revision.is_none()
            || registered_generation.is_none_or(|value| value < 0)
            || dep_scope.is_none()
        {
            let mut item = finding(
                DataPlaneIntegrityFindingCodeV1::DependencyRowInvalid,
                DataPlaneIntegritySeverityV1::Error,
            );
            item.dependency_id = dependency_id;
            push_finding(findings, item, max_findings)?;
            continue;
        }
        let dependency_id = dependency_id.expect("validated dependency id");
        let derived_revision = derived_revision.expect("validated derived revision");
        let registered_generation = registered_generation.expect("validated generation");
        let dep_scope = dep_scope.expect("validated scope");
        let mut item = None;
        let derived_owner = load_artifact_owner(connection, &dep_scope, &derived_revision)?;
        if item.is_none() && derived_owner.is_none() {
            item = Some(finding(
                DataPlaneIntegrityFindingCodeV1::DependencyDerivedOwnerMissing,
                DataPlaneIntegritySeverityV1::Critical,
            ));
        }
        if item.is_none() {
            let owner = derived_owner.as_ref().expect("owner presence checked");
            let owner_exists = match (owner.class.as_deref(), owner.cursor) {
                (Some("node"), Some(cursor)) => connection
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM canonical_nodes WHERE write_cursor=?1 AND scope=?2)",
                        rusqlite::params![cursor, &dep_scope],
                        |row| row.get(0),
                    )
                    .map_err(|_| EngineError::Storage)?,
                (Some("edge"), Some(cursor)) => connection
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM canonical_edges WHERE write_cursor=?1 AND scope=?2)",
                        rusqlite::params![cursor, &dep_scope],
                        |row| row.get(0),
                    )
                    .map_err(|_| EngineError::Storage)?,
                _ => false,
            };
            if !owner_exists {
                item = Some(finding(
                    DataPlaneIntegrityFindingCodeV1::DependencyDerivedOwnerMissing,
                    DataPlaneIntegritySeverityV1::Critical,
                ));
            } else if owner.schema != Some(1)
                || owner.role.as_deref() != Some("derived_semantic")
                || owner.completeness.as_deref() != Some("complete")
            {
                item = Some(finding(
                    DataPlaneIntegrityFindingCodeV1::DependencyDerivedRoleInvalid,
                    DataPlaneIntegritySeverityV1::Error,
                ));
            }
        }
        let link: Option<StoredSourceLink> = connection
                .query_row(
                    "SELECT schema_version,source_id,source_version_id,source_revision_id,locator_kind,\
                            start_byte,end_byte,hash_algorithm,hash_digest \
                     FROM _fathomdb_source_links WHERE scope=?1 AND artifact_revision_id=?2",
                    rusqlite::params![&dep_scope, &derived_revision],
                    |row| {
                        Ok(StoredSourceLink {
                            schema: integer_value(row, 0),
                            source_id: text_value(row, 1)
                                .filter(|value| crate::valid_caller_identity(value)),
                            version_id: text_value(row, 2)
                                .filter(|value| crate::valid_caller_identity(value)),
                            source_revision: text_value(row, 3)
                                .filter(|value| crate::valid_caller_identity(value)),
                            locator: text_value(row, 4),
                            start: nullable_integer_value(row, 5),
                            end: nullable_integer_value(row, 6),
                            algorithm: text_value(row, 7),
                            digest: text_value(row, 8),
                        })
                    },
                )
                .optional()
                .map_err(|_| EngineError::Storage)?;
        if item.is_none() && link.is_none() {
            item = Some(finding(
                DataPlaneIntegrityFindingCodeV1::DependencySourceLinkMissing,
                DataPlaneIntegritySeverityV1::Critical,
            ));
        }
        if item.is_none() {
            let link = link.as_ref().unwrap();
            if link.source_revision.as_deref() == Some(derived_revision.as_str()) {
                item = Some(finding(
                    DataPlaneIntegrityFindingCodeV1::DependencyDerivedRoleInvalid,
                    DataPlaneIntegritySeverityV1::Error,
                ));
            }
        }
        if item.is_none() {
            let link = link.as_ref().unwrap();
            let whole_body = link.locator.as_deref() == Some("whole_body")
                && link.start == NullableValue::Null
                && link.end == NullableValue::Null;
            let byte_range = matches!(
                (&link.locator, &link.start, &link.end),
                (
                    Some(locator),
                    NullableValue::Value(start),
                    NullableValue::Value(end)
                ) if locator == "utf8_bytes" && *start >= 0 && *end > *start
            );
            let link_valid = link.schema == Some(1)
                && link.source_id.is_some()
                && link.version_id.is_some()
                && link.source_revision.is_some()
                && (whole_body || byte_range)
                && link.algorithm.as_deref() == Some("sha256")
                && link.digest.as_ref().is_some_and(|digest| digest.len() == 64)
                && link.digest.as_ref().is_some_and(|digest| {
                    digest
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                });
            if !link_valid {
                item = Some(finding(
                    DataPlaneIntegrityFindingCodeV1::DependencySourceLinkMismatch,
                    DataPlaneIntegritySeverityV1::Critical,
                ));
            } else {
                let source_id = link.source_id.as_ref().expect("validated source id");
                let version_id = link.version_id.as_ref().expect("validated source version");
                let source_revision =
                    link.source_revision.as_ref().expect("validated source revision");
                let locator = link.locator.as_deref().expect("validated locator");
                let start = match link.start {
                    NullableValue::Value(value) => Some(value),
                    NullableValue::Null | NullableValue::Invalid => None,
                };
                let end = match link.end {
                    NullableValue::Value(value) => Some(value),
                    NullableValue::Null | NullableValue::Invalid => None,
                };
                let digest = link.digest.as_ref().expect("validated digest");
                let source_owner = load_artifact_owner(connection, &dep_scope, source_revision)?;
                if let Some(owner) = source_owner {
                    let canonical_node = match (owner.class.as_deref(), owner.cursor) {
                        (Some("node"), Some(cursor)) => {
                            load_canonical_node(connection, &dep_scope, cursor)?
                        }
                        _ => None,
                    };
                    if let Some(canonical_node) = canonical_node {
                        if owner.schema != Some(1)
                            || owner.role.as_deref() != Some("canonical_source")
                            || owner.completeness.as_deref() != Some("complete")
                        {
                            item = Some(finding(
                                DataPlaneIntegrityFindingCodeV1::DependencySourceRoleInvalid,
                                DataPlaneIntegritySeverityV1::Error,
                            ));
                        } else {
                            let selected_digest = canonical_node.body.as_ref().and_then(|body| {
                                let locator_valid = match (locator, start, end) {
                                    ("whole_body", None, None) => true,
                                    ("utf8_bytes", Some(start), Some(end)) => {
                                        usize::try_from(start)
                                            .ok()
                                            .zip(usize::try_from(end).ok())
                                            .is_some_and(|(start, end)| {
                                                start <= end
                                                    && end <= body.len()
                                                    && body.is_char_boundary(start)
                                                    && body.is_char_boundary(end)
                                            })
                                    }
                                    _ => false,
                                };
                                locator_valid.then(|| {
                                    Sha256::digest(body.as_bytes())
                                        .iter()
                                        .map(|byte| format!("{byte:02x}"))
                                        .collect::<String>()
                                })
                            });
                            if canonical_node.source_id.as_deref() != Some(source_id)
                                || selected_digest.as_deref() != Some(digest.as_str())
                            {
                                item = Some(finding(
                                    DataPlaneIntegrityFindingCodeV1::DependencySourceLinkMismatch,
                                    DataPlaneIntegritySeverityV1::Critical,
                                ));
                            }
                            let version_matches: bool = connection
                                .query_row(
                                    "SELECT EXISTS(SELECT 1 FROM _fathomdb_source_versions \
                                     WHERE scope=?1 AND source_revision_id=?2 AND source_id=?3 AND source_version_id=?4 \
                                     AND schema_version=1)",
                                    rusqlite::params![&dep_scope, source_revision, source_id, version_id],
                                    |row| row.get(0),
                                )
                                .map_err(|_| EngineError::Storage)?;
                            if item.is_none() && !version_matches {
                                item = Some(finding(
                                    DataPlaneIntegrityFindingCodeV1::DependencySourceVersionMismatch,
                                    DataPlaneIntegritySeverityV1::Critical,
                                ));
                            } else if item.is_none() {
                                let self_link = load_canonical_self_link(
                                    connection,
                                    &dep_scope,
                                    source_revision,
                                )?;
                                let canonical_digest = canonical_node.body.as_ref().map(|body| {
                                    Sha256::digest(body.as_bytes())
                                        .iter()
                                        .map(|byte| format!("{byte:02x}"))
                                        .collect::<String>()
                                });
                                if !self_link.is_some_and(|values| {
                                    values[0].as_deref() == Some(source_id)
                                        && values[1].as_deref() == Some(version_id)
                                        && values[2].as_deref() == Some("sha256")
                                        && values[3].as_ref() == canonical_digest.as_ref()
                                }) {
                                    item = Some(finding(
                                        DataPlaneIntegrityFindingCodeV1::DependencySourceSelfLinkMismatch,
                                        DataPlaneIntegritySeverityV1::Critical,
                                    ));
                                }
                            }
                        }
                    } else {
                        item = Some(finding(
                            DataPlaneIntegrityFindingCodeV1::DependencySourceOwnerMissing,
                            DataPlaneIntegritySeverityV1::Critical,
                        ));
                    }
                } else {
                    item = Some(finding(
                        DataPlaneIntegrityFindingCodeV1::DependencySourceOwnerMissing,
                        DataPlaneIntegritySeverityV1::Critical,
                    ));
                }
            }
        }
        if item.is_none()
            && generation.is_some_and(|generation| {
                u64::try_from(registered_generation)
                    .ok()
                    .is_none_or(|value| value == 0 || value > generation)
            })
        {
            item = Some(finding(
                DataPlaneIntegrityFindingCodeV1::DependencyGenerationMismatch,
                DataPlaneIntegritySeverityV1::Critical,
            ));
        }
        if let Some(mut item) = item {
            if crate::valid_caller_identity(&dependency_id) {
                item.dependency_id = Some(dependency_id);
            }
            let source_revision = link.as_ref().and_then(|stored| stored.source_revision.as_ref());
            match item.code {
                DataPlaneIntegrityFindingCodeV1::DependencyDerivedOwnerMissing
                | DataPlaneIntegrityFindingCodeV1::DependencyDerivedRoleInvalid
                | DataPlaneIntegrityFindingCodeV1::DependencySourceLinkMissing => {
                    item.artifact_revision_ids.push(derived_revision);
                }
                DataPlaneIntegrityFindingCodeV1::DependencySourceLinkMismatch => {
                    item.artifact_revision_ids.push(derived_revision);
                    item.artifact_revision_ids.extend(source_revision.cloned());
                }
                DataPlaneIntegrityFindingCodeV1::DependencySourceOwnerMissing
                | DataPlaneIntegrityFindingCodeV1::DependencySourceRoleInvalid
                | DataPlaneIntegrityFindingCodeV1::DependencySourceVersionMismatch
                | DataPlaneIntegrityFindingCodeV1::DependencySourceSelfLinkMismatch => {
                    item.artifact_revision_ids.extend(source_revision.cloned());
                }
                DataPlaneIntegrityFindingCodeV1::DependencyGenerationMismatch
                | DataPlaneIntegrityFindingCodeV1::DependencyRowInvalid
                | DataPlaneIntegrityFindingCodeV1::NodeBodyFtsMissing
                | DataPlaneIntegrityFindingCodeV1::NodeBodyFtsV2Missing
                | DataPlaneIntegrityFindingCodeV1::EdgeBodyFtsMissing
                | DataPlaneIntegrityFindingCodeV1::CanonicalAttributeMissing
                | DataPlaneIntegrityFindingCodeV1::PropertyFtsMissing
                | DataPlaneIntegrityFindingCodeV1::SearchProjectionOwnerMissing
                | DataPlaneIntegrityFindingCodeV1::SearchProjectionOutsideMembership
                | DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch
                | DataPlaneIntegrityFindingCodeV1::DenseProjectionOwnerMissing
                | DataPlaneIntegrityFindingCodeV1::DenseProjectionPartial
                | DataPlaneIntegrityFindingCodeV1::DenseProjectionIdentityMismatch
                | DataPlaneIntegrityFindingCodeV1::DenseProjectionOutsideMembership
                | DataPlaneIntegrityFindingCodeV1::ProjectionGenerationCorrupt
                | DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt
                | DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt
                | DataPlaneIntegrityFindingCodeV1::MutationReadinessUnavailable
                | DataPlaneIntegrityFindingCodeV1::MutationReadinessCorrupt
                | DataPlaneIntegrityFindingCodeV1::DanglingEdgeEndpoint
                | DataPlaneIntegrityFindingCodeV1::CrossScopeEdgeEndpoint => {}
            }
            push_finding(findings, item, max_findings).map_err(StepAbort::Error)?;
        }
    }
    Ok(budget.checked.saturating_sub(start))
}

#[cfg(feature = "operator")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OwnerRetention {
    RequiredMembership,
    LegitimateRetained,
    GovernedPruningResidue,
    CanonicalOwnerMissing,
}

#[cfg(feature = "operator")]
#[derive(Clone, Copy)]
enum RetentionPurpose {
    Body,
    Dense { required: bool },
}

#[cfg(feature = "operator")]
fn owner_retention_at(
    connection: &Connection,
    artifact_class: &str,
    cursor: i64,
    effective_at_epoch_s: i64,
    purpose: RetentionPurpose,
) -> Result<OwnerRetention, EngineError> {
    let cursor_u64 = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
    if artifact_class == "node" {
        let owner = connection
            .query_row(
                "SELECT kind,state,superseded_at FROM canonical_nodes WHERE write_cursor=?1",
                [cursor],
                |row| Ok((text_value(row, 0), text_value(row, 1), nullable_integer_value(row, 2))),
            )
            .optional()
            .map_err(|_| EngineError::Storage)?;
        let Some((kind, state, superseded)) = owner else {
            return Ok(OwnerRetention::CanonicalOwnerMissing);
        };
        let eligible = crate::dependency_closure::projection_owner_is_eligible_at(
            connection,
            cursor_u64,
            effective_at_epoch_s,
        )?;
        if !eligible {
            return Ok(OwnerRetention::GovernedPruningResidue);
        }
        return Ok(match purpose {
            RetentionPurpose::Body => OwnerRetention::RequiredMembership,
            RetentionPurpose::Dense { required } => {
                if state.as_deref() == Some("deleted") || !matches!(superseded, NullableValue::Null)
                {
                    if kind
                        .as_deref()
                        .is_some_and(|k| crate::kind_is_vector_committable_on(connection, k))
                    {
                        OwnerRetention::LegitimateRetained
                    } else {
                        OwnerRetention::GovernedPruningResidue
                    }
                } else if required {
                    OwnerRetention::RequiredMembership
                } else if kind
                    .as_deref()
                    .is_some_and(|k| crate::kind_is_vector_committable_on(connection, k))
                {
                    OwnerRetention::LegitimateRetained
                } else {
                    OwnerRetention::GovernedPruningResidue
                }
            }
        });
    }
    let owner = connection
        .query_row(
            "SELECT body,superseded_at,t_invalid FROM canonical_edges WHERE write_cursor=?1",
            [cursor],
            |row| {
                Ok((
                    nullable_text_value(row, 0),
                    nullable_integer_value(row, 1),
                    nullable_integer_value(row, 2),
                ))
            },
        )
        .optional()
        .map_err(|_| EngineError::Storage)?;
    let Some((body, superseded, t_invalid)) = owner else {
        return Ok(OwnerRetention::CanonicalOwnerMissing);
    };
    let eligible = crate::dependency_closure::projection_owner_is_eligible_at(
        connection,
        cursor_u64,
        effective_at_epoch_s,
    )?;
    if !eligible || !matches!(body, NullableValue::Value(_)) {
        return Ok(OwnerRetention::GovernedPruningResidue);
    }
    if !matches!(superseded, NullableValue::Null) {
        return Ok(OwnerRetention::LegitimateRetained);
    }
    if matches!(t_invalid, NullableValue::Value(end) if end <= effective_at_epoch_s) {
        return Ok(OwnerRetention::LegitimateRetained);
    }
    if !matches!(t_invalid, NullableValue::Null | NullableValue::Value(_)) {
        return Ok(OwnerRetention::GovernedPruningResidue);
    }
    Ok(match purpose {
        RetentionPurpose::Body => OwnerRetention::RequiredMembership,
        RetentionPurpose::Dense { required: true } => OwnerRetention::RequiredMembership,
        RetentionPurpose::Dense { required: false } => OwnerRetention::LegitimateRetained,
    })
}

#[cfg(feature = "operator")]
fn revision_for_owner(
    connection: &Connection,
    artifact_class: &str,
    cursor: i64,
) -> Result<Option<String>, EngineError> {
    connection
        .query_row(
            "SELECT revision_id FROM _fathomdb_artifact_revisions \
             WHERE artifact_class=?1 AND write_cursor=?2",
            rusqlite::params![artifact_class, cursor],
            |row| Ok(text_value(row, 0)),
        )
        .optional()
        .map(|value| value.flatten().filter(|value| crate::valid_caller_identity(value)))
        .map_err(|_| EngineError::Storage)
}

#[cfg(feature = "operator")]
fn revision_for_cursor(
    connection: &Connection,
    cursor: i64,
) -> Result<Option<String>, EngineError> {
    connection
        .query_row(
            "SELECT revision_id FROM _fathomdb_artifact_revisions \
             WHERE write_cursor=?1 ORDER BY artifact_class LIMIT 1",
            [cursor],
            |row| Ok(text_value(row, 0)),
        )
        .optional()
        .map(|value| value.flatten().filter(|value| crate::valid_caller_identity(value)))
        .map_err(|_| EngineError::Storage)
}

#[cfg(feature = "operator")]
struct DensePhysicalShape {
    present_count: u8,
    complete: bool,
    terminal_only: bool,
}

#[cfg(feature = "operator")]
pub(super) fn vector_default_table_exists(connection: &Connection) -> Result<bool, EngineError> {
    connection
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='vector_default')",
        )
        .map_err(|_| EngineError::Storage)?
        .query_row([], |row| row.get(0))
        .map_err(|_| EngineError::Storage)
}

#[cfg(feature = "operator")]
fn dense_physical_shape(
    connection: &Connection,
    cursor: i64,
    expected_kind: &str,
) -> Result<DensePhysicalShape, EngineError> {
    let terminal = connection
        .query_row(
            "SELECT state FROM _fathomdb_projection_terminal WHERE write_cursor=?1",
            [cursor],
            |row| Ok(text_value(row, 0)),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?;
    let sidecar = connection
        .query_row(
            "SELECT rowid,kind FROM _fathomdb_vector_rows WHERE write_cursor=?1",
            [cursor],
            |row| Ok((integer_value(row, 0), text_value(row, 1))),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?;
    let vector = if vector_default_table_exists(connection)? {
        connection
            .query_row(
                "SELECT source_type,kind FROM vector_default WHERE rowid=?1",
                [cursor],
                |row| Ok((text_value(row, 0), text_value(row, 1))),
            )
            .optional()
            .map_err(|_| EngineError::Storage)?
    } else {
        None
    };
    let span_count = crate::vector_spans::count_for_cursor(connection, cursor as u64)
        .map_err(|_| EngineError::Storage)?;
    let span_valid = crate::vector_spans::validate(connection, Some(cursor as u64)).is_ok();
    let present_count = u8::from(terminal.is_some())
        + u8::from(sidecar.is_some())
        + u8::from(vector.is_some())
        + u8::from(span_count != 0);
    let expected_source_type = crate::resolve_source_type_on(connection, expected_kind)?;
    let complete = span_count == 1
        && span_valid
        && terminal.as_ref().is_some_and(|state| state.as_deref() == Some("up_to_date"))
        && sidecar.as_ref().is_some_and(|(rowid, kind)| {
            rowid.is_some_and(|rowid| rowid == cursor) && kind.as_deref() == Some(expected_kind)
        })
        && vector.as_ref().is_some_and(|(source_type, kind)| {
            source_type.as_deref() == Some(expected_source_type.as_ref())
                && kind.as_deref() == Some(expected_kind)
        });
    Ok(DensePhysicalShape {
        present_count,
        complete,
        terminal_only: terminal.is_some()
            && sidecar.is_none()
            && vector.is_none()
            && span_count == 0,
    })
}

#[cfg(feature = "operator")]
fn edge_is_legitimate_bodyless_terminal_only(
    connection: &Connection,
    cursor: i64,
    effective_at_epoch_s: i64,
) -> Result<bool, EngineError> {
    let cursor_u64 = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
    let row = connection
        .query_row(
            "SELECT body,superseded_at FROM canonical_edges WHERE write_cursor=?1",
            [cursor],
            |row| Ok((nullable_text_value(row, 0), nullable_integer_value(row, 1))),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?;
    let Some((NullableValue::Null, _superseded)) = row else {
        return Ok(false);
    };
    if !crate::dependency_closure::projection_owner_is_eligible_at(
        connection,
        cursor_u64,
        effective_at_epoch_s,
    )? {
        return Ok(false);
    }
    let terminal_row = connection
        .query_row(
            "SELECT state, owner_kind FROM _fathomdb_projection_terminal WHERE write_cursor=?1",
            [cursor],
            |row| Ok((text_value(row, 0), text_value(row, 1))),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?;
    if terminal_row.as_ref().map(|(state, owner_kind)| (state.as_deref(), owner_kind.as_deref()))
        != Some((Some("up_to_date"), Some("canonical")))
    {
        return Ok(false);
    }
    Ok(dense_physical_shape(connection, cursor, "edge_fact")?.terminal_only)
}

#[cfg(feature = "operator")]
fn node_is_legitimate_non_vector_terminal_only(
    connection: &Connection,
    cursor: i64,
    effective_at_epoch_s: i64,
) -> Result<bool, EngineError> {
    let cursor_u64 = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
    let row = connection
        .query_row(
            "SELECT kind,state,superseded_at FROM canonical_nodes WHERE write_cursor=?1",
            [cursor],
            |row| Ok((text_value(row, 0), text_value(row, 1), nullable_integer_value(row, 2))),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?;
    let Some((Some(kind), Some(_state), _superseded)) = row else {
        return Ok(false);
    };
    if crate::kind_is_vector_committable_on(connection, &kind) {
        return Ok(false);
    }
    if !crate::dependency_closure::projection_owner_is_eligible_at(
        connection,
        cursor_u64,
        effective_at_epoch_s,
    )? {
        return Ok(false);
    }
    let terminal_row = connection
        .query_row(
            "SELECT state, owner_kind FROM _fathomdb_projection_terminal WHERE write_cursor=?1",
            [cursor],
            |row| Ok((text_value(row, 0), text_value(row, 1))),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?;
    if terminal_row.as_ref().map(|(state, owner_kind)| (state.as_deref(), owner_kind.as_deref()))
        != Some((Some("up_to_date"), Some("canonical")))
    {
        return Ok(false);
    }
    let has_sidecar: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor=?1)",
            [cursor],
            |row| row.get(0),
        )
        .map_err(|_| EngineError::Storage)?;
    if has_sidecar {
        return Ok(false);
    }
    let has_vector: bool = if vector_default_table_exists(connection)? {
        connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM vector_default WHERE rowid=?1)",
                [cursor],
                |row| row.get(0),
            )
            .map_err(|_| EngineError::Storage)?
    } else {
        false
    };
    if has_vector {
        return Ok(false);
    }
    let span_count = crate::vector_spans::count_for_cursor(connection, cursor_u64)
        .map_err(|_| EngineError::Storage)?;
    Ok(span_count == 0)
}

#[cfg(feature = "operator")]
fn non_canonical_is_legitimate_terminal_only(
    connection: &Connection,
    cursor: i64,
) -> Result<bool, EngineError> {
    let cursor_u64 = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
    let terminal_row = connection
        .query_row(
            "SELECT state, owner_kind FROM _fathomdb_projection_terminal WHERE write_cursor=?1",
            [cursor],
            |row| Ok((text_value(row, 0), text_value(row, 1))),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?;
    if terminal_row.as_ref().map(|(state, owner_kind)| (state.as_deref(), owner_kind.as_deref()))
        != Some((Some("up_to_date"), Some("non_canonical")))
    {
        return Ok(false);
    }
    let has_sidecar: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor=?1)",
            [cursor],
            |row| row.get(0),
        )
        .map_err(|_| EngineError::Storage)?;
    if has_sidecar {
        return Ok(false);
    }
    let has_vector: bool = if vector_default_table_exists(connection)? {
        connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM vector_default WHERE rowid=?1)",
                [cursor],
                |row| row.get(0),
            )
            .map_err(|_| EngineError::Storage)?
    } else {
        false
    };
    if has_vector {
        return Ok(false);
    }
    let span_count = crate::vector_spans::count_for_cursor(connection, cursor_u64)
        .map_err(|_| EngineError::Storage)?;
    Ok(span_count == 0)
}

#[cfg(feature = "operator")]
fn body_residue_finding(
    connection: &Connection,
    artifact_class: &str,
    cursor: i64,
    physical_body: Option<&str>,
    physical_kind: Option<&str>,
    effective_at_epoch_s: i64,
) -> Result<Option<DataPlaneIntegrityFindingV1>, EngineError> {
    let revision = revision_for_owner(connection, artifact_class, cursor)?;
    let retention = owner_retention_at(
        connection,
        artifact_class,
        cursor,
        effective_at_epoch_s,
        RetentionPurpose::Body,
    )?;
    if retention == OwnerRetention::LegitimateRetained {
        let canonical = connection
            .query_row(
                "SELECT body,kind FROM canonical_edges WHERE write_cursor=?1",
                [cursor],
                |row| Ok((nullable_text_value(row, 0), text_value(row, 1))),
            )
            .optional()
            .map_err(|_| EngineError::Storage)?;
        if canonical.is_some_and(|(body, kind)| {
            matches!(body, NullableValue::Value(value) if Some(value.as_str()) == physical_body)
                && kind.as_deref() == physical_kind
        }) {
            return Ok(None);
        }
    }
    let cursor_u64 = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
    let mut item = finding(
        match retention {
            OwnerRetention::RequiredMembership | OwnerRetention::LegitimateRetained => {
                DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch
            }
            OwnerRetention::GovernedPruningResidue => {
                DataPlaneIntegrityFindingCodeV1::SearchProjectionOutsideMembership
            }
            OwnerRetention::CanonicalOwnerMissing => {
                DataPlaneIntegrityFindingCodeV1::SearchProjectionOwnerMissing
            }
        },
        match retention {
            OwnerRetention::RequiredMembership | OwnerRetention::LegitimateRetained => {
                DataPlaneIntegritySeverityV1::Error
            }
            OwnerRetention::GovernedPruningResidue | OwnerRetention::CanonicalOwnerMissing => {
                DataPlaneIntegritySeverityV1::Critical
            }
        },
    );
    item.write_cursor = Some(cursor_u64);
    item.artifact_revision_ids = revision.into_iter().collect();
    Ok(Some(item))
}

#[cfg(feature = "operator")]
fn active_node_exists_in_scope(
    connection: &Connection,
    scope: &str,
    logical_id: &str,
) -> Result<bool, EngineError> {
    connection
        .prepare_cached(
            "SELECT EXISTS(\
                 SELECT 1 FROM canonical_nodes \
                 WHERE scope=?1 AND logical_id=?2 AND superseded_at IS NULL AND state='active'\
             )",
        )
        .and_then(|mut stmt| stmt.query_row(rusqlite::params![scope, logical_id], |row| row.get(0)))
        .map_err(|_| EngineError::Storage)
}

#[cfg(feature = "operator")]
pub(crate) fn collect_operator_edge_endpoint_findings(
    connection: &Connection,
) -> rusqlite::Result<Vec<crate::Finding>> {
    let mut findings = Vec::new();
    let mut active_scopes_cache: Option<Vec<String>> = None;
    let mut stmt = connection.prepare(
        "SELECT e.rowid, e.write_cursor, e.scope, e.from_id, e.to_id \
         FROM canonical_edges e \
         INDEXED BY canonical_edges_write_cursor_idx \
         WHERE e.superseded_at IS NULL \
         ORDER BY e.write_cursor",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    for (rowid, write_cursor, edge_scope, from_id, to_id) in rows {
        for (endpoint_role, endpoint) in [("from", from_id.as_str()), ("to", to_id.as_str())] {
            // `check_integrity` (and `fathomdb migrate` post-upgrade verification)
            // admits either a current active node (`superseded_at IS NULL AND state='active'`)
            // OR a genuine historical superseded-only active node (no `superseded_at IS NULL`
            // row, at least one `superseded_at IS NOT NULL AND state='active'` row), hitting
            // both Schema-39 partial `(scope, logical_id)` indexes in O(log N) while still
            // flagging missing, `pending`, `deleted`, `purged`, or cross-scope endpoints.
            // Strict non-superseded active verification lives in `edge_endpoint_findings`
            // (`doctor data-plane-integrity --check edge_endpoint_integrity`).
            let present_in_scope: bool = connection
                .prepare_cached(
                    "SELECT \
                         EXISTS(\
                             SELECT 1 FROM canonical_nodes \
                             WHERE scope=?1 AND logical_id=?2 AND superseded_at IS NULL AND state='active'\
                         ) \
                         OR (\
                             NOT EXISTS(\
                                 SELECT 1 FROM canonical_nodes \
                                 WHERE scope=?1 AND logical_id=?2 AND superseded_at IS NULL\
                             ) \
                             AND EXISTS(\
                                 SELECT 1 FROM canonical_nodes \
                                 WHERE scope=?1 AND logical_id=?2 AND superseded_at IS NOT NULL AND state='active'\
                             )\
                         )",
                )?
                .query_row(rusqlite::params![&edge_scope, endpoint], |row| row.get(0))?;
            if present_in_scope {
                continue;
            }
            let mut cross_scope = false;
            if other_active_node_scope_exists(connection, &edge_scope)? {
                if active_scopes_cache.is_none() {
                    let mut scopes = Vec::new();
                    let mut prev: Option<String> = None;
                    while let Some(scope) = next_active_node_scope(connection, prev.as_deref())? {
                        prev = Some(scope.clone());
                        scopes.push(scope);
                    }
                    active_scopes_cache = Some(scopes);
                }
                for other_scope in active_scopes_cache.as_deref().unwrap_or(&[]) {
                    if other_scope == &edge_scope {
                        continue;
                    }
                    let present_elsewhere: bool = connection
                        .prepare_cached(
                            "SELECT EXISTS(\
                                 SELECT 1 FROM canonical_nodes \
                                 WHERE scope=?1 AND logical_id=?2 AND superseded_at IS NULL AND state='active'\
                             )",
                        )?
                        .query_row(rusqlite::params![other_scope, endpoint], |row| row.get(0))?;
                    if present_elsewhere {
                        cross_scope = true;
                        break;
                    }
                }
            }
            if cross_scope {
                findings.push(crate::Finding {
                    code: "E_CROSS_SCOPE_EDGE_ENDPOINT",
                    stage: "semantic",
                    locator: crate::CorruptionLocator::TableRow { table: "canonical_edges", rowid },
                    doc_anchor: "design/recovery.md#e-cross-scope-edge-endpoint",
                    detail: format!(
                        "active edge at write_cursor {write_cursor} has {endpoint_role} endpoint resolving only in another scope"
                    ),
                });
            } else {
                findings.push(crate::Finding {
                    code: "E_DANGLING_EDGE_ENDPOINT",
                    stage: "semantic",
                    locator: crate::CorruptionLocator::TableRow { table: "canonical_edges", rowid },
                    doc_anchor: "design/recovery.md#e-dangling-edge-endpoint",
                    detail: format!(
                        "active edge at write_cursor {write_cursor} has unresolved {endpoint_role} endpoint"
                    ),
                });
            }
        }
    }
    Ok(findings)
}

#[cfg(feature = "operator")]
pub(crate) fn validate_request(request: &DataPlaneIntegrityRequestV1) -> Result<(), EngineError> {
    if request.schema_version != SCHEMA_VERSION {
        return Err(DataPlaneIntegrityErrorV1::new(
            DataPlaneIntegrityErrorReasonV1::UnsupportedSchemaVersion,
            "/schemaVersion",
        )
        .into());
    }
    if request.checks.is_empty() {
        return Err(DataPlaneIntegrityErrorV1::new(
            DataPlaneIntegrityErrorReasonV1::ChecksEmpty,
            "/checks",
        )
        .into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for (index, check) in request.checks.iter().copied().enumerate() {
        if !seen.insert(check) {
            return Err(DataPlaneIntegrityErrorV1::new(
                DataPlaneIntegrityErrorReasonV1::DuplicateCheck,
                format!("/checks/{index}"),
            )
            .into());
        }
    }
    if request.unbounded && request.resume_cursor.is_some() {
        return Err(DataPlaneIntegrityErrorV1::new(
            DataPlaneIntegrityErrorReasonV1::IntegrityLimitInvalid,
            "/resume",
        )
        .into());
    }
    if !request.unbounded && !(1..=MAX_WORK_UNITS).contains(&request.max_work_units) {
        return Err(DataPlaneIntegrityErrorV1::new(
            DataPlaneIntegrityErrorReasonV1::IntegrityLimitInvalid,
            "/maxWorkUnits",
        )
        .into());
    }
    if !(1..=MAX_FINDINGS).contains(&request.max_findings) {
        return Err(DataPlaneIntegrityErrorV1::new(
            DataPlaneIntegrityErrorReasonV1::IntegrityLimitInvalid,
            "/maxFindings",
        )
        .into());
    }
    Ok(())
}

#[cfg(feature = "operator")]
pub(crate) fn execute(
    connection: &mut Connection,
    request: DataPlaneIntegrityRequestV1,
) -> Result<DataPlaneIntegrityResultV1, EngineError> {
    streaming::execute_streaming(connection, request)
}

impl Engine {
    /// Query-plan details for bounded Slice 55 integrity owner and physical scans.
    #[cfg(all(feature = "operator", feature = "test-hooks"))]
    pub fn data_plane_integrity_query_plans_for_test(&self) -> Result<Vec<String>, EngineError> {
        let _operation = self.ensure_open()?;
        let connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
        let connection = connection.as_ref().ok_or(EngineError::Closing)?;
        let statements = crate::data_plane_integrity::candidate_queries_for_test();
        let mut plans = Vec::new();
        for sql in statements {
            let mut statement = connection
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .map_err(|_| EngineError::Storage)?;
            plans.extend(
                statement
                    .query_map(rusqlite::params![0_i64, 101_i64], |row| row.get::<_, String>(3))
                    .map_err(|_| EngineError::Storage)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(|_| EngineError::Storage)?,
            );
        }
        Ok(plans)
    }

    /// Candidate SQL executed by the bounded Slice 55 integrity scans.
    #[cfg(all(feature = "operator", feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn data_plane_integrity_candidate_queries_for_test(&self) -> [&'static str; 15] {
        crate::data_plane_integrity::candidate_queries_for_test()
    }

    /// Run bounded, read-only operator integrity checks in one SQLite snapshot.
    #[cfg(feature = "operator")]
    pub fn check_data_plane_integrity(
        &self,
        request: DataPlaneIntegrityRequestV1,
    ) -> Result<DataPlaneIntegrityResultV1, EngineError> {
        let _operation = self.ensure_open()?;
        let mut connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
        let connection = connection.as_mut().ok_or(EngineError::Closing)?;
        crate::data_plane_integrity::execute(connection, request)
    }
}
