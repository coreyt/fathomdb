use std::sync::{mpsc, Arc};
use std::time::Duration;

use fathomdb_engine::{Engine, EngineError, InitialState, PreparedWrite, SourceId};

fn node(id: &str, source: &str, body: &str) -> PreparedWrite {
    PreparedWrite::Node {
        kind: "doc".into(),
        body: body.into(),
        source_id: SourceId::new(source).unwrap(),
        logical_id: Some(id.into()),
        state: InitialState::Active,
        reason: None,
        valid_from: None,
        valid_until: None,
        properties: None,
    }
}

#[test]
fn committed_sanitation_unit_releases_primary_for_native_read() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(Engine::open(dir.path().join("yield.sqlite")).unwrap().engine);
    engine
        .write(&[node("target", "target", "privateword"), node("survivor", "other", "publicword")])
        .unwrap();
    let other = Arc::clone(&engine);
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "after_sanitation_unit",
        Box::new(move || {
            let (tx, rx) = mpsc::channel();
            let reader = Arc::clone(&other);
            std::thread::spawn(move || {
                let _ = tx.send(reader.node_importance(2));
            });
            rx.recv_timeout(Duration::from_secs(2)).map_err(|_| EngineError::Scheduler)??;
            Ok(())
        }),
    );
    engine.erase_source("target").expect(
        "a committed sanitation unit must release the primary connection before its rendezvous",
    );
    engine.close().unwrap();
}

fn dependent_seed(path: &std::path::Path) -> Engine {
    use fathomdb_engine::{
        ArtifactRevisionId, CanonicalHash, ProvenancedNodeV1, SourceDependencyRegistrationV1,
        SourceLocator, SourceRevisionId, SourceVersionId, WriteProvenanceV1,
    };
    use sha2::Digest;
    let engine = Engine::open(path).unwrap().engine;
    let body = "privateuniqueterm subject";
    let hash = sha2::Sha256::digest(body.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let make = |logical: &str, content: &str, provenance| {
        PreparedWrite::ProvenancedNode(ProvenancedNodeV1 {
            kind: "doc".into(),
            body: content.into(),
            source_id: SourceId::new("target").unwrap(),
            logical_id: Some(logical.into()),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            provenance,
            properties: None,
        })
    };
    engine
        .write(&[
            make(
                "subject",
                body,
                WriteProvenanceV1::canonical(
                    ArtifactRevisionId::new("source-r1").unwrap(),
                    SourceVersionId::new("v1").unwrap(),
                ),
            ),
            make(
                "dependent",
                "derived private text",
                WriteProvenanceV1::derived(
                    ArtifactRevisionId::new("derived-r1").unwrap(),
                    SourceVersionId::new("v1").unwrap(),
                    SourceRevisionId::new("source-r1").unwrap(),
                    SourceLocator::whole_body(),
                    CanonicalHash::sha256(&hash).unwrap(),
                ),
            ),
            node("survivor", "survivor", "public content"),
        ])
        .unwrap();
    engine
        .register_source_dependency(
            SourceDependencyRegistrationV1::new("dep-1", "source-r1", "derived-r1").unwrap(),
        )
        .unwrap();
    engine
}

#[test]
fn unrelated_survivor_updates_progress_while_registered_debt_is_sanitizing() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(dependent_seed(&dir.path().join("scoped.sqlite")));
    let other = Arc::clone(&engine);
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "after_sanitation_unit",
        Box::new(move || {
            assert_eq!(other.query_i64_col_for_test("SELECT count(*) FROM _fathomdb_dependency_closures WHERE phase!='complete'").unwrap(), vec![1]);
            for write in
                [node("new", "other", "new public"), node("survivor", "survivor", "updated public")]
            {
                other
                    .write(&[write])
                    .expect("unrelated plain survivor writes must progress during sanitation");
            }
            for write in [
                node("replacement", "target", "new payload"),
                node("dependent", "other", "recreated derived payload"),
            ] {
                assert!(
                    matches!(other.write(&[write]), Err(EngineError::ErasureIncomplete { .. })),
                    "affected identities remain fenced"
                );
            }
            Ok(())
        }),
    );
    engine.erase_source("target").unwrap();
    assert_eq!(
        engine
            .query_i64_col_for_test("SELECT count(*) FROM canonical_nodes WHERE source_id='target'")
            .unwrap(),
        vec![0]
    );
    assert_eq!(engine.query_i64_col_for_test("SELECT count(*) FROM canonical_nodes WHERE logical_id='survivor' AND superseded_at IS NULL AND body='updated public'").unwrap(), vec![1]);
    engine.close().unwrap();
}

