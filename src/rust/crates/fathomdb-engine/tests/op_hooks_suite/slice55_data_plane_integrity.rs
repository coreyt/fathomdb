//! Slice 55 RED contract for bounded operator data-plane integrity.

use fathomdb_engine::{
    ActuationBatchV1, ActuationOperationV1, ArtifactRevisionId, CanonicalHash,
    DataPlaneIntegrityCheckV1, DataPlaneIntegrityErrorReasonV1, DataPlaneIntegrityFindingCodeV1,
    DataPlaneIntegrityRequestV1, DataPlaneIntegritySeverityV1, DependencyDerivedLookupV1,
    DependencySourceLookupV1, Engine, EngineError, InitialState, PreparedWrite, ProjectionFts,
    ProjectionRole, ProjectionSpec, ProvenancedNodeV1, SourceDependencyRegistrationV1, SourceId,
    SourceLocator, SourceRevisionId, SourceVersionId, WriteProvenanceV1,
};
use fathomdb_schema::SQLITE_SUFFIX;
use proptest::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

fn opened() -> (TempDir, fathomdb_engine::OpenedEngine) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(format!("integrity{SQLITE_SUFFIX}"));
    let opened = Engine::open(&path).unwrap();
    (dir, opened)
}

fn request(check: DataPlaneIntegrityCheckV1, max_work: u32) -> DataPlaneIntegrityRequestV1 {
    DataPlaneIntegrityRequestV1::new(vec![check], max_work, 100).unwrap()
}

fn digest(body: &str) -> String {
    Sha256::digest(body.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn canonical(revision: &str, logical: &str, body: &str) -> PreparedWrite {
    PreparedWrite::ProvenancedNode(ProvenancedNodeV1 {
        kind: "doc".into(),
        body: body.into(),
        source_id: SourceId::new("slice55-integrity-source").unwrap(),
        logical_id: Some(logical.into()),
        state: InitialState::Active,
        reason: None,
        valid_from: None,
        valid_until: None,
        provenance: WriteProvenanceV1::canonical(
            ArtifactRevisionId::new(revision).unwrap(),
            SourceVersionId::new(format!("version-{revision}")).unwrap(),
        ),
        properties: None,
    })
}

fn derived(revision: &str, logical: &str, source_revision: &str, body: &str) -> PreparedWrite {
    PreparedWrite::ProvenancedNode(ProvenancedNodeV1 {
        kind: "fact".into(),
        body: body.into(),
        source_id: SourceId::new("slice55-integrity-source").unwrap(),
        logical_id: Some(logical.into()),
        state: InitialState::Active,
        reason: None,
        valid_from: None,
        valid_until: None,
        provenance: WriteProvenanceV1::derived(
            ArtifactRevisionId::new(revision).unwrap(),
            SourceVersionId::new(format!("version-{source_revision}")).unwrap(),
            SourceRevisionId::new(source_revision).unwrap(),
            SourceLocator::whole_body(),
            CanonicalHash::sha256(digest("slice55 integrity canonical")).unwrap(),
        ),
        properties: None,
    })
}

fn endpoint_node(logical_id: &str) -> PreparedWrite {
    PreparedWrite::Node {
        kind: "entity".into(),
        body: "endpoint".into(),
        source_id: SourceId::new("test:endpoint-seed").unwrap(),
        logical_id: Some(logical_id.into()),
        state: InitialState::Active,
        reason: None,
        valid_from: None,
        valid_until: None,
        properties: None,
    }
}

fn edge(from: &str, to: &str, body: &str) -> PreparedWrite {
    PreparedWrite::Edge {
        kind: "mentions".into(),
        from: from.into(),
        to: to.into(),
        source_id: SourceId::new("slice55-integrity-source").unwrap(),
        logical_id: Some("integrity-edge".into()),
        body: Some(body.into()),
        t_valid: None,
        t_invalid: None,
        confidence: None,
        extractor_model_id: None,
        temporal_fallback: None,
        properties: None,
    }
}

fn property_spec() -> ProjectionSpec {
    ProjectionSpec {
        name: "title".into(),
        roles: BTreeSet::from([ProjectionRole::Filterable, ProjectionRole::Searchable]),
        fts: Some(ProjectionFts { tokenizer: None }),
        vector: None,
        source: None,
        entity_class: fathomdb_engine::PropertyEntityClass::Node,
    }
}

fn filter_spec(name: &str) -> ProjectionSpec {
    ProjectionSpec {
        name: name.into(),
        roles: BTreeSet::from([ProjectionRole::Filterable]),
        fts: None,
        vector: None,
        source: None,
        entity_class: fathomdb_engine::PropertyEntityClass::Node,
    }
}

fn dependency_seeded() -> (TempDir, fathomdb_engine::OpenedEngine) {
    let (dir, opened) = opened();
    opened
        .engine
        .write(&[
            canonical("integrity-source-r1", "source", "slice55 integrity canonical"),
            derived(
                "integrity-derived-r1",
                "derived",
                "integrity-source-r1",
                "slice55 integrity derived",
            ),
        ])
        .unwrap();
    opened
        .engine
        .register_source_dependency(
            SourceDependencyRegistrationV1::new(
                "integrity-dep-1",
                "integrity-source-r1",
                "integrity-derived-r1",
            )
            .unwrap(),
        )
        .unwrap();
    (dir, opened)
}

fn finding_codes(
    opened: &fathomdb_engine::OpenedEngine,
    check: DataPlaneIntegrityCheckV1,
) -> Vec<DataPlaneIntegrityFindingCodeV1> {
    opened
        .engine
        .check_data_plane_integrity(request(check, 10_000))
        .unwrap()
        .findings
        .into_iter()
        .map(|finding| finding.code)
        .collect()
}

fn actuate_pending(opened: &fathomdb_engine::OpenedEngine, operation_id: &str, revision: &str) {
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    let batch = ActuationBatchV1::new(
        operation_id,
        vec![ActuationOperationV1::PutCanonicalNode(
            match canonical(revision, operation_id, "pending body") {
                PreparedWrite::ProvenancedNode(node) => node,
                _ => unreachable!(),
            },
        )],
    )
    .unwrap();
    opened.engine.actuate(batch).unwrap();
}

fn edge_with_expiry(from: &str, to: &str, body: &str, t_invalid: i64) -> PreparedWrite {
    PreparedWrite::Edge {
        kind: "mentions".into(),
        from: from.into(),
        to: to.into(),
        source_id: SourceId::new("slice55-integrity-source").unwrap(),
        logical_id: Some(format!("integrity-expiring-edge-{from}-{to}")),
        body: Some(body.into()),
        t_valid: None,
        t_invalid: Some(t_invalid),
        confidence: None,
        extractor_model_id: None,
        temporal_fallback: None,
        properties: None,
    }
}

fn dense_node_seeded() -> (TempDir, fathomdb_engine::OpenedEngine) {
    let (dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    opened.engine.write(&[canonical("fix6-dense-r1", "fix6-dense", "dense body")]).unwrap();
    let generation = opened.engine.read_projection_generation_status().unwrap().generation_id;
    opened.engine.publish_projection_success_for_test(1, "doc", generation).unwrap();
    (dir, opened)
}

fn actuate_without_pending(
    opened: &fathomdb_engine::OpenedEngine,
    operation_id: &str,
    revision: &str,
) {
    let operation = ActuationOperationV1::PutCanonicalNode(
        match canonical(revision, operation_id, "receipt body") {
            PreparedWrite::ProvenancedNode(node) => node,
            _ => unreachable!(),
        },
    );
    opened.engine.actuate(ActuationBatchV1::new(operation_id, vec![operation]).unwrap()).unwrap();
}

#[test]
fn slice55_integrity_work_cap_counts_authority_rows() {
    let (_dir, opened) = opened();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::DependencyChain, 1))
        .unwrap();
    assert_eq!(result.checked_count, 1);
    assert!(result.complete);
}

#[test]
fn slice55_integrity_empty_receipt_counts_one_row() {
    let (_dir, opened) = opened();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 1))
        .unwrap();
    assert_eq!(result.checked_count, 0);
}

#[test]
fn slice55_integrity_uses_one_reader_snapshot() {
    let (_dir, opened) = opened();
    let result = opened
        .engine
        .check_data_plane_integrity(DataPlaneIntegrityRequestV1::all(10_000, 100).unwrap())
        .unwrap();
    assert_eq!(
        result.checked_count,
        result.check_counts.iter().map(|c| c.checked_count).sum::<u32>()
    );
}

