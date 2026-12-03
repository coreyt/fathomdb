use crate::{policy::Policy, process::OwnedWorker, session::Session, storage::Reader};
use fathomdb_embedder_api::{Embedder, EmbedderError, EmbedderIdentity, Vector};
use fathomdb_engine::{
    import_logical_archive_v2, verify_export_file, EmbedderChoice, Engine, EngineConfig,
    ImportAutoVacuum, LogicalImportV2Options, TestEmbedderChoice,
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

struct DeterministicEmbedder;

impl Embedder for DeterministicEmbedder {
    fn identity(&self) -> EmbedderIdentity {
        EmbedderIdentity::new(
            env!("INSPECTOR_DEFAULT_NAME"),
            env!("INSPECTOR_DEFAULT_REVISION"),
            env!("INSPECTOR_DEFAULT_DIMENSION").parse::<u32>().unwrap(),
        )
    }
    fn embed(&self, input: &str) -> Result<Vector, EmbedderError> {
        let dim = env!("INSPECTOR_DEFAULT_DIMENSION").parse::<usize>().unwrap();
        let h = input.bytes().fold(1u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
        let mut v = vec![0.0f32; dim];
        v[(h as usize) % dim] = 1.0;
        v[((h as usize) / 7) % dim] += 0.5;
        Ok(v)
    }
}

fn inspector_bin() -> PathBuf {
    // When running unit/integration tests inside the binary crate, current_exe() is the test harness,
    // so locate target/debug/fathomdb-inspector beside it.
    let exe = std::env::current_exe().unwrap();
    let target_debug = exe.parent().and_then(Path::parent).unwrap();
    target_debug.join("fathomdb-inspector")
}

fn cli_bin() -> Option<PathBuf> {
    let exe = std::env::current_exe().unwrap();
    let target_debug = exe.parent().and_then(Path::parent)?;
    let candidate = target_debug.join("fathomdb");
    candidate.is_file().then_some(candidate)
}

fn spawn_worker(db: &Path, scratch: &Path, policy: Policy) -> OwnedWorker {
    OwnedWorker::spawn(
        &inspector_bin(),
        scratch,
        json!({
            "path": db.to_string_lossy(),
            "policy": policy,
        }),
    )
    .expect("spawn inspector worker")
}

fn seed_db_with_vectors(dir: &Path) -> PathBuf {
    let path = dir.join("vector-backup-export.sqlite");
    let opened = Engine::open_with_test_choice_for_test(
        &path,
        TestEmbedderChoice::Caller(Arc::new(DeterministicEmbedder)),
    )
    .unwrap();
    opened
        .engine
        .configure_projections(
            &[crate::fixtures::projection_spec(
                "vec_summary",
                &[fathomdb_engine::ProjectionRole::Searchable],
                None,
                Some(crate::fixtures::projection_vector(None)),
                None,
            )],
            &[],
        )
        .unwrap();
    let make_doc = |id: &str, body: &str| {
        crate::fixtures::node_with(
            "doc",
            Some(id),
            body,
            "fixture:backup_export",
            fathomdb_engine::InitialState::Active,
            None,
            None,
            None,
        )
    };
    opened
        .engine
        .write(&[
            make_doc("vec-1", r#"{"vec_summary":"orbital telemetry vector payload one"}"#),
            make_doc("vec-2", r#"{"vec_summary":"orbital telemetry vector payload two"}"#),
        ])
        .unwrap();
    opened.engine.drain(10_000).unwrap();
    opened.engine.close().unwrap();
    path
}

#[test]
fn database_backup_passes_verify_export_and_reopens_in_inspector() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::fixtures::database(dir.path());
    let scratch = tempfile::tempdir().unwrap();
    let out_dir = tempfile::tempdir().unwrap();
    let backup_path = out_dir.path().join("snapshot.db");

    let mut worker = spawn_worker(&db, scratch.path(), Policy::default());
    let res = worker
        .call(json!({
            "op": "database_backup",
            "destination": backup_path.to_string_lossy(),
        }))
        .expect("database_backup should succeed");

    assert_eq!(res["status"], "complete");
    let reported_path = PathBuf::from(res["path"].as_str().unwrap());
    let reported_sha_path = PathBuf::from(res["sha256_path"].as_str().unwrap());
    assert_eq!(reported_path, backup_path.canonicalize().unwrap());
    assert!(reported_sha_path.is_file());
    assert_eq!(res["sha256"].as_str().unwrap().len(), 64);
    assert!(res["bytes"].as_u64().unwrap() > 0);
    assert_eq!(res["schema_version"].as_u64().unwrap(), fathomdb_schema::SCHEMA_VERSION as u64);

    // Subsequent Inspector reads must still work.
    let catalog = worker.call(json!({"op": "catalog"})).unwrap();
    assert_eq!(catalog["status"], "complete");
    worker.close().unwrap();

    // Verify with engine verify_export_file.
    let verified = verify_export_file(&reported_path).expect("verify_export_file must pass");
    assert_eq!(verified.sha256, res["sha256"].as_str().unwrap());
    assert_eq!(verified.bytes, res["bytes"].as_u64().unwrap());

    // Also verify with CLI `fathomdb doctor verify-export` if built.
    if let Some(cli) = cli_bin() {
        let out = Command::new(&cli)
            .args(["doctor", "verify-export", reported_path.to_str().unwrap()])
            .output()
            .expect("run fathomdb doctor verify-export");
        assert!(
            out.status.success(),
            "doctor verify-export failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Reopen cleanly in Inspector (create companion .lock as a quiescent store normally has,
    // or open once with Engine then attach Inspector).
    let reopened = Engine::open_with_choice_and_config(
        &reported_path,
        EmbedderChoice::None,
        EngineConfig::default(),
    )
    .expect("Engine must open backup");
    reopened.engine.close().unwrap();
    let session = Session::attach(&reported_path, Policy::default())
        .expect("Inspector must attach cleanly to backup");
    let mut reader = Reader::new(session);
    let backup_catalog = reader.catalog().expect("catalog on backup must succeed");
    assert_eq!(backup_catalog["counts"]["node"]["revisions"], "2");
    reader.session.close().unwrap();
}

#[test]
fn database_export_v2_dir_and_tar_roundtrip_and_resume_session() {
    let dir = tempfile::tempdir().unwrap();
    let db = seed_db_with_vectors(dir.path());
    crate::fixtures::add_scoped(&db);
    let scratch = tempfile::tempdir().unwrap();
    let out_dir = tempfile::tempdir().unwrap();

    let mut worker = spawn_worker(&db, scratch.path(), Policy::default());
    // Set an active scope before exporting to verify scope preservation across resume_engine.
    let scoped_cat = worker.call(json!({"op": "catalog", "scope": "alpha"})).unwrap();
    assert_eq!(scoped_cat["status"], "complete");

    // 1. Directory format export (with vectors)
    let dir_target = out_dir.path().join("archive-dir");
    let dir_res = worker
        .call(json!({
            "op": "database_export",
            "destination": dir_target.to_string_lossy(),
            "format": "dir",
            "include_vectors": true,
            "include_audit": false,
        }))
        .expect("database_export dir should succeed");

    assert_eq!(dir_res["status"], "complete");
    assert_eq!(dir_res["format"], "dir");
    assert_eq!(dir_res["archive_format"], "fathomdb.logical-export/v2");
    assert_eq!(dir_res["manifest_sha256"].as_str().unwrap().len(), 64);
    assert!(dir_res["total_rows"].as_u64().unwrap() > 0);
    assert_eq!(dir_res["include_vectors"], true);
    assert_eq!(dir_res["include_audit"], false);
    assert!(
        dir_res["vectors_exported"].as_u64().unwrap() >= 2,
        "expected >=2 exported vectors, got {:?}",
        dir_res["vectors_exported"]
    );

    // Subsequent Inspector reads must succeed after engine resume!
    let post_dir_cat = worker.call(json!({"op": "catalog", "scope": "alpha"})).unwrap();
    assert_eq!(post_dir_cat["status"], "complete");

    // 2. TAR format export (with vectors)
    let tar_target = out_dir.path().join("archive.tar");
    let tar_res = worker
        .call(json!({
            "op": "database_export",
            "destination": tar_target.to_string_lossy(),
            "format": "tar",
            "include_vectors": true,
            "include_audit": false,
        }))
        .expect("database_export tar should succeed");

    assert_eq!(tar_res["status"], "complete");
    assert_eq!(tar_res["format"], "tar");
    assert_eq!(tar_res["manifest_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(tar_res["total_rows"], dir_res["total_rows"]);
    assert_eq!(tar_res["vectors_exported"], dir_res["vectors_exported"]);

    // Subsequent Inspector reads still succeed after second resume.
    let post_tar_cat = worker.call(json!({"op": "catalog"})).unwrap();
    assert_eq!(post_tar_cat["status"], "complete");
    worker.close().unwrap();

    // Import both dir and tar archives and verify integrity.
    for (idx, archive) in [&dir_target, &tar_target].into_iter().enumerate() {
        let import_dir = tempfile::tempdir().unwrap();
        let imported_db = import_dir.path().join(format!("imported-{idx}.db"));
        if let Some(cli) = cli_bin() {
            let imp = Command::new(&cli)
                .args(["import", "--in", archive.to_str().unwrap(), imported_db.to_str().unwrap()])
                .output()
                .expect("run fathomdb import");
            assert!(
                imp.status.success(),
                "fathomdb import failed: {}",
                String::from_utf8_lossy(&imp.stderr)
            );
            let chk = Command::new(&cli)
                .args(["doctor", "check-integrity", "--full", imported_db.to_str().unwrap()])
                .output()
                .expect("run doctor check-integrity --full");
            assert!(
                chk.status.success(),
                "doctor check-integrity --full failed: {}",
                String::from_utf8_lossy(&chk.stderr)
            );
            let dpi = Command::new(&cli)
                .args([
                    "doctor",
                    "data-plane-integrity",
                    "--unbounded",
                    imported_db.to_str().unwrap(),
                ])
                .output()
                .expect("run doctor data-plane-integrity --unbounded");
            assert!(
                dpi.status.success(),
                "doctor data-plane-integrity --unbounded failed: {}",
                String::from_utf8_lossy(&dpi.stderr)
            );
        } else {
            let report = import_logical_archive_v2(
                archive,
                &imported_db,
                LogicalImportV2Options {
                    reuse_vectors: false,
                    auto_vacuum: ImportAutoVacuum::Incremental,
                    expected_embedder: None,
                },
            )
            .expect("import_logical_archive_v2 must succeed");
            assert_eq!(report.target_schema_version, fathomdb_schema::SCHEMA_VERSION);
        }
    }
}

#[test]
fn database_backup_and_export_refuse_unsafe_targets_and_policy_violations() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::fixtures::database(dir.path());
    let scratch = tempfile::tempdir().unwrap();
    let out_dir = tempfile::tempdir().unwrap();

    let mut worker = spawn_worker(&db, scratch.path(), Policy::default());

    // 1. Existing target refusal (without clobbering)
    let existing = out_dir.path().join("existing.db");
    std::fs::write(&existing, b"keep-me").unwrap();
    let err = worker
        .call(json!({"op": "database_backup", "destination": existing.to_string_lossy()}))
        .unwrap_err();
    assert_eq!(err.error, "destination_unavailable");
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep-me");

    let err = worker
        .call(json!({
            "op": "database_export",
            "destination": existing.to_string_lossy(),
            "format": "dir",
            "include_vectors": false,
            "include_audit": false,
        }))
        .unwrap_err();
    assert_eq!(err.error, "destination_unavailable");
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep-me");

    // 2. Companion .sha256 / .part / .sha256.part / .stage.d refusal without clobbering
    for (base, companion) in [
        ("has-sha.db", "has-sha.db.sha256"),
        ("has-part.db", "has-part.db.part"),
        ("has-shapart.db", "has-shapart.db.sha256.part"),
    ] {
        let target = out_dir.path().join(base);
        let comp_path = out_dir.path().join(companion);
        std::fs::write(&comp_path, b"keep-companion").unwrap();
        let err = worker
            .call(json!({"op": "database_backup", "destination": target.to_string_lossy()}))
            .unwrap_err();
        assert_eq!(err.error, "destination_unavailable", "companion={companion}");
        assert_eq!(std::fs::read(&comp_path).unwrap(), b"keep-companion");
    }
    let tar_with_stage = out_dir.path().join("staged.tar");
    let pre_stage_d = out_dir.path().join("staged.tar.stage.d");
    std::fs::create_dir(&pre_stage_d).unwrap();
    let err = worker
        .call(json!({
            "op": "database_export",
            "destination": tar_with_stage.to_string_lossy(),
            "format": "tar",
            "include_vectors": false,
            "include_audit": false,
        }))
        .unwrap_err();
    assert_eq!(err.error, "destination_unavailable");
    assert!(pre_stage_d.is_dir());

    // 3. Symlink refusal (both dangling and live)
    let dangling_link = out_dir.path().join("dangling.db");
    std::os::unix::fs::symlink(out_dir.path().join("nonexistent-target"), &dangling_link).unwrap();
    let err = worker
        .call(json!({"op": "database_backup", "destination": dangling_link.to_string_lossy()}))
        .unwrap_err();
    assert_eq!(err.error, "invalid_destination");
    let err = worker
        .call(json!({
            "op": "database_export",
            "destination": dangling_link.to_string_lossy(),
            "format": "dir",
            "include_vectors": false,
            "include_audit": false,
        }))
        .unwrap_err();
    assert_eq!(err.error, "invalid_destination");

    // 4. Empty path, relative path, non-existent parent, trailing slash, `..`, `/dir/.`, format-extension mismatch
    let dot_path = format!("{}/nonexistent/.", out_dir.path().display());
    let dotdot_path = format!("{}/../escape.db", out_dir.path().display());
    let trailing_slash = format!("{}/trailing/", out_dir.path().display());
    for bad in [
        "",
        "relative/out.db",
        "/nonexistent-parent-dir-xyz-54/out.db",
        &dot_path,
        &dotdot_path,
        &trailing_slash,
    ] {
        let err = worker.call(json!({"op": "database_backup", "destination": bad})).unwrap_err();
        assert_eq!(err.error, "invalid_destination", "bad={bad}");
    }
    let err = worker
        .call(json!({
            "op": "database_export",
            "destination": out_dir.path().join("missing-ext").to_string_lossy(),
            "format": "tar",
            "include_vectors": false,
            "include_audit": false,
        }))
        .unwrap_err();
    assert_eq!(err.error, "invalid_destination");
    let err = worker
        .call(json!({
            "op": "database_export",
            "destination": out_dir.path().join("wrong.tar").to_string_lossy(),
            "format": "dir",
            "include_vectors": false,
            "include_audit": false,
        }))
        .unwrap_err();
    assert_eq!(err.error, "invalid_destination");

    // 5. D-01: include_audit: true MUST be refused under default policy (show_erased = false)
    let audit_target = out_dir.path().join("audit-export");
    let err = worker
        .call(json!({
            "op": "database_export",
            "destination": audit_target.to_string_lossy(),
            "format": "dir",
            "include_vectors": false,
            "include_audit": true,
        }))
        .unwrap_err();
    assert_eq!(err.error, "refused");
    assert!(!audit_target.exists());
    worker.close().unwrap();

    // 6. D-01: --no-show-inactive refuses whole-DB backup & export
    let mut restricted = spawn_worker(
        &db,
        scratch.path(),
        Policy { no_show_inactive: true, show_erased: false, show_payloads: false },
    );
    let err = restricted
        .call(json!({
            "op": "database_backup",
            "destination": out_dir.path().join("no-inactive.db").to_string_lossy(),
        }))
        .unwrap_err();
    assert_eq!(err.error, "refused");
    let err = restricted
        .call(json!({
            "op": "database_export",
            "destination": out_dir.path().join("no-inactive-exp").to_string_lossy(),
            "format": "dir",
            "include_vectors": false,
            "include_audit": false,
        }))
        .unwrap_err();
    assert_eq!(err.error, "refused");
    restricted.close().unwrap();

    // 7. D-01: include_audit: true succeeds when --show-erased is active on a clean DB
    let mut show_erased = spawn_worker(
        &db,
        scratch.path(),
        Policy { no_show_inactive: false, show_erased: true, show_payloads: false },
    );
    let res = show_erased
        .call(json!({
            "op": "database_export",
            "destination": audit_target.to_string_lossy(),
            "format": "dir",
            "include_vectors": false,
            "include_audit": true,
        }))
        .expect("include_audit with show_erased should succeed");
    assert_eq!(res["status"], "complete");
    assert_eq!(res["include_audit"], true);
    show_erased.close().unwrap();
}

#[test]
fn database_export_and_default_backup_refuse_hitl3_queued_erasure() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::fixtures::database(dir.path());
    crate::fixtures::add_erasure_cases(&db);
    let scratch = tempfile::tempdir().unwrap();
    let out_dir = tempfile::tempdir().unwrap();

    // Default policy: both export (HITL-3) and backup (D-01 queued erasure withholding) refuse.
    let mut worker = spawn_worker(&db, scratch.path(), Policy::default());
    let exp_target = out_dir.path().join("queued-exp");
    let err = worker
        .call(json!({
            "op": "database_export",
            "destination": exp_target.to_string_lossy(),
            "format": "dir",
            "include_vectors": false,
            "include_audit": false,
        }))
        .unwrap_err();
    assert_eq!(err.error, "queued_erasure_pending");
    assert!(!exp_target.exists());

    let bak_target = out_dir.path().join("queued-bak.db");
    let err = worker
        .call(json!({
            "op": "database_backup",
            "destination": bak_target.to_string_lossy(),
        }))
        .unwrap_err();
    assert_eq!(err.error, "queued_erasure_pending");
    assert!(!bak_target.exists());

    // Session stays healthy after refusal.
    assert_eq!(worker.call(json!({"op": "catalog"})).unwrap()["status"], "complete");
    worker.close().unwrap();

    // Even with --show-erased, HITL-3 MUST still refuse database_export!
    let mut erased_worker = spawn_worker(
        &db,
        scratch.path(),
        Policy { no_show_inactive: false, show_erased: true, show_payloads: false },
    );
    let err = erased_worker
        .call(json!({
            "op": "database_export",
            "destination": exp_target.to_string_lossy(),
            "format": "dir",
            "include_vectors": false,
            "include_audit": true,
        }))
        .unwrap_err();
    assert_eq!(err.error, "queued_erasure_pending");
    assert!(!exp_target.exists());

    // With --show-erased, database_backup is permitted even with queued erasures.
    let ok_bak = erased_worker
        .call(json!({
            "op": "database_backup",
            "destination": bak_target.to_string_lossy(),
        }))
        .expect("database_backup with --show-erased should succeed");
    assert_eq!(ok_bak["status"], "complete");
    erased_worker.close().unwrap();
}
