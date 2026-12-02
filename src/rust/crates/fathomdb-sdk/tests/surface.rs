//! Slice 132 AC27-132B/C — the `fathomdb_sdk` public surface, pinned by type.
//!
//! Every governed operation is bound to an explicit function-pointer type, so a
//! missing operation, a changed argument, or a changed return type fails to
//! compile. Signatures follow `dev/interfaces/rust-sdk.md`. This consumer
//! depends on `fathomdb_sdk` alone; it never names `fathomdb_engine`.

// Spelling each signature out in full is the purpose of this file.
#![allow(clippy::type_complexity)]

use std::sync::Arc;

use fathomdb_sdk::{
    admin, context_item_from_hit, decode_round_body, embed_batch_cls, encode_round_body, graph,
    pack_context, read, rerank, ActuationBatchV1, ActuationReceiptV1, BackupReport,
    BoundaryCrossing, ClosureLookupV1, ClosureStatusV1, CompactReport, ConsolidateAxis,
    ConsolidateReceipt, ContextHitOptions, ContextItem, ContextPack, ContextPart, ContextPolicy,
    CounterSnapshot, CudaAllocatorPath, CudaAllocatorReason, CudaAllocatorReport, CudaDeviceInfo,
    DependencyDerivedLookupV1, DependencyListV1, DependencySourceLookupV1,
    DependencyTraceRequestV1, DependencyTraceResultV1, DeviceResolution, EmbedderEvent,
    EmbedderIdentity, EmbeddingReadiness, EndpointValidationMode, Engine, EngineConfig,
    EngineError, EngineOpenError, EraseReport, Error, ErrorKind, EvidenceResolveManyItemV1,
    EvidenceResolveManyRequestV1, EvidenceResolveRequestV1, EvidenceSearchRequestV1,
    EvidenceSearchResultV1, ExtractDocument, Filter, FilterTerm, FrozenReadContextV1,
    FrozenSearchOptions, GpuAllocationMeasurement, GpuAllocationWitness, GraphArmOptions,
    GraphArmSeedSource, GraphEvidenceResolveRequestV1, GraphExpandRequestV1, GraphExpandResultV1,
    GraphReadContextV1, GraphSeedMode, GraphSeedV1, Hint, HintAction, HintArm, HintCause, HintMode,
    HintReason, IdSpace, IdSpaceKind, IngestWithExtractorReceipt, LatestStateActuationV1,
    LifecycleState, ListOptions, MigrationStepReport, ModuleLoadInit,
    MutationProjectionStatusRequestV1, MutationProjectionStatusV1, NeighborsOptions, NodeRecord,
    OpStoreRow, OpenOptions, OpenReport, OperationalCollectionInfo, OperationalStateRecordV1,
    PageRequestV1, PageV1, Predicate, PreparedWrite, ProjectedTextSearchOptions, ProjectionDelta,
    ProjectionGenerationStatusV1, ProjectionRuntimeStatus, ProjectionSpec, ProjectionTarget,
    PropertyComparisonOp, PropertyEntityClass, PropertyMap, PropertyPredicate, PropertyValue,
    ReadContextV1, ReadView, ReleaseThreshold, RerankOptions, RerankPassage, RerankResult,
    RerankerDeviceResolution, ResolvedEvidenceV1, ResolvedGraphEvidenceV1, Result,
    RuntimeConfiguration, RuntimeConfigurationError, RuntimeSqliteMode, ScopePolicy,
    ScopePolicyError, SearchExpandOptions, SearchExpandResult, SearchFilter, SearchFilterArg,
    SearchHit, SearchOptions, SearchResult, SourceDependencyRegistrationV1, SourceDependencyV1,
    SourceId, Subscriber, SubscriberEvent, TextSearchOptions, TraversalDirection,
    VisibilityStateV1, WriteOptions, WriteReceipt, EVIDENCE_RESOLVE_MANY_MAX, MAX_READ_SCOPES,
    MAX_SCOPE_TOKEN_BYTES,
};

