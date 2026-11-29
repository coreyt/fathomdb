//! Coupling audit supplementing the whole-crate closed scanner in
//! `experiments/slice35_virtual_mutation_audit.py`.

// Each file is followed by a sentinel `fn` so `function_body` never extends
// a body across a file boundary.
const ROOT_SOURCE: &str = include_str!("../../src/lib.rs");
const INDEX_PROJECTOR_SOURCE: &str = include_str!("../../src/index_projector.rs");
const SOURCE: &str = concat!(
    include_str!("../../src/lib.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/write.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/write_validation.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/write_commit.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/index_projector.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/provider.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/ingest.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/consolidation.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/vector_storage.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/vector_equivalence.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/mean.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/embedding.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/projection_registry.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/projection_runtime.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/projection_worker.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/projection_commit.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/projection_rebuild.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/projection_generation.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/rerank.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/fusion.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/filter.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/search_types.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/search.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/search/bm25f.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/search/fts_fast_path.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/search/fusion_stage.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/search/graph_arm.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/search/projected_text.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/search/vector_arm.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/search_api.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/telemetry.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/read.rs"),
    "\nfn __slice35_source_boundary__() {}\n",
    include_str!("../../src/reader_pool.rs")
);

fn function_body_in<'a>(source: &'a str, name: &str) -> &'a str {
    let start = source.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("missing {name}"));
    let tail = &source[start + 1..];
    let end = [
        "\nfn ",
        "\n    fn ",
        "\n    pub fn ",
        "\n    pub async fn ",
        "\npub(crate) fn ",
        "\n    pub(crate) fn ",
    ]
    .iter()
    .filter_map(|marker| tail.find(marker))
    .min()
    .map_or(source.len(), |offset| start + 1 + offset);
    &source[start..end]
}

fn contains_all(name: &str, needles: &[&str]) {
    contains_all_in(SOURCE, name, needles);
}

fn contains_all_in(source: &str, name: &str, needles: &[&str]) {
    let body = function_body_in(source, name);
    for needle in needles {
        assert!(body.contains(needle), "{name} lost required coupling {needle:?}");
    }
}

fn projector_owner_closed(root_source: &str, manifest_source: &str) -> bool {
    !root_source.contains("fn project_canonical_node_row(")
        && !root_source.contains("fn project_canonical_edge_row(")
        && manifest_source.contains(INDEX_PROJECTOR_SOURCE)
}

#[test]
fn moved_projector_source_is_part_of_the_closed_manifest() {
    assert!(projector_owner_closed(ROOT_SOURCE, SOURCE));
    assert_eq!(SOURCE.matches("fn project_canonical_node_row(").count(), 1);
    assert_eq!(SOURCE.matches("fn project_canonical_edge_row(").count(), 1);

    let old_root_decoy = format!(
        "{ROOT_SOURCE}\nfn project_canonical_node_row() {{ let _ = \"INSERT INTO search_index(\"; }}"
    );
    assert!(old_root_decoy.contains("INSERT INTO search_index("));
    assert!(old_root_decoy.contains("fn project_canonical_node_row("));
    assert!(!projector_owner_closed(&old_root_decoy, SOURCE));
    assert!(!projector_owner_closed(ROOT_SOURCE, &SOURCE.replace(INDEX_PROJECTOR_SOURCE, "")));
}