#[test]
fn unsupported_native_envelope_refuses_before_deletion_or_debt() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(dir.path().join("envelope.sqlite")).unwrap().engine;
    engine.write(&[node("target", "target", &"x".repeat((2 << 20) + 1))]).unwrap();
    assert!(
        matches!(engine.erase_source("target"), Err(EngineError::ErasureIncomplete { stage, .. }) if stage == "physical_admission")
    );
    assert_eq!(
        engine
            .query_i64_col_for_test("SELECT count(*) FROM canonical_nodes WHERE source_id='target'")
            .unwrap(),
        vec![1]
    );
    assert_eq!(
        engine
            .query_i64_col_for_test(
                "SELECT count(*) FROM _fathomdb_open_state WHERE key='_fathomdb_physical_erasure'"
            )
            .unwrap(),
        vec![0]
    );
    engine.close().unwrap();
}

#[test]
fn missing_v2_denial_authority_refuses_open() {
    for field in ["denied_sources", "denied_identities", "safe_boundary", "redacted"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invalid-authority.sqlite");
        let engine = Engine::open(&path).unwrap().engine;
        engine.write(&[node("target", "target", "privateword")]).unwrap();
        let pin = rusqlite::Connection::open(&path).unwrap();
        pin.execute_batch("BEGIN; SELECT * FROM canonical_nodes;").unwrap();
        fathomdb_engine::arm_physical_erasure_hook_for_test(
            "after_delete_commit",
            Box::new(|| Err(EngineError::Storage)),
        );
        assert!(engine.erase_source("target").is_err());
        engine.close().unwrap();
        let c = rusqlite::Connection::open(&path).unwrap();
        assert_eq!(c.execute("UPDATE _fathomdb_open_state SET value=json_remove(value,?1) WHERE key='_fathomdb_physical_erasure'", [format!("$.{field}")]).unwrap(), 1);
        drop(c);
        drop(pin);
        assert!(Engine::open(&path).is_err(), "v2 journal missing {field} cannot authorize writes");
    }
}

fn edge(id: &str, from: &str, to: &str) -> PreparedWrite {
    PreparedWrite::Edge {
        kind: "rel".into(),
        from: from.into(),
        to: to.into(),
        source_id: SourceId::new("other").unwrap(),
        logical_id: Some(id.into()),
        body: Some("public relationship".into()),
        t_valid: None,
        t_invalid: None,
        confidence: None,
        extractor_model_id: None,
        temporal_fallback: None,
        properties: None,
    }
}

#[test]
fn survivor_edge_supersession_cannot_touch_an_old_denied_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(dependent_seed(&dir.path().join("old-endpoint.sqlite")));
    engine.write(&[edge("reference", "subject", "survivor")]).unwrap();
    let other = Arc::clone(&engine);
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "after_sanitation_unit",
        Box::new(move || {
            assert!(
                matches!(
                    other.write(&[edge("reference", "survivor", "survivor")]),
                    Err(EngineError::ErasureIncomplete { .. })
                ),
                "old affected endpoints remain fenced even when replacement endpoints are clean"
            );
            assert_eq!(other.query_i64_col_for_test("SELECT count(*) FROM canonical_edges WHERE logical_id='reference' AND from_id='subject' AND superseded_at IS NULL").unwrap(), vec![1]);
            Ok(())
        }),
    );
    engine.erase_source("target").unwrap();
    engine.close().unwrap();
}

