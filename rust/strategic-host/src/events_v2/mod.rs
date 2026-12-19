//! Historical event proposals. No implicit calendar triggers, payments or global effects.
//! The local host supplies observed, scoped facts and resolves ordinary commands.
pub mod evaluator;
pub use evaluator::*;
