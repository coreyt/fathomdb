use crate::{admission::preflight, fixtures::database};
use std::fs;
use std::path::Path;
fn bytes(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

#[test]
fn current_existing_admission_and_refusals_preserve_product() {
    let dir = tempfile::tempdir().unwrap();
    let path = database(dir.path());
    let original = bytes(&path);
    assert_eq!(preflight(&path).unwrap().path, path);
    assert_eq!(bytes(&path), original);
    assert_eq!(preflight(&dir.path().join("missing.sqlite")).unwrap_err(), "missing");
    let empty = dir.path().join("empty.sqlite");
    fs::write(&empty, b"").unwrap();
    assert_eq!(preflight(&empty).unwrap_err(), "empty");
    assert!(bytes(&empty).is_empty());
    for suffix in ["-wal", "-journal"] {
        let sidecar = format!("{}{suffix}", path.display());
        fs::write(&sidecar, b"preserve sidecar").unwrap();
        assert_eq!(preflight(&path).unwrap_err(), "initial_sidecar");
        assert_eq!(bytes(&path), original);
        assert_eq!(bytes(Path::new(&sidecar)), b"preserve sidecar");
        fs::write(&sidecar, b"").unwrap();
    }
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("{}.lock", path.display()))
        .unwrap();
    lock.lock().unwrap();
    assert_eq!(preflight(&path).unwrap_err(), "locked");
    drop(lock);
    for version in [33_u32, 35, 37, 38] {
        let target = dir.path().join(format!("schema{version}.sqlite"));
        let mut contents = original.clone();
        contents[60..64].copy_from_slice(&version.to_be_bytes());
        fs::write(&target, &contents).unwrap();
        fs::write(format!("{}.lock", target.display()), b"lock sentinel").unwrap();
        assert_eq!(preflight(&target).unwrap_err(), "unsupported_schema");
        assert_eq!(bytes(&target), contents);
    }
    let no_lock = dir.path().join("no-lock.sqlite");
    fs::write(&no_lock, &original).unwrap();
    assert_eq!(preflight(&no_lock).unwrap_err(), "missing_lock");
    assert_eq!(bytes(&no_lock), original);
}

