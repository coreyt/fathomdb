//! **FathomDB engine** — the runtime core: storage, projections, ingest and
//! query.
//!
//! ⚠ **Most consumers should depend on the [`fathomdb`] facade crate instead.**
//! `fathomdb` re-exports exactly the governed application surface and gates the
//! operator/recovery seam behind a cargo feature; this crate is the
//! implementation and exposes internals the facade deliberately withholds.
//! Depend on it directly only if you are building FathomDB tooling.
//!
//! [`fathomdb`]: https://docs.rs/fathomdb
//!
//! # What it does
//!
//! One `Engine` owns an embedded SQLite database (FTS5 + `sqlite-vec`), the
//! single writer thread, a thread-affine reader pool serving DEFERRED-tx
//! snapshots, the background projection scheduler, and — optionally — an
//! in-process embedder. There is no server and no sidecar.
//!
//! - **Hybrid retrieval.** A vector branch and an FTS5 branch, fused by
//!   Reciprocal Rank Fusion on ordinal *rank* (never on raw, non-comparable
//!   scores), with an optional cross-encoder rerank and an optional
//!   graph-BFS third arm over temporal fact edges.
//! - **Canonical rows + projections.** Writes land as durable canonical rows;
//!   FTS, vector and attribute indexes are engine-maintained projections
//!   rebuildable from them.
//! - **Record lifecycle.** Transaction-time supersession keyed on `logical_id`,
//!   an existence axis (`transition` / `purge`), and world-time validity
//!   windows on nodes plus `t_valid` / `t_invalid` on edges.
//! - **Deletion on request.** `Engine::erase_source` erases every row carrying a
//!   provenance id — including anonymous rows `Engine::purge` cannot reach —
//!   and finishes the erasure at rest.
//!
//! # Provenance is mandatory
//!
//! `PreparedWrite::Node` and `PreparedWrite::Edge` carry `source_id: SourceId`,
//! a newtype rather than an `Option<String>`. `Engine::erase_source` addresses
//! rows **by** `source_id`, so a row written without one could never be erased;
//! `SourceId::new` is the only public constructor and makes that state
//! inexpressible.
//!
//! # Stability
//!
//! Pre-1.0, so **beta**. `SCHEMA_VERSION` is the on-disk contract; migrations
//! run at open and only there. `PreparedWrite`, `SearchFilter` and
//! `EngineError` are `#[non_exhaustive]` or documented as additive.

mod actuation;
mod connection_runtime;
mod consolidation;
mod context_pack;
#[cfg(feature = "cuda-pool-observer")]
mod cuda_pool_observation;
pub(crate) mod migration_runner;
pub use context_pack::{
    decode_round_body, decode_round_body_json, encode_round_body, encode_round_body_json,
    pack_context, pack_context_json, ContextItem, ContextOrder, ContextPack, ContextPackEntry,
    ContextPackError, ContextPart, ContextPartEntry, ContextPolicy, ContextSource, ContextTier,
    DEFAULT_BUDGET_CHARS, DEFAULT_COMPACT_CHARS, DEFAULT_FULL_ITEMS, DEFAULT_ITEM_CHARS,
    ROUND_BODY_MARK, ROUND_BODY_ROLES,
};
#[cfg(feature = "operator")]
mod data_plane_integrity;
#[cfg(feature = "operator")]
mod data_plane_integrity_cursor;
mod day2_ops;
#[cfg(feature = "operator")]
pub use connection_runtime::register_sqlite_vec_extension;
#[cfg(feature = "operator")]
pub use day2_ops::{compact_offline, verify_export_file, VerifyExportError, VerifyExportReport};
pub use day2_ops::{BackupReport, CompactReport};
mod dependency;
mod dependency_closure;
mod dependency_trace;
#[allow(dead_code)]
mod embed_dispatch;
mod embedding;
mod erasure;
mod erasure_maintenance;
mod erasure_queue;
pub use erasure_maintenance::{
    ErasureMaintenance, ErasureServiceState, MaintenanceError, PhysicalErasurePolicy,
};
pub use erasure_queue::{
    CleanupResult, ErasureBlocker, ErasureLogicalState, ErasurePhase, ErasureStatus,
    PhysicalErasureSelector, QueueResult, WithdrawResult,
};
mod errors;
mod evidence;
mod filter;
mod frozen_read;
mod fusion;
mod graph_api;
mod graph_expand;
mod hints;
pub use hints::{
    search_hints, Hint, HintAction, HintArm, HintCause, HintMode, HintReason, SearchFacts,
    HINT_LIMIT_CAP,
};
mod identity;
mod index_projector;
mod ingest;
pub mod lifecycle;
mod maintenance_admission;
mod mean;
mod open;
mod operator;
mod pagination;
mod physical_erasure;
mod physical_maintenance;
mod physical_metrics;
mod physical_reader_admission;
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub use test_hooks::arm_physical_erasure_hook_for_test;
mod projection_commit;
mod projection_generation;
mod projection_rebuild;
pub use projection_rebuild::{RebuildKind, RebuildReport};
mod projection_registry;
pub use projection_registry::{
    DenseReadiness, ProjectionDelta, ProjectionFts, ProjectionRole, ProjectionSpec,
    ProjectionVector,
};
mod stored_coverage;
pub use stored_coverage::{
    StoredHeadCoverageCounts, StoredHeadCoverageFraction, StoredHeadCoverageProfile,
    StoredHeadCoverageUnavailableReason, StoredHeadCoverageV1,
};
mod projection_runtime;
#[cfg(all(feature = "slice30-observer", feature = "test-hooks"))]
#[doc(hidden)]
pub use projection_runtime::Slice30ProjectionSnapshotForTest;
pub use projection_runtime::{
    ProjectionRuntimeStatus, ProjectionRuntimeStatusEntry, ProjectionRuntimeUnavailabilityReason,
    ProjectionStatusDenseReadiness,
};
#[cfg(feature = "test-hooks")]
pub use projection_runtime::{ProjectionScanForTest, ProjectionScanPageForTest};
mod projection_worker;
mod properties;
mod provenance;
mod provider;
mod read;
mod read_api;
mod reader_pool;
mod reader_transaction;
mod record_lifecycle;
mod rerank;
mod runtime_configuration;
mod runtime_lifecycle;
mod scope;
mod search;
#[cfg(any(test, feature = "slice30-observer"))]
mod slice30_observer;
#[cfg(all(feature = "slice30-observer", feature = "test-hooks"))]
#[doc(hidden)]
pub use slice30_observer::Slice30ProjectionObservationGuard;
#[cfg(any(test, feature = "slice30-observer"))]
#[doc(hidden)]
pub use slice30_observer::{
    Slice30ObservationBatch, Slice30ObservationGuard, Slice30ObservationRecord,
};
mod search_api;
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use search_api::slice35_ranked_eligibility_sql_for_test;
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub use search_api::take_slice71_search_statement_trace_for_test;
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use search_api::vector_phase1_sql_for_test;
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub use search_api::{set_slice41_sql_trace_enabled_for_test, take_slice41_sql_trace_for_test};
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use write_commit::canonical_body_hash_calls_for_test;
mod search_types;
mod snippet;
mod snippet_query;
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub use snippet::snippet_for_full_reference_for_test;
pub use snippet::{snippet_for, SnippetAnchor, SnippetOptions, SnippetV1};
mod structural_state;
#[cfg(feature = "tc5-benchmark")]
pub mod tc5_benchmark;
mod telemetry;
pub use telemetry::CounterSnapshot;
mod temporal;
mod test_hooks;
mod vector_equivalence;
mod vector_spans;
mod vector_storage;
mod wal_attribution;
mod wal_runtime;
mod write;
mod write_commit;
mod write_types;
mod write_validation;

