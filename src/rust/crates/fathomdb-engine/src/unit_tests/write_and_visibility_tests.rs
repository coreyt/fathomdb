use crate::tests::{Slice65ProjectionEmbedder, NON_PROJECTION_CURSOR_TABLES};
use crate::vector_storage::KIND_TO_SOURCE_TYPE_CASE_SQL;
use crate::{
    derive_stable_id, resolve_builtin_source_type, retain_complete_rank_boundary_candidates,
    Engine, EngineError, IdSpace, IdSpaceKind, InitialState, PreparedWrite, SearchHit,
    SoftFallbackBranch, SourceId, ROW_OWNED_PROJECTIONS,
};
use proptest::prelude::*;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::Connection;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tempfile::TempDir;

#[test]
fn guard_row_owned_registry() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("registry_guard.fathomdb");
    Engine::open(&path).expect("open").engine.close().expect("close");
    let conn = Connection::open(&path).expect("open sqlite");

    let table_names: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .expect("prepare")
        .query_map([], |row| row.get::<_, String>(0))
        .expect("query")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("collect");
    assert!(table_names.len() > 5, "sqlite_master introspection returned nothing useful");

    let has_write_cursor = |table: &str| -> bool {
        conn.prepare(&format!("PRAGMA table_info({table})"))
            .and_then(|mut stmt| {
                let names = stmt
                    .query_map([], |row| row.get::<_, String>(1))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(names.iter().any(|n| n == "write_cursor"))
            })
            .unwrap_or(false)
    };

    let registered: Vec<&str> = ROW_OWNED_PROJECTIONS.iter().map(|p| p.table).collect();

    // (1) Every write_cursor-keyed table is registered or explicitly excused.
    for table in &table_names {
        if !has_write_cursor(table) {
            continue;
        }
        assert!(
            registered.contains(&table.as_str())
                || NON_PROJECTION_CURSOR_TABLES.contains(&table.as_str()),
            "table `{table}` is keyed by write_cursor but is neither registered in \
             ROW_OWNED_PROJECTIONS nor listed as a non-projection source of truth. \
             If it is a projection, register it — otherwise erasure will leave its \
             rows on disk (the `search_index_v2` defect)."
        );
    }

    // (2) Every registered projection actually exists and is erasable by its
    //     declared cursor column (vec0's `rowid` included).
    for projection in ROW_OWNED_PROJECTIONS {
        assert!(
            table_names.iter().any(|t| t == projection.table),
            "registered projection `{}` does not exist in the schema",
            projection.table
        );
        conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM {} WHERE {} = 0",
                projection.table, projection.cursor_column
            ),
            [],
            |row| row.get::<_, u64>(0),
        )
        .unwrap_or_else(|err| {
            panic!(
                "registered projection `{}` is not erasable by `{}`: {err}",
                projection.table, projection.cursor_column
            )
        });
    }

    // (3) `_fathomdb_projection_state` is KIND-owned, not row-owned.
    assert!(
        !has_write_cursor("_fathomdb_projection_state"),
        "_fathomdb_projection_state gained a write_cursor column — re-decide its ownership \
         class before treating it as kind-owned"
    );
    assert!(
        !registered.contains(&"_fathomdb_projection_state"),
        "_fathomdb_projection_state is KIND-owned (per-kind enqueue watermark) and must \
         never be deleted per-cursor: erasing one row would rewind a whole kind's watermark"
    );
}

/// 0.8.20 Slice 15d (R-20-EAV) — PROVE THE GUARD BITES. The two net-new
/// content-storing projection tables (`canonical_attributes`,
/// `property_search_index`) are `write_cursor`-keyed and hold attribute
/// values at rest. This test asserts (1) they ARE registered in
/// `ROW_OWNED_PROJECTIONS` (so `erase_row_projections` reaches them), and (2)
/// the guard's core predicate — "registered OR a named source of truth" —
/// FAILS for either table if it is (hypothetically) removed from the
/// registry. This is what makes forgetting to register a future
/// content-storing projection a red test, not a silent erasure leak.
#[test]
fn slice15d_attribute_projections_registered_and_guard_bites() {
    let registered: Vec<&str> = ROW_OWNED_PROJECTIONS.iter().map(|p| p.table).collect();

    // (1) Content-storing property/attribute projections are registered as row-owned.
    for table in ["canonical_attributes", "property_search_index", "canonical_property_values"] {
        assert!(
            registered.contains(&table),
            "{table} holds attribute values at rest and MUST be in ROW_OWNED_PROJECTIONS \
             so purge/excise_source reach it"
        );
    }

    // (2) The guard predicate BITES: pretend one of them was never
    //     registered — the guard's "registered OR source-of-truth" check must
    //     reject it (the exact assertion `guard_row_owned_registry` runs).
    for hidden in ["canonical_attributes", "property_search_index", "canonical_property_values"] {
        let as_if_unregistered: Vec<&str> =
            registered.iter().copied().filter(|t| *t != hidden).collect();
        let accepted =
            as_if_unregistered.contains(&hidden) || NON_PROJECTION_CURSOR_TABLES.contains(&hidden);
        assert!(
            !accepted,
            "if {hidden} were unregistered the guard would still (incorrectly) accept it — \
             the guard does not actually bite"
        );
    }
}

