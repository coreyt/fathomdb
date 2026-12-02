//! # fathomdb-sdk
//!
//! The FathomDB Rust application SDK. It carries the same surface as the
//! Python and TypeScript SDKs: an [`Engine`] with the governed engine
//! operations, the [`read`], [`graph`] and [`admin`] namespaces, and the
//! standalone [`rerank`] and [`embed_batch_cls`] operations. Calls are
//! synchronous and return [`Result`]; optional arguments are option structs
//! whose `Default` equals the Python/TypeScript defaults; [`Error::kind`]
//! names the shared error class. The contract and its translation rules are
//! `dev/interfaces/rust-sdk.md`.
//!
//! ```no_run
//! use fathomdb_sdk::{read, Engine, InitialState, OpenOptions, PreparedWrite, SearchOptions, SourceId};
//!
//! # fn main() -> fathomdb_sdk::Result<()> {
//! let engine = Engine::open("notes.sqlite", OpenOptions::default())?;
//! engine.write(&[PreparedWrite::Node {
//!     kind: "note".into(),
//!     body: "alpha river crossing".into(),
//!     source_id: SourceId::new("import-1").expect("valid source id"),
//!     logical_id: Some("note:1".into()),
//!     state: InitialState::Active,
//!     reason: None,
//!     valid_from: None,
//!     valid_until: None,
//!     properties: None,
//! }])?;
//! let note = read::get(&engine, "note:1", None)?;
//! let hits = engine.search("alpha", SearchOptions::default())?;
//! engine.close()?;
//! # let _ = (note, hits);
//! # Ok(())
//! # }
//! ```
//!
//! Custom embedder injection, the operator/recovery seam, raw SQL and test
//! hooks are deliberately not reachable from this crate.

mod engine;
mod error;
mod guard;
mod options;
mod standalone;

pub mod admin;
pub mod graph;
pub mod read;

pub use engine::Engine;
mod maintenance;
pub use error::{CudaErrorDetails, Error, ErrorKind, Result};
pub use fathomdb_engine::{
    CleanupResult, ErasureBlocker, ErasureLogicalState, ErasurePhase, ErasureServiceState,
    ErasureStatus, MaintenanceError, PhysicalErasurePolicy, PhysicalErasureSelector, QueueResult,
    WithdrawResult,
};
pub use maintenance::ErasureMaintenance;
pub use options::{
    FrozenSearchOptions, ListOptions, NeighborsOptions, OpenOptions, ProjectedTextSearchOptions,
    RerankOptions, SearchExpandOptions, SearchFilterArg, SearchOptions, TextSearchOptions,
};
pub use standalone::{
    context_item_from_hit, decode_round_body, embed_batch_cls, encode_round_body, pack_context,
    release_models, rerank, search_hints, snippet_for, ContextHitOptions, RerankPassage,
    RerankResult,
};

