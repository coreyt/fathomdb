use fathomdb_engine::{
    configure_runtime, EmbedderChoice, Engine, EngineConfig, InitialState, PreparedWrite,
    ProjectionFts, ProjectionRole, ProjectionSpec, ProjectionVector, PropertyEntityClass,
    RuntimeSqliteMode, SourceId, WriteProvenanceV1,
};
use std::path::{Path, PathBuf};

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub(crate) fn node_with(
    kind: &str,
    logical_id: Option<&str>,
    body: &str,
    source_id: &str,
    state: InitialState,
    reason: Option<&str>,
    valid_from: Option<i64>,
    valid_until: Option<i64>,
) -> PreparedWrite {
    PreparedWrite::Node {
        kind: kind.into(),
        body: body.into(),
        source_id: SourceId::new(source_id).unwrap(),
        logical_id: logical_id.map(str::to_string),
        state,
        reason: reason.map(str::to_string),
        valid_from,
        valid_until,
        properties: None,
    }
}

pub(crate) fn node(id: &str, body: &str) -> PreparedWrite {
    node_with("document", Some(id), body, "fixture:source", InitialState::Active, None, None, None)
}

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub(crate) fn edge_with(
    kind: &str,
    from: &str,
    to: &str,
    source_id: &str,
    logical_id: Option<&str>,
    body: Option<String>,
    t_valid: Option<i64>,
    t_invalid: Option<i64>,
    confidence: Option<f64>,
    extractor_model_id: Option<String>,
    temporal_fallback: Option<bool>,
) -> PreparedWrite {
    PreparedWrite::Edge {
        kind: kind.into(),
        from: from.into(),
        to: to.into(),
        source_id: SourceId::new(source_id).unwrap(),
        logical_id: logical_id.map(str::to_string),
        body,
        t_valid,
        t_invalid,
        confidence,
        extractor_model_id,
        temporal_fallback,
        properties: None,
    }
}

#[allow(dead_code)]
pub(crate) fn edge(
    kind: &str,
    from: &str,
    to: &str,
    source_id: &str,
    logical_id: Option<&str>,
    body: Option<String>,
) -> PreparedWrite {
    edge_with(kind, from, to, source_id, logical_id, body, None, None, None, None, None)
}

#[allow(dead_code)]
pub(crate) fn provenanced_node(
    logical_id: Option<&str>,
    body: &str,
    source_id: &str,
    valid_until: Option<i64>,
    provenance: WriteProvenanceV1,
) -> PreparedWrite {
    PreparedWrite::ProvenancedNode(fathomdb_engine::ProvenancedNodeV1 {
        kind: "document".into(),
        body: body.into(),
        source_id: SourceId::new(source_id).unwrap(),
        logical_id: logical_id.map(str::to_string),
        state: InitialState::Active,
        reason: None,
        valid_from: None,
        valid_until,
        properties: None,
        provenance,
    })
}

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub(crate) fn provenanced_edge(
    kind: &str,
    from: &str,
    to: &str,
    source_id: &str,
    logical_id: Option<&str>,
    body: Option<String>,
    confidence: Option<f64>,
    extractor_model_id: Option<String>,
    temporal_fallback: Option<bool>,
    provenance: WriteProvenanceV1,
) -> PreparedWrite {
    PreparedWrite::ProvenancedEdge(fathomdb_engine::ProvenancedEdgeV1 {
        kind: kind.into(),
        from: from.into(),
        to: to.into(),
        source_id: SourceId::new(source_id).unwrap(),
        logical_id: logical_id.map(str::to_string),
        body,
        t_valid: None,
        t_invalid: None,
        confidence,
        extractor_model_id,
        temporal_fallback,
        properties: None,
        provenance,
    })
}

#[allow(dead_code)]
pub(crate) fn projection_vector(embedder: Option<String>) -> ProjectionVector {
    ProjectionVector { embedder, dense_readiness: None, kinds: None }
}

#[allow(dead_code)]
pub(crate) fn projection_spec(
    name: &str,
    roles: &[ProjectionRole],
    fts: Option<ProjectionFts>,
    vector: Option<ProjectionVector>,
    source: Option<Vec<String>>,
) -> ProjectionSpec {
    ProjectionSpec {
        name: name.into(),
        roles: roles.iter().copied().collect(),
        fts,
        vector,
        source,
        entity_class: PropertyEntityClass::Node,
    }
}
pub(crate) fn database(dir: &Path) -> PathBuf {
    configure_runtime(RuntimeSqliteMode::Diagnostics).unwrap();
    let path = dir.join("fixture.sqlite");
    let opened =
        Engine::open_with_choice_and_config(&path, EmbedderChoice::None, EngineConfig::default())
            .unwrap();
    opened.engine.write(&[node("alpha", "original text"), node("beta", "original text")]).unwrap();
    opened.engine.close().unwrap();
    drop(opened);
    path
}

