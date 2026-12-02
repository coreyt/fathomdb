//! Slice 30 (`LOGICAL-EXPORT-V2`, `PR-01`, `SM-REQ-11`, `SM-AC-12`, `SM-AC-13`)
//! Streaming `fathomdb.logical-export/v2` directory & zero-dependency POSIX USTAR `.tar`
//! export/import tests, adversarial container/filesystem/lock security matrix,
//! isolated subprocess `VmHWM` (`<= 16 MiB`) RSS verification, and `proptest` suites.

#![cfg(all(feature = "operator", feature = "test-hooks"))]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use fathomdb_embedder_api::{Embedder, EmbedderError, EmbedderIdentity, Vector};
use fathomdb_engine::{
    decode_manifest_v2, export_logical_archive_v2, import_logical_archive_v2,
    inspect_data_plane_integrity, verify_ustar_archive_bytes, ActuationBatchV1,
    ActuationOperationV1, ArtifactRevisionId, CanonicalHash, CheckIntegrityOpts,
    DataPlaneIntegrityCheckV1, DataPlaneIntegrityRequestV1, EmbedderChoice, Engine, EngineConfig,
    EngineOpenError, EvidenceResolveRequestV1, EvidenceSearchRequestV1,
    GraphEvidenceResolveRequestV1, GraphExpandRequestV1, GraphReadContextV1, GraphSeedV1, IdSpace,
    ImportAutoVacuum, InitialState, LatestStateActuationV1, LogicalExportContainerKind,
    LogicalExportV2ErrorCode, LogicalExportV2Options, LogicalImportV2Options,
    ManifestEmbedderIdentityV2, ManifestFileEntryV2, ManifestV2, PageRequestV1,
    PhysicalErasurePolicy, PhysicalErasureSelector, PreparedWrite, ProjectionRole, ProjectionSpec,
    PropertyComparisonOp, PropertyEntityClass, PropertyMap, PropertyPredicate, PropertyValue,
    ProvenancedNodeV1, QueueResult, ReadContextV1, ReadView, ScopePolicy, SearchFilter, Section,
    SourceId, SourceLocator, SourceRevisionId, SourceVersionId, TestEmbedderChoice,
    TraversalDirection, WriteProvenanceV1, LOGICAL_EXPORT_FORMAT_V2, MEAN_VEC_PIN_THRESHOLD,
};
use fathomdb_schema::SCHEMA_VERSION;
use proptest::prelude::*;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const DIM: u32 = 384;
const BGE_NAME: &str = "fathomdb-bge-small-en-v1.5";
const BGE_REV: &str = "5c38ec7c405ec4b44b94cc5a9bb96e735b38267a";

#[derive(Clone, Debug)]
struct SimulatedBgeEmbedder {
    identity: EmbedderIdentity,
    salt: u64,
}

impl Default for SimulatedBgeEmbedder {
    fn default() -> Self {
        Self { identity: EmbedderIdentity::new(BGE_NAME, BGE_REV, DIM), salt: 0 }
    }
}

impl SimulatedBgeEmbedder {
    fn drifted() -> Self {
        Self { identity: EmbedderIdentity::new(BGE_NAME, BGE_REV, DIM), salt: 0x9e3779b97f4a7c15 }
    }

    fn other_identity() -> Self {
        Self { identity: EmbedderIdentity::new("other-embedder", "rev-2", DIM), salt: 0x1234_5678 }
    }
}

impl Embedder for SimulatedBgeEmbedder {
    fn identity(&self) -> EmbedderIdentity {
        self.identity.clone()
    }

    fn embed(&self, input: &str) -> Result<Vector, EmbedderError> {
        let mut seed: u64 = 0xcbf29ce484222325 ^ self.salt;
        for b in input.bytes() {
            seed ^= u64::from(b);
            seed = seed.wrapping_mul(0x100000001b3);
        }
        let mut v = vec![0.0f32; self.identity.dimension as usize];
        for (i, slot) in v.iter_mut().enumerate() {
            let mixed = seed.wrapping_add(i as u64).wrapping_mul(2654435761);
            *slot = ((mixed >> 8) as u32 as f32) / (u32::MAX as f32) - 0.35;
        }
        Ok(v)
    }
}

fn open_bge_scoped(path: &Path, scope: ScopePolicy) -> Engine {
    Engine::open_with_test_choice_and_config_for_test(
        path,
        TestEmbedderChoice::Caller(Arc::new(SimulatedBgeEmbedder::default())),
        EngineConfig::default().with_scope_policy(scope),
    )
    .expect("open bge scoped engine")
    .engine
}

fn assert_full_integrity_and_offline_dpi(db_path: &Path, scope: ScopePolicy) {
    // 1. Offline data-plane-integrity (requires valid .lock on disk before Engine::open).
    let dpi = inspect_data_plane_integrity(
        db_path,
        DataPlaneIntegrityRequestV1::new(
            vec![
                DataPlaneIntegrityCheckV1::DependencyChain,
                DataPlaneIntegrityCheckV1::ActiveSearchableOrphans,
                DataPlaneIntegrityCheckV1::ProjectionGeneration,
                DataPlaneIntegrityCheckV1::MutationReadiness,
                DataPlaneIntegrityCheckV1::EdgeEndpointIntegrity,
            ],
            10_000,
            100,
        )
        .expect("valid dpi request"),
    )
    .expect("offline inspect_data_plane_integrity");
    assert!(dpi.findings.is_empty(), "offline DPI findings: {dpi:#?}");

    // 2. Engine::open + doctor check-integrity --full.
    let engine = open_bge_scoped(db_path, scope);
    let report = engine
        .check_integrity(CheckIntegrityOpts { full: true, ..Default::default() })
        .expect("check_integrity --full");
    assert_eq!(report.physical, Section::Clean, "{report:?}");
    assert_eq!(report.logical, Section::Clean, "{report:?}");
    assert_eq!(report.semantic, Section::Clean, "{report:?}");
    engine.close().expect("close verified engine");
}

struct SeededTokens {
    frozen: fathomdb_engine::FrozenReadContextV1,
    page_cursor: Option<fathomdb_engine::PageCursor>,
    ev_ref: fathomdb_engine::EvidenceRefV1,
    graph_ev_ref: Option<fathomdb_engine::GraphEvidenceRefV1>,
}

