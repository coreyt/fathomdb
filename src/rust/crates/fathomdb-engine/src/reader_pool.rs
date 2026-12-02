use crate::physical_reader_admission;

#[cfg(test)]
mod diagnostic_admission_tests {
    use super::*;

    #[test]
    fn gated_data_and_full_queue_cannot_strand_diagnostic_inventory() {
        for fill_queue in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let engine = Arc::new(
                crate::Engine::open(directory.path().join("inventory.sqlite")).unwrap().engine,
            );
            let admission = engine.reader_pool.physical_admission();
            let pause = admission.pause().unwrap();
            let (ready_tx, ready_rx) = mpsc::sync_channel(1);
            let (release_tx, release_rx) = mpsc::channel();
            engine.reader_pool.hold_worker_zero_wal_snapshot_bounded(ready_tx, release_rx);
            if fill_queue {
                loop {
                    let (respond, _) = mpsc::sync_channel(1);
                    if engine.reader_pool.senders[0]
                        .try_send(ReaderRequest::WalConnectionInventory { respond })
                        .is_err()
                    {
                        break;
                    }
                }
            }
            let observer = Arc::clone(&engine);
            let (done_tx, done_rx) = mpsc::channel();
            let worker = thread::spawn(move || {
                let connections = observer.reader_pool.wal_connection_inventory_for_test();
                let native = observer.reader_pool.wal_native_state_inventory_for_test();
                done_tx.send((connections, native)).unwrap();
            });
            let observed = done_rx.recv_timeout(Duration::from_secs(3));
            let snapshot_was_gated = matches!(ready_rx.try_recv(), Err(mpsc::TryRecvError::Empty));
            // Always release the real reader and join before asserting a failed witness.
            drop(pause);
            drop(release_tx);
            worker.join().unwrap();
            engine.close().unwrap();
            assert!(snapshot_was_gated, "diagnostics must never admit the queued data snapshot");
            let (connections, native) =
                observed.expect("diagnostic reply must remain bounded behind gated data");
            assert_eq!(
                connections.len(),
                READER_POOL_SIZE - 1,
                "missing facts cannot masquerade as idle replies"
            );
            assert!(connections.into_iter().all(|idle| idle));
            assert!(matches!(native[0].reply, NativeStateReply::Timeout));
            assert!(native[1..]
                .iter()
                .all(|fact| matches!(fact.reply, NativeStateReply::Received)));
        }
    }

    #[test]
    fn delayed_real_reader_handoff_keeps_complete_autocommit_inventory() {
        let directory = tempfile::tempdir().unwrap();
        let engine = Arc::new(
            crate::Engine::open(directory.path().join("delayed-inventory.sqlite")).unwrap().engine,
        );
        let (snapshot_ready, snapshot_received) = mpsc::sync_channel(1);
        let (release, released) = mpsc::channel();
        engine.reader_pool.hold_worker_zero_wal_snapshot_bounded(snapshot_ready, released);
        let acquired = snapshot_received.recv_timeout(Duration::from_secs(1));
        let (respond, _) = mpsc::sync_channel(1);
        let actual_rendezvous_was_full = matches!(
            engine.reader_pool.senders[0]
                .try_send(ReaderRequest::WalConnectionInventory { respond }),
            Err(mpsc::TrySendError::Full(_))
        );
        let observer = Arc::clone(&engine);
        let (started, observing) = mpsc::sync_channel(0);
        let (done, received) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || {
            started.send(()).unwrap();
            done.send(observer.reader_pool.wal_connection_inventory_for_test()).unwrap();
        });
        observing.recv_timeout(Duration::from_secs(1)).unwrap();
        let early = received.recv_timeout(Duration::from_millis(50));
        let completed_while_held = early.is_ok();
        // Release the real SQLite snapshot and join before checking the RED witness.
        drop(release);
        let connections = early.or_else(|_| received.recv_timeout(Duration::from_secs(3)));
        worker.join().unwrap();
        let binding_inventory = engine.binding_connection_inventory_for_test();
        engine.close().unwrap();
        assert_eq!(acquired.unwrap(), 0);
        assert!(actual_rendezvous_was_full, "the real reader must be busy at diagnostic entry");
        assert!(!completed_while_held, "a busy reader must not be dropped from the inventory");
        assert_eq!(connections.unwrap(), vec![true; READER_POOL_SIZE]);
        let inventory = binding_inventory.unwrap();
        assert!(inventory.contains(";readers=8-autocommit;"), "{inventory}");
        assert!(inventory.contains("creation=writer:1,readers:8,dispatcher:1,"), "{inventory}");
        assert!(inventory.ends_with(",probes:0"), "{inventory}");
    }
}

/// Reader pool size. Per `dev/design/engine.md` § Writer / reader split,
/// reader connections are pooled and never serialize behind one
/// connection. AC-021 exercises 8 concurrent readers.
pub(crate) const READER_POOL_SIZE: usize = 8;

/// Thread-affine reader worker pool (Pack 6 F.0).
///
/// Per `dev/design/engine.md` § Writer / reader split, reader connections
/// must not serialize behind a single mutex. Each worker thread owns
/// exactly one read-only `Connection` for its lifetime; `Connection`
/// objects never cross thread boundaries after startup.
///
/// Dispatch is idle-first (EP-18 part A): each worker has a rendezvous
/// channel, and a request goes to the first worker, starting from a
/// lock-free round-robin cursor, that is waiting in `recv`. Only when every
/// worker is busy does the request block on the cursor's worker. There is
/// no per-worker queue, so a caller that waits does so in `send` rather
/// than behind queued work in the worker; the latency is the same.
pub(crate) struct ReaderWorkerPool {
    senders: Vec<SyncSender<ReaderRequest>>,
    handles: Mutex<Option<Vec<JoinHandle<()>>>>,
    next: AtomicUsize,
    shutdown: Arc<AtomicBool>,
    live_workers: Arc<AtomicUsize>,
    physical_admission: Arc<physical_reader_admission::PhysicalReaderAdmission>,
}

impl std::fmt::Debug for ReaderWorkerPool {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReaderWorkerPool")
            .field("worker_count", &self.senders.len())
            .field("live_workers", &self.live_workers.load(Ordering::Relaxed))
            .field("shutdown", &self.shutdown.load(Ordering::Relaxed))
            .finish()
    }
}

pub(crate) struct SearchReaderRequest {
    work: SearchReaderWork,
    respond: SyncSender<ReaderResponse>,
}

pub(crate) struct EvidenceSearchReaderRequest {
    work: SearchReaderWork,
    frozen: FrozenReadContextV1,
    include_explanation: bool,
    #[cfg(any(test, feature = "test-hooks"))]
    before_sidecar: Arc<crate::test_hooks::evidence_linearization_hooks::OwnedHook>,
    respond: SyncSender<EvidenceReaderResponse>,
}

pub(crate) struct ReadListReaderRequest {
    kind: String,
    predicates: Vec<Predicate>,
    source_types: Vec<String>,
    property_predicates: Vec<crate::properties::PropertyPredicate>,
    limit: usize,
    view: ReadView,
    respond: SyncSender<Result<Vec<NodeRecord>, crate::read::PageReaderError>>,
}

pub(crate) struct CanonicalPageReaderRequest {
    kind: String,
    frozen: FrozenReadContextV1,
    page: PageRequestV1,
    respond: SyncSender<Result<PageV1<NodeRecord>, PageReaderError>>,
}

pub(crate) struct GraphExpandReaderRequest {
    request: GraphExpandRequestV1,
    frozen_binding: Option<Box<frozen_read::FrozenReadBinding>>,
    projection_runtime_state: ProjectionRuntimeStateV1,
    evidence_authority: Option<evidence::GraphEvidenceAuthority>,
    #[cfg(feature = "test-hooks")]
    test_controls: graph_expand::GraphExpandReaderControlsForTest,
    respond: SyncSender<Result<GraphExpandResultV1, EngineError>>,
}

pub(crate) struct OperationalStateReaderRequest {
    collection: String,
    record_key: String,
    frozen: Option<FrozenReadContextV1>,
    respond: SyncSender<Result<Option<OperationalStateRecordV1>, PageReaderError>>,
}

