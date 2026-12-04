use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use fathomdb_engine::{
    BackupReport, CompactReport, EmbedderChoice, Engine, EngineError, PreparedWrite, ScopePolicy,
    SourceId,
};

fn node_write(logical_id: &str, body: &str, source: &str) -> PreparedWrite {
    PreparedWrite::Node {
        kind: "note".to_string(),
        body: body.to_string(),
        source_id: SourceId::new(source).expect("valid source_id"),
        logical_id: Some(logical_id.to_string()),
        state: fathomdb_engine::InitialState::Active,
        reason: None,
        valid_from: None,
        valid_until: None,
        properties: None,
    }
}

#[test]
fn slice40_backup_happy_path_and_concurrent_writes() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("live.sqlite");
    let engine = Arc::new(Engine::open(&db_path).unwrap().engine);

    for i in 0..50 {
        engine
            .write(&[node_write(
                &format!("seed-{i}"),
                &format!("seed payload {i} alpha beta gamma"),
                "src-seed",
            )])
            .unwrap();
    }

    let stop = Arc::new(AtomicBool::new(false));
    let writer_engine = Arc::clone(&engine);
    let writer_stop = Arc::clone(&stop);
    let writer = thread::spawn(move || {
        let mut idx = 0u64;
        while !writer_stop.load(Ordering::Relaxed) || idx < 3 {
            writer_engine
                .write(&[node_write(
                    &format!("concurrent-{idx}"),
                    &format!("concurrent write payload {idx}"),
                    "src-conc",
                )])
                .expect("concurrent write should succeed during hot backup");
            if idx == 1 {
                let _ = writer_engine.erase_source("src-conc");
            }
            idx += 1;
        }
        idx
    });

    let out_path = dir.path().join("snapshot.sqlite");
    let report: BackupReport = engine.backup(&out_path).expect("hot backup should succeed");

    stop.store(true, Ordering::Relaxed);
    let writes_done = writer.join().unwrap();
    assert!(writes_done >= 3);
    engine.drain(5_000).unwrap();

    assert_eq!(report.sha256.len(), 64);
    assert!(report.sha256.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    assert!(report.bytes > 0);
    assert_eq!(report.schema_version, fathomdb_schema::SCHEMA_VERSION);
    assert!(out_path.is_file());
    let sha_path = PathBuf::from(format!("{}.sha256", out_path.display()));
    assert!(sha_path.is_file());
    let sha_text = fs::read_to_string(&sha_path).unwrap();
    assert!(sha_text.starts_with(&report.sha256));

    // Restore snapshot to a fresh directory, verify search + full integrity + data-plane integrity.
    let restore_dir = tempfile::tempdir().unwrap();
    let restored_db = restore_dir.path().join("restored.sqlite");
    fs::copy(&out_path, &restored_db).unwrap();
    let restored = Engine::open(&restored_db).unwrap().engine;
    let res = restored.search_text_only("alpha").unwrap();
    assert!(!res.results.is_empty(), "restored backup must be searchable");
    let integrity = restored
        .check_integrity(fathomdb_engine::CheckIntegrityOpts { full: true })
        .expect("check_integrity");
    assert!(
        matches!(integrity.physical, fathomdb_engine::Section::Clean)
            && matches!(integrity.logical, fathomdb_engine::Section::Clean)
            && matches!(integrity.semantic, fathomdb_engine::Section::Clean),
        "restored backup must pass full check_integrity cleanly: {integrity:?}"
    );
    restored.close().unwrap();

    let dpi = fathomdb_engine::inspect_data_plane_integrity(
        &restored_db,
        fathomdb_engine::DataPlaneIntegrityRequestV1::all(10_000, 100).unwrap(),
    )
    .expect("offline data-plane-integrity on restored backup");
    assert!(dpi.findings.is_empty(), "restored backup must have 0 data-plane findings: {dpi:?}");
    engine.close().unwrap();
}

