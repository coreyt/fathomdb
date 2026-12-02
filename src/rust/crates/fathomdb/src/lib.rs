//! **FathomDB** — a local-first retrieval and graph-oriented data system for
//! application and agent workloads.
//!
//! This is the lower-level Rust engine facade. It is a thin crate that
//! re-exports the public surface of the `fathomdb-engine` runtime, so you get
//! the supported core API without depending on engine internals. For the
//! Python/TypeScript peer application surface, use `fathomdb-sdk`.
//!
//! FathomDB embeds SQLite (FTS5 + `sqlite-vec`) in your process — there is no
//! server and no sidecar. One `Engine` owns the writer thread, a reader pool,
//! the projection scheduler and (optionally) the pinned built-in BGE/Mean provider.
//! Production provider choice is Default or None; low-level trait implementations
//! and standalone CLS helpers do not grant engine admission before 1.x. Actual
//! vector verification refusal returns a typed open error and no Engine.
//!
//! # Do you want this crate?
//!
//! - **Yes**, if you want hybrid retrieval — a vector branch and an FTS5 branch
//!   fused by Reciprocal Rank Fusion — over data you also want to address by a
//!   stable identity, traverse as a graph, and be able to *delete on request*.
//! - **No**, if you want a client for a remote database, or an approximate
//!   nearest-neighbour index at very large scale: vector retrieval here is a
//!   full scan, so latency grows with corpus size.
//!
//! Related crates: `fathomdb-sdk` (the Rust application SDK), `fathomdb-cli` (the operator binary — `doctor` / `recover`),
//! `fathomdb-embedder-api` (the semver-stable embedder trait, versioned
//! independently), and `fathomdb-engine` (the runtime this crate re-exports;
//! prefer this facade).
//!
//! # Example
//!
//! ```no_run
//! use fathomdb::{Engine, PreparedWrite, SourceId};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let opened = Engine::open("./example.fdb")?;
//! let engine = opened.engine;
//!
//! engine.write(&[PreparedWrite::Node {
//!     kind: "note".into(),
//!     body: "the sky is blue".into(),
//!     // Provenance is MANDATORY — see below.
//!     source_id: SourceId::new("doc-42")?,
//!     logical_id: Some("note:sky".into()),
//!     state: Default::default(),
//!     reason: None,
//!     valid_from: None,
//!     valid_until: None,
//!     properties: None,
//! }])?;
//!
//! for hit in engine.search("sky")?.results {
//!     // `hit.id` is a typed id-space carrier, not a row number.
//!     println!("{:?} {} {}", hit.id.space, hit.id.value, hit.body);
//! }
//!
//! engine.close()?;
//! # Ok(())
//! # }
//! ```
//!
//! # Provenance is mandatory
//!
//! Every canonical node and edge carries a [`SourceId`]. This is a *type*
//! rather than a validation check on purpose: [`Engine::erase_source`] addresses
//! rows **by** their `source_id`, so a row written without one could never be
//! erased on request. [`SourceId::new`] is the only public constructor and
//! refuses an empty id and the engine's reserved `_`-prefixed namespace, which
//! makes an un-provenanced write a **compile error** rather than a runtime
//! surprise.
//!
//! Treat a `source_id` as a public identifier: it is echoed on every search hit
//! and recorded in a retention-exempt erasure-audit row, so keep personal data
//! out of it.
//!
//! # Deletion on request
//!
//! Three verbs, differing in what they address, all on the default surface:
//!
//! - [`Engine::transition`] — move a governed node between existence states
//!   (promote, soft-delete, undelete).
//! - [`Engine::purge`] — irreversibly hard-erase one governed node, addressed by
//!   its `logical_id`. Deleted-first and idempotent. There is no restore.
//! - [`Engine::erase_source`] — erase every row carrying one `source_id`,
//!   including *anonymous* rows that have no `logical_id` and that
//!   [`Engine::purge`] therefore cannot reach.
//!
//! # Feature flags
//!
//! - **default** — the *governed application surface*
//!   (`dev/interfaces/rust.md` § Governed-surface contract): recovery-name-free
//!   and raw-SQL-free at the **method** level. No method named `recover`,
//!   `restore`, `repair`, `fix` or `rebuild` resolves.
//! - **`operator`** — un-gates the operator/recovery seam (`rebuild_*`,
//!   `excise_source`, `dump_*`, `trace_source_ref`, `truncate_wal`,
//!   `verify_embedder`, `check_integrity`, `safe_export`, `recompute_mean` and
//!   their report types). `fathomdb-cli` enables it. Gating, not deletion:
//!   engine behaviour is identical with the feature on. See AC-074
//!   (`dev/acceptance.md`) and
//!   `dev/design/slice-27-fix1-operator-gate-design.md`.
//!
//! # Stability
//!
//! Pre-1.0, so **beta**: the surface may change between micro releases. The
//! governed surface is pinned by
//! `src/conformance/governed-surface-allowlist.json` and any change to it is a
//! reviewed delta, but that is a change-control promise, not a semver one.
//! Some re-exported types are `#[non_exhaustive]`; the attribute on each type
//! is authoritative. Many re-exported structs with public fields, such as
//! [`ReadView`], [`EngineConfig`], [`WriteReceipt`] and [`OpenReport`], are
//! not, so a field added to one of them is a source break.