pub use actuation::{
    ActuationBatchV1, ActuationError, ActuationErrorReason, ActuationOperationV1,
    ActuationOutcomeV1, ActuationReceiptV1, ActuationRefusalReasonV1, LatestStateActuationV1,
    LifecycleActuationV1,
};
pub use consolidation::{ConsolidateAxis, ConsolidateCandidateEdge, ConsolidateReceipt};
#[cfg(feature = "operator")]
pub use data_plane_integrity::{
    DataPlaneIntegrityBoundaryV1, DataPlaneIntegrityCheckCountV1, DataPlaneIntegrityCheckV1,
    DataPlaneIntegrityErrorReasonV1, DataPlaneIntegrityErrorV1, DataPlaneIntegrityFindingCodeV1,
    DataPlaneIntegrityFindingV1, DataPlaneIntegrityRequestV1, DataPlaneIntegrityResultV1,
    DataPlaneIntegritySeverityV1,
};
pub(crate) use dependency::{
    apply_validated_source_dependency, canonical_dependency_generation, load_dependency_generation,
    reserve_dependency_generation, store_dependency_generation,
    stored_artifact_revision_id_is_valid, stored_source_id_is_valid, validate_dependency_chain,
    validate_source_dependency_registration, DependencyProspectiveState, DependencyValidationMode,
    ValidatedSourceDependencyRegistration,
};
pub use dependency::{
    DependencyDerivedLookupV1, DependencyError, DependencyErrorReason, DependencyListV1,
    DependencySourceLookupV1, SourceDependencyRegistrationV1, SourceDependencyV1,
};
pub use dependency_closure::{
    ClosureCauseV1, ClosureLookupV1, ClosureOperationId, ClosurePhaseV1, ClosureProofV1,
    ClosureRootV1, ClosureStatusV1, DependencyClosureError, DependencyClosureErrorReason,
};
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub use dependency_trace::DependencyTraceMeasurement;
pub use dependency_trace::{
    decode_dependency_trace_result_v1, encode_dependency_trace_result_v1,
    DependencyTraceDirectionV1, DependencyTraceEdgeV1, DependencyTraceErrorReasonV1,
    DependencyTraceErrorV1, DependencyTraceNodeV1, DependencyTraceRequestV1,
    DependencyTraceResultV1, TraceArtifactClassV1, TraceArtifactRoleV1, TraceNodeLifecycleV1,
    TraceReadBoundaryV1,
};
#[cfg(feature = "test-hooks")]
pub use dependency_trace::{
    decode_dependency_trace_root_for_test, encode_dependency_trace_root_for_test,
};
#[cfg(feature = "test-hooks")]
pub use embed_dispatch::d27_observation::D27Observation;
use embed_dispatch::{DispatchError, EmbedDispatcher, EmbedOutput, EmbedReply};
#[cfg(any(test, feature = "test-hooks"))]
use embedding::map_runtime_embedder_error;
pub use embedding::{
    EmbedderRequired, EmbeddingOperation, EmbeddingReadiness, EmbeddingReadinessState,
};
pub use erasure::{ExciseRecordReport, ExciseReport};
pub use errors::{
    CorruptionDetail, CorruptionKind, CorruptionLocator, EngineError, EngineOpenError, OpenStage,
    RecoveryHint, VectorVerificationFailure,
};
pub use evidence::{
    encode_resolved_graph_evidence_v1, EvidenceArmV1, EvidenceArtifactClassV1,
    EvidenceArtifactLifecycleV1, EvidenceContributionV1, EvidenceErrorReasonV1, EvidenceErrorV1,
    EvidenceGraphOriginV1, EvidenceProjectionOriginV1, EvidenceRefV1, EvidenceResolveManyItemV1,
    EvidenceResolveManyRequestV1, EvidenceResolveRequestV1, EvidenceSearchRequestV1,
    EvidenceSearchResultV1, EvidenceSidecarEntryV1, GraphEvidenceArtifactV1, GraphEvidenceRefV1,
    GraphEvidenceResolveRequestV1, GraphEvidenceSidecarEntryV1, GraphEvidenceSidecarV1,
    ResolvedEvidenceV1, ResolvedGraphEvidenceV1, EVIDENCE_RESOLVE_MANY_MAX,
};
/// The GPU memory pool settings of [`EngineConfig`] and their conflict.
pub use fathomdb_embedder::{
    CudaPoolSettingConflict, CudaPoolSettingValue, PoolMode as CudaPoolMode, PoolSettingSource,
    ReleaseThreshold, CUDA_POOL_MAX_SIZE_MIN,
};
pub use fathomdb_query::{
    QueryStopWords, StopWordBase, StopWordRejection, DEFAULT_STOP_WORDS_SHA256,
};
pub(crate) use filter::edge_fts_hit_passes_filter;
pub use filter::{ComparisonOp, Filter, FilterTerm, Predicate, ScalarValue, SearchFilter};
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub use frozen_read::Slice45FrozenStageTiming;
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub use frozen_read::Slice45MintStageTiming;
pub use frozen_read::{FrozenReadContextV1, FrozenReadError, FrozenReadErrorReason, ReadContextV1};
pub use fusion::{
    apply_importance_reweight, apply_recency_reweight, fuse_rrf, fuse_three_arms, FusionHit,
    FusionOwnership, RECENCY_WEIGHT, RRF_K, RRF_WEIGHT_GRAPH, RRF_WEIGHT_TEXT, RRF_WEIGHT_VECTOR,
};
pub use graph_expand::{
    decode_graph_expand_request_v1, decode_graph_expand_result_v1, encode_graph_expand_request_v1,
    encode_graph_expand_result_v1, GraphExpandRequestV1, GraphExpandResultV1,
    GraphExpansionDegradationCodeV1, GraphExpansionErrorReasonV1, GraphExpansionErrorV1,
    GraphExpansionExplanationV1, GraphOriginV1, GraphProjectionOriginV1,
    GraphProjectionReadinessV1, GraphReadContextV1, GraphReadModeV1, GraphSeedSourceV1,
    GraphSeedV1, GraphTargetExplanationV1, GraphTargetV1, ResolvedGraphSeedV1, SearchExpandResult,
    TraversalDirection,
};
#[cfg(feature = "test-hooks")]
pub use graph_expand::{
    graph_expansion_degradation_codes_for_test, GraphExpandMeasurementForTest,
    GraphExpandProjectionStateForTest, GraphExpandRendezvousForTest,
};
pub(crate) use identity::{derive_logical_id, derive_stable_id, valid_caller_identity};
pub use identity::{
    ArtifactRevisionId, CanonicalHash, DependencyId, IdSpace, IdSpaceKind, SourceId,
    SourceRevisionId, SourceVersionId,
};
#[cfg(feature = "operator")]
use index_projector::canonical_node_rows;
use index_projector::{
    index_targets_for_row_kind, project_canonical_edge_row, project_canonical_node_row,
    reproject_search_index_after_tokenizer_upgrade, restore_registered_derived_projections,
    search_index_tokenizer_reproject_complete, SEARCH_INDEX_TOKENIZER_SCHEMA_VERSION,
};
pub use ingest::{ExtractDocument, IngestWithExtractorReceipt};
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use mean::mean_centering_internals_for_test;
use mean::{
    identity_requires_mean_centering, read_pinned_mean_vec, recover_mean_vec_pin,
    run_pin_and_requantize_pass, subtract_mean, MeanAccumulator,
};
pub use mean::{MeanRecomputeReport, MEAN_VEC_PIN_THRESHOLD};
#[cfg(feature = "operator")]
pub use operator::recover_complete_erasures;
#[cfg(all(feature = "operator", any(test, feature = "migration-test-hooks")))]
pub use operator::{
    arm_migrate_37_to_38_before_version_stamp_hook_for_test,
    arm_migrate_38_to_39_before_version_stamp_hook_for_test,
    arm_migrate_before_version_stamp_hook_for_test,
};
#[cfg(feature = "operator")]
pub use operator::{inspect_data_plane_integrity, recover_truncate_wal};
#[cfg(feature = "operator")]
pub use operator::{
    migrate_37_to_38, migrate_38_to_39, migrate_to_current, plan_migration_chain,
    read_migration_history, restore_migration_backup, MigrateError, MigrateErrorCode,
    MigratePlanReport, MigratePlanStep, MigratePreflightReport, MigrateReport, MigrateStepRecord,
    MigrationHistoryRow, RestoreBackupReport,
};
pub use operator::{
    CheckIntegrityOpts, DumpProfileReport, DumpRowCountsReport, DumpSchemaReport, Finding,
    IntegrityReport, OrphanProvenanceReport, OrphanProvenanceSource, SafeExportArtifact,
    SchemaObject, Section, TableRowCount, VerifyEmbedderReport, VerifyEmbedderStatus,
};
#[cfg(feature = "operator")]
pub use operator::{CompleteErasuresReport, PendingErasure};
pub use pagination::{PageCursor, PageError, PageErrorReason, PageRequestV1, PageV1};
#[cfg(any(test, feature = "test-hooks"))]
use projection_commit::terminal_state_for_cursor;
use projection_commit::{
    advance_projection_cursor, commit_projection_outcomes, load_projection_cursor,
    record_projection_terminal, store_projection_cursor, ProjectionTerminalOwnerKind,
};
use projection_generation::derive_dense_readiness;
pub use projection_generation::{
    MutationProjectionStatusRequestV1, MutationProjectionStatusV1, ProjectionGenerationError,
    ProjectionGenerationErrorReason, ProjectionGenerationId, ProjectionGenerationOriginV1,
    ProjectionGenerationStatusV1, ProjectionReadinessV1, ProjectionRuntimeStateV1,
};
use projection_registry::{
    boot_graft_declared_vector_backfill, erase_row_projections, load_projection_registry,
    project_node_attributes, purge_row_projections_for_cursor_in,
    reconcile_inert_vector_enrolments_on_boot, rederive_projections_on_boot,
    reenqueue_stranded_vector_rows, register_vector_kind, truncate_row_projections_in,
    unsupported_vector_kinds, validate_nested_projection_sources_for_body,
    validate_nested_projection_sources_for_write, vector_attr_insert_fragments,
    vector_projection_declared, ProjectionClass, ProjectionPass, StoredProjection,
    ROW_OWNED_PROJECTIONS,
};
#[cfg(feature = "operator")]
use projection_registry::{
    extract_scalar_attribute_with_properties, load_projection_registry_row,
    truncate_all_row_projections,
};
#[cfg(test)]
use projection_runtime::ProjectionRuntimeStartupFaultForTest;
use projection_runtime::{
    ProjectionJob, ProjectionRuntime, ProjectionRuntimeShared, ProjectionRuntimeStartupMessage,
    ProjectionRuntimeStartupReport, ProjectionRuntimeStartupRole,
};
use projection_worker::{
    connection_has_pending_projection_work, database_has_pending_projection_work,
    pending_embedding_work, projection_dispatcher_loop, projection_worker_loop, ProjectionOutcome,
};
pub(crate) mod export_manifest;
#[cfg(any(test, feature = "test-hooks", feature = "operator"))]
pub use export_manifest::{
    audit_schema_38_sqlite_master, audit_schema_39_sqlite_master, classify_schema_38_table,
    classify_schema_39_table, ExportClass,
};
#[cfg(any(test, feature = "test-hooks", feature = "operator", feature = "logical-export-v2"))]
#[cfg_attr(not(any(test, feature = "test-hooks", feature = "operator")), allow(dead_code))]
mod logical_export;
#[cfg(any(test, feature = "test-hooks", feature = "operator"))]
pub use logical_export::{
    decode_logical_export_v1, encode_logical_export_v1, export_logical_archive_v1,
    restore_logical_archive_v1, validate_logical_export_v1, LogicalExportAuditTablesV1,
    LogicalExportAuthorityTablesV1, LogicalExportEmbedderIdentityV1, LogicalExportError,
    LogicalExportErrorCode, LogicalExportOptionsV1, LogicalExportRestoreReportV1, LogicalExportV1,
    LogicalExportVectorRowV1, LogicalExportVectorsV1, LOGICAL_EXPORT_FORMAT_V1,
    LOGICAL_EXPORT_MAX_BYTES, LOGICAL_EXPORT_MAX_VECTOR_DIM,
};
#[cfg(any(test, feature = "test-hooks", feature = "operator", feature = "logical-export-v2"))]
#[cfg_attr(not(any(test, feature = "test-hooks", feature = "operator")), allow(dead_code))]
mod logical_export_v2;
#[cfg(any(test, feature = "test-hooks", feature = "operator", feature = "logical-export-v2"))]
pub use logical_export_v2::{
    decode_manifest_v2, export_logical_archive_v2, verify_ustar_archive_bytes,
    LogicalExportContainerKind, LogicalExportV2Error, LogicalExportV2ErrorCode,
    LogicalExportV2Options, LogicalExportV2Report, ManifestEmbedderIdentityV2, ManifestFileEntryV2,
    ManifestV2, LOGICAL_EXPORT_FORMAT_V2,
};
#[cfg(any(test, feature = "test-hooks", feature = "operator"))]
pub use logical_export_v2::{
    import_logical_archive_v2, ImportAutoVacuum, LogicalImportV2Options, LogicalImportV2Report,
};
pub use properties::{
    OperationalCollectionInfo, ProjectionTarget, PropertyComparisonOp, PropertyEntityClass,
    PropertyMap, PropertyPredicate, PropertyValue,
};
pub(crate) use provenance::ProvenanceRole;
pub use provenance::{
    ProvenanceCompleteness, ProvenanceError, ProvenanceErrorReason, ProvenancedEdgeV1,
    ProvenancedNodeV1, SourceLocator, TraceEvent, TraceReport, WriteProvenanceV1,
};
pub(crate) use provider::{ProviderSession, ProviderTask};
pub use read::{NodeRecord, OpStoreRow, OperationalStateRecordV1, VisibilityStateV1};
#[cfg(any(test, feature = "test-hooks"))]
pub use reader_pool::CacheStatusReply;
pub(crate) use reader_pool::ReaderWorkerPool;
pub use record_lifecycle::{InitialState, LifecycleState};
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use rerank::{install_test_ce_scorer_for_test, TestCeScorerGuard};
#[doc(hidden)]
pub use rerank::{rerank_fused, try_rerank_fused};
pub use rerank::{rerank_passages, RerankPassagesError};
pub use runtime_configuration::{
    configure_runtime, EngineConfig, EngineConfigurationError, RuntimeConfiguration,
    RuntimeConfigurationError, RuntimeSqliteMode, SyncMode,
};
use runtime_configuration::{
    configure_runtime_for_open, effective_runtime_configuration, ResolvedRuntimeConfiguration,
};
pub use scope::{ScopePolicy, ScopePolicyError, MAX_READ_SCOPES, MAX_SCOPE_TOKEN_BYTES};
pub(crate) use search::prepare_search_statement;
#[cfg(test)]
pub(crate) use search::retain_complete_rank_boundary_candidates;
#[cfg(feature = "test-hooks")]
pub(crate) use search::{append_json_witness_for_test, record_slice71_profile_statement_for_test};
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub use search_types::vector_fusion_pool_for_test;
pub use search_types::{
    ArmDegradation, Bm25fFieldWeights, Bm25fQueryPlan, DegradationReason, Explanation,
    GraphArmOptions, GraphArmSeedSource, GraphFrontierStats, GraphSeedMode, PerHitExplain,
    QueryTrace, SearchHit, SearchResult, SoftFallback, SoftFallbackBranch,
    StructuralDegradationCodeV1, StructuralDependencyStateV1, StructuralInclusionStateV1,
    StructuralInclusionV1, StructuralLifecycleStateV1, StructuralProjectionOriginV1,
    DEFAULT_GRAPH_SEED_K, DEFAULT_SEARCH_RESULT_LIMIT, MAX_GRAPH_EDGE_PREDICATES, MAX_GRAPH_SEED_K,
    MAX_SEARCH_RESULT_LIMIT, SEARCH_RERANK_LIMIT, TOP_K_BIT_CANDIDATES,
};
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use temporal::clock_reads_for_test;
pub(crate) use temporal::{
    current_epoch_seconds, edge_validity_sql, epoch_seconds_to_iso8601,
    normalize_extractor_timestamp, reject_unrenderable_edge_epoch,
};
pub use temporal::{BoundaryCrossing, ReadView};
#[cfg(feature = "test-hooks")]
pub(crate) use test_hooks::slice15_erasure_lock_hook;
#[cfg(feature = "slice72-test-hooks")]
#[doc(hidden)]
pub use test_hooks::slice72_test_hooks;
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) use test_hooks::PROJECTION_TRANSACTION_TEST_PAUSE_RELEASE_TIMEOUT;
#[cfg(feature = "test-hooks")]
pub use test_hooks::{
    arm_erasure_before_primary_lock_hook_for_test,
    arm_explanation_after_telemetry_lock_hook_for_test,
    arm_explanation_before_telemetry_lock_hook_for_test, arm_property_corpus_hook_for_test,
    PropertyCorpusPauseForTest,
};
#[cfg(any(test, feature = "test-hooks"))]
pub use test_hooks::{
    arm_evidence_before_resolve_return_hook_for_test, arm_evidence_before_sidecar_hook_for_test,
    arm_frozen_after_validation_hook_for_test, arm_page_after_validation_hook_for_test,
    arm_reader_search_hook_for_test, ReaderSearchPauseForTest,
};
#[cfg(any(test, feature = "test-hooks"))]
pub use test_hooks::{ProjectionWorkerPauseReadyError, ProjectionWorkerTransactionPauseForTest};
use vector_equivalence::run_vector_equivalence_probe;
#[cfg(any(test, feature = "test-hooks", feature = "operator"))]
use vector_storage::load_default_profile;
#[cfg(test)]
use vector_storage::resolve_builtin_source_type;
use vector_storage::{
    actual_vector_attr_columns, decode_attr_vec0_column, decode_vector_blob,
    default_profile_dimension, delete_vector_partition_row, encode_vector_blob,
    ensure_vector_partition, hamming_bytes, kind_is_vector_committable_on, kind_is_vector_indexed,
    quantize_binary_via_sql, reconcile_vector_attr_columns, refresh_vector_attr_values,
    refresh_vector_attr_values_for_row, resolve_source_type_on,
    VECTOR_COMMITTABLE_NODE_KIND_SOURCE_TYPES,
};
#[cfg(any(test, feature = "test-hooks"))]
pub use wal_attribution::ReleaseWalAttributionProbe;
pub(crate) use write::storage_write_shape;
pub use write::{EndpointValidationMode, PreparedWrite, WriteOptions, WriteReceipt};
pub(crate) use write_commit::{
    apply_batch_in_transaction, canonical_body_hash, checked_locator_columns, commit_batch,
    CommitBatchError, CommitEndpointValidationMode, VisibilityCoalescingGuard,
};
pub use write_types::RowKind;
pub(crate) use write_validation::{
    collect_projection_jobs, prior_edge_cursors_by_logical_id, prior_edge_cursors_by_triple,
    prior_node_cursors_by_logical_id, validate_batch, validate_write, WritePlan,
};

#[cfg(not(feature = "operator"))]
use connection_runtime::register_sqlite_vec_extension;
#[cfg(test)]
use connection_runtime::ProfileReleaseObserver;
use connection_runtime::{
    apply_perf_experiment_reader_pragmas, apply_perf_experiment_writer_pragmas,
    configure_reader_lookaside, install_profile_callback, open_managed_connection,
    open_runtime_connection, uninstall_profile_callback, ProfileContext, ProfileContexts,
};

#[cfg(any(test, feature = "operator"))]
use open::acquire_lock_without_metadata_mutation;
#[cfg(feature = "operator")]
use open::{
    canonical_database_path, classify_wal_sidecar, lock_path, probe_database_header,
    probe_open_integrity, reject_legacy_shape, validate_dependency_generation_on_open, ShmSnapshot,
    WalSidecarHeader,
};
#[cfg(test)]
use open::{
    install_admission_locked_hook_for_test, install_post_probe_startup_fault_for_test,
    install_post_probe_visibility_fault_for_test,
};
#[cfg(test)]
use open::{parse_gpu_allocation_witness_opt_in, LoaderInfo};

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
#[cfg(any(test, feature = "test-hooks"))]
use std::sync::mpsc::SyncSender;
use std::sync::mpsc::{self, Receiver};
#[cfg(any(test, feature = "test-hooks"))]
use std::sync::Barrier;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fathomdb_embedder::{
    DeviceResolution, EmbedDevicePolicyError, EmbedderEvent, GpuAllocationWitness,
    RerankerDevicePolicyError, RerankerDeviceResolution,
};
// `MeanRecomputeTrigger` is used only by the operator-gated `recompute_mean`.
#[cfg(feature = "operator")]
use fathomdb_embedder::MeanRecomputeTrigger;
use fathomdb_embedder_api::{Embedder, EmbedderError as RuntimeEmbedderError, EmbedderIdentity};
use fathomdb_schema::{
    migrate_with_event_sink, MigrationStepReport, LOCK_SUFFIX, MIGRATIONS, SCHEMA_VERSION,
};
// `CANONICAL_TABLES` is used only by the operator-gated `dump_row_counts`.
#[cfg(feature = "operator")]
use fathomdb_schema::CANONICAL_TABLES;
use jsonschema::JSONSchema;
#[cfg(feature = "operator")]
use rusqlite::OpenFlags;
use rusqlite::{config::DbConfig, params, Connection, OptionalExtension};
use serde_json::Value;
// `sha2::Digest` + `sha2::Sha256` — used by `safe_export` (operator-gated)
// and unconditionally by `ingest_with_extractor` (G11 logical_id derivation).
#[cfg(feature = "operator")]
use sha2::Digest;
#[cfg(not(feature = "operator"))]
use sha2::Digest as _;
use sha2::Sha256;

#[cfg(test)]
const PROJECTION_WORKERS: usize = 2;

