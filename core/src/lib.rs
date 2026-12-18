//! Sumpair core engine.
//!
//! Pure, offline, in-memory logic shared by every shell (D-006, D-012).
//! Shells own platform I/O and presentation; this crate owns schemas and decisions.

pub mod model;

/// Engine version, recorded in evidence records.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Normalized-row schema version (`DATA_MODEL.md` §1).
pub const SCHEMA_VERSION: u32 = 1;
