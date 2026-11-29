#[cfg(any(test, feature = "test-hooks"))]
use super::*;

#[cfg(any(test, feature = "test-hooks"))]
pub(crate) mod physical_erasure_hooks {
    use crate::EngineError;
    use std::cell::RefCell;
    type Hook = (&'static str, Box<dyn Fn() -> Result<(), EngineError> + Send>);
    thread_local! { static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) }; }

    pub(crate) fn arm(phase: &'static str, hook: Box<dyn Fn() -> Result<(), EngineError> + Send>) {
        HOOK.with(|slot| *slot.borrow_mut() = Some((phase, hook)));
    }

    pub(crate) fn fire(phase: &str) -> Result<(), EngineError> {
        let hook = HOOK.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.as_ref().is_some_and(|(armed, _)| *armed == phase) {
                slot.take()
            } else {
                None
            }
        });
        if let Some((_, hook)) = hook {
            hook()?;
        }
        Ok(())
    }
}

/// Arm one thread-scoped erasure fault rendezvous; the callback may fail or exit.
/// The hook is consumed only by the named production erasure boundary.
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn arm_physical_erasure_hook_for_test(
    phase: &'static str,
    hook: Box<dyn Fn() -> Result<(), EngineError> + Send>,
) {
    physical_erasure_hooks::arm(phase, hook);
}

/// Slice 72's private trusted-runner rendezvous. This is compiled only by the
/// non-shipped characterization feature and exists solely to delimit real CE
/// forwards against a test wrapper around the real BGE embedder.
#[cfg(feature = "slice72-test-hooks")]
#[doc(hidden)]
pub mod slice72_test_hooks {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    const RENDEZVOUS_TIMEOUT: Duration = Duration::from_secs(15);
    static CE_RENDEZVOUS: Mutex<Option<Arc<ForwardRendezvous>>> = Mutex::new(None);

    #[derive(Default)]
    struct Arrival {
        bge_ready: bool,
        ce_ready: bool,
    }

    /// Actual-forward timestamps captured by a Slice 72 rendezvous.
    #[derive(Clone, Copy, Debug)]
    pub struct ForwardIntervals {
        bge_start_ns: u64,
        bge_end_ns: u64,
        ce_start_ns: u64,
        ce_end_ns: u64,
        timed_out: bool,
    }

    /// Result of a deterministic rendezvous fixture. It preserves the old
    /// overlap predicate while making attempted reuse observable to tests.
    pub struct ForwardRun {
        result: Result<ForwardIntervals, &'static str>,
        active_overlap_sample_timestamp: Option<u64>,
    }

    impl ForwardRun {
        #[must_use]
        pub fn overlaps(&self) -> bool {
            self.result.as_ref().is_ok_and(|intervals| intervals.overlaps())
        }

        #[must_use]
        pub fn is_err(&self) -> bool {
            self.result.is_err()
        }

        /// The host timestamp captured while both deterministic fixture
        /// forwards remained active.
        #[must_use]
        pub fn active_overlap_sample_timestamp(&self) -> Option<u64> {
            self.active_overlap_sample_timestamp
        }
    }

    impl ForwardIntervals {
        /// True only when the actual BGE and CE forward intervals overlap.
        #[must_use]
        pub fn overlaps(self) -> bool {
            !self.timed_out
                && self.bge_start_ns < self.ce_end_ns
                && self.ce_start_ns < self.bge_end_ns
        }
    }

    /// One bounded, single-use rendezvous between a test BGE wrapper and the
    /// CE `score_batch` forward boundary.
    pub struct ForwardRendezvous {
        started: Instant,
        arrival: Mutex<Arrival>,
        arrived: Condvar,
        timed_out: AtomicBool,
        bge_start_ns: AtomicU64,
        bge_end_ns: AtomicU64,
        ce_start_ns: AtomicU64,
        ce_end_ns: AtomicU64,
        bge_active: AtomicBool,
        ce_active: AtomicBool,
        bge_claimed: AtomicBool,
        ce_claimed: AtomicBool,
        capture_count: AtomicU64,
        fixture_claimed: AtomicBool,
    }