pub struct Engine {
    path: PathBuf,
    requested_config: EngineConfig,
    physical_policy: PhysicalErasurePolicy,
    explicit_debt: AtomicBool,
    /// The effective query stop words, shared with every reader worker.
    query_stop_words: Arc<fathomdb_query::StopWordSet>,
    #[allow(dead_code)]
    resolved_config: ResolvedRuntimeConfiguration,
    next_cursor: AtomicU64,
    read_visibility_generation: Arc<AtomicU64>,
    stored_head_coverage: Mutex<Option<stored_coverage::CachedStoredHeadCoverage>>,
    projection_generation_status_cache: Arc<projection_generation::ProjectionGenerationStatusCache>,
    mutation_projection_status_cache:
        Mutex<Option<projection_generation::CachedMutationProjectionStatus>>,
    #[cfg(feature = "test-hooks")]
    projection_generation_status_full_owner_scan_count: Arc<AtomicU64>,
    #[cfg(feature = "test-hooks")]
    graph_expand_rss_baseline_bytes: AtomicU64,
    #[cfg(feature = "test-hooks")]
    graph_expand_rss_delta_bytes: AtomicU64,
    #[cfg(any(test, feature = "test-hooks"))]
    evidence_before_sidecar_hook: Arc<test_hooks::evidence_linearization_hooks::OwnedHook>,
    #[cfg(any(test, feature = "test-hooks"))]
    evidence_before_resolve_return_hook: test_hooks::evidence_linearization_hooks::OwnedHook,
    #[cfg(feature = "test-hooks")]
    graph_evidence_before_resolve_return_hook: Mutex<Option<Box<dyn Fn() + Send>>>,
    #[cfg(feature = "test-hooks")]
    erasure_before_primary_lock_hook: Mutex<Option<Box<dyn Fn() + Send>>>,
    closed: AtomicBool,
    close_lock: Mutex<()>,
    maintenance_admission: Arc<maintenance_admission::Admission>,
    physical_service_gate: Arc<Mutex<()>>,
    physical_maintenance: physical_maintenance::PhysicalMaintenance,
    lock: Mutex<Option<File>>,
    connection: Arc<Mutex<Option<Connection>>>,
    reader_pool: ReaderWorkerPool,
    counters: lifecycle::Counters,
    subscribers: Arc<lifecycle::SubscriberRegistry>,
    profiling_enabled: Arc<AtomicBool>,
    slow_threshold_ms: Arc<AtomicU64>,
    // The dispatcher owns the model until its workers join; keeping only a
    // weak reference lets close release it while this Engine handle stays live.
    runtime_embedder: Option<Weak<dyn Embedder>>,
    embed_dispatch: Arc<EmbedDispatcher>,
    runtime_embedder_identity: EmbedderIdentity,
    projection_runtime: Arc<ProjectionRuntime>,
    /// Slice 65 — private, opt-in owner attribution for WAL checkpoint
    /// investigations. It never enters the SDK surface or `EngineError`.
    wal_attribution: Arc<WalAttributionCollector>,
    /// Slice 65 Fix-N: test-only audited inventory of every live Engine-owned
    /// SQLite connection. It is absent from production and binding builds.
    #[cfg(any(test, feature = "test-hooks"))]
    managed_connections: Arc<ManagedConnectionRegistry>,
    #[cfg(any(test, feature = "test-hooks"))]
    writer_connection_registration: Mutex<Option<ManagedConnectionRegistration>>,
    /// Slice 65 follow-on: private observations attached to actual erasure
    /// checkpoint attempts. This is absent from shipping builds and never
    /// changes an erasure outcome or retry policy.
    #[cfg(any(test, feature = "test-hooks"))]
    actual_checkpoint_observations: Mutex<Option<ActualCheckpointObserver>>,
    /// Slice 65 N23-WAL-BINDING-NATIVE-STATE: private observations around the
    /// existing test-hook sampler only. This never arms the normal erasure
    /// observer and never changes a checkpoint result.
    #[cfg(any(test, feature = "test-hooks"))]
    binding_native_state_observations: Mutex<Option<BindingNativeStateObserver>>,
    provenance_row_cap: AtomicU64,
    /// Per-connection profile-callback contexts. Each box's pointer is
    /// installed into the connection's `sqlite3_profile` userdata; the
    /// box must outlive the connection so the callback never reads
    /// freed memory. Connections are dropped before this vec on
    /// `close`/`Drop`, so the lifetime ordering holds.
    ///
    /// Why `Box<ProfileContext>` and not `ProfileContext` directly: the
    /// FFI pointer captured during `install_profile_callback` MUST
    /// remain stable for the connection's lifetime; pushing onto a
    /// `Vec<ProfileContext>` could reallocate and invalidate that
    /// pointer.
    #[allow(clippy::vec_box)]
    profile_contexts: Mutex<ProfileContexts>,
    /// Pack 6.G G.1 — `sqlite3_db_config(LOOKASIDE)` rc per reader
    /// worker, captured at open time before any PRAGMA / prepare ran
    /// on the connection. Read only by the test-only test accessor
    /// `reader_lookaside_config_rcs_for_test`; held in release builds
    /// too because the field is set unconditionally at open and a cfg
    /// gate would force two open-locked return shapes.
    #[allow(dead_code)]
    reader_lookaside_rcs: Vec<i32>,
    /// 0.8.8 Slice 15 (OPP-9) — opt-in telemetry sink. `None` (default) = OFF.
    /// Local JSONL append; no network/egress. The OFF path never takes this lock —
    /// it is gated by `telemetry_enabled` (below).
    telemetry: Arc<Mutex<Option<telemetry::TelemetrySink>>>,
    /// 0.8.8 Slice 15 — fast OFF-path guard. `false` (default) → search does ZERO
    /// telemetry work: a single `Relaxed` atomic load, NO mutex acquisition (the
    /// §B.1 footprint / zero-cost gate, codex §9 P2). Set `true` by
    /// `enable_telemetry` after the sink is installed; the `telemetry` mutex is only
    /// ever taken when this flag is set.
    telemetry_enabled: AtomicBool,
    explanation_open_nonce: u128,
    explanation_sequence: AtomicU64,
    #[cfg(any(test, feature = "test-hooks"))]
    force_next_commit_failure: AtomicBool,
    #[cfg(any(test, feature = "test-hooks"))]
    actuation_after_initial_lookup_delay_ms: AtomicU64,
    #[cfg(any(test, feature = "test-hooks"))]
    actuation_failure_after_operation: AtomicUsize,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("path", &self.path)
            .field("closed", &self.closed.load(Ordering::SeqCst))
            .field("runtime_embedder_identity", &self.runtime_embedder_identity)
            .finish_non_exhaustive()
    }
}

use wal_attribution::*;
#[cfg(any(test, feature = "test-hooks"))]
use wal_runtime::*;
pub use wal_runtime::{TruncateWalReport, TruncateWalStatus};

#[cfg(test)]
mod gpu_allocation_witness_opt_in_tests {
    use super::{parse_gpu_allocation_witness_opt_in, ENV_GPU_ALLOCATION_WITNESS};

    #[test]
    fn absent_and_empty_are_off() {
        assert_eq!(parse_gpu_allocation_witness_opt_in(None), Ok(false));
        assert_eq!(parse_gpu_allocation_witness_opt_in(Some("")), Ok(false));
        assert_eq!(parse_gpu_allocation_witness_opt_in(Some("   ")), Ok(false));
    }

    #[test]
    fn explicit_on_and_off_are_accepted_case_insensitively() {
        for on in ["1", "true", "TRUE", " True "] {
            assert_eq!(parse_gpu_allocation_witness_opt_in(Some(on)), Ok(true), "{on:?}");
        }
        for off in ["0", "false", "FALSE", " False "] {
            assert_eq!(parse_gpu_allocation_witness_opt_in(Some(off)), Ok(false), "{off:?}");
        }
    }

    #[test]
    fn an_unrecognized_value_is_rejected_rather_than_read_as_off() {
        // The fail-closed arm: `ture` must not quietly disable the evidence.
        let error = parse_gpu_allocation_witness_opt_in(Some("ture"))
            .expect_err("an unrecognized value is not a silent off");
        assert!(error.contains(ENV_GPU_ALLOCATION_WITNESS), "{error}");
        assert!(error.contains("ture"), "{error}");
    }
}

pub use lifecycle::Subscription;
#[cfg(any(test, feature = "test-hooks", feature = "tc5-benchmark"))]
#[doc(hidden)]
pub use open::TestEmbedderChoice;
pub use open::{EmbedderChoice, OpenReport, OpenedEngine, ENV_GPU_ALLOCATION_WITNESS};

impl Engine {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Execute an arbitrary SQL statement on the writer connection through
    /// the same wall-clock + slow-detect path as `write` / `search`.
    ///
    /// Test-only helper for the deterministic-slow-cte fixture used by
    /// AC-007a / AC-007b. Available only to crate unit tests and consumers
    /// that explicitly enable `test-hooks`.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn execute_for_test(&self, sql: &str) -> Result<(), EngineError> {
        let _operation = self.ensure_open()?;
        let started = Instant::now();
        {
            let mut connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
            let connection = connection.as_mut().ok_or(EngineError::Closing)?;
            connection.execute_batch(sql).map_err(|_| EngineError::Storage)?;
        }
        self.detect_slow(started, lifecycle::EventCategory::Search);
        Ok(())
    }

    /// Run one test-only maintenance transaction on the Engine writer.
    ///
    /// The callback must not issue transaction-control SQL or reenter the Engine.
    /// On success the transaction commits; on error it rolls back before releasing
    /// the writer. Returns the callback value, mutex wait and lock occupancy through
    /// transaction finalization. Storage errors map to `EngineError::Storage`;
    /// a closing Engine returns `EngineError::Closing`. Callback panics unwind
    /// through rollback and poison the writer mutex.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn maintenance_transaction_for_test<T>(
        &self,
        operation: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T>,
    ) -> Result<(T, std::time::Duration, std::time::Duration), EngineError> {
        let _operation = self.ensure_open()?;
        let waiting = Instant::now();
        let mut guard = self.connection.lock().map_err(|_| EngineError::Storage)?;
        let wait = waiting.elapsed();
        let acquired = Instant::now();
        let connection = guard.as_mut().ok_or(EngineError::Closing)?;
        let transaction = connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| EngineError::Storage)?;
        let value = operation(&transaction).map_err(|_| EngineError::Storage)?;
        transaction.commit().map_err(|_| EngineError::Storage)?;
        Ok((value, wait, acquired.elapsed()))
    }

    /// One-thread-poison robustness fixture (AC-009).
    ///
    /// Spawns four reader threads + one writer thread that all make
    /// forward progress (single canonical write + repeated searches),
    /// plus one designated poison thread that runs an empty-batch write
    /// — a deterministic `EngineError::WriteValidation`. The captured
    /// poison failure is dispatched as a `StressFailureContext` whose
    /// `last_error_chain` is `[EngineError::stable_code(),
    /// engine_error.to_string()]` per the lifecycle § Stress-failure
    /// context payload contract.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn run_one_thread_poison_for_test(&self) -> Result<(), EngineError> {
        let _operation = self.ensure_open()?;

        // Forward-progress writer seeds a row so readers + the poison
        // thread share a non-trivial canonical state.
        self.write(&[PreparedWrite::Node {
            kind: "doc".to_string(),
            body: "poison-fixture-seed".to_string(),
            source_id: SourceId::engine_derived("poison-fixture"),
            logical_id: None,
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        }])?;

        let poison_outcome: Mutex<Option<EngineError>> = Mutex::new(None);
        let poison_thread_id: AtomicU64 = AtomicU64::new(0);

        thread::scope(|scope| {
            // N=4 reader threads make forward progress.
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..4 {
                        let _ = self.search("poison-fixture-seed");
                    }
                });
            }
            // One forward-progress writer thread.
            scope.spawn(|| {
                let _ = self.write(&[PreparedWrite::Node {
                    kind: "doc".to_string(),
                    body: "writer-progress".to_string(),
                    source_id: SourceId::engine_derived("poison-fixture"),
                    logical_id: None,
                    state: InitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: None,
                }]);
            });
            // One poison thread — empty batch is a deterministic
            // WriteValidation failure.
            scope.spawn(|| {
                // Use a non-zero, deterministic group id so subscribers
                // see a stable identifier across runs of the fixture.
                poison_thread_id.store(1, Ordering::SeqCst);
                if let Err(err) = self.write(&[]) {
                    *poison_outcome.lock().expect("poison_outcome lock") = Some(err);
                }
            });
        });

        let err = poison_outcome
            .into_inner()
            .expect("poison_outcome lock")
            .expect("poison thread must produce a deterministic error");

        let projection_state = match self.projection_status_for_test("doc") {
            Ok(lifecycle::ProjectionStatus::Pending) => "Pending",
            Ok(lifecycle::ProjectionStatus::Failed) => "Failed",
            Ok(lifecycle::ProjectionStatus::UpToDate) => "UpToDate",
            // Default to UpToDate when projection status is unobservable
            // (e.g. embedder not configured for the seed kind). The
            // value is still one of the documented enum stringifications
            // per AC-010.
            Err(_) => "UpToDate",
        };

        let context = lifecycle::StressFailureContext {
            thread_group_id: poison_thread_id.load(Ordering::SeqCst),
            op_kind: "write".to_string(),
            last_error_chain: vec![err.stable_code().to_string(), err.to_string()],
            projection_state: projection_state.to_string(),
        };
        self.subscribers.dispatch_stress_failure(&context);
        Ok(())
    }

    /// 0.8.20 Slice 15e — prepare arbitrary SQL on the Engine writer connection
    /// (which has the vec0 extension loaded, unlike a bare `Connection::open`)
    /// and collect column 0 as `i64`. DML with `RETURNING` may mutate the
    /// database. A test can run a phase-1-style KNN `MATCH ... {attr clause}`
    /// and observe which `rowid`s survive the pre-KNN filter.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn query_i64_col_for_test(&self, sql: &str) -> Result<Vec<i64>, EngineError> {
        let _operation = self.ensure_open()?;
        let connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
        let connection = connection.as_ref().ok_or(EngineError::Closing)?;
        let mut stmt = connection.prepare(sql).map_err(|_| EngineError::Storage)?;
        let rows =
            stmt.query_map([], |row| row.get::<_, i64>(0)).map_err(|_| EngineError::Storage)?;
        rows.collect::<rusqlite::Result<Vec<i64>>>().map_err(|_| EngineError::Storage)
    }

    /// 0.8.20 Slice 15e — prepare arbitrary SQL on the same writer connection
    /// as [`query_i64_col_for_test`] and collect column 0 as `String` (e.g. an
    /// `attr_<hex>` metadata column's stored value). DML with `RETURNING` may
    /// mutate the database.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn query_text_col_for_test(&self, sql: &str) -> Result<Vec<String>, EngineError> {
        let _operation = self.ensure_open()?;
        let connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
        let connection = connection.as_ref().ok_or(EngineError::Closing)?;
        let mut stmt = connection.prepare(sql).map_err(|_| EngineError::Storage)?;
        let rows =
            stmt.query_map([], |row| row.get::<_, String>(0)).map_err(|_| EngineError::Storage)?;
        rows.collect::<rusqlite::Result<Vec<String>>>().map_err(|_| EngineError::Storage)
    }

    /// Open an engine with explicit opt-in offline schema migration (`HITL-1`).
    ///
    /// When `migrate` is `false`, behaves identically to
    /// [`Self::open_with_choice_config_and_create`] (`CurrentOnly`, fail-closed).
    /// When `migrate` is `true`, `migrate_backup_dir` MUST be `Some(non_empty_dir)`
    /// (failing closed otherwise — never creating an implicit hidden directory).
    /// If `path` already exists and is non-empty, runs the standing
    /// `MigrationChainRunner` to [`SCHEMA_VERSION`] before opening and records
    /// the applied transition steps on [`OpenReport`].
    pub fn open_with_choice_config_create_and_migrate(
        path: impl Into<PathBuf>,
        choice: EmbedderChoice,
        config: EngineConfig,
        create_if_missing: bool,
        migrate: bool,
        migrate_backup_dir: Option<PathBuf>,
    ) -> Result<OpenedEngine, EngineOpenError> {
        let path = path.into();
        if !migrate {
            return Self::open_with_choice_config_and_create(
                path,
                choice,
                config,
                create_if_missing,
            );
        }
        let backup_dir = match migrate_backup_dir {
            Some(dir) if !dir.as_os_str().is_empty() => dir,
            _ => {
                return Err(EngineOpenError::Io {
                    message: "migrate=true requires an explicit non-empty migrate_backup_dir"
                        .to_string(),
                });
            }
        };
        if let Err(error) =
            crate::runtime_configuration::ResolvedRuntimeConfiguration::resolve(&config)
        {
            return Err(EngineOpenError::EngineConfiguration(error));
        }
        if let Err(error) = crate::runtime_configuration::resolve_query_stop_words(&config) {
            return Err(EngineOpenError::EngineConfiguration(error));
        }
        migration_runner::preflight_backup_dir_for_sdk_open(&path, &backup_dir)
            .map_err(migration_runner::map_migrate_error_to_open_error)?;

        let canonical_path = crate::open::canonical_database_path(&path)?;
        let mut pending_lock =
            crate::open::acquire_lock_without_metadata_mutation(&canonical_path)?;
        if !create_if_missing {
            if let Err(error) = crate::open::ensure_existing_database_present(&canonical_path) {
                pending_lock.cleanup_if_created();
                return Err(error);
            }
        }
        let existing_nonempty = std::fs::symlink_metadata(&canonical_path)
            .is_ok_and(|meta| meta.file_type().is_file() && meta.len() > 0);
        let migration_outcome = if existing_nonempty {
            match migration_runner::run_sdk_opt_in_migration_locked(
                &canonical_path,
                &mut pending_lock,
                &backup_dir,
                config.physical_erasure_policy,
            ) {
                Ok(outcome) => Some(outcome),
                Err(err) => {
                    pending_lock.cleanup_if_created();
                    return Err(migration_runner::map_migrate_error_to_open_error(err));
                }
            }
        } else {
            None
        };

        let mut opened = Self::open_with_choice_config_and_create_pre_locked(
            canonical_path,
            pending_lock,
            choice,
            config,
            create_if_missing,
        )?;
        if let Some(outcome) = migration_outcome {
            if !outcome.already_current {
                opened.report.schema_version_before = outcome.from_version;
                opened.report.schema_version_after = outcome.to_version;
                opened.report.migration_steps = outcome
                    .completed_steps
                    .into_iter()
                    .map(|step| fathomdb_schema::MigrationStepReport {
                        step_id: step.to_version,
                        duration_ms: Some(step.duration_ms),
                        failed: false,
                    })
                    .collect();
            }
        }
        Ok(opened)
    }

    fn ensure_open(&self) -> Result<maintenance_admission::Operation, EngineError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(EngineError::Closing);
        }

        self.maintenance_admission.enter()
    }
}

