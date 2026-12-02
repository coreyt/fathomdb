//! End-to-end CLI binary assertions for Phase 10a recovery + doctor verbs.
//!
//! These tests invoke the built `fathomdb` binary against a seeded engine,
//! parse the emitted JSON, and confirm the per-verb output contract owned
//! by `dev/interfaces/cli.md` § JSON output wrapping and the AC matrix in
//! `dev/design/recovery.md` § JSON shapes for other doctor verbs.
//!
//! ACs bound live in Phase 10a (CLI binary half):
//!
//! - AC-028a/b/c: `recover --excise-source` end-to-end CLI surface.
//! - AC-039a: `doctor safe-export` emits SHA-256 manifest path.
//! - AC-042: `doctor trace --source-ref` enumerates canonical rows.
//! - AC-043a/b: `doctor check-integrity` reports three sections, each
//!   `clean` or `findings`.
//! - AC-044, AC-063c: `recover --rebuild-projections` runs end-to-end.
//!
//! All recovery/doctor ACs are live end-to-end (including AC-026, AC-027a–d,
//! AC-039b tampered-artifact verification, and AC-043c leaf-page corruption).

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use fathomdb::{Engine, PreparedWrite};
use fathomdb_cli::exit_code;
use serde_json::Value;
use tempfile::TempDir;

#[path = "../../fathomdb-engine/tests/support/corruption.rs"]
#[allow(dead_code)]
mod corruption;

fn fathomdb() -> Command {
    Command::new(env!("CARGO_BIN_EXE_fathomdb"))
}

fn seeded_db() -> (TempDir, PathBuf) {
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("recovery.sqlite");
    let opened = Engine::open(path.clone()).expect("open");
    opened.engine.close().expect("close");
    drop(opened);
    (dir, path)
}

fn db_with_sources() -> (TempDir, PathBuf) {
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("recovery.sqlite");
    let opened = Engine::open(path.clone()).expect("open");
    opened
        .engine
        .write(&[PreparedWrite::Node {
            kind: "doc".to_string(),
            body: "alpha".to_string(),
            source_id: fathomdb::SourceId::new("src-a").expect("test source id"),
            logical_id: None,
            state: fathomdb::InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        }])
        .expect("write a");
    opened
        .engine
        .write(&[PreparedWrite::Node {
            kind: "doc".to_string(),
            body: "beta".to_string(),
            source_id: fathomdb::SourceId::new("src-a").expect("test source id"),
            logical_id: None,
            state: fathomdb::InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        }])
        .expect("write a2");
    opened
        .engine
        .write(&[PreparedWrite::Node {
            kind: "doc".to_string(),
            body: "gamma".to_string(),
            source_id: fathomdb::SourceId::new("src-b").expect("test source id"),
            logical_id: None,
            state: fathomdb::InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        }])
        .expect("write b");
    opened.engine.close().expect("close");
    drop(opened);
    (dir, path)
}

fn run_json(args: &[&str]) -> (Option<i32>, Value) {
    let output = fathomdb().args(args).output().expect("spawn");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("stdout must be JSON; err={e} stdout={stdout}"));
    (output.status.code(), parsed)
}

/// Raw op-store row count — design §3 Rule 1 (assert on RAW tables, never on a
/// verb's own report).
fn raw_collection_row_count(path: &std::path::Path, collection: &str) -> u64 {
    let conn = rusqlite::Connection::open(path).expect("probe connection");
    conn.query_row(
        "SELECT COUNT(*) FROM operational_mutations WHERE collection_name = ?1",
        [collection],
        |row| row.get(0),
    )
    .expect("count collection rows")
}

