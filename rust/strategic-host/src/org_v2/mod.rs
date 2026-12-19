//! Isolated faction rules. The host supplies registered identities, free holdings and
//! measured faction strengths; these rules do not create a second treasury or dispatch UI.
pub mod showdown;
pub use showdown::*;