    impl ForwardRendezvous {
        /// Creates an unarmed rendezvous. It becomes visible to CE only through
        /// [`install_ce_forward_rendezvous`].
        #[must_use]
        pub fn new() -> Arc<Self> {
            Self::new_for_run(Instant::now())
        }

        /// Creates an unarmed rendezvous on a trusted runner's receipt clock.
        ///
        /// The hardware harness samples before model warm-up, so its later
        /// real-forward timestamps must retain that same origin rather than
        /// restarting at rendezvous construction.
        #[must_use]
        pub fn new_for_run(started: Instant) -> Arc<Self> {
            Arc::new(Self {
                started,
                arrival: Mutex::new(Arrival::default()),
                arrived: Condvar::new(),
                timed_out: AtomicBool::new(false),
                bge_start_ns: AtomicU64::new(0),
                bge_end_ns: AtomicU64::new(0),
                ce_start_ns: AtomicU64::new(0),
                ce_end_ns: AtomicU64::new(0),
                bge_active: AtomicBool::new(false),
                ce_active: AtomicBool::new(false),
                bge_claimed: AtomicBool::new(false),
                ce_claimed: AtomicBool::new(false),
                capture_count: AtomicU64::new(0),
                fixture_claimed: AtomicBool::new(false),
            })
        }

        fn stamp_ns(&self) -> u64 {
            u64::try_from(self.started.elapsed().as_nanos()).unwrap_or(u64::MAX)
        }

        fn meet(&self, bge: bool) {
            let mut arrival = self.arrival.lock().expect("Slice 72 rendezvous lock");
            if bge {
                arrival.bge_ready = true;
            } else {
                arrival.ce_ready = true;
            }
            self.arrived.notify_all();
            let wait = self.arrived.wait_timeout_while(arrival, RENDEZVOUS_TIMEOUT, |state| {
                !(state.bge_ready && state.ce_ready)
            });
            match wait {
                Ok((_, timeout)) if timeout.timed_out() => {
                    self.timed_out.store(true, Ordering::Release);
                }
                Err(_) => self.timed_out.store(true, Ordering::Release),
                _ => {}
            }
        }

        /// Runs an actual BGE forward immediately after the two-party
        /// rendezvous and records only the actual-forward interval.
        pub fn run_bge_forward<T>(&self, operation: impl FnOnce() -> T) -> T {
            if self
                .bge_claimed
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return operation();
            }
            self.meet(true);
            self.bge_start_ns.store(self.stamp_ns(), Ordering::Release);
            self.bge_active.store(true, Ordering::Release);
            let result = operation();
            self.bge_active.store(false, Ordering::Release);
            self.bge_end_ns.store(self.stamp_ns(), Ordering::Release);
            self.finish_capture();
            result
        }

