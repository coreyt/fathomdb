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