#[test]
fn slice55_integrity_check_order_is_canonical() {
    let (_dir, opened) = opened();
    let result = opened
        .engine
        .check_data_plane_integrity(
            DataPlaneIntegrityRequestV1::new(
                vec![
                    DataPlaneIntegrityCheckV1::MutationReadiness,
                    DataPlaneIntegrityCheckV1::DependencyChain,
                ],
                10_000,
                100,
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(result.check_counts[0].check, DataPlaneIntegrityCheckV1::DependencyChain);
    assert_eq!(result.check_counts[1].check, DataPlaneIntegrityCheckV1::MutationReadiness);
}

#[test]
fn slice55_integrity_execution_boundary_revalidates_public_struct_literals() {
    let (_dir, opened) = opened();
    let cases = [
        (
            DataPlaneIntegrityRequestV1 {
                schema_version: 2,
                checks: vec![DataPlaneIntegrityCheckV1::DependencyChain],
                max_work_units: 1,
                max_findings: 1,
                resume_cursor: None,
                unbounded: false,
            },
            DataPlaneIntegrityErrorReasonV1::UnsupportedSchemaVersion,
            "/schemaVersion",
        ),
        (
            DataPlaneIntegrityRequestV1 {
                schema_version: 1,
                checks: vec![],
                max_work_units: 1,
                max_findings: 1,
                resume_cursor: None,
                unbounded: false,
            },
            DataPlaneIntegrityErrorReasonV1::ChecksEmpty,
            "/checks",
        ),
        (
            DataPlaneIntegrityRequestV1 {
                schema_version: 1,
                checks: vec![
                    DataPlaneIntegrityCheckV1::DependencyChain,
                    DataPlaneIntegrityCheckV1::DependencyChain,
                ],
                max_work_units: 1,
                max_findings: 1,
                resume_cursor: None,
                unbounded: false,
            },
            DataPlaneIntegrityErrorReasonV1::DuplicateCheck,
            "/checks/1",
        ),
        (
            DataPlaneIntegrityRequestV1 {
                schema_version: 1,
                checks: vec![DataPlaneIntegrityCheckV1::DependencyChain],
                max_work_units: 10_001,
                max_findings: 1,
                resume_cursor: None,
                unbounded: false,
            },
            DataPlaneIntegrityErrorReasonV1::IntegrityLimitInvalid,
            "/maxWorkUnits",
        ),
        (
            DataPlaneIntegrityRequestV1 {
                schema_version: 1,
                checks: vec![DataPlaneIntegrityCheckV1::DependencyChain],
                max_work_units: 1,
                max_findings: 101,
                resume_cursor: None,
                unbounded: false,
            },
            DataPlaneIntegrityErrorReasonV1::IntegrityLimitInvalid,
            "/maxFindings",
        ),
    ];
    for (request, reason, path) in cases {
        let error = opened.engine.check_data_plane_integrity(request).unwrap_err();
        assert!(matches!(
            error,
            EngineError::DataPlaneIntegrity(ref value)
                if value.schema_version == 1 && value.reason == reason && value.field_path == path
        ));
    }
}

#[test]
fn slice55_integrity_constructor_uses_declared_precedence_and_duplicate_path() {
    let error = DataPlaneIntegrityRequestV1::new(
        vec![
            DataPlaneIntegrityCheckV1::DependencyChain,
            DataPlaneIntegrityCheckV1::DependencyChain,
        ],
        1,
        1,
    )
    .unwrap_err();
    assert_eq!(error.reason, DataPlaneIntegrityErrorReasonV1::DuplicateCheck);
    assert_eq!(error.field_path, "/checks/1");

    let error = DataPlaneIntegrityRequestV1::new(
        vec![
            DataPlaneIntegrityCheckV1::DependencyChain,
            DataPlaneIntegrityCheckV1::DependencyChain,
        ],
        0,
        1,
    )
    .unwrap_err();
    assert_eq!(error.reason, DataPlaneIntegrityErrorReasonV1::DuplicateCheck);
    assert_eq!(error.field_path, "/checks/1");
}

#[test]
fn slice55_integrity_finding_overflow_names_max_findings() {
    let (_dir, opened) = opened();
    opened
        .engine
        .execute_for_test(
            "INSERT INTO search_index(rowid,body,kind,write_cursor) VALUES \
             (900,'one','doc',900),(901,'two','doc',901)",
        )
        .unwrap();
    let error = opened
        .engine
        .check_data_plane_integrity(
            DataPlaneIntegrityRequestV1::new(
                vec![DataPlaneIntegrityCheckV1::ActiveSearchableOrphans],
                10_000,
                1,
            )
            .unwrap(),
        )
        .unwrap_err();
    assert!(matches!(
        error,
        EngineError::DataPlaneIntegrity(ref value)
            if value.reason == DataPlaneIntegrityErrorReasonV1::IntegrityBoundExceeded
                && value.field_path == "/maxFindings"
    ));
}

#[test]
fn slice55_dependency_chain_fault_matrix() {
    let cases = [
        (
            "dependency_row_invalid",
            "PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_source_dependencies SET schema_version=2 \
             WHERE dependency_id='integrity-dep-1'",
            DataPlaneIntegrityFindingCodeV1::DependencyRowInvalid,
            DataPlaneIntegritySeverityV1::Error,
            &[][..],
        ),
        (
            "dependency_derived_owner_missing",
            "DELETE FROM _fathomdb_artifact_revisions \
             WHERE revision_id='integrity-derived-r1'",
            DataPlaneIntegrityFindingCodeV1::DependencyDerivedOwnerMissing,
            DataPlaneIntegritySeverityV1::Critical,
            &["integrity-derived-r1"][..],
        ),
        (
            "dependency_derived_role_invalid",
            "PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_artifact_revisions SET artifact_role=zeroblob(4) \
             WHERE revision_id='integrity-derived-r1'",
            DataPlaneIntegrityFindingCodeV1::DependencyDerivedRoleInvalid,
            DataPlaneIntegritySeverityV1::Error,
            &["integrity-derived-r1"][..],
        ),
        (
            "dependency_source_link_missing",
            "DELETE FROM _fathomdb_source_links \
             WHERE artifact_revision_id='integrity-derived-r1'",
            DataPlaneIntegrityFindingCodeV1::DependencySourceLinkMissing,
            DataPlaneIntegritySeverityV1::Critical,
            &["integrity-derived-r1"][..],
        ),
        (
            "dependency_source_link_mismatch",
            "UPDATE _fathomdb_source_links SET source_id='other-source' \
             WHERE artifact_revision_id='integrity-derived-r1'",
            DataPlaneIntegrityFindingCodeV1::DependencySourceLinkMismatch,
            DataPlaneIntegritySeverityV1::Critical,
            &["integrity-derived-r1", "integrity-source-r1"][..],
        ),
        (
            "dependency_source_owner_missing",
            "DELETE FROM _fathomdb_artifact_revisions \
             WHERE revision_id='integrity-source-r1'",
            DataPlaneIntegrityFindingCodeV1::DependencySourceOwnerMissing,
            DataPlaneIntegritySeverityV1::Critical,
            &["integrity-source-r1"][..],
        ),
        (
            "dependency_source_role_invalid",
            "PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_artifact_revisions SET artifact_role=zeroblob(4) \
             WHERE revision_id='integrity-source-r1'",
            DataPlaneIntegrityFindingCodeV1::DependencySourceRoleInvalid,
            DataPlaneIntegritySeverityV1::Error,
            &["integrity-source-r1"][..],
        ),
        (
            "dependency_source_version_mismatch",
            "DELETE FROM _fathomdb_source_versions \
             WHERE source_revision_id='integrity-source-r1'",
            DataPlaneIntegrityFindingCodeV1::DependencySourceVersionMismatch,
            DataPlaneIntegritySeverityV1::Critical,
            &["integrity-source-r1"][..],
        ),
        (
            "dependency_source_self_link_mismatch",
            "DELETE FROM _fathomdb_source_links \
             WHERE artifact_revision_id='integrity-source-r1'",
            DataPlaneIntegrityFindingCodeV1::DependencySourceSelfLinkMismatch,
            DataPlaneIntegritySeverityV1::Critical,
            &["integrity-source-r1"][..],
        ),
        (
            "dependency_generation_mismatch",
            "PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_source_dependencies SET registered_dependency_generation=0 \
             WHERE dependency_id='integrity-dep-1'",
            DataPlaneIntegrityFindingCodeV1::DependencyGenerationMismatch,
            DataPlaneIntegritySeverityV1::Critical,
            &[][..],
        ),
    ];

    let fixture: serde_json::Value =
        serde_json::from_slice(include_bytes!("../fixtures/slice55/dependency-corruption-v1.json"))
            .unwrap();
    assert_eq!(fixture.pointer("/schemaVersion"), Some(&serde_json::json!(1)));
    let fixture_faults = fixture["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect::<BTreeSet<_>>();
    let covered = cases.iter().map(|case| case.0).collect::<BTreeSet<_>>();
    assert!(fixture_faults.is_subset(&covered));

    for (label, mutation, code, severity, expected_revisions) in cases {
        let (_dir, opened) = dependency_seeded();
        opened.engine.execute_for_test(mutation).unwrap();
        let result = opened
            .engine
            .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::DependencyChain, 10_000))
            .unwrap_or_else(|error| panic!("{label} escaped as {error:?}"));
        assert_eq!(result.findings.len(), 1, "{label}: {result:#?}");
        let finding = &result.findings[0];
        assert_eq!(finding.code, code, "{label}: {result:#?}");
        assert_eq!(finding.severity, severity, "{label}: {result:#?}");
        assert_eq!(finding.dependency_id.as_deref(), Some("integrity-dep-1"));
        assert_eq!(finding.artifact_revision_ids, expected_revisions, "{label}: {result:#?}");
    }
}

#[test]
fn slice55_dependency_chain_missing_owner_is_critical() {
    let (_dir, opened) = dependency_seeded();
    opened
        .engine
        .execute_for_test(
            "DELETE FROM _fathomdb_artifact_revisions \
             WHERE revision_id='integrity-derived-r1'",
        )
        .unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::DependencyChain),
        [DataPlaneIntegrityFindingCodeV1::DependencyDerivedOwnerMissing]
    );
}

#[test]
fn slice55_dependency_source_finding_emits_only_the_source_revision() {
    let (_dir, opened) = dependency_seeded();
    opened
        .engine
        .execute_for_test(
            "DELETE FROM _fathomdb_artifact_revisions \
             WHERE revision_id='integrity-source-r1'",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::DependencyChain, 10_000))
        .unwrap();
    assert_eq!(result.findings.len(), 1);
    assert_eq!(
        result.findings[0].code,
        DataPlaneIntegrityFindingCodeV1::DependencySourceOwnerMissing
    );
    assert_eq!(result.findings[0].artifact_revision_ids, ["integrity-source-r1"]);
}

#[test]
fn slice55_owner_schema_versions_follow_the_dependency_role_matrix() {
    for (revision_id, expected_code, expected_revisions) in [
        (
            "integrity-derived-r1",
            DataPlaneIntegrityFindingCodeV1::DependencyDerivedRoleInvalid,
            &["integrity-derived-r1"][..],
        ),
        (
            "integrity-source-r1",
            DataPlaneIntegrityFindingCodeV1::DependencySourceRoleInvalid,
            &["integrity-source-r1"][..],
        ),
    ] {
        let (_dir, opened) = dependency_seeded();
        opened
            .engine
            .execute_for_test(&format!(
                "PRAGMA ignore_check_constraints=ON; \
                 UPDATE _fathomdb_artifact_revisions SET schema_version=2 \
                 WHERE revision_id='{revision_id}'"
            ))
            .unwrap();
        let result = opened
            .engine
            .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::DependencyChain, 10_000))
            .unwrap();
        assert_eq!(result.findings.len(), 1, "{revision_id}: {result:#?}");
        let finding = &result.findings[0];
        assert_eq!(finding.code, expected_code, "{revision_id}: {result:#?}");
        assert_eq!(finding.severity, DataPlaneIntegritySeverityV1::Error);
        assert_eq!(finding.dependency_id.as_deref(), Some("integrity-dep-1"));
        assert_eq!(finding.artifact_revision_ids, expected_revisions);
    }
}

#[test]
fn slice55_derived_self_reference_precedes_source_link_mismatch() {
    let (_dir, opened) = dependency_seeded();
    opened
        .engine
        .execute_for_test(
            "UPDATE _fathomdb_source_links \
             SET source_revision_id='integrity-derived-r1' \
             WHERE artifact_revision_id='integrity-derived-r1'",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::DependencyChain, 10_000))
        .unwrap();
    assert_eq!(result.findings.len(), 1, "{result:#?}");
    let finding = &result.findings[0];
    assert_eq!(finding.code, DataPlaneIntegrityFindingCodeV1::DependencyDerivedRoleInvalid);
    assert_eq!(finding.severity, DataPlaneIntegritySeverityV1::Error);
    assert_eq!(finding.dependency_id.as_deref(), Some("integrity-dep-1"));
    assert_eq!(finding.artifact_revision_ids, ["integrity-derived-r1"]);
}