        fn run_ce_forward<T>(&self, operation: impl FnOnce() -> T) -> T {
            if self
                .ce_claimed
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return operation();
            }
            self.meet(false);
            self.ce_start_ns.store(self.stamp_ns(), Ordering::Release);
            self.ce_active.store(true, Ordering::Release);
            let result = operation();
            self.ce_active.store(false, Ordering::Release);
            self.ce_end_ns.store(self.stamp_ns(), Ordering::Release);
            self.finish_capture();
            result
        }

        fn finish_capture(&self) {
            if self.bge_end_ns.load(Ordering::Acquire) != 0
                && self.ce_end_ns.load(Ordering::Acquire) != 0
            {
                let _ =
                    self.capture_count.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire);
            }
        }

        /// Number of complete BGE/CE forward interval captures. It can only be
        /// zero or one for a rendezvous instance.
        #[must_use]
        pub fn capture_count(&self) -> u64 {
            self.capture_count.load(Ordering::Acquire)
        }

        /// Captures a monotonic timestamp only after both claimed real forwards
        /// are active. The returned value is inside both recorded intervals.
        #[must_use]
        pub fn active_overlap_sample_timestamp(&self) -> Option<u64> {
            if self.bge_active.load(Ordering::Acquire) && self.ce_active.load(Ordering::Acquire) {
                return Some(self.stamp_ns());
            }
            None
        }

        /// Verifies that a telemetry timestamp belongs to the one actual
        /// captured BGE/CE overlap interval.
        #[must_use]
        pub fn timestamp_is_within_captured_overlap(&self, timestamp_ns: u64) -> bool {
            let intervals = self.intervals();
            self.capture_count() == 1
                && intervals.overlaps()
                && timestamp_ns >= intervals.bge_start_ns
                && timestamp_ns <= intervals.bge_end_ns
                && timestamp_ns >= intervals.ce_start_ns
                && timestamp_ns <= intervals.ce_end_ns
        }

        /// Waits until both real forward calls are active so a test-only sensor
        /// sample can begin during their overlap window.
        pub fn wait_for_active_overlap(&self, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            while Instant::now() < deadline {
                if self.bge_active.load(Ordering::Acquire) && self.ce_active.load(Ordering::Acquire)
                {
                    return true;
                }
                thread::yield_now();
            }
            false
        }

        /// Returns the actual-forward timestamps; callers must require
        /// [`ForwardIntervals::overlaps`] before claiming concurrent execution.
        #[must_use]
        pub fn intervals(&self) -> ForwardIntervals {
            ForwardIntervals {
                bge_start_ns: self.bge_start_ns.load(Ordering::Acquire),
                bge_end_ns: self.bge_end_ns.load(Ordering::Acquire),
                ce_start_ns: self.ce_start_ns.load(Ordering::Acquire),
                ce_end_ns: self.ce_end_ns.load(Ordering::Acquire),
                timed_out: self.timed_out.load(Ordering::Acquire),
            }
        }

        /// Deterministic mechanism fixture for the test contract. Real
        /// characterization uses [`run_bge_forward`](Self::run_bge_forward) and
        /// the CE boundary, not this fixture.
        #[must_use]
        pub fn run_contract_fixture(self: &Arc<Self>) -> ForwardRun {
            if self
                .fixture_claimed
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return ForwardRun {
                    result: Err("Slice 72 rendezvous is single-use"),
                    active_overlap_sample_timestamp: None,
                };
            }
            let bge = Arc::clone(self);
            let ce = Arc::clone(self);
            let bge_thread = thread::spawn(move || {
                bge.run_bge_forward(|| thread::sleep(Duration::from_millis(1)))
            });
            let ce_thread = thread::spawn(move || {
                ce.run_ce_forward(|| thread::sleep(Duration::from_millis(1)))
            });
            let active_overlap_sample_timestamp = self
                .wait_for_active_overlap(RENDEZVOUS_TIMEOUT)
                .then(|| self.active_overlap_sample_timestamp())
                .flatten();
            bge_thread.join().expect("BGE contract fixture joins");
            ce_thread.join().expect("CE contract fixture joins");
            ForwardRun { result: Ok(self.intervals()), active_overlap_sample_timestamp }
        }
    }

    /// Installs a rendezvous for one concurrent operation and removes it when
    /// the returned guard drops. Warm-up must happen before installation.
    pub fn install_ce_forward_rendezvous(
        rendezvous: Arc<ForwardRendezvous>,
    ) -> Result<InstalledForwardRendezvous, &'static str> {
        let mut active = CE_RENDEZVOUS.lock().map_err(|_| "Slice 72 hook lock poisoned")?;
        if active.is_some() {
            return Err("Slice 72 CE forward hook is already installed");
        }
        *active = Some(rendezvous.clone());
        Ok(InstalledForwardRendezvous { rendezvous })
    }

    /// RAII guard for one installed CE-forward rendezvous.
    pub struct InstalledForwardRendezvous {
        rendezvous: Arc<ForwardRendezvous>,
    }

    impl Drop for InstalledForwardRendezvous {
        fn drop(&mut self) {
            if let Ok(mut active) = CE_RENDEZVOUS.lock() {
                if active.as_ref().is_some_and(|current| Arc::ptr_eq(current, &self.rendezvous)) {
                    *active = None;
                }
            }
        }
    }

    /// Wraps the real CE forward only while a trusted-runner test has armed its
    /// rendezvous. Normal builds compile this module out entirely.
    pub fn with_ce_forward<T>(operation: impl FnOnce() -> T) -> T {
        let rendezvous = CE_RENDEZVOUS.lock().ok().and_then(|active| active.clone());
        match rendezvous {
            Some(rendezvous) => rendezvous.run_ce_forward(operation),
            None => operation(),
        }
    }

    #[cfg(test)]
    #[test]
    fn contract_fixture_records_actual_forward_overlap() {
        assert!(ForwardRendezvous::new().run_contract_fixture().overlaps());
    }
}