/// **codex §9 round-3 P1, CLI half.** codex named the CLI as the reachable path:
/// `recover --accept-data-loss --excise-collection erasure_pending_redaction
/// --excise-record-key excise_source` deleted the durable record of a telemetry
/// redaction the engine still owed, after which the next erasure verb reported
/// SUCCESS while the erased stable ids were still in the telemetry sink
/// (R-20-E5). The erasure-audit collections are refused on the same footing —
/// the HITL ruling requires an auditable record of the deletion event.
///
/// Engine-side witness (including that the obligation is still discharged
/// afterwards) is
/// `fathomdb-engine/tests/erasure_completeness.rs::erasure_bookkeeping_collections_are_not_excisable`.
#[cfg(unix)]
#[test]
fn t_erasure_bookkeeping_collections_refused_via_cli() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("recovery.sqlite");
    let sink_dir = dir.path().join("sink");
    std::fs::create_dir(&sink_dir).expect("create sink dir");
    let sink = sink_dir.join("telemetry.jsonl");

    let opened = Engine::open(db.clone()).expect("open");
    opened.engine.enable_telemetry(sink.to_str().unwrap()).expect("enable telemetry");
    opened
        .engine
        .write(&[PreparedWrite::Node {
            kind: "doc".to_string(),
            body: "alpha zeta".to_string(),
            source_id: fathomdb::SourceId::new("src-a").expect("test source id"),
            logical_id: Some("victim-1".to_string()),
            state: fathomdb::InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        }])
        .expect("write");
    opened.engine.drain(10_000).expect("drain");
    opened.engine.search("zeta").expect("search");
    assert!(
        std::fs::read_to_string(&sink).expect("read sink").contains("l:victim-1"),
        "fixture: the victim id must reach the sink"
    );

    // Freeze the sink directory so the redaction cannot complete: the erasure
    // commits its deletes and leaves a DURABLE pending-redaction obligation.
    std::fs::set_permissions(&sink_dir, std::fs::Permissions::from_mode(0o555)).expect("chmod");
    let probe = sink_dir.join("write-probe");
    if std::fs::write(&probe, b"x").is_ok() {
        let _ = std::fs::remove_file(&probe);
        std::fs::set_permissions(&sink_dir, std::fs::Permissions::from_mode(0o755))
            .expect("chmod restore");
        panic!("cannot inject a redaction failure (running as root?) — this test would be vacuous");
    }
    opened.engine.excise_source("src-a").expect_err("redaction must fail");
    std::fs::set_permissions(&sink_dir, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    opened.engine.close().expect("close");
    drop(opened);

    assert_eq!(
        raw_collection_row_count(&db, "erasure_pending_redaction"),
        1,
        "fixture: one durable pending-redaction obligation"
    );

    let (_code, parsed) = run_json(&[
        "recover",
        "--accept-data-loss",
        "--excise-collection",
        "erasure_pending_redaction",
        "--excise-record-key",
        "excise_source",
        db.to_str().unwrap(),
    ]);
    assert_eq!(
        parsed.get("status").and_then(Value::as_str),
        Some("error"),
        "the CLI must REFUSE to excise the engine-internal pending-redaction queue: {parsed}"
    );
    assert_eq!(
        raw_collection_row_count(&db, "erasure_pending_redaction"),
        1,
        "the CLI deleted an outstanding erasure obligation; the next erasure verb would then \
         report success with the erased ids still in the telemetry sink (R-20-E5)"
    );

    assert_eq!(
        raw_collection_row_count(&db, "excise_source_audit"),
        1,
        "fixture: one erasure-audit row"
    );
    let (_code, parsed) = run_json(&[
        "recover",
        "--accept-data-loss",
        "--excise-collection",
        "excise_source_audit",
        "--excise-record-key",
        "src-a",
        db.to_str().unwrap(),
    ]);
    assert_eq!(
        parsed.get("status").and_then(Value::as_str),
        Some("error"),
        "the CLI must REFUSE to excise the erasure-audit collection: {parsed}"
    );
    assert_eq!(
        raw_collection_row_count(&db, "excise_source_audit"),
        1,
        "the CLI deleted the auditable record of the deletion event"
    );
    drop(dir);
}