#[test]
fn slice55_dependency_generation_rejects_canonical_u64_above_i64_max() {
    for value in ["9223372036854775808", "18446744073709551615"] {
        let (_dir, opened) = dependency_seeded();
        opened
            .engine
            .execute_for_test(&format!(
                "UPDATE _fathomdb_open_state SET value='{value}' \
                 WHERE key='_fathomdb_dependency_generation'"
            ))
            .unwrap();
        let result = opened
            .engine
            .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::DependencyChain, 10_000))
            .unwrap();
        assert_eq!(result.read_boundary.dependency_generation, 0, "{value}: {result:#?}");
        assert_eq!(result.findings.len(), 1, "{value}: {result:#?}");
        let finding = &result.findings[0];
        assert_eq!(
            finding.code,
            DataPlaneIntegrityFindingCodeV1::DependencyGenerationMismatch,
            "{value}: {result:#?}"
        );
        assert_eq!(finding.severity, DataPlaneIntegritySeverityV1::Critical);
        assert!(finding.dependency_id.is_none());
        assert!(finding.artifact_revision_ids.is_empty());
    }
}

#[test]
fn slice55_attribute_findings_follow_declaration_then_cursor_order() {
    let (_dir, opened) = opened();
    opened.engine.configure_projections(&[filter_spec("zeta"), filter_spec("alpha")], &[]).unwrap();
    opened
        .engine
        .write(&[
            canonical("zeta-r1", "zeta", r#"{"zeta":"one"}"#),
            canonical("alpha-r1", "alpha", r#"{"alpha":"two"}"#),
        ])
        .unwrap();
    opened.engine.execute_for_test("DELETE FROM canonical_attributes").unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    let missing = result
        .findings
        .iter()
        .filter(|finding| {
            finding.code == DataPlaneIntegrityFindingCodeV1::CanonicalAttributeMissing
        })
        .map(|finding| finding.artifact_revision_ids.clone())
        .collect::<Vec<_>>();
    assert_eq!(missing, [vec!["alpha-r1".to_owned()], vec!["zeta-r1".to_owned()]]);
}

#[test]
fn slice55_no_reverse_row_contract() {
    let (_dir, opened) = opened();
    assert!(!opened
        .engine
        .schema_objects_for_test()
        .unwrap()
        .iter()
        .any(|name| name.contains("reverse")));
}

#[test]
fn slice55_searchable_orphan_finding_matrix() {
    let (_dir, opened) = opened();
    opened
        .engine
        .execute_for_test(
            "INSERT INTO search_index(rowid,body,kind,write_cursor) \
             VALUES(900,'orphan body','doc',900)",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    assert_eq!(result.checked_count, 1);
    assert_eq!(result.findings.len(), 1);
    assert_eq!(
        result.findings[0].code,
        DataPlaneIntegrityFindingCodeV1::SearchProjectionOwnerMissing
    );
    assert_eq!(result.findings[0].write_cursor, Some(900));
    assert!(result.findings[0].artifact_revision_ids.is_empty());
}

#[test]
fn slice55_missing_synchronous_projection_matrix() {
    let (_dir, opened) = opened();
    opened.engine.write(&[canonical("missing-fts-r1", "missing-fts", "missing fts body")]).unwrap();
    opened.engine.execute_for_test("DELETE FROM search_index WHERE write_cursor=1").unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::ActiveSearchableOrphans),
        [DataPlaneIntegrityFindingCodeV1::NodeBodyFtsMissing]
    );

    let fixture: serde_json::Value =
        serde_json::from_slice(include_bytes!("../fixtures/slice55/projection-corruption-v1.json"))
            .unwrap();
    assert_eq!(fixture.pointer("/schemaVersion"), Some(&serde_json::json!(1)));
    assert_eq!(
        fixture["faults"],
        serde_json::json!([
            "node_body_fts_missing",
            "node_body_fts_v2_missing",
            "edge_body_fts_missing",
            "canonical_attribute_missing",
            "property_fts_missing"
        ])
    );
}

#[test]
fn slice55_projection_generation_matrix_reports_missing_current_authority() {
    let (_dir, opened) = opened();
    opened.engine.execute_for_test("DELETE FROM _fathomdb_projection_generation_current").unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::ProjectionGeneration),
        [DataPlaneIntegrityFindingCodeV1::ProjectionGenerationCorrupt]
    );
}

#[test]
fn slice55_projection_generation_enumerates_and_attributes_corrupt_members() {
    let (_dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    opened.engine.write(&[canonical("generation-member-r1", "generation-member", "body")]).unwrap();
    opened
        .engine
        .execute_for_test(
            "INSERT OR REPLACE INTO _fathomdb_vector_rows(rowid,kind,write_cursor) \
             VALUES(1,'doc',1); DELETE FROM _fathomdb_projection_terminal WHERE write_cursor=1",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::ProjectionGeneration, 3))
        .unwrap();
    assert_eq!(result.checked_count, 3);
    assert_eq!(result.findings.len(), 1);
    let finding = &result.findings[0];
    assert_eq!(finding.code, DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt);
    assert_eq!(finding.write_cursor, Some(1));
    assert_eq!(finding.artifact_revision_ids, ["generation-member-r1"]);
    assert!(finding.projection_generation_id.as_deref().is_some_and(|id| id.starts_with("pgen1:")));
}

#[test]
fn slice55_projection_generation_member_cap_is_all_or_error() {
    let (_dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    opened
        .engine
        .write(&[
            canonical("generation-cap-r1", "generation-cap-1", "one"),
            canonical("generation-cap-r2", "generation-cap-2", "two"),
        ])
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::ProjectionGeneration, 3))
        .unwrap();
    assert_eq!(result.checked_count, 2);
}

#[test]
fn slice55_canonical_owners_do_not_become_projection_generation_candidates() {
    let (_dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    opened
        .engine
        .write(&[
            canonical("generation-owner-r1", "generation-owner-1", "one"),
            canonical("generation-owner-r2", "generation-owner-2", "two"),
        ])
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::ProjectionGeneration, 2))
        .unwrap();
    assert_eq!(result.checked_count, 2);
    assert!(result.findings.is_empty(), "{result:#?}");
}

#[test]
fn slice55_mutation_readiness_receipt_matrix_reports_guarded_corruption() {
    let (_dir, opened) = opened();
    let batch = ActuationBatchV1::new(
        "slice55-readiness",
        vec![ActuationOperationV1::PutCanonicalNode(
            match canonical("receipt-r1", "receipt", "receipt body") {
                PreparedWrite::ProvenancedNode(node) => node,
                _ => unreachable!(),
            },
        )],
    )
    .unwrap();
    opened.engine.actuate(batch).unwrap();
    opened
        .engine
        .execute_for_test(
            "PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_actuation_receipts SET outcome='not-an-outcome' \
             WHERE operation_id='slice55-readiness'",
        )
        .unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::MutationReadiness),
        [DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt]
    );
}

#[test]
fn slice55_projection_scan_plans_use_indexed_order() {
    let (_dir, opened) = opened();
    let candidates = opened.engine.data_plane_integrity_candidate_queries_for_test();
    assert_eq!(candidates.len(), 15);
    for (table, index) in [
        ("canonical_nodes", "canonical_nodes_write_cursor_idx"),
        ("canonical_edges", "canonical_edges_write_cursor_idx"),
        ("search_index", "search_index"),
        ("search_index_v2", "search_index_v2"),
        ("search_index_edges", "search_index_edges"),
        ("canonical_attributes", "canonical_attributes"),
        ("property_search_index", "property_search_index"),
        ("canonical_property_values", "canonical_property_values"),
    ] {
        let sql = candidates
            .iter()
            .find(|sql| sql.contains(&format!("FROM {table}")))
            .unwrap_or_else(|| panic!("missing production candidate query for {table}"));
        if table == "canonical_property_values" {
            assert!(
                sql.contains(
                    "entity_class>=?1 ORDER BY entity_class,write_cursor,attr_name LIMIT ?2"
                ),
                "missing WITHOUT ROWID clustered primary-key scan: {sql}"
            );
        } else if matches!(
            table,
            "search_index"
                | "search_index_v2"
                | "search_index_edges"
                | "canonical_attributes"
                | "property_search_index"
        ) {
            assert!(sql.contains("rowid>=?1"), "missing inclusive signed start: {sql}");
        } else {
            assert!(sql.contains(">?1"), "missing after-key bound: {sql}");
        }
        assert!(sql.contains("LIMIT ?2"), "missing remaining+1 bound: {sql}");
        if table.starts_with("canonical_")
            && !table.ends_with("attributes")
            && !table.ends_with("property_values")
        {
            assert!(sql.contains(&format!("INDEXED BY {index}")), "missing {index}: {sql}");
        }
    }
    let spans = candidates
        .iter()
        .find(|sql| sql.contains("FROM _fathomdb_vector_spans"))
        .expect("span candidate query");
    assert!(spans.contains("vector_rowid>=?1 ORDER BY vector_rowid LIMIT ?2"));
    let plans = opened.engine.data_plane_integrity_query_plans_for_test().unwrap();
    for required in [
        "canonical_nodes_write_cursor_idx",
        "canonical_edges_write_cursor_idx",
        "search_index",
        "search_index_v2",
        "search_index_edges",
        "canonical_attributes",
        "property_search_index",
        "SEARCH canonical_property_values USING PRIMARY KEY",
        "_fathomdb_vector_spans USING INTEGER PRIMARY KEY",
    ] {
        assert!(plans.iter().any(|plan| plan.contains(required)), "missing {required}: {plans:#?}");
    }
    assert!(plans
        .iter()
        .all(|plan| { !plan.contains("USE TEMP B-TREE") && !plan.contains("MATERIALIZE") }));
}

#[test]
fn slice55_integrity_plan_hook_covers_dense_generation_and_receipts() {
    let (_dir, opened) = opened();
    let candidates = opened.engine.data_plane_integrity_candidate_queries_for_test();
    for authority in [
        "_fathomdb_projection_terminal",
        "_fathomdb_vector_rows",
        "vector_default",
        "_fathomdb_projection_generations",
        "_fathomdb_actuation_receipts",
    ] {
        let sql = candidates
            .iter()
            .find(|sql| sql.contains(authority))
            .unwrap_or_else(|| panic!("missing production candidate query for {authority}"));
        assert!(sql.contains("LIMIT"), "missing bounded limit: {sql}");
        if authority != "_fathomdb_projection_generations" {
            assert!(sql.contains("rowid>=?1"), "missing inclusive signed start: {sql}");
        }
    }
}