/// Process-start administrative controls that do not require an [`Engine`].
pub mod admin {
    pub use fathomdb_engine::configure_runtime;
}

// The governed application-surface types (`dev/interfaces/rust.md` § 2a) —
// always present on the default facade.
//
// 17 original types + 7 new types from Slices 20 (G5/G6) and 35 (G4):
//   Slice 20: ComparisonOp, NodeRecord, Predicate, ScalarValue, SearchExpandResult,
//             SearchFilter, TraversalDirection
// + 2 new types from Slice 15 (G11 BYO-LLM ingest — fix-29):
//   ExtractDocument, IngestWithExtractorReceipt
// + 3 new types from 0.8.8 Slice 5 (EXP-OBS explain sidecar):
//   Explanation, QueryTrace, PerHitExplain
// + 1 new type from 0.8.20 Slice 5c (R-20-E3, erasure): SourceId — the
//   provenance newtype that replaced `source_id: Option<String>` on
//   `PreparedWrite`. It MUST be re-exported here: this crate re-exports
//   `PreparedWrite` and `Engine::write` is public, so without the constructor a
//   facade consumer could not perform a canonical write at all. Its presence is
//   also what makes the un-provenanced write a COMPILE error for facade
//   consumers rather than a runtime rejection (see `tests/ui/`).
// + 1 new type from 0.8.20 Slice 5d (R-20-E4, erasure): ExciseReport — the
//   outcome of the net-new governed `Engine::erase_source` lifecycle verb. It
//   MOVED here from the operator-gated block below: `erase_source` is governed
//   surface (an SDK-only consumer must be able to erase anonymous content it
//   wrote), so its return type cannot stay behind the CLI feature gate. The
//   operator build is unaffected — it now gets the type from this block instead.
// + 2 new types from 0.8.20 Slice 10b (R-20-RV / R-20-NV): `ReadView` — the
//   read-mode / validity selector every one of the five read verbs now takes —
//   and `BoundaryCrossing`, the return shape of `Engine::crossed_boundary_since`.
//   Threading `ReadView` as a parameter (rather than shipping five `*_with_view`
//   sibling verbs) is what keeps this delta at TWO TYPES and ZERO new verbs.
//   HITL-SIGNED 2026-07-29 (steward seq-157) — recorded in
//   `src/conformance/governed-surface-allowlist.json`.
// + 1 new type from 0.8.20 Slice 20 / 0.8.22 Slice 21 F5 (R-20-DR):
//   `DenseReadiness` — the `{unavailable, embedding, ready}` READ-METADATA
//   flag the engine hangs off `ProjectionSpec.vector` (`read.projections`
//   populates it; it is never a caller declaration). ZERO net-new commands;
//   the vocabulary was HITL-signed in steward-ledger seq-246.
// + 4 new types from 0.8.22 Slice 22 C5: `ProjectionRuntimeStatus`,
//   `ProjectionRuntimeStatusEntry`, `ProjectionRuntimeUnavailabilityReason`,
//   and `ProjectionStatusDenseReadiness` — the pure status facade for the
//   current projection runtime. Its command spelling is binding-specific;
//   these types were HITL-signed in steward-ledger seq-247.
// + 5 types and `CUDA_POOL_MAX_SIZE_MIN` from 0.8.28 Slice 31 § 15 (owner rulings Q33, Q35): the GPU
//   memory pool settings of `EngineConfig` (`CudaPoolMode`,
//   `ReleaseThreshold`, `PoolSettingSource`) and their conflict
//   (`CudaPoolSettingConflict`, `CudaPoolSettingValue`).
pub use fathomdb_engine::{
    encode_resolved_graph_evidence_v1, ActuationBatchV1, ActuationError, ActuationErrorReason,
    ActuationOperationV1, ActuationOutcomeV1, ActuationReceiptV1, ActuationRefusalReasonV1,
    ArmDegradation, ArtifactRevisionId, BoundaryCrossing, CanonicalHash, ClosureCauseV1,
    ClosureLookupV1, ClosureOperationId, ClosurePhaseV1, ClosureProofV1, ClosureRootV1,
    ClosureStatusV1, ComparisonOp, CorruptionDetail, CorruptionKind, CorruptionLocator,
    CounterSnapshot, DegradationReason, DenseReadiness, DependencyClosureError,
    DependencyClosureErrorReason, DependencyDerivedLookupV1, DependencyError,
    DependencyErrorReason, DependencyId, DependencyListV1, DependencySourceLookupV1,
    DependencyTraceDirectionV1, DependencyTraceEdgeV1, DependencyTraceErrorReasonV1,
    DependencyTraceErrorV1, DependencyTraceNodeV1, DependencyTraceRequestV1,
    DependencyTraceResultV1, EmbedderRequired, EmbeddingOperation, EmbeddingReadiness,
    EmbeddingReadinessState, Engine, EngineConfig, EngineConfigurationError, EngineError,
    EngineOpenError, EvidenceArmV1, EvidenceArtifactClassV1, EvidenceArtifactLifecycleV1,
    EvidenceContributionV1, EvidenceErrorReasonV1, EvidenceErrorV1, EvidenceGraphOriginV1,
    EvidenceProjectionOriginV1, EvidenceRefV1, EvidenceResolveManyItemV1,
    EvidenceResolveManyRequestV1, EvidenceResolveRequestV1, EvidenceSearchRequestV1,
    EvidenceSearchResultV1, EvidenceSidecarEntryV1, ExciseReport, Explanation, ExtractDocument,
    FrozenReadContextV1, FrozenReadError, FrozenReadErrorReason, GraphArmOptions,
    GraphArmSeedSource, GraphEvidenceArtifactV1, GraphEvidenceRefV1, GraphEvidenceResolveRequestV1,
    GraphEvidenceSidecarEntryV1, GraphEvidenceSidecarV1, GraphExpandRequestV1, GraphExpandResultV1,
    GraphExpansionDegradationCodeV1, GraphExpansionErrorReasonV1, GraphExpansionErrorV1,
    GraphExpansionExplanationV1, GraphOriginV1, GraphProjectionOriginV1,
    GraphProjectionReadinessV1, GraphReadContextV1, GraphReadModeV1, GraphSeedMode,
    GraphSeedSourceV1, GraphSeedV1, GraphTargetExplanationV1, GraphTargetV1, Hint, HintAction,
    HintArm, HintCause, HintMode, HintReason, IdSpace, IdSpaceKind, IngestWithExtractorReceipt,
    InitialState, LatestStateActuationV1, LifecycleActuationV1, LifecycleState,
    MutationProjectionStatusRequestV1, MutationProjectionStatusV1, NodeRecord, OpenReport,
    OpenStage, OpenedEngine, OperationalCollectionInfo, OperationalStateRecordV1, PageCursor,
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
    ScalarValue, SearchExpandResult, SearchFilter, SearchHit, SearchResult, SnippetAnchor,
    SnippetOptions, SnippetV1, SoftFallback, SoftFallbackBranch, SourceDependencyRegistrationV1,
    SourceDependencyV1, SourceId, SourceLocator, SourceRevisionId, SourceVersionId,
    StoredHeadCoverageCounts, StoredHeadCoverageFraction, StoredHeadCoverageProfile,
    StoredHeadCoverageUnavailableReason, StoredHeadCoverageV1, StructuralDegradationCodeV1,
    StructuralDependencyStateV1, StructuralInclusionStateV1, StructuralInclusionV1,
    StructuralLifecycleStateV1, StructuralProjectionOriginV1, Subscription, SyncMode,
    TraceArtifactClassV1, TraceArtifactRoleV1, TraceNodeLifecycleV1, TraceReadBoundaryV1,
    TraversalDirection, VisibilityStateV1, WriteProvenanceV1, WriteReceipt,
    EVIDENCE_RESOLVE_MANY_MAX,
};
pub use fathomdb_engine::{
    CudaPoolMode, CudaPoolSettingConflict, CudaPoolSettingValue, PoolSettingSource,
    ReleaseThreshold, CUDA_POOL_MAX_SIZE_MIN,
};
// 0.8.28 Slice 41 phase 2 (unit Q): the `EngineConfig::query_stop_words`
// setting, its refusal reason, and the default list's hash.
pub use fathomdb_engine::{
    QueryStopWords, StopWordBase, StopWordRejection, DEFAULT_STOP_WORDS_SHA256,
};