#[test]
fn t_028a_excise_source_cli_returns_excise_report() {
    // AC-028a CLI half: `recover --accept-data-loss --excise-source <id>`
    // exits 64 (RECOVERY_ACCEPTED_LOSS) and emits a JSON envelope keyed
    // by `verb: "excise-source"` with the canonical excise report
    // counts. Engine-side audit-row contract is bound by
    // `tests/excise_source.rs::ac_028a_*`.
    let (dir, db) = db_with_sources();
    let (code, parsed) = run_json(&[
        "recover",
        "--accept-data-loss",
        "--excise-source",
        "src-a",
        db.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(exit_code::RECOVERY_ACCEPTED_LOSS));
    assert_eq!(parsed.get("verb").and_then(Value::as_str), Some("excise-source"));
    assert_eq!(parsed.get("source_ref").and_then(Value::as_str), Some("src-a"));
    assert_eq!(parsed.get("nodes_excised").and_then(Value::as_u64), Some(2));
    drop(dir);
}

#[test]
fn t_028b_excise_source_cli_reports_projections_invalidated_field() {
    // AC-028b CLI half: the emitted report includes the
    // `projections_invalidated` field so binding consumers can detect
    // shadow-state removal. Engine-side residue assertion is bound by
    // `tests/excise_source.rs::ac_028b_*`.
    let (dir, db) = db_with_sources();
    let (_code, parsed) = run_json(&[
        "recover",
        "--accept-data-loss",
        "--excise-source",
        "src-a",
        db.to_str().unwrap(),
    ]);
    assert!(
        parsed.get("projections_invalidated").is_some(),
        "CLI report must include projections_invalidated; got {parsed:?}",
    );
    drop(dir);
}

#[test]
fn t_028c_excise_source_cli_isolates_non_excised_sources() {
    // AC-028c CLI half: excising one source leaves the other source's
    // rows queryable. After excise, run trace on the un-excised source
    // and confirm its canonical-row events survive.
    let (dir, db) = db_with_sources();
    let (_code, _excise) = run_json(&[
        "recover",
        "--accept-data-loss",
        "--excise-source",
        "src-a",
        db.to_str().unwrap(),
    ]);
    let (code, parsed) =
        run_json(&["doctor", "trace", "--source-ref", "src-b", db.to_str().unwrap()]);
    assert_eq!(code, Some(exit_code::OK));
    let events = parsed.get("events").and_then(Value::as_array).expect("events array");
    assert_eq!(events.len(), 1, "src-b must still have its one event after src-a excise");
    drop(dir);
}

#[test]
fn t_039a_safe_export_cli_emits_manifest_sha256_field() {
    // AC-039a CLI half: doctor safe-export emits JSON with
    // `export_path`, `manifest_path`, `manifest_sha256`. Engine-side
    // file-bytes equality with the manifest is bound by
    // `tests/safe_export.rs`.
    let (dir, db) = seeded_db();
    let out = dir.path().join("export.sqlite");
    let manifest = dir.path().join("export.manifest.json");
    let (code, parsed) = run_json(&[
        "doctor",
        "safe-export",
        out.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
        db.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(exit_code::OK));
    assert_eq!(parsed.get("verb").and_then(Value::as_str), Some("safe-export"));
    let sha = parsed.get("manifest_sha256").and_then(Value::as_str).expect("sha256 field");
    assert_eq!(sha.len(), 64, "sha256 hex must be 64 chars; got {sha}");
    assert!(out.exists(), "exported DB file must exist");
    assert!(manifest.exists(), "manifest sidecar must exist");
    drop(dir);
}

#[test]
fn t_042_trace_cli_enumerates_canonical_rows_for_source() {
    // AC-042 CLI half: `doctor trace --source-ref <id>` returns one
    // event per canonical row attributable to the source, ordered by
    // `write_cursor`. Engine-side ordering invariant is bound by
    // `tests/*` engine tests; this asserts the CLI JSON envelope.
    let (dir, db) = db_with_sources();
    let (code, parsed) =
        run_json(&["doctor", "trace", "--source-ref", "src-a", db.to_str().unwrap()]);
    assert_eq!(code, Some(exit_code::OK));
    assert_eq!(parsed.get("verb").and_then(Value::as_str), Some("trace"));
    assert_eq!(parsed.get("source_ref").and_then(Value::as_str), Some("src-a"));
    let events = parsed.get("events").and_then(Value::as_array).expect("events array");
    assert_eq!(events.len(), 2);
    let cursors: Vec<u64> =
        events.iter().filter_map(|e| e.get("write_cursor").and_then(Value::as_u64)).collect();
    assert!(cursors.windows(2).all(|w| w[0] <= w[1]), "events must be cursor-ordered: {cursors:?}");
    drop(dir);
}

#[test]
fn t_043a_check_integrity_cli_emits_three_sections() {
    // AC-043a CLI half: integrity report has top-level keys
    // `physical`, `logical`, `semantic`. Engine-side three-section
    // contract is bound by `tests/check_integrity.rs`.
    let (dir, db) = seeded_db();
    let (_code, parsed) = run_json(&["doctor", "check-integrity", db.to_str().unwrap()]);
    assert_eq!(parsed.get("verb").and_then(Value::as_str), Some("check-integrity"));
    assert!(parsed.get("physical").is_some(), "physical key missing: {parsed:?}");
    assert!(parsed.get("logical").is_some(), "logical key missing: {parsed:?}");
    assert!(parsed.get("semantic").is_some(), "semantic key missing: {parsed:?}");
    drop(dir);
}

#[test]
fn t_043b_check_integrity_cli_each_section_clean_or_findings() {
    // AC-043b CLI half: every section's machine shape is either
    // {status:"clean", findings:[]} or {status:"findings", findings:[...]}.
    // On a clean seeded DB every section is `clean`.
    let (dir, db) = seeded_db();
    let (code, parsed) = run_json(&["doctor", "check-integrity", db.to_str().unwrap()]);
    assert_eq!(code, Some(exit_code::OK), "clean DB must exit 0; got {code:?}");
    for key in ["physical", "logical", "semantic"] {
        let section = parsed.get(key).expect("section");
        let status = section.get("status").and_then(Value::as_str).expect("status");
        assert!(
            status == "clean" || status == "findings",
            "section {key} status must be clean|findings; got {status}",
        );
        let findings = section.get("findings").and_then(Value::as_array).expect("findings array");
        if status == "clean" {
            assert!(findings.is_empty(), "clean section must have empty findings");
        }
    }
    drop(dir);
}

#[test]
fn t_044_recover_rebuild_projections_cli_runs_end_to_end() {
    // AC-044 CLI half: `recover --accept-data-loss --rebuild-projections`
    // exits 64 and emits a rebuild report with the
    // `projection_cursor_after` field. Engine-side projection-rebuild
    // semantics are bound by `tests/rebuild_projections.rs`.
    let (dir, db) = seeded_db();
    let (code, parsed) =
        run_json(&["recover", "--accept-data-loss", "--rebuild-projections", db.to_str().unwrap()]);
    assert_eq!(code, Some(exit_code::RECOVERY_ACCEPTED_LOSS));
    assert_eq!(parsed.get("verb").and_then(Value::as_str), Some("rebuild-projections"));
    assert!(
        parsed.get("projection_cursor_after").is_some(),
        "rebuild report must carry projection_cursor_after",
    );
    drop(dir);
}

#[test]
fn t_063c_recover_rebuild_projections_cli_regenerate_workflow() {
    // AC-063c CLI half: `recover --rebuild-projections` is the
    // canonical regenerate workflow. Confirm the CLI binds it as the
    // landed engine seam, with `kind: "projections"` discriminator.
    let (dir, db) = seeded_db();
    let (_code, parsed) =
        run_json(&["recover", "--accept-data-loss", "--rebuild-projections", db.to_str().unwrap()]);
    assert_eq!(parsed.get("kind").and_then(Value::as_str), Some("projections"));
    drop(dir);
}

#[test]
fn t_058_recover_truncate_wal_with_accept_data_loss_succeeds() {
    // AC-058 CLI half: `recover --accept-data-loss --truncate-wal` exits
    // 64 (RECOVERY_ACCEPTED_LOSS) and emits a JSON envelope with
    // `verb: "truncate-wal"`, `status`, and the three SQLite counters.
    let (dir, db) = seeded_db();
    let (code, parsed) =
        run_json(&["recover", "--accept-data-loss", "--truncate-wal", db.to_str().unwrap()]);
    assert_eq!(code, Some(exit_code::RECOVERY_ACCEPTED_LOSS));
    assert_eq!(parsed.get("verb").and_then(Value::as_str), Some("truncate-wal"));
    assert_eq!(parsed.get("status").and_then(Value::as_str), Some("done"));
    assert_eq!(parsed.get("discarded_corrupt_wal").and_then(Value::as_bool), Some(false));
    assert!(parsed.get("busy").and_then(Value::as_u64).is_some());
    assert!(parsed.get("log_frames").and_then(Value::as_u64).is_some());
    assert!(parsed.get("checkpointed_frames").and_then(Value::as_u64).is_some());
    drop(dir);
}

#[test]
fn malformed_wal_recovery_is_reachable_after_accept_data_loss() {
    let (dir, db) = seeded_db();
    corruption::corrupt_wal_invalid_page_size(&db);
    let error = Engine::open(&db).expect_err("public open remains fail-closed");
    assert!(matches!(
        error,
        fathomdb::EngineOpenError::Corruption(ref detail)
            if detail.kind == fathomdb::CorruptionKind::WalReplayFailure
    ));

    let (code, parsed) =
        run_json(&["recover", "--accept-data-loss", "--truncate-wal", db.to_str().unwrap()]);
    assert_eq!(code, Some(exit_code::RECOVERY_ACCEPTED_LOSS));
    assert_eq!(parsed.get("verb").and_then(Value::as_str), Some("truncate-wal"));
    assert_eq!(parsed.get("status").and_then(Value::as_str), Some("done"));
    assert_eq!(parsed.get("discarded_corrupt_wal").and_then(Value::as_bool), Some(true));

    let reopened = Engine::open(&db).expect("recovery makes base database openable");
    reopened.engine.close().expect("close reopened engine");
    drop(dir);
}

#[test]
fn malformed_wal_without_acceptance_is_byte_unchanged() {
    let (dir, db) = seeded_db();
    corruption::corrupt_wal_invalid_page_size(&db);
    let wal = corruption::wal_sidecar_path(&db);
    let before = fs::read(&wal).expect("read malformed WAL");

    let output = fathomdb()
        .args(["recover", "--truncate-wal", db.to_str().unwrap()])
        .output()
        .expect("spawn");
    assert_eq!(output.status.code(), Some(exit_code::UNRECOVERABLE));
    assert_eq!(fs::read(&wal).expect("reread malformed WAL"), before);
    drop(dir);
}

#[test]
fn busy_truncate_wal_is_retryable_not_accepted_loss() {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("busy-recovery.sqlite");
    let opened = Engine::open(&db).expect("open writer");
    let reader = rusqlite::Connection::open(&db).expect("open external reader");
    reader
        .execute_batch("BEGIN DEFERRED; SELECT COUNT(*) FROM canonical_nodes;")
        .expect("pin reader snapshot");
    opened
        .engine
        .write(&[PreparedWrite::Node {
            kind: "doc".into(),
            body: "busy WAL frame".into(),
            source_id: fathomdb::SourceId::new("test:busy").expect("source id"),
            logical_id: None,
            state: fathomdb::InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        }])
        .expect("write after reader snapshot");
    opened.engine.close().expect("release product lock");

    let (code, parsed) =
        run_json(&["recover", "--accept-data-loss", "--truncate-wal", db.to_str().unwrap()]);
    assert_eq!(code, Some(exit_code::LOCK_HELD));
    assert_eq!(parsed.get("status").and_then(Value::as_str), Some("busy"));
    assert_eq!(parsed.get("discarded_corrupt_wal").and_then(Value::as_bool), Some(false));
    reader.execute_batch("ROLLBACK").expect("release reader snapshot");
}

#[test]
fn malformed_header_safe_export_is_fail_closed_without_artifacts() {
    let (dir, db) = seeded_db();
    corruption::corrupt_database_header(&db);
    let before = fs::read(&db).expect("read corrupt database");
    let out = dir.path().join("should-not-exist.sqlite");
    let manifest = dir.path().join("should-not-exist.manifest.json");

    let output = fathomdb()
        .args([
            "doctor",
            "safe-export",
            out.to_str().unwrap(),
            "--manifest",
            manifest.to_str().unwrap(),
            db.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("spawn");
    assert_eq!(output.status.code(), Some(exit_code::UNRECOVERABLE));
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("JSON error envelope");
    assert_eq!(parsed.get("verb").and_then(Value::as_str), Some("safe-export"));
    assert_eq!(parsed.get("code").and_then(Value::as_str), Some("E_CORRUPT_HEADER"));
    assert_eq!(fs::read(&db).expect("reread corrupt database"), before);
    assert!(!out.exists());
    assert!(!manifest.exists());
    drop(dir);
}

#[test]
fn t_058_recover_truncate_wal_refused_without_accept_data_loss() {
    // AC-058 CLI half: `recover --truncate-wal` (no --accept-data-loss)
    // is refused with the standard recover-refusal envelope.
    let (dir, db) = seeded_db();
    let output = fathomdb()
        .args(["recover", "--truncate-wal", db.to_str().unwrap()])
        .output()
        .expect("spawn");
    assert_eq!(output.status.code(), Some(exit_code::UNRECOVERABLE));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Value = serde_json::from_str(stdout.trim()).expect("json");
    assert_eq!(parsed.get("status").and_then(Value::as_str), Some("refused"));
    assert_eq!(parsed.get("verb").and_then(Value::as_str), Some("recover"));
    drop(dir);
}

// ---- Slice 40 (PR-03A / PR-04): all 7 former placeholders wired with real assertions ----

#[test]
fn t_026_safe_export_covers_wal_only_commits() {
    let (dir, db) = seeded_db();
    // Hold an open SQLite read transaction so WAL frames written by the engine
    // remain un-checkpointed in `<db>-wal` when `doctor safe-export` runs.
    let wal_pinner =
        rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open wal pinner");
    wal_pinner.execute_batch("BEGIN DEFERRED;").expect("begin pin");
    let _pre_count: i64 =
        wal_pinner.query_row("SELECT COUNT(*) FROM canonical_nodes", [], |r| r.get(0)).unwrap();

    {
        let engine = fathomdb::Engine::open(&db).expect("open").engine;
        engine
            .write(&[fathomdb::PreparedWrite::Node {
                kind: "note".into(),
                body: "wal-only-commit-marker-ac026".into(),
                source_id: fathomdb::SourceId::new("src-wal-026").unwrap(),
                logical_id: Some("wal-only-node".into()),
                state: fathomdb::InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .expect("write");
        engine.close().expect("close");
    }

    let wal_path = PathBuf::from(format!("{}-wal", db.display()));
    let wal_len = fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
    assert!(wal_len > 0, "precondition: -wal must contain un-checkpointed frames (len={wal_len})");

    let out = dir.path().join("wal-export.sqlite");
    let manifest = dir.path().join("wal-export.manifest.json");
    let output = fathomdb()
        .args([
            "doctor",
            "safe-export",
            out.to_str().unwrap(),
            "--manifest",
            manifest.to_str().unwrap(),
            db.to_str().unwrap(),
        ])
        .output()
        .expect("spawn");
    assert_eq!(output.status.code(), Some(exit_code::OK));
    drop(wal_pinner);

    let opened = fathomdb::Engine::open(&out).expect("open exported snapshot").engine;
    let res = opened.search_text_only("wal-only-commit-marker-ac026").expect("search");
    assert!(!res.results.is_empty(), "safe-export must include un-checkpointed WAL rows");
    opened.close().expect("close");
}

#[test]
fn t_027a_recovery_preserves_canonical_rows() {
    let (dir, db) = seeded_db();
    let before = fathomdb()
        .args(["doctor", "dump-row-counts", db.to_str().unwrap()])
        .output()
        .expect("before");
    assert_eq!(before.status.code(), Some(exit_code::OK));
    let before_json: Value = serde_json::from_slice(&before.stdout).expect("before json");

    let rec = fathomdb()
        .args(["recover", "--rebuild-projections", "--accept-data-loss", db.to_str().unwrap()])
        .output()
        .expect("recover");
    assert_eq!(rec.status.code(), Some(exit_code::RECOVERY_ACCEPTED_LOSS));

    let after = fathomdb()
        .args(["doctor", "dump-row-counts", db.to_str().unwrap()])
        .output()
        .expect("after");
    assert_eq!(after.status.code(), Some(exit_code::OK));
    let after_json: Value = serde_json::from_slice(&after.stdout).expect("after json");
    assert_eq!(before_json["counts"], after_json["counts"]);
    drop(dir);
}

#[test]
fn t_027b_recovery_preserves_fts_query_result_equality() {
    let (dir, db) = seeded_db();
    {
        let engine = fathomdb::Engine::open(&db).expect("open").engine;
        for (id, body) in [
            ("fts-1", "fts-equality-marker alpha primary"),
            ("fts-2", "fts-equality-marker beta secondary"),
            ("fts-3", "fts-equality-marker gamma tertiary"),
        ] {
            engine
                .write(&[fathomdb::PreparedWrite::Node {
                    kind: "note".into(),
                    body: body.into(),
                    source_id: fathomdb::SourceId::new("src-fts-027b").unwrap(),
                    logical_id: Some(id.into()),
                    state: fathomdb::InitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: None,
                }])
                .expect("write");
        }
        engine.close().expect("close");
    }
    let before_ids: Vec<String> = {
        let engine = fathomdb::Engine::open(&db).expect("open").engine;
        let ids = engine
            .search_text_only("fts-equality-marker")
            .expect("search")
            .results
            .into_iter()
            .map(|h| h.id.value)
            .collect();
        engine.close().expect("close");
        ids
    };
    assert_eq!(before_ids.len(), 3, "precondition: must have 3 FTS matches before recovery");
    let rec = fathomdb()
        .args(["recover", "--rebuild-projections", "--accept-data-loss", db.to_str().unwrap()])
        .output()
        .expect("recover");
    assert_eq!(rec.status.code(), Some(exit_code::RECOVERY_ACCEPTED_LOSS));
    let after_ids: Vec<String> = {
        let engine = fathomdb::Engine::open(&db).expect("open").engine;
        let ids = engine
            .search_text_only("fts-equality-marker")
            .expect("search")
            .results
            .into_iter()
            .map(|h| h.id.value)
            .collect();
        engine.close().expect("close");
        ids
    };
    assert_eq!(before_ids, after_ids);
    drop(dir);
}

#[test]
fn t_027c_recovery_preserves_vector_profile_metadata_bit_equal() {
    let (dir, db) = seeded_db();
    let before =
        fathomdb().args(["doctor", "dump-profile", db.to_str().unwrap()]).output().expect("before");
    assert_eq!(before.status.code(), Some(exit_code::OK));
    let rec = fathomdb()
        .args(["recover", "--rebuild-projections", "--accept-data-loss", db.to_str().unwrap()])
        .output()
        .expect("recover");
    assert_eq!(rec.status.code(), Some(exit_code::RECOVERY_ACCEPTED_LOSS));
    let after =
        fathomdb().args(["doctor", "dump-profile", db.to_str().unwrap()]).output().expect("after");
    assert_eq!(after.status.code(), Some(exit_code::OK));
    assert_eq!(before.stdout, after.stdout);
    drop(dir);
}

#[test]
fn t_027d_recovery_preserves_vector_top_k_rank_correlation() {
    use std::sync::Arc;

    use fathomdb_embedder_api::{Embedder, EmbedderError, EmbedderIdentity, Vector};
    use fathomdb_engine::{
        Engine as TestEngine, InitialState as TestInitialState, PreparedWrite as TestPreparedWrite,
        SourceId as TestSourceId, TestEmbedderChoice,
    };

    #[derive(Clone, Debug)]
    struct RankTestEmbedder;

    impl Embedder for RankTestEmbedder {
        fn identity(&self) -> EmbedderIdentity {
            EmbedderIdentity::new("fathomdb-bge-small-en-v1.5", "rank-test-v1", 8)
        }

        fn embed(&self, input: &str) -> Result<Vector, EmbedderError> {
            // Deterministic unit vectors with distinct cosine similarity to
            // the query "semanticprobe" so top-k vector ordering is strict.
            let raw = if input.contains("gamma") {
                [1.0_f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
            } else if input.contains("epsilon") {
                [0.8_f32, 0.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
            } else if input.contains("zeta") {
                [0.6_f32, 0.0, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0]
            } else {
                // Query "semanticprobe" has zero lexical overlap with the node
                // bodies so ranking is 100% vector-driven: gamma (1.0),
                // epsilon (0.8), zeta (0.6).
                [1.0_f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
            };
            Ok(raw.to_vec())
        }
    }

    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("recovery-rank.sqlite");
    let open_rank_engine = |path: &std::path::Path| -> TestEngine {
        TestEngine::open_with_test_choice_for_test(
            path,
            TestEmbedderChoice::Caller(Arc::new(RankTestEmbedder)),
        )
        .expect("open with deterministic vector embedder")
        .engine
    };

    {
        let engine = open_rank_engine(&db);
        engine.configure_vector_kind_for_test("note").expect("configure vector kind");
        for (id, body) in [
            ("rank-1", "document gamma"),
            ("rank-2", "document epsilon"),
            ("rank-3", "document zeta"),
        ] {
            engine
                .write(&[TestPreparedWrite::Node {
                    kind: "note".into(),
                    body: body.into(),
                    source_id: TestSourceId::new("src-rank").unwrap(),
                    logical_id: Some(id.into()),
                    state: TestInitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: None,
                }])
                .expect("write");
        }
        engine.drain(15_000).expect("drain initial vectors");
        engine.close().expect("close");
    }

    let vec_count = |path: &std::path::Path| -> i64 {
        let conn = rusqlite::Connection::open(path).expect("open sqlite");
        conn.query_row("SELECT COUNT(*) FROM vector_default", [], |r| r.get(0))
            .expect("count vector_default")
    };
    assert_eq!(
        vec_count(&db),
        3,
        "precondition: vector_default must hold 3 vectors before recovery"
    );

    let before: Vec<String> = {
        let engine = open_rank_engine(&db);
        let ids = engine
            .search("semanticprobe")
            .expect("vector search before")
            .results
            .into_iter()
            .map(|h| h.id.value)
            .collect();
        engine.close().expect("close");
        ids
    };
    assert_eq!(
        before,
        vec!["rank-1".to_string(), "rank-2".to_string(), "rank-3".to_string()],
        "precondition: must produce strict 3-item vector top-k ordering before recovery"
    );

    let rec = fathomdb()
        .args(["recover", "--rebuild-projections", "--accept-data-loss", db.to_str().unwrap()])
        .output()
        .expect("recover");
    assert_eq!(rec.status.code(), Some(exit_code::RECOVERY_ACCEPTED_LOSS));

    let after: Vec<String> = {
        let engine = open_rank_engine(&db);
        engine.drain(15_000).expect("drain rebuilt vectors");
        let ids = engine
            .search("semanticprobe")
            .expect("vector search after")
            .results
            .into_iter()
            .map(|h| h.id.value)
            .collect();
        engine.close().expect("close");
        ids
    };
    assert_eq!(vec_count(&db), 3, "vector_default must be repopulated to 3 vectors after recovery");
    assert_eq!(before, after, "vector top-k ranking must be identical after projection rebuild");
    drop(dir);
}

#[test]
fn t_039b_safe_export_tampered_artifact_detected() {
    let (dir, db) = seeded_db();
    let out = dir.path().join("export-039b.sqlite");
    let output = fathomdb()
        .args(["doctor", "safe-export", out.to_str().unwrap(), db.to_str().unwrap()])
        .output()
        .expect("safe-export");
    assert_eq!(output.status.code(), Some(exit_code::OK));

    // Clean verification exits 0.
    let ok = fathomdb()
        .args(["doctor", "verify-export", "--json", out.to_str().unwrap()])
        .output()
        .expect("verify-export clean");
    assert_eq!(ok.status.code(), Some(exit_code::OK));
    let ok_json: Value = serde_json::from_slice(&ok.stdout).expect("clean json");
    assert_eq!(ok_json["status"], "ok");
    assert_eq!(ok_json["integrity"], "ok");

    // Flip 1 byte in the exported snapshot -> verify-export exits 65 (DOCTOR_FOUND_ISSUES).
    let mut bytes = fs::read(&out).expect("read export");
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    fs::write(&out, &bytes).expect("tamper export");

    let bad = fathomdb()
        .args(["doctor", "verify-export", "--json", out.to_str().unwrap()])
        .output()
        .expect("verify-export tampered");
    assert_eq!(bad.status.code(), Some(exit_code::DOCTOR_FOUND_ISSUES));
    let bad_json: Value = serde_json::from_slice(&bad.stdout).expect("bad json");
    assert_eq!(bad_json["status"], "corrupt");
    assert_eq!(bad_json["code"], "E_VERIFY_SHA256_MISMATCH");
    drop(dir);
}

#[test]
fn t_043c_check_integrity_full_findings_carry_stable_report_fields() {
    let (dir, db) = seeded_db();
    // Seed enough rows in `canonical_nodes` so it occupies a dedicated non-header B-tree leaf page.
    {
        let engine = fathomdb::Engine::open(&db).expect("open").engine;
        for i in 0..80 {
            engine
                .write(&[fathomdb::PreparedWrite::Node {
                    kind: "note".into(),
                    body: format!("canonical-leaf-payload-{i}-{}", "Z".repeat(256)),
                    source_id: fathomdb::SourceId::new("src-leaf").unwrap(),
                    logical_id: Some(format!("leaf-node-{i}")),
                    state: fathomdb::InitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: None,
                }])
                .expect("write");
        }
        engine.close().expect("close");
    }

    // Locate a real `canonical_nodes` B-tree leaf page (page_no > 1, page_type == 0x0D)
    // and assert the precondition before corrupting its cell-pointer area.
    let mut bytes = fs::read(&db).expect("read db");
    let page_size = u16::from_be_bytes([bytes[16], bytes[17]]) as usize;
    assert!(page_size >= 512, "valid sqlite page_size");
    let marker = b"canonical-leaf-payload-42-";
    let marker_offset = bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .expect("precondition: marker must live inside a canonical_nodes leaf page");
    let page_idx = marker_offset / page_size;
    assert!(
        page_idx >= 1,
        "precondition: flipped page must be a product leaf page, not header page 0"
    );
    let page_start = page_idx * page_size;
    assert_eq!(
        bytes[page_start], 0x0D,
        "precondition: target page {page_idx} must be a SQLite table B-tree leaf page (0x0D)"
    );
    // Corrupt the cell-count / cell-content-area header on that leaf page so
    // header probe succeeds (page 0 untouched) while PRAGMA integrity_check fails!
    bytes[page_start + 5] ^= 0xFF;
    bytes[page_start + 6] ^= 0xFF;
    fs::write(&db, &bytes).expect("write corrupted leaf page");

    let output = fathomdb()
        .args(["doctor", "check-integrity", "--full", db.to_str().unwrap()])
        .output()
        .expect("check-integrity --full");
    assert_eq!(
        output.status.code(),
        Some(exit_code::DOCTOR_FOUND_ISSUES),
        "stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(parsed["verb"], "check-integrity");
    let findings = parsed["physical"]["findings"].as_array().expect("physical findings");
    assert!(
        findings.iter().any(|f| {
            f["code"] == "E_CORRUPT_INTEGRITY_CHECK"
                && f["stage"].is_string()
                && f["doc_anchor"].is_string()
                && f["detail"].is_string()
        }),
        "expected E_CORRUPT_INTEGRITY_CHECK with stable fields; got {parsed}"
    );
    drop(dir);
}