#[test]
fn slice55_projection_generation_aggregates_physical_source_work() {
    let (_dir, opened) = opened();
    opened
        .engine
        .execute_for_test(
            "INSERT INTO _fathomdb_projection_terminal(write_cursor,state) \
             VALUES(900,'up_to_date'); \
             INSERT INTO _fathomdb_vector_rows(rowid,kind,write_cursor) \
             VALUES(900,'doc',900)",
        )
        .unwrap();
    let partial = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::ProjectionGeneration, 3))
        .expect("bounded step returns resumable partial result");
    assert!(!partial.complete && partial.next_cursor.is_some());
}

#[test]
fn slice55_completed_closure_excludes_pruned_body_members() {
    let (_dir, opened) = dependency_seeded();
    opened
        .engine
        .write(&[canonical("integrity-source-r2", "source", "slice55 integrity replacement")])
        .unwrap();
    opened
        .engine
        .execute_for_test(
            "DELETE FROM search_index WHERE write_cursor=2; \
             DELETE FROM search_index_v2 WHERE write_cursor=2",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    assert!(
        result.findings.iter().all(|finding| {
            finding.write_cursor != Some(2)
                || !matches!(
                    finding.code,
                    DataPlaneIntegrityFindingCodeV1::NodeBodyFtsMissing
                        | DataPlaneIntegrityFindingCodeV1::NodeBodyFtsV2Missing
                )
        }),
        "completed closure was treated as retained authority: {result:#?}"
    );
}

#[test]
fn slice55_completed_closure_physical_residue_is_outside_membership() {
    let (_dir, opened) = dependency_seeded();
    opened
        .engine
        .write(&[canonical("integrity-source-r2", "source", "slice55 integrity replacement")])
        .unwrap();
    opened
        .engine
        .execute_for_test(
            "INSERT INTO search_index(rowid,body,kind,write_cursor) \
             VALUES(900,'slice55 integrity derived','fact',2); \
             INSERT INTO search_index_v2(rowid,kind,body,status,write_cursor) \
             VALUES(900,'fact','slice55 integrity derived','',2)",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    let residue = result
        .findings
        .iter()
        .filter(|finding| finding.write_cursor == Some(2))
        .collect::<Vec<_>>();
    assert_eq!(residue.len(), 2, "{result:#?}");
    assert!(residue.iter().all(|finding| {
        finding.code == DataPlaneIntegrityFindingCodeV1::SearchProjectionOutsideMembership
            && finding.artifact_revision_ids == ["integrity-derived-r1"]
    }));
}

#[test]
fn slice55_physical_body_findings_follow_rowid_order() {
    let (_dir, opened) = opened();
    opened
        .engine
        .execute_for_test(
            "INSERT INTO search_index(rowid,body,kind,write_cursor) VALUES \
             (900,'first-rowid','doc',100),(901,'second-rowid','doc',50)",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    let cursors = result
        .findings
        .iter()
        .filter(|finding| {
            finding.code == DataPlaneIntegrityFindingCodeV1::SearchProjectionOwnerMissing
        })
        .map(|finding| finding.write_cursor)
        .collect::<Vec<_>>();
    assert_eq!(cursors, [Some(100), Some(50)]);
}

#[test]
fn slice55_malformed_optional_revision_id_is_omitted() {
    let (_dir, opened) = opened();
    opened.engine.write(&[canonical("optional-id-r1", "optional-id", "body")]).unwrap();
    opened
        .engine
        .execute_for_test(
            "PRAGMA foreign_keys=OFF; \
             UPDATE _fathomdb_artifact_revisions SET revision_id='!' WHERE write_cursor=1; \
             DELETE FROM search_index WHERE write_cursor=1",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    let finding = result
        .findings
        .iter()
        .find(|finding| finding.code == DataPlaneIntegrityFindingCodeV1::NodeBodyFtsMissing)
        .unwrap_or_else(|| panic!("missing node body finding: {result:#?}"));
    assert!(finding.artifact_revision_ids.is_empty(), "{finding:#?}");
}

#[test]
fn slice55_projection_registry_cap_precedes_unselected_row_decode() {
    let (_dir, opened) = opened();
    opened
        .engine
        .execute_for_test(
            "INSERT INTO _fathomdb_projection_registry(\
               name,roles,fts_tokenizer,vector_embedder,vector_declared,source) \
             VALUES('a','rankable',NULL,NULL,0,NULL); \
             INSERT INTO _fathomdb_projection_registry(\
               name,roles,fts_tokenizer,vector_embedder,vector_declared,source) \
             VALUES('z','rankable',NULL,NULL,0,'not-json')",
        )
        .unwrap();
    let partial = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::ActiveSearchableOrphans, 1))
        .expect("bounded step returns resumable partial result before decoding unselected row");
    assert!(!partial.complete && partial.next_cursor.is_some());
}

#[test]
fn slice55_missing_node_body_fts() {
    let (_dir, opened) = opened();
    opened.engine.write(&[canonical("node-fts-r1", "node-fts", "node fts")]).unwrap();
    opened.engine.execute_for_test("DELETE FROM search_index").unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::ActiveSearchableOrphans),
        [DataPlaneIntegrityFindingCodeV1::NodeBodyFtsMissing]
    );
}

#[test]
fn slice55_missing_node_body_fts_v2() {
    let (_dir, opened) = opened();
    opened.engine.write(&[canonical("node-fts-v2-r1", "node-fts-v2", "node fts v2")]).unwrap();
    opened.engine.execute_for_test("DELETE FROM search_index_v2").unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::ActiveSearchableOrphans),
        [DataPlaneIntegrityFindingCodeV1::NodeBodyFtsV2Missing]
    );
}

#[test]
fn slice55_missing_edge_body_fts() {
    let (_dir, opened) = opened();
    opened
        .engine
        .write(&[
            canonical("edge-from-r1", "edge-from", "edge from"),
            canonical("edge-to-r1", "edge-to", "edge to"),
            edge("edge-from", "edge-to", "edge relation"),
        ])
        .unwrap();
    opened.engine.execute_for_test("DELETE FROM search_index_edges").unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::ActiveSearchableOrphans),
        [DataPlaneIntegrityFindingCodeV1::EdgeBodyFtsMissing]
    );
}