// Shared request, result and payload types: the `fathomdb` facade's
// non-operator types minus `Engine`, `OpenedEngine` and `Subscription`, plus
// the names SDK signatures and public fields need.
pub use fathomdb_embedder::{
    CudaAllocatorPath, CudaAllocatorReason, CudaAllocatorReport, CudaDeviceInfo,
    CudaLibraryRefusal, CudaLibraryRefusalReason, CudaLibraryReport, CudaVisibleDevice,
    DeviceResolution, EffectiveEmbedDevice, EffectiveRerankerDevice, EmbedDevicePolicyError,
    EmbedderEvent, GpuAllocationMeasurement, GpuAllocationWitness, ModuleLoadInit,
    ReleaseThreshold, RerankerDevicePolicyError, RerankerDeviceResolution,
};
// The GPU memory pool settings of `EngineConfig` and their conflict.
pub use fathomdb_embedder::{
    CudaPoolSettingConflict, CudaPoolSettingValue, PoolMode as CudaPoolMode, PoolSettingSource,
    CUDA_POOL_MAX_SIZE_MIN,
};
pub use fathomdb_embedder_api::{EmbedderError as RuntimeEmbedderError, EmbedderIdentity};
pub use fathomdb_engine::lifecycle::{
    Event as SubscriberEvent, EventCategory, EventSource, Phase, ProfileRecord, ProjectionStatus,
    SlowStatement, StressFailureContext, Subscriber,
};
pub use fathomdb_engine::HINT_LIMIT_CAP;
pub use fathomdb_engine::{
    ActuationBatchV1, ActuationError, ActuationErrorReason, ActuationOperationV1,
    ActuationOutcomeV1, ActuationReceiptV1, ActuationRefusalReasonV1, ArmDegradation,
    ArtifactRevisionId, BoundaryCrossing, CanonicalHash, ClosureCauseV1, ClosureLookupV1,
    ClosureOperationId, ClosurePhaseV1, ClosureProofV1, ClosureRootV1, ClosureStatusV1,
    ComparisonOp, ConsolidateAxis, ConsolidateReceipt, ContextItem, ContextOrder, ContextPack,
    ContextPackEntry, ContextPart, ContextPartEntry, ContextPolicy, ContextSource, ContextTier,
    CorruptionDetail, CorruptionKind, CorruptionLocator, CounterSnapshot, DegradationReason,
    DenseReadiness, DependencyClosureError, DependencyClosureErrorReason,
    DependencyDerivedLookupV1, DependencyError, DependencyErrorReason, DependencyId,
    DependencyListV1, DependencySourceLookupV1, DependencyTraceDirectionV1, DependencyTraceEdgeV1,
    DependencyTraceErrorReasonV1, DependencyTraceErrorV1, DependencyTraceNodeV1,
    DependencyTraceRequestV1, DependencyTraceResultV1, EmbedderRequired, EmbeddingOperation,
    EmbeddingReadiness, EmbeddingReadinessState, EngineConfig, EngineConfigurationError,
    EngineError, EngineOpenError, EvidenceArmV1, EvidenceArtifactClassV1,
    EvidenceArtifactLifecycleV1, EvidenceContributionV1, EvidenceErrorReasonV1, EvidenceErrorV1,
    EvidenceGraphOriginV1, EvidenceProjectionOriginV1, EvidenceRefV1, EvidenceResolveManyItemV1,
    EvidenceResolveManyRequestV1, EvidenceResolveRequestV1, EvidenceSearchRequestV1,
    EvidenceSearchResultV1, EvidenceSidecarEntryV1, ExciseReport as EraseReport, Explanation,
    ExtractDocument, Filter, FilterTerm, FrozenReadContextV1, FrozenReadError,
    FrozenReadErrorReason, GraphArmOptions, GraphArmSeedSource, GraphEvidenceArtifactV1,
    GraphEvidenceRefV1, GraphEvidenceResolveRequestV1, GraphEvidenceSidecarEntryV1,
    GraphEvidenceSidecarV1, GraphExpandRequestV1, GraphExpandResultV1,
    GraphExpansionDegradationCodeV1, GraphExpansionErrorReasonV1, GraphExpansionErrorV1,
    GraphExpansionExplanationV1, GraphOriginV1, GraphProjectionOriginV1,
    GraphProjectionReadinessV1, GraphReadContextV1, GraphReadModeV1, GraphSeedMode,
    GraphSeedSourceV1, GraphSeedV1, GraphTargetExplanationV1, GraphTargetV1, Hint, HintAction,
    HintArm, HintCause, HintMode, HintReason, IdSpace, IdSpaceKind, IngestWithExtractorReceipt,
    InitialState, LatestStateActuationV1, LifecycleActuationV1, LifecycleState,
    MutationProjectionStatusRequestV1, MutationProjectionStatusV1, NodeRecord, OpStoreRow,
    OpenReport, OpenStage, OperationalCollectionInfo, OperationalStateRecordV1, PageCursor,
    PageError, PageErrorReason, PageRequestV1, PageV1, PerHitExplain, Predicate, PreparedWrite,
    ProjectionDelta, ProjectionFts, ProjectionGenerationError, ProjectionGenerationErrorReason,
    ProjectionGenerationId, ProjectionGenerationOriginV1, ProjectionGenerationStatusV1,
    ProjectionReadinessV1, ProjectionRole, ProjectionRuntimeStateV1, ProjectionRuntimeStatus,
    ProjectionRuntimeStatusEntry, ProjectionRuntimeUnavailabilityReason, ProjectionSpec,
    ProjectionStatusDenseReadiness, ProjectionTarget, ProjectionVector, PropertyComparisonOp,
    PropertyEntityClass, PropertyMap, PropertyPredicate, PropertyValue, ProvenanceCompleteness,
    ProvenanceError, ProvenanceErrorReason, ProvenancedEdgeV1, ProvenancedNodeV1, QueryTrace,
    ReadContextV1, ReadView, RecoveryHint, ResolvedEvidenceV1, ResolvedGraphEvidenceV1,
    ResolvedGraphSeedV1, RuntimeConfiguration, RuntimeConfigurationError, RuntimeSqliteMode,
    ScalarValue, SearchExpandResult, SearchFacts, SearchFilter, SearchHit, SearchResult,
    SoftFallback, SoftFallbackBranch, SourceDependencyRegistrationV1, SourceDependencyV1, SourceId,
    SourceLocator, SourceRevisionId, SourceVersionId, StoredHeadCoverageCounts,
    StoredHeadCoverageFraction, StoredHeadCoverageProfile, StoredHeadCoverageUnavailableReason,
    StoredHeadCoverageV1, StructuralDegradationCodeV1, StructuralDependencyStateV1,
    StructuralInclusionStateV1, StructuralInclusionV1, StructuralLifecycleStateV1,
    StructuralProjectionOriginV1, SyncMode, TraceArtifactClassV1, TraceArtifactRoleV1,
    TraceNodeLifecycleV1, TraceReadBoundaryV1, TraversalDirection, VisibilityStateV1,
    WriteProvenanceV1, WriteReceipt, EVIDENCE_RESOLVE_MANY_MAX,
};
pub use fathomdb_engine::{BackupReport, CompactReport};
pub use fathomdb_engine::{EndpointValidationMode, WriteOptions};
pub use fathomdb_engine::{
    QueryStopWords, StopWordBase, StopWordRejection, DEFAULT_STOP_WORDS_SHA256,
};
pub use fathomdb_engine::{ScopePolicy, ScopePolicyError, MAX_READ_SCOPES, MAX_SCOPE_TOKEN_BYTES};
pub use fathomdb_engine::{SnippetAnchor, SnippetOptions, SnippetV1};
pub use fathomdb_schema::MigrationStepReport;