pub use fathomdb_engine::{
    CleanupResult, ErasureBlocker, ErasureLogicalState, ErasureMaintenance, ErasurePhase,
    ErasureServiceState, ErasureStatus, MaintenanceError, PhysicalErasurePolicy,
    PhysicalErasureSelector, QueueResult, WithdrawResult,
};

pub use fathomdb_engine::{BackupReport, CompactReport};
pub use fathomdb_engine::{EndpointValidationMode, WriteOptions};
pub use fathomdb_engine::{ScopePolicy, ScopePolicyError, MAX_READ_SCOPES, MAX_SCOPE_TOKEN_BYTES};

// The operator-seam report types (`dev/interfaces/rust.md` § 2b) — CLI-only,
// gated behind `operator`. The backing `Engine` methods are operator-gated in
// `fathomdb-engine`, so the default facade is recovery-clean at the method level.
//
// 0.8.20 Slice 5d keeps the count at 20 via two offsetting moves:
//   - `ExciseReport` moved OUT (up to the always-present block): it is the
//     return type of the governed `Engine::erase_source`, so it cannot sit
//     behind the CLI feature gate.
//   - `OrphanProvenanceReport` + `OrphanProvenanceSource` moved IN: the
//     `doctor orphan-provenance` diagnostic is CLI-only with no SDK parity,
//     the same posture as `dump-mutations` (Slice 34).
#[cfg(feature = "operator")]
pub use fathomdb_engine::{
    compact_offline, export_logical_archive_v2, import_logical_archive_v2,
    inspect_data_plane_integrity, migrate_37_to_38, migrate_38_to_39, migrate_to_current,
    plan_migration_chain, read_migration_history, recover_complete_erasures, recover_truncate_wal,
    restore_migration_backup, verify_export_file, CheckIntegrityOpts, CompleteErasuresReport,
    DataPlaneIntegrityBoundaryV1, DataPlaneIntegrityCheckCountV1, DataPlaneIntegrityCheckV1,
    DataPlaneIntegrityErrorReasonV1, DataPlaneIntegrityErrorV1, DataPlaneIntegrityFindingCodeV1,
    DataPlaneIntegrityFindingV1, DataPlaneIntegrityRequestV1, DataPlaneIntegrityResultV1,
    DataPlaneIntegritySeverityV1, DumpProfileReport, DumpRowCountsReport, DumpSchemaReport,
    ExciseRecordReport, Finding, ImportAutoVacuum, IntegrityReport, LogicalExportContainerKind,
    LogicalExportV2Error, LogicalExportV2ErrorCode, LogicalExportV2Options, LogicalExportV2Report,
    LogicalImportV2Options, LogicalImportV2Report, MeanRecomputeReport, MigrateError,
    MigrateErrorCode, MigratePlanReport, MigratePlanStep, MigratePreflightReport, MigrateReport,
    MigrateStepRecord, MigrationHistoryRow, OrphanProvenanceReport, OrphanProvenanceSource,
    PendingErasure, RebuildKind, RebuildReport, RestoreBackupReport, SafeExportArtifact,
    SchemaObject, Section, TableRowCount, TraceEvent, TraceReport, TruncateWalReport,
    TruncateWalStatus, VerifyEmbedderReport, VerifyEmbedderStatus, VerifyExportError,
    VerifyExportReport,
};

