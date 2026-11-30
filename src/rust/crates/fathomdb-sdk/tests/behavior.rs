//! Slice 132 AC27-132D — SDK behaviour on a real database.
//!
//! Expected values are the documented Python/TypeScript SDK behaviour
//! (`dev/interfaces/{python,typescript,rust-sdk}.md`), not engine internals.

use std::sync::{Arc, Mutex};

use fathomdb_sdk::{
    admin, graph, read, rerank, Engine, EngineConfig, EngineError, Error, ErrorKind,
    FrozenSearchOptions, InitialState, LifecycleState, ListOptions, NeighborsOptions, OpenOptions,
    Predicate, PreparedWrite, ProjectedTextSearchOptions, ReadContextV1, ReadView, RerankOptions,
    RerankPassage, SearchExpandOptions, SearchFilter, SearchOptions, SourceId, Subscriber,
    SubscriberEvent, TextSearchOptions, TraversalDirection,
};

fn open_engine() -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = Engine::open(dir.path().join("sdk.sqlite"), OpenOptions::default()).expect("open");
    (dir, engine)
}

fn node(logical_id: Option<&str>, kind: &str, body: &str, source: &str) -> PreparedWrite {
    PreparedWrite::Node {
        kind: kind.to_string(),
        body: body.to_string(),
        source_id: SourceId::new(source).expect("source id"),
        logical_id: logical_id.map(str::to_string),
        state: InitialState::Active,
        reason: None,
        valid_from: None,
        valid_until: None,
        properties: None,
    }
}

fn edge(from: &str, to: &str) -> PreparedWrite {
    PreparedWrite::Edge {
        kind: "links".to_string(),
        from: from.to_string(),
        to: to.to_string(),
        source_id: SourceId::new("src-edges").expect("source id"),
        logical_id: None,
        body: None,
        t_valid: None,
        t_invalid: None,
        confidence: None,
        extractor_model_id: None,
        temporal_fallback: None,
        properties: None,
    }
}

fn seed(engine: &Engine) {
    engine
        .write(&[
            node(Some("note:1"), "note", "alpha river crossing", "src-a"),
            node(Some("note:2"), "note", "beta mountain pass", "src-a"),
            node(Some("note:3"), "note", "gamma alpha delta", "src-b"),
            edge("note:1", "note:2"),
        ])
        .expect("seed write");
    engine.drain(10_000).expect("drain");
}

fn kind_of<T: std::fmt::Debug>(result: fathomdb_sdk::Result<T>) -> ErrorKind {
    result.expect_err("expected an error").kind()
}

#[test]
fn open_keeps_report_and_requested_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    let config = EngineConfig { slow_threshold_ms: Some(250), ..EngineConfig::default() };
    let engine = Engine::open(
        dir.path().join("sdk.sqlite"),
        OpenOptions {
            config: config.clone(),
            use_default_embedder: false,
            create_if_missing: true,
            ..OpenOptions::default()
        },
    )
    .expect("open");
    assert_eq!(engine.config(), &config);
    assert!(
        engine.open_report().schema_version_after >= engine.open_report().schema_version_before
    );
    engine.close().expect("close");
}

#[test]
fn invalid_engine_config_is_invalid_argument() {
    let dir = tempfile::tempdir().expect("tempdir");
    let config = EngineConfig { embedder_pool_size: Some(0), ..EngineConfig::default() };
    let result = Engine::open(
        dir.path().join("sdk.sqlite"),
        OpenOptions {
            config,
            use_default_embedder: false,
            create_if_missing: true,
            ..OpenOptions::default()
        },
    );
    assert_eq!(kind_of(result), ErrorKind::InvalidArgument);
}

#[cfg(not(feature = "default-embedder"))]
#[test]
fn default_embedder_without_feature_is_a_typed_open_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let result = Engine::open(
        dir.path().join("sdk.sqlite"),
        OpenOptions {
            config: EngineConfig::default(),
            use_default_embedder: true,
            create_if_missing: true,
            ..OpenOptions::default()
        },
    );
    assert_eq!(kind_of(result), ErrorKind::Embedder);
}

#[test]
fn close_is_idempotent_and_later_calls_report_closing() {
    let (_dir, engine) = open_engine();
    engine.close().expect("first close");
    engine.close().expect("second close");
    assert_eq!(kind_of(engine.write(&[node(None, "note", "late", "src-a")])), ErrorKind::Closing);

    struct Quiet;
    impl Subscriber for Quiet {
        fn on_event(&self, _event: &SubscriberEvent) {}
    }
    assert_eq!(kind_of(engine.attach_subscriber(Arc::new(Quiet))), ErrorKind::Closing);
}