pub(crate) struct OperationalStatePageReaderRequest {
    collection: String,
    frozen: FrozenReadContextV1,
    page: PageRequestV1,
    respond: SyncSender<Result<PageV1<OperationalStateRecordV1>, PageReaderError>>,
}

#[cfg(feature = "test-hooks")]
pub(crate) struct CanonicalPageBaselineReaderRequest {
    kind: String,
    context: FrozenReadContextV1,
    limit: usize,
    respond: SyncSender<Result<Vec<NodeRecord>, PageReaderError>>,
}

/// One request handled by exactly one reader worker. The response is
/// returned through a fresh oneshot channel so requests cannot be
/// routed to or duplicated across workers.
pub(crate) enum ReaderRequest {
    #[cfg(feature = "tc5-benchmark")]
    /// Benchmark-only direct vector pipeline. This is intentionally separate
    /// from `Search`: it has no text, fusion, graph, or CE fields.
    VectorStage {
        request: Box<tc5_benchmark::VectorStageRequest>,
        respond:
            SyncSender<Result<tc5_benchmark::VectorStageResult, tc5_benchmark::VectorStageError>>,
    },
    /// Slice 60 — property-FTS search stays on a reader-owned connection, never
    /// the writer connection. It shares the snapshot-local filter validation of
    /// the hybrid search path.
    SearchProjectedText {
        query: String,
        name: String,
        filter: Option<Box<SearchFilter>>,
        limit: usize,
        view: ReadView,
        respond: SyncSender<ProjectedTextReaderResponse>,
    },
    Search(Box<SearchReaderRequest>),
    /// Slice 50 — opt-in evidence capture uses the same search algorithm but a
    /// distinct response channel and compile-time capture strategy. Ordinary
    /// search therefore carries no evidence branch or allocation.
    SearchEvidence(Box<EvidenceSearchReaderRequest>),
    /// Slice 30 (G2) — active-only point lookup by `logical_id`. Returns one
    /// slot per requested id, in request order, `None` where no active row
    /// carries that id. Its own typed `respond` channel keeps the `Search`
    /// `ReaderResponse` byte-identical (no Search regression).
    GetById {
        logical_ids: Vec<String>,
        /// R-20-RV — the read view this lookup runs under. `ReadView::default()`
        /// is the strict (pre-slice) view.
        view: ReadView,
        respond: SyncSender<rusqlite::Result<Vec<Option<NodeRecord>>>>,
    },
    /// Slice 30 (G3) — paginated op-store read-back over `operational_mutations`
    /// for a `collection`, `ORDER BY id`, with a MANDATORY (already-clamped)
    /// limit + optional after-id cursor.
    ReadCollection {
        collection: String,
        after_id: Option<i64>,
        limit: usize,
        respond: SyncSender<rusqlite::Result<Vec<OpStoreRow>>>,
    },
    /// 0.8.31 Slice 20 — list registered operational collections (`name ASC`).
    ReadOperationalCollections {
        respond: SyncSender<rusqlite::Result<Vec<crate::properties::OperationalCollectionInfo>>>,
    },
    /// 0.8.31 Slice 20 — point lookup of one registered operational collection.
    ReadOperationalCollection {
        name: String,
        respond: SyncSender<rusqlite::Result<Option<crate::properties::OperationalCollectionInfo>>>,
    },
    VisibilityState {
        respond: SyncSender<Result<VisibilityStateV1, crate::errors::EngineError>>,
    },
    /// 0.8.34 Slice 40 (`PR-03` Phase A) — execute `VACUUM INTO ?1` on a pooled
    /// WAL reader connection with an RAII `query_only` restore guard and
    /// profile suppression so hot backup never acquires the writer mutex.
    VacuumInto {
        target_path: std::path::PathBuf,
        respond: SyncSender<Result<(), crate::errors::EngineError>>,
    },
    /// Slice 35 (G4) — list active canonical nodes of a `kind`, filtered by
    /// zero or more `Predicate`s (AND-combined), up to `limit` rows.
    /// Path validation already happened at `Predicate` construction time;
    /// the worker only compiles + executes parameterized SQL.
    ReadList(Box<ReadListReaderRequest>),
    ReadCanonicalPage(Box<CanonicalPageReaderRequest>),
    ReadOperationalState(Box<OperationalStateReaderRequest>),
    ReadOperationalStatePage(Box<OperationalStatePageReaderRequest>),
    #[cfg(feature = "test-hooks")]
    ReadCanonicalPageBaseline(Box<CanonicalPageBaselineReaderRequest>),
    /// Slice 20 (G5) — bounded BFS from a single root node over
    /// `canonical_edges`. Returns the set of reachable nodes (excluding the
    /// root) within `depth` hops, limited to the hard cap 50.
    GraphNeighbors {
        root_logical_id: String,
        depth: u32,
        direction: TraversalDirection,
        /// R-20-RV — the read view applied at EVERY node position of the BFS
        /// CTE (anchor, recursive join, final projection), for every direction.
        view: ReadView,
        respond: SyncSender<rusqlite::Result<Vec<NodeRecord>>>,
    },
    GraphExpand(Box<GraphExpandReaderRequest>),
    /// 0.8.20 Slice 10b (R-20-NV) — nodes that crossed a validity boundary in
    /// `(since, view-instant]`.
    CrossedBoundarySince {
        since: i64,
        view: ReadView,
        respond: SyncSender<rusqlite::Result<Vec<BoundaryCrossing>>>,
    },
    /// Slice 20 (G6) — compose the previous search result with BFS expansion.
    /// Resolves search hit `write_cursor`s to `logical_id`s, runs G5 traversal
    /// for each root, deduplicates, and returns a `SearchExpandResult`.
    SearchExpand {
        search_hits: Vec<SearchHit>,
        depth: u32,
        view: ReadView,
        filter: Option<Box<SearchFilter>>,
        frozen_binding: Option<Box<frozen_read::FrozenReadBinding>>,
        frozen_context: Option<Box<frozen_read::ReadContextV1>>,
        respond: SyncSender<Result<SearchExpandResult, graph_expand::SearchExpandHandlerError>>,
    },
    /// Slice 20 test seam — run `EXPLAIN QUERY PLAN` on the BFS CTE SQL for
    /// the given root/depth/direction and return the plan detail lines.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    ExplainGraphNeighbors {
        root_logical_id: String,
        depth: u32,
        direction: TraversalDirection,
        respond: SyncSender<rusqlite::Result<Vec<String>>>,
    },
    Shutdown,
    /// Pack 6.G G.1 — test-only request that asks a worker to read its
    /// own connection's `SQLITE_DBSTATUS_LOOKASIDE_USED` and return the
    /// high-water mark (`hiwtr` out-param). Used solely by the integration
    /// test that asserts post-warmup lookaside slots were consumed; not
    /// on any production path.
    #[cfg(any(test, feature = "test-hooks"))]
    LookasideStatus {
        respond: SyncSender<i32>,
    },
    /// Pack 6.G G.3.5 — test-only request that asks a worker to read
    /// `SQLITE_DBSTATUS_CACHE_HIT`, `_CACHE_MISS`, and `_CACHE_USED`
    /// off its own connection and return them as `(hit, miss, used_bytes)`.
    /// `snapshot_label` is opaque to the worker; the caller uses it to
    /// distinguish pre/post snapshots in its own bookkeeping.
    #[cfg(any(test, feature = "test-hooks"))]
    CacheStatus {
        snapshot_label: String,
        respond: SyncSender<(String, i32, i32, i32)>,
    },
    /// OPP-12 Phase-1 (0.8.19 Slice 10, design §3 gap-4) — test-only request
    /// that asks a worker to read its own connection's `PRAGMA secure_delete`
    /// and return it (`0`/`1`). Used solely by the gap-4 test that asserts the
    /// standing secure_delete flag is ON at EVERY open, not just the writer.
    #[cfg(any(test, feature = "test-hooks"))]
    SecureDeleteStatus {
        respond: SyncSender<i64>,
    },
    /// Slice 65 test-only real SQLite control. The worker opens a deferred
    /// transaction, executes a query to acquire its WAL snapshot, reports the
    /// rendezvous, and holds the snapshot until released. It is never compiled
    /// into a release SDK artifact.
    #[cfg(any(test, feature = "test-hooks"))]
    #[allow(dead_code)]
    HoldWalSnapshot {
        snapshot_ready: Arc<Barrier>,
        release: Arc<Barrier>,
    },
    /// Slice 80 test-only variant with bounded/disconnect-safe release. The
    /// sender dropping is cancellation, so a failed test cannot strand close.
    #[cfg(any(test, feature = "test-hooks"))]
    HoldWalSnapshotBounded {
        snapshot_ready: SyncSender<usize>,
        release: Receiver<()>,
    },
    /// Slice 65 follow-on: the acknowledgement fires only after SQLite has
    /// completed `COMMIT` and the collector has returned to idle. This is a
    /// private test diagnostic, not a release signal or SDK synchronization
    /// surface.
    #[cfg(test)]
    HoldWalSnapshotWithCommitAck {
        snapshot_ready: Arc<Barrier>,
        release: Arc<Barrier>,
        committed: Arc<Barrier>,
    },
    /// Slice 65 follow-on: reports this reader's direct SQLite transaction
    /// state for the private complete-connection inventory.
    #[cfg(any(test, feature = "test-hooks"))]
    WalConnectionInventory {
        respond: SyncSender<bool>,
    },
    /// Slice 65 N23-WAL-BINDING-NATIVE-STATE: report direct SQLite state
    /// from the thread that owns this reader connection. The reply carries no
    /// SQL, path, request, or user data.
    #[cfg(any(test, feature = "test-hooks"))]
    WalNativeStateInventory {
        respond: SyncSender<NativeConnectionStateFact>,
    },
}