#[test]
fn production_virtual_mutation_sites_remain_closed_and_owner_coupled() {
    // New literal mutation sites must be classified here rather than silently
    // bypassing frozen-read invalidation.
    for (needle, count) in [
        ("\"INSERT INTO search_index(", 1),
        ("\"INSERT INTO search_index_v2(", 1),
        ("\"INSERT INTO search_index_edges(", 2),
        ("\"INSERT INTO property_search_index(", 1),
        ("\"DELETE FROM property_search_index", 1),
        // Four writer sites plus three cfg(test) fixture insertions.
        ("\"INSERT INTO vector_default(", 7),
        // One metadata writer plus four cfg(test) fixture updates.
        ("\"UPDATE vector_default", 5),
        ("\"INSERT OR IGNORE INTO vector_default(", 0),
        ("\"UPDATE {DEFAULT_VECTOR_PARTITION}", 1),
        ("\"INSERT INTO {DEFAULT_VECTOR_PARTITION}", 1),
        ("\"CREATE VIRTUAL TABLE {guard}{DEFAULT_VECTOR_PARTITION}", 1),
        ("DROP TABLE {DEFAULT_VECTOR_PARTITION}", 1),
        ("DROP TABLE vector_default", 0),
        ("\"DELETE FROM {DEFAULT_VECTOR_PARTITION}", 1),
        ("\"DELETE FROM {} WHERE {}", 1),
        ("\"DELETE FROM {}\"", 1),
    ] {
        assert_eq!(SOURCE.matches(needle).count(), count, "unclassified mutation: {needle}");
    }

    // Same-transaction projection helpers pair virtual rows with a triggered
    // authoritative row. Canonical node/edge inserts precede their projectors
    // in commit_batch; rebuild uses the same projectors and triggered readiness.
    contains_all(
        "apply_batch_in_transaction",
        &[
            "INSERT INTO canonical_nodes",
            "project_canonical_node_row",
            "INSERT INTO canonical_edges",
            "project_canonical_edge_row",
        ],
    );
    contains_all_in(
        INDEX_PROJECTOR_SOURCE,
        "project_canonical_node_row",
        &[
            "INSERT INTO search_index(",
            "INSERT INTO search_index_v2(",
            "_fathomdb_projection_state",
        ],
    );
    contains_all_in(
        INDEX_PROJECTOR_SOURCE,
        "project_canonical_edge_row",
        &["INSERT INTO search_index_edges(", "_fathomdb_projection_state"],
    );
    contains_all(
        "project_one_attribute",
        &["INSERT INTO canonical_attributes", "INSERT INTO property_search_index"],
    );
    contains_all(
        "clear_attribute_projection",
        &["DELETE FROM property_search_index", "DELETE FROM canonical_attributes"],
    );
    contains_all(
        "reconcile_edge_history_on_boot",
        &[
            "BEGIN IMMEDIATE",
            "INSERT INTO search_index_edges(",
            "lexical_restored = true",
            "if lexical_restored",
            "write_commit::bump_global_struct(connection)",
            "COMMIT",
            "ROLLBACK",
        ],
    );
    contains_all(
        "write_vector_for_test",
        &[
            "INSERT INTO _fathomdb_vector_rows",
            "INSERT INTO vector_default(",
            "_fathomdb_embedder_profiles",
        ],
    );
    contains_all(
        "run_pin_and_requantize_pass",
        &["delete_vector_partition_row", "INSERT INTO vector_default("],
    );
    contains_all(
        "commit_projection_outcomes",
        &[
            "INSERT INTO _fathomdb_vector_rows",
            "INSERT INTO vector_default(",
            "record_projection_terminal",
        ],
    );
    for owner in [
        "slice70_mapping_fixture",
        "slice70_future_invalidation_refreshes_native_edge_deadline",
        "slice70_relaxed_node_windows_still_filter_expired_edges",
    ] {
        contains_all(owner, &["INSERT INTO vector_default("]);
    }
    contains_all(
        "refresh_vector_eligibility_for_cursor",
        &["vector_eligibility_for_cursor", "_fathomdb_vector_rows", "UPDATE vector_default"],
    );
    contains_all(
        "refresh_vector_attr_values_for_row",
        &["UPDATE {DEFAULT_VECTOR_PARTITION}", "vector_attr_insert_fragments"],
    );
    contains_all(
        "reshape_vector_partition_nondestructive",
        &[
            "DROP TABLE {DEFAULT_VECTOR_PARTITION}",
            "vector_partition_create_sql",
            "INSERT INTO {DEFAULT_VECTOR_PARTITION}",
        ],
    );
    contains_all(
        "erase_row_projections",
        &["ROW_OWNED_PROJECTIONS", "delete_row_owned_projection"],
    );
    contains_all("truncate_row_projections_in", &["ROW_OWNED_PROJECTIONS", "DELETE FROM {}"]);

    // Old-shape data migrations are forbidden after the format-35 cutover.
    assert!(!SOURCE.contains("fn migrate_vector_partition_pack1_to_pack2("));
    assert!(!SOURCE.contains("fn migrate_vector_partition_to_pack1("));
}