#[test]
fn attached_subscriber_receives_events_until_replaced() {
    struct Counting(Arc<Mutex<usize>>);
    impl Subscriber for Counting {
        fn on_event(&self, _event: &SubscriberEvent) {
            *self.0.lock().unwrap() += 1;
        }
    }
    let (_dir, engine) = open_engine();
    let first = Arc::new(Mutex::new(0));
    engine.attach_subscriber(Arc::new(Counting(Arc::clone(&first)))).expect("attach");
    let second = Arc::new(Mutex::new(0));
    engine.attach_subscriber(Arc::new(Counting(Arc::clone(&second)))).expect("replace");
    let before = *first.lock().unwrap();
    seed(&engine);
    assert_eq!(*first.lock().unwrap(), before, "replaced subscriber must be detached");
    assert!(*second.lock().unwrap() > 0, "current subscriber receives events");
    engine.close().expect("close");
}

#[test]
fn read_namespace_round_trips_written_nodes() {
    let (_dir, engine) = open_engine();
    seed(&engine);

    let got = read::get(&engine, "note:1", None).expect("get").expect("present");
    assert_eq!((got.kind.as_str(), got.body.as_str()), ("note", "alpha river crossing"));
    assert!(read::get(&engine, "note:missing", None).expect("get").is_none());

    let many = read::get_many(
        &engine,
        &["note:2".to_string(), "note:missing".to_string()],
        Some(&ReadView::default()),
    )
    .expect("get_many");
    assert_eq!(many.len(), 2);
    assert_eq!(many[0].as_ref().map(|n| n.logical_id.as_str()), Some("note:2"));
    assert!(many[1].is_none());

    let listed = read::list(&engine, "note", ListOptions::default()).expect("list");
    assert_eq!(listed.len(), 3);
    let limited = read::list(&engine, "note", ListOptions { limit: 1, ..ListOptions::default() })
        .expect("list limit");
    assert_eq!(limited.len(), 1);

    let crossings = read::crossed_boundary_since(&engine, 0, None).expect("crossings");
    let _ = crossings;
    engine.close().expect("close");
}

#[test]
fn read_list_rejects_predicates_with_filter() {
    let (_dir, engine) = open_engine();
    let options = ListOptions {
        predicates: vec![Predicate::JsonPathEq {
            path: "$.x".to_string(),
            value: fathomdb_sdk::ScalarValue::Integer(1),
        }],
        filter: Some(fathomdb_sdk::Filter::default()),
        ..ListOptions::default()
    };
    assert_eq!(kind_of(read::list(&engine, "note", options)), ErrorKind::InvalidArgument);
    engine.close().expect("close");
}

#[test]
fn search_defaults_and_argument_validation() {
    let (_dir, engine) = open_engine();
    seed(&engine);

    let result = engine.search("alpha", SearchOptions::default()).expect("search");
    assert!(!result.results.is_empty());
    assert!(result.results.len() <= 10);

    for limit in [0, 101] {
        let mut options = SearchOptions::default();
        options.limit = limit;
        assert_eq!(kind_of(engine.search("alpha", options)), ErrorKind::InvalidArgument);
    }
    let mut options = SearchOptions::default();
    options.alpha = Some(f64::NAN);
    assert_eq!(kind_of(engine.search("alpha", options)), ErrorKind::InvalidArgument);

    let text = engine.search_text_only("alpha", TextSearchOptions::default()).expect("text");
    assert!(!text.results.is_empty());
    let mut options = TextSearchOptions::default();
    options.limit = 0;
    assert_eq!(kind_of(engine.search_text_only("alpha", options)), ErrorKind::InvalidArgument);
    engine.close().expect("close");
}

#[test]
fn search_accepts_the_unified_filter() {
    let (_dir, engine) = open_engine();
    seed(&engine);
    let filter = fathomdb_sdk::Filter::default();
    let mut options = SearchOptions::default();
    options.filter = Some(filter.into());
    assert!(!engine.search("alpha", options).expect("search").results.is_empty());
    engine.close().expect("close");
}

