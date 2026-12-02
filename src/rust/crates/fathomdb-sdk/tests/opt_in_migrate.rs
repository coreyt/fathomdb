//! `HITL-1` opt-in SDK `OpenOptions` migration tests (`fathomdb-sdk`).

use std::path::{Path, PathBuf};

use fathomdb_sdk::{Engine, ErrorKind, OpenOptions};
use tempfile::TempDir;

fn golden_schema_37_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../dev/fixtures/golden-0.8.30-schema37.sqlite")
}

fn golden_schema_39_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../dev/fixtures/golden-0.8.32-schema39.sqlite")
}

#[test]
fn sdk_open_default_refuses_schema_39_and_opt_in_requires_explicit_backup_dir() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("golden39.sqlite");
    std::fs::copy(golden_schema_39_path(), &db).unwrap();

    // 1. Default OpenOptions stays strictly CurrentOnly fail-closed.
    let err = Engine::open(&db, OpenOptions::default()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::IncompatibleSchemaVersion);

    // 2. migrate=true without migrate_backup_dir fails closed (never creates hidden dirs).
    let bad_opts =
        OpenOptions { migrate: true, migrate_backup_dir: None, ..OpenOptions::default() };
    let err = Engine::open(&db, bad_opts).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Storage);
}

#[test]
fn sdk_open_opt_in_migrate_upgrades_golden_39_to_40_and_populates_open_report() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("golden39_optin.sqlite");
    std::fs::copy(golden_schema_39_path(), &db).unwrap();
    let backup_dir = dir.path().join("backups");

    // 1. Opt-in migrate upgrades 39 -> 40 and populates OpenReport.
    let engine = Engine::open(&db, OpenOptions::default().with_migrate(&backup_dir))
        .expect("opt-in migrate open must succeed");
    let report = engine.open_report();
    assert_eq!(report.schema_version_before, 39);
    assert_eq!(report.schema_version_after, 40);
    assert_eq!(report.migration_steps.len(), 1);
    assert_eq!(report.migration_steps[0].step_id, 40);
    assert!(!report.migration_steps[0].failed);
    engine.close().unwrap();

    let backup_files = std::fs::read_dir(&backup_dir).unwrap().count();
    assert_eq!(backup_files, 2, "expected 1 backup .sqlite + 1 .sha256 receipt");

    // 2. Reopening with migrate=true on already-current Schema-40 DB is a clean no-op.
    let reopened = Engine::open(&db, OpenOptions::default().with_migrate(&backup_dir))
        .expect("opt-in migrate on already-current Schema 40 must succeed");
    assert_eq!(reopened.open_report().schema_version_before, 40);
    assert_eq!(reopened.open_report().schema_version_after, 40);
    assert!(reopened.open_report().migration_steps.is_empty());
    reopened.close().unwrap();
    assert_eq!(
        std::fs::read_dir(&backup_dir).unwrap().count(),
        2,
        "already-current open must not write another backup"
    );
}

#[test]
fn sdk_open_opt_in_migrate_upgrades_golden_37_to_40_multi_hop() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("golden37_optin.sqlite");
    std::fs::copy(golden_schema_37_path(), &db).unwrap();
    let backup_dir = dir.path().join("backups");

    let engine = Engine::open(&db, OpenOptions::default().with_migrate(&backup_dir))
        .expect("opt-in multi-hop 37 -> 40 migrate open must succeed");
    let report = engine.open_report();
    assert_eq!(report.schema_version_before, 37);
    assert_eq!(report.schema_version_after, 40);
    let step_ids: Vec<u32> = report.migration_steps.iter().map(|s| s.step_id).collect();
    assert_eq!(step_ids, vec![38, 39, 40]);
    assert!(report.migration_steps.iter().all(|s| !s.failed));
    engine.close().unwrap();

    // Single pre-chain backup (.sqlite + .sha256).
    assert_eq!(std::fs::read_dir(&backup_dir).unwrap().count(), 2);

    // Subsequent default CurrentOnly open must succeed cleanly.
    let reopened = Engine::open(&db, OpenOptions::default())
        .expect("reopening migrated Schema-40 DB with default options must succeed");
    assert_eq!(reopened.open_report().schema_version_before, 40);
    assert_eq!(reopened.open_report().schema_version_after, 40);
    reopened.close().unwrap();
}