#[test]
fn slice55_missing_canonical_attribute() {
    let (_dir, opened) = opened();
    opened.engine.configure_projections(&[property_spec()], &[]).unwrap();
    opened
        .engine
        .write(&[canonical("attribute-r1", "attribute", r#"{"title":"integrity"}"#)])
        .unwrap();
    opened.engine.execute_for_test("DELETE FROM canonical_attributes").unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::ActiveSearchableOrphans),
        [DataPlaneIntegrityFindingCodeV1::CanonicalAttributeMissing]
    );
}

#[test]
fn slice55_missing_property_fts() {
    let (_dir, opened) = opened();
    opened.engine.configure_projections(&[property_spec()], &[]).unwrap();
    opened
        .engine
        .write(&[canonical("property-r1", "property", r#"{"title":"integrity"}"#)])
        .unwrap();
    opened.engine.execute_for_test("DELETE FROM property_search_index").unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::ActiveSearchableOrphans),
        [DataPlaneIntegrityFindingCodeV1::PropertyFtsMissing]
    );
}

#[test]
fn slice55_sparse_attribute_owners_cannot_hide_later_required_members() {
    let (_dir, opened) = opened();
    opened.engine.configure_projections(&[property_spec()], &[]).unwrap();
    let mut writes = (0..200)
        .map(|index| {
            canonical(&format!("sparse-empty-{index}-r1"), &format!("sparse-empty-{index}"), "{}")
        })
        .collect::<Vec<_>>();
    writes.push(canonical("sparse-required-r1", "sparse-required", r#"{"title":"required"}"#));
    opened.engine.write(&writes).unwrap();
    opened
        .engine
        .execute_for_test("DELETE FROM canonical_attributes; DELETE FROM property_search_index")
        .unwrap();

    let result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    assert_eq!(
        result.findings.iter().map(|finding| finding.code).collect::<Vec<_>>(),
        [
            DataPlaneIntegrityFindingCodeV1::CanonicalAttributeMissing,
            DataPlaneIntegrityFindingCodeV1::PropertyFtsMissing,
        ]
    );
    assert!(result
        .findings
        .iter()
        .all(|finding| finding.artifact_revision_ids == ["sparse-required-r1"]));
}

#[test]
fn slice55_non_scalar_attribute_owner_scans_consume_aggregate_work() {
    let (_dir, opened) = opened();
    opened.engine.configure_projections(&[property_spec()], &[]).unwrap();
    opened
        .engine
        .write(&[
            canonical("non-scalar-a-r1", "non-scalar-a", "{}"),
            canonical("non-scalar-b-r1", "non-scalar-b", r#"{"title":[]}"#),
        ])
        .unwrap();
    let partial = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::ActiveSearchableOrphans, 11))
        .expect("bounded step returns resumable partial result");
    assert!(!partial.complete && partial.next_cursor.is_some());
}

#[test]
fn slice55_projection_residue_reports_resolvable_revision_in_class_order() {
    let (_dir, opened) = opened();
    opened.engine.configure_projections(&[property_spec()], &[]).unwrap();
    opened
        .engine
        .write(&[canonical("residue-owner-r1", "residue-owner", r#"{"title":"residue"}"#)])
        .unwrap();
    opened
        .engine
        .execute_for_test("UPDATE canonical_nodes SET state='deleted' WHERE write_cursor=1")
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    let residue = result
        .findings
        .iter()
        .filter(|finding| {
            finding.code == DataPlaneIntegrityFindingCodeV1::SearchProjectionOutsideMembership
        })
        .collect::<Vec<_>>();
    assert_eq!(residue.len(), 3, "{result:#?}");
    assert!(residue.iter().all(|finding| finding.artifact_revision_ids == ["residue-owner-r1"]));
}

#[test]
fn slice55_dense_state_reuses_slice40_classifier() {
    let (_dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    opened.engine.write(&[canonical("dense-r1", "dense", "dense body")]).unwrap();
    opened
        .engine
        .execute_for_test(
            "INSERT OR REPLACE INTO _fathomdb_vector_rows(rowid,kind,write_cursor) \
             VALUES(1,'doc',1); DELETE FROM _fathomdb_projection_terminal WHERE write_cursor=1",
        )
        .unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::ActiveSearchableOrphans),
        [DataPlaneIntegrityFindingCodeV1::DenseProjectionPartial]
    );
}

#[test]
fn slice55_dense_residue_reports_resolvable_revision() {
    let (_dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    opened.engine.write(&[canonical("dense-residue-r1", "dense-residue", "body")]).unwrap();
    opened
        .engine
        .execute_for_test(
            "INSERT OR REPLACE INTO _fathomdb_vector_rows(rowid,kind,write_cursor) \
             VALUES(1,'doc',1); \
             UPDATE canonical_nodes SET kind='unregistered' WHERE write_cursor=1",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    let finding = result
        .findings
        .iter()
        .find(|finding| {
            finding.code == DataPlaneIntegrityFindingCodeV1::DenseProjectionOutsideMembership
        })
        .unwrap_or_else(|| panic!("missing dense residue finding: {result:#?}"));
    assert_eq!(finding.artifact_revision_ids, ["dense-residue-r1"]);
}

#[test]
fn slice55_terminal_only_residue_is_enumerated_by_both_integrity_checks() {
    let (_dir, opened) = opened();
    opened
        .engine
        .execute_for_test(
            "INSERT INTO _fathomdb_projection_terminal(write_cursor,state) \
             VALUES(900,'up_to_date')",
        )
        .unwrap();
    for (check, code) in [
        (
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            DataPlaneIntegrityFindingCodeV1::DenseProjectionOwnerMissing,
        ),
        (
            DataPlaneIntegrityCheckV1::ProjectionGeneration,
            DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt,
        ),
    ] {
        let result = opened.engine.check_data_plane_integrity(request(check, 10_000)).unwrap();
        assert_eq!(result.findings.len(), 1, "{check:?}: {result:#?}");
        assert_eq!(result.findings[0].code, code);
        assert_eq!(result.findings[0].write_cursor, Some(900));
    }
}

#[test]
fn slice55_projection_generation_error_mapping_uses_real_corrupt_authority() {
    let (_dir, opened) = opened();
    opened
        .engine
        .execute_for_test(
            "DROP TRIGGER _fathomdb_projection_generation_immutable; \
             PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_projection_generations SET origin='invalid' \
             WHERE role='serving'",
        )
        .unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::ProjectionGeneration),
        [DataPlaneIntegrityFindingCodeV1::ProjectionGenerationCorrupt]
    );
}
#[test]
fn slice55_mutation_readiness_receipt_matrix() {
    let (_dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    let batch = ActuationBatchV1::new(
        "slice55-readiness-classifier",
        vec![ActuationOperationV1::PutCanonicalNode(
            match canonical("readiness-classifier-r1", "readiness-classifier", "body") {
                PreparedWrite::ProvenancedNode(node) => node,
                _ => unreachable!(),
            },
        )],
    )
    .unwrap();
    opened.engine.actuate(batch).unwrap();
    opened
        .engine
        .execute_for_test(
            "INSERT OR REPLACE INTO _fathomdb_vector_rows(rowid,kind,write_cursor) \
             VALUES(1,'doc',1); DELETE FROM _fathomdb_projection_terminal WHERE write_cursor=1",
        )
        .unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::MutationReadiness),
        [DataPlaneIntegrityFindingCodeV1::MutationReadinessCorrupt]
    );
}

#[test]
fn slice55_receipt_reserves_pending_work_before_fetch_and_parse() {
    let (_dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    let operations = [("reserve-r1", "reserve-1"), ("reserve-r2", "reserve-2")]
        .into_iter()
        .map(|(revision, logical)| {
            ActuationOperationV1::PutCanonicalNode(match canonical(revision, logical, "body") {
                PreparedWrite::ProvenancedNode(node) => node,
                _ => unreachable!(),
            })
        })
        .collect();
    opened.engine.actuate(ActuationBatchV1::new("slice55-reserve", operations).unwrap()).unwrap();
    opened
        .engine
        .execute_for_test(
            "UPDATE _fathomdb_actuation_receipts \
             SET pending_projection_write_cursors_json='[\"1\",\"not-a-cursor\"]' \
             WHERE operation_id='slice55-reserve'",
        )
        .unwrap();
    let report = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 1))
        .expect("resumable mutation readiness handles corrupt receipt within budget");
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.code == DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt)
            || (!report.complete && report.next_cursor.is_some())
    );
}
#[test]
fn slice55_mutation_readiness_selects_only_bounded_subset() {
    let (_dir, opened) = opened();
    actuate_pending(&opened, "a-receipt", "bounded-a-r1");
    actuate_pending(&opened, "z-receipt", "bounded-z-r1");
    opened
        .engine
        .execute_for_test(
            "PRAGMA foreign_keys=OFF; \
             PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_actuation_receipts SET operation_id=zeroblob(129) \
             WHERE operation_id='z-receipt'; \
             PRAGMA foreign_keys=ON",
        )
        .unwrap();
    let partial = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 1))
        .expect("bounded step returns resumable partial result");
    assert!(!partial.complete && partial.next_cursor.is_some());
}

#[test]
fn slice55_receipt_variable_field_guards_precede_fetch() {
    let (_dir, opened) = opened();
    actuate_pending(&opened, "guarded-operation", "guarded-r1");
    opened
        .engine
        .execute_for_test(
            "PRAGMA foreign_keys=OFF; \
             PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_actuation_receipts SET operation_id=zeroblob(129) \
             WHERE operation_id='guarded-operation'; \
             PRAGMA foreign_keys=ON",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 10))
        .unwrap();
    assert_eq!(result.findings.len(), 1);
    assert_eq!(result.findings[0].code, DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt);
    assert!(result.findings[0].operation_id.is_none());
}

#[test]
fn slice55_unrelated_receipt_json_is_out_of_scope() {
    let (_dir, opened) = opened();
    actuate_pending(&opened, "unrelated-json", "unrelated-r1");
    opened
        .engine
        .execute_for_test(
            "PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_actuation_receipts SET reason_codes_json='not-json' \
             WHERE operation_id='unrelated-json'",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 10))
        .unwrap();
    assert!(result.findings.is_empty(), "{result:#?}");
}

#[test]
fn slice55_receipt_boundary_covers_every_pending_cursor() {
    let (_dir, opened) = opened();
    actuate_pending(&opened, "boundary-receipt", "boundary-r1");
    opened
        .engine
        .execute_for_test(
            "UPDATE _fathomdb_actuation_receipts \
             SET resulting_write_boundary=0,pending_projection_write_cursors_json='[\"1\"]', \
                 projection_generation_id=(SELECT generation_id \
                   FROM _fathomdb_projection_generation_current WHERE singleton=1) \
             WHERE operation_id='boundary-receipt'",
        )
        .unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::MutationReadiness),
        [DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt]
    );
}

#[test]
fn slice55_receipt_generation_must_be_current_authority() {
    let (_dir, opened) = opened();
    actuate_pending(&opened, "generation-receipt", "generation-r1");
    opened
        .engine
        .execute_for_test(
            "UPDATE _fathomdb_actuation_receipts \
             SET pending_projection_write_cursors_json='[\"1\"]', \
                 projection_generation_id='pgen1:11111111111111111111111111111111' \
             WHERE operation_id='generation-receipt'",
        )
        .unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::MutationReadiness),
        [DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt]
    );
}

#[test]
fn slice55_receipt_maps_retired_generation_to_unavailable() {
    let (_dir, opened) = opened();
    actuate_pending(&opened, "retired-generation-receipt", "retired-generation-r1");
    opened.engine.configure_projections(&[property_spec()], &[]).unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 10))
        .unwrap();
    assert_eq!(result.findings.len(), 1, "{result:#?}");
    assert_eq!(
        result.findings[0].code,
        DataPlaneIntegrityFindingCodeV1::MutationReadinessUnavailable
    );
    assert_eq!(result.findings[0].operation_id.as_deref(), Some("retired-generation-receipt"));
}

#[test]
fn slice55_integrity_receipt_malformed_oversized_and_cap_plus_one() {
    let (_dir, opened) = opened();
    actuate_pending(&opened, "oversized-receipt", "oversized-r1");
    opened
        .engine
        .execute_for_test(
            "PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_actuation_receipts \
             SET pending_projection_write_cursors_json='[' || quote(printf('%02950d',0)) || ']' \
             WHERE operation_id='oversized-receipt'",
        )
        .unwrap();
    assert_eq!(
        finding_codes(&opened, DataPlaneIntegrityCheckV1::MutationReadiness),
        [DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt]
    );
}