#[test]
fn schema_39_admission_rejects_missing_schema_39_tables_and_columns() {
    assert_eq!(fathomdb_schema::SCHEMA_VERSION, 40);
    let dir = tempfile::tempdir().unwrap();
    let base = database(dir.path());
    let clone = |name: &str| {
        let target = dir.path().join(format!("{name}.sqlite"));
        fs::copy(&base, &target).unwrap();
        fs::write(format!("{}.lock", target.display()), b"lock sentinel").unwrap();
        target
    };
    for (name, sql) in [
        ("drop-cpv", "DROP TABLE canonical_property_values;"),
        ("drop-commit-ts", "DROP TABLE _fathomdb_commit_timestamps;"),
        ("drop-vec-kinds", "DROP TABLE _fathomdb_vector_kinds;"),
        ("drop-node-props", "ALTER TABLE canonical_nodes DROP COLUMN properties;"),
        (
            "drop-node-scope",
            "DROP TRIGGER _fathomdb_read_visibility_cn_ai;\
             DROP TRIGGER _fathomdb_read_visibility_cn_au;\
             DROP TRIGGER _fathomdb_read_visibility_cn_ad;\
             DROP INDEX canonical_nodes_scope_source_id_idx;\
             DROP INDEX canonical_nodes_scope_logical_active_idx;\
             DROP INDEX canonical_nodes_scope_kind_idx;\
             DROP INDEX canonical_nodes_scope_state_active_idx;\
             DROP INDEX canonical_nodes_scope_validity_idx;\
             DROP INDEX canonical_nodes_scope_cursor_idx;\
             DROP INDEX canonical_nodes_scope_kind_cursor_page_idx;\
             DROP INDEX canonical_nodes_scope_logical_sup_idx;\
             ALTER TABLE canonical_nodes DROP COLUMN scope;",
        ),
        ("drop-edge-props", "ALTER TABLE canonical_edges DROP COLUMN properties;"),
        (
            "drop-edge-scope",
            "DROP TRIGGER _fathomdb_read_visibility_ce_ai;\
             DROP TRIGGER _fathomdb_read_visibility_ce_au;\
             DROP TRIGGER _fathomdb_read_visibility_ce_ad;\
             DROP INDEX canonical_edges_scope_source_id_idx;\
             DROP INDEX canonical_edges_scope_logical_active_idx;\
             DROP INDEX canonical_edges_scope_from_id_idx;\
             DROP INDEX canonical_edges_scope_to_id_idx;\
             DROP INDEX canonical_edges_scope_cursor_idx;\
             DROP INDEX canonical_edges_scope_from_active_idx;\
             DROP INDEX canonical_edges_scope_to_active_idx;\
             DROP INDEX canonical_edges_scope_from_sup_kind_idx;\
             DROP INDEX canonical_edges_scope_to_sup_kind_idx;\
             ALTER TABLE canonical_edges DROP COLUMN scope;",
        ),
        (
            "drop-scope-watermarks",
            "DROP TABLE _fathomdb_scope_visibility_watermarks;",
        ),
        (
            "drop-mut-scope",
            "DROP INDEX operational_mutations_scope_collection_id_idx;\
             ALTER TABLE operational_mutations DROP COLUMN scope;",
        ),
        (
            "drop-state-scope",
            "DROP TABLE operational_state;\
             CREATE TABLE operational_state(collection_name TEXT NOT NULL, record_key TEXT NOT NULL, payload_json TEXT NOT NULL, schema_id TEXT, write_cursor INTEGER NOT NULL, PRIMARY KEY(collection_name, record_key));",
        ),
        (
            "drop-ar-scope",
            "DROP TABLE _fathomdb_artifact_revisions;\
             CREATE TABLE _fathomdb_artifact_revisions(schema_version INTEGER NOT NULL, revision_id TEXT PRIMARY KEY NOT NULL, artifact_class TEXT NOT NULL, write_cursor INTEGER NOT NULL, artifact_role TEXT NOT NULL, completeness TEXT NOT NULL);",
        ),
        (
            "drop-proj-class",
            "DROP TABLE _fathomdb_projection_registry;\
             CREATE TABLE _fathomdb_projection_registry(name TEXT PRIMARY KEY NOT NULL, roles TEXT NOT NULL, fts_tokenizer TEXT, vector_embedder TEXT, vector_declared INTEGER NOT NULL DEFAULT 0, source TEXT, vector_kinds TEXT);",
        ),
        ("drop-proj-vkinds", "ALTER TABLE _fathomdb_projection_registry DROP COLUMN vector_kinds;"),
    ] {
        let target = clone(name);
        let c = rusqlite::Connection::open(&target).unwrap();
        c.execute_batch(sql).unwrap();
        drop(c);
        let before = bytes(&target);
        assert_eq!(
            preflight(&target).unwrap_err(),
            "malformed_layout",
            "missing Schema 39 layout element must fail closed: {name}"
        );
        assert_eq!(bytes(&target), before, "refused database bytes must be untouched: {name}");
    }
}