#[test]
fn engine_root_and_lifecycle_signatures() {
    let _: fn(std::path::PathBuf, OpenOptions) -> Result<Engine> =
        Engine::open::<std::path::PathBuf>;
    let _: fn(&Engine) -> &OpenReport = Engine::open_report;
    let _: fn(&Engine) -> &EngineConfig = Engine::config;
    let _: fn(&Engine) -> Result<()> = Engine::close;
    let _: fn(&Engine, u64) -> Result<()> = Engine::drain;
}

#[test]
fn engine_write_and_lifecycle_command_signatures() {
    let _: fn(&Engine, &[PreparedWrite]) -> Result<WriteReceipt> = Engine::write;
    let _: fn(&Engine, &[PreparedWrite], &WriteOptions) -> Result<WriteReceipt> =
        Engine::write_with_options;
    let _: fn(&Engine, ActuationBatchV1) -> Result<ActuationReceiptV1> = Engine::actuate;
    let _: fn(&Engine, SourceDependencyRegistrationV1) -> Result<SourceDependencyV1> =
        Engine::register_source_dependency;
    let _: fn(&Engine, DependencySourceLookupV1) -> Result<DependencyListV1> =
        Engine::dependencies_for_source;
    let _: fn(&Engine, DependencyDerivedLookupV1) -> Result<Option<SourceDependencyV1>> =
        Engine::dependency_for_derived;
    let _: fn(&Engine, ClosureLookupV1) -> Result<Option<ClosureStatusV1>> =
        Engine::read_dependency_closure;
    let _: fn(&Engine, DependencyTraceRequestV1) -> Result<DependencyTraceResultV1> =
        Engine::trace_dependency;
    let _: fn(&Engine, &str, LifecycleState, Option<&str>) -> Result<()> = Engine::transition;
    let _: fn(&Engine, &str) -> Result<()> = Engine::purge;
    let _: fn(&Engine, &str) -> Result<EraseReport> = Engine::erase_source;
    let _: fn(&Engine, &[ProjectionSpec], &[ProjectionTarget]) -> Result<ProjectionDelta> =
        Engine::configure_projections;
    let _: fn(&Engine, &[&str], &[ExtractDocument]) -> Result<IngestWithExtractorReceipt> =
        Engine::ingest_with_extractor;
    let _: fn(&Engine, &[&str], &[ConsolidateAxis]) -> Result<ConsolidateReceipt> =
        Engine::consolidate_with_provider;
    let _: fn(&Engine, &str) -> Result<Vec<f32>> = Engine::embed;
    let _: fn(&Engine, std::path::PathBuf) -> Result<BackupReport> =
        Engine::backup::<std::path::PathBuf>;
    let _: fn(&Engine, u32) -> Result<CompactReport> = Engine::compact;
}

#[test]
fn engine_search_signatures() {
    let _: fn(&Engine, &str, SearchOptions) -> Result<SearchResult> = Engine::search;
    let _: fn(&Engine, &str, TextSearchOptions) -> Result<SearchResult> = Engine::search_text_only;
    let _: fn(&Engine, &str, &str, ProjectedTextSearchOptions) -> Result<SearchResult> =
        Engine::search_projected_text;
    let _: fn(&Engine, &ReadContextV1) -> Result<FrozenReadContextV1> = Engine::freeze_read_context;
    let _: fn(&Engine, &str, &FrozenReadContextV1, FrozenSearchOptions) -> Result<SearchResult> =
        Engine::search_frozen;
    let _: fn(
        &Engine,
        &str,
        &FrozenReadContextV1,
        u32,
        SearchExpandOptions,
    ) -> Result<SearchExpandResult> = Engine::search_expand_frozen;
    let _: fn(&Engine, &EvidenceSearchRequestV1) -> Result<EvidenceSearchResultV1> =
        Engine::search_with_evidence;
    let _: fn(&Engine, &EvidenceResolveRequestV1) -> Result<ResolvedEvidenceV1> =
        Engine::resolve_evidence;
    let _: fn(&Engine, &EvidenceResolveManyRequestV1) -> Result<Vec<EvidenceResolveManyItemV1>> =
        Engine::resolve_evidence_many;
    let _: fn(&Engine, &GraphEvidenceResolveRequestV1) -> Result<ResolvedGraphEvidenceV1> =
        Engine::resolve_graph_evidence;
}

