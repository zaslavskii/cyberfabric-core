//! Infrastructure layer for the Types Registry module.
//!
//! Contains storage implementations and adapters.

pub mod seed_loader;
pub mod storage;

pub use storage::InMemoryGtsRepository;