#[test]
fn slice40_backup_concurrent_same_target_single_winner_no_clobber() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("race.sqlite");
    let engine = Arc::new(Engine::open(&db_path).unwrap().engine);
    engine.write(&[node_write("r1", "race backup payload", "src-race")]).unwrap();

    let shared_out = dir.path().join("shared-snapshot.sqlite");
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let e = Arc::clone(&engine);
        let b = Arc::clone(&barrier);
        let target = shared_out.clone();
        handles.push(thread::spawn(move || {
            b.wait();
            e.backup(&target)
        }));
    }
    let results: Vec<Result<BackupReport, EngineError>> =
        handles.into_iter().map(|h| h.join().unwrap()).collect();
    let winners: Vec<&BackupReport> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
    let losers = results.iter().filter(|r| r.is_err()).count();
    assert_eq!(
        winners.len(),
        1,
        "exactly one concurrent backup to same path must win: {results:?}"
    );
    assert_eq!(losers, 1, "losing concurrent backup must fail cleanly without clobbering");

    let winner = winners[0];
    assert!(shared_out.is_file());
    assert_eq!(fs::metadata(&shared_out).unwrap().len(), winner.bytes);
    let sha_text = fs::read_to_string(format!("{}.sha256", shared_out.display())).unwrap();
    assert!(sha_text.starts_with(&winner.sha256));
    engine.close().unwrap();
}

#[test]
fn slice40_backup_negative_preconditions_and_part_preservation() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("live.sqlite");
    let engine = Engine::open(&db_path).unwrap().engine;

    // 1. Existing non-empty target refused.
    let existing = dir.path().join("existing.sqlite");
    fs::write(&existing, b"keep-me").unwrap();
    assert!(engine.backup(&existing).is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"keep-me");

    // 2. Existing 0-byte target refused.
    let empty = dir.path().join("empty.sqlite");
    fs::write(&empty, b"").unwrap();
    assert!(engine.backup(&empty).is_err());
    assert!(empty.exists());

    // 3. Pre-existing <out>.part refused AND preserved intact (never deleted).
    let with_part = dir.path().join("with-part.sqlite");
    let part_file = dir.path().join("with-part.sqlite.part");
    fs::write(&part_file, b"precious-part").unwrap();
    assert!(engine.backup(&with_part).is_err());
    assert_eq!(fs::read(&part_file).unwrap(), b"precious-part");
    assert!(!with_part.exists());

    // 4. Pre-existing <out>.sha256.part refused AND preserved intact.
    let with_sha_part = dir.path().join("with-sha-part.sqlite");
    let sha_part_file = dir.path().join("with-sha-part.sqlite.sha256.part");
    fs::write(&sha_part_file, b"precious-sha-part").unwrap();
    assert!(engine.backup(&with_sha_part).is_err());
    assert_eq!(fs::read(&sha_part_file).unwrap(), b"precious-sha-part");
    assert!(!with_sha_part.exists());

    // 5. Symlink target refused without touching symlink destination.
    #[cfg(unix)]
    {
        let victim = dir.path().join("victim.txt");
        fs::write(&victim, b"do-not-touch").unwrap();
        let sym = dir.path().join("sym.sqlite");
        std::os::unix::fs::symlink(&victim, &sym).unwrap();
        assert!(engine.backup(&sym).is_err());
        assert_eq!(fs::read(&victim).unwrap(), b"do-not-touch");
    }

    // 6. Collision with live DB path refused.
    assert!(engine.backup(&db_path).is_err());

    // 7. Closed engine returns Closing.
    engine.close().unwrap();
    let after_close = dir.path().join("after-close.sqlite");
    let err = engine.backup(&after_close).unwrap_err();
    assert!(matches!(err, EngineError::Closing), "expected Closing, got {err:?}");
    assert!(!after_close.exists());
}

#[test]
fn slice40_backup_permitted_on_read_only_scope_policy() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("ro-scope.sqlite");
    let engine = Engine::open(&db_path).unwrap().engine;
    engine.write(&[node_write("n1", "hello scope", "src-1")]).unwrap();
    engine.close().unwrap();

    let ro_config =
        fathomdb_engine::EngineConfig::default().with_scope_policy(ScopePolicy::Scoped {
            read_scopes: vec!["s1".into()],
            write_scope: None,
        });
    let ro_engine = Engine::open_with_choice_and_config(&db_path, EmbedderChoice::None, ro_config)
        .unwrap()
        .engine;
    let out = dir.path().join("ro-backup.sqlite");
    let report = ro_engine.backup(&out).expect("backup should succeed on read-only ScopePolicy");
    assert!(report.bytes > 0);
    ro_engine.close().unwrap();
}