#[test]
fn engine_instrumentation_signatures() {
    let _: fn(&Engine, &str) -> Result<()> = Engine::enable_telemetry;
    let _: fn(&Engine) -> Option<String> = Engine::last_telemetry_query_id;
    let _: fn(&Engine, &str, &[u64], &[u64], &str) -> Result<()> = Engine::record_feedback;
    let _: fn(&Engine) -> CounterSnapshot = Engine::counters;
    let _: fn(&Engine, bool) -> Result<()> = Engine::set_profiling;
    let _: fn(&Engine, u64) -> Result<()> = Engine::set_slow_threshold_ms;
    let _: fn(&Engine, Arc<dyn Subscriber>) -> Result<()> = Engine::attach_subscriber;
}

#[test]
fn read_namespace_signatures() {
    let _: fn(&Engine, &str, Option<&ReadView>) -> Result<Option<NodeRecord>> = read::get;
    let _: fn(&Engine, &[String], Option<&ReadView>) -> Result<Vec<Option<NodeRecord>>> =
        read::get_many;
    let _: fn(&Engine, &str, Option<i64>, usize) -> Result<Vec<OpStoreRow>> = read::collection;
    let _: fn(&Engine, &str, Option<i64>, usize) -> Result<Vec<OpStoreRow>> = read::mutations;
    let _: fn(&Engine, &str, ListOptions) -> Result<Vec<NodeRecord>> = read::list;
    let _: fn(&Engine, &str, &FrozenReadContextV1, &PageRequestV1) -> Result<PageV1<NodeRecord>> =
        read::canonical_page;
    let _: fn(
        &Engine,
        &str,
        &str,
        Option<&FrozenReadContextV1>,
    ) -> Result<Option<OperationalStateRecordV1>> = read::operational_state;
    let _: fn(
        &Engine,
        &str,
        &FrozenReadContextV1,
        &PageRequestV1,
    ) -> Result<PageV1<OperationalStateRecordV1>> = read::operational_state_page;
    let _: fn(&Engine, i64, Option<&ReadView>) -> Result<Vec<BoundaryCrossing>> =
        read::crossed_boundary_since;
    let _: fn(&Engine) -> Result<Vec<ProjectionSpec>> = read::projections;
    let _: fn(&Engine) -> Result<ProjectionRuntimeStatus> = read::projection_status;
    let _: fn(&Engine) -> Result<ProjectionGenerationStatusV1> = read::projection_generation_status;
    let _: fn(&Engine, MutationProjectionStatusRequestV1) -> Result<MutationProjectionStatusV1> =
        read::mutation_projection_status;
    let _: fn(&Engine) -> Result<EmbeddingReadiness> = read::embedding_readiness;
    let _: fn(&Engine) -> Result<Vec<OperationalCollectionInfo>> = read::operational_collections;
    let _: fn(&Engine, &str) -> Result<Option<OperationalCollectionInfo>> =
        read::operational_collection;
    let _: fn(&Engine) -> Result<VisibilityStateV1> = read::visibility_state;
}

#[test]
fn graph_admin_and_standalone_signatures() {
    let _: fn(&Engine, &GraphExpandRequestV1) -> Result<GraphExpandResultV1> = graph::expand;
    let _: fn(&Engine, &str, u32, NeighborsOptions) -> Result<Vec<NodeRecord>> = graph::neighbors;
    let _: fn(
        &Engine,
        &str,
        u32,
        Option<SearchFilter>,
        SearchExpandOptions,
    ) -> Result<SearchExpandResult> = graph::search_expand;
    let _: fn(&Engine, &str, &str) -> Result<WriteReceipt> = admin::configure;
    let _: fn(RuntimeSqliteMode) -> Result<RuntimeConfiguration> = admin::configure_runtime;
    let _: fn(&str, &[RerankPassage], usize, RerankOptions) -> Result<Vec<RerankResult>> = rerank;
    let _: fn(&[&str]) -> Result<Vec<Vec<f32>>> = embed_batch_cls;
}

