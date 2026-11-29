use fathomdb_engine::{
    lifecycle::{ProfileRecord, Subscriber},
    *,
};
use std::sync::{Arc, Mutex, Weak};

struct Attempts {
    engine: Weak<Engine>,
    results: Mutex<Vec<bool>>,
}
impl Subscriber for Attempts {
    fn on_event(&self, _: &fathomdb_engine::lifecycle::Event) {}
    fn on_profile(&self, _: &ProfileRecord) {
        let Some(engine) = self.engine.upgrade() else { return };
        let refused_as_self_pin = matches!(
            engine.begin_erasure_maintenance(0),
            Err(EngineError::Maintenance(MaintenanceError::SelfPinnedReader))
        );
        self.results.lock().unwrap().push(refused_as_self_pin);
    }
}

#[test]
fn reader_profile_callback_acquisition_reports_self_pin_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(
        Engine::open_with_choice_and_config(
            dir.path().join("callback.sqlite"),
            EmbedderChoice::None,
            EngineConfig {
                physical_erasure_policy: Some(PhysicalErasurePolicy::ExplicitMaintenance),
                ..Default::default()
            },
        )
        .unwrap()
        .engine,
    );
    let attempts =
        Arc::new(Attempts { engine: Arc::downgrade(&engine), results: Mutex::new(Vec::new()) });
    let _subscription = engine.subscribe(attempts.clone());
    engine.set_profiling(true).unwrap();
    engine.read_get("absent", &ReadView::default()).unwrap();
    let results = attempts.results.lock().unwrap();
    assert!(!results.is_empty(), "real reader profile callback must execute");
    assert!(
        results.iter().all(|result| *result),
        "callback begin must report self-pin, never attempt drain"
    );
    drop(results);
    engine.close().unwrap();
}

struct Toggle(Weak<Engine>);
impl Subscriber for Toggle {
    fn on_event(&self, _: &fathomdb_engine::lifecycle::Event) {}
    fn on_profile(&self, _: &ProfileRecord) {
        self.0.upgrade().unwrap().set_profiling(false).unwrap();
    }
}
#[test]
#[ignore]
fn profile_toggle_child() {
    let dir = tempfile::tempdir().unwrap();
    let policy = if std::env::var("S85_TOGGLE_POLICY").unwrap() == "explicit" {
        PhysicalErasurePolicy::ExplicitMaintenance
    } else {
        PhysicalErasurePolicy::Autonomous
    };
    let engine = Arc::new(
        Engine::open_with_choice_and_config(
            dir.path().join("toggle.sqlite"),
            EmbedderChoice::None,
            EngineConfig { physical_erasure_policy: Some(policy), ..Default::default() },
        )
        .unwrap()
        .engine,
    );
    let _sub = engine.subscribe(Arc::new(Toggle(Arc::downgrade(&engine))));
    engine.set_profiling(true).unwrap();
    assert_eq!(engine.query_i64_col_for_test("SELECT 1").unwrap(), vec![1]);
    engine.close().unwrap();
}
#[test]
fn profile_callback_can_toggle_profiling_without_recursively_locking_sqlite() {
    let mut outcomes = Vec::new();
    let capture_dir = tempfile::tempdir().unwrap();
    for policy in ["autonomous", "explicit"] {
        let exact = crate::child_test::child_exact_name(module_path!(), "profile_toggle_child");
        let stdout_path = capture_dir.path().join(format!("{policy}.stdout"));
        let stderr_path = capture_dir.path().join(format!("{policy}.stderr"));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", exact.as_str(), "--ignored", "--nocapture"])
            .env("S85_TOGGLE_POLICY", policy)
            .stdout(crate::child_test::stdio_file(&stdout_path))
            .stderr(crate::child_test::stdio_file(&stderr_path))
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let ok = status.is_some_and(|s| s.success());
        if ok {
            crate::child_test::assert_child_ran_one_test(
                &std::fs::read_to_string(&stdout_path).unwrap(),
                &exact,
            );
        }
        outcomes.push((policy, ok));
    }
    assert!(outcomes.iter().all(|(_, ok)| *ok), "profile callback setter deadlocked: {outcomes:?}");
}

