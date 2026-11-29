use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

use fathomdb_engine::Engine;
use fathomdb_schema::SQLITE_SUFFIX;
use tempfile::TempDir;

// AC-021 measures `Engine::rebuild_projections`, which only exists behind the
// `operator` feature (dev/design/bindings.md's recovery-clean default
// surface). These imports are exclusive to AC-021 and its CapturingSubscriber
// helper below, so they stay gated rather than widening the release-default
// engine surface; the workspace verify gate unifies `operator` on for
// `fathomdb-cli`, so AC-021 still runs under `cargo test --workspace`.
#[cfg(feature = "operator")]
use fathomdb_engine::lifecycle::{Event, EventCategory, EventSource};
#[cfg(feature = "operator")]
use fathomdb_engine::{ProjectionRole, ProjectionSpec};
#[cfg(feature = "operator")]
use std::collections::BTreeSet;
#[cfg(feature = "operator")]
use std::sync::{Arc, Mutex};

fn db_path(dir: &TempDir, name: &str) -> std::path::PathBuf {
    dir.path().join(format!("{name}{SQLITE_SUFFIX}"))
}

fn current_test_binary() -> std::path::PathBuf {
    std::env::current_exe().expect("test binary path")
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> bool {
    let started = Instant::now();
    loop {
        if child.try_wait().expect("poll child").is_some() {
            return true;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn ac_022a_close_releases_lock_for_sibling_process() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir, "lock_release");

    let opened = Engine::open(&path).expect("parent open");
    opened.engine.close().expect("parent close");

    let exact = crate::child_test::child_exact_name(module_path!(), "child_open_and_close");
    let stdout_path = dir.path().join("lock_release.stdout");
    let stderr_path = dir.path().join("lock_release.stderr");
    let mut child = Command::new(current_test_binary())
        .arg("--exact")
        .arg(&exact)
        .arg("--ignored")
        .env("FATHOMDB_TEST_DB_PATH", &path)
        .stdout(crate::child_test::stdio_file(&stdout_path))
        .stderr(crate::child_test::stdio_file(&stderr_path))
        .spawn()
        .expect("spawn child");

    assert!(wait_with_timeout(&mut child, Duration::from_secs(1)));
    assert!(child.wait().expect("child status").success());
    crate::child_test::assert_child_ran_one_test(
        &std::fs::read_to_string(&stdout_path).unwrap(),
        &exact,
    );
}

#[test]
fn ac_022b_close_does_not_leak_file_descriptors() {
    // Run in a sibling child process so FD accounting is local to the
    // open/close window, not contaminated by parallel tests in the parent
    // test binary. P-FD-TOL = 5 per `dev/acceptance.md` parameter table.
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir, "fd_leak");
    let exact = crate::child_test::child_exact_name(module_path!(), "child_fd_leak_open_close");
    let stdout_path = dir.path().join("fd_leak.stdout");
    let stderr_path = dir.path().join("fd_leak.stderr");
    let mut child = Command::new(current_test_binary())
        .arg("--exact")
        .arg(&exact)
        .arg("--ignored")
        .env("FATHOMDB_TEST_DB_PATH", &path)
        .stdout(crate::child_test::stdio_file(&stdout_path))
        .stderr(crate::child_test::stdio_file(&stderr_path))
        .spawn()
        .expect("spawn child");
    assert!(wait_with_timeout(&mut child, Duration::from_secs(5)));
    assert!(child.wait().expect("child status").success());
    crate::child_test::assert_child_ran_one_test(
        &std::fs::read_to_string(&stdout_path).unwrap(),
        &exact,
    );
}

#[test]
#[ignore]
fn child_fd_leak_open_close() {
    let path = std::env::var_os("FATHOMDB_TEST_DB_PATH").expect("db path");
    let before = fd_count();
    let opened = Engine::open(path).expect("child open");
    opened.engine.close().expect("child close");
    let after = fd_count();
    assert!(after <= before + 5, "fd leak: before={before} after={after}");
}

#[test]
fn ac_022c_process_exits_within_five_seconds_after_close_returns() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir, "exit_timing");
    let marker = dir.path().join("close-returned.marker");
    let exact =
        crate::child_test::child_exact_name(module_path!(), "child_open_close_print_after_close");
    let stdout_path = dir.path().join("exit_timing.stdout");
    let stderr_path = dir.path().join("exit_timing.stderr");
    let mut child = Command::new(current_test_binary())
        .arg("--exact")
        .arg(&exact)
        .arg("--ignored")
        .env("FATHOMDB_TEST_DB_PATH", &path)
        .env("FATHOMDB_TEST_CLOSE_MARKER", &marker)
        .stdout(crate::child_test::stdio_file(&stdout_path))
        .stderr(crate::child_test::stdio_file(&stderr_path))
        .spawn()
        .expect("spawn child");

    let marker_wait = Instant::now();
    while !marker.exists() {
        assert!(marker_wait.elapsed() < Duration::from_secs(5), "close marker not written");
        thread::sleep(Duration::from_millis(10));
    }

    let started = Instant::now();
    assert!(wait_with_timeout(&mut child, Duration::from_secs(5)));
    assert!(started.elapsed() <= Duration::from_secs(5));
    assert!(child.wait().expect("child status").success());
    crate::child_test::assert_child_ran_one_test(
        &std::fs::read_to_string(&stdout_path).unwrap(),
        &exact,
    );
}

