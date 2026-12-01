use crate::identity::migrated_revision_id_for_test as legacy_revision_id;
use crate::reader_pool::{ReaderRequest, READER_POOL_SIZE};
use crate::{
    acquire_lock_without_metadata_mutation, install_admission_locked_hook_for_test,
    prepare_search_statement, DeviceResolution, Engine, EngineOpenError, LoaderInfo,
    TestEmbedderChoice, PROJECTION_WORKERS,
};
use fathomdb_embedder::{
    DeviceResolutionReason, EffectiveEmbedDevice, EmbedDevicePolicy, NoopEmbedder,
};
use fathomdb_embedder_api::Embedder;
use rusqlite::Connection;
#[cfg(windows)]
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Barrier};
use std::thread;
use tempfile::TempDir;

#[cfg(windows)]
#[test]
fn sqlite_runtime_path_simplifies_only_safe_local_drive_paths() {
    use crate::connection_runtime::sqlite_runtime_path;

    let short = Path::new(r"\\?\C:\ci\safe\db.sqlite");
    assert_eq!(sqlite_runtime_path(short), Path::new(r"C:\ci\safe\db.sqlite"));
    assert!(crate::open::sqlite_uri(short, "mode=ro").starts_with("file:C%3A"));

    let reserved = Path::new(r"\\?\C:\ci\NUL.txt");
    assert_eq!(sqlite_runtime_path(reserved), reserved);
    let trailing_dot = Path::new(r"\\?\C:\ci\trailing.");
    assert_eq!(sqlite_runtime_path(trailing_dot), trailing_dot);
    let unc = Path::new(r"\\server\share\db.sqlite");
    assert_eq!(sqlite_runtime_path(unc), unc);

    let long = format!(r"\\?\C:\{}\db.sqlite", "segment1234\\".repeat(27));
    assert!(long.len() > 260);
    assert_eq!(sqlite_runtime_path(Path::new(&long)), Path::new(&long));
}

#[test]
fn local_verbatim_path_needs_newer_sqlite_decides_by_version_alone() {
    use crate::connection_runtime::{
        local_verbatim_path_needs_newer_sqlite, SQLITE_LOCAL_VERBATIM_WAL_FIX,
    };

    let local = r"\\?\C:\ci\NUL.txt";
    assert_eq!(SQLITE_LOCAL_VERBATIM_WAL_FIX, 3_053_003);
    assert!(local_verbatim_path_needs_newer_sqlite(local, false, 3_053_002));
    assert!(!local_verbatim_path_needs_newer_sqlite(local, false, 3_053_003));
    assert!(!local_verbatim_path_needs_newer_sqlite(local, false, 3_054_001));
    assert!(!local_verbatim_path_needs_newer_sqlite(local, true, 3_053_002));
    for remote in [r"\\server\share\db.sqlite", r"\\?\UNC\server\share\db.sqlite"] {
        assert!(!local_verbatim_path_needs_newer_sqlite(remote, false, 3_053_002));
    }
}

#[cfg(windows)]
#[test]
fn windows_trailing_component_cannot_change_database_identity() {
    use crate::connection_runtime::sqlite_windows_path_has_trailing_dot_or_space;

    assert!(sqlite_windows_path_has_trailing_dot_or_space(Path::new(r"\\?\C:\ci\db.")));
    assert!(sqlite_windows_path_has_trailing_dot_or_space(Path::new(r"\\?\C:\ci\dir \db.sqlite")));
    assert!(!sqlite_windows_path_has_trailing_dot_or_space(Path::new(r"\\?\C:\ci\safe\db.sqlite")));
}

#[cfg(windows)]
#[test]
fn engine_open_refuses_trailing_dot_before_database_or_lock_creation() {
    let dir = TempDir::new().expect("tempdir");
    let parent = dir.path().canonicalize().expect("canonical directory");
    let requested = parent.join("trailing.");
    let normalized_alias = parent.join("trailing");
    let lock = crate::open::lock_path(&requested);

    let error = match Engine::open(&requested) {
        Ok(_) => panic!("trailing-dot path opened"),
        Err(error) => error,
    };
    assert!(
        matches!(error, EngineOpenError::Io { message } if message.contains("trailing dot or space component"))
    );
    assert!(!requested.exists());
    assert!(!normalized_alias.exists());
    assert!(!lock.exists());
}