#[cfg(test)]
mod unit_tests;

#[cfg(test)]
mod tests {
    use super::erasure::ERASURE_WAL_TRUNCATE_ATTEMPTS;
    #[cfg(windows)]
    use super::open::canonical_database_path;
    use super::reader_pool::READER_POOL_SIZE;
    use super::{
        native_connection_state_for_test, Engine, EngineConfig, EngineError, EngineOpenError,
        InitialState, ManagedConnectionRegistry, NativeTransactionState, PreparedWrite,
        ProjectionRuntime, ProjectionRuntimeStartupFaultForTest, ProjectionRuntimeStartupRole,
        RuntimeProbeConnection, SourceId, TestEmbedderChoice, WalAttributionCollector,
        WalAttributionRole, PROJECTION_WORKERS,
    };
    use fathomdb_embedder::NoopEmbedder;
    use fathomdb_embedder_api::{Embedder, EmbedderError, EmbedderIdentity, Vector};
    use rusqlite::Connection;
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    #[cfg(windows)]
    use std::sync::Barrier;
    use std::sync::{mpsc, Arc, Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};
    use tempfile::TempDir;

    #[cfg(windows)]
    #[test]
    fn unpatched_sqlite_refuses_unsimplifiable_local_verbatim_paths() {
        use crate::connection_runtime::{
            local_verbatim_path_needs_newer_sqlite, sqlite_runtime_path,
        };

        let short = Path::new(r"\\?\C:\ci\safe\db.sqlite");
        let reserved = Path::new(r"\\?\C:\ci\NUL.txt");
        let trailing_dot = Path::new(r"\\?\C:\ci\trailing.");
        let long = format!(r"\\?\C:\{}\db.sqlite", "segment1234\\".repeat(27));
        let unc = Path::new(r"\\server\share\db.sqlite");
        let needs_newer = |path: &Path, version| {
            local_verbatim_path_needs_newer_sqlite(
                &path.to_string_lossy(),
                sqlite_runtime_path(path) != path,
                version,
            )
        };

        assert!(!needs_newer(short, 3_053_002));
        for path in [reserved, trailing_dot, Path::new(&long)] {
            assert!(needs_newer(path, 3_053_002));
            assert!(!needs_newer(path, 3_053_003));
        }
        assert!(!needs_newer(unc, 3_053_002));
    }

