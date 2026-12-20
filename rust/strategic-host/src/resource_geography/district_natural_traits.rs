//! Immutable opening geography, independent of control, save slots and market settlement.
use crate::administrative::AdminId;
use serde::Deserialize;
use std::sync::LazyLock;

/// How the atlas district relates to the opening resource table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    /// A nonempty legacy district with independently assigned land cells.
    Resource,
    /// Below atlas resolution. Local conditions at a dry interior point only.
    ResourcePoint,
    /// Nonempty legacy district with no confirmed dry sample.
    ResourceUnresolved,
    /// A higher-level area with no separately assigned resource land.
    Aggregate,
    /// All four legacy amounts are zero, but the atlas identifies independent land.
    ZeroMapped,
    /// Other districts occupy the sampled area. Do not count their land twice.
    ZeroOverlap,
    /// Neither independent cells nor sufficient overlap evidence.
    ZeroUnresolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClimateZone {
    Tropical,
    Arid,
    Temperate,
    Continental,
    Polar,
}

/// Fractions and indices are in 0..=1. A missing observation is never a measured zero.
/// The fields describe different layers and must not be added into an area budget.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistrictNaturalTraits {
    pub admin_id: AdminId,
    pub coverage: Coverage,
    /// Nutrient availability, independent of historical crop choices.
    pub soil_fertility_index: Option<f64>,
    pub mean_elevation_m: Option<f64>,
    pub mean_slope_deg: Option<f64>,
    pub climate_zone: Option<ClimateZone>,
    pub annual_precipitation_mm: Option<f64>,
    /// Relative climatic moisture, not a volume of water available for withdrawal.
    pub water_availability_index: Option<f64>,
    /// Fraction classified as climatic desert (Köppen BW) at the source cells.
    pub desert_fraction: Option<f64>,
    /// Modeled extent, independent of the seasonal frost state.
    pub permafrost_fraction: Option<f64>,
    /// Potential steppe outside converted farmland and managed grazing land.
    pub natural_grassland_fraction: Option<f64>,
    pub forest_fraction: Option<f64>,
    pub cropland_fraction: Option<f64>,
    pub pasture_fraction: Option<f64>,
    /// Land cell share with an eight-connected marine neighbor.
    pub coastal_fraction: Option<f64>,
}

// Keep the sparse ID space. The row order in the input has no semantic meaning.
static DISTRICTS: LazyLock<Vec<Option<DistrictNaturalTraits>>> = LazyLock::new(|| {
    let rows: Vec<DistrictNaturalTraits> = serde_json::from_slice(include_bytes!(
        "../../../../data/resource-geography/district_natural_traits_1900.json"
    ))
    .expect("invalid embedded district natural traits");
    let mut slots = Vec::new();
    slots.resize_with(
        rows.iter()
            .map(|row| row.admin_id.index())
            .max()
            .unwrap_or(0)
            + 1,
        || None,
    );
    for row in rows {
        let id = row.admin_id.index();
        assert!(slots[id].replace(row).is_none(), "duplicate district {id}");
    }
    slots
});

/// Borrow a row by ID in O(1). IDs outside the active atlas have no row.
pub fn district_natural_traits(id: AdminId) -> Option<&'static DistrictNaturalTraits> {
    DISTRICTS.get(id.index())?.as_ref()
}

/// Borrow the same rows in ascending AdminId order, skipping holes in the registry.
pub fn all_district_natural_traits() -> impl Iterator<Item = &'static DistrictNaturalTraits> {
    DISTRICTS.iter().flatten()
}

#[cfg(test)]
mod tests;
