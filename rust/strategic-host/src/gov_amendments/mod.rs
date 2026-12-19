//! Standalone constitutional transition model. No host tick, save slot or UI is wired here.
//! The host supplies recognized authorities, faction interests and *settled* daily accounts.
//! An amendment changes one original governance clause, not a label or a country flag.
pub mod amendments;
pub use amendments::*;