#[cfg(any(test, feature = "test-hooks"))]
pub(crate) const PROJECTION_TRANSACTION_TEST_PAUSE_RELEASE_TIMEOUT: Duration =
    Duration::from_secs(30);

/// Failure to observe an armed projection-worker transaction pause.
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub enum ProjectionWorkerPauseReadyError {
    /// The worker did not reach the armed pause before the supplied deadline.
    Timeout(Duration),
    /// The worker dropped its readiness sender without reaching the pause.
    WorkerDisconnected,
}

#[cfg(any(test, feature = "test-hooks"))]
impl Display for ProjectionWorkerPauseReadyError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout(timeout) => write!(
                f,
                "projection worker did not reach transaction pause within {}ms",
                timeout.as_millis()
            ),
            Self::WorkerDisconnected => {
                f.write_str("projection worker transaction pause disconnected before readiness")
            }
        }
    }
}

#[cfg(any(test, feature = "test-hooks"))]
impl Error for ProjectionWorkerPauseReadyError {}

/// Cancellation-safe handle for the test-only projection transaction pause.
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Debug)]
#[doc(hidden)]
pub struct ProjectionWorkerTransactionPauseForTest {
    pub(crate) ready: Option<Receiver<()>>,
    pub(crate) release: Option<mpsc::Sender<()>>,
    pub(crate) ready_observed: bool,
}

#[cfg(any(test, feature = "test-hooks"))]
impl ProjectionWorkerTransactionPauseForTest {
    /// Wait at most `timeout` for the worker to acquire its WAL transaction.
    /// A timeout or disconnected worker cancels the pause before returning.
    pub fn wait_ready(&mut self, timeout: Duration) -> Result<(), ProjectionWorkerPauseReadyError> {
        if self.ready_observed {
            return Ok(());
        }
        let outcome = self
            .ready
            .as_ref()
            .ok_or(ProjectionWorkerPauseReadyError::WorkerDisconnected)?
            .recv_timeout(timeout);
        match outcome {
            Ok(()) => {
                self.ready.take();
                self.ready_observed = true;
                Ok(())
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.ready.take();
                self.release();
                Err(ProjectionWorkerPauseReadyError::Timeout(timeout))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.ready.take();
                self.release();
                Err(ProjectionWorkerPauseReadyError::WorkerDisconnected)
            }
        }
    }

    /// Release the paused worker. Repeated calls are harmless.
    pub fn release(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
    }
}

#[cfg(any(test, feature = "test-hooks"))]
impl Drop for ProjectionWorkerTransactionPauseForTest {
    fn drop(&mut self) {
        self.release();
    }
}