/// AC-074 method-level pin (Q5=BIND-RUST, Slice 27 fix-1): in a **default**
/// (operator-OFF) build the governed `fathomdb::Engine` exposes **no**
/// recovery-denylist-named method. Rust has no runtime method reflection, so the
/// guarantee is pinned by `compile_fail` doctests (the only mechanism that can
/// assert a method does *not* resolve). This module is
/// `#[cfg(not(feature = "operator"))]`, so feature-unified `--workspace` builds
/// (which turn `operator` ON via `fathomdb-cli`) correctly skip it.
///
/// `rebuild_projections` does not resolve on the default facade:
/// ```compile_fail
/// fn _no_rebuild_projections(e: &fathomdb::Engine) {
///     let _ = e.rebuild_projections();
/// }
/// ```
///
/// `rebuild_vec0` does not resolve on the default facade:
/// ```compile_fail
/// fn _no_rebuild_vec0(e: &fathomdb::Engine) {
///     let _ = e.rebuild_vec0();
/// }
/// ```
///
/// `excise_source` (operator seam) does not resolve on the default facade:
/// ```compile_fail
/// fn _no_excise(e: &fathomdb::Engine) {
///     let _ = e.excise_source("s");
/// }
/// ```
///
/// The path-scoped WAL recovery function does not resolve on the default facade:
/// ```compile_fail
/// fn _no_recover_truncate_wal(path: std::path::PathBuf) {
///     let _ = fathomdb::recover_truncate_wal(path);
/// }
/// ```
///
/// The offline Schema 37 -> 38 migration helper does not resolve on the default facade:
/// ```compile_fail
/// fn _no_migrate_37_to_38(path: std::path::PathBuf, backup_dir: std::path::PathBuf) {
///     let _ = fathomdb::migrate_37_to_38(path, backup_dir);
/// }
/// ```
///
/// The offline Schema 38 -> 39 migration helper does not resolve on the default facade:
/// ```compile_fail
/// fn _no_migrate_38_to_39(path: std::path::PathBuf, backup_dir: std::path::PathBuf) {
///     let _ = fathomdb::migrate_38_to_39(path, backup_dir);
/// }
/// ```
///
/// The standing offline multi-version migration helper does not resolve on the default facade:
/// ```compile_fail
/// fn _no_migrate_to_current(path: std::path::PathBuf, backup_dir: std::path::PathBuf) {
///     let _ = fathomdb::migrate_to_current(path, backup_dir, false);
/// }
/// ```
///
/// The streaming logical export v2 helper does not resolve on the default facade:
/// ```compile_fail
/// fn _no_export_v2(db: std::path::PathBuf, out: std::path::PathBuf) {
///     let _ = fathomdb::export_logical_archive_v2(db, out, Default::default());
/// }
/// ```
///
/// The streaming logical import v2 helper does not resolve on the default facade:
/// ```compile_fail
/// fn _no_import_v2(inp: std::path::PathBuf, db: std::path::PathBuf) {
///     let _ = fathomdb::import_logical_archive_v2(inp, db, Default::default());
/// }
/// ```
///
/// The offline migration chain planner does not resolve on the default facade:
/// ```compile_fail
/// fn _no_plan_migration_chain(db: std::path::PathBuf) {
///     let _ = fathomdb::plan_migration_chain(db);
/// }
/// ```
///
/// The offline migration history reader does not resolve on the default facade:
/// ```compile_fail
/// fn _no_read_migration_history(db: std::path::PathBuf) {
///     let _ = fathomdb::read_migration_history(db);
/// }
/// ```
///
/// The offline migration backup restore helper does not resolve on the default facade:
/// ```compile_fail
/// fn _no_restore_migration_backup(db: std::path::PathBuf, bak: std::path::PathBuf) {
///     let _ = fathomdb::restore_migration_backup(db, bak);
/// }
/// ```
///
/// The offline export verification helper does not resolve on the default facade:
/// ```compile_fail
/// fn _no_verify_export_file(path: std::path::PathBuf) {
///     let _ = fathomdb::verify_export_file(path);
/// }
/// ```
///
/// The offline compaction helper does not resolve on the default facade:
/// ```compile_fail
/// fn _no_compact_offline(db: std::path::PathBuf) {
///     let _ = fathomdb::compact_offline(db, 128);
/// }
/// ```
#[cfg(not(feature = "operator"))]
#[doc(hidden)]
pub mod governed_surface_method_absence_proof {}

