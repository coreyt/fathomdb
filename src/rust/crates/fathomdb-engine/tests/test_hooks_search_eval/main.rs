#[path = "../support/ir_eval.rs"]
pub(crate) mod ir_eval;
#[path = "../support/ir_retrieval.rs"]
pub(crate) mod ir_retrieval;
#[path = "../support/live.rs"]
pub(crate) mod live;
#[allow(dead_code)]
#[path = "../support/recall_gate.rs"]
pub(crate) mod recall_gate;
#[path = "../support/corpus_harness.rs"]
pub(crate) mod support_corpus_harness;

pub(crate) use support_corpus_harness::corpus_subset;

mod corpus_fts;
mod corpus_graph;
mod corpus_harness;
mod corpus_vector;
mod ep03_embedder_overloaded;
mod f5_bm25f;
mod f9_importance_ranking;
mod ga2_vector_stage_seam;
mod ir_c_cdf_run;
mod ir_c_gold_diagnostics;
mod ir_c_pooling_floor_gate;
mod ir_gold_resolved;
mod ir_recall_eval;
#[allow(dead_code)]
mod perf_gates_devloop;
mod pr9_embed_serialization;
mod pr9_embed_watchdog;
mod pr_g1_search_hits;
mod pr_g9_rrf_fusion;
mod search_result_shape;
mod slice135_edge_fts_error;
mod slice135_edge_fts_missing_table;
mod slice135_node_fts_error;
mod slice135_node_fts_missing_canonical;
mod slice135_vector_hydration_error;
mod slice135_vector_row_error;
mod slice30_embedding_readiness;
mod slice40_vector_pool;
mod slice50_search_hints;
mod slice70_query_degradations;
mod tc33_fix6_edge_vector_prune;
mod tc67_unsupported_vector_kind_report;
mod tc90_transition_write_race;
mod tc91_duplicate_embeds_and_silent_commit_loss;
mod telemetry_capture;
mod vec1bench_corpora;
mod vector_contracts;
mod vector_equivalence_probe;
mod vector_quant_pack1;
mod write_boundary_atomicity;