#[test]
#[ignore]
fn child_open_and_close() {
    let path = std::env::var_os("FATHOMDB_TEST_DB_PATH").expect("db path");
    let opened = Engine::open(path).expect("child open");
    opened.engine.close().expect("child close");
}

#[test]
#[ignore]
fn child_open_close_print_after_close() {
    let path = std::env::var_os("FATHOMDB_TEST_DB_PATH").expect("db path");
    let marker = std::env::var_os("FATHOMDB_TEST_CLOSE_MARKER").expect("close marker");
    let opened = Engine::open(path).expect("child open");
    opened.engine.close().expect("child close");
    std::fs::write(marker, b"CLOSE_RETURNED").expect("write close marker");
}

#[cfg(unix)]
fn fd_count() -> usize {
    // `/dev/fd` exists on Linux (symlink to `/proc/self/fd`) and macOS (devfs).
    std::fs::read_dir("/dev/fd").expect("fd directory").count()
}

#[cfg(windows)]
fn fd_count() -> usize {
    // Windows has no per-process FD table; use the kernel handle count as a
    // proxy. Sufficient for before/after delta leak detection.
    extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn GetProcessHandleCount(
            h_process: *mut core::ffi::c_void,
            pdw_handle_count: *mut u32,
        ) -> i32;
    }
    let mut count: u32 = 0;
    let ok = unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) };
    assert!(ok != 0, "GetProcessHandleCount failed");
    count as usize
}

// AC-021 measures `Engine::rebuild_projections`, which only exists behind the
// `operator` feature (dev/design/bindings.md's recovery-clean default
// surface). CapturingSubscriber and AC-021 below are exclusive to that
// feature, so they stay gated rather than widening the release-default
// engine surface; the workspace verify gate unifies `operator` on for
// `fathomdb-cli`, so AC-021 still runs under `cargo test --workspace`.
#[cfg(feature = "operator")]
#[derive(Default)]
struct CapturingSubscriber {
    events: Mutex<Vec<Event>>,
}

#[cfg(feature = "operator")]
impl fathomdb_engine::lifecycle::Subscriber for CapturingSubscriber {
    fn on_event(&self, event: &Event) {
        self.events.lock().unwrap().push(event.clone());
    }
}

