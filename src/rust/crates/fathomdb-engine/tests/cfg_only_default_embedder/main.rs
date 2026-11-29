#![cfg(feature = "default-embedder")]

#[path = "../support/live.rs"]
pub(crate) mod live;

mod nomic_smoke;
mod pr9_embed_microbench;