/// Engine-owned, one-shot pause before the reader pins its deferred snapshot.
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) mod reader_search_hook {
    use crate::wal_attribution::WalAttributionCollector;
    use crate::Engine;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
    use std::sync::{Arc, Mutex, Weak};
    use std::time::Duration;

    const TIMEOUT: Duration = Duration::from_secs(15);

    #[derive(Default)]
    pub(crate) struct ReaderSearchHook {
        armed: AtomicBool,
        pause: Mutex<Option<Arc<Pause>>>,
    }

    struct Pause {
        ready: SyncSender<()>,
        release: Mutex<Receiver<()>>,
    }

    /// A one-shot reader-search pause tied to one Engine.
    ///
    /// Readiness and worker release waits are bounded by fifteen seconds. Dropping
    /// the guard releases a parked reader and disarms an unconsumed pause, including
    /// during panic unwinding. It never affects another Engine's search.
    pub struct ReaderSearchPauseForTest {
        ready: Receiver<()>,
        release: Sender<()>,
        pause: Arc<Pause>,
        collector: Weak<WalAttributionCollector>,
    }

    impl ReaderSearchPauseForTest {
        /// Wait for the reader to reach the pre-snapshot seam, up to `timeout`
        /// (clamped to fifteen seconds). Timeout or disconnection cancels the pause
        /// and returns an error, even while the guard remains alive.
        pub fn wait_ready(&self, timeout: Duration) -> Result<(), RecvTimeoutError> {
            let result = self.ready.recv_timeout(timeout.min(TIMEOUT));
            if result.is_err() {
                self.cancel();
            }
            result
        }

        /// Release the parked reader. Repeated release is harmless.
        pub fn release(&self) {
            let _ = self.release.send(());
        }

        fn cancel(&self) {
            self.release();
            if let Some(collector) = self.collector.upgrade() {
                let hook = &collector.reader_search_hook;
                let mut slot = hook.pause.lock().expect("reader-search hook mutex");
                if slot.as_ref().is_some_and(|pause| Arc::ptr_eq(pause, &self.pause)) {
                    slot.take();
                    hook.armed.store(false, Ordering::Release);
                }
            }
        }
    }

    impl Drop for ReaderSearchPauseForTest {
        fn drop(&mut self) {
            self.cancel();
        }
    }

    pub(crate) fn arm(engine: &Engine) -> ReaderSearchPauseForTest {
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (release_tx, release_rx) = mpsc::channel();
        let pause = Arc::new(Pause { ready: ready_tx, release: Mutex::new(release_rx) });
        let hook = &engine.wal_attribution.reader_search_hook;
        let mut slot = hook.pause.lock().expect("reader-search hook mutex");
        if slot.is_some() {
            drop(slot);
            panic!("reader-search pause already armed for this Engine");
        }
        *slot = Some(Arc::clone(&pause));
        hook.armed.store(true, Ordering::Release);
        ReaderSearchPauseForTest {
            ready: ready_rx,
            release: release_tx,
            pause,
            collector: Arc::downgrade(&engine.wal_attribution),
        }
    }

    pub(crate) fn fire(collector: &WalAttributionCollector) {
        let hook = &collector.reader_search_hook;
        if !hook.armed.load(Ordering::Acquire) {
            return;
        }
        let pause = {
            let mut slot = hook.pause.lock().expect("reader-search hook mutex");
            let pause = slot.take();
            hook.armed.store(false, Ordering::Release);
            pause
        };
        if let Some(pause) = pause {
            if pause.ready.send(()).is_ok() {
                let _ = pause
                    .release
                    .lock()
                    .expect("reader-search release mutex")
                    .recv_timeout(TIMEOUT);
            }
        }
    }
}

#[cfg(any(test, feature = "test-hooks"))]
pub use reader_search_hook::ReaderSearchPauseForTest;

/// Arm a one-shot pre-snapshot reader-search pause for `engine`.
///
/// Retain the returned guard through the concurrent mutation and call `release`
/// afterward. Guard destruction also releases/disarms the pause. Panics if this
/// Engine already has an unconsumed pause; another Engine's pause is independent.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn arm_reader_search_hook_for_test(engine: &crate::Engine) -> ReaderSearchPauseForTest {
    reader_search_hook::arm(engine)
}