impl ReaderRequest {
    #[cfg(feature = "tc5-benchmark")]
    pub(crate) fn vector_stage(
        request: tc5_benchmark::VectorStageRequest,
        respond: SyncSender<
            Result<tc5_benchmark::VectorStageResult, tc5_benchmark::VectorStageError>,
        >,
    ) -> Self {
        Self::VectorStage { request: Box::new(request), respond }
    }

    pub(crate) fn projected_text(
        query: String,
        name: String,
        filter: Option<SearchFilter>,
        limit: usize,
        view: ReadView,
        respond: SyncSender<ProjectedTextReaderResponse>,
    ) -> Self {
        Self::SearchProjectedText {
            query,
            name,
            filter: filter.map(Box::new),
            limit,
            view,
            respond,
        }
    }

    pub(crate) fn search(work: SearchReaderWork, respond: SyncSender<ReaderResponse>) -> Self {
        Self::Search(Box::new(SearchReaderRequest { work, respond }))
    }

    pub(crate) fn search_evidence(
        work: SearchReaderWork,
        frozen: FrozenReadContextV1,
        include_explanation: bool,
        #[cfg(any(test, feature = "test-hooks"))] before_sidecar: Arc<
            crate::test_hooks::evidence_linearization_hooks::OwnedHook,
        >,
        respond: SyncSender<EvidenceReaderResponse>,
    ) -> Self {
        Self::SearchEvidence(Box::new(EvidenceSearchReaderRequest {
            work,
            frozen,
            include_explanation,
            #[cfg(any(test, feature = "test-hooks"))]
            before_sidecar,
            respond,
        }))
    }

    pub(crate) fn get_by_id(
        logical_ids: Vec<String>,
        view: ReadView,
        respond: SyncSender<rusqlite::Result<Vec<Option<NodeRecord>>>>,
    ) -> Self {
        Self::GetById { logical_ids, view, respond }
    }

    pub(crate) fn read_collection(
        collection: String,
        after_id: Option<i64>,
        limit: usize,
        respond: SyncSender<rusqlite::Result<Vec<OpStoreRow>>>,
    ) -> Self {
        Self::ReadCollection { collection, after_id, limit, respond }
    }

    pub(crate) fn read_operational_collections(
        respond: SyncSender<rusqlite::Result<Vec<crate::properties::OperationalCollectionInfo>>>,
    ) -> Self {
        Self::ReadOperationalCollections { respond }
    }

    pub(crate) fn read_operational_collection_info(
        name: String,
        respond: SyncSender<rusqlite::Result<Option<crate::properties::OperationalCollectionInfo>>>,
    ) -> Self {
        Self::ReadOperationalCollection { name, respond }
    }

    pub(crate) fn visibility_state(
        respond: SyncSender<Result<VisibilityStateV1, crate::errors::EngineError>>,
    ) -> Self {
        Self::VisibilityState { respond }
    }

    pub(crate) fn read_list(
        kind: String,
        predicates: Vec<Predicate>,
        source_types: Vec<String>,
        property_predicates: Vec<crate::properties::PropertyPredicate>,
        limit: usize,
        view: ReadView,
        respond: SyncSender<Result<Vec<NodeRecord>, crate::read::PageReaderError>>,
    ) -> Self {
        Self::ReadList(Box::new(ReadListReaderRequest {
            kind,
            predicates,
            source_types,
            property_predicates,
            limit,
            view,
            respond,
        }))
    }

    pub(crate) fn canonical_page(
        kind: String,
        frozen: FrozenReadContextV1,
        page: PageRequestV1,
        respond: SyncSender<Result<PageV1<NodeRecord>, PageReaderError>>,
    ) -> Self {
        Self::ReadCanonicalPage(Box::new(CanonicalPageReaderRequest {
            kind,
            frozen,
            page,
            respond,
        }))
    }

    pub(crate) fn operational_state(
        collection: String,
        record_key: String,
        frozen: Option<FrozenReadContextV1>,
        respond: SyncSender<Result<Option<OperationalStateRecordV1>, PageReaderError>>,
    ) -> Self {
        Self::ReadOperationalState(Box::new(OperationalStateReaderRequest {
            collection,
            record_key,
            frozen,
            respond,
        }))
    }