/// Cause-A (0.8.11.2) / C-2 (0.8.19) — `derive_stable_id` id-space contract:
/// a present `logical_id` yields a `Logical` (`"l:"`) [`IdSpace`]; a NULL or
/// empty `logical_id` falls back to a deterministic `Content` (`"h:"`) sha256
/// content-hash of the body. The typed spaces are prefix-distinguishable and
/// the value is behaviour-neutral (never used in ranking). Post-C-2 the helper
/// returns a typed [`IdSpace`] whose `to_prefixed()` reproduces the pre-swap
/// string byte-for-byte (eu7 no-op basis).
#[test]
fn derive_stable_id_id_space_contract() {
    // logical_id present → Logical space, body-independent.
    assert_eq!(derive_stable_id(Some("alice-1"), "any body"), IdSpace::logical("alice-1"));
    assert_eq!(derive_stable_id(Some("alice-1"), "a different body"), IdSpace::logical("alice-1"));
    // Byte-identical prefixed form to the pre-C-2 `stable_id` string.
    assert_eq!(derive_stable_id(Some("alice-1"), "any body").to_prefixed(), "l:alice-1");

    // NULL logical_id → Content space, deterministic on body.
    let h1 = derive_stable_id(None, "stable body text");
    let h2 = derive_stable_id(None, "stable body text");
    assert_eq!(h1, h2, "content-hash is deterministic");
    assert_eq!(h1.space, IdSpaceKind::Content);
    let h1s = h1.to_prefixed();
    assert!(h1s.starts_with("h:"));
    assert_eq!(h1s.len(), 2 + 64, "h: + sha256 hex");
    assert!(h1s["h:".len()..].chars().all(|c| c.is_ascii_hexdigit()));

    // Empty logical_id is treated as absent (falls back to content-hash).
    assert_eq!(derive_stable_id(Some(""), "stable body text"), h1);

    // Distinct bodies → distinct content-hashes (no collision).
    assert_ne!(derive_stable_id(None, "body A"), derive_stable_id(None, "body B"));
}

/// C-2 (0.8.19 / TC-8) — [`IdSpace`] parse/format round-trip is stable across
/// all three spaces, including a value that itself contains `":"`.
#[test]
fn id_space_parse_format_round_trip() {
    let cases = [
        IdSpace::logical("alice-1"),
        IdSpace::content("a".repeat(64)),
        IdSpace::passage("7"),
        IdSpace::logical("l:weird:value"), // value contains the delimiter
    ];
    for id in cases {
        assert_eq!(IdSpace::parse(&id.to_prefixed()), Some(id.clone()), "round-trip {id:?}");
    }
    assert_eq!(IdSpace::logical("x").to_prefixed(), "l:x");
    assert_eq!(IdSpace::content("y").to_prefixed(), "h:y");
    assert_eq!(IdSpace::passage("3").to_prefixed(), "p:3");
    assert_eq!(IdSpace::parse("untagged"), None);
}