#[test]
fn busy_finalization_redacts_denial_metadata_and_retry_processes_its_own_argument() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("redacted.sqlite");
    let engine = dependent_seed(&path);
    // W12 Ask 3a (ADR-0.8.28 amendment): under Autonomous two-truncate ordering,
    // `prepare_redacted` commits only after the first truncate succeeds; pin the
    // WAL at `after_redacted_commit` to force the second truncate BUSY on the
    // redacted identity-free finalization tombstone.
    let held_pin = Arc::new(std::sync::Mutex::new(None));
    let pin_slot = Arc::clone(&held_pin);
    let pin_path = path.clone();
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "after_redacted_commit",
        Box::new(move || {
            let pin = rusqlite::Connection::open(&pin_path).unwrap();
            pin.execute_batch("BEGIN; SELECT * FROM canonical_nodes;").unwrap();
            *pin_slot.lock().unwrap() = Some(pin);
            Ok(())
        }),
    );
    assert!(matches!(engine.erase_source("target"), Err(EngineError::ErasureIncomplete { .. })));
    assert_eq!(engine.query_i64_col_for_test("SELECT json_extract(value,'$.redacted') FROM _fathomdb_open_state WHERE key='_fathomdb_physical_erasure'").unwrap(), vec![1], "checkpoint waits on a durable identity-free finalization tombstone");
    assert_eq!(engine.query_i64_col_for_test("SELECT length(json_extract(value,'$.retry')) + json_array_length(value,'$.denied_sources') + json_array_length(value,'$.denied_identities') FROM _fathomdb_open_state WHERE key='_fathomdb_physical_erasure'").unwrap(), vec![0]);
    assert!(matches!(
        engine.write(&[node("new", "other", "public")]),
        Err(EngineError::ErasureIncomplete { .. })
    ));
    if let Some(pin) = held_pin.lock().unwrap().take() {
        pin.execute_batch("ROLLBACK").unwrap();
    }
    let report = engine.erase_source("survivor").unwrap();
    assert!(report.completed_pending_erasure);
    assert_eq!(report.nodes_excised, 1);
    assert_eq!(
        engine.query_i64_col_for_test("SELECT count(*) FROM canonical_nodes").unwrap(),
        vec![0],
        "finishing another target is not success for this call's own argument"
    );
    engine.close().unwrap();
}

#[test]
fn committed_debt_finishes_on_idle_engine_without_another_call() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("idle.sqlite");
    let engine = dependent_seed(&path);
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "after_delete_commit",
        Box::new(|| Err(EngineError::Storage)),
    );
    assert!(engine.erase_source("target").is_err());
    let observer = rusqlite::Connection::open(&path).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let completed = loop {
        let owed: bool = observer.query_row("SELECT EXISTS(SELECT 1 FROM _fathomdb_open_state WHERE key='_fathomdb_physical_erasure') OR EXISTS(SELECT 1 FROM _fathomdb_dependency_closures WHERE phase!='complete')", [], |r| r.get(0)).unwrap();
        if !owed {
            break true;
        }
        if std::time::Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(completed, "committed cleanup must receive service while the Engine is idle");
    engine.close().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.windows(b"derived private text".len()).any(|w| w == b"derived private text"));
}

#[test]
fn finalization_defers_new_pooled_snapshots_until_the_attempt_releases_admission() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(dependent_seed(&dir.path().join("reader-gate.sqlite")));
    let other = Arc::clone(&engine);
    let worker = Arc::new(std::sync::Mutex::new(None));
    let worker_slot = Arc::clone(&worker);
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "after_redacted_commit",
        Box::new(move || {
            let (tx, rx) = mpsc::channel();
            let reader = Arc::clone(&other);
            *worker_slot.lock().unwrap() = Some(std::thread::spawn(move || {
                let result = reader.read_get("survivor", &fathomdb_engine::ReadView::default());
                let _ = tx.send(());
                result
            }));
            assert!(
                matches!(
                    rx.recv_timeout(Duration::from_millis(100)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ),
                "new pooled snapshots must await the finite finalization attempt"
            );
            Ok(())
        }),
    );
    engine.erase_source("target").unwrap();
    assert!(worker.lock().unwrap().take().unwrap().join().unwrap().unwrap().is_some());
    engine.close().unwrap();
}