/// Defaults equal the Python/TypeScript documented defaults.
#[test]
fn option_defaults_match_python_and_typescript() {
    let search = SearchOptions::default();
    assert_eq!(search.filter, None);
    assert_eq!(search.rerank_depth, 0);
    assert!(!search.use_graph_arm);
    assert_eq!(search.alpha, None);
    assert_eq!(search.pool_n, None);
    assert!(!search.explain);
    assert_eq!(search.view, ReadView::default());
    assert_eq!(search.limit, 10);
    assert_eq!(search.graph_seed, GraphSeedMode::GraphFts);
    assert_eq!(search.graph_seed_k, 10);
    assert!(search.graph_edge_kinds.is_empty());
    assert!(search.graph_edge_predicates.is_empty());
    assert!(!search.hints);

    let text = TextSearchOptions::default();
    assert_eq!((text.view, text.limit), (ReadView::default(), 10));

    let projected = ProjectedTextSearchOptions::default();
    assert_eq!(projected.filter, None);
    assert_eq!(projected.limit, 10);

    let frozen = FrozenSearchOptions::default();
    assert_eq!(frozen.rerank_depth, 0);
    assert!(!frozen.use_graph_arm);
    assert_eq!(frozen.alpha, None);
    assert_eq!(frozen.pool_n, None);
    assert!(!frozen.explain);
    assert_eq!(frozen.limit, 10);
    assert_eq!(frozen.graph_seed, GraphSeedMode::GraphFts);
    assert_eq!(frozen.graph_seed_k, 10);
    assert!(frozen.graph_edge_kinds.is_empty());
    assert!(frozen.graph_edge_predicates.is_empty());
    assert!(!frozen.hints);

    assert_eq!(SearchExpandOptions::default().search_limit, 10);

    let list = ListOptions::default();
    assert!(list.predicates.is_empty());
    assert_eq!(list.filter, None);
    assert_eq!(list.limit, 100);
    assert_eq!(list.view, None);

    let neighbors = NeighborsOptions::default();
    assert_eq!(neighbors.direction, TraversalDirection::Both);
    assert_eq!(neighbors.view, None);

    let rerank = RerankOptions::default();
    assert_eq!((rerank.alpha, rerank.pool_n), (None, None));

    let open = OpenOptions::default();
    assert_eq!(open.config, EngineConfig::default());
    assert!(!open.use_default_embedder);
    assert!(open.create_if_missing);
}

#[test]
fn search_filter_arg_accepts_both_filter_forms() {
    let search: SearchFilterArg = SearchFilter::default().into();
    assert!(matches!(search, SearchFilterArg::Search(_)));
    let unified: SearchFilterArg = Filter::default().into();
    assert!(matches!(unified, SearchFilterArg::Unified(_)));
}

/// The shared Python/TypeScript error classes, minus the `Error` suffix, plus
/// the base. Python: `fathomdb.errors`; TypeScript: `src/ts/src/errors.ts`.
const SHARED_ERROR_CLASSES: [&str; 49] = [
    "EngineError",
    "RuntimeConfigurationError",
    "StorageError",
    "ProjectionError",
    "ProjectionGenerationError",
    "VectorError",
    "KindNotVectorIndexedError",
    "EmbedderError",
    "EmbedDevicePolicyError",
    "RerankerDevicePolicyError",
    "EmbedderNotConfiguredError",
    "EmbedderRequiredError",
    "SchedulerError",
    "OpStoreError",
    "WriteValidationError",
    "SchemaValidationError",
    "ProvenanceError",
    "DependencyError",
    "DependencyClosureError",
    "ActuationError",
    "OverloadedError",
    "ClosingError",
    "DatabaseLockedError",
    "DatabaseNotFoundError",
    "CorruptionError",
    "IncompatibleSchemaVersionError",
    "MigrationError",
    "EmbedderIdentityMismatchError",
    "EmbedderDimensionMismatchError",
    "ExtractorError",
    "ConsolidatorError",
    "InvalidFilterError",
    "FrozenReadError",
    "EvidenceError",
    "PageError",
    "DependencyTraceError",
    "GraphExpansionError",
    "VectorEquivalenceMismatchError",
    "VectorVerificationError",
    "InvalidArgumentError",
    "IllegalTransitionError",
    "NotLifecycleAddressableError",
    "ErasureIncompleteError",
    "MaintenanceError",
    "ProjectionDestructiveError",
    "CudaPoolExhaustedError",
    "CudaContextLostError",
    "CudaPrivateBuildRefusedError",
    "ScopeViolationError",
];