/// Slice 35 — one-shot test rendezvous after a frozen reader has authenticated
/// its context and validated the pinned SQLite snapshot.
///
/// This hook proves that a visibility mutation committed after validation
/// cannot alter the already-linearized operation. It is never armed by
/// production code and remains outside the governed API surface.
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) mod frozen_after_validation_hook {
    use crate::{Engine, WalAttributionCollector};
    use std::sync::Mutex;

    #[derive(Default)]
    pub(crate) struct FrozenAfterValidationHook {
        #[allow(clippy::type_complexity)]
        hook: Mutex<Option<Box<dyn Fn() + Send>>>,
    }

    pub(crate) fn arm(engine: &Engine, hook: Box<dyn Fn() + Send>) {
        let mut slot = engine
            .wal_attribution
            .frozen_after_validation_hook
            .hook
            .lock()
            .expect("frozen after-validation hook mutex");
        assert!(slot.is_none(), "frozen after-validation hook already armed for this Engine");
        *slot = Some(hook);
    }

    pub(crate) fn fire(collector: &WalAttributionCollector) {
        let hook = collector
            .frozen_after_validation_hook
            .hook
            .lock()
            .expect("frozen after-validation hook mutex")
            .take();
        if let Some(hook) = hook {
            hook();
        }
    }
}

/// Arm a one-shot post-validation rendezvous for a frozen read on `engine`.
/// Panics if that engine already has an armed hook; other engines are independent.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn arm_frozen_after_validation_hook_for_test(
    engine: &crate::Engine,
    hook: Box<dyn Fn() + Send>,
) {
    frozen_after_validation_hook::arm(engine, hook);
}

/// Arm the same engine-owned post-validation rendezvous for one frozen page.
/// Panics if that engine already has an armed hook; other engines are independent.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn arm_page_after_validation_hook_for_test(engine: &crate::Engine, hook: Box<dyn Fn() + Send>) {
    frozen_after_validation_hook::arm(engine, hook);
}

// Engine ownership prevents parallel evidence controls from consuming another
// database's rendezvous. These hooks are absent from production builds.
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) mod evidence_linearization_hooks {
    use std::sync::Mutex;

    #[derive(Default)]
    pub(crate) struct OwnedHook {
        hook: Mutex<Option<Box<dyn Fn() + Send>>>,
    }

    impl OwnedHook {
        pub(crate) fn arm(&self, hook: Box<dyn Fn() + Send>) {
            let mut slot = self.hook.lock().expect("owned evidence hook mutex");
            assert!(slot.is_none(), "an evidence hook is already armed on this engine");
            *slot = Some(hook);
        }

        pub(crate) fn fire(&self) {
            let hook = self.hook.lock().expect("owned evidence hook mutex").take();
            if let Some(hook) = hook {
                hook();
            }
        }
    }
}

/// Arm the post-ranking, pre-sidecar rendezvous on `engine` only.
///
/// The next evidence search on this engine invokes `hook` once in its reader
/// transaction, without holding the hook mutex. Other engines cannot consume it.
/// The callback is dropped if the engine is dropped before it is invoked.
///
/// # Panics
///
/// Panics if this engine already has an armed sidecar hook.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn arm_evidence_before_sidecar_hook_for_test(
    engine: &crate::Engine,
    hook: Box<dyn Fn() + Send>,
) {
    engine.evidence_before_sidecar_hook.arm(hook);
}