#[test]
fn current_opener_holds_lock_before_admission_classification() {
    // A runtime poisoned by an earlier raw connection must fail here, not
    // strand the rendezvous below when the opener returns early.
    crate::configure_runtime_for_open().unwrap();
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("current-wins.sqlite");
    let rendezvous = Arc::new(Barrier::new(2));
    install_admission_locked_hook_for_test(path.clone(), Arc::clone(&rendezvous));

    let opener_path = path.clone();
    let current = thread::spawn(move || Engine::open(opener_path));
    rendezvous.wait();

    let older_installed_schema = match acquire_lock_without_metadata_mutation(&path) {
        Ok(pending) => {
            let lock = pending.initialize().expect("initialize older lock");
            let connection = Connection::open(&path).expect("open older database");
            connection.pragma_update(None, "user_version", 33).expect("install schema 33");
            connection.close().expect("close older database");
            drop(lock);
            true
        }
        Err(EngineOpenError::DatabaseLocked { holder_pid }) => {
            assert_eq!(holder_pid, None, "metadata remains untouched during admission");
            false
        }
        Err(other) => panic!("unexpected competing opener result: {other:?}"),
    };

    rendezvous.wait();
    assert!(!older_installed_schema, "the losing older opener must not install schema 33");
    let opened = current.join().expect("current opener thread").expect("current open");
    assert_eq!(opened.report.schema_version_before, 0);
    assert_eq!(opened.report.schema_version_after, 40);
    assert_eq!(opened.report.migration_steps.last().map(|step| step.step_id), Some(40));
    opened.engine.close().expect("close current engine");
}

#[test]
fn statement_reuse_refreshes_alternating_bindings() {
    crate::configure_runtime_for_open().unwrap();
    let connection = Connection::open_in_memory().expect("open");
    connection
        .execute_batch(
            "CREATE TABLE values_by_id(id INTEGER PRIMARY KEY, value TEXT);\
             INSERT INTO values_by_id VALUES(1, 'one'), (2, 'two');",
        )
        .expect("seed");
    let mut reuse = Vec::new();
    for (id, expected) in [(1_i64, "one"), (2, "two"), (1, "one")] {
        let mut statement =
            prepare_search_statement(&connection, "SELECT value FROM values_by_id WHERE id=?1")
                .expect("prepare");
        reuse.push(statement.was_reused());
        let actual: String = statement.query_row([id], |row| row.get(0)).expect("query");
        assert_eq!(actual, expected);
    }
    assert_eq!(reuse, [false, true, true]);
}

#[test]
fn statement_reuse_releases_rows_and_recovers_after_error() {
    crate::configure_runtime_for_open().unwrap();
    let mut connection = Connection::open_in_memory().expect("open");
    connection
        .execute_batch("CREATE TABLE item(value INTEGER); INSERT INTO item VALUES(7)")
        .expect("seed");
    let transaction = connection.transaction().expect("transaction");
    {
        let mut statement =
            prepare_search_statement(&transaction, "SELECT value FROM item WHERE value=?1")
                .expect("prepare");
        assert!(statement.query_row([9_i64], |row| row.get::<_, i64>(0)).is_err());
    }
    {
        let mut statement =
            prepare_search_statement(&transaction, "SELECT value FROM item WHERE value=?1")
                .expect("reprepare");
        assert!(statement.was_reused());
        assert_eq!(statement.query_row([7_i64], |row| row.get::<_, i64>(0)).unwrap(), 7);
    }
    transaction.commit().expect("commit after statement release");
}

