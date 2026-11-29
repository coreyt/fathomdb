#[allow(dead_code)]
#[path = "../support/child_test.rs"]
pub(crate) mod child_test;

mod dump_profile;
mod erasure_projection_registry;
mod excise_source;
mod rebuild_projections;
mod rebuild_report;
mod rebuild_vec0;
mod slice38_erasure_and_audit;
mod slice38_properties_and_indexes;
mod slice38_vector_kinds;
mod slice41_purge_lineage;
mod slice55_data_plane_integrity;
mod slice55_wire;
mod slice60_fix4_dependency;
mod slice70_native_eligibility;
mod slice80_history;
mod slice82_batch;
mod slice82_physical_erasure;
mod slice82_recovery;
mod slice82_telemetry;
mod slice83_availability;
mod slice83_routes;
mod slice85_budget;
mod slice85_callbacks;
mod slice85_crash;
mod slice85_owner_races;
mod slice85_ownership;
mod slice85_physical;
mod slice85_policy;
mod slice85_provider;
mod slice85_qualification;
mod slice85_queue;
mod slice85_scope;
mod verify_embedder;