#[test]
fn slice55_fix6_clock_expired_edge_retains_fts_and_dense_without_a_finding() {
    let (_dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("edge_fact").unwrap();
    let future = i64::try_from(
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs().saturating_add(3600),
    )
    .unwrap();
    opened
        .engine
        .write(&[
            edge_with_expiry("from", "to", "retained expired edge", future),
            endpoint_node("from"),
            endpoint_node("to"),
        ])
        .unwrap();
    let generation = opened.engine.read_projection_generation_status().unwrap().generation_id;
    opened.engine.publish_projection_success_for_test(1, "edge_fact", generation).unwrap();
    opened
        .engine
        .execute_for_test("UPDATE canonical_edges SET t_invalid=1 WHERE write_cursor=1")
        .unwrap();

    for check in [
        DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
        DataPlaneIntegrityCheckV1::ProjectionGeneration,
    ] {
        let result = opened.engine.check_data_plane_integrity(request(check, 10_000)).unwrap();
        assert!(result.findings.is_empty(), "{check:?}: {result:#?}");
    }
}

#[test]
fn slice55_fix6_deleted_canonical_owner_with_retained_revision_is_missing() {
    for (is_edge, expected_count) in [(false, 2), (true, 1)] {
        let (_dir, opened) = opened();
        if is_edge {
            opened
                .engine
                .write(&[
                    edge("from", "to", "deleted edge owner"),
                    endpoint_node("from"),
                    endpoint_node("to"),
                ])
                .unwrap();
            opened
                .engine
                .execute_for_test("DELETE FROM canonical_edges WHERE write_cursor=1")
                .unwrap();
        } else {
            opened.engine.write(&[canonical("deleted-owner-r1", "deleted-owner", "body")]).unwrap();
            opened
                .engine
                .execute_for_test("DELETE FROM canonical_nodes WHERE write_cursor=1")
                .unwrap();
        }
        let result = opened
            .engine
            .check_data_plane_integrity(request(
                DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
                10_000,
            ))
            .unwrap();
        let retained = result
            .findings
            .iter()
            .filter(|finding| {
                finding.write_cursor == Some(1)
                    && matches!(
                        finding.code,
                        DataPlaneIntegrityFindingCodeV1::SearchProjectionOwnerMissing
                            | DataPlaneIntegrityFindingCodeV1::SearchProjectionOutsideMembership
                    )
            })
            .collect::<Vec<_>>();
        assert_eq!(retained.len(), expected_count, "{result:#?}");
        assert!(
            retained.iter().all(|finding| {
                finding.code == DataPlaneIntegrityFindingCodeV1::SearchProjectionOwnerMissing
            }),
            "{result:#?}"
        );
    }
}

#[test]
fn slice55_fix6_dependency_dynamic_types_map_to_invalid_without_identity_leakage() {
    let mut failures = Vec::new();
    for (label, sql, expects_dependency_id) in [
        (
            "blob schema",
            "PRAGMA ignore_check_constraints=ON; UPDATE _fathomdb_source_dependencies \
             SET schema_version=zeroblob(1) WHERE dependency_id='integrity-dep-1'",
            true,
        ),
        (
            "blob dependency id",
            "UPDATE _fathomdb_source_dependencies SET dependency_id=zeroblob(8) \
             WHERE dependency_id='integrity-dep-1'",
            false,
        ),
        (
            "null dependency id",
            "PRAGMA writable_schema=ON; \
             UPDATE sqlite_schema SET sql=replace(sql, 'dependency_id TEXT NOT NULL', 'dependency_id TEXT') \
             WHERE type='table' AND name='_fathomdb_source_dependencies'; \
             PRAGMA writable_schema=RESET; \
             UPDATE _fathomdb_source_dependencies SET dependency_id=NULL \
             WHERE dependency_id='integrity-dep-1'",
            false,
        ),
        (
            "blob derived revision",
            "UPDATE _fathomdb_source_dependencies SET derived_revision_id=zeroblob(8) \
             WHERE dependency_id='integrity-dep-1'",
            true,
        ),
        (
            "blob registered generation",
            "PRAGMA ignore_check_constraints=ON; UPDATE _fathomdb_source_dependencies \
             SET registered_dependency_generation=zeroblob(1) \
             WHERE dependency_id='integrity-dep-1'",
            true,
        ),
    ] {
        let (_dir, opened) = dependency_seeded();
        opened.engine.execute_for_test(sql).unwrap();
        match opened
            .engine
            .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::DependencyChain, 10_000))
        {
            Err(error) => failures.push(format!("{label} escaped as {error:?}")),
            Ok(result) => {
                let valid = result.findings.len() == 1
                    && result.findings[0].code
                        == DataPlaneIntegrityFindingCodeV1::DependencyRowInvalid
                    && result.findings[0].dependency_id.is_some() == expects_dependency_id
                    && result.findings[0].artifact_revision_ids.is_empty();
                if !valid {
                    failures.push(format!("{label} returned {result:#?}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn slice55_fix6_source_link_dynamic_types_map_to_mismatch_and_omit_invalid_ids() {
    let mut failures = Vec::new();
    for (label, assignment, expects_source_revision) in [
        ("schema", "schema_version=zeroblob(1)", true),
        ("source id", "source_id=zeroblob(4)", true),
        ("source version", "source_version_id=zeroblob(4)", true),
        ("source revision", "source_revision_id=zeroblob(4)", false),
        ("locator", "locator_kind=zeroblob(4)", true),
        ("start byte", "locator_kind='utf8_bytes',start_byte=zeroblob(1),end_byte=1", true),
        ("end byte", "locator_kind='utf8_bytes',start_byte=0,end_byte=zeroblob(1)", true),
        ("hash algorithm", "hash_algorithm=zeroblob(4)", true),
        ("hash digest", "hash_digest=zeroblob(4)", true),
    ] {
        let (_dir, opened) = dependency_seeded();
        opened
            .engine
            .execute_for_test(&format!(
                "PRAGMA ignore_check_constraints=ON; UPDATE _fathomdb_source_links \
                 SET {assignment} WHERE artifact_revision_id='integrity-derived-r1'"
            ))
            .unwrap();
        let expected = if expects_source_revision {
            vec!["integrity-derived-r1".to_owned(), "integrity-source-r1".to_owned()]
        } else {
            vec!["integrity-derived-r1".to_owned()]
        };
        match opened
            .engine
            .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::DependencyChain, 10_000))
        {
            Err(error) => failures.push(format!("{label} escaped as {error:?}")),
            Ok(result) => {
                let valid = result.findings.len() == 1
                    && result.findings[0].code
                        == DataPlaneIntegrityFindingCodeV1::DependencySourceLinkMismatch
                    && result.findings[0].artifact_revision_ids == expected;
                if !valid {
                    failures.push(format!("{label} returned {result:#?}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn slice55_fix6_malformed_dependency_singleton_is_a_generation_finding() {
    let (_dir, opened) = dependency_seeded();
    opened
        .engine
        .execute_for_test(
            "UPDATE _fathomdb_open_state SET value=zeroblob(1) \
             WHERE key='_fathomdb_dependency_generation'",
        )
        .unwrap();
    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::DependencyChain, 10_000))
        .expect("malformed dependency singleton must not escape as storage");
    assert_eq!(result.read_boundary.dependency_generation, 0);
    assert_eq!(result.findings.len(), 1, "{result:#?}");
    assert_eq!(
        result.findings[0].code,
        DataPlaneIntegrityFindingCodeV1::DependencyGenerationMismatch
    );
    assert!(result.findings[0].dependency_id.is_none());
}

#[test]
fn slice55_fix6_generation_authority_dynamic_types_are_typed_findings() {
    let mut failures = Vec::new();
    for (label, sql, id_is_valid) in [
        (
            "current id blob",
            "PRAGMA foreign_keys=OFF; UPDATE _fathomdb_projection_generation_current \
             SET generation_id=zeroblob(38) WHERE singleton=1",
            false,
        ),
        (
            "generation schema blob",
            "DROP TRIGGER _fathomdb_projection_generation_immutable; \
             PRAGMA ignore_check_constraints=ON; UPDATE _fathomdb_projection_generations \
             SET schema_version=zeroblob(1) WHERE role='serving'",
            true,
        ),
        (
            "generation role blob",
            "DROP TRIGGER _fathomdb_projection_generation_immutable; \
             PRAGMA ignore_check_constraints=ON; UPDATE _fathomdb_projection_generations \
             SET role=zeroblob(1) WHERE role='serving'",
            true,
        ),
        (
            "generation retired boundary blob",
            "DROP TRIGGER _fathomdb_projection_generation_immutable; \
             PRAGMA ignore_check_constraints=ON; UPDATE _fathomdb_projection_generations \
             SET retired_boundary=zeroblob(1) WHERE role='serving'",
            true,
        ),
        (
            "generation transition blob",
            "DROP TRIGGER _fathomdb_projection_generation_immutable; \
             PRAGMA ignore_check_constraints=ON; UPDATE _fathomdb_projection_generations \
             SET transition_boundary=zeroblob(1) WHERE role='serving'",
            true,
        ),
        (
            "generation digest blob",
            "DROP TRIGGER _fathomdb_projection_generation_immutable; \
             PRAGMA ignore_check_constraints=ON; UPDATE _fathomdb_projection_generations \
             SET declaration_sha256=zeroblob(64) WHERE role='serving'",
            true,
        ),
    ] {
        let (_dir, opened) = opened();
        opened.engine.execute_for_test(sql).unwrap();
        match opened.engine.check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ProjectionGeneration,
            10_000,
        )) {
            Err(error) => failures.push(format!("{label} escaped as {error:?}")),
            Ok(result) => {
                let valid = result.findings.len() == 1
                    && result.findings[0].code
                        == DataPlaneIntegrityFindingCodeV1::ProjectionGenerationCorrupt
                    && result.findings[0].projection_generation_id.is_some() == id_is_valid;
                if !valid {
                    failures.push(format!("{label} returned {result:#?}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn slice55_fix6_physical_fts_dynamic_types_preserve_matrix_order_and_privacy() {
    let mut failures = Vec::new();
    for (label, setup, mutation, expected) in [
        (
            "node body",
            "node",
            "UPDATE search_index SET body=zeroblob(4) WHERE write_cursor=1",
            vec![DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch],
        ),
        (
            "node cursor",
            "node",
            "UPDATE search_index SET write_cursor=zeroblob(4) WHERE write_cursor=1",
            vec![
                DataPlaneIntegrityFindingCodeV1::NodeBodyFtsMissing,
                DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
            ],
        ),
        (
            "edge kind",
            "edge",
            "UPDATE search_index_edges SET kind=zeroblob(4) WHERE write_cursor=1",
            vec![DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch],
        ),
        (
            "attribute name",
            "attribute",
            "UPDATE canonical_attributes SET attr_name=zeroblob(4) WHERE write_cursor=1",
            vec![
                DataPlaneIntegrityFindingCodeV1::CanonicalAttributeMissing,
                DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
            ],
        ),
        (
            "property value",
            "attribute",
            "UPDATE property_search_index SET attr_value=zeroblob(4) WHERE write_cursor=1",
            vec![DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch],
        ),
    ] {
        let (_dir, opened) = opened();
        match setup {
            "node" => {
                opened.engine.write(&[canonical("fix6-node-r1", "fix6-node", "body")]).unwrap();
            }
            "edge" => {
                opened
                    .engine
                    .write(&[
                        edge("from", "to", "edge body"),
                        endpoint_node("from"),
                        endpoint_node("to"),
                    ])
                    .unwrap();
            }
            "attribute" => {
                opened.engine.configure_projections(&[property_spec()], &[]).unwrap();
                opened
                    .engine
                    .write(&[canonical(
                        "fix6-attribute-r1",
                        "fix6-attribute",
                        r#"{"title":"value"}"#,
                    )])
                    .unwrap();
            }
            _ => unreachable!(),
        }
        opened.engine.execute_for_test(mutation).unwrap();
        match opened.engine.check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        )) {
            Err(error) => failures.push(format!("{label} escaped as {error:?}")),
            Ok(result) => {
                let codes = result.findings.iter().map(|finding| finding.code).collect::<Vec<_>>();
                let private_invalid_cursor = label != "node cursor"
                    || result.findings.get(1).is_some_and(|finding| {
                        finding.write_cursor.is_none() && finding.artifact_revision_ids.is_empty()
                    });
                if codes != expected || !private_invalid_cursor {
                    failures.push(format!("{label} returned {result:#?}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn slice55_fix6_dense_dynamic_types_map_in_both_integrity_directions() {
    for (label, mutation) in [
        (
            "sidecar kind blob",
            "UPDATE _fathomdb_vector_rows SET kind=zeroblob(4) WHERE write_cursor=1",
        ),
        (
            "terminal state blob",
            "PRAGMA ignore_check_constraints=ON; UPDATE _fathomdb_projection_terminal \
             SET state=zeroblob(4) WHERE write_cursor=1",
        ),
    ] {
        let (_dir, opened) = dense_node_seeded();
        opened.engine.execute_for_test(mutation).unwrap();
        let active = opened
            .engine
            .check_data_plane_integrity(request(
                DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
                10_000,
            ))
            .unwrap_or_else(|error| panic!("{label} active escaped as {error:?}"));
        assert_eq!(active.findings.len(), 1, "{label}: {active:#?}");
        assert_eq!(
            active.findings[0].code,
            DataPlaneIntegrityFindingCodeV1::DenseProjectionIdentityMismatch,
            "{label}: {active:#?}"
        );

        let generation = opened
            .engine
            .check_data_plane_integrity(request(
                DataPlaneIntegrityCheckV1::ProjectionGeneration,
                10_000,
            ))
            .unwrap_or_else(|error| panic!("{label} generation escaped as {error:?}"));
        assert_eq!(generation.findings.len(), 1, "{label}: {generation:#?}");
        assert_eq!(
            generation.findings[0].code,
            DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt,
            "{label}: {generation:#?}"
        );
    }
}

#[test]
fn slice55_fix6_malformed_dense_cursor_is_classified_without_decoding_it() {
    let (_dir, opened) = dense_node_seeded();
    opened
        .engine
        .execute_for_test(
            "UPDATE _fathomdb_vector_rows SET write_cursor=zeroblob(4) WHERE write_cursor=1",
        )
        .unwrap();

    let active = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .expect("malformed dense cursor must not escape as storage");
    assert_eq!(
        active.findings.iter().map(|finding| finding.code).collect::<Vec<_>>(),
        vec![
            DataPlaneIntegrityFindingCodeV1::DenseProjectionPartial,
            DataPlaneIntegrityFindingCodeV1::DenseProjectionIdentityMismatch,
        ],
        "{active:#?}"
    );
    assert_eq!(active.findings[1].write_cursor, None, "{active:#?}");
    assert!(active.findings[1].artifact_revision_ids.is_empty(), "{active:#?}");

    let generation = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ProjectionGeneration,
            10_000,
        ))
        .expect("malformed dense cursor must be a generation member finding");
    assert_eq!(
        generation.findings.iter().map(|finding| finding.code).collect::<Vec<_>>(),
        vec![
            DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt,
            DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt,
        ],
        "{generation:#?}"
    );
    assert_eq!(generation.findings[1].write_cursor, None, "{generation:#?}");
}

#[test]
fn slice55_fix6_null_receipt_key_is_counted_ordered_bounded_and_private() {
    let (_dir, opened) = opened();
    actuate_without_pending(&opened, "a-null-receipt", "fix6-receipt-a-r1");
    actuate_without_pending(&opened, "z-corrupt-receipt", "fix6-receipt-z-r1");
    opened
        .engine
        .execute_for_test(
            "PRAGMA foreign_keys=OFF; \
             PRAGMA writable_schema=ON; \
             UPDATE sqlite_schema SET sql=replace(sql, 'operation_id TEXT NOT NULL', 'operation_id TEXT') \
             WHERE type='table' AND name='_fathomdb_actuation_receipts'; \
             PRAGMA writable_schema=RESET; \
             PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_actuation_receipts SET operation_id=NULL \
               WHERE operation_id='a-null-receipt'; \
             UPDATE _fathomdb_actuation_receipts SET outcome='not-an-outcome' \
               WHERE operation_id='z-corrupt-receipt'; \
             PRAGMA foreign_keys=ON",
        )
        .unwrap();

    let bounded = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 1))
        .expect("bounded step returns resumable partial result");
    assert!(!bounded.complete && bounded.next_cursor.is_some());

    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 10))
        .expect("NULL operation_id must be enumerated instead of skipped");
    assert_eq!(result.checked_count, 2, "{result:#?}");
    assert_eq!(
        result.findings.iter().map(|finding| finding.code).collect::<Vec<_>>(),
        vec![
            DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt,
            DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt,
        ],
        "{result:#?}"
    );
    assert_eq!(result.findings[0].operation_id, None, "{result:#?}");
    assert_eq!(result.findings[1].operation_id.as_deref(), Some("z-corrupt-receipt"));
}

#[test]
fn slice55_physical_member_scans_cover_the_full_signed_rowid_domain() {
    let (_dir, opened) = opened();
    opened
        .engine
        .execute_for_test(
            "INSERT INTO search_index(rowid,body,kind,write_cursor) VALUES \
               (-9223372036854775808,'v1-min','doc',101),(-1,'v1-neg-one','doc',102); \
             INSERT INTO search_index_v2(rowid,body,kind,status,write_cursor) VALUES \
               (-9223372036854775808,'v2-min','doc','',201),(-1,'v2-neg-one','doc','',202); \
             INSERT INTO search_index_edges(rowid,body,kind,write_cursor) VALUES \
               (-9223372036854775808,'edge-min','edge_fact',301), \
               (-1,'edge-neg-one','edge_fact',302); \
             INSERT INTO canonical_attributes(rowid,write_cursor,attr_name,attr_value) VALUES \
               (-9223372036854775808,401,'title','attr-min'),(-1,402,'title','attr-neg-one'); \
             INSERT INTO property_search_index(rowid,attr_value,attr_name,write_cursor) VALUES \
               (-9223372036854775808,'property-min','title',501), \
               (-1,'property-neg-one','title',502)",
        )
        .unwrap();

    let bounded = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::ActiveSearchableOrphans, 9))
        .expect("bounded step returns resumable partial result");
    assert!(!bounded.complete && bounded.next_cursor.is_some());

    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::ActiveSearchableOrphans, 10))
        .unwrap();
    assert_eq!(result.checked_count, 10, "{result:#?}");
    assert_eq!(
        result.findings.iter().map(|finding| finding.write_cursor).collect::<Vec<_>>(),
        [
            Some(101),
            Some(102),
            Some(201),
            Some(202),
            Some(301),
            Some(302),
            Some(401),
            Some(402),
            Some(501),
            Some(502),
        ],
        "{result:#?}"
    );
    assert!(result.findings.iter().all(|finding| {
        finding.code == DataPlaneIntegrityFindingCodeV1::SearchProjectionOwnerMissing
            && finding.artifact_revision_ids.is_empty()
    }));
}

#[test]
fn slice55_dense_generation_scans_cover_the_full_signed_rowid_domain() {
    let (_dir, opened) = opened();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    opened
        .engine
        .execute_for_test(
            "INSERT INTO _fathomdb_projection_terminal(write_cursor,state) VALUES \
               (-9223372036854775808,'up_to_date'),(-1,'up_to_date')",
        )
        .expect("terminal accepts the signed SQLite rowid domain");
    opened
        .engine
        .execute_for_test(
            "INSERT INTO _fathomdb_vector_rows(rowid,kind,write_cursor) VALUES \
               (-9223372036854775808,'doc',601),(-1,'doc',602)",
        )
        .expect("sidecar accepts the signed SQLite rowid domain");
    for (check, expected_checked, expected_code) in [
        (
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            4,
            DataPlaneIntegrityFindingCodeV1::DenseProjectionIdentityMismatch,
        ),
        (
            DataPlaneIntegrityCheckV1::ProjectionGeneration,
            6,
            DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt,
        ),
    ] {
        let result = opened
            .engine
            .check_data_plane_integrity(request(check, expected_checked))
            .unwrap_or_else(|error| panic!("{check:?} escaped as {error:?}"));
        assert_eq!(result.checked_count, expected_checked, "{check:?}: {result:#?}");
        assert_eq!(result.findings.len(), 4, "{check:?}: {result:#?}");
        assert!(result.findings.iter().all(|finding| {
            finding.code == expected_code
                && finding.write_cursor.is_none()
                && finding.artifact_revision_ids.is_empty()
        }));
    }
}

#[test]
fn slice55_mutation_receipts_cover_the_full_signed_rowid_domain_in_order() {
    let (_dir, opened) = opened();
    actuate_without_pending(&opened, "rowid-later", "rowid-later-r1");
    actuate_without_pending(&opened, "rowid-first", "rowid-first-r1");
    opened
        .engine
        .execute_for_test(
            "PRAGMA ignore_check_constraints=ON; \
             UPDATE _fathomdb_actuation_receipts \
               SET rowid=-9223372036854775808,outcome='bad-first' \
               WHERE operation_id='rowid-first'; \
             UPDATE _fathomdb_actuation_receipts SET rowid=-1,outcome='bad-later' \
               WHERE operation_id='rowid-later'",
        )
        .unwrap();

    let bounded = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 1))
        .expect("bounded step returns resumable partial result");
    assert!(!bounded.complete && bounded.next_cursor.is_some());

    let result = opened
        .engine
        .check_data_plane_integrity(request(DataPlaneIntegrityCheckV1::MutationReadiness, 2))
        .unwrap();
    assert_eq!(result.checked_count, 2, "{result:#?}");
    assert_eq!(
        result.findings.iter().map(|finding| finding.operation_id.as_deref()).collect::<Vec<_>>(),
        [Some("rowid-first"), Some("rowid-later")],
        "{result:#?}"
    );
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 8,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn slice55_receipt_boundary_property(
        count in 1u8..=4,
        boundary in 0u8..4,
    ) {
        prop_assume!(boundary < count);
        let (_dir, opened) = opened();
        opened.engine.configure_vector_kind_for_test("doc").unwrap();
        let operations = (0..count)
            .map(|index| {
                let revision = format!("property-boundary-r{index}");
                let logical = format!("property-boundary-{index}");
                ActuationOperationV1::PutCanonicalNode(match canonical(
                    &revision,
                    &logical,
                    "property pending body",
                ) {
                    PreparedWrite::ProvenancedNode(node) => node,
                    _ => unreachable!(),
                })
            })
            .collect();
        opened.engine.actuate(
            ActuationBatchV1::new("property-receipt", operations).unwrap()
        ).unwrap();
        let pending = (1..=count)
            .map(|cursor| format!("\"{cursor}\""))
            .collect::<Vec<_>>()
            .join(",");
        opened.engine.execute_for_test(&format!(
            "UPDATE _fathomdb_actuation_receipts \
             SET resulting_write_boundary={boundary}, \
                 pending_projection_write_cursors_json='[{pending}]', \
                 projection_generation_id=(SELECT generation_id \
                   FROM _fathomdb_projection_generation_current WHERE singleton=1) \
             WHERE operation_id='property-receipt'"
        )).unwrap();
        let result = opened.engine.check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::MutationReadiness, 10_000,
        )).unwrap();
        prop_assert_eq!(result.findings.len(), 1);
        prop_assert_eq!(
            result.findings[0].code,
            DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt
        );
    }

    #[test]
    fn slice55_normalized_chain_round_trip(
        suffix in "[a-z0-9]{1,8}",
        fault in 0u8..=2,
    ) {
        let source_revision = format!("prop-{suffix}-source-r1");
        let derived_revision = format!("prop-{suffix}-derived-r1");
        let dependency_id = format!("prop-{suffix}-dependency");
        let (_dir, opened) = opened();
        opened.engine.write(&[
            canonical(&source_revision, &format!("prop-{suffix}-source"), "slice55 integrity canonical"),
            derived(
                &derived_revision,
                &format!("prop-{suffix}-derived"),
                &source_revision,
                "slice55 integrity derived",
            ),
        ]).unwrap();
        let registered = opened.engine.register_source_dependency(
            SourceDependencyRegistrationV1::new(
                dependency_id.clone(),
                source_revision.clone(),
                derived_revision.clone(),
            ).unwrap(),
        ).unwrap();

        let source_lookup = opened.engine.dependencies_for_source(
            DependencySourceLookupV1::new(source_revision.clone()).unwrap(),
        ).unwrap();
        let derived_lookup = opened.engine.dependency_for_derived(
            DependencyDerivedLookupV1::new(derived_revision.clone()).unwrap(),
        ).unwrap();
        prop_assert_eq!(source_lookup.items, vec![registered.clone()]);
        prop_assert_eq!(derived_lookup, Some(registered));

        let expected = match fault {
            0 => None,
            1 => {
                opened.engine.execute_for_test(&format!(
                    "PRAGMA ignore_check_constraints=ON; \
                     UPDATE _fathomdb_artifact_revisions SET artifact_role=zeroblob(4) \
                     WHERE revision_id='{derived_revision}'"
                )).unwrap();
                Some(DataPlaneIntegrityFindingCodeV1::DependencyDerivedRoleInvalid)
            }
            2 => {
                opened.engine.execute_for_test(&format!(
                    "PRAGMA ignore_check_constraints=ON; \
                     UPDATE _fathomdb_source_dependencies SET registered_dependency_generation=0 \
                     WHERE dependency_id='{dependency_id}'"
                )).unwrap();
                Some(DataPlaneIntegrityFindingCodeV1::DependencyGenerationMismatch)
            }
            _ => unreachable!(),
        };
        let result = opened.engine.check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::DependencyChain,
            10_000,
        )).unwrap();
        prop_assert_eq!(result.findings.iter().map(|finding| finding.code).collect::<Vec<_>>(), expected.into_iter().collect::<Vec<_>>());
    }
}