#[test]
fn logical_import_v2_stores_pass_inspector_admission_for_reembed_and_reuse_vectors() {
    use fathomdb_embedder_api::{Embedder, EmbedderError, EmbedderIdentity};
    use fathomdb_engine::{
        export_logical_archive_v2, import_logical_archive_v2, Engine, EngineConfig,
        ImportAutoVacuum, InitialState, LogicalExportV2Options, LogicalImportV2Options,
        PreparedWrite, SourceId, TestEmbedderChoice, MEAN_VEC_PIN_THRESHOLD,
    };
    use std::sync::Arc;

    struct DeterministicBge;
    impl Embedder for DeterministicBge {
        fn identity(&self) -> EmbedderIdentity {
            EmbedderIdentity::new(
                env!("INSPECTOR_DEFAULT_NAME"),
                env!("INSPECTOR_DEFAULT_REVISION"),
                env!("INSPECTOR_DEFAULT_DIMENSION").parse().unwrap(),
            )
        }
        fn embed(&self, text: &str) -> Result<Vec<f32>, EmbedderError> {
            let mut v = vec![0.0_f32; 384];
            for (i, b) in text.bytes().enumerate() {
                v[i % 384] += (b as f32 + 1.0) * 0.01;
            }
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            for x in &mut v {
                *x /= norm;
            }
            Ok(v)
        }
    }

    fathomdb_engine::configure_runtime(fathomdb_engine::RuntimeSqliteMode::Diagnostics).unwrap();
    let dir = tempfile::tempdir().unwrap();

    // Helper: seed N nodes with DeterministicBge, export with vectors, import, and verify preflight.
    let run_case = |label: &str, count: usize, reuse_vectors: bool, expect_mean_vec: bool| {
        let src_db = dir.path().join(format!("{label}_src.sqlite"));
        {
            let engine = Engine::open_with_test_choice_and_config_for_test(
                &src_db,
                TestEmbedderChoice::Caller(Arc::new(DeterministicBge)),
                EngineConfig::default(),
            )
            .unwrap()
            .engine;
            engine.configure_vector_kind_for_test("note").unwrap();
            let batch: Vec<PreparedWrite> = (0..count)
                .map(|i| PreparedWrite::Node {
                    kind: "note".to_string(),
                    body: format!("inspector admission doc {label} {i}"),
                    source_id: SourceId::new(format!("src-{label}-{i}")).unwrap(),
                    logical_id: Some(format!("doc-{label}-{i}")),
                    state: InitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: None,
                })
                .collect();
            engine.write(&batch).unwrap();
            engine.drain(30_000).unwrap();
            engine.close().unwrap();
        }
        // Reopen once to populate the 45-row TC-68 probe baseline after vector kind enrollment.
        {
            let engine = Engine::open_with_test_choice_and_config_for_test(
                &src_db,
                TestEmbedderChoice::Caller(Arc::new(DeterministicBge)),
                EngineConfig::default(),
            )
            .unwrap()
            .engine;
            engine.close().unwrap();
        }
        let archive = dir.path().join(format!("{label}.tar"));
        export_logical_archive_v2(
            &src_db,
            &archive,
            LogicalExportV2Options { include_vectors: true, include_audit: false },
        )
        .unwrap();
        let imported = dir.path().join(format!("{label}_imported.sqlite"));
        let report = import_logical_archive_v2(
            &archive,
            &imported,
            LogicalImportV2Options {
                reuse_vectors,
                auto_vacuum: ImportAutoVacuum::Incremental,
                expected_embedder: None,
            },
        )
        .unwrap();
        assert_eq!(report.mean_vec_pinned, expect_mean_vec, "{label}: mean_vec_pinned mismatch");

        // Create the required .lock sidecar (as Engine::open does) and verify inspector preflight!
        fs::write(format!("{}.lock", imported.display()), b"").unwrap();
        assert_eq!(
            preflight(&imported).unwrap().path,
            imported.canonicalize().unwrap(),
            "{label}: imported store must pass fathomdb-inspector admission"
        );
    };

    // 1. Default re-embed (`--reuse-vectors` false).
    run_case("reembed", 8, false, false);
    // 2. `--reuse-vectors` with < 256 vectors (`mean_vec IS NULL`).
    run_case("reuse_under_256", 12, true, false);
    // 3. `--reuse-vectors` with >= 256 vectors (`mean_vec` pinned).
    run_case("reuse_at_256", MEAN_VEC_PIN_THRESHOLD as usize, true, true);
}

