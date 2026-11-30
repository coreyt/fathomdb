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