#[test]
fn error_kinds_equal_shared_error_classes() {
    let names: Vec<&str> = ErrorKind::ALL.iter().map(|kind| kind.name()).collect();
    assert_eq!(names, SHARED_ERROR_CLASSES);
}

#[test]
fn error_kind_hierarchy_matches_python_and_typescript() {
    for kind in ErrorKind::ALL {
        let expected = match kind {
            ErrorKind::EmbedDevicePolicy
            | ErrorKind::RerankerDevicePolicy
            | ErrorKind::EmbedderNotConfigured
            | ErrorKind::EmbedderRequired
            | ErrorKind::CudaPoolExhausted
            | ErrorKind::CudaContextLost
            | ErrorKind::CudaPrivateBuildRefused => Some(ErrorKind::Embedder),
            ErrorKind::KindNotVectorIndexed => Some(ErrorKind::Vector),
            _ => None,
        };
        assert_eq!(kind.parent(), expected, "{kind:?}");
    }
}

/// Typed payload carriers stay reachable for callers that inspect them.
#[test]
fn error_wraps_typed_core_payloads() {
    let error: Error = EngineError::Closing.into();
    assert_eq!(error.kind(), ErrorKind::Closing);
    let error: Error = EngineOpenError::DatabaseLocked { holder_pid: Some(7) }.into();
    assert_eq!(error.kind(), ErrorKind::DatabaseLocked);
    let error: Error =
        EngineOpenError::DatabaseNotFound { path: std::path::PathBuf::from("missing.sqlite") }
            .into();
    assert_eq!(error.kind(), ErrorKind::DatabaseNotFound);
    let error: Error = RuntimeConfigurationError::TooLate.into();
    assert_eq!(error.kind(), ErrorKind::RuntimeConfiguration);
    let _: &dyn std::error::Error = &error;
}

/// Shared DTO names a consumer must be able to name without the engine crate.
#[test]
fn shared_types_are_nameable() {
    fn named<T: ?Sized>() {}
    named::<LatestStateActuationV1>();
    named::<VisibilityStateV1>();
    named::<SearchHit>();
    named::<IdSpace>();
    named::<IdSpaceKind>();
    named::<FilterTerm>();
    named::<Predicate>();
    named::<SourceId>();
    named::<SubscriberEvent>();
    named::<MigrationStepReport>();
    named::<EmbedderIdentity>();
    named::<EmbedderEvent>();
    named::<DeviceResolution>();
    named::<RerankerDeviceResolution>();
    named::<GpuAllocationWitness>();
    named::<GpuAllocationMeasurement>();
    named::<CudaDeviceInfo>();
    named::<CudaAllocatorReport>();
    named::<CudaAllocatorPath>();
    named::<CudaAllocatorReason>();
    named::<ReleaseThreshold>();
    named::<ModuleLoadInit>();
    named::<PropertyValue>();
    named::<PropertyMap>();
    named::<PropertyEntityClass>();
    named::<PropertyComparisonOp>();
    named::<PropertyPredicate>();
    named::<OperationalCollectionInfo>();
    named::<GraphSeedMode>();
    named::<GraphArmSeedSource>();
    named::<GraphArmOptions>();
    named::<EvidenceResolveManyRequestV1>();
    named::<EvidenceResolveManyItemV1>();
    named::<Hint>();
    named::<HintAction>();
    named::<HintReason>();
    named::<HintMode>();
    named::<HintArm>();
    named::<HintCause>();
    assert_eq!(EVIDENCE_RESOLVE_MANY_MAX, 50);
    let _: fn(&OpenReport) -> (bool, bool, bool) =
        |r| (r.reranker_compiled, r.cuda_compiled, r.rerank_available);
    let _: fn(EvidenceSearchRequestV1, bool) -> EvidenceSearchRequestV1 =
        EvidenceSearchRequestV1::with_hints;
}