#[test]
fn stage_profile_measures_native_writer_ownership_separately_from_sanitation() {
    let dir = tempfile::tempdir().unwrap();
    let engine = dependent_seed(&dir.path().join("profile.sqlite"));
    engine.enable_physical_cleanup_metrics_for_test();
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "before_delete_commit",
        Box::new(|| {
            std::thread::sleep(Duration::from_millis(20));
            Ok(())
        }),
    );
    engine.erase_source("target").unwrap();
    let metrics = engine.physical_cleanup_metrics_for_test();
    for stage in [
        "projection_drain",
        "native",
        "native_writer_wait",
        "native_writer_hold",
        "sanitation",
        "sanitation_writer_wait",
        "sanitation_writer_hold",
        "reader_drain",
        "checkpoint",
        "call_lifecycle",
        "completed_lifecycle",
    ] {
        assert!(
            metrics[stage]["count"].as_u64().unwrap_or(0) > 0,
            "missing actual stage: {stage}: {metrics}"
        );
    }
    assert!(
        metrics["native_writer_hold"]["total_ns"].as_u64().unwrap() >= 20_000_000,
        "the injected native hold must be attributed to writer ownership"
    );
    assert_eq!(metrics["completed_lifecycle"]["count"], 1);
    engine.close().unwrap();
}

#[test]
fn refused_physical_request_does_not_leave_a_running_lifecycle_measurement() {
    let dir = tempfile::tempdir().unwrap();
    let engine = dependent_seed(&dir.path().join("refused-profile.sqlite"));
    engine.enable_physical_cleanup_metrics_for_test();
    assert!(engine.purge("subject").is_err(), "purge requires deleted-first");
    assert_eq!(engine.physical_cleanup_metrics_for_test()["_unfinished_lifecycle"], false, "a request refused before durable admission cannot contaminate a later operation's lifecycle");
    engine.erase_source("target").unwrap();
    assert_eq!(engine.physical_cleanup_metrics_for_test()["completed_lifecycle"]["count"], 1);
    engine.close().unwrap();
}

#[test]
fn synchronous_finalization_profiles_its_writer_ownership() {
    let dir = tempfile::tempdir().unwrap();
    let engine = dependent_seed(&dir.path().join("finalization-profile.sqlite"));
    engine.enable_physical_cleanup_metrics_for_test();
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "after_redacted_commit",
        Box::new(|| {
            std::thread::sleep(Duration::from_millis(20));
            Ok(())
        }),
    );
    engine.erase_source("target").unwrap();
    let metrics = engine.physical_cleanup_metrics_for_test();
    assert!(metrics["finalization_writer_hold"]["total_ns"].as_u64().unwrap_or(0) >= 20_000_000, "synchronous finalization ownership must include the injected post-redaction hold: {metrics}");
    assert!(metrics["physical_writer_hold"]["total_ns"].as_u64().unwrap_or(0) >= 20_000_000);
    engine.close().unwrap();
}

#[test]
fn singleton_saturation_refuses_before_accepting_another_target() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(dependent_seed(&dir.path().join("saturation.sqlite")));
    let other = Arc::clone(&engine);
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "after_sanitation_unit",
        Box::new(move || {
            let (tx, rx) = mpsc::channel();
            let caller = Arc::clone(&other);
            std::thread::spawn(move || {
                let _ = tx.send(caller.erase_source("survivor"));
            });
            let result =
                rx.recv_timeout(Duration::from_millis(250)).map_err(|_| EngineError::Scheduler)?;
            assert!(
                matches!(result, Err(EngineError::ErasureIncomplete { .. })),
                "the singleton does not queue another destructive request"
            );
            assert!(other
                .read_get("survivor", &fathomdb_engine::ReadView::default())
                .unwrap()
                .is_some());
            Ok(())
        }),
    );
    engine
        .erase_source("target")
        .expect("saturated second operation must return before this operation resumes");
    assert!(engine.read_get("survivor", &fathomdb_engine::ReadView::default()).unwrap().is_some());
    engine.close().unwrap();
}

