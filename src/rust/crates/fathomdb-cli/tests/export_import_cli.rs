//! Slice 30 CLI tests for `fathomdb export` and `fathomdb import`
//! (pinned JSON schemas, exit codes 0 / 66 / 70 / 71, and parser validation).

use std::process::Command;

use clap::Parser;
use fathomdb::{Engine, InitialState, PreparedWrite, SourceId};
use fathomdb_cli::{exit_code, Cli, Command as CliCommand};
use serde_json::Value;
use tempfile::TempDir;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_fathomdb")
}

#[test]
fn cli_parser_accepts_export_and_import_roots() {
    let parsed_exp = Cli::try_parse_from([
        "fathomdb",
        "export",
        "--out",
        "/tmp/out.tar",
        "--include-vectors",
        "--include-audit",
        "--json",
        "/tmp/in.sqlite",
    ])
    .expect("parse export");
    assert!(matches!(parsed_exp.command, CliCommand::Export(_)));

    let parsed_imp = Cli::try_parse_from([
        "fathomdb",
        "import",
        "--in",
        "/tmp/out.tar",
        "--reuse-vectors",
        "--auto-vacuum",
        "none",
        "--json",
        "/tmp/new.sqlite",
    ])
    .expect("parse import");
    assert!(matches!(parsed_imp.command, CliCommand::Import(_)));
}

#[test]
fn cli_export_import_json_schemas_and_exit_codes() {
    let dir = TempDir::new().expect("tempdir");
    let src_db = dir.path().join("src.sqlite");
    {
        let engine = Engine::open(&src_db).unwrap().engine;
        engine
            .write(&[PreparedWrite::Node {
                kind: "note".to_string(),
                body: "cli export import round trip".to_string(),
                source_id: SourceId::new("src-cli").unwrap(),
                logical_id: Some("cli-n1".to_string()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .unwrap();
        engine.close().unwrap();
    }

    // 1. `fathomdb export --out <tar> --json <src>` -> exit 0 + exact JSON schema.
    let tar_path = dir.path().join("archive.tar");
    let exp_out = Command::new(bin_path())
        .args(["export", "--out", tar_path.to_str().unwrap(), "--json", src_db.to_str().unwrap()])
        .output()
        .expect("run fathomdb export");
    assert_eq!(exp_out.status.code(), Some(exit_code::OK), "{exp_out:?}");
    let exp_json: Value = serde_json::from_slice(&exp_out.stdout).expect("export json");
    assert_eq!(exp_json["verb"], "export");
    assert_eq!(exp_json["status"], "ok");
    assert_eq!(exp_json["container_kind"], "tar");
    assert_eq!(exp_json["format"], "fathomdb.logical-export/v2");
    assert_eq!(exp_json["source_schema_version"], 40);
    assert_eq!(exp_json["include_vectors"], false);
    assert_eq!(exp_json["include_audit"], false);
    assert!(exp_json["file_count"].as_u64().unwrap() >= 14);
    assert_eq!(exp_json["manifest_sha256"].as_str().unwrap().len(), 64);

    // 2. `fathomdb export` to existing path -> exit 66 (`EXPORT_FAILURE`).
    let dup_out = Command::new(bin_path())
        .args(["export", "--out", tar_path.to_str().unwrap(), "--json", src_db.to_str().unwrap()])
        .output()
        .expect("run duplicate export");
    assert_eq!(dup_out.status.code(), Some(exit_code::EXPORT_FAILURE));
    let dup_json: Value = serde_json::from_slice(&dup_out.stdout).expect("dup export json");
    assert_eq!(dup_json["verb"], "export");
    assert_eq!(dup_json["status"], "error");
    assert!(dup_json["code"].as_str().is_some());
    assert!(dup_json["message"].as_str().is_some());

    // 3. `fathomdb import --in <tar> --json <new>` -> exit 0 + exact JSON schema.
    let dst_db = dir.path().join("dst.sqlite");
    let imp_out = Command::new(bin_path())
        .args(["import", "--in", tar_path.to_str().unwrap(), "--json", dst_db.to_str().unwrap()])
        .output()
        .expect("run fathomdb import");
    assert_eq!(imp_out.status.code(), Some(exit_code::OK), "{imp_out:?}");
    let imp_json: Value = serde_json::from_slice(&imp_out.stdout).expect("import json");
    assert_eq!(imp_json["verb"], "import");
    assert_eq!(imp_json["status"], "ok");
    assert_eq!(imp_json["container_kind"], "tar");
    assert_eq!(imp_json["format"], "fathomdb.logical-export/v2");
    assert_eq!(imp_json["target_schema_version"], 40);
    assert_eq!(imp_json["auto_vacuum"], "incremental");
    assert_eq!(imp_json["reused_vectors"], false);
    assert_eq!(imp_json["vector_count"], 0);
    assert_eq!(imp_json["mean_vec_pinned"], false);
    assert_eq!(imp_json["manifest_sha256"], exp_json["manifest_sha256"]);

    // 4. `fathomdb import` onto existing DB -> exit 66 (`EXPORT_FAILURE`).
    let overwrite_out = Command::new(bin_path())
        .args(["import", "--in", tar_path.to_str().unwrap(), "--json", dst_db.to_str().unwrap()])
        .output()
        .expect("run overwrite import");
    assert_eq!(overwrite_out.status.code(), Some(exit_code::EXPORT_FAILURE));

    // 5. Wrong schema version (< 40) -> exit 70 (`UNRECOVERABLE`).
    let golden_v39 = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../dev/fixtures/golden-0.8.32-schema39.sqlite");
    if golden_v39.exists() {
        let copy_v39 = dir.path().join("v39.sqlite");
        std::fs::copy(&golden_v39, &copy_v39).unwrap();
        let v39_out = Command::new(bin_path())
            .args([
                "export",
                "--out",
                dir.path().join("v39.tar").to_str().unwrap(),
                "--json",
                copy_v39.to_str().unwrap(),
            ])
            .output()
            .expect("run v39 export");
        assert_eq!(v39_out.status.code(), Some(exit_code::UNRECOVERABLE));
        let v39_json: Value = serde_json::from_slice(&v39_out.stdout).expect("v39 json");
        assert_eq!(v39_json["verb"], "export");
        assert_eq!(v39_json["status"], "error");
        assert_eq!(v39_json["code"], "E_LOGICAL_EXPORT_UNSUPPORTED_SCHEMA");
    }

    // 6. Live lock contention -> exit 71 (`LOCK_HELD`).
    let _live = Engine::open(&src_db).unwrap();
    let locked_tar = dir.path().join("locked.tar");
    let lock_out = Command::new(bin_path())
        .args(["export", "--out", locked_tar.to_str().unwrap(), "--json", src_db.to_str().unwrap()])
        .output()
        .expect("run locked export");
    assert_eq!(lock_out.status.code(), Some(exit_code::LOCK_HELD));
    let lock_json: Value = serde_json::from_slice(&lock_out.stdout).expect("lock json");
    assert_eq!(lock_json["verb"], "export");
    assert_eq!(lock_json["status"], "error");
}