/// Arm the post-resolution, pre-return rendezvous on `engine` only.
///
/// The next evidence resolution on this engine invokes `hook` once in its
/// transaction, without holding the hook mutex. Other engines cannot consume it.
/// The callback is dropped if the engine is dropped before it is invoked.
///
/// # Panics
///
/// Panics if this engine already has an armed resolver hook.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn arm_evidence_before_resolve_return_hook_for_test(
    engine: &crate::Engine,
    hook: Box<dyn Fn() + Send>,
) {
    engine.evidence_before_resolve_return_hook.arm(hook);
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
impl Engine {
    /// Arm one graph-evidence resolver rendezvous on this engine only.
    pub fn arm_graph_evidence_before_resolve_return_hook_for_test(
        &self,
        hook: Box<dyn Fn() + Send>,
    ) {
        *self
            .graph_evidence_before_resolve_return_hook
            .lock()
            .expect("graph evidence resolver hook mutex") = Some(hook);
    }

    /// Arm one pre-primary-lock erasure rendezvous on this engine only.
    pub fn arm_erasure_before_primary_lock_hook_for_test(&self, hook: Box<dyn Fn() + Send>) {
        *self.erasure_before_primary_lock_hook.lock().expect("engine erasure hook mutex") =
            Some(hook);
    }
}

#[cfg(feature = "test-hooks")]
pub(crate) mod slice15_erasure_lock_hook {
    use std::sync::Mutex;

    static HOOK: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

    pub(crate) fn arm(hook: Box<dyn Fn() + Send>) {
        *HOOK.lock().expect("Slice 15 erasure lock hook mutex") = Some(hook);
    }

    pub(crate) fn fire() {
        if let Some(hook) = HOOK.lock().expect("Slice 15 erasure lock hook mutex").take() {
            hook();
        }
    }
}

/// Arm a one-shot Slice 15 rendezvous immediately before erasure attempts the
/// primary connection lock.
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn arm_erasure_before_primary_lock_hook_for_test(hook: Box<dyn Fn() + Send>) {
    slice15_erasure_lock_hook::arm(hook);
}

#[cfg(feature = "test-hooks")]
pub(crate) mod explanation_finalization_hooks {
    use std::cell::RefCell;

    type Hook = Box<dyn Fn() + Send>;

    thread_local! {
        static BEFORE_TELEMETRY_LOCK: RefCell<Option<Hook>> = RefCell::new(None);
        static AFTER_TELEMETRY_LOCK: RefCell<Option<Hook>> = RefCell::new(None);
    }

    pub(crate) fn arm_before(hook: Hook) {
        BEFORE_TELEMETRY_LOCK.with(|slot| *slot.borrow_mut() = Some(hook));
    }

    pub(crate) fn arm_after(hook: Hook) {
        AFTER_TELEMETRY_LOCK.with(|slot| *slot.borrow_mut() = Some(hook));
    }

    pub(crate) fn fire_before() {
        let hook = BEFORE_TELEMETRY_LOCK.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }

    pub(crate) fn fire_after() {
        let hook = AFTER_TELEMETRY_LOCK.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::{
            atomic::{AtomicUsize, Ordering as AtomicOrdering},
            Arc, Barrier,
        };

        #[test]
        fn concurrent_threads_arm_and_fire_without_overwriting_each_other() {
            let barrier = Arc::new(Barrier::new(2));
            let fired = Arc::new(AtomicUsize::new(0));
            let mut handles = Vec::new();
            for _ in 0..2 {
                let b = Arc::clone(&barrier);
                let f = Arc::clone(&fired);
                handles.push(std::thread::spawn(move || {
                    arm_before(Box::new(move || {
                        f.fetch_add(1, AtomicOrdering::SeqCst);
                    }));
                    b.wait();
                    fire_before();
                }));
            }
            for h in handles {
                h.join().expect("hook thread");
            }
            assert_eq!(
                fired.load(AtomicOrdering::SeqCst),
                2,
                "each thread's armed explanation finalization hook must fire independently"
            );
        }
    }
}

/// Arm a one-shot test rendezvous immediately before explanation finalization locks telemetry.
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn arm_explanation_before_telemetry_lock_hook_for_test(hook: Box<dyn Fn() + Send>) {
    explanation_finalization_hooks::arm_before(hook);
}

/// Arm a one-shot test rendezvous after explanation finalization releases the telemetry lock.
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn arm_explanation_after_telemetry_lock_hook_for_test(hook: Box<dyn Fn() + Send>) {
    explanation_finalization_hooks::arm_after(hook);
}

/// Engine-owned rendezvous after a private historical property corpus is populated.
#[cfg(feature = "test-hooks")]
pub(crate) mod property_corpus_hook {
    use crate::wal_attribution::WalAttributionCollector;
    use crate::Engine;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
    use std::sync::{Arc, Mutex, Weak};
    use std::time::Duration;

    const TIMEOUT: Duration = Duration::from_secs(15);

    #[derive(Default)]
    pub(crate) struct PropertyCorpusHook {
        armed: AtomicBool,
        pause: Mutex<Option<Arc<Pause>>>,
    }

    struct Pause {
        ready: SyncSender<()>,
        release: Mutex<Receiver<()>>,
        fail_after_population: bool,
    }

    /// One-shot property-search pause, scoped to one Engine.
    ///
    /// Dropping the guard releases a parked reader and disarms an unconsumed
    /// pause. A requested fault returns Storage after the populated corpus is
    /// released. Waits are bounded; no other Engine or strict query is affected.
    pub struct PropertyCorpusPauseForTest {
        ready: Receiver<()>,
        release: Sender<()>,
        pause: Arc<Pause>,
        collector: Weak<WalAttributionCollector>,
    }

    impl PropertyCorpusPauseForTest {
        /// Wait at most fifteen seconds for completed corpus population.
        /// Timeout/disconnection also releases and cancels this rendezvous.
        pub fn wait_ready(&self, timeout: Duration) -> Result<(), RecvTimeoutError> {
            let result = self.ready.recv_timeout(timeout.min(TIMEOUT));
            if result.is_err() {
                self.cancel();
            }
            result
        }

        /// Release a parked reader; repeated calls are harmless.
        pub fn release(&self) {
            let _ = self.release.send(());
        }

        fn cancel(&self) {
            self.release();
            if let Some(collector) = self.collector.upgrade() {
                let hook = &collector.property_corpus_hook;
                let mut slot = hook.pause.lock().expect("property-corpus hook mutex");
                if slot.as_ref().is_some_and(|pause| Arc::ptr_eq(pause, &self.pause)) {
                    slot.take();
                    hook.armed.store(false, Ordering::Release);
                }
            }
        }
    }

    impl Drop for PropertyCorpusPauseForTest {
        fn drop(&mut self) {
            self.cancel();
        }
    }

    pub(crate) fn arm(engine: &Engine, fail_after_population: bool) -> PropertyCorpusPauseForTest {
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (release_tx, release_rx) = mpsc::channel();
        let pause = Arc::new(Pause {
            ready: ready_tx,
            release: Mutex::new(release_rx),
            fail_after_population,
        });
        let hook = &engine.wal_attribution.property_corpus_hook;
        let mut slot = hook.pause.lock().expect("property-corpus hook mutex");
        if slot.is_some() {
            drop(slot);
            panic!("property-corpus pause already armed for this Engine");
        }
        *slot = Some(Arc::clone(&pause));
        hook.armed.store(true, Ordering::Release);
        PropertyCorpusPauseForTest {
            ready: ready_rx,
            release: release_tx,
            pause,
            collector: Arc::downgrade(&engine.wal_attribution),
        }
    }

    pub(crate) fn fire(collector: &WalAttributionCollector) -> rusqlite::Result<()> {
        let hook = &collector.property_corpus_hook;
        if !hook.armed.load(Ordering::Acquire) {
            return Ok(());
        }
        let pause = {
            let mut slot = hook.pause.lock().expect("property-corpus hook mutex");
            let pause = slot.take();
            hook.armed.store(false, Ordering::Release);
            pause
        };
        if let Some(pause) = pause {
            if pause.ready.send(()).is_ok() {
                let _ = pause
                    .release
                    .lock()
                    .expect("property-corpus release mutex")
                    .recv_timeout(TIMEOUT);
            }
            if pause.fail_after_population {
                return Err(rusqlite::Error::InvalidQuery);
            }
        }
        Ok(())
    }
}

#[cfg(feature = "test-hooks")]
pub use property_corpus_hook::PropertyCorpusPauseForTest;

/// Pause the next relaxed property search after its private corpus is populated.
///
/// `fail_after_population` returns the ordinary Storage error after release.
/// Strict property searches do not consume the hook. Retain the guard until
/// `wait_ready` succeeds, then release it; Drop also releases/disarms it.
/// Panics if this Engine already has an unconsumed property-corpus pause.
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn arm_property_corpus_hook_for_test(
    engine: &crate::Engine,
    fail_after_population: bool,
) -> PropertyCorpusPauseForTest {
    property_corpus_hook::arm(engine, fail_after_population)
}