#[test]
fn slice40_compact_incremental_churn_gdpr_and_legacy_none() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("churn.sqlite");
    let engine = Arc::new(Engine::open(&db_path).unwrap().engine);

    let canary = "GDPR_SECRET_CANARY_SLICE40_99887766";
    // Insert enough rows to allocate multiple pages, then purge half.
    for i in 0..200 {
        let body = if i % 2 == 0 {
            format!("{canary} payload padding {}", "x".repeat(512))
        } else {
            format!("retained row {i} padding {}", "y".repeat(512))
        };
        let src = if i % 2 == 0 { "src-erase" } else { "src-keep" };
        engine.write(&[node_write(&format!("row-{i}"), &body, src)]).unwrap();
    }
    engine.erase_source("src-erase").unwrap();
    // Checkpoint WAL first so `bytes_before` reflects the full allocated file size on disk.
    let _ = engine.compact(0).unwrap();
    let bytes_before = fs::metadata(&db_path).unwrap().len();

    // Run a concurrent reader while `compact` reclaims pages.
    let stop_reader = Arc::new(AtomicBool::new(false));
    let r_engine = Arc::clone(&engine);
    let r_stop = Arc::clone(&stop_reader);
    let reader = thread::spawn(move || {
        let mut reads = 0u64;
        while !r_stop.load(Ordering::Relaxed) || reads == 0 {
            let hits =
                r_engine.search_text_only("retained").expect("concurrent read during compact");
            assert!(!hits.results.is_empty());
            reads += 1;
        }
        reads
    });

    let report: CompactReport = engine.compact(4096).expect("compact should succeed");
    stop_reader.store(true, Ordering::Relaxed);
    assert!(reader.join().unwrap() > 0);

    assert_eq!(report.auto_vacuum_mode, "incremental");
    assert!(report.pages_reclaimed > 0, "expected reclaimed pages > 0: {report:?}");
    assert!(report.page_count_after < report.page_count_before);

    // Zero max_pages is a valid telemetry/checkpoint no-op; now that the concurrent
    // reader has exited, passive WAL checkpointing flushes the truncated page count
    // to the main `.sqlite` file on disk.
    let noop = engine.compact(0).unwrap();
    assert_eq!(noop.auto_vacuum_mode, "incremental");
    assert_eq!(noop.pages_reclaimed, 0);
    let bytes_after = fs::metadata(&db_path).unwrap().len();
    assert!(
        bytes_after < bytes_before,
        "expected measurable .sqlite byte shrinkage (before={bytes_before}, after={bytes_after})"
    );

    engine.close().unwrap();

    // Verify GDPR canary is absent from raw database bytes on disk.
    let raw_bytes = fs::read(&db_path).unwrap();
    assert!(
        !raw_bytes.windows(canary.len()).any(|w| w == canary.as_bytes()),
        "GDPR canary must not remain in raw sqlite bytes after erasure + compact"
    );

    // Closed engine returns Closing.
    let err = engine.compact(64).unwrap_err();
    assert!(matches!(err, EngineError::Closing), "expected Closing, got {err:?}");
}

#[test]
fn slice40_compact_legacy_auto_vacuum_none_reports_zero_reclaimed() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("legacy-none.sqlite");
    let engine = Engine::open(&db_path).unwrap().engine;
    engine.write(&[node_write("k1", "legacy body", "src-1")]).unwrap();
    engine.close().unwrap();

    // Mutate DB offline to PRAGMA auto_vacuum = NONE via VACUUM, then verify precondition!
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch("PRAGMA auto_vacuum = NONE; VACUUM;").unwrap();
        let mode: i64 = conn.query_row("PRAGMA auto_vacuum", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, 0, "precondition: DB must have auto_vacuum == NONE (0)");
    }

    let engine = Engine::open(&db_path).unwrap().engine;
    let report = engine.compact(1024).unwrap();
    assert_eq!(report.auto_vacuum_mode, "none");
    assert_eq!(report.pages_reclaimed, 0);
    engine.close().unwrap();
}