#[test]
fn projected_text_search_on_unknown_projection_is_an_engine_error() {
    let (_dir, engine) = open_engine();
    let result = engine.search_projected_text(
        "alpha",
        "no_such_projection",
        ProjectedTextSearchOptions::default(),
    );
    // The core refuses it; the SDK adds no check of its own here.
    assert!(matches!(result, Err(Error::Engine(_))), "{result:?}");
    engine.close().expect("close");
}

#[test]
fn frozen_search_uses_shared_defaults() {
    let (_dir, engine) = open_engine();
    seed(&engine);
    let context = engine
        .freeze_read_context(
            &ReadContextV1::new(ReadView::default(), SearchFilter::default()).expect("context"),
        )
        .expect("freeze");
    let frozen = engine
        .search_frozen("alpha", &context, FrozenSearchOptions::default())
        .expect("frozen search");
    let live = engine.search("alpha", SearchOptions::default()).expect("search");
    let ids =
        |r: &fathomdb_sdk::SearchResult| r.results.iter().map(|h| h.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&frozen), ids(&live));

    let mut options = FrozenSearchOptions::default();
    options.limit = 0;
    assert_eq!(
        kind_of(engine.search_frozen("alpha", &context, options)),
        ErrorKind::InvalidArgument
    );

    let expanded = engine
        .search_expand_frozen("alpha", &context, 1, SearchExpandOptions::default())
        .expect("expand frozen");
    assert!(!expanded.search_hits.is_empty());
    assert!(expanded.expanded.iter().any(|(node, _)| node.logical_id == "note:2"));
    engine.close().expect("close");
}

#[test]
fn graph_namespace_traverses_edges() {
    let (_dir, engine) = open_engine();
    seed(&engine);

    let both = graph::neighbors(&engine, "note:1", 1, NeighborsOptions::default()).expect("both");
    assert!(both.iter().any(|n| n.logical_id == "note:2"));
    let incoming = graph::neighbors(
        &engine,
        "note:1",
        1,
        NeighborsOptions { direction: TraversalDirection::Incoming, view: None },
    )
    .expect("incoming");
    assert!(incoming.iter().all(|n| n.logical_id != "note:2"));

    let expanded = graph::search_expand(&engine, "alpha", 1, None, SearchExpandOptions::default())
        .expect("expand");
    let _ = expanded;

    let mut filter = SearchFilter::default();
    filter.attributes.push(("topic".to_string(), "x".to_string()));
    assert_eq!(
        kind_of(graph::search_expand(
            &engine,
            "alpha",
            1,
            Some(filter),
            SearchExpandOptions::default()
        )),
        ErrorKind::InvalidArgument
    );
    engine.close().expect("close");
}