#[test]
fn sdk_open_opt_in_migrate_negative_guards_fail_closed_without_mutation() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("golden39_neg.sqlite");
    std::fs::copy(golden_schema_39_path(), &db).unwrap();
    let bytes_before = std::fs::read(&db).unwrap();

    // 1. Empty migrate_backup_dir fails closed.
    let err = Engine::open(&db, OpenOptions::default().with_migrate("")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Storage);

    // 2. migrate_backup_dir == db.parent() fails closed on Schema 39 AND on fresh DB.
    let err = Engine::open(&db, OpenOptions::default().with_migrate(dir.path())).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Storage);
    let fresh_db = dir.path().join("fresh_collision.sqlite");
    let err = Engine::open(&fresh_db, OpenOptions::default().with_migrate(dir.path())).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Storage);
    assert!(!fresh_db.exists(), "collision refusal must not create fresh DB");

    // 3. PhysicalErasurePolicy mismatch refuses BEFORE mutating Schema 39 DB or writing backups.
    // (`golden-0.8.32-schema39.sqlite` is configured with `ExplicitMaintenance`, so `Autonomous` mismatches.)
    let backup_dir = dir.path().join("policy_backups");
    let mut mismatch_opts = OpenOptions::default().with_migrate(&backup_dir);
    mismatch_opts.config.physical_erasure_policy =
        Some(fathomdb_sdk::PhysicalErasurePolicy::Autonomous);
    let err = Engine::open(&db, mismatch_opts).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    assert_eq!(std::fs::read(&db).unwrap(), bytes_before, "policy refusal must not migrate DB");
    assert!(!backup_dir.exists(), "policy refusal must not write backup");

    // 4. Future Schema 41 fails closed with IncompatibleSchemaVersion.
    let future_db = dir.path().join("future41.sqlite");
    let conn = rusqlite::Connection::open(&future_db).unwrap();
    conn.execute_batch("CREATE TABLE t(x); PRAGMA user_version = 41;").unwrap();
    drop(conn);
    let err =
        Engine::open(&future_db, OpenOptions::default().with_migrate(&backup_dir)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::IncompatibleSchemaVersion);

    // 5. DatabaseLocked propagates on already-open Schema 40 DB.
    let live_db = dir.path().join("live40.sqlite");
    let live = Engine::open(&live_db, OpenOptions::default()).unwrap();
    let err = Engine::open(&live_db, OpenOptions::default().with_migrate(&backup_dir)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::DatabaseLocked);
    live.close().unwrap();

    // 6. EP-07: create_if_missing = false + migrate = true refuses missing DB with
    //    DatabaseNotFound without creating files or backups.
    let missing_db = dir.path().join("does_not_exist.sqlite");
    let mut no_create_opts = OpenOptions::default().with_migrate(&backup_dir);
    no_create_opts.create_if_missing = false;
    let err = Engine::open(&missing_db, no_create_opts).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::DatabaseNotFound);
    assert!(!missing_db.exists());

    // 7. Bare relative filename ("bare.sqlite") with backup_dir "." fails closed (parent collision).
    let err = Engine::open("bare_collision_test.sqlite", OpenOptions::default().with_migrate("."))
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Storage);

    // 8. M5: guard::path rejects embedded NUL in migrate_backup_dir with WriteValidation
    //    both when migrate=false and when migrate=true.
    let bad_opts = OpenOptions {
        migrate_backup_dir: Some(std::path::PathBuf::from("bad\0backup")),
        ..Default::default()
    };
    let err = Engine::open(dir.path().join("guard_check.sqlite"), bad_opts).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::WriteValidation);

    let err = Engine::open(
        dir.path().join("guard_nul_migrate.sqlite"),
        OpenOptions::default().with_migrate("bad\0dir"),
    )
    .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::WriteValidation);
}