#[test]
fn slice50_probe_5b_50k_compact_concurrent_readers_and_gdpr() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("probe5b-50k.sqlite");
    let engine = Arc::new(Engine::open(&db_path).unwrap().engine);

    let canary = "GDPR_PROBE_5B_CANARY_50K_77441122";
    // Populate 50,000 rows in 1,000-row batches: half erasable across 25 source buckets
    // (1,000 rows per source bucket, within the physical erasure resource envelope), half retained.
    const TOTAL_ROWS: usize = 50_000;
    const BATCH_SIZE: usize = 1_000;
    const ERASE_BUCKETS: usize = 25;
    for batch_start in (0..TOTAL_ROWS).step_by(BATCH_SIZE) {
        let batch: Vec<PreparedWrite> = (batch_start..(batch_start + BATCH_SIZE))
            .map(|i| {
                if i % 2 == 0 {
                    let bucket = (i / 2) % ERASE_BUCKETS;
                    node_write(
                        &format!("p5b-{i}"),
                        &format!("{canary} erasable row {i} payload padding"),
                        &format!("src-erase-5b-{bucket}"),
                    )
                } else {
                    node_write(
                        &format!("p5b-{i}"),
                        &format!("retained probe5b row {i} alpha"),
                        "src-keep-5b",
                    )
                }
            })
            .collect();
        engine.write(&batch).unwrap();
    }
    engine.drain(60_000).unwrap();

    // Erase all 25,000 erasable rows across the 25 source buckets to create substantial freelist pages.
    for bucket in 0..ERASE_BUCKETS {
        engine.erase_source(&format!("src-erase-5b-{bucket}")).unwrap();
    }
    let pre = engine.compact(0).unwrap();
    assert_eq!(pre.auto_vacuum_mode, "incremental");
    assert!(
        pre.freelist_before > 0,
        "precondition: 25k erased rows must produce non-zero freelist pages: {pre:?}"
    );
    let bytes_before = fs::metadata(&db_path).unwrap().len();
    assert!(
        engine.secure_delete_enabled_for_test().unwrap(),
        "PRAGMA secure_delete must be ON (1) on writer connection"
    );
    assert!(
        engine.runtime_secure_delete_enabled_for_test().unwrap(),
        "PRAGMA secure_delete must be ON (1) on runtime connection"
    );

    // Spawn 2 concurrent reader threads synchronized via Barrier so both are actively
    // inside their read loops before `compact` reclaims pages.
    let stop = Arc::new(AtomicBool::new(false));
    let start_barrier = Arc::new(std::sync::Barrier::new(3));
    let mut readers = Vec::new();
    for _ in 0..2 {
        let r_engine = Arc::clone(&engine);
        let r_stop = Arc::clone(&stop);
        let r_barrier = Arc::clone(&start_barrier);
        readers.push(thread::spawn(move || {
            r_barrier.wait();
            let mut reads = 0u64;
            while !r_stop.load(Ordering::Relaxed) || reads < 3 {
                let hits = r_engine
                    .search_text_only("probe5b")
                    .expect("concurrent reader must not be blocked during 50k compact");
                assert!(!hits.results.is_empty(), "retained rows must remain searchable");
                reads += 1;
            }
            reads
        }));
    }

    start_barrier.wait();
    let report: CompactReport = engine.compact(65_536).expect("50k compact should succeed");
    stop.store(true, Ordering::Relaxed);
    for handle in readers {
        assert!(handle.join().unwrap() >= 3);
    }

    assert_eq!(report.auto_vacuum_mode, "incremental");
    assert!(report.pages_reclaimed > 0, "expected pages_reclaimed > 0: {report:?}");
    assert!(report.page_count_after < report.page_count_before);

    // Flush truncated page count to .sqlite now that concurrent readers have exited.
    let _ = engine.compact(0).unwrap();
    let bytes_after = fs::metadata(&db_path).unwrap().len();
    assert!(
        bytes_after < bytes_before,
        "expected measurable .sqlite byte shrinkage on 50k churn DB (before={bytes_before}, after={bytes_after})"
    );
    engine.close().unwrap();

    // Confirm 0 raw-byte occurrences of GDPR canary remain in .sqlite (PRAGMA secure_delete = ON).
    let raw_bytes = fs::read(&db_path).unwrap();
    assert!(
        !raw_bytes.windows(canary.len()).any(|w| w == canary.as_bytes()),
        "GDPR canary must be completely zeroed from raw .sqlite bytes after 50k erasure + compact"
    );
}