/// 0.8.31 Slice 30 (`STRICT-GRAPH`) — `GraphExpandRequestV1::new`,
/// `EvidenceSearchRequestV1::new`, and additive graph-seeding types/builders.
#[test]
fn slice30_graph_predicates_and_seeding_surface() {
    let _: fn(
        GraphSeedV1,
        TraversalDirection,
        GraphReadContextV1,
        u32,
        u32,
        u64,
    ) -> GraphExpandRequestV1 = GraphExpandRequestV1::new;
    let _: fn(String, FrozenReadContextV1) -> EvidenceSearchRequestV1 =
        EvidenceSearchRequestV1::new;
    let modes = [GraphSeedMode::GraphFts, GraphSeedMode::FusedTopK, GraphSeedMode::Both];
    assert_eq!(modes.map(GraphSeedMode::as_str), ["graph_fts", "fused_top_k", "both"]);
    let sources =
        [GraphArmSeedSource::FusedTopK, GraphArmSeedSource::EdgeFts, GraphArmSeedSource::EntityFts];
    assert_eq!(sources.map(GraphArmSeedSource::as_str), ["fused_top_k", "edge_fts", "entity_fts"]);
    let req = GraphExpandRequestV1::new(
        GraphSeedV1::Explicit { schema_version: 1, logical_ids: vec![IdSpace::logical("seed:1")] },
        TraversalDirection::Outgoing,
        GraphReadContextV1::Current {
            schema_version: 1,
            context: ReadContextV1 {
                schema_version: 1,
                view: ReadView::default(),
                eligibility: SearchFilter::default(),
            },
        },
        2,
        10,
        100,
    )
    .with_edge_kinds(vec!["rel".to_string()])
    .with_target_kinds(vec!["entity".to_string()])
    .with_edge_predicates(vec![PropertyPredicate {
        key: "weight".to_string(),
        op: PropertyComparisonOp::Gte,
        value: PropertyValue::Int(5),
    }])
    .with_target_predicates(vec![PropertyPredicate {
        key: "active".to_string(),
        op: PropertyComparisonOp::Eq,
        value: PropertyValue::Bool(true),
    }])
    .with_explanation(true)
    .with_evidence(false);
    assert_eq!(req.edge_predicates.len(), 1);
    assert_eq!(req.target_predicates.len(), 1);
    assert_eq!(req.as_of_write_cursor, None);
    assert_eq!(req.as_of_epoch_ms, None);
}

/// 0.8.31 Slice 40 (`HISTORY-GRAPH`) — `GraphExpandRequestV1` bitemporal
/// `as_of_write_cursor` / `as_of_epoch_ms` fields and fluent builders.
#[test]
fn slice40_historical_graph_surface() {
    let _: fn(GraphExpandRequestV1, u64) -> GraphExpandRequestV1 =
        GraphExpandRequestV1::with_as_of_write_cursor;
    let _: fn(GraphExpandRequestV1, i64) -> GraphExpandRequestV1 =
        GraphExpandRequestV1::with_as_of_epoch_ms;
    let base = || {
        GraphExpandRequestV1::new(
            GraphSeedV1::Explicit {
                schema_version: 1,
                logical_ids: vec![IdSpace::logical("seed:1")],
            },
            TraversalDirection::Outgoing,
            GraphReadContextV1::Current {
                schema_version: 1,
                context: ReadContextV1 {
                    schema_version: 1,
                    view: ReadView::default(),
                    eligibility: SearchFilter::default(),
                },
            },
            2,
            10,
            100,
        )
    };
    let by_cursor = base().with_as_of_write_cursor(42);
    assert_eq!(by_cursor.as_of_write_cursor, Some(42));
    assert_eq!(by_cursor.as_of_epoch_ms, None);
    let by_epoch = base().with_as_of_epoch_ms(1_700_000_000_000);
    assert_eq!(by_epoch.as_of_write_cursor, None);
    assert_eq!(by_epoch.as_of_epoch_ms, Some(1_700_000_000_000));
}