// Pack 1 drift-detection: the Rust helper used by the two writer
// sites must agree with the CASE WHEN used by the Pack 1 reshape
// migration in `migrate_vector_partition_to_pack1`. The CASE SQL
// is exported as `KIND_TO_SOURCE_TYPE_CASE_SQL`; this test
// exercises it against an in-memory SQLite (no sqlite-vec extension
// required — only the CASE) and asserts byte-equal output with the
// Rust helper for every kind in the locked Pack 1 vocabulary
// (incl. the synthetic `doc` -> `article` coercion). See
// `dev/design/0.7.0-vector-quant-pack1.md` D3 / D4.
#[test]
fn resolve_source_type_drift_check() {
    crate::configure_runtime_for_open().unwrap();
    let kinds = ["email", "article", "paper", "meeting", "note", "todo", "doc"];

    // 1. Rust helper return values (table is the contract: changes
    //    here must be reflected in the SQL CASE or this test fails).
    let want: &[(&str, &str)] = &[
        ("email", "email"),
        ("article", "article"),
        ("paper", "paper"),
        ("meeting", "meeting"),
        ("note", "note"),
        ("todo", "todo"),
        ("doc", "article"),
    ];
    for (kind, expected) in want {
        let got = resolve_builtin_source_type(kind).unwrap_or_else(|| {
            panic!("resolve_builtin_source_type({kind}) returned None; want Some({expected})")
        });
        assert_eq!(got, *expected, "Rust helper drift for kind={kind}");
    }
    assert!(
        resolve_builtin_source_type("banana").is_none(),
        "unknown kind must surface as writer error"
    );

    // 2. SQL CASE evaluated against the same kinds. Build a
    //    one-row staging row per kind and SELECT through
    //    KIND_TO_SOURCE_TYPE_CASE_SQL; assert each row equals the
    //    Rust helper's output. Drift in either direction fails.
    let conn = Connection::open_in_memory().expect("in-memory sqlite");
    conn.execute_batch("CREATE TABLE s(kind TEXT NOT NULL)").expect("create s");
    for kind in &kinds {
        conn.execute("INSERT INTO s(kind) VALUES (?1)", [kind]).expect("insert kind");
    }
    let sql = format!("SELECT s.kind, {KIND_TO_SOURCE_TYPE_CASE_SQL} FROM s");
    let mut stmt = conn.prepare(&sql).expect("prepare CASE");
    let rows: Vec<(String, String)> = stmt
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .expect("query")
        .map(|r| r.expect("row"))
        .collect();
    assert_eq!(rows.len(), kinds.len(), "row count drift");
    for (kind, sql_result) in &rows {
        let rust_result = resolve_builtin_source_type(kind).expect("known kind");
        assert_eq!(
            sql_result, rust_result,
            "SQL CASE vs Rust helper drift for kind={kind}: SQL={sql_result}, Rust={rust_result}"
        );
    }
}

#[test]
fn write_advances_cursor() {
    let dir = TempDir::new().unwrap();
    let opened = Engine::open(dir.path().join("rewrite.sqlite")).expect("engine should open");
    let receipt = opened
        .engine
        .write(&[PreparedWrite::Node {
            kind: "doc".to_string(),
            body: "hello".to_string(),
            source_id: crate::SourceId::new("test:fixture").expect("test source id"),
            logical_id: None,
            state: crate::InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        }])
        .expect("write should succeed");

    assert_eq!(receipt.cursor, 1);
}

