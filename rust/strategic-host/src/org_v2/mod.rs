//! Disabled isolated faction prototype superseded by `crate::org_core::Organizations`.
//! Retained only for isolated `v2_bundle` compatibility; do not add new callers.
#![deprecated(note = "org_v2 is disabled and superseded by crate::org_core::Organizations")]
#![allow(deprecated)]
pub mod showdown;
pub use showdown::*;