/// 0.8.28 Slice 30 (AC30-06) — the allocator report on an open report's CUDA
/// facts is readable through the SDK alone.
#[test]
fn cuda_allocator_report_is_readable_through_the_sdk() {
    let info = CudaDeviceInfo::new(0, None, None, None, None, None).with_cuda_allocator(Some(
        CudaAllocatorReport::new(
            Some(CudaAllocatorPath::Private),
            CudaAllocatorReason::PrivatePool,
            Some(1 << 31),
            Some(ReleaseThreshold::Zero),
            ModuleLoadInit::Ran,
            Some(fathomdb_sdk::CudaPoolMode::On),
            Some(fathomdb_sdk::PoolSettingSource::Sdk),
            Some(fathomdb_sdk::PoolSettingSource::Default),
            Some(fathomdb_sdk::PoolSettingSource::Env),
        ),
    ));
    let report = info.cuda_allocator.expect("report");
    assert_eq!(report.path.map(CudaAllocatorPath::as_str), Some("private"));
    assert_eq!(report.reason.as_str(), "private_pool");
    assert_eq!(report.release_threshold.map(ReleaseThreshold::as_str), Some("0"));
    assert_eq!(report.module_load_init.as_str(), "ran");
    assert_eq!(report.pool_mode.map(fathomdb_sdk::CudaPoolMode::as_str), Some("on"));
    assert_eq!(report.pool_mode_source.map(fathomdb_sdk::PoolSettingSource::as_str), Some("sdk"));
}

/// 0.8.28 Slice 31 (D-18) — the loaded-library report and the refusal
/// record are readable through the SDK alone.
#[test]
fn cuda_library_report_is_readable_through_the_sdk() {
    use fathomdb_sdk::{CudaLibraryRefusal, CudaLibraryRefusalReason, CudaLibraryReport};
    let info = CudaDeviceInfo::new(0, None, None, None, None, None).with_cuda_libraries(vec![
        CudaLibraryReport::new(
            "cublas",
            "libcublas.so.12",
            Some("/opt/cuda/libcublas.so.12.6.1.4".to_owned()),
            Some("12.6.1".to_owned()),
            12,
        ),
    ]);
    assert_eq!(info.cuda_libraries[0].library, "cublas");
    assert_eq!(info.cuda_libraries[0].built_major, 12);
    let refusal = CudaLibraryRefusal::new(
        "curand",
        CudaLibraryRefusalReason::Missing,
        None,
        None,
        10,
        Vec::new(),
        Vec::new(),
    );
    assert_eq!(refusal.kind(), "cuda_library_unavailable");
    assert_eq!(refusal.reason.as_str(), "missing");
}

/// 0.8.28 Slice 41: the context-pack package operations.
#[test]
fn context_pack_signatures() {
    let _: fn(&[ContextItem], &ContextPolicy, &[ContextItem]) -> Result<ContextPack> = pack_context;
    let _: fn(&[ContextPart]) -> Result<String> = encode_round_body;
    let _: fn(&str) -> Result<Vec<ContextPart>> = decode_round_body;
    let _: fn(&SearchHit, ContextHitOptions) -> Result<ContextItem> = context_item_from_hit;
}

