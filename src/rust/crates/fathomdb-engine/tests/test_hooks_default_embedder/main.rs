#![cfg(feature = "default-embedder")]

#[path = "../support/corpus_subset.rs"]
pub(crate) mod corpus_subset;
#[path = "../support/ir_eval.rs"]
pub(crate) mod ir_eval;
#[path = "../support/ir_retrieval.rs"]
pub(crate) mod ir_retrieval;
#[path = "../support/live.rs"]
pub(crate) mod live;

mod eu8_ir_validation;
mod ir_c_fusion_experiment;
mod ir_c_recall_run;
mod pr9_concurrent_embed;