fn wait_for_autonomous_completion(path: &std::path::Path) {
    let observer = rusqlite::Connection::open(path).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let owed: bool = observer.query_row("SELECT EXISTS(SELECT 1 FROM _fathomdb_open_state WHERE key='_fathomdb_physical_erasure') OR EXISTS(SELECT 1 FROM _fathomdb_dependency_closures WHERE phase!='complete' AND cause IN ('purged','source_erased'))", [], |r| r.get(0)).unwrap();
        if !owed {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "automatic physical work did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "child process for autonomous reopen witnesses"]
fn slice83_crash_child() {
    let path = std::path::PathBuf::from(std::env::var_os("SLICE83_DB").unwrap());
    let phase = match std::env::var("SLICE83_PHASE").unwrap().as_str() {
        "after_delete_commit" => "after_delete_commit",
        "after_sanitation_unit" => "after_sanitation_unit",
        "after_redacted_commit" => "after_redacted_commit",
        _ => panic!("unknown crash phase"),
    };
    let engine = Engine::open(&path).unwrap().engine;
    fathomdb_engine::arm_physical_erasure_hook_for_test(phase, Box::new(|| std::process::exit(73)));
    engine.erase_source("target").unwrap();
    panic!("crash boundary not reached");
}

#[test]
fn process_crash_reopen_resumes_without_target_or_followup_engine_calls() {
    for phase in ["after_delete_commit", "after_sanitation_unit", "after_redacted_commit"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reopen.sqlite");
        dependent_seed(&path).close().unwrap();
        let exact = crate::child_test::child_exact_name(module_path!(), "slice83_crash_child");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", exact.as_str(), "--ignored"])
            .env("SLICE83_DB", &path)
            .env("SLICE83_PHASE", phase)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(73));
        crate::child_test::assert_child_ran_one_test(
            &String::from_utf8_lossy(&output.stdout),
            &exact,
        );
        let engine = Engine::open(&path).unwrap().engine;
        wait_for_autonomous_completion(&path);
        engine.close().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            !bytes.windows(b"privateuniqueterm".len()).any(|w| w == b"privateuniqueterm"),
            "{phase}"
        );
    }
}

#[test]
fn pinned_owned_reader_preserves_scope_then_close_joins_service_and_readers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("owned-reader.sqlite");
    let engine = Arc::new(dependent_seed(&path));
    let (ready, release) = engine.pause_reader_with_timeout_for_test();
    ready.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(engine.erase_source("target"), Err(EngineError::ErasureIncomplete { stage, .. }) if stage == "wal_checkpoint")
    );
    engine.write(&[node("new", "other", "allowed before redacted tombstone")]).unwrap();
    assert!(!engine.pending_erasures().unwrap().is_empty());
    let closing = Arc::clone(&engine);
    let (done_tx, done_rx) = mpsc::channel();
    let close = std::thread::spawn(move || {
        let _ = done_tx.send(closing.close());
    });
    assert!(
        matches!(
            done_rx.recv_timeout(Duration::from_millis(30)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ),
        "an admitted snapshot runs to completion during close"
    );
    drop(release);
    done_rx.recv_timeout(Duration::from_secs(3)).unwrap().unwrap();
    close.join().unwrap();
    let reopened = Engine::open(&path).unwrap().engine;
    wait_for_autonomous_completion(&path);
    assert!(reopened.read_get("new", &fathomdb_engine::ReadView::default()).unwrap().is_some());
    reopened.close().unwrap();
}