/// EP-17: the pure snippet selector and its types (match-centred-snippets.md
/// § 7.2) resolve through the SDK.
#[test]
fn snippet_selector_signatures() {
    use fathomdb_sdk::{snippet_for, SnippetAnchor, SnippetOptions, SnippetV1};
    let _: fn(&str, &[(u32, u32)], &SnippetOptions) -> SnippetV1 = snippet_for;
    let s = snippet_for("pear", &[(0, 4)], &SnippetOptions::default());
    assert_eq!((s.text.as_str(), s.anchor), ("pear", SnippetAnchor::Whole));
}

#[test]
fn scope_policy_and_search_expand_view_surface() {
    let _: fn(OpenOptions, ScopePolicy) -> OpenOptions = OpenOptions::with_scope_policy;
    let _: fn(SearchExpandOptions, ReadView) -> SearchExpandOptions =
        SearchExpandOptions::with_view;
    assert_eq!(MAX_READ_SCOPES, 32);
    assert_eq!(MAX_SCOPE_TOKEN_BYTES, 128);
    assert!(ScopePolicy::default().is_unscoped());
    let single = ScopePolicy::single("agent-a");
    assert_eq!(single.read_scopes(), &["agent-a"]);
    assert_eq!(single.write_scope(), Some("agent-a"));
    let open_opts = OpenOptions::default().with_scope_policy(single.clone());
    assert_eq!(open_opts.config.scope_policy, single);
    let view = ReadView { include_inactive: true, ..ReadView::default() };
    let expand_opts = SearchExpandOptions::default().with_view(view);
    assert_eq!(expand_opts.view, Some(view));
    let _: ScopePolicyError = ScopePolicyError::EmptyReadScopes;
    let err: Error = EngineError::ScopeViolation { detail: "denied".into() }.into();
    assert_eq!(err.kind(), ErrorKind::ScopeViolation);
}

#[test]
fn write_options_and_endpoint_validation_mode_surface() {
    assert_eq!(EndpointValidationMode::default(), EndpointValidationMode::Strict);
    assert_eq!(WriteOptions::default(), WriteOptions::strict());
    assert_eq!(WriteOptions::default().endpoint_validation, EndpointValidationMode::Strict);
    let bulk = WriteOptions::bulk_non_strict();
    assert_eq!(bulk.endpoint_validation, EndpointValidationMode::BulkNonStrict);
    assert_eq!(
        WriteOptions::default().with_endpoint_validation(EndpointValidationMode::BulkNonStrict),
        bulk
    );
    assert_eq!(
        bulk.with_endpoint_validation(EndpointValidationMode::Strict),
        WriteOptions::strict()
    );
}

#[test]
fn per_hit_explain_vector_cosine_surface() {
    let field_accessor: fn(&fathomdb_sdk::PerHitExplain) -> Option<f64> = |p| p.vector_cosine;
    let _ = field_accessor;
}

#[test]
fn sync_mode_and_open_options_surface() {
    use fathomdb_sdk::SyncMode;
    let _: fn(OpenOptions, SyncMode) -> OpenOptions = OpenOptions::with_sync_mode;
    let _: fn(EngineConfig, SyncMode) -> EngineConfig = EngineConfig::with_sync_mode;
    assert_eq!(SyncMode::default(), SyncMode::Normal);
    assert_eq!(SyncMode::Normal.as_pragma(), "NORMAL");
    assert_eq!(SyncMode::Full.as_pragma(), "FULL");
    assert_eq!(SyncMode::Normal.as_str(), "normal");
    assert_eq!(SyncMode::Full.as_str(), "full");
    let opts = OpenOptions::default().with_sync_mode(SyncMode::Full);
    assert_eq!(opts.config.sync_mode, Some(SyncMode::Full));
}

#[test]
fn backup_path_guard_rejects_nul_with_write_validation() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("backup_guard.sqlite");
    let engine = Engine::open(&db, OpenOptions::default()).unwrap();

    let err = engine.backup("bad\0out.sqlite").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::WriteValidation);

    let err = engine.backup("").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Storage);

    engine.close().unwrap();
}