    #[cfg(windows)]
    #[test]
    fn local_canonical_path_does_not_strand_idle_wal_readers() {
        crate::configure_runtime_for_open().unwrap();
        assert!(
            rusqlite::version_number() >= crate::connection_runtime::SQLITE_LOCAL_VERBATIM_WAL_FIX,
            "linked SQLite {} predates the local verbatim-path WAL fix",
            rusqlite::version()
        );
        for database in 0..3 {
            let dir = TempDir::new().expect("tempdir");
            let path = canonical_database_path(&dir.path().join(format!("wal-{database}.sqlite")))
                .expect("canonical local database path");
            assert!(path.to_string_lossy().starts_with(r"\\?\"));
            let writer = Connection::open(&path).expect("writer");
            writer.busy_timeout(Duration::from_secs(5)).expect("busy timeout");
            writer.pragma_update(None, "journal_mode", "WAL").expect("WAL mode");
            writer
                .execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY, body TEXT)")
                .expect("table");
            let start = Arc::new(Barrier::new(9));
            let done = Arc::new(Barrier::new(9));
            let stop = Arc::new(AtomicBool::new(false));
            let errors = Arc::new(Mutex::new(Vec::<String>::new()));
            let readers: Vec<_> = (0..8)
                .map(|_| {
                    let (path, start, done, stop, errors) = (
                        path.clone(),
                        Arc::clone(&start),
                        Arc::clone(&done),
                        Arc::clone(&stop),
                        Arc::clone(&errors),
                    );
                    thread::spawn(move || {
                        let reader = Connection::open(path).and_then(|reader| {
                            reader.busy_timeout(Duration::from_secs(5))?;
                            Ok(reader)
                        });
                        loop {
                            start.wait();
                            if stop.load(Ordering::SeqCst) {
                                break;
                            }
                            match &reader {
                                Ok(reader) => {
                                    for _ in 0..40 {
                                        let result: rusqlite::Result<i64> =
                                            reader.query_row("SELECT COUNT(*) FROM t", [], |row| {
                                                row.get(0)
                                            });
                                        if let Err(error) = result {
                                            errors.lock().unwrap().push(error.to_string());
                                            break;
                                        }
                                    }
                                    if !reader.is_autocommit() {
                                        errors.lock().unwrap().push("reader not autocommit".into());
                                    }
                                }
                                Err(error) => errors.lock().unwrap().push(error.to_string()),
                            }
                            done.wait();
                        }
                    })
                })
                .collect();
            let mut refusal = None;
            for cycle in 0..50 {
                if let Err(error) =
                    writer.execute("INSERT INTO t(body) VALUES (?1)", ["x".repeat(2000)])
                {
                    errors.lock().unwrap().push(error.to_string());
                    break;
                }
                start.wait();
                for _ in 0..5 {
                    if let Err(error) =
                        writer.execute("INSERT INTO t(body) VALUES (?1)", ["y".repeat(2000)])
                    {
                        errors.lock().unwrap().push(error.to_string());
                        break;
                    }
                }
                done.wait();
                if !errors.lock().unwrap().is_empty() {
                    break;
                }
                if let Err(error) = writer.busy_timeout(Duration::ZERO) {
                    errors.lock().unwrap().push(error.to_string());
                    break;
                }
                let mut checkpoint = (1_i64, -1_i64, -1_i64);
                for _ in 0..5 {
                    match writer.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                    }) {
                        Ok(report) => checkpoint = report,
                        Err(error) => {
                            errors.lock().unwrap().push(error.to_string());
                            break;
                        }
                    }
                    if checkpoint.0 == 0 {
                        break;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
                if !errors.lock().unwrap().is_empty() {
                    break;
                }
                if checkpoint.0 != 0 {
                    refusal = Some((cycle, checkpoint));
                    break;
                }
                if let Err(error) = writer.busy_timeout(Duration::from_secs(5)) {
                    errors.lock().unwrap().push(error.to_string());
                    break;
                }
            }
            stop.store(true, Ordering::SeqCst);
            start.wait();
            for reader in readers {
                reader.join().expect("reader joins");
            }
            assert!(errors.lock().unwrap().is_empty(), "SQLite worker errors: {errors:?}");
            assert!(
                refusal.is_none(),
                "idle local-path WAL readers stranded a checkpoint: {refusal:?}"
            );
        }
    }

    #[test]
    fn wal_attribution_registers_all_owned_roles_idle_at_open() {
        let dir = TempDir::new().expect("temp dir");
        let opened = Engine::open(dir.path().join("wal-attribution.sqlite")).expect("open");

        let snapshot = opened.engine.wal_attribution_snapshot();
        assert_eq!(
            snapshot.roles.iter().filter(|role| role.role == "reader_worker").count(),
            READER_POOL_SIZE,
            "every reader worker must be registered before Engine::open returns"
        );

        assert!(snapshot.no_owned_snapshot, "fresh engine must be idle: {snapshot:?}");
        assert!(!snapshot.local_checkpoint_overlap, "open must not report a checkpoint overlap");
        assert!(snapshot.roles.iter().any(|role| role.role == "writer" && role.index == 0));
        assert_eq!(
            snapshot.roles.iter().filter(|role| role.role == "reader_worker").count(),
            READER_POOL_SIZE,
            "every reader worker must be explicitly registered"
        );
        assert!(snapshot.roles.iter().any(|role| role.role == "projection_dispatcher"));
        assert!(snapshot.roles.iter().all(|role| role.phase == "idle"));
        assert_eq!(
            snapshot.roles.iter().filter(|role| role.role == "projection_worker").count(),
            PROJECTION_WORKERS,
            "every projection worker must be explicitly registered"
        );

        let inventory = opened.engine.native_state_inventory_for_test();
        assert!(inventory.complete, "runtime roles must be immediately queryable: {inventory:?}");
    }

    #[test]
    fn configured_projection_workers_own_exact_connections_and_close_cleanly() {
        let dir = TempDir::new().expect("temp dir");
        for count in [1_u64, 2, 4, 64] {
            let path = dir.path().join(format!("projection-{count}.sqlite"));
            let opened = Engine::open_with_test_choice_and_config_for_test(
                path,
                TestEmbedderChoice::None,
                EngineConfig { scheduler_runtime_threads: Some(count), ..EngineConfig::default() },
            )
            .expect("configured open");
            let runtime = opened
                .engine
                .projection_runtime
                .report_runtime_connection_inventory_for_test()
                .expect("runtime inventory");
            assert_eq!(runtime.len(), count as usize + 1);
            assert_eq!(
                runtime.iter().filter(|(role, _, auto)| *role == WalAttributionRole::ProjectionWorker && *auto).count(),
                count as usize,
            );
            let snapshot = opened.engine.wal_attribution_snapshot();
            assert_eq!(
                snapshot.roles.iter().filter(|role| role.role == "projection_worker").count(),
                count as usize
            );
            assert_eq!(
                opened.engine.managed_connections.creation_counts(),
                Some((1, READER_POOL_SIZE, 1, count as usize, 0)),
            );
            let native = opened.engine.native_state_inventory_for_test();
            assert!(native.complete, "{count} workers: {native:?}");
            assert_eq!(native.facts.len(), 1 + READER_POOL_SIZE + 1 + count as usize);
            let binding =
                opened.engine.binding_connection_inventory_for_test().expect("binding inventory");
            assert!(binding.contains(&format!("workers:{count}")));
            assert_eq!(
                opened.engine.projection_runtime.shared.admission_capacity,
                count as usize * 64
            );
            opened.engine.close().expect("close all projection owners");
            assert!(opened.engine.managed_connections.live.lock().expect("registry").is_empty());
        }
    }

    #[derive(Debug)]
    struct ProjectionAdmissionGate {
        open: Mutex<bool>,
        entered: AtomicBool,
        cvar: Condvar,
    }

    #[derive(Debug)]
    struct ProjectionAdmissionEmbedder(Arc<ProjectionAdmissionGate>);

    impl Embedder for ProjectionAdmissionEmbedder {
        fn identity(&self) -> EmbedderIdentity {
            EmbedderIdentity::new("projection-admission", "r1", 8)
        }

        fn embed(&self, _text: &str) -> Result<Vector, EmbedderError> {
            let mut open = self.0.open.lock().expect("admission gate");
            self.0.entered.store(true, Ordering::SeqCst);
            self.0.cvar.notify_all();
            while !*open {
                open = self.0.cvar.wait(open).expect("admission gate");
            }
            Ok(vec![1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
        }
    }

    struct ReleaseProjectionAdmissionGate(Arc<ProjectionAdmissionGate>);

    impl Drop for ReleaseProjectionAdmissionGate {
        fn drop(&mut self) {
            let mut open = self.0.open.lock().expect("admission gate");
            *open = true;
            self.0.cvar.notify_all();
        }
    }

    #[test]
    fn configured_projection_admission_stops_at_exact_row_capacity() {
        let dir = TempDir::new().expect("temp dir");
        let gate = Arc::new(ProjectionAdmissionGate {
            open: Mutex::new(true),
            entered: AtomicBool::new(false),
            cvar: Condvar::new(),
        });
        let opened = Engine::open_with_test_choice_and_config_for_test(
            dir.path().join("projection-admission.sqlite"),
            TestEmbedderChoice::Caller(Arc::new(ProjectionAdmissionEmbedder(Arc::clone(&gate)))),
            EngineConfig { scheduler_runtime_threads: Some(1), ..EngineConfig::default() },
        )
        .expect("configured open");
        opened.engine.configure_vector_kind_for_test("doc").expect("vector kind");
        *gate.open.lock().expect("admission gate") = false;
        gate.entered.store(false, Ordering::SeqCst);
        let release = ReleaseProjectionAdmissionGate(Arc::clone(&gate));
        let writes = (0..65)
            .map(|index| PreparedWrite::Node {
                kind: "doc".to_string(),
                body: format!("projection admission {index}"),
                source_id: SourceId::new("projection-admission-source").expect("source"),
                logical_id: Some(format!("admission-{index}")),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            })
            .collect::<Vec<_>>();
        opened.engine.write(&writes).expect("write pending rows");
        let started = Instant::now();
        let mut entered = gate.open.lock().expect("admission gate");
        while !gate.entered.load(Ordering::SeqCst) {
            let (next, timed) = gate.cvar.wait_timeout(entered, Duration::from_secs(5)).unwrap();
            entered = next;
            assert!(!timed.timed_out(), "provider was never called");
        }
        drop(entered);
        let mut state = opened.engine.projection_runtime.shared.state.lock().unwrap();
        while state.active_jobs + state.queued_jobs < 64 {
            let (next, timed) = opened
                .engine
                .projection_runtime
                .shared
                .state_cvar
                .wait_timeout(state, Duration::from_secs(5))
                .unwrap();
            state = next;
            assert!(!timed.timed_out(), "dispatcher did not fill admission");
        }
        assert_eq!(state.active_jobs + state.queued_jobs, 64);
        assert_eq!(state.in_flight.len(), 64);
        drop(state);
        assert!(started.elapsed() < Duration::from_secs(10));
        drop(release);
        opened.engine.drain(30_000).expect("all 65 rows project after release");
        opened.engine.close().expect("close");
    }

    fn initialized_projection_runtime_path(dir: &TempDir, name: &str) -> std::path::PathBuf {
        let path = dir.path().join(name);
        let opened = Engine::open(&path).expect("initialize runtime database");
        opened.engine.close().expect("close initialization engine");
        path
    }

    fn start_projection_runtime_for_test(
        path: std::path::PathBuf,
        timeout: Duration,
        fault: Option<ProjectionRuntimeStartupFaultForTest>,
    ) -> (
        Result<ProjectionRuntime, EngineOpenError>,
        Arc<ManagedConnectionRegistry>,
        Arc<WalAttributionCollector>,
    ) {
        start_projection_runtime_with_count_for_test(
            path,
            PROJECTION_WORKERS as u64,
            timeout,
            fault,
        )
    }

    fn start_projection_runtime_with_count_for_test(
        path: std::path::PathBuf,
        worker_count: u64,
        timeout: Duration,
        fault: Option<ProjectionRuntimeStartupFaultForTest>,
    ) -> (
        Result<ProjectionRuntime, EngineOpenError>,
        Arc<ManagedConnectionRegistry>,
        Arc<WalAttributionCollector>,
    ) {
        let managed_connections = Arc::new(ManagedConnectionRegistry::default());
        let wal_attribution = Arc::new(WalAttributionCollector::new());
        let result = ProjectionRuntime::new_for_test(
            path,
            None,
            NoopEmbedder::default().identity(),
            false,
            Arc::new(super::lifecycle::SubscriberRegistry::new()),
            Arc::clone(&wal_attribution),
            super::ResolvedRuntimeConfiguration::resolve(&EngineConfig {
                scheduler_runtime_threads: Some(worker_count),
                ..EngineConfig::default()
            })
            .unwrap(),
            Arc::clone(&managed_connections),
            timeout,
            fault,
        );
        (result, managed_connections, wal_attribution)
    }

    #[test]
    fn configured_projection_startup_faults_join_every_partial_owner() {
        let faults = [
            ProjectionRuntimeStartupFaultForTest::SetupFailure(
                ProjectionRuntimeStartupRole::Dispatcher(0),
            ),
            ProjectionRuntimeStartupFaultForTest::SetupFailure(
                ProjectionRuntimeStartupRole::Worker(0),
            ),
            ProjectionRuntimeStartupFaultForTest::MissingReport(
                ProjectionRuntimeStartupRole::Worker(1),
            ),
            ProjectionRuntimeStartupFaultForTest::SetupFailure(
                ProjectionRuntimeStartupRole::Worker(2),
            ),
            ProjectionRuntimeStartupFaultForTest::ExitAfterReport(
                ProjectionRuntimeStartupRole::Worker(3),
            ),
        ];
        for (index, fault) in faults.into_iter().enumerate() {
            let dir = TempDir::new().expect("temp dir");
            let path = initialized_projection_runtime_path(
                &dir,
                &format!("configured-runtime-fault-{index}.sqlite"),
            );
            let (result, registry, _) = start_projection_runtime_with_count_for_test(
                path,
                4,
                Duration::from_millis(250),
                Some(fault),
            );
            assert!(matches!(result, Err(EngineOpenError::Io { .. })), "{fault:?}");
            assert!(registry.live.lock().expect("managed registry").is_empty(), "{fault:?}");
        }
    }

    #[test]
    fn configured_projection_workers_are_isolated_between_open_engines() {
        let dir = TempDir::new().expect("temp dir");
        let open = |name, count| {
            Engine::open_with_test_choice_and_config_for_test(
                dir.path().join(name),
                TestEmbedderChoice::None,
                EngineConfig { scheduler_runtime_threads: Some(count), ..EngineConfig::default() },
            )
            .expect("configured engine")
        };
        let one = open("one.sqlite", 1);
        let four = open("four.sqlite", 4);
        assert_eq!(one.engine.projection_runtime.shared.worker_count, 1);
        assert_eq!(four.engine.projection_runtime.shared.worker_count, 4);
        assert_eq!(one.engine.managed_connections.creation_counts().unwrap().3, 1);
        assert_eq!(four.engine.managed_connections.creation_counts().unwrap().3, 4);
        one.engine.close().expect("close one");
        assert_eq!(four.engine.managed_connections.creation_counts().unwrap().3, 4);
        four.engine.close().expect("close four");
    }

    #[test]
    fn projection_runtime_startup_invalid_path_is_fallible_and_cleans_up() {
        let dir = TempDir::new().expect("temp dir");
        let invalid_path = dir.path().join("missing-parent").join("runtime.sqlite");
        let (result, managed_connections, _) =
            start_projection_runtime_for_test(invalid_path, Duration::from_secs(30), None);

        assert!(matches!(result, Err(EngineOpenError::Io { .. })));
        assert!(
            managed_connections.live.lock().expect("managed registry").is_empty(),
            "failed startup must join every partial runtime connection"
        );
    }

    #[test]
    fn projection_runtime_startup_returns_exact_live_roles_immediately() {
        let dir = TempDir::new().expect("temp dir");
        let path = initialized_projection_runtime_path(&dir, "runtime-startup-success.sqlite");
        let (result, managed_connections, wal_attribution) =
            start_projection_runtime_for_test(path, Duration::from_secs(30), None);
        let runtime = result.expect("runtime startup");
        let expected = BTreeSet::from([
            (WalAttributionRole::ProjectionDispatcher, 0),
            (WalAttributionRole::ProjectionWorker, 0),
            (WalAttributionRole::ProjectionWorker, 1),
        ]);

        assert_eq!(*managed_connections.live.lock().expect("managed registry"), expected);
        let snapshot = wal_attribution.snapshot();
        let observed =
            snapshot.roles.iter().map(|role| (role.role, role.index)).collect::<BTreeSet<_>>();
        assert_eq!(
            observed,
            BTreeSet::from([
                ("projection_dispatcher", 0),
                ("projection_worker", 0),
                ("projection_worker", 1)
            ])
        );
        let facts = runtime
            .report_runtime_native_state_inventory_for_test()
            .expect("runtime roles are immediately queryable");
        assert_eq!(facts.len(), 3);
        assert_eq!(
            facts.iter().map(|fact| (fact.role, fact.index)).collect::<BTreeSet<_>>(),
            expected,
            "successful startup must return the exact service-ready role set"
        );
        assert!(facts.iter().all(|fact| {
            expected.contains(&(fact.role, fact.index))
                && fact.autocommit == Some(true)
                && fact.transaction == NativeTransactionState::None
                && fact.busy_statement == Some(false)
        }));
        runtime.stop();
        assert!(managed_connections.live.lock().expect("managed registry").is_empty());
    }

    #[test]
    fn projection_runtime_idle_probe_retry_honors_deadline() {
        let dir = TempDir::new().expect("temp dir");
        let path = initialized_projection_runtime_path(&dir, "runtime-idle-probe-timeout.sqlite");
        let (result, _, _) = start_projection_runtime_for_test(path, Duration::from_secs(30), None);
        let runtime = result.expect("runtime startup");
        let timeout = Duration::from_millis(25);
        let started = Instant::now();

        assert!(
            !runtime.wait_for_idle(timeout.as_millis() as u64, || None),
            "a persistently busy durable-work probe must time out"
        );
        assert!(
            started.elapsed() <= timeout * 3,
            "the retryable probe must remain bounded by the drain deadline"
        );

        runtime.stop();
    }

    #[test]
    fn projection_runtime_startup_exit_after_report_is_rejected_and_cleans_up() {
        let dir = TempDir::new().expect("temp dir");
        let path = initialized_projection_runtime_path(&dir, "runtime-startup-exit.sqlite");
        let started = Instant::now();
        let (result, managed_connections, _) = start_projection_runtime_for_test(
            path,
            Duration::from_millis(250),
            Some(ProjectionRuntimeStartupFaultForTest::ExitAfterReport(
                ProjectionRuntimeStartupRole::Worker(1),
            )),
        );
        let incorrectly_accepted = result.is_ok();
        if let Ok(runtime) = result {
            runtime.stop();
        }

        assert!(
            !incorrectly_accepted,
            "phase-one setup success must not accept worker:1 after it exits before service readiness"
        );
        assert!(started.elapsed() < Duration::from_secs(2), "failed startup cleanup wedged");
        assert!(
            managed_connections.live.lock().expect("managed registry").is_empty(),
            "exit-after-report left a live runtime connection"
        );
    }

    #[test]
    fn projection_runtime_startup_protocol_faults_stop_and_join_partial_runtime() {
        let cases = [
            ProjectionRuntimeStartupFaultForTest::SetupFailure(
                ProjectionRuntimeStartupRole::Worker(0),
            ),
            ProjectionRuntimeStartupFaultForTest::DuplicateReport {
                role: ProjectionRuntimeStartupRole::Worker(1),
                reported_as: ProjectionRuntimeStartupRole::Worker(0),
            },
            ProjectionRuntimeStartupFaultForTest::MissingReport(
                ProjectionRuntimeStartupRole::Worker(1),
            ),
            ProjectionRuntimeStartupFaultForTest::StallUntilStop(
                ProjectionRuntimeStartupRole::Worker(1),
            ),
        ];

        for (index, fault) in cases.into_iter().enumerate() {
            let dir = TempDir::new().expect("temp dir");
            let path = initialized_projection_runtime_path(
                &dir,
                &format!("runtime-startup-fault-{index}.sqlite"),
            );
            let started = Instant::now();
            let (result, managed_connections, _) =
                start_projection_runtime_for_test(path, Duration::from_millis(50), Some(fault));

            assert!(matches!(result, Err(EngineOpenError::Io { .. })), "fault {fault:?}");
            assert!(started.elapsed() < Duration::from_secs(2), "fault {fault:?} cleanup wedged");
            assert!(
                managed_connections.live.lock().expect("managed registry").is_empty(),
                "fault {fault:?} left a live runtime connection"
            );
        }
    }

    /// Slice 65 managed-reader witness: preserve the original typed refusal,
    /// then observe post-finish connection state without retrying that erase.
    #[test]
    fn wal_attribution_owned_reader_typed_refusal_then_post_release_sampler_is_recorded() {
        let dir = TempDir::new().expect("temp dir");
        let opened = Engine::open(dir.path().join("wal-attribution-owned.sqlite")).expect("open");
        opened
            .engine
            .write(&[PreparedWrite::Node {
                kind: "doc".to_string(),
                body: "owned reader erasable body".to_string(),
                source_id: SourceId::new("slice65-owned-reader").expect("source"),
                logical_id: Some("slice65-owned-reader".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write");
        let (completion_ready, completion_release, reader_autocommit) =
            opened.engine.arm_next_reader_completion_pause_for_test();
        let (snapshot_ready, release) = opened.engine.pause_reader_after_wal_snapshot_for_test();
        snapshot_ready.wait();
        eprintln!("slice65_wal managed_reader_snapshot_ready");
        let blocked = opened.engine.erase_source("slice65-owned-reader");
        let busy = opened.engine.wal_attribution_checkpoints_for_test();
        assert_eq!(busy.len(), ERASURE_WAL_TRUNCATE_ATTEMPTS as usize);
        assert!(busy.iter().enumerate().all(|(offset, record)| {
            record.attempt == offset + 1
                && record.busy
                && record.classification == "owned_reader_snapshot"
                && record.active_roles == vec![(WalAttributionRole::ReaderWorker, 0)]
        }));
        assert!(matches!(blocked, Err(EngineError::ErasureIncomplete { .. })));
        eprintln!(
            "slice65_wal managed_reader_original_erase=typed_erasure_incomplete owned_busy_attempts={}",
            busy.len()
        );

        release.wait();
        completion_ready.wait();
        assert!(
            reader_autocommit.load(std::sync::atomic::Ordering::Acquire),
            "post-finish reader connection must be autocommit"
        );
        let completion = opened.engine.wal_attribution_snapshot();
        assert!(completion.no_owned_snapshot, "collector must be idle after reader finish");
        eprintln!(
            "slice65_wal managed_reader_completion_ack reader_autocommit=1 collector_roles=idle"
        );
        completion_release.wait();

        let inventory = opened.engine.native_state_inventory_for_test();
        let inventory_text = super::native_state_inventory_text(&inventory);
        eprintln!("slice65_wal managed_reader_native_state_inventory={inventory_text}");
        if !inventory.complete {
            eprintln!(
                "slice65_wal managed_reader_native_state_inventory=state_inventory=incomplete"
            );
        }
        assert!(inventory.complete, "post-finish native inventory: {inventory:?}");

        opened.engine.arm_binding_native_state_observation_for_test();
        let samples = opened
            .engine
            .checkpoint_at_rest_for_test()
            .expect("run bounded post-finish checkpoint sampler");
        assert!(!samples.is_empty() && samples.len() <= ERASURE_WAL_TRUNCATE_ATTEMPTS as usize);
        let state_records = opened.engine.drain_binding_native_state_observations_for_test();
        assert_eq!(state_records.len(), samples.len() * 2);
        for state in &state_records {
            eprintln!("slice65_wal managed_reader_sampler_native_state {state}");
            if !state.contains("state_inventory=complete reason=complete") {
                eprintln!(
                    "slice65_wal managed_reader_sampler_native_state state_inventory=incomplete"
                );
            }
            assert!(state.contains("state_inventory=complete reason=complete"));
        }
        let (busy, log_frames, checkpointed_frames) =
            samples.last().copied().expect("sampler result");
        eprintln!(
            "slice65_wal managed_reader_sampler_terminal outcome={} attempts={} busy={} log_frames={} checkpointed_frames={}",
            if busy { "busy" } else { "clean" },
            samples.len(),
            u8::from(busy),
            log_frames,
            checkpointed_frames,
        );
    }

    /// Slice 65 N23-WAL-BINDING-NATIVE-STATE RED: an autocommit connection
    /// may still own a stepped SQLite statement.  The diagnostic must retain
    /// the direct owning-connection state, then observe it reset after the
    /// rows/statement values are dropped.
    #[test]
    fn wal_attribution_native_state_observes_busy_statement_then_reset() {
        crate::configure_runtime_for_open().unwrap();
        let connection = Connection::open_in_memory().expect("open");
        connection
            .execute_batch(
                "CREATE TABLE state_probe(value INTEGER); INSERT INTO state_probe VALUES (1);",
            )
            .expect("seed");
        let mut statement = connection.prepare("SELECT value FROM state_probe").expect("prepare");
        let mut rows = statement.query([]).expect("query");
        assert!(rows.next().expect("step").is_some(), "step one real row");

        let stepped =
            native_connection_state_for_test(&connection, WalAttributionRole::ReaderWorker, 0);
        assert_eq!(stepped.autocommit, Some(true), "implicit stepped reads remain autocommit");
        assert_eq!(stepped.transaction, NativeTransactionState::Read);
        assert_eq!(stepped.busy_statement, Some(true), "stepped rows keep their statement busy");

        drop(rows);
        let reset =
            native_connection_state_for_test(&connection, WalAttributionRole::ReaderWorker, 0);
        assert_eq!(reset.busy_statement, Some(false), "dropping Rows resets the statement");
        drop(statement);
        let dropped =
            native_connection_state_for_test(&connection, WalAttributionRole::ReaderWorker, 0);
        assert_eq!(dropped.transaction, NativeTransactionState::None);
        assert_eq!(
            dropped.busy_statement,
            Some(false),
            "dropping Statement leaves no busy statement"
        );
    }

    #[test]
    fn wal_attribution_native_state_inventory_requires_all_managed_roles_idle() {
        let dir = TempDir::new().expect("temp dir");
        let opened =
            Engine::open(dir.path().join("wal-attribution-native-state.sqlite")).expect("open");
        let inventory = opened.engine.native_state_inventory_for_test();
        assert!(inventory.complete, "idle engine inventory: {inventory:?}");
        assert_eq!(inventory.facts.len(), 1 + READER_POOL_SIZE + 1 + PROJECTION_WORKERS);
        assert!(inventory.facts.iter().all(|fact| {
            fact.autocommit == Some(true)
                && fact.transaction == NativeTransactionState::None
                && fact.busy_statement == Some(false)
                && matches!(fact.reply, super::NativeStateReply::Received)
        }));

        *opened
            .engine
            .binding_native_state_observations
            .lock()
            .expect("binding native state observation") =
            Some(super::BindingNativeStateObserver { records: Vec::new() });
        opened.engine.binding_native_state_observation_for_test("before", 1);
        let records = opened
            .engine
            .binding_native_state_observations
            .lock()
            .expect("binding native state observation")
            .take()
            .expect("armed observer")
            .records;
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].phase, "before");
        assert_eq!(records[0].ordinal, 1);
        assert!(records[0].inventory.complete);
        assert!(super::native_state_inventory_text(&records[0].inventory)
            .contains("state_inventory=complete"));
    }

    /// Slice 65 follow-on: establish whether the observed post-release busy
    /// checkpoint occurs before or after SQLite has actually committed the held
    /// reader. This is a diagnostic only: it deliberately runs exactly one
    /// existing fail-closed erase, then records independent raw checkpoints.
    /// It never retries, relabels, or completes that original erasure.
    #[test]
    fn wal_attribution_post_commit_acknowledges_and_records_raw_checkpoint_diagnostic() {
        const CHILD_PATH: &str = "FATHOMDB_SLICE65_POST_COMMIT_CHILD_PATH";

        if let Some(path) = std::env::var_os(CHILD_PATH) {
            let report = raw_post_commit_checkpoint(Path::new(&path), 0, None, "after_close");
            eprintln!(
                "slice65_wal post_commit_child_raw case=after_close outcome=recorded raw_busy={} raw_log_frames={} raw_checkpointed_frames={}",
                report.busy, report.log_frames, report.checkpointed_frames,
            );
            return;
        }

        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("wal-attribution-post-commit.sqlite");
        let opened = Engine::open(&path).expect("open");
        opened
            .engine
            .write(&[PreparedWrite::Node {
                kind: "doc".to_string(),
                body: "post commit diagnostic".to_string(),
                source_id: SourceId::new("slice65-post-commit-source").expect("source"),
                logical_id: Some("slice65-post-commit".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write");

        let (snapshot_ready, release, committed) = opened.engine.post_commit_ack_for_test();
        snapshot_ready.wait();
        let blocked = opened.engine.erase_source("slice65-post-commit-source");
        assert!(
            matches!(blocked, Err(EngineError::ErasureIncomplete { .. })),
            "the diagnostic must retain the single existing fail-closed erase"
        );
        release.wait();
        committed.wait();

        let inventory = match post_commit_connection_inventory(&opened) {
            Ok(inventory) => inventory,
            Err(reason) => {
                eprintln!("slice65_wal post_commit_inventory=incomplete reason={reason}");
                panic!("post-COMMIT inventory is incomplete: {reason}");
            }
        };
        eprintln!("slice65_wal post_commit_ack direct_inventory={inventory} collector_roles=idle");
        let reports = [
            raw_post_commit_checkpoint(&path, 1, Some(&opened), "pre_close"),
            raw_post_commit_checkpoint(&path, 2, Some(&opened), "pre_close"),
        ];
        let pre_close_busy = reports.iter().any(|report| report.busy != 0);
        if pre_close_busy {
            opened.engine.close().expect("close Engine before child probe");
            let output = Command::new(std::env::current_exe().expect("current test executable"))
                .arg("--exact")
                .arg("tests::wal_attribution_post_commit_acknowledges_and_records_raw_checkpoint_diagnostic")
                .arg("--nocapture")
                .env(CHILD_PATH, &path)
                .output()
                .expect("run fresh-child raw checkpoint probe");
            assert!(
                output.status.success(),
                "fresh-child raw checkpoint probe failed with status {:?}",
                output.status
            );
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
        } else {
            eprintln!("slice65_wal post_commit_child_raw case=after_close outcome=not_required");
        }
        eprintln!("slice65_wal post_commit_diagnostic=recorded");
    }

    fn post_commit_connection_inventory(
        opened: &super::OpenedEngine,
    ) -> Result<String, &'static str> {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut snapshot = opened.engine.wal_attribution_snapshot();
        while snapshot.roles.len() < 1 + READER_POOL_SIZE + 1 + PROJECTION_WORKERS
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(5));
            snapshot = opened.engine.wal_attribution_snapshot();
        }
        if snapshot.roles.len() != 1 + READER_POOL_SIZE + 1 + PROJECTION_WORKERS
            || !opened.engine.managed_connections.exact_live(PROJECTION_WORKERS)
        {
            return Err("registry_mismatch");
        }
        let creation =
            opened.engine.managed_connections.creation_counts().ok_or("creation_audit_lock")?;
        eprintln!(
            "slice65_wal post_commit_creation expected=writer:1,readers:8,dispatcher:1,workers:2,probes:0 actual=writer:{},readers:{},dispatcher:{},workers:{},probes:{}",
            creation.0, creation.1, creation.2, creation.3, creation.4,
        );
        if creation != (1, READER_POOL_SIZE, 1, PROJECTION_WORKERS, 0) {
            return Err("creation_counts_mismatch");
        }
        if !snapshot.no_owned_snapshot
            || snapshot.roles.iter().any(|role| role.active || role.phase != "idle")
        {
            return Err("collector_not_idle");
        }
        let writer_autocommit = opened
            .engine
            .connection
            .lock()
            .map_err(|_| "writer_lock")?
            .as_ref()
            .is_some_and(Connection::is_autocommit);
        if !writer_autocommit {
            return Err("writer_not_autocommit");
        }
        let readers = opened.engine.reader_pool.wal_connection_inventory_for_test();
        if readers.len() != READER_POOL_SIZE || readers.into_iter().any(|autocommit| !autocommit) {
            return Err("reader_not_autocommit");
        }
        let runtime =
            opened.engine.projection_runtime.report_runtime_connection_inventory_for_test()?;
        let expected = BTreeSet::from([
            (WalAttributionRole::ProjectionDispatcher, 0),
            (WalAttributionRole::ProjectionWorker, 0),
            (WalAttributionRole::ProjectionWorker, 1),
        ]);
        let actual =
            runtime.iter().map(|(role, index, _)| (*role, *index)).collect::<BTreeSet<_>>();
        if actual != expected || runtime.iter().any(|(_, _, autocommit)| !autocommit) {
            return Err("runtime_not_autocommit");
        }
        Ok(format!(
            "writer:autocommit;readers:8-autocommit;dispatcher:autocommit;workers:2-autocommit;expected_creation=writer:1,readers:8,dispatcher:1,workers:2,probes:0;actual_creation=writer:{},readers:{},dispatcher:{},workers:{},probes:{}",
            creation.0, creation.1, creation.2, creation.3, creation.4,
        ))
    }

    fn raw_post_commit_checkpoint(
        path: &Path,
        sample: usize,
        opened: Option<&super::OpenedEngine>,
        case: &str,
    ) -> super::TruncateWalReport {
        let started = Instant::now();
        if let Some(opened) = opened {
            assert!(
                !opened.engine.closed.load(std::sync::atomic::Ordering::SeqCst),
                "Engine must remain open for pre-close raw diagnostic samples"
            );
            assert!(
                opened.engine.wal_attribution_snapshot().no_owned_snapshot,
                "collector must be idle for pre-close raw diagnostic samples"
            );
        }
        let connection = Connection::open(path).expect("independent raw sqlite open");
        connection.busy_timeout(Duration::ZERO).expect("raw checkpoint no wait");
        let (busy, log_frames, checkpointed_frames): (i64, i64, i64) = connection
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .expect("independent raw checkpoint");
        connection.close().expect("independent raw sqlite close");
        let report = super::TruncateWalReport {
            status: if busy == 0 {
                super::TruncateWalStatus::Done
            } else {
                super::TruncateWalStatus::Busy
            },
            busy: busy.max(0) as u32,
            log_frames: log_frames.max(0) as u32,
            checkpointed_frames: checkpointed_frames.max(0) as u32,
            discarded_corrupt_wal: false,
        };
        let inventory = opened
            .map(post_commit_connection_inventory)
            .transpose()
            .unwrap_or_else(|reason| panic!("post-COMMIT inventory is incomplete: {reason}"))
            .unwrap_or_else(|| "engine:closed".to_string());
        eprintln!(
            "slice65_wal post_commit_raw case={case} sample={sample} elapsed_ms={} raw_busy={} raw_log_frames={} raw_checkpointed_frames={} inventory={inventory}",
            started.elapsed().as_millis(), report.busy, report.log_frames, report.checkpointed_frames,
        );
        report
    }

    #[derive(Clone, Debug)]
    pub(crate) struct Slice65ProjectionEmbedder;

    impl Embedder for Slice65ProjectionEmbedder {
        fn identity(&self) -> EmbedderIdentity {
            EmbedderIdentity::new("slice65", "wal-attribution", 8)
        }

        fn embed(&self, _text: &str) -> Result<Vector, EmbedderError> {
            Ok(vec![1.0; 8])
        }
    }

    /// Slice 65: retaining a materialized result must not leave a managed
    /// reader snapshot alive when the erasure checkpoint begins. Windows can
    /// still report an unattributed BUSY checkpoint after every managed role
    /// is idle, so that typed refusal is a valid outcome of this ownership
    /// control rather than evidence that the retained result owns a snapshot.
    #[test]
    fn wal_attribution_retained_materialized_result_is_idle_at_checkpoint() {
        let dir = TempDir::new().expect("temp dir");
        let opened =
            Engine::open(dir.path().join("wal-attribution-retained.sqlite")).expect("open");
        opened
            .engine
            .write(&[PreparedWrite::Node {
                kind: "doc".to_string(),
                body: "retained materialized result".to_string(),
                source_id: SourceId::new("slice65-retained-source").expect("source"),
                logical_id: Some("slice65-retained".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write");
        let retained = opened
            .engine
            .read_get("slice65-retained", &Default::default())
            .expect("read")
            .expect("materialized node");
        assert_eq!(retained.logical_id, "slice65-retained");
        let idle = opened.engine.wal_attribution_snapshot();
        assert!(
            idle.no_owned_snapshot,
            "retained result must not retain a SQLite snapshot: {idle:?}"
        );
        let before = opened.engine.wal_attribution_checkpoints_for_test().len();
        let checkpoint = opened.engine.erase_source("slice65-retained-source");
        let records = opened.engine.wal_attribution_checkpoints_for_test();
        let records = &records[before..];
        assert!(!records.is_empty(), "erase must record at least one checkpoint attempt");
        assert!(records.iter().all(|record| record.active_roles.is_empty()));
        assert!(records.iter().all(|record| {
            (!record.busy && record.classification == "no_owned_snapshot")
                || (record.busy && record.classification == "unclassified_external")
        }));
        let record = records.last().expect("checkpoint record");
        let outcome = match checkpoint {
            Ok(_) => {
                assert!(!record.busy && record.classification == "no_owned_snapshot");
                "clean"
            }
            Err(EngineError::ErasureIncomplete { stage, .. }) if stage == "wal_checkpoint" => {
                assert!(record.busy && record.classification == "unclassified_external");
                "unclassified_external"
            }
            Err(error) => panic!("unexpected retained-result checkpoint outcome: {error}"),
        };
        eprintln!("slice65_wal retained_materialized_idle=passed outcome={outcome}");
    }

    /// Slice 65 reader-handoff RED: a materialized `read_get` result must be
    /// handed back only after its collector state is already idle. This parks
    /// the worker after the helper has dropped its SQLite transaction and
    /// before its response send, then proves no managed reader owns the
    /// checkpoint while the caller still cannot receive that materialized
    /// record. A typed busy result remains possible when Windows has an
    /// unrelated WAL holder.
    #[test]
    fn wal_attribution_reader_handoff_is_idle_before_materialized_reply() {
        let dir = TempDir::new().expect("temp dir");
        let opened = Arc::new(
            Engine::open(dir.path().join("wal-attribution-reader-handoff.sqlite")).expect("open"),
        );
        opened
            .engine
            .write(&[PreparedWrite::Node {
                kind: "doc".to_string(),
                body: "reader handoff materialized body".to_string(),
                source_id: SourceId::new("slice65-reader-handoff-source").expect("source"),
                logical_id: Some("slice65-reader-handoff".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write");

        let (handoff_ready, release) = opened.engine.pause_next_reader_handoff_for_test();
        let (caller_result_tx, caller_result_rx) = mpsc::sync_channel(1);
        let caller = {
            let engine = Arc::clone(&opened);
            thread::spawn(move || {
                let result = engine.engine.read_get("slice65-reader-handoff", &Default::default());
                caller_result_tx.send(result).expect("caller result receiver remains live");
            })
        };
        handoff_ready.wait();

        assert!(
            matches!(caller_result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "public read_get must not return while the pre-send handoff barrier is held"
        );

        let idle = opened.engine.wal_attribution_snapshot();
        assert!(
            idle.no_owned_snapshot,
            "the collector must be idle before the materialized response send: {idle:?}"
        );
        let checkpoint = opened.engine.erase_source("slice65-reader-handoff-source");
        let record = opened
            .engine
            .wal_attribution_checkpoints_for_test()
            .last()
            .cloned()
            .expect("checkpoint record");
        assert!(record.active_roles.is_empty());
        let outcome = match checkpoint {
            Ok(_) => {
                assert!(!record.busy && record.classification == "no_owned_snapshot");
                "clean"
            }
            Err(EngineError::ErasureIncomplete { stage, .. }) if stage == "wal_checkpoint" => {
                assert!(record.busy && record.classification == "unclassified_external");
                "unclassified_external"
            }
            Err(error) => {
                panic!("unexpected checkpoint result while materialized reply is parked: {error}")
            }
        };

        release.wait();
        let materialized = caller_result_rx
            .recv()
            .expect("caller result after handoff release")
            .expect("read result")
            .expect("materialized record");
        caller.join().expect("reader thread");
        assert_eq!(materialized.logical_id, "slice65-reader-handoff");
        eprintln!("slice65_wal reader_handoff_idle_before_reply=passed outcome={outcome}");
    }

    #[test]
    fn wal_attribution_reader_handoff_pause_is_scoped_to_its_engine() {
        let first_dir = TempDir::new().expect("first temp dir");
        let second_dir = TempDir::new().expect("second temp dir");
        let first = Arc::new(
            Engine::open(first_dir.path().join("wal-attribution-first.sqlite"))
                .expect("first open"),
        );
        let second = Arc::new(
            Engine::open(second_dir.path().join("wal-attribution-second.sqlite"))
                .expect("second open"),
        );

        let (first_ready, first_release) = first.engine.pause_next_reader_handoff_for_test();
        let (second_result_tx, second_result_rx) = mpsc::sync_channel(1);
        let second_reader = {
            let engine = Arc::clone(&second);
            thread::spawn(move || {
                second_result_tx
                    .send(engine.engine.read_get("missing", &Default::default()))
                    .expect("second result receiver remains live");
            })
        };

        if second_result_rx.recv_timeout(Duration::from_secs(1)).is_err() {
            first_ready.wait();
            first_release.wait();
            second_reader.join().expect("second reader join");
            panic!("a first-engine handoff pause blocked a second-engine reader");
        }
        second_reader.join().expect("second reader join");

        let (first_result_tx, first_result_rx) = mpsc::sync_channel(1);
        let first_reader = {
            let engine = Arc::clone(&first);
            thread::spawn(move || {
                first_result_tx
                    .send(engine.engine.read_get("missing", &Default::default()))
                    .expect("first result receiver remains live");
            })
        };
        first_ready.wait();
        assert!(matches!(first_result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        first_release.wait();
        first_result_rx.recv().expect("first result after release").expect("first read");
        first_reader.join().expect("first reader join");
    }

    #[test]
    fn wal_attribution_reader_snapshot_pause_is_scoped_to_its_engine() {
        let first_dir = TempDir::new().expect("first temp dir");
        let second_dir = TempDir::new().expect("second temp dir");
        let first = Arc::new(
            Engine::open(first_dir.path().join("wal-attribution-first.sqlite"))
                .expect("first open"),
        );
        let second = Arc::new(
            Engine::open(second_dir.path().join("wal-attribution-second.sqlite"))
                .expect("second open"),
        );

        let (first_ready, first_release, native_state) =
            first.engine.arm_next_reader_snapshot_pause_for_test();
        let (second_result_tx, second_result_rx) = mpsc::sync_channel(1);
        let second_reader = {
            let engine = Arc::clone(&second);
            thread::spawn(move || {
                second_result_tx
                    .send(engine.engine.read_get("missing", &Default::default()))
                    .expect("second result receiver remains live");
            })
        };

        if second_result_rx.recv_timeout(Duration::from_secs(1)).is_err() {
            first_ready.wait();
            first_release.wait();
            second_reader.join().expect("second reader join");
            panic!("a first-engine snapshot pause blocked a second-engine reader");
        }
        second_reader.join().expect("second reader join");

        let (first_result_tx, first_result_rx) = mpsc::sync_channel(1);
        let first_reader = {
            let engine = Arc::clone(&first);
            thread::spawn(move || {
                first_result_tx
                    .send(engine.engine.read_get("missing", &Default::default()))
                    .expect("first result receiver remains live");
            })
        };
        first_ready.wait();
        assert!(matches!(first_result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(native_state.lock().expect("native state").is_some());
        first_release.wait();
        first_result_rx.recv().expect("first result after release").expect("first read");
        first_reader.join().expect("first reader join");
    }

    #[test]
    fn wal_attribution_reader_completion_pause_is_scoped_to_its_engine() {
        let first_dir = TempDir::new().expect("first temp dir");
        let second_dir = TempDir::new().expect("second temp dir");
        let first = Arc::new(
            Engine::open(first_dir.path().join("wal-attribution-first.sqlite"))
                .expect("first open"),
        );
        let second = Arc::new(
            Engine::open(second_dir.path().join("wal-attribution-second.sqlite"))
                .expect("second open"),
        );

        let (first_ready, first_release, reader_autocommit) =
            first.engine.arm_next_reader_completion_pause_for_test();
        let (second_result_tx, second_result_rx) = mpsc::sync_channel(1);
        let second_reader = {
            let engine = Arc::clone(&second);
            thread::spawn(move || {
                second_result_tx
                    .send(engine.engine.read_get("missing", &Default::default()))
                    .expect("second result receiver remains live");
            })
        };

        if second_result_rx.recv_timeout(Duration::from_secs(1)).is_err() {
            first_ready.wait();
            first_release.wait();
            second_reader.join().expect("second reader join");
            panic!("a first-engine completion pause blocked a second-engine reader");
        }
        second_reader.join().expect("second reader join");

        let (first_result_tx, first_result_rx) = mpsc::sync_channel(1);
        let first_reader = {
            let engine = Arc::clone(&first);
            thread::spawn(move || {
                first_result_tx
                    .send(engine.engine.read_get("missing", &Default::default()))
                    .expect("first result receiver remains live");
            })
        };
        first_ready.wait();
        assert!(matches!(first_result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(reader_autocommit.load(std::sync::atomic::Ordering::Acquire));
        first_release.wait();
        first_result_rx.recv().expect("first result after release").expect("first read");
        first_reader.join().expect("first reader join");
    }

    /// Slice 65 RED: a fully closed Engine is not itself a reader-holder. The
    /// raw checkpoint is deliberately independent so this distinguishes the
    /// close boundary from the incident-shaped recovery reads below.
    #[test]
    fn wal_attribution_close_boundary_raw_checkpoint_is_clean() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("wal-attribution-close-boundary.sqlite");
        let old = seed_close_boundary_database(&path);
        old.engine.close().expect("old close");
        assert_closed_engine_is_idle(&old);

        let report = raw_close_boundary_checkpoint(&path, "direct_close", None);
        assert_eq!(report.busy, 0, "a closed Engine must not hold the raw checkpoint");
    }

    /// Slice 65 RED: a fresh open/close adds no holder beyond the close
    /// boundary control.
    #[test]
    fn wal_attribution_close_boundary_fresh_open_is_clean() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("wal-attribution-close-fresh.sqlite");
        let old = seed_close_boundary_database(&path);
        old.engine.close().expect("old close");
        assert_closed_engine_is_idle(&old);

        let fresh = Engine::open(&path).expect("fresh open");
        assert!(fresh.engine.wal_attribution_snapshot().no_owned_snapshot);
        let report = raw_close_boundary_checkpoint(&path, "fresh_open", Some(&fresh));
        assert_eq!(report.busy, 0, "an idle fresh Engine must not hold the raw checkpoint");
        fresh.engine.close().expect("fresh close");
        assert_closed_engine_is_idle(&fresh);
    }

    /// Slice 65 RED: a completed read-get followed by explicit close leaves no
    /// checkpoint holder. This is intentionally separate from the incident
    /// recovery sequence.
    #[test]
    fn wal_attribution_close_boundary_read_get_is_clean() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("wal-attribution-close-read-get.sqlite");
        let old = seed_close_boundary_database(&path);
        old.engine.close().expect("old close");
        assert_closed_engine_is_idle(&old);

        let fresh = Engine::open(&path).expect("fresh open");
        assert!(fresh
            .engine
            .read_get("slice65-close-root", &Default::default())
            .expect("read get")
            .is_some());
        assert!(fresh.engine.wal_attribution_snapshot().no_owned_snapshot);
        let report = raw_close_boundary_checkpoint(&path, "read_get", Some(&fresh));
        assert_eq!(report.busy, 0, "an idle read-get Engine must not hold the raw checkpoint");
        fresh.engine.close().expect("fresh close");
        assert_closed_engine_is_idle(&fresh);
    }

    /// Slice 65 RED: completed graph-neighbor traversal followed by explicit
    /// close leaves no checkpoint holder. This is the final staged sibling,
    /// not a replacement for the primary incident-shaped control.
    #[test]
    fn wal_attribution_close_boundary_neighbors_is_clean() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("wal-attribution-close-neighbors.sqlite");
        let old = seed_close_boundary_database(&path);
        old.engine.close().expect("old close");
        assert_closed_engine_is_idle(&old);

        let fresh = Engine::open(&path).expect("fresh open");
        assert_eq!(
            fresh
                .engine
                .graph_neighbors(
                    "slice65-close-root",
                    1,
                    super::TraversalDirection::Outgoing,
                    &Default::default(),
                )
                .expect("neighbors")
                .len(),
            1
        );
        assert!(fresh.engine.wal_attribution_snapshot().no_owned_snapshot);
        let report = raw_close_boundary_checkpoint(&path, "graph_neighbors", Some(&fresh));
        assert_eq!(report.busy, 0, "an idle neighbors Engine must not hold the raw checkpoint");
        fresh.engine.close().expect("fresh close");
        assert_closed_engine_is_idle(&fresh);
    }

    fn seed_close_boundary_database(path: &Path) -> super::OpenedEngine {
        let old = Engine::open(path).expect("old open");
        old.engine
            .write(&[
                PreparedWrite::Node {
                    kind: "doc".to_string(),
                    body: "close boundary root".to_string(),
                    source_id: SourceId::new("slice65-close-root-source").expect("source"),
                    logical_id: Some("slice65-close-root".to_string()),
                    state: InitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: None,
                },
                PreparedWrite::Node {
                    kind: "doc".to_string(),
                    body: "close boundary nested".to_string(),
                    source_id: SourceId::new("slice65-close-nested-source").expect("source"),
                    logical_id: Some("slice65-close-nested".to_string()),
                    state: InitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: None,
                },
                PreparedWrite::Edge {
                    kind: "relates_to".to_string(),
                    from: "slice65-close-root".to_string(),
                    to: "slice65-close-nested".to_string(),
                    source_id: SourceId::new("slice65-close-nested-source").expect("source"),
                    logical_id: Some("slice65-close-edge".to_string()),
                    body: None,
                    t_valid: None,
                    t_invalid: None,
                    confidence: None,
                    extractor_model_id: None,
                    temporal_fallback: None,
                    properties: None,
                },
            ])
            .expect("old write");
        old
    }

    fn assert_closed_engine_is_idle(opened: &super::OpenedEngine) {
        assert!(opened.engine.closed.load(std::sync::atomic::Ordering::SeqCst));
        assert!(matches!(
            opened.engine.read_get("slice65-close-root", &Default::default()),
            Err(EngineError::Closing)
        ));
        assert!(opened.engine.wal_attribution_snapshot().no_owned_snapshot);
    }

    /// Issue one intentionally independent SQLite checkpoint. The optional
    /// fresh Engine stays live only for the staged siblings, where this helper
    /// proves its managed writer connection exists while its collector is idle.
    /// The emitted fields are limited to fixed state labels and SQLite's
    /// busy/frame counters; it deliberately emits no database or request data.
    fn raw_close_boundary_checkpoint(
        path: &Path,
        case: &str,
        fresh: Option<&super::OpenedEngine>,
    ) -> super::TruncateWalReport {
        let (fresh_engine_open, fresh_writer_connection_open) = if let Some(opened) = fresh {
            assert!(
                !opened.engine.closed.load(std::sync::atomic::Ordering::SeqCst),
                "fresh Engine must remain open during the raw checkpoint"
            );
            assert!(
                opened.engine.wal_attribution_snapshot().no_owned_snapshot,
                "fresh Engine must be collector-idle during the raw checkpoint"
            );
            let writer_open =
                opened.engine.connection.lock().expect("fresh writer connection mutex").is_some();
            assert!(writer_open, "fresh Engine writer connection must remain open");
            (true, true)
        } else {
            (false, false)
        };
        let connection = Connection::open(path).expect("independent raw sqlite open");
        connection.busy_timeout(Duration::ZERO).expect("raw checkpoint no wait");
        let (busy, log_frames, checkpointed_frames): (i64, i64, i64) = connection
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .expect("independent raw checkpoint");
        connection.close().expect("independent raw sqlite close");

        let report = super::TruncateWalReport {
            status: if busy == 0 {
                super::TruncateWalStatus::Done
            } else {
                super::TruncateWalStatus::Busy
            },
            busy: busy.max(0) as u32,
            log_frames: log_frames.max(0) as u32,
            checkpointed_frames: checkpointed_frames.max(0) as u32,
            discarded_corrupt_wal: false,
        };
        eprintln!(
            "slice65_wal close_boundary case={case} old_engine_closed=1 fresh_engine_open={fresh_engine_open} fresh_writer_connection_open={fresh_writer_connection_open} raw_busy={} raw_log_frames={} raw_checkpointed_frames={}",
            report.busy, report.log_frames, report.checkpointed_frames,
        );
        report
    }

    /// Slice 65 follow-on: retain the direct-Rust incident as one typed
    /// fail-closed observation. Ordered native raw samples distinguish the old
    /// close, completed fresh recovery reads, and pre-erasure probe lifecycle;
    /// none retries or changes the original nested-source erase.
    #[test]
    fn wal_attribution_incident_checkpoint_ladder_retains_typed_erase_observation() {
        const CHILD_PATH: &str = "FATHOMDB_SLICE65_INCIDENT_LADDER_CHILD_PATH";

        if let Some(path) = std::env::var_os(CHILD_PATH) {
            let registry = Arc::new(ManagedConnectionRegistry::default());
            let report = incident_ladder_raw_checkpoint(
                Path::new(&path),
                "fresh_child",
                &registry,
                true,
                false,
            );
            eprintln!(
                "slice65_wal incident_ladder child_raw stage=fresh_child raw_busy={} raw_log_frames={} raw_checkpointed_frames={}",
                report.busy, report.log_frames, report.checkpointed_frames,
            );
            return;
        }

        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("wal-attribution-incident-ladder.sqlite");
        let old = seed_close_boundary_database(&path);
        old.engine.close().expect("old close");
        assert_closed_engine_is_idle(&old);
        let old_report = incident_ladder_raw_checkpoint(
            &path,
            "old_close",
            &old.engine.managed_connections,
            true,
            false,
        );

        let fresh = Engine::open(&path).expect("fresh open");
        assert!(fresh
            .engine
            .read_get("slice65-close-root", &Default::default())
            .expect("fresh recovery read")
            .is_some());
        assert_eq!(
            fresh
                .engine
                .graph_neighbors(
                    "slice65-close-root",
                    1,
                    super::TraversalDirection::Outgoing,
                    &Default::default(),
                )
                .expect("fresh recovery neighbors")
                .len(),
            1
        );
        let inventory =
            incident_ladder_long_lived_inventory(&fresh).expect("complete fresh inventory");
        eprintln!(
            "slice65_wal incident_ladder stage=after_fresh_reads direct_inventory={inventory} collector_roles=idle"
        );
        let fresh_reads_report = incident_ladder_raw_checkpoint(
            &path,
            "after_fresh_reads",
            &fresh.engine.managed_connections,
            false,
            true,
        );
        incident_ladder_runtime_probe_preflight(&path, &fresh.engine.managed_connections);
        let preflight_report = incident_ladder_raw_checkpoint(
            &path,
            "after_erasure_preflight",
            &fresh.engine.managed_connections,
            false,
            true,
        );

        let observed = fresh.engine.erase_source("slice65-close-nested-source");
        match observed {
            Err(EngineError::ErasureIncomplete { stage, .. }) if stage == "wal_checkpoint" => {
                eprintln!("slice65_wal incident_ladder typed_erase_observation=wal_checkpoint");
                eprintln!("slice65_wal incident_ladder erase_observation=typed_erasure_incomplete");
            }
            Ok(report) => {
                assert_eq!(
                    report.nodes_excised, 1,
                    "clean incident observation must excise nested node"
                );
                eprintln!("slice65_wal incident_ladder erase_observation=clean_completion");
            }
            other => panic!("incident erase produced an unrecognized outcome: {other:?}"),
        }

        let any_busy = [old_report, fresh_reads_report, preflight_report]
            .into_iter()
            .any(|report| report.busy != 0);
        if any_busy {
            fresh.engine.close().expect("close and join fresh Engine before follow-up samples");
            assert_closed_engine_is_idle(&fresh);
            let same_process = incident_ladder_raw_checkpoint(
                &path,
                "after_fresh_close",
                &fresh.engine.managed_connections,
                true,
                false,
            );
            eprintln!(
                "slice65_wal incident_ladder same_process_raw stage=after_fresh_close raw_busy={} raw_log_frames={} raw_checkpointed_frames={}",
                same_process.busy, same_process.log_frames, same_process.checkpointed_frames,
            );
            let output = Command::new(std::env::current_exe().expect("current test executable"))
                .arg("--exact")
                .arg("tests::wal_attribution_incident_checkpoint_ladder_retains_typed_erase_observation")
                .arg("--nocapture")
                .env(CHILD_PATH, &path)
                .output()
                .expect("run native fresh-child incident probe");
            assert!(
                output.status.success(),
                "native fresh-child incident probe failed with status {:?}",
                output.status
            );
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
            eprintln!("slice65_wal incident_ladder child_raw stage=fresh_child outcome=recorded");
        } else {
            eprintln!(
                "slice65_wal incident_ladder child_raw stage=fresh_child outcome=not_required"
            );
        }
        eprintln!("slice65_wal incident_ladder=recorded");
    }

    /// Slice 65 follow-on: observe the real checkpoint calls in the exact
    /// close/reopen/recovery-read incident path. No raw checkpoint or runtime
    /// probe is permitted between the recovery reads and the one original
    /// erasure.
    #[test]
    fn wal_attribution_actual_checkpoint_observation_retains_real_attempt_facts() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("wal-attribution-actual-checkpoint.sqlite");
        let old = seed_close_boundary_database(&path);
        old.engine.close().expect("old close");
        assert_closed_engine_is_idle(&old);

        let fresh = Engine::open(&path).expect("fresh open");
        assert!(fresh
            .engine
            .read_get("slice65-close-root", &Default::default())
            .expect("fresh recovery read")
            .is_some());
        assert_eq!(
            fresh
                .engine
                .graph_neighbors(
                    "slice65-close-root",
                    1,
                    super::TraversalDirection::Outgoing,
                    &Default::default(),
                )
                .expect("fresh recovery neighbors")
                .len(),
            1
        );

        fresh.engine.arm_actual_checkpoint_observation_for_test("direct_rust");
        let observed = fresh.engine.erase_source("slice65-close-nested-source");
        let records = fresh.engine.take_actual_checkpoint_observations_for_test();
        assert!(!records.is_empty(), "real erase must retain checkpoint observations");
        assert_eq!(records.len() % 2, 0, "every real attempt has before/after facts");
        for pair in records.chunks_exact(2) {
            assert!(pair[0].contains("control=direct_rust phase=before"));
            assert!(pair[1].contains("control=direct_rust phase=after"));
            assert!(pair[0].contains("writer_autocommit=1"));
            assert!(pair[1].contains("writer_autocommit=1"));
            assert!(
                pair[0].contains("direct_inventory=roles=writer:0,readers:0-7,dispatcher:0,workers:0-1;writer=autocommit;readers=autocommit;dispatcher=autocommit;workers=2-autocommit;registry=complete;creation=writer:1,readers:8,dispatcher:1,workers:2,probes:0;complete=1"),
                "unexpected direct inventory: {}",
                pair[0]
            );
            assert!(pair[1].contains("collector_roles=idle"));
            assert!(pair[1].contains("elapsed_ms="));
            assert!(pair[1].contains("busy="));
            eprintln!("slice65_wal actual_checkpoint {}", pair[0]);
            eprintln!("slice65_wal actual_checkpoint {}", pair[1]);
        }
        match observed {
            Err(EngineError::ErasureIncomplete { stage, .. }) if stage == "wal_checkpoint" => {
                eprintln!("slice65_wal actual_checkpoint control=direct_rust erase_observation=typed_erasure_incomplete");
            }
            Ok(report) => {
                assert_eq!(report.nodes_excised, 1, "clean observation must excise nested node");
                eprintln!("slice65_wal actual_checkpoint control=direct_rust erase_observation=clean_completion");
            }
            other => panic!("actual checkpoint erase produced an unrecognized outcome: {other:?}"),
        }
        eprintln!("slice65_wal actual_checkpoint control=direct_rust recorded");
    }

    fn incident_ladder_long_lived_inventory(
        opened: &super::OpenedEngine,
    ) -> Result<String, &'static str> {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut snapshot = opened.engine.wal_attribution_snapshot();
        while snapshot.roles.len() < 1 + READER_POOL_SIZE + 1 + PROJECTION_WORKERS
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(5));
            snapshot = opened.engine.wal_attribution_snapshot();
        }
        if snapshot.roles.len() != 1 + READER_POOL_SIZE + 1 + PROJECTION_WORKERS
            || !opened.engine.managed_connections.exact_live(PROJECTION_WORKERS)
        {
            return Err("registry_mismatch");
        }
        if !snapshot.no_owned_snapshot
            || snapshot.roles.iter().any(|role| role.active || role.phase != "idle")
        {
            return Err("collector_not_idle");
        }
        let writer_autocommit = opened
            .engine
            .connection
            .lock()
            .map_err(|_| "writer_lock")?
            .as_ref()
            .is_some_and(Connection::is_autocommit);
        if !writer_autocommit {
            return Err("writer_not_autocommit");
        }
        let readers = opened.engine.reader_pool.wal_connection_inventory_for_test();
        if readers.len() != READER_POOL_SIZE || readers.into_iter().any(|autocommit| !autocommit) {
            return Err("reader_not_autocommit");
        }
        let runtime =
            opened.engine.projection_runtime.report_runtime_connection_inventory_for_test()?;
        let expected = BTreeSet::from([
            (WalAttributionRole::ProjectionDispatcher, 0),
            (WalAttributionRole::ProjectionWorker, 0),
            (WalAttributionRole::ProjectionWorker, 1),
        ]);
        let actual =
            runtime.iter().map(|(role, index, _)| (*role, *index)).collect::<BTreeSet<_>>();
        if actual != expected || runtime.iter().any(|(_, _, autocommit)| !autocommit) {
            return Err("runtime_not_autocommit");
        }
        let creation =
            opened.engine.managed_connections.creation_counts().ok_or("creation_audit_lock")?;
        Ok(format!(
            "writer:autocommit;readers:8-autocommit;dispatcher:autocommit;workers:2-autocommit;creation=writer:{},readers:{},dispatcher:{},workers:{},probes:{}",
            creation.0, creation.1, creation.2, creation.3, creation.4,
        ))
    }

    fn incident_ladder_runtime_probe_preflight(
        path: &Path,
        registry: &Arc<ManagedConnectionRegistry>,
    ) {
        let probe =
            RuntimeProbeConnection::open(path, registry).expect("open runtime probe preflight");
        let _: i64 = probe
            .connection()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("query runtime probe preflight");
        let lifecycle = probe.close_and_acknowledge().expect("close runtime probe preflight");
        assert_eq!(lifecycle.live, 0, "runtime probe must not remain live at preflight");
        assert_eq!(
            lifecycle.incomplete_drops, 0,
            "runtime probe preflight must retain an actual close acknowledgement"
        );
        eprintln!(
            "slice65_wal incident_ladder runtime_probe_drop_ack stage=erasure_preflight live={} actual_drops={} incomplete_drops={}",
            lifecycle.live, lifecycle.actual_drops, lifecycle.incomplete_drops,
        );
    }

    fn incident_ladder_raw_checkpoint(
        path: &Path,
        stage: &str,
        registry: &Arc<ManagedConnectionRegistry>,
        old_engine_closed: bool,
        fresh_engine_open: bool,
    ) -> super::TruncateWalReport {
        let started = Instant::now();
        let probe =
            RuntimeProbeConnection::open(path, registry).expect("open native runtime probe");
        probe.connection().busy_timeout(Duration::ZERO).expect("raw probe no wait");
        let (busy, log_frames, checkpointed_frames): (i64, i64, i64) = probe
            .connection()
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .expect("native runtime probe checkpoint");
        let lifecycle = probe.close_and_acknowledge().expect("close native runtime probe");
        assert_eq!(lifecycle.live, 0, "runtime probe must be dropped before recording {stage}");
        assert_eq!(
            lifecycle.incomplete_drops, 0,
            "runtime probe lifecycle is incomplete at {stage}"
        );
        let report = super::TruncateWalReport {
            status: if busy == 0 {
                super::TruncateWalStatus::Done
            } else {
                super::TruncateWalStatus::Busy
            },
            busy: busy.max(0) as u32,
            log_frames: log_frames.max(0) as u32,
            checkpointed_frames: checkpointed_frames.max(0) as u32,
            discarded_corrupt_wal: false,
        };
        eprintln!(
            "slice65_wal incident_ladder stage={stage} old_engine_closed={} fresh_engine_open={} elapsed_ms={} raw_busy={} raw_log_frames={} raw_checkpointed_frames={} runtime_probe_live={} runtime_probe_actual_drop={} runtime_probe_incomplete_drops={}",
            u8::from(old_engine_closed),
            u8::from(fresh_engine_open),
            started.elapsed().as_millis(),
            report.busy,
            report.log_frames,
            report.checkpointed_frames,
            lifecycle.live,
            lifecycle.actual_drops,
            lifecycle.incomplete_drops,
        );
        report
    }

    fn projection_worker_attribution_matches(
        active_roles: &[(WalAttributionRole, usize)],
        paused_worker: (WalAttributionRole, usize),
    ) -> bool {
        active_roles.iter().filter(|role| **role == paused_worker).count() == 1
            && active_roles
                .iter()
                .filter(|(role, index)| {
                    *role == WalAttributionRole::ProjectionDispatcher && *index == 0
                })
                .count()
                <= 1
            && active_roles.iter().all(|role| {
                *role == paused_worker || *role == (WalAttributionRole::ProjectionDispatcher, 0)
            })
    }

    #[test]
    fn projection_worker_attribution_accepts_concurrent_dispatcher_snapshot() {
        let paused_worker = (WalAttributionRole::ProjectionWorker, 1);
        assert!(projection_worker_attribution_matches(&[paused_worker], paused_worker));
        assert!(projection_worker_attribution_matches(
            &[(WalAttributionRole::ProjectionDispatcher, 0), paused_worker],
            paused_worker,
        ));
        assert!(!projection_worker_attribution_matches(
            &[(WalAttributionRole::ProjectionWorker, 0), paused_worker],
            paused_worker,
        ));
        assert!(!projection_worker_attribution_matches(
            &[(WalAttributionRole::Writer, 0), paused_worker],
            paused_worker,
        ));
    }

    /// Slice 65 projection-worker witness: preserve the original typed
    /// refusal, then observe post-finish connection state without retrying
    /// that erasure.
    #[cfg(all(feature = "operator", any(test, feature = "test-hooks")))]
    #[test]
    fn wal_attribution_projection_worker_typed_refusal_then_post_release_sampler_is_recorded() {
        let dir = TempDir::new().expect("temp dir");
        let opened = Engine::open_with_embedder_for_test(
            dir.path().join("wal-attribution-projection.sqlite"),
            Arc::new(Slice65ProjectionEmbedder),
        )
        .expect("open");
        opened.engine.configure_vector_kind_for_test("doc").expect("vector kind");
        let mut transaction_pause =
            opened.engine.pause_projection_worker_after_wal_transaction_for_test();
        opened
            .engine
            .write(&[PreparedWrite::Node {
                kind: "doc".to_string(),
                body: "projection transaction".to_string(),
                source_id: SourceId::new("slice65-projection-source").expect("source"),
                logical_id: Some("slice65-projection".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write");
        transaction_pause
            .wait_ready(Duration::from_secs(30))
            .expect("projection worker reaches its WAL transaction under loaded CI");
        let active = opened.engine.wal_attribution_snapshot();
        assert_eq!(
            opened.engine.wal_attribution.classification(&active, false),
            "owned_runtime_transaction"
        );
        let paused_workers = active
            .active_roles
            .iter()
            .copied()
            .filter(|(role, _)| *role == WalAttributionRole::ProjectionWorker)
            .collect::<Vec<_>>();
        assert_eq!(paused_workers.len(), 1);
        let paused_worker = paused_workers[0];
        assert!(projection_worker_attribution_matches(&active.active_roles, paused_worker));
        eprintln!("slice65_wal projection_worker_transaction_ready");
        let blocked = opened.engine.complete_erasure_at_rest("slice65-projection-checkpoint");
        let busy = opened.engine.wal_attribution_checkpoints_for_test();
        assert!(matches!(blocked, Err(EngineError::ErasureIncomplete { .. })));
        assert_eq!(busy.len(), ERASURE_WAL_TRUNCATE_ATTEMPTS as usize);
        assert!(busy.iter().all(|record| {
            record.busy
                && record.classification == "owned_runtime_transaction"
                && projection_worker_attribution_matches(&record.active_roles, paused_worker)
        }));
        eprintln!(
            "slice65_wal projection_worker_original_erase=typed_erasure_incomplete owned_busy_attempts={}",
            busy.len()
        );

        transaction_pause.release();
        opened.engine.drain(5_000).expect("projection settles");
        let runtime = opened
            .engine
            .projection_runtime
            .report_runtime_connection_inventory_for_test()
            .expect("post-finish runtime inventory");
        assert_eq!(
            runtime
                .iter()
                .find(|(role, index, _)| {
                    *role == WalAttributionRole::ProjectionWorker && *index == 0
                })
                .map(|(_, _, autocommit)| *autocommit),
            Some(true),
            "projection worker owner thread must be autocommit after finishing"
        );
        let completion = opened.engine.wal_attribution_snapshot();
        assert!(completion.no_owned_snapshot, "collector must be idle after projection finish");
        eprintln!(
            "slice65_wal projection_worker_completion_ack worker_autocommit=1 collector_roles=idle"
        );

        let inventory = opened.engine.native_state_inventory_for_test();
        let inventory_text = super::native_state_inventory_text(&inventory);
        eprintln!("slice65_wal projection_worker_native_state_inventory={inventory_text}");
        if !inventory.complete {
            eprintln!(
                "slice65_wal projection_worker_native_state_inventory=state_inventory=incomplete"
            );
        }
        assert!(inventory.complete, "post-finish native inventory: {inventory:?}");

        opened.engine.arm_binding_native_state_observation_for_test();
        let samples = opened
            .engine
            .checkpoint_at_rest_for_test()
            .expect("run bounded post-finish checkpoint sampler");
        assert!(!samples.is_empty() && samples.len() <= ERASURE_WAL_TRUNCATE_ATTEMPTS as usize);
        let state_records = opened.engine.drain_binding_native_state_observations_for_test();
        assert_eq!(state_records.len(), samples.len() * 2);
        for state in &state_records {
            eprintln!("slice65_wal projection_worker_sampler_native_state {state}");
            if !state.contains("state_inventory=complete reason=complete") {
                eprintln!(
                    "slice65_wal projection_worker_sampler_native_state state_inventory=incomplete"
                );
            }
            assert!(state.contains("state_inventory=complete reason=complete"));
        }
        let (busy, log_frames, checkpointed_frames) =
            samples.last().copied().expect("sampler result");
        eprintln!(
            "slice65_wal projection_worker_sampler_terminal outcome={} attempts={} busy={} log_frames={} checkpointed_frames={}",
            if busy { "busy" } else { "clean" },
            samples.len(),
            u8::from(busy),
            log_frames,
            checkpointed_frames,
        );
    }

    #[cfg(any(test, feature = "test-hooks"))]
    #[test]
    fn projection_transaction_pause_ready_timeout_cancels_before_worker_arrival() {
        let dir = TempDir::new().expect("temp dir");
        let opened = Engine::open_with_embedder_for_test(
            dir.path().join("projection-pause-ready-timeout.sqlite"),
            Arc::new(Slice65ProjectionEmbedder),
        )
        .expect("open");
        opened.engine.configure_vector_kind_for_test("doc").expect("vector kind");
        opened.engine.set_projection_scheduler_frozen_for_test(true);
        let mut transaction_pause =
            opened.engine.pause_projection_worker_after_wal_transaction_for_test();
        opened
            .engine
            .write(&[PreparedWrite::Node {
                kind: "doc".to_string(),
                body: "projection pause cancelled before arrival".to_string(),
                source_id: SourceId::new("projection-pause-timeout-source").expect("source"),
                logical_id: Some("projection-pause-timeout".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write");

        let timeout = Duration::from_millis(25);
        let error =
            transaction_pause.wait_ready(timeout).expect_err("frozen scheduler cannot arrive");
        assert_eq!(
            error.to_string(),
            "projection worker did not reach transaction pause within 25ms"
        );
        drop(transaction_pause);

        opened.engine.set_projection_scheduler_frozen_for_test(false);
        opened.engine.drain(5_000).expect("cancelled pause cannot strand projection drain");
        opened.engine.close().expect("cancelled pause cannot strand Engine close");
    }

    #[cfg(any(test, feature = "test-hooks"))]
    #[test]
    fn projection_transaction_pause_drop_releases_worker_after_ready() {
        let dir = TempDir::new().expect("temp dir");
        let opened = Engine::open_with_embedder_for_test(
            dir.path().join("projection-pause-drop-release.sqlite"),
            Arc::new(Slice65ProjectionEmbedder),
        )
        .expect("open");
        opened.engine.configure_vector_kind_for_test("doc").expect("vector kind");
        let mut transaction_pause =
            opened.engine.pause_projection_worker_after_wal_transaction_for_test();
        opened
            .engine
            .write(&[PreparedWrite::Node {
                kind: "doc".to_string(),
                body: "projection pause released by drop".to_string(),
                source_id: SourceId::new("projection-pause-drop-source").expect("source"),
                logical_id: Some("projection-pause-drop".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write");
        transaction_pause
            .wait_ready(Duration::from_secs(30))
            .expect("projection worker reaches its WAL transaction under loaded CI");
        drop(transaction_pause);

        opened.engine.drain(5_000).expect("Drop release cannot strand projection drain");
        opened.engine.close().expect("Drop release cannot strand Engine close");
    }

    /// 0.8.20 Slice 5a (R-20-E1, work item 2) — the registry GUARD.
    ///
    /// Introspects `sqlite_master` on a freshly migrated database and asserts
    /// that EVERY `write_cursor`-keyed table is accounted for: either it is a
    /// registered row-owned projection, or it is one of the explicitly named
    /// canonical / operational tables that are sources of truth, not shadows.
    /// A future projection table therefore cannot be added without either
    /// registering it in [`ROW_OWNED_PROJECTIONS`] (making it erasable at every
    /// maintenance site at once) or consciously failing this test.
    ///
    /// **`_fathomdb_projection_state` is allowlisted as KIND-owned** (design v5
    /// §1.1): it is keyed by `kind`, not by `write_cursor`, and holds a per-kind
    /// enqueue watermark. Erasing one row must not rewind a whole kind's
    /// watermark, so it must NEVER be deleted per-cursor. The test asserts both
    /// halves of that claim — that it carries no `write_cursor` column, and that
    /// it is absent from the row-owned registry.
    const NON_PROJECTION_CURSOR_COUNT: usize = {
        let mut count = 0;
        let mut i = 0;
        while i < fathomdb_schema::TABLE_MANIFEST.len() {
            if fathomdb_schema::TABLE_MANIFEST[i].has_non_projection_write_cursor {
                count += 1;
            }
            i += 1;
        }
        count
    };

    pub(crate) const NON_PROJECTION_CURSOR_TABLES: [&str; NON_PROJECTION_CURSOR_COUNT] = {
        let mut out = [""; NON_PROJECTION_CURSOR_COUNT];
        let mut src = 0;
        let mut dst = 0;
        while src < fathomdb_schema::TABLE_MANIFEST.len() {
            if fathomdb_schema::TABLE_MANIFEST[src].has_non_projection_write_cursor {
                out[dst] = fathomdb_schema::TABLE_MANIFEST[src].name;
                dst += 1;
            }
            src += 1;
        }
        out
    };
}