fn update_at_units(engine: Arc<Engine>, updates: Arc<std::sync::atomic::AtomicUsize>) {
    fathomdb_engine::arm_physical_erasure_hook_for_test(
        "after_sanitation_unit",
        Box::new(move || {
            let index = updates.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let progress_sql = "SELECT json_extract(value,'$.family')*2+json_extract(value,'$.started') FROM _fathomdb_open_state WHERE key='_fathomdb_fts_sanitation'";
            let progress = engine.query_i64_col_for_test(progress_sql).unwrap();
            engine
                .write(&[node("survivor", "survivor", &format!("public revision {index}"))])
                .unwrap();
            assert_eq!(
                engine.query_i64_col_for_test(progress_sql).unwrap(),
                progress,
                "survivor supersession must preserve the committed family/continuation cursor"
            );
            if index < 31 {
                update_at_units(Arc::clone(&engine), Arc::clone(&updates));
            }
            Ok(())
        }),
    );
}

#[test]
fn bounded_survivor_updates_do_not_restart_sanitation_or_republish_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("updates.sqlite");
    let engine = Arc::new(dependent_seed(&path));
    let updates = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    update_at_units(Arc::clone(&engine), Arc::clone(&updates));
    engine.erase_source("target").unwrap();
    let count = updates.load(std::sync::atomic::Ordering::SeqCst);
    assert!(count >= 4, "foreground updates must interleave across FTS families");
    assert!(count <= 32);
    assert!(engine.pending_erasures().unwrap().is_empty());
    assert_eq!(
        engine.read_get("survivor", &fathomdb_engine::ReadView::default()).unwrap().unwrap().body,
        format!("public revision {}", count - 1)
    );
    engine.close().unwrap();
}

#[test]
fn custom_trigger_cannot_relabel_an_old_survivor_into_denied_scope() {
    for temporary in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let engine = Arc::new(Engine::open(dir.path().join("trigger.sqlite")).unwrap().engine);
        engine
            .write(&[
                node("target", "target", "privateword"),
                node("survivor", "survivor", "publicword"),
            ])
            .unwrap();
        let temp = if temporary { "TEMP" } else { "" };
        engine.execute_for_test(&format!("CREATE {temp} TRIGGER application_relabel AFTER INSERT ON canonical_nodes WHEN NEW.source_id='other' BEGIN UPDATE canonical_nodes SET logical_id='target',source_id='target' WHERE logical_id='survivor'; END;")).unwrap();
        let other = Arc::clone(&engine);
        fathomdb_engine::arm_physical_erasure_hook_for_test(
            "after_sanitation_unit",
            Box::new(move || {
                let inventory = "SELECT count(*) FROM canonical_nodes UNION ALL SELECT count(*) FROM search_index UNION ALL SELECT count(*) FROM _fathomdb_artifact_revisions";
                let before = other.query_i64_col_for_test(inventory).unwrap();
                assert!(
                    matches!(other.write(&[node("new", "other", "ordinary")]), Err(EngineError::ErasureIncomplete { ref stage, .. }) if stage == "dependency_closure"),
                    "application-trigger effects are not certified plain writes"
                );
                assert_eq!(other.query_i64_col_for_test(inventory).unwrap(), before);
                assert_eq!(
                    other
                        .read_get("survivor", &fathomdb_engine::ReadView::default())
                        .unwrap()
                        .unwrap()
                        .body,
                    "publicword"
                );
                assert!(other
                    .read_get("target", &fathomdb_engine::ReadView::default())
                    .unwrap()
                    .is_none());
                Ok(())
            }),
        );
        engine.erase_source("target").unwrap();
        engine.write(&[node("new", "other", "ordinary")]).unwrap();
        assert!(
            engine.read_get("target", &fathomdb_engine::ReadView::default()).unwrap().is_some(),
            "ordinary trigger execution remains supported without debt"
        );
        engine.close().unwrap();
    }
}
