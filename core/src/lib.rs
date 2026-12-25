//! Sumpair core engine.
//!
//! Pure, offline, in-memory logic shared by every shell (D-006, D-012).
//! Shells own platform I/O and presentation; this crate owns schemas and decisions.

pub mod account;
pub mod adapter;
pub mod adapters;
pub mod coverage;
pub mod enrich;
pub mod export;
pub mod extract;
pub mod filter;
pub mod identity;
pub mod model;
pub mod money;
pub mod normalize;
pub mod pipeline;
pub mod reconcile;
pub mod service;
#[cfg(feature = "sqlite")]
pub mod sqlite_store;
pub mod store;
pub mod targets;

/// Engine version, recorded in evidence records.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default rule version recorded in evidence records until thresholds are user-tunable.
pub const RULE_VERSION: &str = "2026-01";

/// Normalized-row schema version (`DATA_MODEL.md` §1).
pub const SCHEMA_VERSION: u32 = 1;