/// Absence proofs: each core-only route below must not resolve through
/// `fathomdb_sdk`. The first block compiles, so the `compile_fail` blocks
/// fail for the named member, not for an unrelated error.
///
/// ```
/// fn reachable(engine: &fathomdb_sdk::Engine) {
///     let _ = fathomdb_sdk::read::get(engine, "note:1", None);
/// }
/// ```
///
/// ```compile_fail,E0432
/// use fathomdb_sdk::EmbedderChoice;
/// ```
///
/// ```compile_fail,E0432
/// use fathomdb_sdk::OpenedEngine;
/// ```
///
/// ```compile_fail,E0599
/// let _ = fathomdb_sdk::Engine::open_with_choice;
/// ```
///
/// ```compile_fail,E0599
/// fn leak(engine: &fathomdb_sdk::Engine) {
///     let _ = engine.read_get("note:1", &fathomdb_sdk::ReadView::default());
/// }
/// ```
///
/// ```compile_fail,E0599
/// fn leak(engine: &fathomdb_sdk::Engine) {
///     let _ = engine.check_integrity();
/// }
/// ```
///
/// ```compile_fail,E0599
/// fn leak(engine: &fathomdb_sdk::Engine) {
///     let _ = engine.execute_for_test("SELECT 1");
/// }
/// ```
///
/// ```compile_fail,E0599
/// fn leak(engine: &fathomdb_sdk::Engine) {
///     let _ = engine.search_with_limit("alpha", 3);
/// }
/// ```
#[doc(hidden)]
pub mod core_surface_absence_proof {}

/// Typed cause of an open-time vector verification failure; no engine is returned.
pub use fathomdb_engine::VectorVerificationFailure;