// AC-021: Zero SQLITE_SCHEMA warnings under concurrent reads + admin DDL.
//
// Runtime-budget category: 5 s smoke (default) vs 60 s spec-conforming.
// `agent-verify.sh` runs the 5 s smoke; the 60 s spec-conforming window
// is exercised only by `scripts/check.sh` with `AGENT_LONG=1`. The smoke
// run does not satisfy the AC's measurement protocol on its own.
// Catalog: `dev/test-plan.md` § Implementation Order step 3.
#[cfg(feature = "operator")]
#[test]
fn ac_021_zero_sqlite_schema_warnings_under_concurrent_reads_and_ddl() {
    use fathomdb_engine::PreparedWrite;
    use std::sync::atomic::{AtomicBool, Ordering};

    let dir = TempDir::new().unwrap();
    let opened = Engine::open(dir.path().join("schema_flood.sqlite")).expect("open");
    let engine = Arc::new(opened.engine);

    let sink = Arc::new(CapturingSubscriber::default());
    let _sub = engine.subscribe(sink.clone());

    let stop = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::new();

    for _ in 0..8 {
        let engine = Arc::clone(&engine);
        let stop = Arc::clone(&stop);
        handles.push(thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let _ = engine.search("hello");
            }
        }));
    }

    let ddl_handle = {
        let engine = Arc::clone(&engine);
        let stop = Arc::clone(&stop);
        thread::spawn(move || {
            let mut tick: u64 = 0;
            let mut projection_add_drop_cycles = 0_u64;
            let mut projection_rebuilds = 0_u64;
            while !stop.load(Ordering::Relaxed) {
                let name = format!("things_{}", tick % 4);
                let _ = engine.write(&[PreparedWrite::AdminSchema {
                    name,
                    kind: "latest_state".to_string(),
                    schema_json: "{}".to_string(),
                    retention_json: "{}".to_string(),
                }]);
                let projection_name = "ac021_owner".to_string();
                let spec = ProjectionSpec {
                    name: projection_name.clone(),
                    roles: BTreeSet::from([ProjectionRole::Filterable]),
                    fts: None,
                    vector: None,
                    source: None,
                    entity_class: fathomdb_engine::PropertyEntityClass::Node,
                };
                if engine.configure_projections(&[spec], &[]).is_ok() {
                    if engine.rebuild_projections().is_ok() {
                        projection_rebuilds += 1;
                    }
                    if engine
                        .configure_projections(
                            &[],
                            &[fathomdb_engine::ProjectionTarget::node(projection_name)],
                        )
                        .is_ok()
                    {
                        projection_add_drop_cycles += 1;
                    }
                }
                tick = tick.wrapping_add(1);
                thread::sleep(Duration::from_millis(1000));
            }
            (projection_add_drop_cycles, projection_rebuilds)
        })
    };

    let window_secs = if std::env::var_os("AGENT_LONG").is_some() { 60 } else { 5 };
    thread::sleep(Duration::from_secs(window_secs));
    stop.store(true, Ordering::Relaxed);

    for handle in handles {
        handle.join().expect("reader thread");
    }
    let (projection_add_drop_cycles, projection_rebuilds) = ddl_handle.join().expect("ddl thread");
    assert!(projection_add_drop_cycles >= 1, "projection add/drop workload did not execute");
    assert!(projection_rebuilds >= 1, "projection rebuild workload did not execute");

    let captured = sink.events.lock().unwrap();
    // AC-021 dispatches on the stable error code, not on every error
    // event. SQLITE_SCHEMA carries `source=SqliteInternal`; engine-side
    // errors (`StorageError`, etc.) flow through the same subscriber
    // path but do not satisfy the AC's `code == SQLITE_SCHEMA` clause.
    let schema_errors = captured
        .iter()
        .filter(|e| {
            e.source == EventSource::SqliteInternal
                && e.category == EventCategory::Error
                && e.code == Some("SQLITE_SCHEMA")
        })
        .count();
    assert_eq!(
        schema_errors, 0,
        "expected zero SQLITE_SCHEMA error events under concurrent reads + DDL"
    );
    eprintln!(
        "AC021_RESULT duration_seconds={window_secs} projection_add_drop_cycles={projection_add_drop_cycles} \
         projection_rebuilds={projection_rebuilds} sqlite_schema={schema_errors}"
    );
}
