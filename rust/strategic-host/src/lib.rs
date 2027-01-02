pub mod administrative;
pub mod display_names;
pub mod display_currency;
pub mod diagnostics;
pub mod runtime_perf;
#[cfg(windows)]
mod bundled_paths {
    use std::{path::{Path, PathBuf}, sync::OnceLock};

    pub(crate) struct Paths {
        pub data: PathBuf,
        pub profile: PathBuf,
    }
    pub(crate) static PATHS: OnceLock<Paths> = OnceLock::new();

    /// The desktop host selects one data root and holds one profile lock for its lifetime.
    pub fn set_bundled_paths(data: &Path, profile: &Path) {
        PATHS.get_or_init(|| Paths { data: data.to_owned(), profile: profile.to_owned() });
    }
}
#[cfg(windows)]
pub use bundled_paths::set_bundled_paths;

pub mod negotiation_balance;
pub mod battlefield_terrain;
pub mod land_battle;
pub mod military_grid;
pub mod water_geometry;
pub mod calendar;
pub mod l0_seasons;
pub mod formal_bootstrap;
pub mod formal_character;
mod formal_enterprise;
pub mod formal_household;
pub mod formal_livelihood;
pub mod formal_travel;
pub mod formal_clock;
pub mod formal_macro;
pub mod formal_negotiation;
pub mod formal_population;
pub mod formal_ledger;
pub mod org_core;
mod formal_purchase;
pub mod formal_save;
pub mod formal_service;
mod formal_stock;
pub mod formal_wages;
pub mod formal_work;
pub mod tech_pm;
mod legacy_variant;
pub mod transport;
pub mod resource_geography;
pub mod resource_layers;
pub mod mineral_lifecycle;

#[cfg(test)]
mod market_health_tests;

pub use formal_bootstrap::thematic_overlays;
pub mod tech_v2;
pub mod gov_amendments;
pub mod character_v2;
pub mod events_v2;
#[path = "transport_v2/network_audit.rs"]
pub mod transport_v2;
pub mod intel_v2;
pub mod media_v2;
pub mod org_v2;
pub mod diplomacy_v2;
pub mod culture_v2;
#[allow(deprecated)]
pub mod v2_bundle;

// Expose the kernels without invoking them from the formal host loop.
pub use wwo_sim;

// A path dependency's unit tests are not collected by the host's test runner.
// Include the same library root for the combined, targeted acceptance run.
#[cfg(test)]
#[path = "../../../crates/wwo-sim/src/lib.rs"]
pub mod r4_market_acceptance;
