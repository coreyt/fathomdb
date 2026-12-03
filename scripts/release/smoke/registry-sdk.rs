use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use fathomdb_sdk::{read, Engine, InitialState, OpenOptions, PreparedWrite, SourceId};

const RECORD_ID: &str = "registry-smoke:record";
const BODY: &str = "registry SDK persisted café";

struct CleanupDir(PathBuf);

impl Drop for CleanupDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn verify_day2_ops(engine: &Engine, store_path: &Path) -> fathomdb_sdk::Result<()> {
    let parent = store_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let scratch = parent.join(format!("day2-smoke-{}", std::process::id()));
    fs::create_dir_all(&scratch).expect("create day2 scratch dir");
    let _cleanup = CleanupDir(scratch.clone());

    let backup_target = scratch.join("snapshot.sqlite");
    let backup = engine.backup(&backup_target)?;
    assert!(backup.path.is_file(), "backup snapshot missing");
    assert_eq!(backup.sha256.len(), 64, "backup sha256 length mismatch");
    assert!(backup.bytes > 0, "backup bytes must be > 0");
    assert_eq!(backup.schema_version, 40, "expected backup schema_version == 40");

    let mut sha_os = OsString::from(backup.path.as_os_str());
    sha_os.push(".sha256");
    let sha_path = PathBuf::from(sha_os);
    assert!(sha_path.is_file(), "backup .sha256 receipt missing");
    let receipt = fs::read_to_string(&sha_path).expect("read backup .sha256 receipt");
    let receipt_digest = receipt.split_whitespace().next().unwrap_or("");
    assert_eq!(receipt_digest, backup.sha256, "backup .sha256 receipt digest mismatch");

    let reopened = Engine::open(&backup.path, OpenOptions::default())?;
    let snap_found = read::get(&reopened, RECORD_ID, None)?.expect("backup record missing");
    assert_eq!(snap_found.body, BODY);
    reopened.close()?;

    let compact = engine.compact(64)?;
    assert_eq!(compact.auto_vacuum_mode, "incremental");
    assert!(compact.page_count_after <= compact.page_count_before);
    Ok(())
}

fn verify_migrate_fixture(fixture: &Path, store_path: &Path) -> fathomdb_sdk::Result<()> {
    let parent = store_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let scratch = parent.join(format!("migrate-smoke-{}", std::process::id()));
    let mig_dir = scratch.join("mig-db");
    let bak_dir = scratch.join("mig-backups");
    fs::create_dir_all(&mig_dir).expect("create mig-db dir");
    fs::create_dir_all(&bak_dir).expect("create mig-backups dir");
    let _cleanup = CleanupDir(scratch);

    let mig_db = mig_dir.join("schema39.sqlite");
    fs::copy(fixture, &mig_db).expect("copy golden schema39 fixture");
    let migrated = Engine::open(&mig_db, OpenOptions::default().with_migrate(&bak_dir))?;
    let report = migrated.open_report();
    assert_eq!(report.schema_version_before, 39);
    assert_eq!(report.schema_version_after, 40);
    migrated.close()?;

    let has_receipt = fs::read_dir(&bak_dir)
        .expect("read mig-backups dir")
        .filter_map(|entry| entry.ok())
        .any(|entry| entry.path().extension().and_then(|e| e.to_str()) == Some("sha256"));
    assert!(has_receipt, "migrate_backup_dir missing .sha256 backup receipt");
    Ok(())
}

fn main() -> fathomdb_sdk::Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("database path");
    let phase = args.next().expect("write or reopen");
    let migrate_fixture = args
        .next()
        .and_then(|arg| arg.strip_prefix("--migrate-fixture=").map(PathBuf::from));
    assert!(phase == "write" || phase == "reopen", "invalid smoke phase");
    assert!(
        phase != "reopen" || Path::new(&path).is_file(),
        "persisted store is missing"
    );
    let store_path = Path::new(&path);
    let engine = Engine::open(store_path, OpenOptions::default())?;
    if phase == "write" {
        engine.write(&[PreparedWrite::Node {
            kind: "doc".to_owned(),
            body: BODY.to_owned(),
            source_id: SourceId::new("smoke:crates-sdk")?,
            logical_id: Some(RECORD_ID.to_owned()),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        }])?;
    }
    let found = read::get(&engine, RECORD_ID, None)?.expect("persisted record is missing");
    assert_eq!(found.body, BODY);
    assert!(read::get(&engine, "registry-smoke:missing", None)?.is_none());
    if phase == "reopen" {
        verify_day2_ops(&engine, store_path)?;
    }
    engine.close()?;
    if let Some(fixture) = migrate_fixture {
        if fixture.is_file() {
            verify_migrate_fixture(&fixture, store_path)?;
        }
    }
    println!("sdk {phase}: pid={} exact body and missing record verified", std::process::id());
    Ok(())
}
