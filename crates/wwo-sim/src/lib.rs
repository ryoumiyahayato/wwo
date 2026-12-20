#![forbid(unsafe_code)]

// The host may opt into these kernels explicitly; loading the crate does not run them.
mod standard_goods;

pub mod events_v2_wave2;
pub mod p1_recovered_modules;
pub mod sim_telemetry_v2;
pub mod trade_credit_v2;
pub mod ui_viewmodels_v2;
pub mod maritime_backhaul;
pub mod market_upkeep;
pub mod military_logistics_bridge;
pub mod org_market_bridge;
pub mod market_v2_bridge;
pub mod sovereign_finance_v2;
pub mod industrial_bottleneck_v2;