#[test]
fn write_batch_prepares_visibility_triggered_statements_once() {
    let dir = TempDir::new().unwrap();
    let opened =
        Engine::open(dir.path().join("statement-cache.sqlite")).expect("engine should open");
    let canonical_prepares = Arc::new(AtomicUsize::new(0));
    let supersession_prepares = Arc::new(AtomicUsize::new(0));
    let search_index_prepares = Arc::new(AtomicUsize::new(0));
    let fielded_index_prepares = Arc::new(AtomicUsize::new(0));
    let revision_probe_prepares = Arc::new(AtomicUsize::new(0));
    let artifact_prepares = Arc::new(AtomicUsize::new(0));
    let terminal_prepares = Arc::new(AtomicUsize::new(0));
    {
        let mut guard = opened.engine.connection.lock().expect("writer lock");
        let connection = guard.as_mut().expect("open writer");
        connection.flush_prepared_statement_cache();
        let canonical_prepares = Arc::clone(&canonical_prepares);
        let supersession_prepares = Arc::clone(&supersession_prepares);
        let search_index_prepares = Arc::clone(&search_index_prepares);
        let fielded_index_prepares = Arc::clone(&fielded_index_prepares);
        let revision_probe_prepares = Arc::clone(&revision_probe_prepares);
        let artifact_prepares = Arc::clone(&artifact_prepares);
        let terminal_prepares = Arc::clone(&terminal_prepares);
        connection
            .authorizer(Some(move |context: AuthContext<'_>| {
                match context.action {
                    AuthAction::Insert { table_name } if context.accessor.is_none() => {
                        match table_name {
                            "canonical_nodes" => {
                                canonical_prepares.fetch_add(1, Ordering::Relaxed);
                            }
                            "search_index" => {
                                search_index_prepares.fetch_add(1, Ordering::Relaxed);
                            }
                            "search_index_v2" => {
                                fielded_index_prepares.fetch_add(1, Ordering::Relaxed);
                            }
                            "_fathomdb_artifact_revisions" => {
                                artifact_prepares.fetch_add(1, Ordering::Relaxed);
                            }
                            "_fathomdb_projection_terminal" => {
                                terminal_prepares.fetch_add(1, Ordering::Relaxed);
                            }
                            _ => {}
                        }
                    }
                    AuthAction::Update {
                        table_name: "canonical_nodes",
                        column_name: "superseded_at",
                    } if context.accessor.is_none() => {
                        supersession_prepares.fetch_add(1, Ordering::Relaxed);
                    }
                    AuthAction::Read {
                        table_name: "_fathomdb_artifact_revisions",
                        column_name: "revision_id",
                    } if context.accessor.is_none() => {
                        revision_probe_prepares.fetch_add(1, Ordering::Relaxed);
                    }
                    _ => {}
                }
                Authorization::Allow
            }))
            .expect("install preparation counter");
    }

    let source_id = SourceId::new("test:statement-cache").unwrap();
    let batch = (0..4)
        .map(|index| PreparedWrite::Node {
            kind: "doc".to_string(),
            body: format!("body {index}"),
            source_id: source_id.clone(),
            logical_id: Some(format!("logical-{index}")),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        })
        .collect::<Vec<_>>();
    opened.engine.write(&batch).expect("batch write");

    assert_eq!(canonical_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(supersession_prepares.load(Ordering::Relaxed), 0);
    assert_eq!(search_index_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(fielded_index_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(revision_probe_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(artifact_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(terminal_prepares.load(Ordering::Relaxed), 1);

    // Superseding the same 4 logical_ids prepares the UPDATE statement and source-revision
    // lookup once across all 4 rows without evicting any cached batch statements.
    opened.engine.write(&batch).expect("superseding batch write");
    assert_eq!(canonical_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(supersession_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(search_index_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(fielded_index_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(revision_probe_prepares.load(Ordering::Relaxed), 2);
    assert_eq!(artifact_prepares.load(Ordering::Relaxed), 1);
    assert_eq!(terminal_prepares.load(Ordering::Relaxed), 1);
}

#[test]
fn governed_node_batch_advances_visibility_once() {
    let dir = TempDir::new().unwrap();
    let opened = Engine::open(dir.path().join("visibility-batch.sqlite")).unwrap();
    let before = crate::frozen_read::load_visibility_generation(
        opened.engine.connection.lock().unwrap().as_ref().unwrap(),
    )
    .unwrap();
    let source_id = SourceId::new("test:visibility-batch").unwrap();
    let batch = (0..4)
        .map(|index| PreparedWrite::Node {
            kind: "doc".to_string(),
            body: format!("body {index}"),
            source_id: source_id.clone(),
            logical_id: Some(format!("logical-{index}")),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        })
        .collect::<Vec<_>>();

    opened.engine.write(&batch).unwrap();

    let after = crate::frozen_read::load_visibility_generation(
        opened.engine.connection.lock().unwrap().as_ref().unwrap(),
    )
    .unwrap();
    assert_eq!(after, before + 1);
}

#[test]
fn projection_batches_coalesce_visibility_invalidation() {
    let dir = TempDir::new().unwrap();
    let opened = Engine::open_with_embedder_for_test(
        dir.path().join("projection-visibility-batch.sqlite"),
        Arc::new(Slice65ProjectionEmbedder),
    )
    .unwrap();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    let before = crate::frozen_read::load_visibility_generation(
        opened.engine.connection.lock().unwrap().as_ref().unwrap(),
    )
    .unwrap();
    let source_id = SourceId::new("test:projection-visibility-batch").unwrap();
    let batch = (0..32)
        .map(|index| PreparedWrite::Node {
            kind: "doc".to_string(),
            body: format!("body {index}"),
            source_id: source_id.clone(),
            logical_id: Some(format!("logical-{index}")),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        })
        .collect::<Vec<_>>();

    opened.engine.write(&batch).unwrap();
    opened.engine.drain(5_000).unwrap();

    let guard = opened.engine.connection.lock().unwrap();
    let connection = guard.as_ref().unwrap();
    let after = crate::frozen_read::load_visibility_generation(connection).unwrap();
    assert!(
        after <= before + 1 + batch.len() as u64,
        "projection visibility advanced once per row mutation: before={before}, after={after}"
    );
    assert_eq!(
        connection
            .query_row("SELECT COUNT(*) FROM _fathomdb_vector_rows", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
        batch.len() as i64
    );
}

#[test]
fn custom_projection_trigger_forces_row_trigger_fallback() {
    let dir = TempDir::new().unwrap();
    let opened = Engine::open_with_embedder_for_test(
        dir.path().join("projection-custom-trigger.sqlite"),
        Arc::new(Slice65ProjectionEmbedder),
    )
    .unwrap();
    opened.engine.configure_vector_kind_for_test("doc").unwrap();
    {
        let guard = opened.engine.connection.lock().unwrap();
        guard
            .as_ref()
            .unwrap()
            .execute_batch(
                "CREATE TABLE custom_projection_fires(id INTEGER PRIMARY KEY);
                 CREATE TRIGGER custom_projection_insert
                 AFTER INSERT ON _fathomdb_vector_rows
                 BEGIN INSERT INTO custom_projection_fires VALUES(NULL); END;",
            )
            .unwrap();
    }
    let source_id = SourceId::new("test:projection-custom-trigger").unwrap();
    let batch = (0..4)
        .map(|index| PreparedWrite::Node {
            kind: "doc".to_string(),
            body: format!("body {index}"),
            source_id: source_id.clone(),
            logical_id: Some(format!("logical-{index}")),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        })
        .collect::<Vec<_>>();

    opened.engine.write(&batch).unwrap();
    opened.engine.drain(5_000).unwrap();

    let guard = opened.engine.connection.lock().unwrap();
    assert_eq!(
        guard
            .as_ref()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM custom_projection_fires", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
        batch.len() as i64
    );
}

#[test]
fn visibility_exhaustion_rolls_back_and_restores_triggers() {
    let dir = TempDir::new().unwrap();
    let opened = Engine::open(dir.path().join("visibility-exhaustion.sqlite")).unwrap();
    {
        let guard = opened.engine.connection.lock().unwrap();
        let connection = guard.as_ref().unwrap();
        connection
            .execute(
                "UPDATE _fathomdb_read_visibility_state
                 SET generation=9223372036854775807 WHERE singleton=1",
                [],
            )
            .unwrap();
    }
    let node = PreparedWrite::Node {
        kind: "doc".to_string(),
        body: "body".to_string(),
        source_id: SourceId::new("test:visibility-exhaustion").unwrap(),
        logical_id: Some("logical".to_string()),
        state: InitialState::Active,
        reason: None,
        valid_from: None,
        valid_until: None,
        properties: None,
    };

    assert!(matches!(opened.engine.write(std::slice::from_ref(&node)), Err(EngineError::Storage)));

    {
        let guard = opened.engine.connection.lock().unwrap();
        let connection = guard.as_ref().unwrap();
        assert!(connection
            .db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER)
            .unwrap());
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM canonical_nodes", [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap(),
            0
        );
        assert_eq!(
            crate::frozen_read::load_visibility_generation(connection).unwrap(),
            9_223_372_036_854_775_807
        );
        connection
            .execute(
                "UPDATE _fathomdb_read_visibility_state SET generation=0 WHERE singleton=1",
                [],
            )
            .unwrap();
    }
    opened.engine.write(&[node]).unwrap();
    let guard = opened.engine.connection.lock().unwrap();
    assert_eq!(crate::frozen_read::load_visibility_generation(guard.as_ref().unwrap()).unwrap(), 1);
}

#[test]
fn custom_canonical_trigger_forces_row_trigger_fallback() {
    let dir = TempDir::new().unwrap();
    let opened = Engine::open(dir.path().join("visibility-custom-trigger.sqlite")).unwrap();
    let before;
    {
        let guard = opened.engine.connection.lock().unwrap();
        let connection = guard.as_ref().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE custom_trigger_fires(id INTEGER PRIMARY KEY);
                 CREATE TRIGGER custom_canonical_insert
                 AFTER INSERT ON canonical_nodes
                 BEGIN INSERT INTO custom_trigger_fires VALUES(NULL); END;",
            )
            .unwrap();
        before = crate::frozen_read::load_visibility_generation(connection).unwrap();
    }
    let source_id = SourceId::new("test:visibility-custom-trigger").unwrap();
    let batch = (0..4)
        .map(|index| PreparedWrite::Node {
            kind: "doc".to_string(),
            body: format!("body {index}"),
            source_id: source_id.clone(),
            logical_id: Some(format!("logical-{index}")),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
        })
        .collect::<Vec<_>>();

    opened.engine.write(&batch).unwrap();

    let guard = opened.engine.connection.lock().unwrap();
    let connection = guard.as_ref().unwrap();
    assert_eq!(
        connection
            .query_row("SELECT COUNT(*) FROM custom_trigger_fires", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        4
    );
    assert_eq!(crate::frozen_read::load_visibility_generation(connection).unwrap(), before + 12);
}

#[test]
fn custom_internal_trigger_targets_force_row_trigger_fallback() {
    for (case, table) in [
        ("open-state", "_fathomdb_open_state"),
        ("visibility-state", "_fathomdb_read_visibility_state"),
    ] {
        let dir = TempDir::new().unwrap();
        let opened = Engine::open(dir.path().join(format!("{case}.sqlite"))).unwrap();
        {
            let guard = opened.engine.connection.lock().unwrap();
            let connection = guard.as_ref().unwrap();
            let insert_trigger = if table == "_fathomdb_open_state" {
                format!(
                    "CREATE TRIGGER custom_internal_insert
                     AFTER INSERT ON {table}
                     BEGIN INSERT INTO custom_trigger_fires VALUES(NULL); END;"
                )
            } else {
                String::new()
            };
            connection
                .execute_batch(&format!(
                    "CREATE TABLE custom_trigger_fires(id INTEGER PRIMARY KEY);
                     CREATE TRIGGER custom_internal_update
                     AFTER UPDATE ON {table}
                     BEGIN INSERT INTO custom_trigger_fires VALUES(NULL); END;
                     {insert_trigger}"
                ))
                .unwrap();
        }

        opened
            .engine
            .write(&[PreparedWrite::Node {
                kind: "doc".to_string(),
                body: "body".to_string(),
                source_id: SourceId::new(format!("test:{case}")).unwrap(),
                logical_id: Some(format!("logical-{case}")),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            }])
            .unwrap();

        let guard = opened.engine.connection.lock().unwrap();
        assert!(
            guard
                .as_ref()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM custom_trigger_fires", [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap()
                > 0,
            "custom trigger on {table} was suppressed"
        );
    }
}

proptest! {
    #[test]
    fn completed_rank_group_matches_the_full_stable_prefix(
        scores in proptest::collection::vec(-20_i16..=0_i16, 1..200),
        requested_limit in 1_usize..100,
    ) {
        let hit = |cursor: u64, score: f64| SearchHit {
            id: IdSpace::logical(format!("rank-stream-{cursor}")),
            write_cursor: cursor,
            kind: "doc".to_string(),
            body: format!("body {cursor}"),
            score,
            branch: SoftFallbackBranch::Text,
            source_id: Some("slice20:test".to_string()),
            ce_score: None,
            properties: None,
        };
        let mut native = scores
            .iter()
            .enumerate()
            .map(|(index, score)| hit(index as u64 + 1, f64::from(*score)))
            .collect::<Vec<_>>();
        native.sort_by(|left, right| {
            left.score
                .total_cmp(&right.score)
                .then_with(|| right.write_cursor.cmp(&left.write_cursor))
        });
        let limit = requested_limit.min(native.len());
        let boundary_score = native[limit - 1].score;
        let completed = native
            .iter()
            .take_while(|candidate| {
                candidate.score.total_cmp(&boundary_score) != std::cmp::Ordering::Greater
            })
            .cloned()
            .collect::<Vec<_>>();
        let selected = retain_complete_rank_boundary_candidates(completed, limit);
        let mut expected = native;
        expected.sort_by(|left, right| {
            left.score
                .total_cmp(&right.score)
                .then_with(|| left.write_cursor.cmp(&right.write_cursor))
        });
        expected.truncate(limit);
        prop_assert_eq!(selected, expected);
    }
}
