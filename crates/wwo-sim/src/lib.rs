#![forbid(unsafe_code)]

// The host may opt into these kernels explicitly; loading the crate does not run them.
mod standard_goods;

pub mod maritime_backhaul;
pub mod market_upkeep;
pub mod military_logistics_bridge;
pub mod org_market_bridge;

pub mod industrial_bottleneck_v2;
