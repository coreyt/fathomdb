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
        while !writer_stop.load(Ordering::Relaxed) || idx == 0 {
            writer_engine
                .write(&[node_write(
                    &format!("concurrent-{idx}"),
                    &format!("concurrent write payload {idx}"),
                    "src-conc",
                )])
                .expect("concurrent write should succeed during hot backup");
            idx += 1;
        }
        idx
    });

    let out_path = dir.path().join("snapshot.sqlite");
    let report: BackupReport = engine.backup(&out_path).expect("hot backup should succeed");

    stop.store(true, Ordering::Relaxed);
    let writes_done = writer.join().unwrap();
    assert!(writes_done > 0);

    assert_eq!(report.sha256.len(), 64);
    assert!(report.sha256.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    assert!(report.bytes > 0);
    assert_eq!(report.schema_version, fathomdb_schema::SCHEMA_VERSION);
    assert!(out_path.is_file());
    let sha_path = PathBuf::from(format!("{}.sha256", out_path.display()));
    assert!(sha_path.is_file());
    let sha_text = fs::read_to_string(&sha_path).unwrap();
    assert!(sha_text.starts_with(&report.sha256));

    // Restore snapshot to a fresh directory and open + search it.
    let restore_dir = tempfile::tempdir().unwrap();
    let restored_db = restore_dir.path().join("restored.sqlite");
    fs::copy(&out_path, &restored_db).unwrap();
    let restored = Engine::open(&restored_db).unwrap().engine;
    let res = restored.search_text_only("alpha").unwrap();
    assert!(!res.results.is_empty(), "restored backup must be searchable");
    restored.close().unwrap();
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
    let engine = Engine::open(&db_path).unwrap().engine;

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

    let report: CompactReport = engine.compact(4096).expect("compact should succeed");
    assert_eq!(report.auto_vacuum_mode, "incremental");
    assert!(report.page_count_before >= report.page_count_after);
    assert!(
        report.pages_reclaimed > 0 || report.freelist_after <= report.freelist_before,
        "expected compaction progress: {report:?}"
    );

    // Zero max_pages is a valid telemetry/checkpoint no-op.
    let noop = engine.compact(0).unwrap();
    assert_eq!(noop.auto_vacuum_mode, "incremental");
    assert_eq!(noop.pages_reclaimed, 0);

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