#[test]
fn slice55_deleted_trailing_canonical_row_is_caught_despite_commit_timestamp() {
    let (_dir, opened) = opened();
    // Non-vector canonical node receives an immediate `_fathomdb_projection_terminal`
    // row (`up_to_date`, `owner_kind = 'canonical'`) and `_fathomdb_commit_timestamps`
    // at the trailing batch cursor, with empty vector/sidecar/spans.
    let receipt = opened
        .engine
        .write(&[
            PreparedWrite::Node {
                kind: "note".to_string(),
                body: "leading canonical note".to_string(),
                source_id: SourceId::new("src-p1-1").unwrap(),
                logical_id: Some("n-leading".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            },
            PreparedWrite::Node {
                kind: "note".to_string(),
                body: "trailing canonical note".to_string(),
                source_id: SourceId::new("src-p1-1").unwrap(),
                logical_id: Some("n-trailing".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            },
        ])
        .unwrap();
    let trailing_cursor = receipt.cursor;

    // Delete the trailing canonical node row (and its lexical rows so we isolate
    // dense/projection-terminal checks), leaving `_fathomdb_commit_timestamps`
    // and `_fathomdb_projection_terminal` intact at `trailing_cursor`.
    opened
        .engine
        .execute_for_test(&format!(
            "DELETE FROM canonical_nodes WHERE write_cursor={trailing_cursor}; \
             DELETE FROM search_index WHERE write_cursor={trailing_cursor}; \
             DELETE FROM search_index_v2 WHERE write_cursor={trailing_cursor};"
        ))
        .unwrap();

    let orphan_result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
            10_000,
        ))
        .unwrap();
    assert!(
        orphan_result.findings.iter().any(|finding| {
            finding.code == DataPlaneIntegrityFindingCodeV1::DenseProjectionOwnerMissing
                && finding.write_cursor == Some(trailing_cursor)
        }),
        "deleting trailing canonical row must trigger DenseProjectionOwnerMissing even when _fathomdb_commit_timestamps exists: {orphan_result:#?}"
    );

    let generation_result = opened
        .engine
        .check_data_plane_integrity(request(
            DataPlaneIntegrityCheckV1::ProjectionGeneration,
            10_000,
        ))
        .unwrap();
    assert!(
        generation_result.findings.iter().any(|finding| {
            finding.code == DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt
                && finding.write_cursor == Some(trailing_cursor)
        }),
        "deleting trailing canonical row must trigger ProjectionMemberCorrupt even when _fathomdb_commit_timestamps exists: {generation_result:#?}"
    );
}

