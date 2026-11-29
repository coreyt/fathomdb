#[allow(dead_code)]
#[path = "../support/child_test.rs"]
pub(crate) mod child_test;
#[allow(dead_code)]
#[path = "../support/recall_gate.rs"]
pub(crate) mod recall_gate;

mod bulk_write_opt_in;
mod correction_safe_erasure;
mod cursor_read_after_write;
mod error_taxonomy;
mod instrumentation_methods;
mod lifecycle_reliability;
mod op_store;
mod pr_c1_graph_seeding;
mod pr_e2_rerank_nonfinite;
mod pr_g0_phase2_frontier;
mod pr_g10_reranker;
mod pr_g2_get_by_id;
mod recall_gate_predicate;
mod slice10_frozen_explanation;
mod slice10_node_validity;
mod slice10_read_view;
mod slice15b_node_validity_write;
mod slice15b_search_validity;
mod slice19_join_indexes;
mod slice20_caller_scope_isolation;
mod slice20_dependency_lifecycle;
mod slice20_fix1_bounded_integrity;
mod slice20_fix2_revision_grammar;
mod slice20_source_dependencies;
mod slice25_actuation;
mod slice25_actuation_invariants;
mod slice30_graph_arm;
mod slice31_cuda_pool_settings;
mod slice35_eligibility_contract;
mod slice35_filter_grammar;
mod snippet_selector;
mod source_id_writes;
mod vector_equivalence_probe_fixture_drift;