#[test]
fn statement_reuse_reprepares_after_schema_change() {
    crate::configure_runtime_for_open().unwrap();
    let connection = Connection::open_in_memory().expect("open");
    connection
        .execute_batch(
            "CREATE TABLE item(id INTEGER PRIMARY KEY, value TEXT);\
             INSERT INTO item VALUES(1, 'before');",
        )
        .expect("seed");
    {
        let mut statement =
            prepare_search_statement(&connection, "SELECT value FROM item WHERE id=?1")
                .expect("prepare");
        assert_eq!(statement.query_row([1_i64], |row| row.get::<_, String>(0)).unwrap(), "before");
    }
    connection.execute_batch("ALTER TABLE item ADD COLUMN extra TEXT").expect("alter");
    let mut statement = prepare_search_statement(&connection, "SELECT value FROM item WHERE id=?1")
        .expect("cached prepare");
    assert!(statement.was_reused());
    assert_eq!(statement.query_row([1_i64], |row| row.get::<_, String>(0)).unwrap(), "before");
    assert!(statement.reprepare_count() >= 1, "SQLite must reprepare after schema change");
}

#[test]
fn statement_reuse_recovers_after_concurrent_schema_change() {
    crate::configure_runtime_for_open().unwrap();
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("statement-cache.sqlite");
    let reader = Connection::open(&path).expect("reader");
    reader.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE item(id INTEGER PRIMARY KEY, value TEXT); INSERT INTO item VALUES(1, 'before');").expect("seed");
    {
        let mut statement = prepare_search_statement(&reader, "SELECT value FROM item WHERE id=?1")
            .expect("prepare");
        assert_eq!(statement.query_row([1_i64], |row| row.get::<_, String>(0)).unwrap(), "before");
    }
    let writer_path = path.clone();
    thread::spawn(move || {
        Connection::open(writer_path)
            .expect("writer")
            .execute_batch("ALTER TABLE item ADD COLUMN extra TEXT")
            .expect("alter");
    })
    .join()
    .expect("ddl thread");
    let mut statement = prepare_search_statement(&reader, "SELECT value FROM item WHERE id=?1")
        .expect("cached prepare");
    assert!(statement.was_reused());
    assert_eq!(statement.query_row([1_i64], |row| row.get::<_, String>(0)).unwrap(), "before");
    assert!(statement.reprepare_count() >= 1);
}

#[test]
fn reader_search_pause_is_engine_owned() {
    use crate::arm_reader_search_hook_for_test;
    use std::time::Duration;
    let directory = tempfile::TempDir::new().unwrap();
    let intended = Engine::open(directory.path().join("intended.sqlite")).unwrap().engine;
    let unrelated = Engine::open(directory.path().join("unrelated.sqlite")).unwrap().engine;
    let pause = arm_reader_search_hook_for_test(&intended);
    unrelated.search("needle").unwrap();
    assert!(
        pause.wait_ready(Duration::ZERO).is_err(),
        "unrelated engine consumed the intended pause"
    );
    // A readiness timeout cancels even while its guard remains alive.
    intended.search("needle").unwrap();
    assert!(pause.wait_ready(Duration::ZERO).is_err(), "cancelled pause was consumed");
    let timed_out = pause;
    let pause = arm_reader_search_hook_for_test(&intended);
    drop(timed_out); // stale custody must not disarm the replacement pause.
    std::thread::scope(|scope| {
        let search = scope.spawn(|| intended.search("needle"));
        pause.wait_ready(Duration::from_secs(15)).unwrap();
        pause.release();
        search.join().unwrap().unwrap();
    });
    drop(pause);
    // Cancellation before arrival must disarm the seam without parking a worker.
    drop(arm_reader_search_hook_for_test(&intended));
    intended.search("needle").unwrap();
    // Cancellation after arrival must release before a scoped join, including unwind.
    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        std::thread::scope(|scope| {
            let pause = arm_reader_search_hook_for_test(&intended);
            let search = scope.spawn(|| intended.search("needle"));
            pause.wait_ready(Duration::from_secs(15)).unwrap();
            let _search = search;
            panic!("controlled pause-owner unwind");
        });
    }));
    assert!(unwind.is_err());
    intended.search("needle").unwrap();
}