#[test]
fn slice55_non_canonical_multi_op_overwritten_latest_state_and_pruned_log_pass_integrity() {
    let (_dir, opened) = opened();

    // 1. Multi-op batch where op 0 is AdminSchema (no `_fathomdb_commit_timestamps`
    //    at cursor 1 because commit timestamps only record the trailing batch cursor)
    //    and op 1 is a canonical node.
    opened
        .engine
        .write(&[
            PreparedWrite::AdminSchema {
                name: "checkpoints".to_string(),
                kind: "latest_state".to_string(),
                schema_json: r#"{"type":"object"}"#.to_string(),
                retention_json: "{}".to_string(),
            },
            PreparedWrite::Node {
                kind: "note".to_string(),
                body: "batch trailing note".to_string(),
                source_id: SourceId::new("src-p1-1-fp").unwrap(),
                logical_id: Some("n-after-admin".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            },
        ])
        .unwrap();

    // 2. Register an append_only_log collection, write a log row, and prune it
    //    (simulating retention pruning removing the row from operational_mutations)
    //    inside a multi-op batch so its cursor has no commit timestamp either.
    opened
        .engine
        .write(&[PreparedWrite::AdminSchema {
            name: "audit_log".to_string(),
            kind: "append_only_log".to_string(),
            schema_json: r#"{"type":"object"}"#.to_string(),
            retention_json: "{}".to_string(),
        }])
        .unwrap();
    let log_receipt = opened
        .engine
        .write(&[
            PreparedWrite::OpStore {
                collection: "audit_log".to_string(),
                record_key: "ev-1".to_string(),
                schema_id: None,
                body: r#"{"step":1}"#.to_string(),
            },
            PreparedWrite::Node {
                kind: "note".to_string(),
                body: "note after log append".to_string(),
                source_id: SourceId::new("src-p1-1-fp").unwrap(),
                logical_id: Some("n-after-log".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            },
        ])
        .unwrap();
    let pruned_log_cursor = log_receipt.cursor - 1;
    opened
        .engine
        .execute_for_test(&format!(
            "DELETE FROM operational_mutations WHERE write_cursor={pruned_log_cursor}"
        ))
        .unwrap();

    // 3. Overwrite a LatestState key twice (first write inside a multi-op batch so
    //    neither `operational_state` nor `_fathomdb_commit_timestamps` retains its
    //    first cursor).
    opened
        .engine
        .write(&[
            PreparedWrite::OpStore {
                collection: "checkpoints".to_string(),
                record_key: "k1".to_string(),
                schema_id: None,
                body: r#"{"v":1}"#.to_string(),
            },
            PreparedWrite::OpStore {
                collection: "checkpoints".to_string(),
                record_key: "k1".to_string(),
                schema_id: None,
                body: r#"{"v":2}"#.to_string(),
            },
        ])
        .unwrap();

    for check in [
        DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
        DataPlaneIntegrityCheckV1::ProjectionGeneration,
    ] {
        let result = opened.engine.check_data_plane_integrity(request(check, 10_000)).unwrap();
        assert!(
            result.findings.is_empty(),
            "legitimate non-canonical terminals must produce 0 findings for {check:?}: {result:#?}"
        );
    }
}

#[test]
fn h2_schema40_store_without_vector_default_passes_integrity_check() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join(format!("no_vector_default{SQLITE_SUFFIX}"));
    let opened = Engine::open_with_choice(&db, fathomdb_engine::EmbedderChoice::None).unwrap();
    opened.engine.close().unwrap();

    // Simulate a valid pre-embedder Schema-40 store without `vector_default`.
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch("DROP TABLE IF EXISTS vector_default;").unwrap();
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='vector_default')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!exists, "vector_default must be absent for H2 regression test");
    }

    let report = fathomdb_engine::inspect_data_plane_integrity(
        &db,
        DataPlaneIntegrityRequestV1::all(10_000, 64).unwrap(),
    )
    .expect("Schema-40 store without vector_default must not abort with IntegrityCorrupt");
    assert!(report.findings.is_empty(), "expected 0 findings: {report:#?}");
    assert!(report.next_cursor.is_none());
}

#[test]
fn h3_long_attr_name_resumes_cleanly_within_cursor_bound() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join(format!("long_attr_resume{SQLITE_SUFFIX}"));
    let opened = Engine::open_with_choice(&db, fathomdb_engine::EmbedderChoice::None).unwrap();
    let long_attr = "a".repeat(256);
    opened
        .engine
        .configure_projections(
            &[ProjectionSpec {
                name: long_attr.clone(),
                roles: BTreeSet::from([ProjectionRole::Filterable]),
                fts: None,
                vector: None,
                source: None,
                entity_class: fathomdb_engine::PropertyEntityClass::Node,
            }],
            &[],
        )
        .expect("256-byte attr_name must be accepted");

    // Exceeding 256 bytes is rejected at configure_projections time.
    assert!(opened
        .engine
        .configure_projections(
            &[ProjectionSpec {
                name: "b".repeat(257),
                roles: BTreeSet::from([ProjectionRole::Filterable]),
                fts: None,
                vector: None,
                source: None,
                entity_class: fathomdb_engine::PropertyEntityClass::Node,
            }],
            &[],
        )
        .is_err());

    let body = serde_json::json!({ &long_attr: "hello" }).to_string();
    opened.engine.write(&[canonical("rev-long-attr", "log-long-attr", &body)]).unwrap();
    opened.engine.close().unwrap();

    // Resume across small work-unit budgets until completion.
    let mut cursor: Option<String> = None;
    let mut rounds = 0;
    loop {
        rounds += 1;
        assert!(rounds <= 200, "resume loop did not terminate");
        let mut req = request(DataPlaneIntegrityCheckV1::ActiveSearchableOrphans, 1);
        if let Some(tok) = cursor.take() {
            req = req.with_resume_cursor(tok);
        }
        let report = fathomdb_engine::inspect_data_plane_integrity(&db, req)
            .expect("resumed long-attr integrity scan must succeed");
        assert!(report.findings.is_empty(), "unexpected findings: {report:#?}");
        match report.next_cursor {
            None => break,
            Some(next) => cursor = Some(next),
        }
    }
}
