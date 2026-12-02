use std::fs;
use std::path::PathBuf;
use std::process::Command;

use fathomdb::{Engine, InitialState, PreparedWrite, SourceId};
use fathomdb_cli::exit_code;
use serde_json::Value;

fn fathomdb() -> Command {
    Command::new(env!("CARGO_BIN_EXE_fathomdb"))
}

fn node_write(id: &str, body: &str, src: &str) -> PreparedWrite {
    PreparedWrite::Node {
        kind: "note".into(),
        body: body.into(),
        source_id: SourceId::new(src).unwrap(),
        logical_id: Some(id.into()),
        state: InitialState::Active,
        reason: None,
        valid_from: None,
        valid_until: None,
        properties: None,
    }
}

#[test]
fn slice40_cli_verify_export_matrix_and_readonly_dir() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("live.sqlite");
    let engine = Engine::open(&db).unwrap().engine;
    engine.write(&[node_write("v1", "verify export payload", "src-1")]).unwrap();
    let snap = dir.path().join("snap.sqlite");
    let report = engine.backup(&snap).unwrap();
    engine.close().unwrap();

    // 1. Clean verify-export exits 0 and emits normative JSON keys.
    let out = fathomdb()
        .args(["doctor", "verify-export", "--json", snap.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(exit_code::OK));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["verb"], "verify-export");
    assert_eq!(json["status"], "ok");
    assert_eq!(json["sha256"], report.sha256);
    assert_eq!(json["bytes"], report.bytes);
    assert_eq!(json["schema_version"], report.schema_version);
    assert_eq!(json["integrity"], "ok");

    // 2. Read-only directory with 0-byte -wal exits 0 via immutable=1 without creating -shm.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ro_dir = dir.path().join("readonly");
        fs::create_dir(&ro_dir).unwrap();
        let ro_snap = ro_dir.join("snap.sqlite");
        let ro_sha = ro_dir.join("snap.sqlite.sha256");
        let ro_wal = ro_dir.join("snap.sqlite-wal");
        let ro_shm = ro_dir.join("snap.sqlite-shm");
        fs::copy(&snap, &ro_snap).unwrap();
        fs::copy(format!("{}.sha256", snap.display()), &ro_sha).unwrap();
        fs::write(&ro_wal, b"").unwrap();
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();

        let ro_out = fathomdb()
            .args(["doctor", "verify-export", "--json", ro_snap.to_str().unwrap()])
            .output()
            .unwrap();
        // Restore permissions before asserting so tempdir cleanup succeeds.
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(ro_out.status.code(), Some(exit_code::OK));
        assert!(!ro_shm.exists(), "immutable=1 verify-export must never create -shm");
    }

    // 3. Missing .sha256 exits 70.
    let no_sha = dir.path().join("no-sha.sqlite");
    fs::copy(&snap, &no_sha).unwrap();
    let res = fathomdb()
        .args(["doctor", "verify-export", "--json", no_sha.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(res.status.code(), Some(exit_code::UNRECOVERABLE));

    // 4. Malformed .sha256 exits 70.
    let bad_sha = dir.path().join("bad-sha.sqlite");
    fs::copy(&snap, &bad_sha).unwrap();
    fs::write(format!("{}.sha256", bad_sha.display()), "not-a-hex-digest  bad-sha.sqlite\n")
        .unwrap();
    let res = fathomdb()
        .args(["doctor", "verify-export", "--json", bad_sha.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(res.status.code(), Some(exit_code::UNRECOVERABLE));

    // 5. Corrupt SQLite with matching .sha256 exits 65.
    let corrupt_snap = dir.path().join("corrupt.sqlite");
    let garbage = b"definitely not a sqlite database file at all";
    fs::write(&corrupt_snap, garbage).unwrap();
    let mut hasher = sha2::Sha256::new();
    use sha2::Digest;
    hasher.update(garbage);
    let digest = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
    fs::write(format!("{}.sha256", corrupt_snap.display()), format!("{digest}  corrupt.sqlite\n"))
        .unwrap();
    let res = fathomdb()
        .args(["doctor", "verify-export", "--json", corrupt_snap.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(res.status.code(), Some(exit_code::DOCTOR_FOUND_ISSUES));

    // 6. Symlink target or symlink .sha256 exits 70.
    #[cfg(unix)]
    {
        let sym_snap = dir.path().join("sym.sqlite");
        std::os::unix::fs::symlink(&snap, &sym_snap).unwrap();
        let res = fathomdb()
            .args(["doctor", "verify-export", "--json", sym_snap.to_str().unwrap()])
            .output()
            .unwrap();
        assert_eq!(res.status.code(), Some(exit_code::UNRECOVERABLE));
    }
}

#[test]
fn slice40_cli_compact_matrix_lock_and_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("compact-cli.sqlite");
    let engine = Engine::open(&db).unwrap().engine;
    for i in 0..80 {
        engine
            .write(&[node_write(
                &format!("c-{i}"),
                &format!("body {i} {}", "x".repeat(400)),
                "src-c",
            )])
            .unwrap();
    }
    // Live locked DB exits 71 without mutating DB.
    let locked = fathomdb()
        .args(["doctor", "compact", "--max-pages", "256", "--json", db.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(locked.status.code(), Some(exit_code::LOCK_HELD));

    engine.erase_source("src-c").unwrap();
    engine.close().unwrap();

    // Offline compact exits 0 and emits normative JSON keys.
    let ok = fathomdb()
        .args(["doctor", "compact", "--max-pages", "4096", "--json", db.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(ok.status.code(), Some(exit_code::OK));
    let json: Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(json["verb"], "compact");
    assert_eq!(json["status"], "ok");
    assert_eq!(json["auto_vacuum_mode"], "incremental");
    assert!(json["page_count_before"].is_u64());
    assert!(json["page_count_after"].is_u64());
    assert!(json["freelist_before"].is_u64());
    assert!(json["freelist_after"].is_u64());
    assert!(json["pages_reclaimed"].is_u64());
    assert!(json["wal_busy"].is_u64());
    assert!(json["wal_log"].is_u64());
    assert!(json["wal_checkpointed"].is_u64());

    // Symlink -shm exits 70 without touching symlink target.
    #[cfg(unix)]
    {
        let victim = dir.path().join("victim-shm.txt");
        fs::write(&victim, b"untouched").unwrap();
        let shm = PathBuf::from(format!("{}-shm", db.display()));
        let _ = fs::remove_file(&shm);
        std::os::unix::fs::symlink(&victim, &shm).unwrap();
        let bad = fathomdb()
            .args(["doctor", "compact", "--json", db.to_str().unwrap()])
            .output()
            .unwrap();
        assert_eq!(bad.status.code(), Some(exit_code::UNRECOVERABLE));
        assert_eq!(fs::read(&victim).unwrap(), b"untouched");
        let _ = fs::remove_file(&shm);
    }
}

#[test]
fn slice40_cli_data_plane_integrity_resume_unbounded_equivalence_and_drift() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("dpi-resume.sqlite");
    {
        let engine = Engine::open(&db).unwrap().engine;
        let batch: Vec<PreparedWrite> = (0..120)
            .map(|i| node_write(&format!("n-{i}"), &format!("resumable payload {i}"), "src-dpi"))
            .collect();
        engine.write(&batch).unwrap();
        engine.close().unwrap();
    }

    // 1. Multi-step --resume with small --max-work = 50.
    let mut resume_checked = 0u64;
    let mut resume_findings = Vec::new();
    let mut cursor: Option<String> = None;
    let mut steps = 0usize;
    let mut first_cursor: Option<String> = None;
    loop {
        let mut cmd = fathomdb();
        cmd.args(["doctor", "data-plane-integrity", "--max-work", "50", "--json"]);
        if let Some(ref tok) = cursor {
            cmd.args(["--resume", tok]);
        }
        cmd.arg(db.to_str().unwrap());
        let out = cmd.output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(exit_code::OK),
            "step {steps}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let json: Value = serde_json::from_slice(&out.stdout).unwrap();
        let report = &json["report"];
        resume_checked += report["checkedCount"].as_u64().unwrap();
        if let Some(arr) = report["findings"].as_array() {
            resume_findings.extend(arr.iter().cloned());
        }
        steps += 1;
        if report["complete"].as_bool().unwrap() {
            assert!(report["nextCursor"].is_null());
            break;
        }
        let next = report["nextCursor"]
            .as_str()
            .expect("incomplete step must emit nextCursor")
            .to_string();
        if first_cursor.is_none() {
            first_cursor = Some(next.clone());
        }
        cursor = Some(next);
        assert!(steps < 200, "resume loop must terminate");
    }
    assert!(steps > 1, "expected multi-step resume");

    // 2. Offline --unbounded must yield identical checkedCount and findings.
    let unb = fathomdb()
        .args(["doctor", "data-plane-integrity", "--unbounded", "--json", db.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(unb.status.code(), Some(exit_code::OK));
    let unb_json: Value = serde_json::from_slice(&unb.stdout).unwrap();
    assert_eq!(unb_json["report"]["complete"], true);
    assert!(unb_json["report"]["nextCursor"].is_null());
    assert_eq!(unb_json["report"]["checkedCount"].as_u64().unwrap(), resume_checked);
    assert_eq!(unb_json["report"]["findings"].as_array().unwrap().len(), resume_findings.len());

    // 3. Mutate DB -> resuming old cursor MUST fail closed with snapshot_drifted (exit 70).
    {
        let engine = Engine::open(&db).unwrap().engine;
        engine.write(&[node_write("drift-node", "mutated after cursor", "src-drift")]).unwrap();
        engine.close().unwrap();
    }
    let drifted = fathomdb()
        .args([
            "doctor",
            "data-plane-integrity",
            "--max-work",
            "50",
            "--resume",
            first_cursor.as_deref().unwrap(),
            "--json",
            db.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(drifted.status.code(), Some(exit_code::UNRECOVERABLE));
    let drifted_json: Value = serde_json::from_slice(&drifted.stdout).unwrap();
    assert_eq!(drifted_json["reason"], "snapshot_drifted");
}

#[cfg(target_os = "linux")]
#[test]
fn slice40_cli_data_plane_integrity_unbounded_vmhwm_bounded_on_40mib_store() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("large-40mib.sqlite");
    // Build a >= 40 MiB store with > 256 large-body rows (~160 KiB each * 280 = ~45 MiB).
    {
        let engine = Engine::open(&db).unwrap().engine;
        let big_body = "A".repeat(160 * 1024);
        for chunk in 0..14 {
            let batch: Vec<PreparedWrite> = (0..20)
                .map(|j| {
                    let idx = chunk * 20 + j;
                    node_write(&format!("big-{idx}"), &format!("row-{idx} {big_body}"), "src-big")
                })
                .collect();
            engine.write(&batch).unwrap();
        }
        engine.close().unwrap();
    }
    let db_len = fs::metadata(&db).unwrap().len();
    assert!(db_len >= 40 * 1024 * 1024, "precondition: DB must be >= 40 MiB, got {db_len}");

    // Measure VmHWM of a dedicated subprocess running `--unbounded` via `/usr/bin/time -v`
    // (or `/proc/self/status` baseline comparison via small DB vs 40 MiB DB).
    // Compare max RSS of `fathomdb doctor data-plane-integrity --unbounded` on empty DB vs 40 MiB DB.
    let small_db = dir.path().join("small.sqlite");
    {
        let e = Engine::open(&small_db).unwrap().engine;
        e.write(&[node_write("s1", "small", "src-s")]).unwrap();
        e.close().unwrap();
    }

    let measure_max_rss_kib = |target: &std::path::Path| -> u64 {
        let script = format!(
            "import subprocess, resource; \
             p = subprocess.run([{:?}, 'doctor', 'data-plane-integrity', '--unbounded', '--json', {:?}], check=True, capture_output=True); \
             print(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)",
            env!("CARGO_BIN_EXE_fathomdb"),
            target.to_str().unwrap()
        );
        let out = Command::new("python3").args(["-c", &script]).output().expect("measure rss");
        assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().unwrap()
    };

    let baseline_kib = measure_max_rss_kib(&small_db);
    let large_kib = measure_max_rss_kib(&db);
    let delta_kib = large_kib.saturating_sub(baseline_kib);
    assert!(
        delta_kib <= 16 * 1024,
        "unbounded streaming RSS delta must stay <= 16 MiB on >=40 MiB store (baseline={baseline_kib} KiB, large={large_kib} KiB, delta={delta_kib} KiB)"
    );
}

#[test]
fn slice40_regression_resume_max_work_1_dense_authority_and_lock_cleanup() {
    let run_cli = |args: &[&str]| -> (i32, Value) {
        let out = fathomdb().args(args).output().unwrap();
        let code = out.status.code().unwrap_or(-1);
        let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(
            |_| serde_json::json!({ "stderr": String::from_utf8_lossy(&out.stderr) }),
        );
        (code, body)
    };
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("reg.sqlite");
    {
        let engine = Engine::open(&db).unwrap().engine;
        engine
            .write(&[
                node_write("n-keep", "retained node body", "src-keep"),
                node_write("n-del", "deleted node body", "src-del"),
                PreparedWrite::Edge {
                    kind: "rel".into(),
                    from: "n-keep".into(),
                    to: "n-del".into(),
                    logical_id: Some("e-reg".into()),
                    source_id: SourceId::new("src-keep").unwrap(),
                    body: Some("edge body on EmbedderChoice::None store".into()),
                    t_valid: None,
                    t_invalid: None,
                    confidence: None,
                    extractor_model_id: None,
                    temporal_fallback: None,
                    properties: None,
                },
            ])
            .unwrap();
        engine.erase_source("src-del").unwrap();
        engine.close().unwrap();
    }

    // 1. ActiveSearchableOrphans must be clean on an EmbedderChoice::None DB with an edge
    //    carrying a body and a pruned deleted node (former false positives #5).
    let (code, body) = run_cli(&[
        "doctor",
        "data-plane-integrity",
        "--check",
        "active_searchable_orphans",
        "--unbounded",
        "--json",
        db.to_str().unwrap(),
    ]);
    assert_eq!(code, exit_code::OK, "non-vectorized store with edge body must be clean: {body}");
    assert_eq!(body["report"]["findings"].as_array().unwrap().len(), 0);

    // 2. ProjectionGeneration multi-step `--resume` with `--max-work 1` must terminate cleanly
    //    without infinite-looping on sp=0 (former blocker #2).
    let mut cursor: Option<String> = None;
    let mut steps = 0usize;
    loop {
        steps += 1;
        assert!(steps <= 32, "projection_generation --max-work 1 looped indefinitely");
        let mut args = vec![
            "doctor",
            "data-plane-integrity",
            "--check",
            "projection_generation",
            "--max-work",
            "1",
            "--json",
        ];
        let c_owned;
        if let Some(c) = cursor.take() {
            c_owned = c;
            args.push("--resume");
            args.push(&c_owned);
        }
        args.push(db.to_str().unwrap());
        let (c, out) = run_cli(&args);
        assert_eq!(c, exit_code::OK, "projection_generation step {steps} failed: {out}");
        if out["report"]["complete"].as_bool().unwrap() {
            break;
        }
        cursor = Some(out["report"]["nextCursor"].as_str().unwrap().to_string());
    }

    // 3. MutationReadiness `--resume` with `--max-work 1` across a receipt with 2 pending cursors
    //    where the 2nd cursor is missing its owner must detect the trailing cursor (former blocker #3).
    let missing_cursor: u64 = 2; // `n-del` was erased, so cursor 2 has no artifact revision owner
    {
        let gen_id = body["report"]["readBoundary"]["projectionGenerationId"].as_str().unwrap();
        let obs: u64 = body["report"]["readBoundary"]["observedWriteBoundary"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let conn = rusqlite::Connection::open(&db).unwrap();
        let sha64 = "a".repeat(64);
        conn.execute(
            "INSERT INTO _fathomdb_actuation_receipts \
             (operation_id, schema_version, request_sha256, operations_count, outcome, \
              reason_codes_json, affected_revision_ids_json, resulting_write_boundary, \
              pending_projection_write_cursors_json, closure_operation_ids_json, \
              projection_generation_id, scope) \
             VALUES ('op-reg-2', 1, ?1, 2, 'committed', '[]', '[]', ?2, '[\"1\", \"2\"]', '[]', ?3, 'default')",
            rusqlite::params![sha64, obs as i64, gen_id],
        )
        .unwrap();
    }
    let mut cursor: Option<String> = None;
    let mut found_missing = false;
    let mut steps = 0usize;
    loop {
        steps += 1;
        assert!(steps <= 32, "mutation_readiness --max-work 1 looped indefinitely");
        let mut args = vec![
            "doctor",
            "data-plane-integrity",
            "--check",
            "mutation_readiness",
            "--max-work",
            "1",
            "--json",
        ];
        let c_owned;
        if let Some(c) = cursor.take() {
            c_owned = c;
            args.push("--resume");
            args.push(&c_owned);
        }
        args.push(db.to_str().unwrap());
        let (c, out) = run_cli(&args);
        assert!(
            c == exit_code::OK || c == exit_code::DOCTOR_FOUND_ISSUES,
            "mutation_readiness step {steps} unexpected exit {c}: {out}"
        );
        for f in out["report"]["findings"].as_array().unwrap() {
            if f["writeCursor"].as_str() == Some(&missing_cursor.to_string())
                || f["writeCursor"].as_u64() == Some(missing_cursor)
            {
                found_missing = true;
            }
        }
        if out["report"]["complete"].as_bool().unwrap() {
            break;
        }
        cursor = Some(out["report"]["nextCursor"].as_str().unwrap().to_string());
    }
    assert!(
        found_missing,
        "trailing pending cursor {missing_cursor} must not be skipped on --resume"
    );

    // 4. Offline `--unbounded` and failing `doctor compact` on a DB without a pre-existing `.lock`
    //    must leave no stray `.lock` file behind (former major #6).
    let fresh_copy = dir.path().join("no-lock-copy.sqlite");
    fs::copy(&db, &fresh_copy).unwrap();
    let copy_lock = PathBuf::from(format!("{}.lock", fresh_copy.display()));
    assert!(!copy_lock.exists());
    let (c, _out) = run_cli(&[
        "doctor",
        "data-plane-integrity",
        "--check",
        "projection_generation",
        "--unbounded",
        "--json",
        fresh_copy.to_str().unwrap(),
    ]);
    assert_eq!(c, exit_code::OK);
    assert!(!copy_lock.exists(), "--unbounded must not leak a newly created .lock file");

    let corrupt_file = dir.path().join("not-a-db.sqlite");
    fs::write(&corrupt_file, b"not a sqlite file").unwrap();
    let corrupt_lock = PathBuf::from(format!("{}.lock", corrupt_file.display()));
    assert!(!corrupt_lock.exists());
    let (c, _out) = run_cli(&["doctor", "compact", "--json", corrupt_file.to_str().unwrap()]);
    assert_ne!(c, exit_code::OK);
    assert!(
        !corrupt_lock.exists(),
        "failing doctor compact must not leak a newly created .lock file"
    );
}

#[test]
fn slice40_resume_vs_unbounded_injected_defects_equivalence() {
    use fathomdb::{
        ProjectionFts, ProjectionRole, ProjectionSpec, PropertyEntityClass, PropertyValue,
    };
    use std::collections::{BTreeMap, BTreeSet};

    let run_cli = |args: &[&str]| -> (i32, Value) {
        let out = fathomdb().args(args).output().unwrap();
        let code = out.status.code().unwrap_or(-1);
        let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(
            |_| serde_json::json!({ "stderr": String::from_utf8_lossy(&out.stderr) }),
        );
        (code, body)
    };

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("defects.sqlite");
    {
        let engine = Engine::open(&db).unwrap().engine;
        engine
            .configure_projections(
                &[
                    ProjectionSpec {
                        name: "tag".into(),
                        roles: BTreeSet::from([ProjectionRole::Searchable]),
                        fts: Some(ProjectionFts::default()),
                        vector: None,
                        source: None,
                        entity_class: PropertyEntityClass::Node,
                    },
                    ProjectionSpec {
                        name: "weight".into(),
                        roles: BTreeSet::from([ProjectionRole::Filterable]),
                        fts: None,
                        vector: None,
                        source: None,
                        entity_class: PropertyEntityClass::Edge,
                    },
                ],
                &[],
            )
            .unwrap();

        let mut p1 = BTreeMap::new();
        p1.insert("tag".into(), PropertyValue::String("alpha".into()));
        let mut p2 = BTreeMap::new();
        p2.insert("tag".into(), PropertyValue::String("beta".into()));
        let mut edge_props = BTreeMap::new();
        edge_props.insert("weight".into(), PropertyValue::Int(42));

        engine
            .write(&[
                PreparedWrite::Node {
                    kind: "note".into(),
                    body: "node one body".into(),
                    source_id: SourceId::new("src-def").unwrap(),
                    logical_id: Some("n1".into()),
                    state: InitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: Some(p1),
                },
                PreparedWrite::Node {
                    kind: "note".into(),
                    body: "node two body".into(),
                    source_id: SourceId::new("src-def").unwrap(),
                    logical_id: Some("n2".into()),
                    state: InitialState::Active,
                    reason: None,
                    valid_from: None,
                    valid_until: None,
                    properties: Some(p2),
                },
                // (c) Expired (t_invalid <= now), non-superseded edge with indexed property:
                //     must produce ZERO false-positive findings in both sp=12 and sp=15.
                PreparedWrite::Edge {
                    kind: "rel".into(),
                    from: "n1".into(),
                    to: "n2".into(),
                    logical_id: Some("e-expired".into()),
                    source_id: SourceId::new("src-def").unwrap(),
                    body: Some("expired edge body".into()),
                    t_valid: Some(1_000),
                    t_invalid: Some(2_000),
                    confidence: None,
                    extractor_model_id: None,
                    temporal_fallback: None,
                    properties: Some(edge_props),
                },
            ])
            .unwrap();
        engine.close().unwrap();
    }

    let (n1_wc, n2_wc, xscope_edge_wc): (i64, i64, i64) = {
        let conn = rusqlite::Connection::open(&db).unwrap();
        let n1_wc: i64 = conn
            .query_row("SELECT write_cursor FROM canonical_nodes WHERE logical_id='n1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let n2_wc: i64 = conn
            .query_row("SELECT write_cursor FROM canonical_nodes WHERE logical_id='n2'", [], |r| {
                r.get(0)
            })
            .unwrap();

        // (a) Non-adjacent duplicate in `property_search_index` for `n1` (`n1, n2, n1`):
        conn.execute(
            "INSERT INTO property_search_index (write_cursor, attr_name, attr_value) \
             VALUES (?1, 'tag', 'alpha')",
            [n1_wc],
        )
        .unwrap();

        // (b) Adjacent duplicate in `search_index` for `n2`:
        conn.execute(
            "INSERT INTO search_index (write_cursor, body, kind) \
             VALUES (?1, 'node two body', 'note')",
            [n2_wc],
        )
        .unwrap();

        // (d) Cross-scope edge endpoint: clone `n1` into active scope `'scope-b'` as
        //     `'remote-node'` and clone `e-expired` in scope `''` pointing to `'remote-node'`.
        let remote_wc: i64 = conn
            .query_row("SELECT MAX(write_cursor) FROM canonical_edges", [], |r| r.get::<_, i64>(0))
            .unwrap()
            + 10;
        conn.execute(
            "INSERT INTO canonical_nodes \
             (write_cursor, kind, body, source_id, logical_id, state, scope) \
             VALUES (?1, 'note', 'remote', 'src-b', 'remote-node', 'active', 'scope-b')",
            [remote_wc],
        )
        .unwrap();
        let edge_wc = remote_wc + 1;
        conn.execute(
            "INSERT INTO canonical_edges \
             (write_cursor, kind, from_id, to_id, source_id, logical_id, scope) \
             VALUES (?1, 'rel', 'n1', 'remote-node', 'src-def', 'e-xscope', '')",
            [edge_wc],
        )
        .unwrap();
        (n1_wc, n2_wc, edge_wc)
    };

    let (unb_code, unb_out) = run_cli(&[
        "doctor",
        "data-plane-integrity",
        "--check",
        "active_searchable_orphans",
        "--check",
        "edge_endpoint_integrity",
        "--unbounded",
        "--json",
        db.to_str().unwrap(),
    ]);
    assert_eq!(unb_code, exit_code::DOCTOR_FOUND_ISSUES, "unbounded output: {unb_out}");
    let unb_findings = unb_out["report"]["findings"].as_array().unwrap().clone();

    let mut resumed_findings: Vec<Value> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut steps = 0usize;
    loop {
        steps += 1;
        assert!(steps <= 128, "resumed defect scan looped indefinitely");
        let mut args = vec![
            "doctor",
            "data-plane-integrity",
            "--check",
            "active_searchable_orphans",
            "--check",
            "edge_endpoint_integrity",
            "--max-work",
            "3",
            "--json",
        ];
        let c_owned;
        if let Some(c) = cursor.take() {
            c_owned = c;
            args.push("--resume");
            args.push(&c_owned);
        }
        args.push(db.to_str().unwrap());
        let (c, out) = run_cli(&args);
        assert!(
            c == exit_code::OK || c == exit_code::DOCTOR_FOUND_ISSUES,
            "step {steps} unexpected exit {c}: {out}"
        );
        resumed_findings.extend(out["report"]["findings"].as_array().unwrap().iter().cloned());
        if out["report"]["complete"].as_bool().unwrap() {
            break;
        }
        cursor = Some(out["report"]["nextCursor"].as_str().unwrap().to_string());
    }

    assert_eq!(resumed_findings, unb_findings, "resumed findings must match --unbounded exactly");

    let n1_str = n1_wc.to_string();
    assert!(
        unb_findings.iter().any(|f| {
            f["code"] == "search_projection_identity_mismatch"
                && f["writeCursor"].as_str() == Some(n1_str.as_str())
        }),
        "non-adjacent property_search_index duplicate for n1 ({n1_wc}) must be caught: {unb_findings:?}"
    );

    let n2_str = n2_wc.to_string();
    let n2_mismatch_count = unb_findings
        .iter()
        .filter(|f| {
            f["code"] == "search_projection_identity_mismatch"
                && f["writeCursor"].as_str() == Some(n2_str.as_str())
        })
        .count();
    assert_eq!(
        n2_mismatch_count, 1,
        "adjacent body FTS duplicate for n2 ({n2_wc}) must be emitted exactly 1x, got {n2_mismatch_count}: {unb_findings:?}"
    );

    let expired_edge_wc: i64 = {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.query_row(
            "SELECT write_cursor FROM canonical_edges WHERE logical_id='e-expired'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let exp_str = expired_edge_wc.to_string();
    assert!(
        !unb_findings.iter().any(|f| f["writeCursor"].as_str() == Some(exp_str.as_str())),
        "expired non-superseded edge with indexed property must not produce false positives: {unb_findings:?}"
    );

    let xs_str = xscope_edge_wc.to_string();
    assert!(
        unb_findings.iter().any(|f| {
            f["code"] == "cross_scope_edge_endpoint"
                && f["writeCursor"].as_str() == Some(xs_str.as_str())
        }),
        "cross-scope edge endpoint ({xscope_edge_wc}) must be caught: {unb_findings:?}"
    );
}

#[test]
fn slice40_edge_endpoint_integrity_max_work_1_resume_equivalence() {
    let run_cli = |args: &[&str]| -> (i32, Value) {
        let out = fathomdb().args(args).output().unwrap();
        let code = out.status.code().unwrap_or(-1);
        let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(
            |_| serde_json::json!({ "stderr": String::from_utf8_lossy(&out.stderr) }),
        );
        (code, body)
    };
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("edge-resume.sqlite");
    {
        let engine = Engine::open(&db).unwrap().engine;
        engine
            .write(&[
                node_write("n-a", "node a in default", "src-edge"),
                node_write("n-b", "node b in default", "src-edge"),
                PreparedWrite::Edge {
                    kind: "rel".into(),
                    from: "n-a".into(),
                    to: "n-b".into(),
                    logical_id: Some("e-both-broken".into()),
                    source_id: SourceId::new("src-edge").unwrap(),
                    body: None,
                    t_valid: None,
                    t_invalid: None,
                    confidence: None,
                    extractor_model_id: None,
                    temporal_fallback: None,
                    properties: None,
                },
            ])
            .unwrap();
        engine.close().unwrap();
    }

    // Keep an active node in canonical default scope `''`, add `'scope-zeta'`
    // for cross-scope resolution, and place the broken edge in `'scope-alpha'`
    // so keyset scope pagination must resume across `prev_scope = Some("")`
    // (`li2 = 1, ls1 = ""`) without infinite-looping. Both endpoints of
    // `e-both-broken` are unresolved in `'scope-alpha'`: `from_id` (`n-a`)
    // resolves only in `'scope-zeta'` (cross-scope, `si = 1`) and `to_id`
    // (`n-b`) is absent everywhere (dangling, `si = 2`).
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute(
            "UPDATE canonical_nodes SET scope = 'scope-zeta' WHERE logical_id = 'n-a'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE canonical_nodes SET logical_id = 'n-default-active' WHERE logical_id = 'n-b'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE canonical_edges SET scope = 'scope-alpha' WHERE logical_id = 'e-both-broken'",
            [],
        )
        .unwrap();
    }

    let (unb_code, unb) = run_cli(&[
        "doctor",
        "data-plane-integrity",
        "--check",
        "edge_endpoint_integrity",
        "--unbounded",
        "--json",
        db.to_str().unwrap(),
    ]);
    assert_eq!(unb_code, exit_code::DOCTOR_FOUND_ISSUES, "expected edge defects: {unb}");
    let unb_findings = unb["report"]["findings"].as_array().unwrap().clone();
    assert_eq!(unb_findings.len(), 2, "expected 1 cross-scope + 1 dangling: {unb_findings:?}");
    assert_eq!(unb_findings[0]["code"], "cross_scope_edge_endpoint");
    assert_eq!(unb_findings[1]["code"], "dangling_edge_endpoint");

    let mut resumed_findings: Vec<Value> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut steps = 0usize;
    loop {
        steps += 1;
        assert!(steps <= 32, "edge_endpoint_integrity --max-work 1 looped indefinitely");
        let mut args = vec![
            "doctor",
            "data-plane-integrity",
            "--check",
            "edge_endpoint_integrity",
            "--max-work",
            "1",
            "--json",
        ];
        let c_owned;
        if let Some(c) = cursor.take() {
            c_owned = c;
            args.push("--resume");
            args.push(&c_owned);
        }
        args.push(db.to_str().unwrap());
        let (c, out) = run_cli(&args);
        assert!(
            c == exit_code::OK || c == exit_code::DOCTOR_FOUND_ISSUES,
            "edge_endpoint_integrity step {steps} failed (exit {c}): {out}"
        );
        resumed_findings.extend(out["report"]["findings"].as_array().unwrap().iter().cloned());
        if out["report"]["complete"].as_bool().unwrap() {
            break;
        }
        cursor = Some(out["report"]["nextCursor"].as_str().unwrap().to_string());
    }

    assert!(
        steps >= 4,
        "expected >=4 single-unit resume steps exercising si=1, si=2, and ls1 scope pagination, got {steps}"
    );
    assert_eq!(
        resumed_findings, unb_findings,
        "edge_endpoint_integrity --max-work 1 resumed findings must match --unbounded exactly"
    );
}