#[test]
fn profile_context_release_follows_callback_and_connection_teardown() {
    use crate::{Mutex, ProfileReleaseObserver};
    use fathomdb_schema::SQLITE_SUFFIX;
    for explicit_close in [true, false] {
        let directory = tempfile::TempDir::new().unwrap();
        let opened =
            Engine::open(directory.path().join(format!("profile-lifetime{SQLITE_SUFFIX}")))
                .unwrap();
        let engine = opened.engine;
        for _ in 0..READER_POOL_SIZE {
            engine.search("profile-lifetime").unwrap();
        }
        let observer = Arc::new(ProfileReleaseObserver {
            registry: Arc::clone(&engine.managed_connections),
            live_workers: engine.reader_pool.live_workers_for_test(),
            releases: Mutex::new(Vec::new()),
            custody: Mutex::new(Vec::new()),
        });
        {
            let mut contexts = engine.profile_contexts.lock().unwrap();
            assert_eq!(contexts.contexts.len(), 9, "primary and eight readers");
            assert!(contexts
                .contexts
                .iter()
                .all(|context| !context.callback_uninstalled.load(Ordering::SeqCst)));
            contexts.observer = Some(Arc::clone(&observer));
        }
        assert!(observer.registry.exact_live(PROJECTION_WORKERS));
        if explicit_close {
            engine.close().unwrap();
        }
        drop(engine);
        let releases = observer.releases.lock().unwrap();
        assert_eq!(releases.len(), 9);
        for fact in releases.iter() {
            assert!(
                fact.callback_uninstalled,
                "profile callback still installed at context release"
            );
            assert!(
                fact.live_connections.is_empty(),
                "managed connections still live: {:?}",
                fact.live_connections
            );
            assert_eq!(fact.live_workers, 0, "reader workers still live at context release");
        }
        assert!(observer.registry.live.lock().unwrap().is_empty());
        assert_eq!(observer.live_workers.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn reader_request_envelope_stays_bounded_as_search_capabilities_grow() {
    assert!(
        std::mem::size_of::<ReaderRequest>() <= 128,
        "reader requests cross a bounded channel on every query; box capability payloads instead of inflating the envelope (actual={} bytes)",
        std::mem::size_of::<ReaderRequest>()
    );
}

#[test]
fn legacy_revision_derivation_is_stable_and_tuple_sensitive_without_persisting_an_owner() {
    let revision = legacy_revision_id("node", 42, Some("legacy-source"), Some("AéB"));
    assert_eq!(revision, legacy_revision_id("node", 42, Some("legacy-source"), Some("AéB")));
    assert!(revision.starts_with("_fdb:m:"));
    assert_eq!(revision.len(), "_fdb:m:".len() + 64);
    assert!(revision["_fdb:m:".len()..].bytes().all(|byte| byte.is_ascii_hexdigit()));

    for changed in [
        legacy_revision_id("edge", 42, Some("legacy-source"), Some("AéB")),
        legacy_revision_id("node", 43, Some("legacy-source"), Some("AéB")),
        legacy_revision_id("node", 42, None, Some("AéB")),
        legacy_revision_id("node", 42, Some("legacy-source"), Some("different")),
        legacy_revision_id("node", 42, Some("legacy-source"), None),
    ] {
        assert_ne!(changed, revision);
    }
}

#[test]
fn loader_device_resolution_reaches_open_report_once() {
    let dir = TempDir::new().expect("temp dir");
    let embedder: Arc<dyn Embedder> = Arc::new(NoopEmbedder::default());
    let identity = embedder.identity();
    let resolution = DeviceResolution {
        requested_policy: EmbedDevicePolicy::Auto,
        cuda_compiled: false,
        effective_device: EffectiveEmbedDevice::Cpu,
        visible_cuda_devices: Vec::new(),
        selected_cuda_uuid: None,
        reason: Some(DeviceResolutionReason::CudaNotCompiled),
    };
    let opened = Engine::open_with_embedder_and_subscriber(
        dir.path().join("device-resolution.sqlite"),
        identity,
        Some(embedder),
        Some(LoaderInfo {
            download_ms: None,
            events: Vec::new(),
            device_resolution: resolution.clone(),
            gpu_allocation_witness: None,
        }),
        None,
        &mut |_| {},
    )
    .expect("open with the already-resolved default device");

    assert_eq!(opened.report.embedder_device_resolution, Some(resolution));
    // D-80.6-6 — the loader path carries a witness only when it measured
    // one; a resolution alone never synthesizes a record.
    assert_eq!(opened.report.embedder_gpu_allocation_witness, None);
}

#[test]
fn caller_device_resolution_reaches_open_report_once() {
    let dir = TempDir::new().expect("temp dir");
    let resolution = DeviceResolution {
        requested_policy: EmbedDevicePolicy::Auto,
        cuda_compiled: true,
        effective_device: EffectiveEmbedDevice::Cpu,
        visible_cuda_devices: Vec::new(),
        selected_cuda_uuid: None,
        reason: Some(DeviceResolutionReason::CudaProbeFailed),
    };
    let opened = Engine::open_with_test_choice_for_test(
        dir.path().join("caller-device-resolution.sqlite"),
        TestEmbedderChoice::CallerWithDeviceResolution {
            embedder: Arc::new(NoopEmbedder::default()),
            device_resolution: resolution.clone(),
        },
    )
    .expect("caller-supplied resolution opens");

    assert_eq!(opened.report.embedder_device_resolution, Some(resolution));
}

#[cfg(unix)]
#[test]
fn pr06_lock_symlink_is_refused_without_touching_target() {
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("symlink-lock.sqlite");
    let target = dir.path().join("victim.txt");
    std::fs::write(&target, b"DO_NOT_OVERWRITE").expect("write victim");
    let lock = crate::open::lock_path(&db_path);
    std::os::unix::fs::symlink(&target, &lock).expect("create symlink");

    let err = match Engine::open(&db_path) {
        Ok(_) => panic!("opening with symlink .lock must fail closed"),
        Err(err) => err,
    };
    assert!(matches!(err, EngineOpenError::Io { .. }), "expected Io error, got {err:?}");
    assert_eq!(
        std::fs::read(&target).expect("read victim"),
        b"DO_NOT_OVERWRITE",
        "symlink target must remain completely untouched"
    );
}

#[test]
fn incompatible_schema_refusal_cleans_up_created_lock_file() {
    crate::configure_runtime_for_open().unwrap();
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("old-schema.sqlite");
    {
        let conn = Connection::open(&db_path).expect("create old sqlite");
        conn.execute_batch("CREATE TABLE dummy(id INTEGER PRIMARY KEY); PRAGMA user_version = 37;")
            .expect("seed old schema");
    }
    let lock = crate::open::lock_path(&db_path);
    assert!(!lock.exists(), "precondition: .lock absent");

    let err = match Engine::open(&db_path) {
        Ok(_) => panic!("old schema must be refused"),
        Err(err) => err,
    };
    assert!(
        matches!(err, EngineOpenError::IncompatibleSchemaVersion { seen: 37, .. }),
        "expected IncompatibleSchemaVersion, got {err:?}"
    );
    assert!(
        !lock.exists(),
        "created .lock must be removed on IncompatibleSchemaVersion refusal (SM-AC-03)"
    );
}

#[test]
fn fresh_schema40_engine_open_sets_incremental_auto_vacuum() {
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("fresh-s40.sqlite");
    let opened = Engine::open(&db_path).expect("open fresh schema 40 db");
    opened.engine.close().expect("close engine");

    let conn = Connection::open(&db_path).expect("reopen with sqlite3");
    let uv: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).expect("uv");
    let av: i64 = conn.query_row("PRAGMA auto_vacuum", [], |r| r.get(0)).expect("av");
    assert_eq!(uv, 40);
    assert_eq!(av, 2, "fresh Schema-40 Engine::open must set PRAGMA auto_vacuum = INCREMENTAL (2)");
    let (from_v, to_v, step_id, mode, backup_sha): (u32, u32, String, String, Option<String>) =
        conn.query_row(
            "SELECT from_version, to_version, step_id, mode, backup_sha256
             FROM _fathomdb_schema_migrations",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .expect("fresh Schema-40 on-disk DB must have atomic bootstrap ledger row");
    assert_eq!(
        (from_v, to_v, step_id.as_str(), mode.as_str(), backup_sha),
        (0, 40, "BOOTSTRAP", "bootstrap", None)
    );
}