/// AC-074 no-raw-SQL release-surface pin: the shipped (release) facade exposes
/// no raw-SQL method. The **canonical** guarantee is the engine's
/// `Engine::execute_for_test` gate — `cfg(any(test, feature = "test-hooks"))`,
/// so ordinary dev and release consumers cannot resolve it. The engine feature
/// is an explicit test dependency opt-in and is absent from shipped artifacts. This `#[cfg(not(debug_assertions))]`
/// module is the release-surface pin in the best-effort `no_recovery_surface.rs`
/// style; it is compiled out of debug builds, and a true no-debug-assertions doc
/// build runs the `compile_fail` below. (Plain `cargo test --release` may not
/// re-run rustdoc with debug-assertions off, so this is a documented pin backed
/// by the engine cfg-gate, not a load-bearing CI assertion.)
///
/// `execute_for_test` (raw SQL) does not resolve in a release build:
/// ```compile_fail
/// fn _no_raw_sql(e: &fathomdb::Engine) {
///     let _ = e.execute_for_test("SELECT 1");
/// }
/// ```
#[cfg(not(debug_assertions))]
#[doc(hidden)]
pub mod release_surface_raw_sql_absence_proof {}

/// Typed cause of an open-time vector verification failure; no engine is returned.
pub use fathomdb_engine::VectorVerificationFailure;