struct ClosingSubscriber {
    engine: Weak<Engine>,
    observed: Arc<std::sync::atomic::AtomicBool>,
}
impl Subscriber for ClosingSubscriber {
    fn on_event(&self, _: &fathomdb_engine::lifecycle::Event) {}
    fn on_profile(&self, _: &ProfileRecord) {
        let engine = self.engine.upgrade().unwrap();
        let busy = matches!(
            engine.close(),
            Err(EngineError::Maintenance(MaintenanceError::MaintenanceBusy))
        );
        self.observed.store(busy, std::sync::atomic::Ordering::Release);
    }
}
#[test]
#[ignore]
fn profile_close_child() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(
        Engine::open_with_choice_and_config(
            dir.path().join("profile-close.sqlite"),
            EmbedderChoice::None,
            EngineConfig {
                physical_erasure_policy: Some(PhysicalErasurePolicy::ExplicitMaintenance),
                ..Default::default()
            },
        )
        .unwrap()
        .engine,
    );
    let observed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let _sub = engine.subscribe(Arc::new(ClosingSubscriber {
        engine: Arc::downgrade(&engine),
        observed: observed.clone(),
    }));
    engine.set_profiling(true).unwrap();
    engine.read_get("absent", &ReadView::default()).unwrap();
    assert!(observed.load(std::sync::atomic::Ordering::Acquire));
    engine.close().unwrap();
}
struct ClosingEmbedder {
    engine: Mutex<Option<Weak<Engine>>>,
    observed: std::sync::atomic::AtomicBool,
}
impl fathomdb_embedder_api::Embedder for ClosingEmbedder {
    fn identity(&self) -> fathomdb_embedder_api::EmbedderIdentity {
        fathomdb_embedder_api::EmbedderIdentity::new("slice85callback", "fixed", 8)
    }
    fn embed(&self, _: &str) -> Result<Vec<f32>, fathomdb_embedder_api::EmbedderError> {
        let engine = self.engine.lock().unwrap().as_ref().and_then(Weak::upgrade);
        if let Some(engine) = engine {
            let close = matches!(
                engine.close(),
                Err(EngineError::Maintenance(MaintenanceError::MaintenanceBusy))
            );
            let begin = matches!(
                engine.begin_erasure_maintenance(0),
                Err(EngineError::Maintenance(MaintenanceError::SelfPinnedReader))
            );
            self.observed.store(close && begin, std::sync::atomic::Ordering::Release);
        }
        Ok(vec![1.; 8])
    }
}
#[test]
#[ignore]
fn provider_close_child() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(ClosingEmbedder {
        engine: Mutex::new(None),
        observed: std::sync::atomic::AtomicBool::new(false),
    });
    let engine = Arc::new(
        Engine::open_with_test_choice_and_config_for_test(
            dir.path().join("provider-close.sqlite"),
            TestEmbedderChoice::Caller(provider.clone()),
            EngineConfig {
                physical_erasure_policy: Some(PhysicalErasurePolicy::ExplicitMaintenance),
                ..Default::default()
            },
        )
        .unwrap()
        .engine,
    );
    *provider.engine.lock().unwrap() = Some(Arc::downgrade(&engine));
    engine.embed_text("caller text").unwrap();
    assert!(provider.observed.load(std::sync::atomic::Ordering::Acquire));
    engine.close().unwrap();
}
#[test]
fn callback_close_and_begin_refuse_self_drain_without_deadlock() {
    let capture_dir = tempfile::tempdir().unwrap();
    for child_name in ["profile_close_child", "provider_close_child"] {
        let exact = crate::child_test::child_exact_name(module_path!(), child_name);
        let stdout_path = capture_dir.path().join(format!("{child_name}.stdout"));
        let stderr_path = capture_dir.path().join(format!("{child_name}.stderr"));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", exact.as_str(), "--ignored", "--nocapture"])
            .stdout(crate::child_test::stdio_file(&stdout_path))
            .stderr(crate::child_test::stdio_file(&stderr_path))
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert!(status.is_some_and(|status| status.success()), "self-drain callback: {child_name}");
        crate::child_test::assert_child_ran_one_test(
            &std::fs::read_to_string(&stdout_path).unwrap(),
            &exact,
        );
    }
}