#[test]
fn admin_configure_writes_an_admin_schema() {
    let (_dir, engine) = open_engine();
    let receipt = admin::configure(&engine, "settings", r#"{"type":"object"}"#).expect("configure");
    assert!(receipt.cursor > 0);
    engine.close().expect("close");
}

#[test]
fn lifecycle_and_erasure_commands() {
    let (_dir, engine) = open_engine();
    seed(&engine);
    engine.transition("note:2", LifecycleState::Deleted, Some("test")).expect("transition");
    assert!(read::get(&engine, "note:2", None).expect("get").is_none());
    engine.purge("note:2").expect("purge");

    let report = engine.erase_source("src-b").expect("erase");
    let _ = report;
    assert!(read::get(&engine, "note:3", None).expect("get").is_none());
    assert!(read::get(&engine, "note:1", None).expect("get").is_some());

    let error =
        engine.transition("h:not-lifecycle", LifecycleState::Deleted, None).expect_err("refused");
    assert!(matches!(
        error.kind(),
        ErrorKind::NotLifecycleAddressable | ErrorKind::InvalidArgument
    ));
    engine.close().expect("close");
}

#[test]
fn embedded_nul_strings_are_write_validation_errors() {
    let (_dir, engine) = open_engine();
    let bad = node(Some("note:nul"), "note", "a\0b", "src-a");
    assert_eq!(kind_of(engine.write(&[bad])), ErrorKind::WriteValidation);
    assert!(read::get(&engine, "note:nul", None).expect("get").is_none(), "no row written");

    assert_eq!(
        kind_of(engine.search("a\0b", SearchOptions::default())),
        ErrorKind::WriteValidation
    );
    assert_eq!(kind_of(read::get(&engine, "note\0x", None)), ErrorKind::WriteValidation);
    assert_eq!(kind_of(admin::configure(&engine, "a\0b", "{}")), ErrorKind::WriteValidation);
    engine.close().expect("close");
}

#[test]
fn embedded_nul_in_source_id_is_preserved() {
    let (_dir, engine) = open_engine();
    engine.write(&[node(Some("note:src"), "note", "kept", "tenant\0a")]).expect("write");
    assert!(read::get(&engine, "note:src", None).expect("get").is_some());
    let report = engine.erase_source("tenant\0a").expect("erase exact NUL source");
    assert_eq!(report.source_ref, "tenant\0a");
    assert_eq!(report.nodes_excised, 1);
    assert_eq!(engine.erase_source("tenant\0a").expect("idempotent erase").nodes_excised, 0);
    engine.close().expect("close");
}

#[test]
fn rerank_identity_validation_and_errors() {
    let passages = vec![
        RerankPassage { id: 1, body: "first".to_string(), score: 0.9 },
        RerankPassage { id: 2, body: "second".to_string(), score: 0.5 },
    ];
    let identity = rerank("query", &passages, 0, RerankOptions::default()).expect("identity");
    assert_eq!(identity.iter().map(|r| r.id).collect::<Vec<_>>(), vec![1, 2]);
    assert!(rerank("query", &[], 5, RerankOptions::default()).expect("empty").is_empty());

    let options = RerankOptions { alpha: Some(f64::INFINITY), pool_n: None };
    assert_eq!(kind_of(rerank("query", &passages, 1, options)), ErrorKind::InvalidArgument);

    let bad = vec![RerankPassage { id: 1, body: "x".to_string(), score: f64::NAN }];
    assert_eq!(
        kind_of(rerank("query", &bad, 1, RerankOptions::default())),
        ErrorKind::WriteValidation
    );
    assert_eq!(
        kind_of(rerank("q\0", &passages, 0, RerankOptions::default())),
        ErrorKind::WriteValidation
    );
}

#[cfg(not(feature = "default-embedder"))]
#[test]
fn cls_embedding_without_feature_is_not_configured() {
    assert_eq!(kind_of(fathomdb_sdk::embed_batch_cls(&[])), ErrorKind::EmbedderNotConfigured);
    assert_eq!(kind_of(fathomdb_sdk::embed_batch_cls(&["text"])), ErrorKind::EmbedderNotConfigured);
}

#[test]
fn engine_embed_without_embedder_is_typed() {
    let (_dir, engine) = open_engine();
    let error = engine.embed("text").expect_err("no embedder");
    assert!(matches!(error.kind(), ErrorKind::EmbedderNotConfigured | ErrorKind::Embedder));
    engine.close().expect("close");
}

/// Every non-operator core variant maps to the Python/TypeScript class of the
/// same name; the binding mappings are in `fathomdb-py/src/errors.rs`.
#[test]
fn core_error_variants_map_to_shared_kinds() {
    let cases: Vec<(EngineError, ErrorKind)> = vec![
        (EngineError::Storage, ErrorKind::Storage),
        (EngineError::Projection, ErrorKind::Projection),
        (EngineError::Vector, ErrorKind::Vector),
        (EngineError::Embedder, ErrorKind::Embedder),
        (EngineError::EmbedderNotConfigured, ErrorKind::EmbedderNotConfigured),
        (EngineError::KindNotVectorIndexed, ErrorKind::KindNotVectorIndexed),
        (
            EngineError::EmbedderDimensionMismatch { expected: 1, actual: 2 },
            ErrorKind::EmbedderDimensionMismatch,
        ),
        (EngineError::Scheduler, ErrorKind::Scheduler),
        (EngineError::OpStore, ErrorKind::OpStore),
        (EngineError::WriteValidation, ErrorKind::WriteValidation),
        (EngineError::SchemaValidation, ErrorKind::SchemaValidation),
        (EngineError::Overloaded, ErrorKind::Overloaded),
        (EngineError::Closing, ErrorKind::Closing),
        (EngineError::Extractor, ErrorKind::Extractor),
        (EngineError::Consolidator, ErrorKind::Consolidator),
        (EngineError::InvalidFilter { reason: "r".into() }, ErrorKind::InvalidFilter),
        (EngineError::InvalidArgument { msg: "m".into() }, ErrorKind::InvalidArgument),
        (
            EngineError::VectorEquivalenceMismatch { reason: "r".into() },
            ErrorKind::VectorEquivalenceMismatch,
        ),
        (
            EngineError::IllegalTransition {
                from_state: LifecycleState::Active,
                to_state: LifecycleState::Pending,
                legal: vec![],
            },
            ErrorKind::IllegalTransition,
        ),
        (
            EngineError::NotLifecycleAddressable { id_space: fathomdb_sdk::IdSpaceKind::Content },
            ErrorKind::NotLifecycleAddressable,
        ),
        (
            EngineError::ErasureIncomplete { stage: "s".into(), detail: "d".into() },
            ErrorKind::ErasureIncomplete,
        ),
        (
            EngineError::ProjectionDestructive { name: "n".into(), delta: "d".into() },
            ErrorKind::ProjectionDestructive,
        ),
    ];
    for (core, kind) in cases {
        let error: Error = core.clone().into();
        assert_eq!(error.kind(), kind, "{core:?}");
    }
}

#[test]
fn wrapped_core_errors_map_through_real_operations() {
    let (_dir, engine) = open_engine();
    let trace_error = fathomdb_sdk::DependencyTraceRequestV1::new(
        "",
        fathomdb_sdk::DependencyTraceDirectionV1::ToSource,
        engine
            .freeze_read_context(
                &ReadContextV1::new(ReadView::default(), SearchFilter::default()).expect("context"),
            )
            .expect("freeze"),
    )
    .expect_err("invalid root");
    let error: Error = EngineError::from(trace_error).into();
    assert_eq!(error.kind(), ErrorKind::DependencyTrace);
    engine.close().expect("close");
}

#[test]
fn embedded_nul_in_predicates_filters_and_cursors_is_write_validation() {
    let (_dir, engine) = open_engine();
    seed(&engine);
    let text_predicate = Predicate::JsonPathEq {
        path: "$.title".to_string(),
        value: fathomdb_sdk::ScalarValue::Text("a\0b".to_string()),
    };
    let options =
        ListOptions { predicates: vec![text_predicate.clone()], ..ListOptions::default() };
    assert_eq!(kind_of(read::list(&engine, "note", options)), ErrorKind::WriteValidation);

    let path_predicate = Predicate::JsonPathEq {
        path: "$.ti\0tle".to_string(),
        value: fathomdb_sdk::ScalarValue::Integer(1),
    };
    let options = ListOptions { predicates: vec![path_predicate], ..ListOptions::default() };
    assert_eq!(kind_of(read::list(&engine, "note", options)), ErrorKind::WriteValidation);

    let filter =
        fathomdb_sdk::Filter { terms: vec![fathomdb_sdk::FilterTerm::Json(text_predicate)] };
    let options = ListOptions { filter: Some(filter), ..ListOptions::default() };
    assert_eq!(kind_of(read::list(&engine, "note", options)), ErrorKind::WriteValidation);

    let context = engine
        .freeze_read_context(
            &ReadContextV1::new(ReadView::default(), SearchFilter::default()).expect("context"),
        )
        .expect("freeze");
    let page = fathomdb_sdk::PageRequestV1 {
        schema_version: 1,
        limit: 10,
        cursor: Some(fathomdb_sdk::PageCursor("c\0".to_string())),
    };
    assert_eq!(
        kind_of(read::canonical_page(&engine, "note", &context, &page)),
        ErrorKind::WriteValidation
    );
    assert_eq!(
        kind_of(read::operational_state_page(&engine, "settings", &context, &page)),
        ErrorKind::WriteValidation
    );
    engine.close().expect("close");
}

/// Python and TypeScript check `search_limit` before the string guard.
#[test]
fn graph_search_expand_checks_search_limit_first() {
    let (_dir, engine) = open_engine();
    let options = SearchExpandOptions { search_limit: 0, view: None };
    assert_eq!(
        kind_of(graph::search_expand(&engine, "a\0b", 1, None, options)),
        ErrorKind::InvalidArgument
    );
    engine.close().expect("close");
}

#[test]
fn evidence_search_resolves_each_reference_under_the_same_context() {
    let (_dir, engine) = open_engine();
    // Evidence requires provenanced (canonical) rows in every SDK.
    engine
        .write(&[PreparedWrite::ProvenancedNode(fathomdb_sdk::ProvenancedNodeV1 {
            kind: "document".into(),
            body: "alpha evidence document".into(),
            source_id: SourceId::new("src-evidence").expect("source id"),
            logical_id: Some("doc:evidence".into()),
            state: InitialState::Active,
            reason: None,
            valid_from: None,
            valid_until: None,
            properties: None,
            provenance: fathomdb_sdk::WriteProvenanceV1::canonical(
                fathomdb_sdk::ArtifactRevisionId::new("doc-evidence-r1").expect("revision"),
                fathomdb_sdk::SourceVersionId::new("doc-evidence-v1").expect("version"),
            ),
        })])
        .expect("provenanced write");
    engine.drain(10_000).expect("drain");
    let context = engine
        .freeze_read_context(
            &ReadContextV1::new(ReadView::default(), SearchFilter::default()).expect("context"),
        )
        .expect("freeze");
    let request = fathomdb_sdk::EvidenceSearchRequestV1::new("alpha".to_string(), context.clone());
    let result = engine.search_with_evidence(&request).expect("evidence search");
    assert!(!result.search_result.results.is_empty());
    assert_eq!(result.evidence.len(), result.search_result.results.len());
    let resolved = engine
        .resolve_evidence(&fathomdb_sdk::EvidenceResolveRequestV1 {
            schema_version: 1,
            evidence_ref: result.evidence[0].evidence_ref.clone(),
            context,
        })
        .expect("resolve");
    assert_eq!(resolved.artifact_revision_id, result.evidence[0].artifact_revision_id);

    let request = request.with_limit(0);
    assert_eq!(kind_of(engine.search_with_evidence(&request)), ErrorKind::InvalidArgument);
    engine.close().expect("close");
}

#[test]
fn projected_text_search_reads_a_declared_property_projection() {
    let (_dir, engine) = open_engine();
    let spec = fathomdb_sdk::ProjectionSpec {
        name: "title".to_string(),
        roles: std::collections::BTreeSet::from([fathomdb_sdk::ProjectionRole::Searchable]),
        fts: Some(fathomdb_sdk::ProjectionFts { tokenizer: None }),
        vector: None,
        source: None,
        entity_class: fathomdb_sdk::PropertyEntityClass::Node,
    };
    engine.configure_projections(&[spec], &[]).expect("configure projections");
    engine
        .write(&[
            node(None, "doc", r#"{"title":"needle in a haystack"}"#, "src-p"),
            node(None, "doc", r#"{"title":"plain straw"}"#, "src-p"),
        ])
        .expect("write");
    engine.drain(10_000).expect("drain");
    assert_eq!(read::projections(&engine).expect("projections").len(), 1);

    let result = engine
        .search_projected_text("needle", "title", ProjectedTextSearchOptions::default())
        .expect("projected search");
    assert_eq!(result.results.len(), 1);
    assert!(result.results[0].body.contains("needle"));
    engine.close().expect("close");
}

/// T-8 (match-centred-snippets.md § 8): through the SDK, the same search twice
/// gives byte-identical snippets, on the hybrid, text and frozen paths; and
/// out-of-range snippet options are InvalidArgument.
#[test]
fn snippets_are_deterministic_through_the_sdk() {
    let (_dir, engine) = open_engine();
    let long = format!("{}zanzibar{}", "lorem ".repeat(500), " ipsum".repeat(200));
    engine.write(&[node(Some("note:long"), "note", &long, "src-a")]).expect("write long record");
    engine.drain(10_000).expect("drain");
    let snippet = Some(fathomdb_sdk::SnippetOptions::default());
    let context = engine
        .freeze_read_context(
            &ReadContextV1::new(ReadView::default(), SearchFilter::default()).expect("context"),
        )
        .expect("freeze");
    let mut search_options = SearchOptions::default();
    search_options.snippet = snippet;
    let mut text_options = TextSearchOptions::default();
    text_options.snippet = snippet;
    let mut frozen_options = FrozenSearchOptions::default();
    frozen_options.snippet = snippet;
    let run = || {
        [
            engine.search("zanzibar", search_options.clone()).expect("search"),
            engine.search_text_only("zanzibar", text_options.clone()).expect("text"),
            engine.search_frozen("zanzibar", &context, frozen_options.clone()).expect("frozen"),
        ]
    };
    let (first, second) = (run(), run());
    for (a, b) in first.iter().zip(&second) {
        let snippets = a.snippets.as_ref().expect("sidecar");
        assert_eq!(snippets.len(), a.results.len());
        assert_eq!(snippets[0].anchor, fathomdb_sdk::SnippetAnchor::Match, "{snippets:?}");
        assert_eq!(a.snippets, b.snippets);
    }

    let mut bad = fathomdb_sdk::SnippetOptions::default();
    bad.max_bytes = 10;
    let mut options = TextSearchOptions::default();
    options.snippet = Some(bad);
    assert_eq!(kind_of(engine.search_text_only("zanzibar", options)), ErrorKind::InvalidArgument);
    engine.close().expect("close");
}

#[test]
fn filtered_text_and_snippets_compose_without_changing_ranked_hits() {
    let (_dir, engine) = open_engine();
    let term = "s95composed";
    let body = format!("{} {term} targetmarker {}", "padding ".repeat(200), "tail ".repeat(80));
    engine
        .write(&[
            node(Some("target"), "note", &body, "target-source"),
            node(Some("distractor"), "doc", term, "other-source"),
        ])
        .expect("write");
    engine.drain(10_000).expect("drain");
    let mut unfiltered = TextSearchOptions::default();
    unfiltered.limit = 1;
    assert_eq!(engine.search_text_only(term, unfiltered).unwrap().results[0].kind, "doc");
    let mut filter = SearchFilter::default();
    filter.kind = Some("note".into());
    let mut options = TextSearchOptions::default();
    options.filter = Some(filter);
    options.limit = 1;
    let plain = engine.search_text_only(term, options.clone()).expect("filtered plain");
    assert_eq!(plain.results.len(), 1);
    assert_eq!(plain.results[0].body, body);
    assert!(plain.snippets.is_none());
    let mut snippet = fathomdb_sdk::SnippetOptions::default();
    snippet.max_bytes = 120;
    options.snippet = Some(snippet);
    let combined = engine.search_text_only(term, options.clone()).expect("filtered snippets");
    assert_eq!(combined.results, plain.results);
    let snippets = combined.snippets.expect("requested snippets must accompany filtered hits");
    assert_eq!(snippets.len(), 1);
    assert_eq!(snippets[0].anchor, fathomdb_sdk::SnippetAnchor::Match);
    assert!(snippets[0].text.contains(term));
    for &(start, end) in &snippets[0].spans {
        assert_eq!(body.as_bytes().get(start as usize..end as usize), Some(term.as_bytes()));
    }
    options.filter.as_mut().unwrap().kind = Some("missing".into());
    let absent = engine.search_text_only(term, options).expect("nonmatching filter");
    assert!(absent.results.is_empty());
    assert_eq!(absent.snippets, Some(Vec::new()));
    engine.close().expect("close");
}

#[test]
fn filtered_text_snippets_keep_historical_view_axes_independent() {
    let (_dir, engine) = open_engine();
    let term = "s95history";
    let old = format!("{} {term} retired", "oldpadding ".repeat(120));
    let pending = format!("{} {term} pending", "pendingpadding ".repeat(120));
    let mut inactive = node(Some("pending"), "note", &pending, "source");
    if let PreparedWrite::Node { state, .. } = &mut inactive {
        *state = InitialState::Pending;
    }
    engine.write(&[node(Some("versioned"), "note", &old, "source"), inactive]).unwrap();
    engine.write(&[node(Some("versioned"), "note", term, "source")]).unwrap();
    engine.drain(10_000).unwrap();
    for (superseded, inactive, count) in
        [(false, false, 1), (true, false, 2), (false, true, 2), (true, true, 3)]
    {
        let mut filter = SearchFilter::default();
        filter.kind = Some("note".into());
        let mut options = TextSearchOptions::default();
        options.filter = Some(filter);
        options.view.include_superseded = superseded;
        options.view.include_inactive = inactive;
        options.snippet = Some(fathomdb_sdk::SnippetOptions::default());
        let result = engine.search_text_only(term, options).expect("historical filtered snippets");
        assert_eq!(result.results.len(), count);
        let snippets = result.snippets.expect("historical hits retain requested sidecars");
        assert_eq!(snippets.len(), count);
        for (hit, snippet) in result.results.iter().zip(&snippets) {
            assert!(snippet.text.contains(term));
            for &(start, end) in &snippet.spans {
                assert_eq!(
                    hit.body.as_bytes().get(start as usize..end as usize),
                    Some(term.as_bytes())
                );
            }
        }
    }
    engine.close().expect("close");
}

#[test]
fn filtered_snippets_keep_node_attribute_scope_and_edge_rowid_identity() {
    let (_dir, engine) = open_engine();
    engine
        .configure_projections(
            &[fathomdb_sdk::ProjectionSpec {
                name: "group".into(),
                roles: [fathomdb_sdk::ProjectionRole::Filterable].into(),
                fts: None,
                vector: None,
                source: None,
                entity_class: fathomdb_sdk::PropertyEntityClass::Node,
            }],
            &[],
        )
        .unwrap();
    let term = "s95rowidentity";
    let body = serde_json::json!({
        "text": format!("{} {term} target", "padding ".repeat(200)),
        "group": "wanted"
    })
    .to_string();
    let mut linked = edge("n0", "n1");
    if let PreparedWrite::Edge { logical_id, body: edge_body, .. } = &mut linked {
        *logical_id = Some("edge-target".into());
        *edge_body = Some(body.clone());
    }
    engine
        .write(&[
            node(Some("n0"), "note", "endpoint zero", "source"),
            node(Some("n1"), "note", "endpoint one", "source"),
            node(Some("target"), "note", &body, "source"),
            linked,
        ])
        .unwrap();
    let mut filter = SearchFilter::default();
    filter.attributes = vec![("group".into(), "wanted".into())];
    let mut options = TextSearchOptions::default();
    options.filter = Some(filter);
    let mut snippet = fathomdb_sdk::SnippetOptions::default();
    snippet.max_bytes = 120;
    options.snippet = Some(snippet);
    for (filter, id) in [(options.filter.clone().unwrap(), "target"), {
        let mut filter = SearchFilter::default();
        filter.kind = Some("links".into());
        (filter, "edge-target")
    }] {
        options.filter = Some(filter);
        let result = engine.search_text_only(term, options.clone()).unwrap();
        assert_eq!(result.results.len(), 1);
        assert_eq!(result.results[0].id.value, id);
        let snippets = result.snippets.unwrap();
        assert_eq!(snippets.len(), 1);
        assert_eq!(snippets[0].anchor, fathomdb_sdk::SnippetAnchor::Match);
        assert!(!snippets[0].spans.is_empty());
        for &(start, end) in &snippets[0].spans {
            assert_eq!(&body.as_bytes()[start as usize..end as usize], term.as_bytes());
        }
    }
    options.filter.as_mut().unwrap().attributes = vec![("undeclared".into(), "wanted".into())];
    assert_eq!(kind_of(engine.search_text_only(term, options)), ErrorKind::InvalidFilter);
    engine.close().unwrap();
}

#[test]
fn slice40_pin_c_sdk_ep07_ep01_and_put_latest_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("absent.sqlite");
    let err = Engine::open(&missing, OpenOptions::default().with_create_if_missing(false))
        .expect_err("missing db must fail");
    assert_eq!(err.kind(), ErrorKind::DatabaseNotFound);
    assert!(!missing.exists());

    let db = dir.path().join("sdk_pin_c.sqlite");
    let engine = Engine::open(&db, OpenOptions::default()).expect("create db");
    let s0 = read::visibility_state(&engine).expect("initial visibility state");
    assert_eq!(s0.schema_version, 1);
    assert_eq!(s0.canonical_write_boundary, 0);

    engine
        .write(&[PreparedWrite::AdminSchema {
            name: "checkpoints".into(),
            kind: "latest_state".into(),
            schema_json:
                r#"{"type":"object","required":["step"],"properties":{"step":{"type":"integer"}}}"#
                    .into(),
            retention_json: "{}".into(),
        }])
        .expect("register collection");

    let batch = fathomdb_sdk::ActuationBatchV1::new(
        "sdk-pin-c-op",
        vec![fathomdb_sdk::ActuationOperationV1::PutLatestState(
            fathomdb_sdk::LatestStateActuationV1::new("checkpoints", "k1", r#"{"step":7}"#)
                .expect("valid latest state op"),
        )],
    )
    .expect("valid batch");
    let receipt = engine.actuate(batch).expect("actuate");
    assert_eq!(receipt.outcome, fathomdb_sdk::ActuationOutcomeV1::Committed);
    let stored = read::operational_state(&engine, "checkpoints", "k1", None)
        .expect("read operational state")
        .expect("row present");
    assert_eq!(stored.payload, r#"{"step":7}"#);

    let s1 = read::visibility_state(&engine).expect("post-write visibility state");
    assert_eq!(s1.database_id, s0.database_id);
    assert!(s1.generation > s0.generation);
    assert_ne!(s1.nonce, s0.nonce);
    assert!(s1.canonical_write_boundary >= 2);
    engine.close().expect("close");

    let reopened = Engine::open(&db, OpenOptions::default().with_create_if_missing(false))
        .expect("open existing db with create_if_missing=false");
    assert_eq!(read::visibility_state(&reopened).expect("reopened state"), s1);
    reopened.close().expect("close reopened");
}
