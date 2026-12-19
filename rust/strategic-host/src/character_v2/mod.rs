//! Standalone contract domain. The host owns money, office grants and people.
//! On integration, its lazy-population collector must consult
//! `BargainingBook::is_retained` before evicting a person.
pub mod bargaining_engine;
pub use bargaining_engine::*;