#[test]
fn slice40_probe_6a_hot_backup_snapshot_passes_inspector_preflight() {
    use fathomdb_engine::{
        configure_runtime, Engine, InitialState, PreparedWrite, RuntimeSqliteMode, SourceId,
    };
    use tempfile::tempdir;

    configure_runtime(RuntimeSqliteMode::Diagnostics).unwrap();
    let dir = tempdir().unwrap();
    let live_db = dir.path().join("live.sqlite");
    let snapshot = dir.path().join("snapshot.sqlite");
    {
        let engine = Engine::open(&live_db).unwrap().engine;
        engine
            .write(&[PreparedWrite::Node {
                kind: "note".into(),
                body: "probe 6a hot backup payload".into(),
                source_id: SourceId::new("src-6a").unwrap(),
                logical_id: Some("probe-6a-node".into()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .unwrap();
        let report = engine.backup(&snapshot).unwrap();
        assert_eq!(report.schema_version, fathomdb_schema::SCHEMA_VERSION);
        engine.close().unwrap();
    }

    let restore_dir = tempdir().unwrap();
    let restored = restore_dir.path().join("restored.sqlite");
    fs::copy(&snapshot, &restored).unwrap();
    let opened = Engine::open(&restored).unwrap().engine;
    assert!(!opened.search_text_only("probe 6a").unwrap().results.is_empty());
    opened.close().unwrap();

    assert_eq!(
        preflight(&restored).unwrap().path,
        restored.canonicalize().unwrap(),
        "restored hot backup snapshot must pass fathomdb-inspector admission::preflight"
    );
}

#[test]
fn slice50_probe_6a_hot_backup_with_vectors_and_concurrent_erasure_passes_inspector_preflight() {
    use fathomdb_embedder_api::{Embedder, EmbedderError, EmbedderIdentity};
    use fathomdb_engine::{
        configure_runtime, Engine, EngineConfig, InitialState, PreparedWrite, RuntimeSqliteMode,
        SourceId, TestEmbedderChoice,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use tempfile::tempdir;

    struct DeterministicBge6a;
    impl Embedder for DeterministicBge6a {
        fn identity(&self) -> EmbedderIdentity {
            EmbedderIdentity::new(
                env!("INSPECTOR_DEFAULT_NAME"),
                env!("INSPECTOR_DEFAULT_REVISION"),
                env!("INSPECTOR_DEFAULT_DIMENSION").parse().unwrap(),
            )
        }
        fn embed(&self, text: &str) -> Result<Vec<f32>, EmbedderError> {
            let mut v = vec![0.0_f32; 384];
            for (i, b) in text.bytes().enumerate() {
                v[i % 384] += (b as f32 + 1.0) * 0.01;
            }
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            for x in &mut v {
                *x /= norm;
            }
            Ok(v)
        }
    }

    configure_runtime(RuntimeSqliteMode::Diagnostics).unwrap();
    let dir = tempdir().unwrap();
    let live_db = dir.path().join("live-vec-6a.sqlite");
    let snapshot = dir.path().join("snapshot-vec-6a.sqlite");
    {
        let engine = Arc::new(
            Engine::open_with_test_choice_and_config_for_test(
                &live_db,
                TestEmbedderChoice::Caller(Arc::new(DeterministicBge6a)),
                EngineConfig::default(),
            )
            .unwrap()
            .engine,
        );
        engine.configure_vector_kind_for_test("note").unwrap();
        let batch: Vec<PreparedWrite> = (0..16)
            .map(|i| PreparedWrite::Node {
                kind: "note".into(),
                body: format!("probe 6a inspector vector doc {i}"),
                source_id: SourceId::new("src-6a-vec").unwrap(),
                logical_id: Some(format!("p6a-vec-{i}")),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            })
            .collect();
        engine.write(&batch).unwrap();
        engine.drain(30_000).unwrap();

        // Real-data precondition: verify vector_default has >= 16 indexed rows before backup.
        {
            fathomdb_engine::register_sqlite_vec_extension();
            let conn = rusqlite::Connection::open_with_flags(
                &live_db,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            let vec_count: i64 =
                conn.query_row("SELECT count(*) FROM vector_default", [], |r| r.get(0)).unwrap();
            assert!(
                vec_count >= 16,
                "precondition: expected >= 16 vector_default rows, got {vec_count}"
            );
        }

        let stop = Arc::new(AtomicBool::new(false));
        let start_barrier = Arc::new(std::sync::Barrier::new(2));
        let w_engine = Arc::clone(&engine);
        let w_stop = Arc::clone(&stop);
        let w_barrier = Arc::clone(&start_barrier);
        let writer = thread::spawn(move || {
            w_barrier.wait();
            let mut idx = 0u64;
            while !w_stop.load(Ordering::Relaxed) || idx < 3 {
                w_engine
                    .write(&[PreparedWrite::Node {
                        kind: "note".into(),
                        body: format!("concurrent 6a vec {idx}"),
                        source_id: SourceId::new("src-6a-conc").unwrap(),
                        logical_id: Some(format!("p6a-conc-{idx}")),
                        state: InitialState::Active,
                        reason: None,
                        valid_from: None,
                        valid_until: None,
                        properties: None,
                    }])
                    .unwrap();
                if idx == 1 {
                    w_engine
                        .erase_source("src-6a-conc")
                        .expect("concurrent erase_source during Probe 6A backup");
                }
                idx += 1;
            }
        });

        start_barrier.wait();
        let report = engine.backup(&snapshot).unwrap();
        stop.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        engine.drain(30_000).unwrap();
        assert_eq!(report.schema_version, fathomdb_schema::SCHEMA_VERSION);
        engine.close().unwrap();
    }

    let restore_dir = tempdir().unwrap();
    let restored = restore_dir.path().join("restored-vec-6a.sqlite");
    fs::copy(&snapshot, &restored).unwrap();
    {
        let conn = rusqlite::Connection::open_with_flags(
            &restored,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let restored_vecs: i64 =
            conn.query_row("SELECT count(*) FROM vector_default", [], |r| r.get(0)).unwrap();
        assert!(
            restored_vecs >= 16,
            "restored Probe 6A snapshot must retain vector_default rows (got {restored_vecs})"
        );
    }
    fs::write(format!("{}.lock", restored.display()), b"").unwrap();
    assert_eq!(
        preflight(&restored).unwrap().path,
        restored.canonicalize().unwrap(),
        "vector-populated hot backup snapshot must pass fathomdb-inspector admission::preflight"
    );
}