    pub(crate) fn operational_state_page(
        collection: String,
        frozen: FrozenReadContextV1,
        page: PageRequestV1,
        respond: SyncSender<Result<PageV1<OperationalStateRecordV1>, PageReaderError>>,
    ) -> Self {
        Self::ReadOperationalStatePage(Box::new(OperationalStatePageReaderRequest {
            collection,
            frozen,
            page,
            respond,
        }))
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn canonical_page_baseline(
        kind: String,
        context: FrozenReadContextV1,
        limit: usize,
        respond: SyncSender<Result<Vec<NodeRecord>, PageReaderError>>,
    ) -> Self {
        Self::ReadCanonicalPageBaseline(Box::new(CanonicalPageBaselineReaderRequest {
            kind,
            context,
            limit,
            respond,
        }))
    }

    pub(crate) fn graph_neighbors(
        root_logical_id: String,
        depth: u32,
        direction: TraversalDirection,
        view: ReadView,
        respond: SyncSender<rusqlite::Result<Vec<NodeRecord>>>,
    ) -> Self {
        Self::GraphNeighbors { root_logical_id, depth, direction, view, respond }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn graph_expand(
        request: GraphExpandRequestV1,
        frozen_binding: Option<Box<frozen_read::FrozenReadBinding>>,
        projection_runtime_state: ProjectionRuntimeStateV1,
        evidence_authority: Option<evidence::GraphEvidenceAuthority>,
        #[cfg(feature = "test-hooks")]
        test_controls: graph_expand::GraphExpandReaderControlsForTest,
        respond: SyncSender<Result<GraphExpandResultV1, EngineError>>,
    ) -> Self {
        Self::GraphExpand(Box::new(GraphExpandReaderRequest {
            request,
            frozen_binding,
            projection_runtime_state,
            evidence_authority,
            #[cfg(feature = "test-hooks")]
            test_controls,
            respond,
        }))
    }

    pub(crate) fn crossed_boundary_since(
        since: i64,
        view: ReadView,
        respond: SyncSender<rusqlite::Result<Vec<BoundaryCrossing>>>,
    ) -> Self {
        Self::CrossedBoundarySince { since, view, respond }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn search_expand(
        search_hits: Vec<SearchHit>,
        depth: u32,
        view: ReadView,
        filter: Option<SearchFilter>,
        frozen_binding: Option<frozen_read::FrozenReadBinding>,
        frozen_context: Option<frozen_read::ReadContextV1>,
        respond: SyncSender<Result<SearchExpandResult, graph_expand::SearchExpandHandlerError>>,
    ) -> Self {
        Self::SearchExpand {
            search_hits,
            depth,
            view,
            filter: filter.map(Box::new),
            frozen_binding: frozen_binding.map(Box::new),
            frozen_context: frozen_context.map(Box::new),
            respond,
        }
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn explain_graph_neighbors(
        root_logical_id: String,
        depth: u32,
        direction: TraversalDirection,
        respond: SyncSender<rusqlite::Result<Vec<String>>>,
    ) -> Self {
        Self::ExplainGraphNeighbors { root_logical_id, depth, direction, respond }
    }
}

// G0 Phase-2: the Search response carries a 4th element — the graph-arm frontier
// meter (`GraphFrontierStats`). It rides the internal channel but is dropped before
// `SearchResult` is built (kept OFF the governed surface); the
// `_graph_frontier_stats_for_test` seam captures it. Default (all-zero) on non-graph paths.
// 0.8.8 EXP-OBS (Slice 5): the Search response carries a 5th element — the opt-in
// retrieval `Explanation` (`None` on every default `explain=false` path; `Some`
// only on the `search_explained` path). Like the `GraphFrontierStats` 4th element
// it rides the internal channel as a side-channel; unlike it, the explanation IS
// surfaced (onto `SearchResult.explanation`) when requested.
pub(crate) type ReaderResponse = Result<
    (
        u64,
        Option<SoftFallback>,
        Vec<SearchHit>,
        GraphFrontierStats,
        Option<Explanation>,
        Option<SearchExpandResult>,
        Vec<ArmDegradation>,
        Option<Vec<SnippetV1>>,
    ),
    SearchReaderError,
>;

pub(crate) type EvidenceReaderResponse = Result<EvidenceSearchResultV1, SearchReaderError>;

/// Pack 6.G G.3.5 — per-worker cache-pressure snapshot. Carried only on
/// the test-only `CacheStatus` broadcast path and the test accessor;
/// not part of the public 0.6.0 surface.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct CacheStatusReply {
    pub worker_idx: usize,
    pub snapshot_label: String,
    pub cache_hit: i32,
    pub cache_miss: i32,
    pub cache_used_bytes: i32,
}

/// Per-worker channel capacity. Zero makes each channel a rendezvous, so a
/// non-blocking send succeeds only when that worker is waiting in `recv`:
/// the idle test that dispatch relies on, without a runtime mutex.
const READER_WORKER_CHANNEL_CAPACITY: usize = 0;

#[allow(clippy::too_many_arguments)]
fn reader_worker_loop(
    mut connection: Connection,
    rx: Receiver<ReaderRequest>,
    live_workers: Arc<AtomicUsize>,
    shutdown: Arc<AtomicBool>,
    worker_idx: usize,
    wal_attribution: Arc<WalAttributionCollector>,
    stop_words: Arc<StopWordSet>,
    scope: crate::scope::ScopePredicate,
    status_cache: Arc<crate::projection_generation::ProjectionGenerationStatusCache>,
    ready: SyncSender<()>,
    physical_admission: Arc<physical_reader_admission::PhysicalReaderAdmission>,
    #[cfg(any(test, feature = "test-hooks"))] managed_connections: Arc<ManagedConnectionRegistry>,
) {
    connection.set_prepared_statement_cache_capacity(24);
    let mut default_scope_cache = crate::scope::DefaultScopeCache::default();
    #[cfg(any(test, feature = "test-hooks"))]
    let _connection_registration =
        managed_connections.register(WalAttributionRole::ReaderWorker, worker_idx);
    wal_attribution.register(WalAttributionRole::ReaderWorker, worker_idx);
    let _ = status_cache.observe_reader_startup(
        &connection,
        crate::projection_generation::StatusCacheConnectionSlot::ReaderWorker(worker_idx),
    );
    live_workers.fetch_add(1, Ordering::SeqCst);
    ready.send(()).expect("reader worker startup receiver must remain live");
    // Drop guard so the live counter decrements even on panic.
    struct LiveGuard(Arc<AtomicUsize>);
    impl Drop for LiveGuard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let _guard = LiveGuard(live_workers);

    while let Ok(request) = rx.recv() {
        if shutdown.load(Ordering::Acquire) {
            break;
        }
        // Connection metadata does not open a snapshot and must remain observable
        // while a checkpoint owns the data-reader barrier.
        let mut physical_read = match &request {
            ReaderRequest::Shutdown => None,
            #[cfg(any(test, feature = "test-hooks"))]
            ReaderRequest::WalConnectionInventory { .. }
            | ReaderRequest::WalNativeStateInventory { .. } => None,
            _ => Some(physical_admission.enter()),
        };
        match request {
            ReaderRequest::Shutdown => break,
            #[cfg(feature = "tc5-benchmark")]
            ReaderRequest::VectorStage { request, respond } => {
                let result = tc5_benchmark::read_vector_stage_in_tx(&mut connection, *request);
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::SearchProjectedText { query, name, filter, limit, view, respond } => {
                let result = read_projected_text_in_tx(
                    &mut connection,
                    &query,
                    &name,
                    filter.as_deref(),
                    limit,
                    view,
                    &scope,
                    &stop_words,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::Search(request) => {
                let SearchReaderRequest { work, respond } = *request;
                #[cfg(feature = "tc5-benchmark")]
                tc5_benchmark::record_search_route();
                #[cfg(feature = "test-hooks")]
                let owner = work.d27_owner.clone();
                let search = || {
                    read_search_work_in_tx(
                        &mut connection,
                        &mut default_scope_cache,
                        work,
                        NoEvidenceCapture,
                        &scope,
                        &stop_words,
                        &status_cache,
                        crate::projection_generation::StatusCacheConnectionSlot::ReaderWorker(
                            worker_idx,
                        ),
                        &wal_attribution,
                        worker_idx,
                    )
                };
                #[cfg(feature = "test-hooks")]
                let result = crate::embed_dispatch::d27_observation::with_owner(owner, search);
                #[cfg(not(feature = "test-hooks"))]
                let result = search();
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                // Receiver may have been dropped if the caller went
                // away; nothing to do in that case.
                let _ = respond.send(result);
            }
            ReaderRequest::SearchEvidence(request) => {
                let EvidenceSearchReaderRequest {
                    work,
                    frozen,
                    include_explanation,
                    #[cfg(any(test, feature = "test-hooks"))]
                    before_sidecar,
                    respond,
                } = *request;
                let result = read_search_work_in_tx(
                    &mut connection,
                    &mut default_scope_cache,
                    work,
                    EvidenceCapture::new(
                        frozen,
                        include_explanation,
                        #[cfg(any(test, feature = "test-hooks"))]
                        before_sidecar,
                    ),
                    &scope,
                    &stop_words,
                    &status_cache,
                    crate::projection_generation::StatusCacheConnectionSlot::ReaderWorker(
                        worker_idx,
                    ),
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::GetById { logical_ids, view, respond } => {
                let result = read_get_by_id_in_tx(
                    &mut connection,
                    &logical_ids,
                    &view,
                    &scope,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::ReadCollection { collection, after_id, limit, respond } => {
                let result = read_collection_in_tx(
                    &mut connection,
                    &collection,
                    after_id,
                    limit,
                    &scope,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::ReadOperationalCollections { respond } => {
                let result = read_operational_collections_in_tx(
                    &mut connection,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::ReadOperationalCollection { name, respond } => {
                let result = read_operational_collection_in_tx(
                    &mut connection,
                    &name,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::VisibilityState { respond } => {
                let result =
                    read_visibility_state_in_tx(&mut connection, &wal_attribution, worker_idx);
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::VacuumInto { target_path, respond } => {
                struct QueryOnlyRestoreGuard<'a>(&'a Connection);
                impl Drop for QueryOnlyRestoreGuard<'_> {
                    fn drop(&mut self) {
                        let _ = self.0.pragma_update(None, "query_only", "ON");
                    }
                }
                let result = (|| -> Result<(), crate::errors::EngineError> {
                    wal_attribution.set(
                        WalAttributionRole::ReaderWorker,
                        worker_idx,
                        true,
                        "vacuum_into",
                    );
                    let _query_only_guard = QueryOnlyRestoreGuard(&connection);
                    connection
                        .pragma_update(None, "query_only", "OFF")
                        .map_err(|_| crate::errors::EngineError::Storage)?;
                    let normalized = crate::connection_runtime::sqlite_runtime_path(&target_path);
                    let target_str =
                        normalized.to_str().ok_or(crate::errors::EngineError::Storage)?;
                    crate::connection_runtime::internal_debt_probe(|| {
                        connection.execute("VACUUM INTO ?1", rusqlite::params![target_str])
                    })
                    .map_err(|_| crate::errors::EngineError::Storage)?;
                    if !connection.is_autocommit() {
                        let _ = connection.execute_batch("ROLLBACK");
                    }
                    Ok(())
                })();
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::ReadList(request) => {
                let result = read_list_in_tx(
                    &mut connection,
                    crate::read::ReadListQuery {
                        kind: &request.kind,
                        predicates: &request.predicates,
                        source_types: &request.source_types,
                        property_predicates: &request.property_predicates,
                        limit: request.limit,
                        view: &request.view,
                        scope: &scope,
                    },
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = request.respond.send(result);
            }
            ReaderRequest::ReadCanonicalPage(request) => {
                let result = read_canonical_page_in_tx(
                    &mut connection,
                    &request.kind,
                    &request.frozen,
                    &request.page,
                    &scope,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = request.respond.send(result);
            }
            ReaderRequest::ReadOperationalState(request) => {
                let result = read_operational_state_in_tx(
                    &mut connection,
                    &request.collection,
                    &request.record_key,
                    request.frozen.as_ref(),
                    &scope,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = request.respond.send(result);
            }
            ReaderRequest::ReadOperationalStatePage(request) => {
                let result = read_operational_state_page_in_tx(
                    &mut connection,
                    &request.collection,
                    &request.frozen,
                    &request.page,
                    &scope,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = request.respond.send(result);
            }
            #[cfg(feature = "test-hooks")]
            ReaderRequest::ReadCanonicalPageBaseline(request) => {
                let result = read_canonical_page_baseline_in_tx(
                    &mut connection,
                    &request.kind,
                    &request.context,
                    request.limit,
                    &scope,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = request.respond.send(result);
            }
            ReaderRequest::GraphNeighbors { root_logical_id, depth, direction, view, respond } => {
                let result = graph_neighbors_in_tx(
                    &mut connection,
                    &root_logical_id,
                    depth,
                    direction,
                    &view,
                    &scope,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::GraphExpand(request) => {
                #[cfg(feature = "test-hooks")]
                if request.test_controls.count_sql_statements {
                    connection
                        .trace_v2(
                            rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
                            Some(graph_expand::count_graph_expand_sql_statement),
                        )
                        .expect("install the graph-expand SQL statement counter");
                }
                let result = graph_expand::read_graph_expand_with_stop_words_in_tx(
                    &mut connection,
                    &request.request,
                    &scope,
                    request.frozen_binding.as_deref(),
                    request.projection_runtime_state,
                    request.evidence_authority.as_ref(),
                    #[cfg(feature = "test-hooks")]
                    &request.test_controls,
                    &stop_words,
                    &status_cache,
                    crate::projection_generation::StatusCacheConnectionSlot::ReaderWorker(
                        worker_idx,
                    ),
                    &wal_attribution,
                    worker_idx,
                );
                #[cfg(feature = "test-hooks")]
                if request.test_controls.count_sql_statements {
                    connection
                        .trace_v2(
                            rusqlite::trace::TraceEventCodes::empty(),
                            None::<fn(rusqlite::trace::TraceEvent<'_>)>,
                        )
                        .expect("clear the graph-expand SQL statement counter");
                }
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = request.respond.send(result);
            }
            ReaderRequest::CrossedBoundarySince { since, view, respond } => {
                let result = crossed_boundary_since_in_tx(
                    &mut connection,
                    since,
                    &view,
                    &scope,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            ReaderRequest::SearchExpand {
                search_hits,
                depth,
                view,
                filter,
                frozen_binding,
                frozen_context,
                respond,
            } => {
                let result = search_expand_in_tx(
                    &mut connection,
                    &search_hits,
                    depth,
                    view,
                    filter.as_deref(),
                    &scope,
                    frozen_binding.as_deref(),
                    frozen_context.as_deref(),
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            #[cfg(any(test, feature = "test-hooks"))]
            ReaderRequest::ExplainGraphNeighbors { root_logical_id, depth, direction, respond } => {
                let result = explain_graph_neighbors_in_tx(
                    &mut connection,
                    &root_logical_id,
                    depth,
                    direction,
                    &scope,
                    &wal_attribution,
                    worker_idx,
                );
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                let _ = respond.send(result);
            }
            #[cfg(any(test, feature = "test-hooks"))]
            ReaderRequest::LookasideStatus { respond } => {
                let _ = respond.send(read_lookaside_used_hiwtr(&connection));
            }
            #[cfg(any(test, feature = "test-hooks"))]
            ReaderRequest::CacheStatus { snapshot_label, respond } => {
                let (hit, miss, used) = read_cache_status(&connection);
                let _ = respond.send((snapshot_label, hit, miss, used));
            }
            #[cfg(any(test, feature = "test-hooks"))]
            ReaderRequest::SecureDeleteStatus { respond } => {
                let value: i64 =
                    connection.query_row("PRAGMA secure_delete", [], |r| r.get(0)).unwrap_or(-1);
                let _ = respond.send(value);
            }
            #[cfg(any(test, feature = "test-hooks"))]
            ReaderRequest::HoldWalSnapshot { snapshot_ready, release } => {
                connection.execute_batch("BEGIN DEFERRED").expect("begin reader transaction");
                let _: i64 = connection
                    .query_row("SELECT COUNT(*) FROM canonical_nodes", [], |row| row.get(0))
                    .expect("acquire real reader snapshot");
                wal_attribution.set(
                    WalAttributionRole::ReaderWorker,
                    worker_idx,
                    true,
                    "snapshot_acquired",
                );
                snapshot_ready.wait();
                release.wait();
                connection.execute_batch("COMMIT").expect("release reader snapshot");
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
            }
            #[cfg(any(test, feature = "test-hooks"))]
            ReaderRequest::HoldWalSnapshotBounded { snapshot_ready, release } => {
                connection.execute_batch("BEGIN DEFERRED").expect("begin reader transaction");
                let _: i64 = connection
                    .query_row("SELECT COUNT(*) FROM canonical_nodes", [], |row| row.get(0))
                    .expect("acquire real reader snapshot");
                wal_attribution.set(
                    WalAttributionRole::ReaderWorker,
                    worker_idx,
                    true,
                    "snapshot_acquired",
                );
                let _ = snapshot_ready.send(worker_idx);
                let _ = release.recv_timeout(Duration::from_secs(5));
                connection.execute_batch("COMMIT").expect("release reader snapshot");
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
            }
            #[cfg(test)]
            ReaderRequest::HoldWalSnapshotWithCommitAck { snapshot_ready, release, committed } => {
                connection.execute_batch("BEGIN DEFERRED").expect("begin reader transaction");
                let _: i64 = connection
                    .query_row("SELECT COUNT(*) FROM canonical_nodes", [], |row| row.get(0))
                    .expect("acquire real reader snapshot");
                wal_attribution.set(
                    WalAttributionRole::ReaderWorker,
                    worker_idx,
                    true,
                    "snapshot_acquired",
                );
                snapshot_ready.wait();
                release.wait();
                connection.execute_batch("COMMIT").expect("release reader snapshot");
                finish_reader_request(
                    &connection,
                    &wal_attribution,
                    worker_idx,
                    physical_read.take(),
                );
                committed.wait();
            }
            #[cfg(any(test, feature = "test-hooks"))]
            ReaderRequest::WalConnectionInventory { respond } => {
                let _ = respond.send(connection.is_autocommit());
            }
            #[cfg(any(test, feature = "test-hooks"))]
            ReaderRequest::WalNativeStateInventory { respond } => {
                let _ = respond.send(native_connection_state_for_test(
                    &connection,
                    WalAttributionRole::ReaderWorker,
                    worker_idx,
                ));
            }
        }
    }

    // Per `dev/design/engine.md` § Close path, uninstall the profile
    // callback before dropping the connection so SQLite cannot fire
    // one last callback against a `ProfileContext` whose Box is about
    // to free.
    uninstall_profile_callback(&connection);
    drop(connection);
}

/// Finish an attributed reader request after every helper-local SQLite value
/// (including its transaction) has dropped and before its caller can observe
/// the response. Keeping this at the response handoff, rather than at the
/// worker-loop tail, makes the collector represent live SQLite state rather
/// than channel scheduling.
fn finish_reader_request(
    connection: &Connection,
    wal_attribution: &WalAttributionCollector,
    worker_idx: usize,
    physical_read: Option<physical_reader_admission::PhysicalRead<'_>>,
) {
    wal_attribution.set(WalAttributionRole::ReaderWorker, worker_idx, false, "completed");
    wal_attribution.set(WalAttributionRole::ReaderWorker, worker_idx, false, "idle");
    drop(physical_read);
    #[cfg(test)]
    wal_attribution.fire_reader_handoff_pause();
    #[cfg(any(test, feature = "test-hooks"))]
    wal_attribution.fire_reader_completion_pause(connection.is_autocommit());
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = connection;
}

/// Read the high-water-mark for `SQLITE_DBSTATUS_LOOKASIDE_USED` on
/// `connection`. The `current` out-param is the live checked-out slot
/// count and decays as transactions finalize, so it is unreliable as
/// post-warmup evidence. The `hiwtr` out-param latches the largest
/// observed `current` value since the last reset and is the right
/// signal that lookaside was honored at any point on this connection.
/// Reset flag is `0` so reading does not clear the high-water mark.
#[cfg(any(test, feature = "test-hooks"))]
fn read_lookaside_used_hiwtr(connection: &Connection) -> std::os::raw::c_int {
    let mut current: std::os::raw::c_int = 0;
    let mut hiwtr: std::os::raw::c_int = 0;
    // SAFETY: handle is valid; both out pointers are to local stack
    // ints; reset flag 0 is documented as legal.
    unsafe {
        rusqlite::ffi::sqlite3_db_status(
            connection.handle(),
            rusqlite::ffi::SQLITE_DBSTATUS_LOOKASIDE_USED,
            &mut current,
            &mut hiwtr,
            0,
        );
    }
    hiwtr
}

/// Pack 6.G G.3.5 — read the three page-cache pressure counters on
/// `connection`: `SQLITE_DBSTATUS_CACHE_HIT`, `_CACHE_MISS`, and
/// `_CACHE_USED`. Returns `(hit, miss, used_bytes)`. Hit/miss are
/// monotonic counters (reset flag = 0 here); used_bytes is the live
/// page-cache memory footprint at call time. The caller is expected to
/// take pre/post snapshots and do delta arithmetic explicitly.
#[cfg(any(test, feature = "test-hooks"))]
fn read_cache_status(
    connection: &Connection,
) -> (std::os::raw::c_int, std::os::raw::c_int, std::os::raw::c_int) {
    let mut hit_current: std::os::raw::c_int = 0;
    let mut hit_hiwtr: std::os::raw::c_int = 0;
    let mut miss_current: std::os::raw::c_int = 0;
    let mut miss_hiwtr: std::os::raw::c_int = 0;
    let mut used_current: std::os::raw::c_int = 0;
    let mut used_hiwtr: std::os::raw::c_int = 0;
    // SAFETY: `connection.handle()` returns a valid `*mut sqlite3` for
    // the lifetime of `connection`. All out-pointers are to local stack
    // ints. Reset flag 0 is documented as legal (no counter is reset).
    unsafe {
        rusqlite::ffi::sqlite3_db_status(
            connection.handle(),
            rusqlite::ffi::SQLITE_DBSTATUS_CACHE_HIT,
            &mut hit_current,
            &mut hit_hiwtr,
            0,
        );
        rusqlite::ffi::sqlite3_db_status(
            connection.handle(),
            rusqlite::ffi::SQLITE_DBSTATUS_CACHE_MISS,
            &mut miss_current,
            &mut miss_hiwtr,
            0,
        );
        rusqlite::ffi::sqlite3_db_status(
            connection.handle(),
            rusqlite::ffi::SQLITE_DBSTATUS_CACHE_USED,
            &mut used_current,
            &mut used_hiwtr,
            0,
        );
    }
    // CACHE_HIT / CACHE_MISS are monotonic counters reported in the
    // `current` out-param; CACHE_USED is the live byte count, also in
    // `current`. The hiwtr values are unused for this telemetry.
    (hit_current, miss_current, used_current)
}

impl ReaderWorkerPool {
    #[cfg(test)]
    pub(crate) fn shutdown_started_for_test(&self) -> bool {
        self.shutdown.load(Ordering::SeqCst)
    }
    pub(crate) fn new(
        connections: Vec<Connection>,
        wal_attribution: Arc<WalAttributionCollector>,
        stop_words: Arc<StopWordSet>,
        scope: crate::scope::ScopePredicate,
        status_cache: Arc<crate::projection_generation::ProjectionGenerationStatusCache>,
        #[cfg(any(test, feature = "test-hooks"))] managed_connections: Arc<
            ManagedConnectionRegistry,
        >,
    ) -> Self {
        let live_workers = Arc::new(AtomicUsize::new(0));
        let physical_admission =
            Arc::new(physical_reader_admission::PhysicalReaderAdmission::default());
        let shutdown = Arc::new(AtomicBool::new(false));
        let mut senders = Vec::with_capacity(connections.len());
        let mut handles = Vec::with_capacity(connections.len());
        let (ready_tx, ready_rx) = mpsc::sync_channel(connections.len());
        for (idx, connection) in connections.into_iter().enumerate() {
            let (tx, rx) = mpsc::sync_channel::<ReaderRequest>(READER_WORKER_CHANNEL_CAPACITY);
            let live = Arc::clone(&live_workers);
            let worker_shutdown = Arc::clone(&shutdown);
            let attribution = Arc::clone(&wal_attribution);
            let worker_stop_words = Arc::clone(&stop_words);
            let worker_scope = scope.clone();
            let worker_status_cache = Arc::clone(&status_cache);
            let ready = ready_tx.clone();
            let worker_physical_admission = Arc::clone(&physical_admission);
            #[cfg(any(test, feature = "test-hooks"))]
            let worker_connections = Arc::clone(&managed_connections);
            let handle = thread::Builder::new()
                .name(format!("fathomdb-reader-{idx}"))
                .spawn(move || {
                    reader_worker_loop(
                        connection,
                        rx,
                        live,
                        worker_shutdown,
                        idx,
                        attribution,
                        worker_stop_words,
                        worker_scope,
                        worker_status_cache,
                        ready,
                        worker_physical_admission,
                        #[cfg(any(test, feature = "test-hooks"))]
                        worker_connections,
                    )
                })
                .expect("spawn reader worker");
            senders.push(tx);
            handles.push(handle);
        }
        drop(ready_tx);
        for _ in 0..senders.len() {
            ready_rx.recv().expect("reader worker must register before Engine::open returns");
        }
        Self {
            senders,
            handles: Mutex::new(Some(handles)),
            next: AtomicUsize::new(0),
            shutdown,
            live_workers,
            physical_admission,
        }
    }

    pub(crate) fn physical_admission(
        &self,
    ) -> Arc<physical_reader_admission::PhysicalReaderAdmission> {
        Arc::clone(&self.physical_admission)
    }

    /// Execute `VACUUM INTO <target_path>` on a pooled reader worker without
    /// acquiring the writer mutex.
    pub(crate) fn vacuum_into(
        &self,
        target_path: std::path::PathBuf,
    ) -> Result<(), crate::errors::EngineError> {
        let (respond, rx) = mpsc::sync_channel(1);
        self.dispatch(ReaderRequest::VacuumInto { target_path, respond })
            .map_err(|_| crate::errors::EngineError::Closing)?;
        rx.recv().map_err(|_| crate::errors::EngineError::Closing)?
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn worker_count(&self) -> usize {
        self.senders.len()
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn live_count(&self) -> usize {
        self.live_workers.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn live_workers_for_test(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.live_workers)
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn next_worker_index(&self) -> usize {
        let worker_count = self.senders.len();
        assert!(worker_count > 0, "reader pool must have workers");
        self.next.load(Ordering::Relaxed) % worker_count
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn hold_worker_zero_wal_snapshot(
        &self,
        snapshot_ready: Arc<Barrier>,
        release: Arc<Barrier>,
    ) {
        self.senders[0]
            .send(ReaderRequest::HoldWalSnapshot { snapshot_ready, release })
            .expect("reader worker must be live for WAL attribution control");
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn hold_worker_zero_wal_snapshot_bounded(
        &self,
        snapshot_ready: SyncSender<usize>,
        release: Receiver<()>,
    ) {
        self.senders[0]
            .send(ReaderRequest::HoldWalSnapshotBounded { snapshot_ready, release })
            .expect("reader worker must be live for independence control");
    }

    /// Hold every worker on a real snapshot. Worker `i` reports `i` on
    /// `snapshot_ready` and waits on the `i`-th returned release receiver.
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn hold_every_worker_wal_snapshot_bounded(
        &self,
        snapshot_ready: &SyncSender<usize>,
    ) -> Vec<SyncSender<()>> {
        self.senders
            .iter()
            .map(|sender| {
                let (release_tx, release) = mpsc::sync_channel(1);
                sender
                    .send(ReaderRequest::HoldWalSnapshotBounded {
                        snapshot_ready: snapshot_ready.clone(),
                        release,
                    })
                    .expect("reader worker must be live for independence control");
                release_tx
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn hold_worker_zero_wal_snapshot_with_commit_ack(
        &self,
        snapshot_ready: Arc<Barrier>,
        release: Arc<Barrier>,
        committed: Arc<Barrier>,
    ) {
        self.senders[0]
            .send(ReaderRequest::HoldWalSnapshotWithCommitAck {
                snapshot_ready,
                release,
                committed,
            })
            .expect("reader worker must be live for post-COMMIT WAL acknowledgement");
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn wal_connection_inventory_for_test(&self) -> Vec<bool> {
        const REPLY_TIMEOUT: Duration = Duration::from_millis(250);
        self.senders
            .iter()
            .filter_map(|sender| {
                let deadline = Instant::now() + REPLY_TIMEOUT;
                let (respond, received) = mpsc::sync_channel(1);
                let mut request = ReaderRequest::WalConnectionInventory { respond };
                loop {
                    match sender.try_send(request) {
                        Ok(()) => break,
                        // A rendezvous can be briefly full while a live reader is busy.
                        Err(mpsc::TrySendError::Full(pending)) if Instant::now() < deadline => {
                            request = pending;
                            thread::sleep(Duration::from_millis(1));
                        }
                        // Missing replies still reduce cardinality; every consumer
                        // requires complete facts rather than synthesized idle state.
                        Err(_) => return None,
                    }
                }
                received.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok()
            })
            .collect()
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn wal_native_state_inventory_for_test(&self) -> Vec<NativeConnectionStateFact> {
        const REPLY_TIMEOUT: Duration = Duration::from_millis(250);
        self.senders
            .iter()
            .enumerate()
            .map(|(index, sender)| {
                let deadline = Instant::now() + REPLY_TIMEOUT;
                let (respond, received) = mpsc::sync_channel(1);
                let request = ReaderRequest::WalNativeStateInventory { respond };
                let mut request = Some(request);
                loop {
                    let Some(pending) = request.take() else { break };
                    match sender.try_send(pending) {
                        Ok(()) => break,
                        // On a rendezvous channel `Full` means the worker is
                        // busy with another request, not that a queue is full.
                        Err(mpsc::TrySendError::Full(pending)) if Instant::now() < deadline => {
                            request = Some(pending);
                            thread::sleep(Duration::from_millis(1));
                        }
                        Err(mpsc::TrySendError::Full(_)) => {
                            return unavailable_native_connection_state_for_test(
                                WalAttributionRole::ReaderWorker,
                                index,
                                NativeStateReply::Timeout,
                            );
                        }
                        Err(mpsc::TrySendError::Disconnected(_)) => {
                            return unavailable_native_connection_state_for_test(
                                WalAttributionRole::ReaderWorker,
                                index,
                                NativeStateReply::Error("reader_disconnected"),
                            );
                        }
                    }
                }
                match received.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(fact)
                        if fact.role == WalAttributionRole::ReaderWorker && fact.index == index =>
                    {
                        fact
                    }
                    Ok(_) => unavailable_native_connection_state_for_test(
                        WalAttributionRole::ReaderWorker,
                        index,
                        NativeStateReply::Error("reader_wrong_role"),
                    ),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        unavailable_native_connection_state_for_test(
                            WalAttributionRole::ReaderWorker,
                            index,
                            NativeStateReply::Timeout,
                        )
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        unavailable_native_connection_state_for_test(
                            WalAttributionRole::ReaderWorker,
                            index,
                            NativeStateReply::Error("reader_reply_disconnected"),
                        )
                    }
                }
            })
            .collect()
    }

    /// Pack 6.G G.1 — broadcast a `LookasideStatus` request to every
    /// worker (not round-robin) and collect each worker's
    /// `SQLITE_DBSTATUS_LOOKASIDE_USED`. Used only by the debug
    /// integration test for post-warmup lookaside-slot consumption.
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn lookaside_used_per_worker(&self) -> Vec<i32> {
        let mut results = Vec::with_capacity(self.senders.len());
        for sender in &self.senders {
            let (tx, rx) = mpsc::sync_channel::<i32>(1);
            if sender.send(ReaderRequest::LookasideStatus { respond: tx }).is_ok() {
                results.push(rx.recv().unwrap_or(-1));
            } else {
                results.push(-1);
            }
        }
        results
    }

    /// Pack 6.G G.3.5 — broadcast a `CacheStatus` request to every
    /// worker and collect each worker's `(cache_hit, cache_miss,
    /// cache_used_bytes)` triple. Same broadcast pattern as G.1's
    /// `lookaside_used_per_worker`. Returns one `CacheStatusReply` per
    /// worker in worker-index order.
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn cache_status_per_worker(&self, snapshot_label: &str) -> Vec<CacheStatusReply> {
        let mut results = Vec::with_capacity(self.senders.len());
        for (idx, sender) in self.senders.iter().enumerate() {
            let (tx, rx) = mpsc::sync_channel::<(String, i32, i32, i32)>(1);
            let request = ReaderRequest::CacheStatus {
                snapshot_label: snapshot_label.to_string(),
                respond: tx,
            };
            if sender.send(request).is_ok() {
                if let Ok((label, hit, miss, used)) = rx.recv() {
                    results.push(CacheStatusReply {
                        worker_idx: idx,
                        snapshot_label: label,
                        cache_hit: hit,
                        cache_miss: miss,
                        cache_used_bytes: used,
                    });
                    continue;
                }
            }
            results.push(CacheStatusReply {
                worker_idx: idx,
                snapshot_label: snapshot_label.to_string(),
                cache_hit: -1,
                cache_miss: -1,
                cache_used_bytes: -1,
            });
        }
        results
    }

    /// OPP-12 Phase-1 (0.8.19 Slice 10, design §3 gap-4) — broadcast a
    /// `SecureDeleteStatus` request to every worker and collect each worker's
    /// `PRAGMA secure_delete` value. Same broadcast pattern as G.1's
    /// `lookaside_used_per_worker`. Proves the standing secure_delete flag is ON
    /// on the reader-pool connections, not just the writer.
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn secure_delete_per_worker(&self) -> Vec<i64> {
        let mut results = Vec::with_capacity(self.senders.len());
        for sender in &self.senders {
            let (tx, rx) = mpsc::sync_channel::<i64>(1);
            if sender.send(ReaderRequest::SecureDeleteStatus { respond: tx }).is_ok() {
                results.push(rx.recv().unwrap_or(-1));
            } else {
                results.push(-1);
            }
        }
        results
    }

    /// Hot path. Lock-free, idle-first dispatch: `AtomicUsize::fetch_add`
    /// selects a starting worker, then `try_send` offers the request to each
    /// worker in turn and succeeds at the first one waiting in `recv`. If
    /// every worker is busy, a blocking `send` waits for the starting
    /// worker, as round-robin dispatch did. No global mutex is taken on the
    /// request path.
    // The `Search` variant contains a SyncSender and boxed fields (filter, raw_query);
    // even after FIX-4 (raw_query: Box<str>), the variant remains large due to the
    // SyncSender channel ownership. The Err return is only ever a no-worker/shutdown
    // signal, never heap-allocated repeatedly, so the allow is justified by the
    // channel ownership model.
    #[allow(clippy::result_large_err)]
    pub(crate) fn dispatch(&self, request: ReaderRequest) -> Result<(), ReaderRequest> {
        if self.shutdown.load(Ordering::Relaxed) {
            return Err(request);
        }
        let n = self.senders.len();
        if n == 0 {
            return Err(request);
        }
        let start = self.next.fetch_add(1, Ordering::Relaxed) % n;
        let mut request = request;
        for offset in 0..n {
            match self.senders[(start + offset) % n].try_send(request) {
                Ok(()) => return Ok(()),
                // A disconnected worker is skipped here; if it is the
                // starting worker, the blocking send below reports it.
                Err(mpsc::TrySendError::Full(back) | mpsc::TrySendError::Disconnected(back)) => {
                    request = back;
                }
            }
        }
        self.senders[start].send(request).map_err(|err| err.0)
    }

    /// Signal every worker to exit and join its thread. Idempotent —
    /// safe to call from `Engine::close` and again from
    /// `ReaderWorkerPool::Drop`.
    pub(crate) fn shutdown(&self) {
        if self.shutdown.swap(true, Ordering::SeqCst) {
            return;
        }
        for sender in &self.senders {
            // Channels are rendezvous, so a non-blocking wake-up would be lost
            // for a worker that is mid-read. The blocking send waits for that
            // worker's next `recv`. If a racing dispatch is received first, the
            // worker sees the shutdown flag and exits, and this send returns
            // `Err` because the receiver is gone.
            let _ = sender.send(ReaderRequest::Shutdown);
        }
        if let Ok(mut slot) = self.handles.lock() {
            if let Some(handles) = slot.take() {
                for handle in handles {
                    let _ = handle.join();
                }
            }
        }
    }
}

impl Drop for ReaderWorkerPool {
    fn drop(&mut self) {
        self.shutdown();
    }
}
use crate::connection_runtime::uninstall_profile_callback;
use crate::errors::EngineError;
use crate::evidence::{self, EvidenceSearchResultV1};
use crate::filter::{Predicate, SearchFilter};
use crate::frozen_read::{self, FrozenReadContextV1};
#[cfg(any(test, feature = "test-hooks"))]
use crate::graph_expand::explain_graph_neighbors_in_tx;
use crate::graph_expand::{
    self, crossed_boundary_since_in_tx, graph_neighbors_in_tx, search_expand_in_tx,
    GraphExpandRequestV1, GraphExpandResultV1, SearchExpandResult, TraversalDirection,
};
use crate::pagination::{PageRequestV1, PageV1};
use crate::projection_generation::ProjectionRuntimeStateV1;
#[cfg(feature = "test-hooks")]
use crate::read::read_canonical_page_baseline_in_tx;
use crate::read::{
    read_canonical_page_in_tx, read_collection_in_tx, read_get_by_id_in_tx, read_list_in_tx,
    read_operational_collection_in_tx, read_operational_collections_in_tx,
    read_operational_state_in_tx, read_operational_state_page_in_tx, read_visibility_state_in_tx,
    NodeRecord, OpStoreRow, OperationalStateRecordV1, PageReaderError, VisibilityStateV1,
};
use crate::search::{
    read_projected_text_in_tx, read_search_work_in_tx, EvidenceCapture, NoEvidenceCapture,
    ProjectedTextReaderResponse, SearchReaderError, SearchReaderWork,
};
use crate::search_types::{
    ArmDegradation, Explanation, GraphFrontierStats, SearchHit, SoftFallback,
};
use crate::snippet::SnippetV1;
#[cfg(feature = "tc5-benchmark")]
use crate::tc5_benchmark;
use crate::temporal::{BoundaryCrossing, ReadView};
#[cfg(any(test, feature = "test-hooks"))]
use crate::wal_attribution::{
    native_connection_state_for_test, unavailable_native_connection_state_for_test,
    NativeConnectionStateFact, NativeStateReply,
};
use crate::wal_attribution::{WalAttributionCollector, WalAttributionRole};
use crate::Engine;
#[cfg(any(test, feature = "test-hooks"))]
use crate::ManagedConnectionRegistry;
use fathomdb_query::StopWordSet;
use rusqlite::Connection;
use std::fmt::Formatter;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
#[cfg(any(test, feature = "test-hooks"))]
use std::sync::Barrier;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
#[cfg(any(test, feature = "test-hooks"))]
use std::time::Duration;
#[cfg(any(test, feature = "test-hooks"))]
use std::time::Instant;

impl Engine {
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn reader_worker_count_for_test(&self) -> usize {
        self.reader_pool.worker_count()
    }

    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn live_reader_worker_count_for_test(&self) -> usize {
        self.reader_pool.live_count()
    }

    /// Return the round-robin cursor: the worker the next read dispatch offers
    /// the request to first, and the worker it waits on if every worker is
    /// busy. This test-only witness does not mutate scheduling state.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn next_reader_worker_index_for_test(&self) -> usize {
        self.reader_pool.next_worker_index()
    }

    /// Pack 6.G G.1 — query each reader worker's
    /// `SQLITE_DBSTATUS_LOOKASIDE_USED` counter. A value > 0 means at
    /// least one allocation was satisfied from the per-connection
    /// lookaside arena (proof the configuration was honored before the
    /// first prepare).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn reader_lookaside_used_per_worker_for_test(&self) -> Vec<i32> {
        self.reader_pool.lookaside_used_per_worker()
    }

    /// Pack 6.G G.3.5 — broadcast a test-only `CacheStatus` request to
    /// every reader worker and collect per-worker
    /// `SQLITE_DBSTATUS_CACHE_HIT` / `_CACHE_MISS` / `_CACHE_USED`
    /// values. Counters are monotonic (reset flag = 0); callers compute
    /// pre/post deltas explicitly.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn cache_status_per_worker_for_test(&self, label: &str) -> Vec<CacheStatusReply> {
        self.reader_pool.cache_status_per_worker(label)
    }

    /// OPP-12 Phase-1 (0.8.19 Slice 10, design §3 gap-4) — `true` iff EVERY
    /// reader-pool connection reports `PRAGMA secure_delete = ON`. Broadcasts a
    /// per-worker probe; proves the standing flag is set on the non-writer
    /// connections (which perform projection/vector-rewrite DELETEs), closing
    /// the GDPR-erasure leak codex flagged.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn reader_secure_delete_enabled_for_test(&self) -> Result<bool, EngineError> {
        let _operation = self.ensure_open()?;
        let per_worker = self.reader_pool.secure_delete_per_worker();
        if per_worker.is_empty() {
            return Err(EngineError::Storage);
        }
        Ok(per_worker.iter().all(|&v| v == 1))
    }
}

#[cfg(all(test, feature = "test-hooks"))]
mod historical_property_lifecycle_tests {
    use crate::temporal::ReadView;
    use crate::{Engine, ProjectionFts, ProjectionRole, ProjectionSpec};
    #[test]
    fn dropping_property_response_receiver_does_not_cancel_active_reader() {
        use std::{
            collections::BTreeSet,
            sync::{mpsc, Arc},
            thread,
            time::Duration,
        };
        let dir = tempfile::TempDir::new().unwrap();
        let engine = Arc::new(
            Engine::open_without_embedder_for_test(dir.path().join("receiver.sqlite"))
                .unwrap()
                .engine,
        );
        engine
            .configure_projections(
                &[ProjectionSpec {
                    name: "summary".into(),
                    roles: BTreeSet::from([ProjectionRole::Searchable]),
                    fts: Some(ProjectionFts { tokenizer: None }),
                    vector: None,
                    source: None,
                    entity_class: crate::PropertyEntityClass::Node,
                }],
                &[],
            )
            .unwrap();
        let pause = crate::arm_property_corpus_hook_for_test(&engine, false);
        let (respond, receive) = mpsc::sync_channel(1);
        let request = super::ReaderRequest::projected_text(
            "needle".into(),
            "summary".into(),
            None,
            10,
            ReadView { include_superseded: true, ..ReadView::default() },
            respond,
        );
        assert!(engine.reader_pool.dispatch(request).is_ok());
        pause.wait_ready(Duration::from_secs(5)).unwrap();
        drop(receive);
        let close_engine = Arc::clone(&engine);
        let (done, completed) = mpsc::sync_channel(1);
        let closer = thread::spawn(move || done.send(close_engine.close()).unwrap());
        assert!(matches!(
            completed.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        drop(pause);
        completed.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        closer.join().unwrap();
    }
}
