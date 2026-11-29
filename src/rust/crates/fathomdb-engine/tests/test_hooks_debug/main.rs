#![cfg(debug_assertions)]

#[allow(dead_code)]
#[path = "../support/child_test.rs"]
pub(crate) mod child_test;

mod reader_dispatch;
mod slice135_robustness_first;
mod slice21c_vector_role_gate;
mod slice35_after_validation_races;
mod slice40_projection_completion;
mod slice40_projection_generation_races;
mod slice70_projection_commit_residue;
mod tc91_projection_commit_hardening;