pub(crate) fn add_related(path: &Path) {
    use fathomdb_engine::{
        ArtifactRevisionId, CanonicalHash, SourceLocator, SourceRevisionId, SourceVersionId,
    };
    use sha2::{Digest, Sha256};
    let source = r#"{"title":"source-title","text":"source body"}"#;
    let digest: String =
        Sha256::digest(source.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let make = |id: &str, body: &str, provenance| {
        provenanced_node(Some(id), body, "fixture:canonical", None, provenance)
    };
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    opened
        .engine
        .configure_projections(
            &[projection_spec("title", &[ProjectionRole::Filterable], None, None, None)],
            &[],
        )
        .unwrap();
    opened
        .engine
        .write(&[
            make(
                "source",
                source,
                WriteProvenanceV1::canonical(
                    ArtifactRevisionId::new("source-r1").unwrap(),
                    SourceVersionId::new("source-v1").unwrap(),
                ),
            ),
            make(
                "derived",
                r#"{"title":"derived-title","text":"derived body"}"#,
                WriteProvenanceV1::derived(
                    ArtifactRevisionId::new("derived-r1").unwrap(),
                    SourceVersionId::new("source-v1").unwrap(),
                    SourceRevisionId::new("source-r1").unwrap(),
                    SourceLocator::whole_body(),
                    CanonicalHash::sha256(digest).unwrap(),
                ),
            ),
        ])
        .unwrap();
    opened.engine.close().unwrap();
}

pub(crate) fn add_erasure_cases(path: &Path) {
    add_related(path);
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    opened
        .engine
        .write(&[
            node("alpha", "new retained revision"),
            node_with(
                "document",
                Some("pending"),
                "pending retained body",
                "fixture:pending",
                InitialState::Pending,
                Some("fixture state"),
                None,
                None,
            ),
        ])
        .unwrap();
    opened
        .engine
        .register_source_dependency(
            fathomdb_engine::SourceDependencyRegistrationV1::new(
                "fixture-dependency",
                "source-r1",
                "derived-r1",
            )
            .unwrap(),
        )
        .unwrap();
    opened.engine.transition("source", fathomdb_engine::LifecycleState::Deleted, None).unwrap();
    let sink = path.parent().unwrap().join("unavailable-telemetry.jsonl");
    opened.engine.enable_telemetry(sink.to_str().unwrap()).unwrap();
    std::fs::remove_file(&sink).unwrap();
    std::fs::create_dir(&sink).unwrap();
    let result = opened.engine.purge("source");
    assert!(
        matches!(result,Err(fathomdb_engine::EngineError::ErasureIncomplete{ref stage,..}) if stage=="telemetry_redaction")
    );
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_scale(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    opened
        .engine
        .write(&[PreparedWrite::AdminSchema {
            name: "scale-events".into(),
            kind: "append_only_log".into(),
            schema_json: r#"{"type":"object"}"#.into(),
            retention_json: "{}".into(),
        }])
        .unwrap();
    for batch in 0..100 {
        let writes = (batch * 1000..(batch + 1) * 1000)
            .map(|n| {
                node(
                    &format!("scale-{n}"),
                    &format!(r#"{{"sequence":{n},"title":"scale title","optional":null}}"#),
                )
            })
            .collect::<Vec<_>>();
        opened.engine.write(&writes).unwrap();
        if batch % 10 == 9 {
            eprintln!("scale canonical rows: {}", (batch + 1) * 1000);
        }
    }
    for batch in 0..100 {
        let writes = (batch * 1000..(batch + 1) * 1000)
            .map(|n| PreparedWrite::OpStore {
                collection: "scale-events".into(),
                record_key: format!("repeated-{}", n % 3),
                schema_id: None,
                body: format!(r#"{{"sequence":{n}}}"#),
            })
            .collect::<Vec<_>>();
        opened.engine.write(&writes).unwrap();
        if batch % 10 == 9 {
            eprintln!("scale retained mutations: {}", (batch + 1) * 1000);
        }
    }
    for batch in 0..10 {
        let writes = (batch * 1000..(batch + 1) * 1000)
            .map(|n| {
                edge(
                    "scale-incident",
                    "alpha",
                    &format!("scale-{n}"),
                    "fixture:scale",
                    Some(&format!("scale-edge-{n}")),
                    Some("incident edge".into()),
                )
            })
            .collect::<Vec<_>>();
        opened.engine.write(&writes).unwrap();
    }
    let body =
        serde_json::json!({"large":"é🦀".repeat(1_800_000),"integer":9007199254740993123_u64})
            .to_string();
    assert!(body.len() >= 10 * 1024 * 1024);
    opened.engine.write(&[node("scale-large", &body)]).unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_nullable(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let writes = [("null-edge", None), ("empty-edge", Some(String::new()))]
        .map(|(id, body)| edge("nullable", "alpha", "beta", "fixture:nullable", Some(id), body));
    opened.engine.write(&writes).unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_metadata(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let reason = "retained reason é🦀".repeat(20000);
    opened
        .engine
        .write(&[
            node_with(
                "document",
                Some("metadata"),
                "metadata fixture body",
                "fixture:metadata",
                InitialState::Pending,
                Some(&reason),
                Some(1),
                None,
            ),
            edge_with(
                "precision",
                "alpha",
                "beta",
                "fixture:metadata",
                Some("metadata-edge"),
                None,
                None,
                None,
                Some(0.12345678901234566),
                Some(String::new()),
                Some(true),
            ),
        ])
        .unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_catalog_cap_cases(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    opened
        .engine
        .configure_projections(
            &[projection_spec("title", &[ProjectionRole::Searchable], None, None, None)],
            &[],
        )
        .unwrap();
    let mut schemas = (0..200)
        .map(|n| PreparedWrite::AdminSchema {
            name: format!("catalog-state-{n:03}"),
            kind: "latest_state".into(),
            schema_json: r#"{"type":"object"}"#.into(),
            retention_json: "{}".into(),
        })
        .collect::<Vec<_>>();
    for (name, kind) in [
        (format!("0000-{}", "🦀".repeat(5000)), "latest_state"),
        ("zz-current".into(), "latest_state"),
        ("zz-events".into(), "append_only_log"),
    ] {
        schemas.push(PreparedWrite::AdminSchema {
            name,
            kind: kind.into(),
            schema_json: r#"{"type":"object"}"#.into(),
            retention_json: "{}".into(),
        });
    }
    opened.engine.write(&schemas).unwrap();
    for collection in ["zz-current", "zz-events"] {
        for n in [1, 2] {
            opened
                .engine
                .write(&[PreparedWrite::OpStore {
                    collection: collection.into(),
                    record_key: "shared-key".into(),
                    schema_id: None,
                    body: format!("{{\"n\":{n}}}"),
                }])
                .unwrap();
        }
    }
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_many_related(path: &Path) {
    use fathomdb_engine::{
        ArtifactRevisionId, CanonicalHash, SourceLocator, SourceRevisionId, SourceVersionId,
    };
    use sha2::{Digest, Sha256};
    add_related(path);
    let digest: String =
        Sha256::digest(r#"{"title":"source-title","text":"source body"}"#.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    opened
        .engine
        .write(&[provenanced_node(
            Some("derived"),
            r#"{"title":"new-derived-title","text":"second derived body"}"#,
            "fixture:canonical",
            None,
            WriteProvenanceV1::derived(
                ArtifactRevisionId::new("derived-r2").unwrap(),
                SourceVersionId::new("source-v1").unwrap(),
                SourceRevisionId::new("source-r1").unwrap(),
                SourceLocator::whole_body(),
                CanonicalHash::sha256(digest).unwrap(),
            ),
        )])
        .unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_chunked(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let body = format!("{}{}{}", "A".repeat(65536), "B".repeat(65536), "C".repeat(1200));
    opened.engine.write(&[node("chunked", &body)]).unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_lexical(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    opened
        .engine
        .configure_projections(
            &[projection_spec(
                "biography",
                &[ProjectionRole::Searchable, ProjectionRole::Filterable],
                Some(ProjectionFts { tokenizer: Some("unicode61".into()) }),
                None,
                Some(vec!["profile".into(), "biography".into()]),
            )],
            &[],
        )
        .unwrap();
    for (id, text, biography) in [
        (
            "lexical-a",
            "Café runners <img src=https://evil.invalid/x onerror=alert(1)>",
            "orchid orchid",
        ),
        ("lexical-b", "runner blue", "orchid"),
        ("lexical-twin", "runner blue", "orchid"),
        ("lexical-c", "stone", "stone"),
        ("lexical-d", "pebble", "pebble"),
    ] {
        opened
            .engine
            .write(&[node(
                id,
                &serde_json::json!({"text":text,"profile":{"biography":biography},"status":"open"})
                    .to_string(),
            )])
            .unwrap();
    }
    opened
        .engine
        .write(&[edge(
            "knows",
            "lexical-a",
            "lexical-b",
            "fixture:lexical-edge",
            Some("lexical-edge"),
            Some("café runner edge".into()),
        )])
        .unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_lexical_envelope(path: &Path) -> serde_json::Value {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let names = (0..8).map(|n| format!("{}-{n}", "a".repeat(240))).collect::<Vec<_>>();
    let value = "v".repeat(4096);
    opened
        .engine
        .configure_projections(
            &names
                .iter()
                .map(|name| projection_spec(name, &[ProjectionRole::Filterable], None, None, None))
                .collect::<Vec<_>>(),
            &[],
        )
        .unwrap();
    let prefix = "i".repeat(4080);
    let source_id = "s".repeat(4096);
    let reason = "🦀".repeat(4096);
    let mut writes = vec![];
    for n in 0..100 {
        let mut body = serde_json::Map::new();
        for name in &names {
            body.insert(name.clone(), serde_json::json!(value));
        }
        body.insert("text".into(), serde_json::json!("needle"));
        body.insert("number".into(), serde_json::json!(n));
        let logical_id = format!("{prefix}-{n}");
        writes.push(node_with(
            "document",
            Some(&logical_id),
            &serde_json::Value::Object(body).to_string(),
            &source_id,
            InitialState::Active,
            Some(&reason),
            None,
            None,
        ));
    }
    opened.engine.write(&writes).unwrap();
    opened.engine.close().unwrap();
    serde_json::json!({"op":"lexical","route":"body","query":"needle","filter":{"attributes":names.iter().map(|name|(name.clone(),value.clone())).collect::<Vec<_>>()},"view":{},"limit":100})
}

#[allow(dead_code)]
pub(crate) fn add_lexical_native(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let text = (0..800).map(|n| format!("q{n}")).collect::<Vec<_>>().join(" ");
    for batch in 0..35 {
        let writes = (batch * 100..(batch + 1) * 100)
            .map(|n| node(&format!("native-lexical-{n}"), &format!("{text} row{n}")))
            .collect::<Vec<_>>();
        opened.engine.write(&writes).unwrap();
    }
    opened.engine.close().unwrap();
}

/// Forensic fixture-only helper: deletes temporary endpoint node rows after
/// strict `Engine::write` + `Engine::close` so Inspector's unresolved-endpoint
/// tests can simulate a pre-0.8.31 / partially damaged store while keeping
/// `Engine::write` strictly validated.
#[allow(dead_code)]
fn remove_forensic_dangling_node_rows(path: &Path, logical_ids: &[&str]) {
    let mut conn = rusqlite::Connection::open(path).expect("open forensic fixture sqlite");
    let tx = conn.transaction().expect("begin forensic cleanup tx");
    let mut cursors: Vec<i64> = Vec::new();
    {
        let mut stmt = tx
            .prepare("SELECT write_cursor FROM canonical_nodes WHERE logical_id = ?1")
            .expect("prepare cursor lookup");
        for logical_id in logical_ids {
            let rows =
                stmt.query_map([*logical_id], |row| row.get::<_, i64>(0)).expect("query cursors");
            for cursor in rows {
                cursors.push(cursor.expect("read cursor"));
            }
        }
    }
    for cursor in cursors {
        tx.execute("DELETE FROM search_index WHERE write_cursor = ?1", [cursor])
            .expect("delete forensic search_index row");
        tx.execute(
            "DELETE FROM _fathomdb_artifact_revisions WHERE artifact_class = 'node' AND write_cursor = ?1",
            [cursor],
        )
        .expect("delete forensic artifact revision row");
        tx.execute("DELETE FROM _fathomdb_projection_terminal WHERE write_cursor = ?1", [cursor])
            .expect("delete forensic projection terminal row");
        tx.execute("DELETE FROM canonical_nodes WHERE write_cursor = ?1", [cursor])
            .expect("delete forensic canonical_nodes row");
    }
    tx.commit().expect("commit forensic cleanup tx");
}

#[allow(dead_code)]
pub(crate) fn add_graph(path: &Path) {
    use fathomdb_engine::{
        ArtifactRevisionId, CanonicalHash, SourceDependencyRegistrationV1, SourceLocator,
        SourceRevisionId, SourceVersionId,
    };
    use sha2::{Digest, Sha256};
    add_many_related(path);
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    opened
        .engine
        .register_source_dependency(
            SourceDependencyRegistrationV1::new("graph-dependency", "source-r1", "derived-r1")
                .unwrap(),
        )
        .unwrap();
    let source = r#"{"title":"source-title","text":"source body"}"#;
    let digest: String =
        Sha256::digest(source.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    opened
        .engine
        .write(&[provenanced_node(
            Some("alpha"),
            "native graph alpha target",
            "fixture:canonical",
            None,
            WriteProvenanceV1::derived(
                ArtifactRevisionId::new("alpha-r1").unwrap(),
                SourceVersionId::new("source-v1").unwrap(),
                SourceRevisionId::new("source-r1").unwrap(),
                SourceLocator::whole_body(),
                CanonicalHash::sha256(digest.clone()).unwrap(),
            ),
        )])
        .unwrap();
    let mut writes = vec![node("not-retained", "temporary forensic endpoint")];
    for (id, from, to, kind, body) in [
        (
            "parallel-a",
            "derived",
            "alpha",
            "supports",
            Some("full edge é🦀<img src=https://evil.invalid/x>".repeat(5000)),
        ),
        ("parallel-b", "derived", "alpha", "supports", None),
        ("self", "derived", "derived", "reflexive", Some(String::new())),
        ("cycle", "alpha", "derived", "returns", Some("cycle body".into())),
        ("missing", "derived", "not-retained", "supports", Some("missing endpoint body".into())),
    ] {
        writes.push(provenanced_edge(
            kind,
            from,
            to,
            "fixture:canonical",
            Some(id),
            body,
            Some(0.75),
            Some("extractor-v1".into()),
            Some(false),
            WriteProvenanceV1::derived(
                ArtifactRevisionId::new(format!("{id}-r1")).unwrap(),
                SourceVersionId::new("source-v1").unwrap(),
                SourceRevisionId::new("source-r1").unwrap(),
                SourceLocator::whole_body(),
                CanonicalHash::sha256(digest.clone()).unwrap(),
            ),
        ));
    }
    opened.engine.write(&writes).unwrap();
    opened.engine.close().unwrap();
    remove_forensic_dangling_node_rows(path, &["not-retained"]);
}

#[allow(dead_code)]
pub(crate) fn add_graph_visual(path: &Path) {
    add_graph(path);
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let writes = (0..10)
        .map(|i| {
            edge(
                "visual",
                "derived",
                if i < 2 { "derived" } else { "alpha" },
                "fixture:visual",
                Some(&format!("visual-{i}")),
                None,
            )
        })
        .collect::<Vec<_>>();
    opened.engine.write(&writes).unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_graph_missing_prefix(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let from = "p".repeat(5000);
    let to = format!("{}q", "p".repeat(5000));
    opened
        .engine
        .write(&[
            node(&from, "temporary forensic prefix from"),
            node(&to, "temporary forensic prefix to"),
            edge("missing-prefix", &from, &to, "fixture:missing-prefix", Some("prefix-edge"), None),
        ])
        .unwrap();
    opened.engine.close().unwrap();
    remove_forensic_dangling_node_rows(path, &[&from, &to]);
}

#[allow(dead_code)]
pub(crate) fn add_graph_highdegree(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let missing_ids: Vec<String> = (0..160).map(|i| format!("missing-{i}")).collect();
    let mut writes: Vec<PreparedWrite> =
        missing_ids.iter().map(|id| node(id, "temporary forensic endpoint")).collect();
    writes.extend((0..160).map(|i| {
        edge(
            "bounded-incident",
            "alpha",
            &missing_ids[i],
            "fixture:highdegree",
            Some(&format!("incident-{i}")),
            None,
        )
    }));
    opened.engine.write(&writes).unwrap();
    opened.engine.close().unwrap();
    let missing_refs: Vec<&str> = missing_ids.iter().map(String::as_str).collect();
    remove_forensic_dangling_node_rows(path, &missing_refs);
}

#[allow(dead_code)]
pub(crate) fn comparison_policy(dir: &Path) -> PathBuf {
    use fathomdb_engine::{
        EngineConfig, PhysicalErasurePolicy, PhysicalErasureSelector, QueueResult,
    };
    use std::sync::Arc;
    let path = dir.join("comparison-policy.sqlite");
    let opened = Engine::open_with_choice_and_config(
        &path,
        EmbedderChoice::None,
        EngineConfig {
            physical_erasure_policy: Some(PhysicalErasurePolicy::ExplicitMaintenance),
            ..Default::default()
        },
    )
    .unwrap();
    opened
        .engine
        .write(&[node("alpha", "old comparison needle"), node("beta", "safe unrelated body")])
        .unwrap();
    let mut alpha_props = fathomdb_engine::PropertyMap::new();
    alpha_props.insert(
        "secret_prop".into(),
        fathomdb_engine::PropertyValue::String("ERASED_SECRET_PROP_VALUE".into()),
    );
    alpha_props.insert(
        "title".into(),
        fathomdb_engine::PropertyValue::String("ERASED_SECRET_TITLE".into()),
    );
    opened
        .engine
        .write(&[
            PreparedWrite::Node {
                kind: "document".into(),
                body: "current comparison needle".into(),
                source_id: SourceId::new("fixture:source").unwrap(),
                logical_id: Some("alpha".into()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: Some(alpha_props),
            },
            node_with(
                "document",
                Some("pending"),
                "pending retained body",
                "fixture:source",
                InitialState::Pending,
                Some("fixture state"),
                None,
                None,
            ),
            PreparedWrite::AdminSchema {
                name: "state".into(),
                kind: "latest_state".into(),
                schema_json: r#"{"type":"object"}"#.into(),
                retention_json: "{}".into(),
            },
        ])
        .unwrap();
    opened
        .engine
        .write(&[PreparedWrite::OpStore {
            collection: "state".into(),
            record_key: "9007199254740993-é🦀".into(),
            schema_id: None,
            body: r#"{"payload":"ordinary exact operational value"}"#.into(),
        }])
        .unwrap();
    opened.engine.drain(25000).unwrap();
    let engine = Arc::new(opened.engine);
    let mut maintenance = engine.begin_erasure_maintenance(1000).unwrap();
    assert!(matches!(
        maintenance
            .queue_physical_erasure(
                PhysicalErasureSelector::SourceAllAtCut { source_id: "fixture:source".into() },
                "60606060606060606060606060606060"
            )
            .unwrap(),
        QueueResult::Accepted { .. }
    ));
    maintenance.close().unwrap();
    drop(maintenance);
    engine.close().unwrap();
    path
}

#[allow(dead_code)]
pub(crate) fn add_comparison_expiry(path: &Path) {
    use fathomdb_engine::{
        ArtifactRevisionId, CanonicalHash, SourceLocator, SourceRevisionId, SourceVersionId,
    };
    use sha2::{Digest, Sha256};
    add_graph(path);
    let source = r#"{"title":"source-title","text":"source body"}"#;
    let digest: String =
        Sha256::digest(source.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let end = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
        as i64
        + 8;
    opened
        .engine
        .write(&[provenanced_node(
            Some("alpha"),
            "alpha expires after unpin",
            "fixture:canonical",
            Some(end),
            WriteProvenanceV1::derived(
                ArtifactRevisionId::new("alpha-expiring-r1").unwrap(),
                SourceVersionId::new("source-v1").unwrap(),
                SourceRevisionId::new("source-r1").unwrap(),
                SourceLocator::whole_body(),
                CanonicalHash::sha256(digest).unwrap(),
            ),
        )])
        .unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_ux_hub(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let mut writes = vec![
        node("ux-seed", r#"{"title":"Seed note","body":"linked project"}"#),
        node("ux-hub", r#"{"title":"Compliance project","body":"many linked notes"}"#),
    ];
    for n in 0..210 {
        writes.push(node(&format!("ux-leaf-{n}"), "ordinary linked note"));
    }
    let ux_edge = |id: String, from: String, to: String| {
        edge(
            "mentions_project",
            &from,
            &to,
            "fixture:ux",
            Some(&id),
            Some("recorded project mention".into()),
        )
    };
    writes.push(ux_edge("ux-first".into(), "ux-seed".into(), "ux-hub".into()));
    for n in 0..210 {
        writes.push(ux_edge(format!("ux-edge-{n}"), "ux-hub".into(), format!("ux-leaf-{n}")));
    }
    opened.engine.write(&writes).unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_properties(path: &Path) {
    use fathomdb_engine::{PropertyMap, PropertyValue};
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    let mut edge_proj =
        projection_spec("weight_tag", &[ProjectionRole::Filterable], None, None, None);
    edge_proj.entity_class = PropertyEntityClass::Edge;
    opened
        .engine
        .configure_projections(
            &[
                projection_spec(
                    "topic",
                    &[ProjectionRole::Filterable, ProjectionRole::Searchable],
                    Some(ProjectionFts { tokenizer: Some("unicode61".into()) }),
                    None,
                    None,
                ),
                edge_proj,
            ],
            &[],
        )
        .unwrap();

    let mut node_props = PropertyMap::new();
    node_props.insert("topic".into(), PropertyValue::String("botany".into()));
    node_props.insert("big_i64".into(), PropertyValue::Int(9007199254740993));
    node_props.insert("empty_str".into(), PropertyValue::String(String::new()));
    node_props.insert("verified".into(), PropertyValue::Bool(true));
    node_props
        .insert("xss_img".into(), PropertyValue::String("<img src=x onerror=alert(1)>".into()));
    node_props
        .insert("script".into(), PropertyValue::String("<script>window.__xss=1</script>".into()));
    node_props
        .insert("\"><svg onload=alert(1)>".into(), PropertyValue::String("hostile-key-val".into()));

    let mut edge_props = PropertyMap::new();
    edge_props.insert("weight_tag".into(), PropertyValue::String("heavy".into()));
    edge_props.insert("edge_big".into(), PropertyValue::Int(9007199254740993));
    edge_props.insert("xss_svg".into(), PropertyValue::String("\"><svg onload=alert(1)>".into()));

    opened
        .engine
        .write(&[
            PreparedWrite::Node {
                kind: "document".into(),
                body: "plain text body without json".into(),
                source_id: SourceId::new("fixture:props").unwrap(),
                logical_id: Some("prop-node".into()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: Some(node_props),
            },
            PreparedWrite::Node {
                kind: "document".into(),
                body: "plain text body with null properties".into(),
                source_id: SourceId::new("fixture:props").unwrap(),
                logical_id: Some("null-props".into()),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            },
            PreparedWrite::Edge {
                kind: "relates".into(),
                from: "prop-node".into(),
                to: "alpha".into(),
                source_id: SourceId::new("fixture:props").unwrap(),
                logical_id: Some("prop-edge".into()),
                body: Some("plain edge text body".into()),
                t_valid: None,
                t_invalid: None,
                confidence: Some(0.95),
                extractor_model_id: None,
                temporal_fallback: None,
                properties: Some(edge_props),
            },
        ])
        .unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_properties_raw(path: &Path) {
    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    opened
        .engine
        .write(&[
            node("prop-raw-node", "plain text body without json"),
            edge(
                "relates",
                "prop-raw-node",
                "alpha",
                "fixture:props-raw",
                Some("prop-raw-edge"),
                Some("plain edge text body".into()),
            ),
        ])
        .unwrap();
    opened.engine.close().unwrap();
    drop(opened);

    let node_raw = r#"{"huge":9007199254740993123456789,"nested":{"nil":null,"empty":"","img":"<img src=x onerror=alert(1)>"},"script":"<script>window.__xss=1</script>","\"><svg onload=alert(1)>":"hostile-key-val"}"#;
    let edge_raw = r#"{"edge_huge":9007199254740993123456789,"xss":"\"><svg onload=alert(1)>"}"#;
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute(
        "UPDATE canonical_nodes SET properties=?1 WHERE logical_id='prop-raw-node'",
        [node_raw],
    )
    .unwrap();
    c.execute(
        "UPDATE canonical_edges SET properties=?1 WHERE logical_id='prop-raw-edge'",
        [edge_raw],
    )
    .unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_graph_history(path: &Path) {
    use fathomdb_engine::{
        ArtifactRevisionId, CanonicalHash, PropertyMap, PropertyValue, SourceLocator,
        SourceRevisionId, SourceVersionId,
    };
    use sha2::{Digest, Sha256};

    let src_body = "historical graph source body";
    let digest: String =
        Sha256::digest(src_body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let derived = |rev: &str| {
        WriteProvenanceV1::derived(
            ArtifactRevisionId::new(rev).unwrap(),
            SourceVersionId::new("hist-v1").unwrap(),
            SourceRevisionId::new("hist-src-r1").unwrap(),
            SourceLocator::whole_body(),
            CanonicalHash::sha256(digest.clone()).unwrap(),
        )
    };
    let mk_node = |id: &str, rev: &str, body: &str, stage: &str, xss: Option<&str>| {
        let mut props = PropertyMap::new();
        props.insert("stage".into(), PropertyValue::String(stage.into()));
        props.insert("big_i64".into(), PropertyValue::Int(9_007_199_254_740_993));
        if let Some(payload) = xss {
            props.insert("xss".into(), PropertyValue::String(payload.into()));
        }
        PreparedWrite::ProvenancedNode(fathomdb_engine::ProvenancedNodeV1 {
            kind: "document".into(),
            body: body.into(),
            source_id: SourceId::new("fixture:hist").unwrap(),
            logical_id: Some(id.into()),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: Some(props),
            provenance: derived(rev),
        })
    };
    let mk_edge = |id: &str, rev: &str, from: &str, to: &str, ver: &str| {
        let mut props = PropertyMap::new();
        props.insert("ver".into(), PropertyValue::String(ver.into()));
        props.insert("edge_big_i64".into(), PropertyValue::Int(9_007_199_254_740_993));
        props.insert("edge_xss".into(), PropertyValue::String("\"><svg onload=alert(1)>".into()));
        PreparedWrite::ProvenancedEdge(fathomdb_engine::ProvenancedEdgeV1 {
            kind: "links".into(),
            from: from.into(),
            to: to.into(),
            source_id: SourceId::new("fixture:hist").unwrap(),
            logical_id: Some(id.into()),
            body: Some(format!("edge {ver}")),
            t_valid: None,
            t_invalid: None,
            confidence: Some(0.9),
            extractor_model_id: Some("extractor-v1".into()),
            temporal_fallback: Some(false),
            properties: Some(props),
            provenance: derived(rev),
        })
    };

    let opened = Engine::open_with_choice(path, EmbedderChoice::None).unwrap();
    opened
        .engine
        .write(&[
            provenanced_node(
                Some("hist-src"),
                src_body,
                "fixture:hist",
                None,
                WriteProvenanceV1::canonical(
                    ArtifactRevisionId::new("hist-src-r1").unwrap(),
                    SourceVersionId::new("hist-v1").unwrap(),
                ),
            ),
            mk_node("hist-root", "hist-root-r1", "root v1", "v1", None),
            mk_node(
                "hist-early",
                "hist-early-r1",
                "early v1",
                "early",
                Some("<img src=x onerror=alert(1)>"),
            ),
            mk_edge("e-early", "e-early-r1", "hist-root", "hist-early", "e1"),
        ])
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(15));
    opened
        .engine
        .write(&[
            mk_node("hist-root", "hist-root-r2", "root v2", "v2", None),
            mk_node("hist-late", "hist-late-r2", "late v2", "late", None),
            mk_edge("e-late", "e-late-r2", "hist-root", "hist-late", "e2"),
        ])
        .unwrap();
    opened.engine.close().unwrap();
}

#[allow(dead_code)]
pub(crate) fn add_scoped(path: &Path) {
    use fathomdb_engine::{
        ArtifactRevisionId, CanonicalHash, LifecycleState, ScopePolicy,
        SourceDependencyRegistrationV1, SourceLocator, SourceRevisionId, SourceVersionId,
    };
    use sha2::{Digest, Sha256};

    let open_scoped = |policy: ScopePolicy| {
        Engine::open_with_choice_and_config(
            path,
            EmbedderChoice::None,
            EngineConfig { scope_policy: policy, ..EngineConfig::default() },
        )
        .unwrap()
    };

    // 1. Default ("") scope: declarations, shared-key op-store rows, and default shared-node.
    {
        let opened = open_scoped(ScopePolicy::Unscoped);
        opened
            .engine
            .configure_projections(
                &[projection_spec(
                    "summary",
                    &[ProjectionRole::Filterable, ProjectionRole::Searchable],
                    Some(ProjectionFts::default()),
                    None,
                    None,
                )],
                &[],
            )
            .unwrap();
        opened
            .engine
            .write(&[
                PreparedWrite::AdminSchema {
                    name: "scoped-state".into(),
                    kind: "latest_state".into(),
                    schema_json: r#"{"type":"object"}"#.into(),
                    retention_json: "{}".into(),
                },
                PreparedWrite::AdminSchema {
                    name: "scoped-log".into(),
                    kind: "append_only_log".into(),
                    schema_json: r#"{"type":"object"}"#.into(),
                    retention_json: "{}".into(),
                },
                node(
                    "shared-node",
                    r#"{"title":"Default Shared Title","summary":"shared orchid default-only-token"}"#,
                ),
            ])
            .unwrap();
        opened
            .engine
            .write(&[
                PreparedWrite::OpStore {
                    collection: "scoped-state".into(),
                    record_key: "shared-key".into(),
                    schema_id: None,
                    body: r#"{"owner":"default"}"#.into(),
                },
                PreparedWrite::OpStore {
                    collection: "scoped-log".into(),
                    record_key: "shared-key".into(),
                    schema_id: None,
                    body: r#"{"owner":"default"}"#.into(),
                },
            ])
            .unwrap();
        opened.engine.drain(15_000).unwrap();
        opened.engine.close().unwrap();
    }

    // 2. Scopes "alpha" and "beta" with colliding logical_id, revision_id, and record_key.
    for (scope_name, title_prefix, unique_token) in
        [("alpha", "Alpha", "alpha-only-token"), ("beta", "Beta", "beta-only-token")]
    {
        let src_body = format!(
            r#"{{"title":"{title_prefix} Source","summary":"{scope_name} source orchid {unique_token}"}}"#
        );
        let digest: String =
            Sha256::digest(src_body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        let derived_prov = |rev: &str| {
            WriteProvenanceV1::derived(
                ArtifactRevisionId::new(rev).unwrap(),
                SourceVersionId::new("shared-v1").unwrap(),
                SourceRevisionId::new("shared-src-r1").unwrap(),
                SourceLocator::whole_body(),
                CanonicalHash::sha256(digest.clone()).unwrap(),
            )
        };
        let opened = open_scoped(ScopePolicy::single(scope_name));
        opened
            .engine
            .write(&[
                provenanced_node(
                    Some("shared-source"),
                    &src_body,
                    "fixture:scoped",
                    None,
                    WriteProvenanceV1::canonical(
                        ArtifactRevisionId::new("shared-src-r1").unwrap(),
                        SourceVersionId::new("shared-v1").unwrap(),
                    ),
                ),
                provenanced_node(
                    Some("shared-derived"),
                    &format!(
                        r#"{{"title":"{title_prefix} Derived","summary":"{scope_name} derived orchid {unique_token}"}}"#
                    ),
                    "fixture:scoped",
                    None,
                    derived_prov("shared-der-r1"),
                ),
                provenanced_node(
                    Some("shared-node"),
                    &format!(
                        r#"{{"title":"{title_prefix} Shared Title","summary":"shared orchid {unique_token}"}}"#
                    ),
                    "fixture:scoped",
                    None,
                    derived_prov("shared-node-r1"),
                ),
                provenanced_node(
                    Some("shared-peer"),
                    &format!(
                        r#"{{"title":"{title_prefix} Peer","summary":"{scope_name} peer orchid {unique_token}"}}"#
                    ),
                    "fixture:scoped",
                    None,
                    derived_prov("shared-peer-r1"),
                ),
                provenanced_edge(
                    "relates",
                    "shared-node",
                    "shared-peer",
                    "fixture:scoped",
                    Some("shared-edge"),
                    None,
                    Some(0.95),
                    None,
                    None,
                    derived_prov("shared-edge-r1"),
                ),
                PreparedWrite::OpStore {
                    collection: "scoped-state".into(),
                    record_key: "shared-key".into(),
                    schema_id: None,
                    body: format!(r#"{{"owner":"{scope_name}"}}"#),
                },
                PreparedWrite::OpStore {
                    collection: "scoped-log".into(),
                    record_key: "shared-key".into(),
                    schema_id: None,
                    body: format!(r#"{{"owner":"{scope_name}"}}"#),
                },
            ])
            .unwrap();
        opened
            .engine
            .register_source_dependency(
                SourceDependencyRegistrationV1::new("shared-dep", "shared-src-r1", "shared-der-r1")
                    .unwrap(),
            )
            .unwrap();
        opened.engine.drain(15_000).unwrap();
        opened.engine.close().unwrap();
    }

    // 3. Scope "hidden-inactive": ONLY inactive (pending + soft-deleted) rows for D-01 proof.
    {
        let opened = open_scoped(ScopePolicy::single("hidden-inactive"));
        opened
            .engine
            .write(&[
                node_with(
                    "document",
                    Some("secret-pending"),
                    r#"{"title":"Hidden Pending","summary":"hidden-inactive-token"}"#,
                    "fixture:hidden",
                    InitialState::Pending,
                    Some("pending-only"),
                    None,
                    None,
                ),
                node_with(
                    "document",
                    Some("secret-deleted"),
                    r#"{"title":"Hidden Deleted","summary":"hidden-inactive-token"}"#,
                    "fixture:hidden",
                    InitialState::Active,
                    None,
                    None,
                    None,
                ),
            ])
            .unwrap();
        opened.engine.transition("secret-deleted", LifecycleState::Deleted, None).unwrap();
        opened.engine.drain(15_000).unwrap();
        opened.engine.close().unwrap();
    }
}