fn seed_rich_multi_scope_store(db_path: &Path) -> SeededTokens {
    let scope_alpha = ScopePolicy::single("alpha");
    let engine = open_bge_scoped(db_path, scope_alpha);
    engine.configure_vector_kind_for_test("note").expect("enroll note vector kind");

    engine
        .configure_projections(
            &[ProjectionSpec {
                name: "priority".to_string(),
                roles: BTreeSet::from([ProjectionRole::Filterable]),
                fts: None,
                vector: None,
                source: None,
                entity_class: PropertyEntityClass::Node,
            }],
            &[],
        )
        .expect("configure property projection");

    engine
        .write(&[
            PreparedWrite::AdminSchema {
                name: "audit_log".to_string(),
                kind: "append_only_log".to_string(),
                schema_json: r#"{"type":"object"}"#.to_string(),
                retention_json: "{}".to_string(),
            },
            PreparedWrite::AdminSchema {
                name: "kv_state".to_string(),
                kind: "latest_state".to_string(),
                schema_json: r#"{"type":"object"}"#.to_string(),
                retention_json: "{}".to_string(),
            },
        ])
        .expect("create collections");

    let mut props = PropertyMap::new();
    props.insert("priority".to_string(), PropertyValue::String("high".to_string()));
    let src_body = "quantum cryptography lattice benchmark";
    let span_hash: String =
        Sha256::digest(src_body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();

    engine
        .write(&[
            PreparedWrite::ProvenancedNode(ProvenancedNodeV1 {
                kind: "note".to_string(),
                body: src_body.to_string(),
                source_id: SourceId::new("src-alpha-1").unwrap(),
                logical_id: Some("node-a1".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                provenance: WriteProvenanceV1::canonical(
                    ArtifactRevisionId::new("rev-alpha-1").unwrap(),
                    SourceVersionId::new("sv-alpha-1").unwrap(),
                ),
                properties: Some(props),
            }),
            PreparedWrite::ProvenancedNode(ProvenancedNodeV1 {
                kind: "claim".to_string(),
                body: "distributed consensus raft protocol".to_string(),
                source_id: SourceId::new("src-alpha-1").unwrap(),
                logical_id: Some("node-a2".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                provenance: WriteProvenanceV1::derived(
                    ArtifactRevisionId::new("rev-alpha-2").unwrap(),
                    SourceVersionId::new("sv-alpha-1").unwrap(),
                    SourceRevisionId::new("rev-alpha-1").unwrap(),
                    SourceLocator::utf8_bytes(0, src_body.len() as u64),
                    CanonicalHash::sha256(&span_hash).unwrap(),
                ),
                properties: None,
            }),
            PreparedWrite::ProvenancedNode(ProvenancedNodeV1 {
                kind: "note".to_string(),
                body: "disposable erased closure source node".to_string(),
                source_id: SourceId::new("src-disposable").unwrap(),
                logical_id: Some("node-disposable".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                provenance: WriteProvenanceV1::canonical(
                    ArtifactRevisionId::new("rev-disposable-1").unwrap(),
                    SourceVersionId::new("sv-disposable-1").unwrap(),
                ),
                properties: None,
            }),
            PreparedWrite::ProvenancedNode(ProvenancedNodeV1 {
                kind: "claim".to_string(),
                body: "derived claim depending on disposable source".to_string(),
                source_id: SourceId::new("src-disposable").unwrap(),
                logical_id: Some("node-disposable-derived".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                provenance: WriteProvenanceV1::derived(
                    ArtifactRevisionId::new("rev-disposable-derived-1").unwrap(),
                    SourceVersionId::new("sv-disposable-1").unwrap(),
                    SourceRevisionId::new("rev-disposable-1").unwrap(),
                    SourceLocator::utf8_bytes(
                        0,
                        "disposable erased closure source node".len() as u64,
                    ),
                    CanonicalHash::sha256(
                        Sha256::digest(b"disposable erased closure source node")
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>(),
                    )
                    .unwrap(),
                ),
                properties: None,
            }),
            PreparedWrite::ProvenancedEdge(fathomdb_engine::ProvenancedEdgeV1 {
                kind: "relates_to".to_string(),
                from: "node-a1".to_string(),
                to: "node-a2".to_string(),
                source_id: SourceId::new("src-alpha-1").unwrap(),
                logical_id: Some("edge-a1-a2".to_string()),
                body: Some("cryptography informs consensus".to_string()),
                t_valid: None,
                t_invalid: None,
                confidence: Some(0.95),
                extractor_model_id: None,
                temporal_fallback: None,
                provenance: WriteProvenanceV1::derived(
                    ArtifactRevisionId::new("rev-alpha-edge-1").unwrap(),
                    SourceVersionId::new("sv-alpha-1").unwrap(),
                    SourceRevisionId::new("rev-alpha-1").unwrap(),
                    SourceLocator::utf8_bytes(0, src_body.len() as u64),
                    CanonicalHash::sha256(&span_hash).unwrap(),
                ),
                properties: None,
            }),
            PreparedWrite::OpStore {
                collection: "audit_log".to_string(),
                record_key: "k1".to_string(),
                body: r#"{"seq":1}"#.to_string(),
                schema_id: None,
            },
            PreparedWrite::OpStore {
                collection: "audit_log".to_string(),
                record_key: "k_drop".to_string(),
                body: r#"{"seq":2}"#.to_string(),
                schema_id: None,
            },
            PreparedWrite::OpStore {
                collection: "audit_log".to_string(),
                record_key: "k3".to_string(),
                body: r#"{"seq":3}"#.to_string(),
                schema_id: None,
            },
            PreparedWrite::OpStore {
                collection: "kv_state".to_string(),
                record_key: "cfg".to_string(),
                body: r#"{"v":1}"#.to_string(),
                schema_id: None,
            },
            PreparedWrite::OpStore {
                collection: "kv_state".to_string(),
                record_key: "cfg".to_string(),
                body: r#"{"v":2}"#.to_string(),
                schema_id: None,
            },
        ])
        .expect("write alpha nodes, edge, and op-store rows");

    // Create a sparse gap in `operational_mutations.id` by excising `k_drop`.
    engine
        .excise_collection_record("audit_log", "k_drop")
        .expect("excise k_drop for sparse operational_mutations.id");

    // Create a real actuation receipt (`_fathomdb_actuation_receipts`).
    let batch = ActuationBatchV1::new(
        "op-slice30-actuate-1",
        vec![ActuationOperationV1::PutLatestState(
            LatestStateActuationV1::new("kv_state", "actuated", r#"{"v":9}"#).unwrap(),
        )],
    )
    .expect("actuation batch");
    engine.actuate(batch).expect("actuate");

    // Register a real source dependency and erase `src-disposable` to produce a completed
    // `_fathomdb_dependency_closures` row (`cause = 'source_erased', phase = 'complete'`).
    engine
        .register_source_dependency(
            fathomdb_engine::SourceDependencyRegistrationV1::new(
                "dep-disposable-1",
                "rev-disposable-1",
                "rev-disposable-derived-1",
            )
            .unwrap(),
        )
        .expect("register source dependency");
    engine.drain(10_000).expect("drain before erase_source");
    engine.erase_source("src-disposable").expect("erase disposable source for completed closure");

    engine.drain(10_000).expect("drain alpha");

    let read_ctx = ReadContextV1::new(ReadView::default(), SearchFilter::default()).unwrap();
    let frozen = engine.freeze_read_context(&read_ctx).expect("freeze_read_context");

    let page = engine
        .read_canonical_page(
            "note",
            &frozen,
            &PageRequestV1 { schema_version: 1, limit: 1, cursor: None },
        )
        .expect("read_canonical_page");
    let page_cursor = page.next_cursor;

    let mut ev_filter = SearchFilter::default();
    ev_filter.kind = Some("claim".to_string());
    let ev_read_ctx = ReadContextV1::new(ReadView::default(), ev_filter).unwrap();
    let ev_frozen = engine.freeze_read_context(&ev_read_ctx).expect("freeze ev_read_context");
    let ev_search = engine
        .search_with_evidence(&EvidenceSearchRequestV1::new("consensus".to_string(), ev_frozen))
        .expect("search_with_evidence");
    let ev_ref =
        ev_search.evidence.first().expect("expected fdbev1 evidence token").evidence_ref.clone();

    let mut graph_req = GraphExpandRequestV1::new(
        GraphSeedV1::Explicit { schema_version: 1, logical_ids: vec![IdSpace::logical("node-a1")] },
        TraversalDirection::Outgoing,
        GraphReadContextV1::Frozen { schema_version: 1, context: frozen.clone() },
        1,
        16,
        1_000,
    );
    graph_req.include_evidence = true;
    let graph_res = engine.graph_expand(&graph_req).expect("graph_expand");
    assert!(!graph_res.targets.is_empty());
    let graph_ev_ref = graph_res
        .evidence
        .as_ref()
        .and_then(|s| s.entries.first())
        .map(|e| e.target_evidence_ref.clone());

    engine.close().expect("close alpha engine");

    // Add a second scope ("beta").
    let engine_beta = open_bge_scoped(db_path, ScopePolicy::single("beta"));
    engine_beta
        .write(&[PreparedWrite::Node {
            kind: "note".to_string(),
            body: "beta scope isolated telemetry record".to_string(),
            source_id: SourceId::new("src-beta-1").unwrap(),
            logical_id: Some("node-b1".to_string()),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        }])
        .expect("write beta node");
    engine_beta.drain(10_000).expect("drain beta");
    engine_beta.close().expect("close beta engine");

    SeededTokens { frozen, page_cursor, ev_ref, graph_ev_ref }
}

#[test]
fn sm_ac_12_dir_and_tar_round_trip_with_vectors_audit_auto_vacuum_and_token_invalidation() {
    let dir = TempDir::new().expect("tempdir");
    let src_db = dir.path().join("source.sqlite");
    let tokens = seed_rich_multi_scope_store(&src_db);

    // Verify source genuinely has sparse operational_mutations.id, completed closure,
    // non_canonical_terminal_cursors, and actuation receipts before export.
    let (src_mut_ids, src_closure_count, src_receipt_count, src_vec_spans, src_proj_cursor) = {
        let c = Connection::open(&src_db).unwrap();
        let mut_ids: Vec<i64> = c
            .prepare("SELECT id FROM operational_mutations ORDER BY id ASC")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(
            mut_ids.windows(2).any(|w| w[1] - w[0] > 1),
            "expected sparse operational_mutations.id gap, got {mut_ids:?}"
        );
        let closures: i64 = c
            .query_row("SELECT COUNT(*) FROM _fathomdb_dependency_closures", [], |r| r.get(0))
            .unwrap();
        assert!(closures >= 1, "expected >= 1 completed closure");
        let receipts: i64 = c
            .query_row("SELECT COUNT(*) FROM _fathomdb_actuation_receipts", [], |r| r.get(0))
            .unwrap();
        assert!(receipts >= 1, "expected >= 1 actuation receipt");
        let non_canon: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM _fathomdb_projection_terminal WHERE owner_kind = 'non_canonical'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(non_canon >= 1, "expected >= 1 non_canonical_terminal_cursors");
        let spans: Vec<(i64, i64, i64)> = c
            .prepare("SELECT vector_rowid, write_cursor, body_length FROM _fathomdb_vector_spans ORDER BY vector_rowid ASC")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(!spans.is_empty());
        let pcursor: i64 = c
            .query_row(
                "SELECT COALESCE(CAST(value AS INTEGER), 0) FROM _fathomdb_open_state WHERE key = 'projection_cursor'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        (mut_ids, closures, receipts, spans, pcursor)
    };

    // Healthy written DB has FTS sanitation = "dirty"; v2 export MUST succeed without
    // requiring `recover --complete-erasures` first.
    let out_dir = dir.path().join("export_dir");
    let dir_report = export_logical_archive_v2(
        &src_db,
        &out_dir,
        LogicalExportV2Options { include_vectors: true, include_audit: true },
    )
    .expect("export to directory must succeed on healthy dirty-FTS DB");
    assert_eq!(dir_report.container_kind, LogicalExportContainerKind::Dir);
    assert_eq!(dir_report.format, LOGICAL_EXPORT_FORMAT_V2);
    assert_eq!(dir_report.source_schema_version, SCHEMA_VERSION);
    assert!(dir_report.include_vectors);
    assert!(dir_report.include_audit);
    assert_eq!(dir_report.manifest_sha256.len(), 64);

    // Verify zero `embedding_bin` or `mean_vec` strings in exported directory.
    for entry in fs::read_dir(&out_dir).expect("read export_dir") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("bin") {
            let text = fs::read_to_string(&path).expect("read archive text file");
            assert!(
                !text.contains("embedding_bin"),
                "forbidden embedding_bin found in {}",
                path.display()
            );
            assert!(!text.contains("mean_vec"), "forbidden mean_vec found in {}", path.display());
        }
    }

    // Export to `.tar` as well.
    let out_tar = dir.path().join("export.tar");
    let tar_report = export_logical_archive_v2(
        &src_db,
        &out_tar,
        LogicalExportV2Options { include_vectors: true, include_audit: true },
    )
    .expect("export to .tar");
    assert_eq!(tar_report.container_kind, LogicalExportContainerKind::Tar);
    assert_eq!(tar_report.manifest_sha256, dir_report.manifest_sha256);

    // Import from `.tar` with `--reuse-vectors` and default `auto_vacuum = INCREMENTAL`.
    let imported_inc = dir.path().join("imported_inc.sqlite");
    let imp_inc = import_logical_archive_v2(
        &out_tar,
        &imported_inc,
        LogicalImportV2Options {
            reuse_vectors: true,
            auto_vacuum: ImportAutoVacuum::Incremental,
            expected_embedder: Some(EmbedderIdentity::new(BGE_NAME, BGE_REV, DIM)),
        },
    )
    .expect("import from .tar with reuse_vectors + incremental");
    assert_eq!(imp_inc.container_kind, LogicalExportContainerKind::Tar);
    assert_eq!(imp_inc.target_schema_version, SCHEMA_VERSION);
    assert_eq!(imp_inc.auto_vacuum, ImportAutoVacuum::Incremental);
    assert!(imp_inc.reused_vectors);
    assert!(imp_inc.vector_count >= 2);
    assert!(!imp_inc.mean_vec_pinned, "< 256 vectors must not pin mean_vec");
    assert!(!imp_inc.projections_pending, "reused vectors should have no pending projection work");

    // Verify PRAGMA auto_vacuum == 2, bootstrap ledger row, visibility nonces, mean_vec IS NULL,
    // exact sparse operational_mutations.id, closures, actuation receipts, vector spans, and cursor continuity.
    {
        let conn = Connection::open(&imported_inc).expect("open imported_inc");
        let av: i64 = conn.pragma_query_value(None, "auto_vacuum", |r| r.get(0)).unwrap();
        assert_eq!(av, 2, "expected INCREMENTAL auto_vacuum = 2");
        let mean_is_null: bool = conn
            .query_row(
                "SELECT mean_vec IS NULL FROM _fathomdb_embedder_profiles WHERE profile = 'default'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(mean_is_null, "< 256 vectors must store mean_vec IS NULL");

        let boot_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM _fathomdb_schema_migrations WHERE mode = 'bootstrap' AND to_version = ?1",
                [SCHEMA_VERSION],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(boot_count, 1);

        let (nonce, gnonce, coal): (String, String, i64) = conn
            .query_row(
                "SELECT state_nonce, global_struct_nonce, coalescing FROM _fathomdb_read_visibility_state WHERE singleton = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(nonce.len(), 64);
        assert_eq!(gnonce.len(), 64);
        assert_eq!(coal, 0);

        let dst_mut_ids: Vec<i64> = conn
            .prepare("SELECT id FROM operational_mutations ORDER BY id ASC")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(dst_mut_ids, src_mut_ids, "sparse operational_mutations.id must match");

        let dst_closures: i64 = conn
            .query_row("SELECT COUNT(*) FROM _fathomdb_dependency_closures", [], |r| r.get(0))
            .unwrap();
        assert_eq!(dst_closures, src_closure_count);

        let dst_receipts: i64 = conn
            .query_row("SELECT COUNT(*) FROM _fathomdb_actuation_receipts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(dst_receipts, src_receipt_count);

        let dst_spans: Vec<(i64, i64, i64)> = conn
            .prepare("SELECT vector_rowid, write_cursor, body_length FROM _fathomdb_vector_spans ORDER BY vector_rowid ASC")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(dst_spans, src_vec_spans, "vector_rowid / spans must match exactly");

        let dst_pcursor: i64 = conn
            .query_row(
                "SELECT COALESCE(CAST(value AS INTEGER), 0) FROM _fathomdb_open_state WHERE key = 'projection_cursor'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        assert!(
            dst_pcursor >= src_proj_cursor,
            "projection_cursor must not stall (dst_pcursor={dst_pcursor}, src_proj_cursor={src_proj_cursor})"
        );
    }

    assert_full_integrity_and_offline_dpi(&imported_inc, ScopePolicy::single("alpha"));

    // Verify beta scope isolation.
    {
        let beta_eng = open_bge_scoped(&imported_inc, ScopePolicy::single("beta"));
        let beta_hits = beta_eng.search("telemetry").expect("beta scope search");
        assert_eq!(beta_hits.results.len(), 1);
        assert_eq!(beta_hits.results[0].id.value, "node-b1");
        beta_eng.close().expect("close beta_eng");
    }

    // Verify search, property filter, graph_expand parity, and pre-export token rejection on imported store.
    {
        let engine = open_bge_scoped(&imported_inc, ScopePolicy::single("alpha"));
        let search = engine.search("quantum").expect("search quantum");
        assert!(!search.results.is_empty());
        assert_eq!(search.results[0].id.value, "node-a1");

        let mut filter = SearchFilter::default();
        filter.property_predicates.push(PropertyPredicate {
            key: "priority".to_string(),
            op: PropertyComparisonOp::Eq,
            value: PropertyValue::String("high".to_string()),
        });
        let filtered =
            engine.search_filtered("quantum", Some(filter)).expect("property predicate search");
        assert_eq!(filtered.results.len(), 1);

        // Graph traversal parity on imported store.
        let fresh_ctx = ReadContextV1::new(ReadView::default(), SearchFilter::default()).unwrap();
        let fresh_frozen = engine.freeze_read_context(&fresh_ctx).unwrap();
        let g_req = GraphExpandRequestV1::new(
            GraphSeedV1::Explicit {
                schema_version: 1,
                logical_ids: vec![IdSpace::logical("node-a1")],
            },
            TraversalDirection::Outgoing,
            GraphReadContextV1::Frozen { schema_version: 1, context: fresh_frozen.clone() },
            1,
            16,
            1_000,
        );
        let g_res = engine.graph_expand(&g_req).expect("graph_expand on imported store");
        assert_eq!(g_res.targets.len(), 1);
        assert_eq!(g_res.targets[0].logical_id, "node-a2");

        // Pre-export FrozenReadContextV1 MUST be rejected.
        assert!(
            engine
                .read_canonical_page(
                    "note",
                    &tokens.frozen,
                    &PageRequestV1 { schema_version: 1, limit: 1, cursor: None },
                )
                .is_err(),
            "pre-export FrozenReadContextV1 must be rejected on imported store"
        );

        // Pre-export PageCursor MUST be rejected even with a fresh frozen context.
        if let Some(cursor) = tokens.page_cursor {
            assert!(
                engine
                    .read_canonical_page(
                        "note",
                        &fresh_frozen,
                        &PageRequestV1 { schema_version: 1, limit: 1, cursor: Some(cursor) },
                    )
                    .is_err(),
                "pre-export PageCursor must be rejected on imported store"
            );
        }

        // Pre-export fdbev1 EvidenceRef token MUST be rejected.
        assert!(
            engine
                .resolve_evidence(&EvidenceResolveRequestV1 {
                    schema_version: 1,
                    evidence_ref: tokens.ev_ref,
                    context: fresh_frozen.clone(),
                })
                .is_err(),
            "pre-export fdbev1 token must be rejected"
        );

        // Pre-export fdbgev1 GraphEvidenceRef token MUST be rejected.
        if let Some(graph_ev_ref) = tokens.graph_ev_ref {
            assert!(
                engine
                    .resolve_graph_evidence(&GraphEvidenceResolveRequestV1 {
                        schema_version: 1,
                        evidence_ref: graph_ev_ref,
                        context: fresh_frozen,
                    })
                    .is_err(),
                "pre-export fdbgev1 token must be rejected"
            );
        }
        engine.close().expect("close imported_inc");
    }

    // Import from directory WITHOUT `--reuse-vectors` and `--auto-vacuum none`.
    let imported_none = dir.path().join("imported_none.sqlite");
    let imp_none = import_logical_archive_v2(
        &out_dir,
        &imported_none,
        LogicalImportV2Options {
            reuse_vectors: false,
            auto_vacuum: ImportAutoVacuum::None,
            expected_embedder: None,
        },
    )
    .expect("import from dir without reuse_vectors + auto_vacuum none");
    assert_eq!(imp_none.auto_vacuum, ImportAutoVacuum::None);
    assert!(!imp_none.reused_vectors);
    assert_eq!(imp_none.vector_count, 0);
    assert!(imp_none.projections_pending);
    {
        let conn = Connection::open(&imported_none).expect("open imported_none");
        let av: i64 = conn.pragma_query_value(None, "auto_vacuum", |r| r.get(0)).unwrap();
        assert_eq!(av, 0, "expected NONE auto_vacuum = 0");
    }
    assert_full_integrity_and_offline_dpi(&imported_none, ScopePolicy::single("alpha"));
}

#[test]
fn sm_ac_13_erasure_gates_queued_refusal_canary_absence_and_mean_vec_256_threshold() {
    let dir = TempDir::new().expect("tempdir");

    // 1. Queued erasure request (HITL-3) MUST fail closed on export.
    let queued_db = dir.path().join("queued.sqlite");
    let ticket: String;
    {
        let engine = Arc::new(
            Engine::open_with_test_choice_and_config_for_test(
                &queued_db,
                TestEmbedderChoice::Caller(Arc::new(SimulatedBgeEmbedder::default())),
                EngineConfig {
                    physical_erasure_policy: Some(PhysicalErasurePolicy::ExplicitMaintenance),
                    ..Default::default()
                },
            )
            .expect("open explicit maintenance db")
            .engine,
        );
        engine
            .write(&[PreparedWrite::Node {
                kind: "note".to_string(),
                body: "CANARY_ERASED_PII secret payload".to_string(),
                source_id: SourceId::new("src-canary").unwrap(),
                logical_id: Some("node-canary".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write canary");
        engine.drain(10_000).expect("drain canary");
        let mut handle =
            engine.begin_erasure_maintenance(5_000).expect("begin maintenance to queue");
        ticket = match handle
            .queue_physical_erasure(
                PhysicalErasureSelector::SourceAllAtCut { source_id: "src-canary".to_string() },
                "ddcfe624b1464d388b6ec5bfe6483c45",
            )
            .expect("queue physical erasure")
        {
            QueueResult::Accepted { ticket, .. } => ticket,
            other => panic!("unexpected QueueResult: {other:?}"),
        };
        handle.close().expect("close maintenance handle");
        drop(handle);
        Arc::try_unwrap(engine).expect("sole owner").close().expect("close queued_db");
    }
    let err = export_logical_archive_v2(
        &queued_db,
        dir.path().join("queued_out.tar"),
        LogicalExportV2Options::default(),
    )
    .expect_err("phase = 'queued' MUST fail closed on export");
    assert_eq!(err.code, LogicalExportV2ErrorCode::PendingErasure);
    assert!(!dir.path().join("queued_out.tar").exists());

    // Verify executing / sanitizing / finalizing phases also fail closed.
    for phase in ["executing", "sanitizing", "finalizing"] {
        let ph_db = dir.path().join(format!("phase_{phase}.sqlite"));
        fs::copy(&queued_db, &ph_db).unwrap();
        {
            let c = Connection::open(&ph_db).unwrap();
            c.execute(
                "UPDATE _fathomdb_erasure_requests SET payload = json_set(payload, '$.status.phase', ?1)",
                [phase],
            )
            .unwrap();
            let observed: String = c
                .query_row("SELECT phase FROM _fathomdb_erasure_requests LIMIT 1", [], |r| r.get(0))
                .unwrap();
            assert_eq!(observed, phase, "generated phase column must reflect updated status.phase");
        }
        let ph_err = export_logical_archive_v2(
            &ph_db,
            dir.path().join(format!("phase_{phase}.tar")),
            LogicalExportV2Options::default(),
        )
        .expect_err("in-progress erasure phase must fail closed");
        assert_eq!(ph_err.code, LogicalExportV2ErrorCode::PendingErasure);
    }

    // 2. Complete physical erasure of CANARY_ERASED_PII -> export cleanly with 0 raw-byte occurrences.
    {
        let engine = Arc::new(
            Engine::open_with_test_choice_and_config_for_test(
                &queued_db,
                TestEmbedderChoice::Caller(Arc::new(SimulatedBgeEmbedder::default())),
                EngineConfig {
                    physical_erasure_policy: Some(PhysicalErasurePolicy::ExplicitMaintenance),
                    ..Default::default()
                },
            )
            .expect("reopen explicit maintenance db")
            .engine,
        );
        let mut handle = engine.begin_erasure_maintenance(5_000).expect("begin maintenance");
        handle.complete_physical_erasure(&ticket).expect("complete physical erasure");
        handle.close().expect("close maintenance handle");
        drop(handle);
        Arc::try_unwrap(engine).expect("sole owner").close().expect("close cleaned db");
    }
    let clean_tar = dir.path().join("clean_erased.tar");
    export_logical_archive_v2(&queued_db, &clean_tar, LogicalExportV2Options::default())
        .expect("export after completed physical erasure");
    let tar_bytes = fs::read(&clean_tar).expect("read clean_tar");
    assert!(
        !tar_bytes.windows(b"CANARY_ERASED_PII".len()).any(|w| w == b"CANARY_ERASED_PII"),
        "CANARY_ERASED_PII leaked into archive"
    );
    let clean_imported = dir.path().join("clean_imported.sqlite");
    import_logical_archive_v2(&clean_tar, &clean_imported, LogicalImportV2Options::default())
        .expect("import clean erased archive");
    let db_bytes = fs::read(&clean_imported).expect("read clean_imported");
    assert!(
        !db_bytes.windows(b"CANARY_ERASED_PII".len()).any(|w| w == b"CANARY_ERASED_PII"),
        "CANARY_ERASED_PII leaked into imported DB"
    );

    // 3. >= 256 vectors pins mean_vec, mismatched embedder refused, tampered probe refused,
    //    and drifted 45-probe refused on open.
    let vec256_db = dir.path().join("vec256.sqlite");
    {
        let engine = open_bge_scoped(&vec256_db, ScopePolicy::default());
        engine.configure_vector_kind_for_test("note").expect("enroll note vector kind");
        let mut batch = Vec::new();
        for i in 0..MEAN_VEC_PIN_THRESHOLD {
            batch.push(PreparedWrite::Node {
                kind: "note".to_string(),
                body: format!("corpus document number {i} for mean centering test"),
                source_id: SourceId::new(format!("src-{i}")).unwrap(),
                logical_id: Some(format!("doc-{i}")),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            });
        }
        engine.write(&batch).expect("write 256 nodes");
        engine.drain(30_000).expect("drain 256 nodes");
        engine.close().expect("close vec256");
    }
    // Reopen once after enrolling "note" so Engine::open collects the 45-row TC-68 probe baseline.
    {
        let engine = open_bge_scoped(&vec256_db, ScopePolicy::default());
        engine.close().expect("close vec256 after probe baseline");
    }
    let vec256_dir = dir.path().join("vec256_export");
    export_logical_archive_v2(
        &vec256_db,
        &vec256_dir,
        LogicalExportV2Options { include_vectors: true, include_audit: false },
    )
    .expect("export 256 vectors");

    // Refuses mismatched expected_embedder.
    let mismatch_err = import_logical_archive_v2(
        &vec256_dir,
        dir.path().join("mismatch.sqlite"),
        LogicalImportV2Options {
            reuse_vectors: true,
            auto_vacuum: ImportAutoVacuum::Incremental,
            expected_embedder: Some(SimulatedBgeEmbedder::other_identity().identity()),
        },
    )
    .expect_err("mismatched expected_embedder must fail");
    assert_eq!(mismatch_err.code, LogicalExportV2ErrorCode::EmbedderMismatch);

    // Tampered 44-row embed_probe.ndjson fails closed at Pass 1.
    {
        let bad_probe_dir = dir.path().join("bad_probe_dir");
        export_logical_archive_v2(
            &vec256_db,
            &bad_probe_dir,
            LogicalExportV2Options { include_vectors: true, include_audit: false },
        )
        .unwrap();
        let probe_path = bad_probe_dir.join("embed_probe.ndjson");
        let probe_text = fs::read_to_string(&probe_path).unwrap();
        let truncated: String = probe_text.lines().take(44).map(|l| format!("{l}\n")).collect();
        fs::write(&probe_path, truncated.as_bytes()).unwrap();
        let mf_path = bad_probe_dir.join("manifest.json");
        let mut mf: ManifestV2 = serde_json::from_slice(&fs::read(&mf_path).unwrap()).unwrap();
        let new_sha: String =
            Sha256::digest(truncated.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        for e in &mut mf.files {
            if e.path == "embed_probe.ndjson" {
                e.sha256 = new_sha.clone();
                e.byte_len = truncated.len() as u64;
                e.row_count = 44;
            }
        }
        fs::write(&mf_path, serde_json::to_vec_pretty(&mf).unwrap()).unwrap();
        let probe_err = import_logical_archive_v2(
            &bad_probe_dir,
            dir.path().join("bad_probe.sqlite"),
            LogicalImportV2Options {
                reuse_vectors: true,
                auto_vacuum: ImportAutoVacuum::Incremental,
                expected_embedder: None,
            },
        )
        .expect_err("44-row embed_probe must fail closed");
        assert_eq!(probe_err.code, LogicalExportV2ErrorCode::MalformedArchive);
    }

    // Tampered embed_probe.ndjson identity mismatch (45 rows, wrong embedder_name) fails closed.
    {
        let bad_id_dir = dir.path().join("bad_probe_id_dir");
        export_logical_archive_v2(
            &vec256_db,
            &bad_id_dir,
            LogicalExportV2Options { include_vectors: true, include_audit: false },
        )
        .unwrap();
        let probe_path = bad_id_dir.join("embed_probe.ndjson");
        let probe_text = fs::read_to_string(&probe_path).unwrap();
        let tampered = probe_text.replacen(BGE_NAME, "wrong/embedder-name", 1);
        fs::write(&probe_path, tampered.as_bytes()).unwrap();
        let mf_path = bad_id_dir.join("manifest.json");
        let mut mf: ManifestV2 = serde_json::from_slice(&fs::read(&mf_path).unwrap()).unwrap();
        let new_sha: String =
            Sha256::digest(tampered.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        for e in &mut mf.files {
            if e.path == "embed_probe.ndjson" {
                e.sha256 = new_sha.clone();
                e.byte_len = tampered.len() as u64;
            }
        }
        fs::write(&mf_path, serde_json::to_vec_pretty(&mf).unwrap()).unwrap();
        let id_err = import_logical_archive_v2(
            &bad_id_dir,
            dir.path().join("bad_probe_id.sqlite"),
            LogicalImportV2Options {
                reuse_vectors: true,
                auto_vacuum: ImportAutoVacuum::Incremental,
                expected_embedder: None,
            },
        )
        .expect_err("embed_probe identity mismatch must fail closed");
        assert_eq!(id_err.code, LogicalExportV2ErrorCode::EmbedderMismatch);
    }

    // NaN / Inf in vectors.f32.bin fails closed even with recomputed manifest checksum.
    for (label, bad_float) in [("nan", f32::NAN), ("inf", f32::INFINITY)] {
        let bad_vec_dir = dir.path().join(format!("bad_vec_{label}_dir"));
        export_logical_archive_v2(
            &vec256_db,
            &bad_vec_dir,
            LogicalExportV2Options { include_vectors: true, include_audit: false },
        )
        .unwrap();
        let vpath = bad_vec_dir.join("vectors.f32.bin");
        let mut vbytes = fs::read(&vpath).unwrap();
        vbytes[0..4].copy_from_slice(&bad_float.to_le_bytes());
        fs::write(&vpath, &vbytes).unwrap();
        let mf_path = bad_vec_dir.join("manifest.json");
        let mut mf: ManifestV2 = serde_json::from_slice(&fs::read(&mf_path).unwrap()).unwrap();
        let new_sha: String = Sha256::digest(&vbytes).iter().map(|b| format!("{b:02x}")).collect();
        for e in &mut mf.files {
            if e.path == "vectors.f32.bin" {
                e.sha256 = new_sha.clone();
                e.byte_len = vbytes.len() as u64;
            }
        }
        fs::write(&mf_path, serde_json::to_vec_pretty(&mf).unwrap()).unwrap();
        let v_err = import_logical_archive_v2(
            &bad_vec_dir,
            dir.path().join(format!("bad_vec_{label}.sqlite")),
            LogicalImportV2Options {
                reuse_vectors: true,
                auto_vacuum: ImportAutoVacuum::Incremental,
                expected_embedder: None,
            },
        )
        .expect_err("non-finite float in vectors.f32.bin must fail closed");
        assert_eq!(v_err.code, LogicalExportV2ErrorCode::MalformedArchive);
    }

    // Valid import pins mean_vec (verified non-NULL in SQLite).
    let vec256_imported = dir.path().join("vec256_imported.sqlite");
    let imp256 = import_logical_archive_v2(
        &vec256_dir,
        &vec256_imported,
        LogicalImportV2Options {
            reuse_vectors: true,
            auto_vacuum: ImportAutoVacuum::Incremental,
            expected_embedder: Some(EmbedderIdentity::new(BGE_NAME, BGE_REV, DIM)),
        },
    )
    .expect("import 256 vectors");
    assert!(imp256.mean_vec_pinned, ">= 256 BGE vectors must pin mean_vec");
    assert_eq!(imp256.vector_count, MEAN_VEC_PIN_THRESHOLD);
    {
        let c = Connection::open(&vec256_imported).unwrap();
        let mean_non_null: bool = c
            .query_row(
                "SELECT mean_vec IS NOT NULL FROM _fathomdb_embedder_profiles WHERE profile = 'default'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(mean_non_null, ">= 256 BGE vectors must persist non-NULL mean_vec");
    }

    // Opening with a drifted embedder of the same identity MUST fail closed via TC-68 45-probe equivalence!
    let open_err = Engine::open_with_test_choice_and_config_for_test(
        &vec256_imported,
        TestEmbedderChoice::Caller(Arc::new(SimulatedBgeEmbedder::drifted())),
        EngineConfig::default(),
    )
    .expect_err("drifted embedder must fail TC-68 45-probe equivalence on open");
    assert!(
        matches!(open_err, EngineOpenError::VectorEquivalenceMismatch { .. }),
        "expected VectorEquivalenceMismatch, got {open_err:?}"
    );
}

fn make_raw_ustar_header(name: &str, prefix: &str, size_field: &[u8], typeflag: u8) -> [u8; 512] {
    let mut hdr = [0u8; 512];
    hdr[0..name.len()].copy_from_slice(name.as_bytes());
    hdr[100..108].copy_from_slice(b"0000644\0");
    hdr[108..116].copy_from_slice(b"0000000\0");
    hdr[116..124].copy_from_slice(b"0000000\0");
    hdr[124..124 + size_field.len()].copy_from_slice(size_field);
    hdr[136..148].copy_from_slice(b"00000000000\0");
    hdr[148..156].copy_from_slice(b"        ");
    hdr[156] = typeflag;
    hdr[257..263].copy_from_slice(b"ustar\0");
    hdr[263..265].copy_from_slice(b"00");
    hdr[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    let chk: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
    let chk_s = format!("{chk:06o}\0 ");
    hdr[148..156].copy_from_slice(chk_s.as_bytes());
    hdr
}

#[test]
fn adversarial_ustar_security_and_filesystem_lock_matrix() {
    let dir = TempDir::new().expect("tempdir");

    // USTAR security checks:
    // a) path traversal (`../evil`) & absolute path (`/abs/path`)
    for bad_name in ["../evil", "/abs/path"] {
        let mut tar_bad = make_raw_ustar_header(bad_name, "", b"00000000000\0", b'0').to_vec();
        tar_bad.extend_from_slice(&[0u8; 1024]);
        assert!(verify_ustar_archive_bytes(&tar_bad).is_err());
    }

    // b) non-zero 155-byte USTAR prefix (`../evil` + `manifest.json`)
    let mut tar_prefix =
        make_raw_ustar_header("manifest.json", "../evil", b"00000000000\0", b'0').to_vec();
    tar_prefix.extend_from_slice(&[0u8; 1024]);
    assert!(verify_ustar_archive_bytes(&tar_prefix).is_err());

    // c) symlink / hardlink / directory typeflags rejected
    for tf in [b'1', b'2', b'5', b'x', b'L'] {
        let mut bad_tf = make_raw_ustar_header("manifest.json", "", b"00000000000\0", tf).to_vec();
        bad_tf.extend_from_slice(&[0u8; 1024]);
        assert!(verify_ustar_archive_bytes(&bad_tf).is_err(), "typeflag {tf} must be refused");
    }

    // d) GNU base-256 size rejected
    let mut base256_size = [0u8; 12];
    base256_size[0] = 0x80;
    let mut tar_b256 = make_raw_ustar_header("manifest.json", "", &base256_size, b'0').to_vec();
    tar_b256.extend_from_slice(&[0u8; 1024]);
    assert!(verify_ustar_archive_bytes(&tar_b256).is_err());

    // e) duplicate entry in tar rejected
    let mut dup_tar = make_raw_ustar_header("manifest.json", "", b"00000000000\0", b'0').to_vec();
    dup_tar.extend_from_slice(&make_raw_ustar_header("manifest.json", "", b"00000000000\0", b'0'));
    dup_tar.extend_from_slice(&[0u8; 1024]);
    assert!(verify_ustar_archive_bytes(&dup_tar).is_err());

    // Seed base DB for filesystem/lock tests.
    let db = dir.path().join("base.sqlite");
    {
        let engine = Engine::open_with_choice(&db, EmbedderChoice::None).expect("open base").engine;
        engine
            .write(&[PreparedWrite::Node {
                kind: "note".to_string(),
                body: "hello adversarial matrix".to_string(),
                source_id: SourceId::new("src-1").unwrap(),
                logical_id: Some("n1".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write");
        engine.close().expect("close");
    }

    // 1. Live Engine lock contention -> LockHeld, no output created.
    {
        let _live = Engine::open_with_choice(&db, EmbedderChoice::None).expect("live engine");
        let out = dir.path().join("should_not_exist.tar");
        let err = export_logical_archive_v2(&db, &out, LogicalExportV2Options::default())
            .expect_err("live lock must fail");
        assert_eq!(err.code, LogicalExportV2ErrorCode::LockHeld);
        assert!(!out.exists());
    }

    // 2. Pre-existing `<out>.part` on Tar export fails closed WITHOUT clobbering `<out>.part`!
    {
        let tar_out = dir.path().join("preserve_part.tar");
        let pre_part = dir.path().join("preserve_part.tar.part");
        fs::write(&pre_part, b"KEEP_MY_EXISTING_PART").unwrap();
        let err = export_logical_archive_v2(&db, &tar_out, LogicalExportV2Options::default())
            .expect_err("pre-existing <out>.part must fail closed");
        assert_eq!(err.code, LogicalExportV2ErrorCode::TargetExists);
        assert_eq!(fs::read(&pre_part).unwrap(), b"KEEP_MY_EXISTING_PART");
    }

    // 3. Non-overwrite refusal on existing --out (even empty dir) & `<NEW_DB_PATH>` 0-byte + -wal.
    let empty_dir = dir.path().join("existing_empty_dir");
    fs::create_dir(&empty_dir).unwrap();
    let err = export_logical_archive_v2(&db, &empty_dir, LogicalExportV2Options::default())
        .expect_err("existing empty dir --out must be refused");
    assert_eq!(err.code, LogicalExportV2ErrorCode::TargetExists);

    let good_tar = dir.path().join("good.tar");
    export_logical_archive_v2(&db, &good_tar, LogicalExportV2Options::default())
        .expect("export tar");

    let zero_db = dir.path().join("zero_with_wal.sqlite");
    fs::write(&zero_db, b"").unwrap();
    fs::write(format!("{}-wal", zero_db.display()), b"WALDATA").unwrap();
    let z_err = import_logical_archive_v2(&good_tar, &zero_db, LogicalImportV2Options::default())
        .expect_err("0-byte existing target + -wal must be refused");
    assert_eq!(z_err.code, LogicalExportV2ErrorCode::TargetExists);

    // 4. Trailing non-zero bytes after USTAR EOF rejected, truncated EOF rejected, non-zero padding rejected.
    let raw_tar = fs::read(&good_tar).unwrap();
    let mut smuggled = raw_tar.clone();
    smuggled.extend_from_slice(&[0x42u8; 512]);
    assert!(verify_ustar_archive_bytes(&smuggled).is_err(), "trailing bytes after EOF must fail");
    assert!(
        verify_ustar_archive_bytes(&raw_tar[..raw_tar.len() - 512]).is_err(),
        "truncated EOF must fail"
    );
    {
        let mut bad_pad = raw_tar.clone();
        let sz_str = std::str::from_utf8(&bad_pad[124..135]).unwrap().trim();
        let sz = usize::from_str_radix(sz_str, 8).unwrap();
        if !sz.is_multiple_of(512) {
            bad_pad[512 + sz] = 0xAA;
            assert!(
                verify_ustar_archive_bytes(&bad_pad).is_err(),
                "non-zero USTAR padding byte must fail"
            );
        }
    }

    let good_dir = dir.path().join("good_dir");
    export_logical_archive_v2(&db, &good_dir, LogicalExportV2Options::default())
        .expect("export dir");

    // dir-mode parent collision
    let inside_dir_target = good_dir.join("inside.sqlite");
    let col_err =
        import_logical_archive_v2(&good_dir, &inside_dir_target, LogicalImportV2Options::default())
            .expect_err("dir-mode parent collision must fail");
    assert_eq!(col_err.code, LogicalExportV2ErrorCode::PathCollision);

    // extra undeclared file
    let extra_path = good_dir.join("extra_evil.txt");
    fs::write(&extra_path, b"evil").unwrap();
    let extra_err = import_logical_archive_v2(
        &good_dir,
        dir.path().join("extra_target.sqlite"),
        LogicalImportV2Options::default(),
    )
    .expect_err("undeclared file must fail");
    assert_eq!(extra_err.code, LogicalExportV2ErrorCode::MalformedArchive);
    fs::remove_file(&extra_path).unwrap();

    // 1-byte tamper
    let nodes_path = good_dir.join("canonical_nodes.ndjson");
    let mut bytes = fs::read(&nodes_path).unwrap();
    bytes[0] ^= 0x01;
    fs::write(&nodes_path, bytes).unwrap();
    let target = dir.path().join("tampered_target.sqlite");
    let err = import_logical_archive_v2(&good_dir, &target, LogicalImportV2Options::default())
        .expect_err("1-byte tamper must fail");
    assert_eq!(err.code, LogicalExportV2ErrorCode::ChecksumMismatch);
    assert!(!target.exists());
    assert!(!PathBuf::from(format!("{}.lock", target.display())).exists());
    assert!(!PathBuf::from(format!("{}.import.part", target.display())).exists());

    // 5. Non-empty -journal, malformed -wal, and symlink -shm refused on export.
    let bad_wal_db = dir.path().join("bad_wal.sqlite");
    fs::copy(&db, &bad_wal_db).unwrap();
    fs::write(format!("{}-wal", bad_wal_db.display()), b"NOT_A_VALID_SQLITE_WAL_HEADER_000000")
        .unwrap();
    let wal_err = export_logical_archive_v2(
        &bad_wal_db,
        dir.path().join("bad_wal_out.tar"),
        LogicalExportV2Options::default(),
    )
    .expect_err("malformed -wal must fail");
    assert_eq!(wal_err.code, LogicalExportV2ErrorCode::DatabaseInvalid);

    let bad_j_db = dir.path().join("bad_journal.sqlite");
    fs::copy(&db, &bad_j_db).unwrap();
    fs::write(format!("{}-journal", bad_j_db.display()), b"NONEMPTY_JOURNAL").unwrap();
    let j_err = export_logical_archive_v2(
        &bad_j_db,
        dir.path().join("bad_j_out.tar"),
        LogicalExportV2Options::default(),
    )
    .expect_err("non-empty -journal must fail");
    assert_eq!(j_err.code, LogicalExportV2ErrorCode::DatabaseInvalid);

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let shm_sentinel = dir.path().join("shm_sentinel.txt");
        fs::write(&shm_sentinel, b"SHM_SAFE").unwrap();
        let sym_shm_db = dir.path().join("sym_shm.sqlite");
        fs::copy(&db, &sym_shm_db).unwrap();
        symlink(&shm_sentinel, format!("{}-shm", sym_shm_db.display())).unwrap();
        let shm_err = export_logical_archive_v2(
            &sym_shm_db,
            dir.path().join("sym_shm_out.tar"),
            LogicalExportV2Options::default(),
        )
        .expect_err("symlink -shm must be refused");
        assert_eq!(shm_err.code, LogicalExportV2ErrorCode::DatabaseInvalid);
        assert_eq!(fs::read(&shm_sentinel).unwrap(), b"SHM_SAFE");
    }

    // 6. Read-only directory export (Unix) with 0-byte -wal and no .lock mutation.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ro_dir = dir.path().join("ro_dir");
        fs::create_dir(&ro_dir).unwrap();
        let ro_db = ro_dir.join("store.sqlite");
        fs::copy(&db, &ro_db).unwrap();
        fs::write(ro_dir.join("store.sqlite-wal"), b"").unwrap();
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();
        let ro_out = dir.path().join("ro_export.tar");
        let res = export_logical_archive_v2(&ro_db, &ro_out, LogicalExportV2Options::default());
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755)).unwrap();
        res.expect("read-only dir with 0-byte -wal must export cleanly via immutable=1");
        assert!(!ro_dir.join("store.sqlite-shm").exists());
        assert!(!ro_dir.join("store.sqlite.lock").exists());
    }

    // 7. Symlink .lock refusal on export & import without touching symlink target.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let sym_target = dir.path().join("sentinel.txt");
        fs::write(&sym_target, b"DO_NOT_TOUCH").unwrap();
        let sym_db = dir.path().join("sym.sqlite");
        fs::copy(&db, &sym_db).unwrap();
        let sym_lock = PathBuf::from(format!("{}.lock", sym_db.display()));
        symlink(&sym_target, &sym_lock).unwrap();
        let err = export_logical_archive_v2(
            &sym_db,
            dir.path().join("sym_out.tar"),
            LogicalExportV2Options::default(),
        )
        .expect_err("symlink .lock on export must fail");
        assert_eq!(err.code, LogicalExportV2ErrorCode::DatabaseInvalid);
        assert_eq!(fs::read(&sym_target).unwrap(), b"DO_NOT_TOUCH");

        let sentinel = dir.path().join("imp_sentinel.txt");
        fs::write(&sentinel, b"SAFE").unwrap();
        let imp_target = dir.path().join("imp_sym.sqlite");
        symlink(&sentinel, format!("{}.lock", imp_target.display())).unwrap();
        let sym_imp_err =
            import_logical_archive_v2(&good_tar, &imp_target, LogicalImportV2Options::default())
                .expect_err("symlink .lock on import must fail");
        assert_eq!(sym_imp_err.code, LogicalExportV2ErrorCode::DatabaseInvalid);
        assert_eq!(fs::read(&sentinel).unwrap(), b"SAFE");
        assert!(!imp_target.exists());
    }

    // 8. Golden v39 (< SCHEMA_VERSION) and future v41 (> SCHEMA_VERSION) refusal.
    let golden_v39 = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../dev/fixtures/golden-0.8.32-schema39.sqlite");
    if golden_v39.exists() {
        let copy_v39 = dir.path().join("v39.sqlite");
        fs::copy(&golden_v39, &copy_v39).unwrap();
        let err = export_logical_archive_v2(
            &copy_v39,
            dir.path().join("v39_out.tar"),
            LogicalExportV2Options::default(),
        )
        .expect_err("v39 must be refused by v2 export");
        assert_eq!(err.code, LogicalExportV2ErrorCode::UnsupportedSchemaVersion);
    }
    let future_db = dir.path().join("v41.sqlite");
    fs::copy(&db, &future_db).unwrap();
    {
        let c = Connection::open(&future_db).unwrap();
        c.pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
    }
    let f_err = export_logical_archive_v2(
        &future_db,
        dir.path().join("v41_out.tar"),
        LogicalExportV2Options::default(),
    )
    .expect_err("v41 must be refused by v2 export");
    assert_eq!(f_err.code, LogicalExportV2ErrorCode::UnsupportedSchemaVersion);

    // 9. Mid-import Pass 2 NDJSON unknown-field AND SQLite constraint violation -> MalformedArchive (exit 66)
    //    leaving ZERO <NEW_DB_PATH>, ZERO .import.part*, and ZERO leaked .lock!
    {
        let bad_dir = dir.path().join("bad_pass2_dir");
        export_logical_archive_v2(&db, &bad_dir, LogicalExportV2Options::default()).unwrap();
        let bad_ndjson = b"{\"write_cursor\":1,\"embedding_bin\":\"forbidden\"}\n";
        fs::write(bad_dir.join("canonical_nodes.ndjson"), bad_ndjson).unwrap();
        let mf_path = bad_dir.join("manifest.json");
        let mut mf: ManifestV2 = serde_json::from_slice(&fs::read(&mf_path).unwrap()).unwrap();
        let new_sha: String =
            Sha256::digest(bad_ndjson).iter().map(|b| format!("{b:02x}")).collect();
        for entry in &mut mf.files {
            if entry.path == "canonical_nodes.ndjson" {
                entry.sha256 = new_sha.clone();
                entry.byte_len = bad_ndjson.len() as u64;
                entry.row_count = 1;
            }
        }
        fs::write(&mf_path, serde_json::to_vec_pretty(&mf).unwrap()).unwrap();

        let p2_target = dir.path().join("pass2_fail.sqlite");
        let p2_err =
            import_logical_archive_v2(&bad_dir, &p2_target, LogicalImportV2Options::default())
                .expect_err("forbidden embedding_bin NDJSON field must fail Pass 2");
        assert_eq!(p2_err.code, LogicalExportV2ErrorCode::MalformedArchive);
        assert!(!p2_target.exists(), "mid-import failure must not leave target DB");
        assert!(
            !PathBuf::from(format!("{}.lock", p2_target.display())).exists(),
            "must not leak .lock"
        );
        assert!(
            !PathBuf::from(format!("{}.import.part", p2_target.display())).exists(),
            "must not leak .import.part"
        );

        // SQLite CHECK constraint violation (duplicate write_cursor) -> MalformedArchive (exit 66, NOT Storage 70).
        let dup_dir = dir.path().join("dup_cursor_dir");
        export_logical_archive_v2(&db, &dup_dir, LogicalExportV2Options::default()).unwrap();
        let orig = fs::read_to_string(dup_dir.join("canonical_nodes.ndjson")).unwrap();
        let doubled = format!("{orig}{orig}");
        fs::write(dup_dir.join("canonical_nodes.ndjson"), doubled.as_bytes()).unwrap();
        let dmf_path = dup_dir.join("manifest.json");
        let mut dmf: ManifestV2 = serde_json::from_slice(&fs::read(&dmf_path).unwrap()).unwrap();
        let dsha: String =
            Sha256::digest(doubled.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        for entry in &mut dmf.files {
            if entry.path == "canonical_nodes.ndjson" {
                entry.sha256 = dsha.clone();
                entry.byte_len = doubled.len() as u64;
                entry.row_count = 2;
            }
        }
        fs::write(&dmf_path, serde_json::to_vec_pretty(&dmf).unwrap()).unwrap();
        let dup_err = import_logical_archive_v2(
            &dup_dir,
            dir.path().join("dup_target.sqlite"),
            LogicalImportV2Options::default(),
        )
        .expect_err("duplicate primary key constraint violation must return MalformedArchive");
        assert_eq!(dup_err.code, LogicalExportV2ErrorCode::MalformedArchive);
    }

    // 10. `--out` colliding with `<DB_PATH>` / sidecar / `.lock` fails closed.
    let col_err = export_logical_archive_v2(
        &db,
        format!("{}-wal", db.display()),
        LogicalExportV2Options::default(),
    )
    .expect_err("--out colliding with -wal must fail");
    assert!(matches!(
        col_err.code,
        LogicalExportV2ErrorCode::PathCollision | LogicalExportV2ErrorCode::TargetExists
    ));

    // 11. Active erasure gates: `erasure_pending_redaction` and `physical_erasure::active` (`cleaning`).
    {
        let red_db = dir.path().join("red_erasure.sqlite");
        fs::copy(&db, &red_db).unwrap();
        {
            let c = Connection::open(&red_db).unwrap();
            c.execute(
                "INSERT INTO operational_mutations(\
                    id, collection_name, record_key, op_kind, payload_json, schema_id, write_cursor, scope\
                 ) VALUES(99, 'erasure_pending_redaction', 'k', 'append', '{}', NULL, 50, '')",
                [],
            )
            .unwrap();
        }
        let red_err = export_logical_archive_v2(
            &red_db,
            dir.path().join("red_out.tar"),
            LogicalExportV2Options::default(),
        )
        .expect_err("pending telemetry redaction must fail closed");
        assert_eq!(red_err.code, LogicalExportV2ErrorCode::PendingErasure);

        let fts_clean_db = dir.path().join("fts_cleaning.sqlite");
        fs::copy(&db, &fts_clean_db).unwrap();
        {
            let c = Connection::open(&fts_clean_db).unwrap();
            c.execute(
                "INSERT OR REPLACE INTO _fathomdb_open_state(key, value) \
                 VALUES('_fathomdb_fts_sanitation', '{\"version\":1,\"phase\":\"cleaning\",\"family\":0,\"started\":true}')",
                [],
            )
            .unwrap();
        }
        let active_err = export_logical_archive_v2(
            &fts_clean_db,
            dir.path().join("fts_clean_out.tar"),
            LogicalExportV2Options::default(),
        )
        .expect_err("active physical_erasure cleaning state must fail closed");
        assert_eq!(active_err.code, LogicalExportV2ErrorCode::PendingErasure);

        let pend_clos_db = dir.path().join("pend_clos.sqlite");
        fs::copy(&db, &pend_clos_db).unwrap();
        {
            let c = Connection::open(&pend_clos_db).unwrap();
            c.execute(
                "INSERT INTO _fathomdb_dependency_closures(\
                    schema_version, closure_operation_id, root_kind, root_value, cause, \
                    effective_at_epoch_s, admitted_write_boundary, admitted_dependency_generation, \
                    closure_sequence, retry_fingerprint, phase, affected_count, \
                    structural_proof_write_boundary, proof_json, scope\
                 ) VALUES(1, '_fdb:c:0000000000000000000000000000000000000000000000000000000000000000', 'source_bucket', 's1', 'source_erased', 1700000000, 1, 1, 1, '0000000000000000000000000000000000000000000000000000000000000000', 'at_rest_pending', 1, 1, '{}', '')",
                [],
            )
            .unwrap();
        }
        let clos_err = export_logical_archive_v2(
            &pend_clos_db,
            dir.path().join("pend_clos_out.tar"),
            LogicalExportV2Options::default(),
        )
        .expect_err("pending_physical_closures must fail closed");
        assert_eq!(clos_err.code, LogicalExportV2ErrorCode::PendingErasure);
    }

    // 12. Bare relative paths ("store.sqlite" / ".") do not panic or treat parent as empty.
    let dot_err = export_logical_archive_v2(&db, ".", LogicalExportV2Options::default())
        .expect_err("'.' as --out must fail closed");
    assert!(matches!(
        dot_err.code,
        LogicalExportV2ErrorCode::TargetExists
            | LogicalExportV2ErrorCode::PathCollision
            | LogicalExportV2ErrorCode::Io
    ));
    let rel_imp_err = import_logical_archive_v2(
        dir.path().join("missing_archive.tar"),
        "store.sqlite",
        LogicalImportV2Options::default(),
    )
    .expect_err("bare relative target with missing archive must return clean error");
    assert!(matches!(
        rel_imp_err.code,
        LogicalExportV2ErrorCode::Io | LogicalExportV2ErrorCode::MalformedArchive
    ));
}

#[cfg(target_os = "linux")]
fn read_vm_hwm_bytes() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let kb: u64 = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
            return kb * 1024;
        }
    }
    0
}

#[cfg(target_os = "linux")]
#[test]
fn streaming_export_import_rss_delta_bounded_under_16_mib() {
    const CHILD_ENV: &str = "FATHOMDB_SLICE30_RSS_CHILD";
    const DB_ENV: &str = "FATHOMDB_SLICE30_RSS_DB";
    const TAR_ENV: &str = "FATHOMDB_SLICE30_RSS_TAR";
    const DST_ENV: &str = "FATHOMDB_SLICE30_RSS_DST";

    if let Ok(mode) = std::env::var(CHILD_ENV) {
        // Warm up one-time debug-binary `.text`/`.rodata` + SQLite/sqlite-vec static init
        // on a tiny 0-row store so `VmHWM` delta measures true data-scaling RSS over the
        // >= 40 MiB store (and still catches O(N) / `LIMIT 256` buffering by >2x).
        {
            let warm_dir = TempDir::new().unwrap();
            let warm_db = warm_dir.path().join("warm.sqlite");
            let warm_tar = warm_dir.path().join("warm.tar");
            let warm_dst = warm_dir.path().join("warm_dst.sqlite");
            let eng = Engine::open_with_choice(&warm_db, EmbedderChoice::None).unwrap().engine;
            eng.close().unwrap();
            export_logical_archive_v2(&warm_db, &warm_tar, LogicalExportV2Options::default())
                .unwrap();
            import_logical_archive_v2(&warm_tar, &warm_dst, LogicalImportV2Options::default())
                .unwrap();
        }
        let base_hwm = read_vm_hwm_bytes();
        match mode.as_str() {
            "export" => {
                let db = PathBuf::from(std::env::var(DB_ENV).unwrap());
                let tar = PathBuf::from(std::env::var(TAR_ENV).unwrap());
                export_logical_archive_v2(&db, &tar, LogicalExportV2Options::default()).unwrap();
            }
            "import" => {
                let tar = PathBuf::from(std::env::var(TAR_ENV).unwrap());
                let dst = PathBuf::from(std::env::var(DST_ENV).unwrap());
                import_logical_archive_v2(&tar, &dst, LogicalImportV2Options::default()).unwrap();
            }
            other => panic!("unknown child mode: {other}"),
        }
        let peak_hwm = read_vm_hwm_bytes();
        let delta = peak_hwm.saturating_sub(base_hwm);
        assert!(
            delta <= 16 * 1024 * 1024,
            "subprocess {mode} VmHWM delta {} bytes ({:.2} MiB) exceeded 16 MiB bound (base={base_hwm}, peak={peak_hwm})",
            delta,
            delta as f64 / (1024.0 * 1024.0)
        );
        return;
    }

    // Parent: seed a >= 40 MiB store with 300 large-body rows (144 KiB each = ~43.2 MiB > 256 rows,
    // which would have blown past 36 MiB under `LIMIT 256` buffering!).
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("large_40mb.sqlite");
    {
        let engine = Engine::open_with_choice(&db, EmbedderChoice::None).unwrap().engine;
        // Build a 144 KiB varied-vocabulary payload (avoiding a pathological 5.5M-position
        // single-term FTS5 posting list while still guaranteeing 256 rows = ~36.8 MiB > 16 MiB).
        let mut block = String::with_capacity(4096);
        for w in 0..256 {
            block.push_str(&format!("term{w:03} "));
        }
        let payload = block.repeat(72); // ~144 KiB per row
        for chunk in 0..30 {
            let mut batch = Vec::with_capacity(10);
            for j in 0..10 {
                let idx = chunk * 10 + j;
                batch.push(PreparedWrite::Node {
                    kind: "note".to_string(),
                    body: format!("doc-{idx}: {payload}"),
                    source_id: SourceId::new(format!("s-{idx}")).unwrap(),
                    logical_id: Some(format!("l-{idx}")),
                    state: InitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: None,
                });
            }
            engine.write(&batch).unwrap();
        }
        engine.close().unwrap();
    }
    let db_len = fs::metadata(&db).unwrap().len();
    assert!(db_len >= 40 * 1024 * 1024, "expected >= 40 MiB DB, got {db_len} bytes");

    let tar = dir.path().join("large_40mb.tar");
    let dst = dir.path().join("large_40mb_imported.sqlite");
    let exe = std::env::current_exe().expect("current_exe");

    for mode in ["export", "import"] {
        let out = Command::new(&exe)
            .args([
                "--exact",
                "streaming_export_import_rss_delta_bounded_under_16_mib",
                "--nocapture",
            ])
            .env(CHILD_ENV, mode)
            .env(DB_ENV, &db)
            .env(TAR_ENV, &tar)
            .env(DST_ENV, &dst)
            .output()
            .expect("spawn RSS measurement subprocess");
        assert!(
            out.status.success(),
            "RSS subprocess {mode} failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
    }
}

proptest! {
    #[test]
    fn prop_manifest_v2_round_trip_and_unknown_field_rejection(
        dep_gen in 0u64..10_000,
        max_closure in 0u64..10_000,
        include_vectors in any::<bool>(),
        include_audit in any::<bool>(),
    ) {
        let manifest = ManifestV2 {
            format: LOGICAL_EXPORT_FORMAT_V2.to_string(),
            source_schema_version: SCHEMA_VERSION,
            fathomdb_version: "0.8.34".to_string(),
            embedder_identity: if include_vectors {
                Some(ManifestEmbedderIdentityV2 {
                    profile: "default".to_string(),
                    name: BGE_NAME.to_string(),
                    revision: BGE_REV.to_string(),
                    dimension: DIM,
                })
            } else {
                None
            },
            vector_dimension: if include_vectors { Some(DIM) } else { None },
            physical_erasure_policy: "autonomous".to_string(),
            dependency_generation: dep_gen,
            max_closure_sequence: max_closure,
            include_vectors,
            include_audit,
            files: vec![ManifestFileEntryV2 {
                path: "canonical_nodes.ndjson".to_string(),
                sha256: "0".repeat(64),
                byte_len: 0,
                row_count: 0,
            }],
        };
        let encoded = serde_json::to_vec(&manifest).unwrap();
        let decoded = decode_manifest_v2(&encoded).expect("valid manifest must decode");
        prop_assert_eq!(decoded, manifest);

        // Inject unknown field -> must fail closed.
        let mut val: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
        val.as_object_mut().unwrap().insert("evil_extra".to_string(), serde_json::json!(true));
        let bad = serde_json::to_vec(&val).unwrap();
        prop_assert!(decode_manifest_v2(&bad).is_err());
    }

    #[test]
    fn prop_ustar_reader_never_panics_on_arbitrary_bytes(bytes in prop::collection::vec(any::<u8>(), 0..2048)) {
        let _ = verify_ustar_archive_bytes(&bytes);
    }

    #[test]
    fn prop_ustar_truncation_and_single_bit_flip_always_rejected(
        flip_idx in 0usize..65536,
        trunc_ratio in 1usize..99,
    ) {
        static SAMPLE_TAR: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        let raw = SAMPLE_TAR.get_or_init(|| {
            let dir = TempDir::new().unwrap();
            let db = dir.path().join("p.sqlite");
            {
                let eng = Engine::open_with_choice(&db, EmbedderChoice::None).unwrap().engine;
                eng.close().unwrap();
            }
            let tar = dir.path().join("p.tar");
            export_logical_archive_v2(&db, &tar, LogicalExportV2Options::default()).unwrap();
            fs::read(&tar).unwrap()
        });
        prop_assert!(verify_ustar_archive_bytes(raw).is_ok());

        // Truncation must fail closed.
        let cut = (raw.len() * trunc_ratio) / 100;
        if cut < raw.len() {
            prop_assert!(verify_ustar_archive_bytes(&raw[..cut]).is_err());
        }

        // Single-bit flip in USTAR header (0..512) or any member/header/padding/EOF after manifest.json.
        let manifest_end = {
            let sz_str = std::str::from_utf8(&raw[124..135]).unwrap().trim();
            let sz = usize::from_str_radix(sz_str, 8).unwrap();
            512 + sz.div_ceil(512) * 512
        };
        let protected_len = 512 + (raw.len() - manifest_end);
        let slot = flip_idx % protected_len;
        let idx = if slot < 512 { slot } else { manifest_end + (slot - 512) };
        let mut flipped = raw.clone();
        flipped[idx] ^= 0x01;
        prop_assert!(verify_ustar_archive_bytes(&flipped).is_err());
    }
}