#[test]
fn slice50_probe_6a_hot_backup_concurrent_writes_vectors_erasure_and_verify() {
    use fathomdb_embedder_api::{Embedder, EmbedderError, EmbedderIdentity};

    struct DeterministicOfflineEmbedder;
    impl Embedder for DeterministicOfflineEmbedder {
        fn identity(&self) -> EmbedderIdentity {
            EmbedderIdentity::new("bge-small-en-v1.5-offline-test", "rev-probe6a", 384)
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

    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("probe6a-vec.sqlite");
    let engine = Arc::new(
        Engine::open_with_test_choice_and_config_for_test(
            &db_path,
            fathomdb_engine::TestEmbedderChoice::Caller(Arc::new(DeterministicOfflineEmbedder)),
            fathomdb_engine::EngineConfig::default(),
        )
        .unwrap()
        .engine,
    );
    engine.configure_vector_kind_for_test("note").unwrap();

    let seed_batch: Vec<PreparedWrite> = (0..64)
        .map(|i| {
            node_write(
                &format!("vec-seed-{i}"),
                &format!("probe 6a deterministic vector seed document {i}"),
                "src-vec-seed",
            )
        })
        .collect();
    engine.write(&seed_batch).unwrap();
    engine.drain(30_000).unwrap();

    // Real-data precondition: vector_default must have > 0 indexed rows before hot backup.
    fathomdb_engine::register_sqlite_vec_extension();
    {
        let conn = rusqlite::Connection::open_with_flags(
            &db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let vec_rows: i64 =
            conn.query_row("SELECT count(*) FROM vector_default", [], |r| r.get(0)).unwrap();
        assert!(vec_rows >= 64, "precondition: expected >= 64 vector_default rows, got {vec_rows}");
    }

    // Spawn concurrent writer synchronized via Barrier so writes/drain/erase_source overlap backup.
    let stop = Arc::new(AtomicBool::new(false));
    let start_barrier = Arc::new(std::sync::Barrier::new(2));
    let w_engine = Arc::clone(&engine);
    let w_stop = Arc::clone(&stop);
    let w_barrier = Arc::clone(&start_barrier);
    let writer = thread::spawn(move || {
        w_barrier.wait();
        let mut idx = 0u64;
        while !w_stop.load(Ordering::Relaxed) || idx < 6 {
            w_engine
                .write(&[node_write(
                    &format!("vec-conc-{idx}"),
                    &format!("concurrent vector write {idx}"),
                    "src-vec-conc",
                )])
                .expect("concurrent vector write during hot backup");
            if idx == 2 {
                w_engine.drain(5_000).expect("concurrent drain during hot backup");
                w_engine
                    .erase_source("src-vec-conc")
                    .expect("concurrent erase_source during hot backup");
            }
            idx += 1;
        }
        idx
    });

    start_barrier.wait();
    let snapshot_path = dir.path().join("probe6a-snapshot.sqlite");
    let report = engine.backup(&snapshot_path).expect("hot backup under concurrent vector load");

    stop.store(true, Ordering::Relaxed);
    assert!(writer.join().unwrap() >= 6);
    engine.drain(30_000).unwrap();

    assert!(report.bytes > 0);
    assert_eq!(report.schema_version, fathomdb_schema::SCHEMA_VERSION);
    let sha_sidecar = PathBuf::from(format!("{}.sha256", snapshot_path.display()));
    assert!(sha_sidecar.is_file(), "backup must emit .sha256 sidecar");
    let sha_text = fs::read_to_string(&sha_sidecar).unwrap();
    assert!(sha_text.starts_with(&report.sha256), ".sha256 sidecar must match report.sha256");

    let verified = fathomdb_engine::verify_export_file(&snapshot_path)
        .expect("verify_export_file must pass on Probe 6A hot backup snapshot");
    assert_eq!(verified.sha256, report.sha256);

    // Open restored snapshot and verify vector_default > 0, full integrity, and unbounded DPI.
    let restore_dir = tempfile::tempdir().unwrap();
    let restored_db = restore_dir.path().join("restored-6a.sqlite");
    fs::copy(&snapshot_path, &restored_db).unwrap();
    {
        let conn = rusqlite::Connection::open_with_flags(
            &restored_db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let restored_vecs: i64 =
            conn.query_row("SELECT count(*) FROM vector_default", [], |r| r.get(0)).unwrap();
        assert!(
            restored_vecs >= 64,
            "restored Probe 6A snapshot must retain vector_default rows (got {restored_vecs})"
        );
    }
    let restored = Engine::open(&restored_db).unwrap().engine;
    let integrity =
        restored.check_integrity(fathomdb_engine::CheckIntegrityOpts { full: true }).unwrap();
    assert!(
        matches!(integrity.physical, fathomdb_engine::Section::Clean)
            && matches!(integrity.logical, fathomdb_engine::Section::Clean)
            && matches!(integrity.semantic, fathomdb_engine::Section::Clean),
        "restored Probe 6A snapshot must pass check_integrity(--full): {integrity:?}"
    );
    restored.close().unwrap();

    let dpi = fathomdb_engine::inspect_data_plane_integrity(
        &restored_db,
        fathomdb_engine::DataPlaneIntegrityRequestV1::all(10_000, 100)
            .unwrap()
            .with_unbounded(true),
    )
    .expect("unbounded data-plane-integrity on restored Probe 6A snapshot");
    assert!(dpi.findings.is_empty(), "Probe 6A snapshot had DPI findings: {dpi:?}");
    engine.close().unwrap();
}

#[test]
fn slice50_step40_backfill_handles_all_schema37_shapes_and_preserves_corruption() {
    fathomdb_engine::configure_runtime(fathomdb_engine::RuntimeSqliteMode::Performance).unwrap();
    let fixture_v37 = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../dev/fixtures/golden-0.8.30-schema37.sqlite");

    // Helper: copy v37, apply raw SQL mutation, migrate_to_current -> 40, run unbounded DPI.
    let run_shape = |label: &str, pre_migrate_sql: &str, expect_clean: bool| {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(format!("{label}.sqlite"));
        let backup_dir = dir.path().join("backups");
        fs::copy(&fixture_v37, &db).unwrap();
        if !pre_migrate_sql.is_empty() {
            fathomdb_engine::register_sqlite_vec_extension();
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute_batch(pre_migrate_sql).unwrap();
        }
        let report = fathomdb_engine::migrate_to_current(&db, &backup_dir, false)
            .unwrap_or_else(|e| panic!("{label}: migrate_to_current failed: {e}"));
        assert_eq!(report.to_version, fathomdb_schema::SCHEMA_VERSION);
        let dpi = fathomdb_engine::inspect_data_plane_integrity(
            &db,
            fathomdb_engine::DataPlaneIntegrityRequestV1::all(10_000, 100)
                .unwrap()
                .with_unbounded(true),
        )
        .unwrap();
        if expect_clean {
            assert!(
                dpi.findings.is_empty(),
                "{label}: expected 0 DPI findings, got {:?}",
                dpi.findings
            );
        } else {
            assert!(
                dpi.findings.iter().any(|f| {
                    f.code == fathomdb_engine::DataPlaneIntegrityFindingCodeV1::DenseProjectionOwnerMissing
                }),
                "{label}: expected DenseProjectionOwnerMissing corruption finding, got {:?}",
                dpi.findings
            );
        }
    };

    // 1. Empty canonical_nodes (only Schema-37 create_collection cursors 1 & 2).
    run_shape(
        "empty-nodes",
        "DELETE FROM canonical_nodes; DELETE FROM canonical_edges; \
         DELETE FROM _fathomdb_artifact_revisions; DELETE FROM canonical_attributes; \
         DELETE FROM search_index; DELETE FROM search_index_v2; DELETE FROM search_index_edges; \
         DELETE FROM _fathomdb_projection_terminal WHERE write_cursor NOT IN (1, 2);",
        true,
    );

    // 2. Node-before-collection (collection cursor 5 > min canonical_nodes cursor 3).
    run_shape(
        "node-before-collection",
        "DELETE FROM _fathomdb_projection_terminal WHERE write_cursor = 2; \
         INSERT INTO _fathomdb_projection_terminal(write_cursor, state) VALUES (5, 'up_to_date');",
        true,
    );

    // 3. 37 -> 38 (with writes adding _fathomdb_commit_timestamps at cursor >= 12) -> 39 -> 40.
    {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("v37-v38-writes.sqlite");
        fs::copy(&fixture_v37, &db).unwrap();
        fathomdb_engine::migrate_37_to_38(&db, dir.path().join("b38")).unwrap();
        {
            fathomdb_engine::register_sqlite_vec_extension();
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute(
                "INSERT INTO _fathomdb_commit_timestamps(write_cursor, committed_at_ms) VALUES (12, 1795354600000)",
                [],
            )
            .unwrap();
        }
        let report =
            fathomdb_engine::migrate_to_current(&db, dir.path().join("b40"), false).unwrap();
        assert_eq!(report.to_version, fathomdb_schema::SCHEMA_VERSION);
        let dpi = fathomdb_engine::inspect_data_plane_integrity(
            &db,
            fathomdb_engine::DataPlaneIntegrityRequestV1::all(10_000, 100)
                .unwrap()
                .with_unbounded(true),
        )
        .unwrap();
        assert!(
            dpi.findings.is_empty(),
            "37->38(writes)->39->40 must pass DPI cleanly: {:?}",
            dpi.findings
        );
    }

    // 4a. Negative corruption preservation: illegally deleting canonical_nodes row must NOT be masked.
    run_shape("corrupt-deleted-node", "DELETE FROM canonical_nodes WHERE write_cursor = 3;", false);

    // 4b. Negative cardinality guard: injecting an extra shadowless orphan terminal row (> custom collections)
    // must fail closed and NOT mask corruption.
    run_shape(
        "corrupt-extra-orphan",
        "INSERT INTO _fathomdb_projection_terminal(write_cursor, state) VALUES (5, 'up_to_date');",
        false,
    );
}

#[test]
fn compact_and_compact_offline_reclaim_full_chunk_budget_per_call() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("compact-budget.sqlite");
    let engine = Engine::open(&db_path).unwrap().engine;

    let payload = "x".repeat(2048);
    let batch: Vec<PreparedWrite> =
        (0..600).map(|i| node_write(&format!("cb-{i}"), &payload, "src-compact-budget")).collect();
    engine.write(&batch).unwrap();
    engine.drain(10_000).unwrap();
    engine.erase_source("src-compact-budget").unwrap();

    let pre = engine.compact(0).unwrap();
    assert_eq!(pre.auto_vacuum_mode, "incremental");
    assert!(
        pre.freelist_before >= 600,
        "precondition: need >= 600 freelist pages to test two 256-page chunks, got {}",
        pre.freelist_before
    );

    // Online compact(256) must reclaim ~256 pages in a single call, not 1 page.
    let online = engine.compact(256).unwrap();
    assert!(
        online.pages_reclaimed >= 200,
        "Engine::compact(256) must reclaim full 256-page chunk (got {} of {} freelist)",
        online.pages_reclaimed,
        online.freelist_before
    );
    assert!(
        online.freelist_after + 200 <= online.freelist_before,
        "freelist must drop by >= 200 pages in one compact(256) call: {online:?}"
    );
    engine.close().unwrap();

    // Offline compact_offline(256) must likewise reclaim ~256 pages in a single call.
    let offline = fathomdb_engine::compact_offline(&db_path, 256).unwrap();
    assert!(
        offline.pages_reclaimed >= 200,
        "compact_offline(256) must reclaim full 256-page chunk (got {} of {} freelist)",
        offline.pages_reclaimed,
        offline.freelist_before
    );
    assert!(
        offline.freelist_after + 200 <= offline.freelist_before,
        "offline freelist must drop by >= 200 pages in one compact_offline(256) call: {offline:?}"
    );
}
