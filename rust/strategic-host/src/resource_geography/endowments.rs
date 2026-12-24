//! Calibrated resource ceilings. Never inventory, installed plant, or free output.
use serde::Deserialize;
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mineral {
    pub name: String,
    #[serde(default)]
    pub name_zh: Option<String>,
    pub admin_id: u16,
    pub commodity_id: String,
    pub market_polity: String,
    pub longitude_milli: i32,
    pub latitude_milli: i32,
    pub capacity_ceiling_milli: u64,
    pub available_1900_bp: u16,
    pub opening_output_milli: u64,
    pub first_commercial_year: Option<u16>,
    pub source: String,
    pub note: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Renewable {
    pub name: String,
    pub districts: Vec<u16>,
    pub commodity_id: String,
    pub capacity_bp: u16,
    pub available_1900_bp: u16,
    pub source: String,
}
#[derive(Debug, Deserialize)]
pub struct Calibration {
    pub market_aliases: BTreeMap<String,String>,
    pub minerals: Vec<Mineral>,
    pub renewables: Vec<Renewable>,
}
pub fn calibration() -> &'static Calibration {
    static DATA: OnceLock<Calibration> = OnceLock::new();
    DATA.get_or_init(|| {
        #[derive(Deserialize)]
        struct Table { strategic_calibration: Calibration }
        serde_json::from_str::<Table>(include_str!("../../../../data/world_map/historical/district_resources_1900.json"))
            .expect("embedded district resource calibration").strategic_calibration
    })
}

pub fn renewable_profile(id: u16, good: &str) -> Option<&'static Renewable> {
    static PROFILES: OnceLock<BTreeMap<u16, BTreeMap<&'static str, &'static Renewable>>> = OnceLock::new();
    let profiles = PROFILES.get_or_init(|| {
        let mut profiles = BTreeMap::<_, BTreeMap<_, _>>::new();
        for row in &calibration().renewables {
            for &district in &row.districts {
                profiles.entry(district).or_default().entry(row.commodity_id.as_str()).or_insert(row);
            }
        }
        profiles
    });
    profiles.get(&id)?.get(good).copied()
}
/// The cultivated site budget includes plantation crops and the mulberry
/// land supporting raw silk. Crop seasonality is a separate property.
pub(crate) fn uses_cropland(good: &str) -> bool {
    matches!(good, "wheat" | "rye" | "potatoes" | "maize" | "rice"
        | "pulses" | "oilseeds" | "raw_cotton" | "tobacco" | "raw_silk"
        | "jute" | "tea" | "coffee" | "cocoa")
}

/// A documented renewable operating site does not substitute for the land
/// that makes the selected background activity physically possible.
pub(crate) fn background_site_has_land(good: &str, cropland: f64, forest: f64, pasture: f64) -> bool {
    match good {
        _ if uses_cropland(good) => cropland > 0.,
        "wool" => pasture > 0.,
        "natural_rubber" => forest > 0.,
        // Salt may be a documented rock-salt mine or coastal evaporation.
        _ => true,
    }
}

/// Fresh crop tonnes/day for local mill use, never an endowment of finished sugar.
pub(crate) fn sugar_crop_limit(lat_milli: i32, cropland_km2: f64) -> f64 {
    if !cropland_km2.is_finite() || cropland_km2 <= 0. {
        return 0.;
    }
    let rate = match lat_milli.unsigned_abs() {
        0..=34_999 => 4.8,       // Cane, with seasonal harvesting averaged into a daily ceiling.
        35_000..=59_999 => 1.2,  // Temperate beet.
        _ => 0.,
    };
    rate * cropland_km2
}

/// Areas and coastline use hundredths of km² / km. Result is catalogue milli-units/day.
/// Existing yield assumptions are retained; regional multipliers refine special crops.
pub fn renewable_limits(id: u16, lon_milli: i32, lat_milli: i32, areas_centi: [u64; 4]) -> BTreeMap<&'static str, (u64, u64)> {
    let [crops, forest, pasture, coast] = areas_centi;
    let lat = lat_milli.unsigned_abs();
    let mut result = BTreeMap::new();
    let mut grant = |good, area: u64, milli_per_km: u64| {
        let cap = (u128::from(area) * u128::from(milli_per_km) / 100).min(u128::from(u64::MAX)) as u64;
        if cap > 0 { result.insert(good, (cap, cap)); }
    };
    if lat < 67000 {
        if lat > 23000 { grant("wheat", crops, 320); }
        if lat > 34000 { grant("rye", crops, 120); }
        if lat > 18000 { grant("potatoes", crops, 1200); }
        if lat < 48000 { grant("maize", crops, 380); }
        if lat < 43000 { grant("rice", crops, if lon_milli > 60000 && lon_milli < 150000 {850} else {150}); }
        grant("pulses", crops, 120);
        grant("oilseeds", crops, 150);
        if lat < 40000 { grant("raw_cotton", crops, 90); grant("tobacco", crops, 45); }
        if lat < 42000 && (65000..145000).contains(&lon_milli) { grant("raw_silk", crops, 12); }
        if lat < 32000 && (60000..130000).contains(&lon_milli) { grant("jute", crops, 75); grant("tea", crops, 45); }
        if lat < 24000 { grant("coffee", crops, 75); }
        if lat < 16000 { grant("cocoa", crops, 40); grant("natural_rubber", forest, 4); }
    }
    grant("timber", forest, 220);
    // Shared dairy/beef land ceiling in milli herd-lots per km² per day.
    // The opening basket needs 504161/6 dairy lots plus 112631/12 beef
    // lots daily. Across 3.425M km², 30 leaves ~10% joint headroom.
    // A worked lot still costs the full local shift; this grants no stock.
    grant("livestock", pasture, 30);
    grant("wool", pasture, 45);
    grant("fish", coast, 3000);
    if lat < 45000 { grant("salt", coast, 3000); }
    for (good, (potential, available)) in &mut result {
        // Latitude alone no longer turns every equatorial forest into a rubber estate.
        let default = if *good == "natural_rubber" { 0 } else if *good == "raw_cotton" { 1000 } else { 10000 };
        let profile = renewable_profile(id, good);
        let factor = profile.map_or(default, |r| u64::from(r.capacity_bp));
        *potential = (u128::from(*potential) * u128::from(factor) / 10000).min(u128::from(u64::MAX)) as u64;
        *available = (u128::from(*potential) * profile.map_or(10000, |r| u128::from(r.available_1900_bp)) / 10000) as u64;
    }
    result.retain(|_, (cap, _)| *cap > 0);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    fn calibration_references_are_registered_and_do_not_grant_output() {
        let registry: BTreeMap<String,u16> = serde_json::from_str(include_str!("../../../../data/world_map/historical/admin_id_registry.json")).unwrap();
        let ids: BTreeSet<_> = registry.values().copied().collect();
        let source: serde_json::Value = serde_json::from_str(include_str!("../../../../data/world_map/historical/district_resources_1900.json")).unwrap();
        let slots: BTreeMap<_,_> = source["districts"].as_array().unwrap().iter().map(|r| (r[0].as_u64().unwrap() as u16,r[1].as_str().unwrap())).collect();
        let goods: serde_json::Value = serde_json::from_str(include_str!("../../../../data/alpha/commodity_market_1900.json")).unwrap();
        let registered = |id: &str| goods["commodities"].as_array().unwrap().iter().any(|g| g["commodity_id"] == id);
        let mut seen = BTreeSet::new();
        for r in &calibration().minerals {
            assert!(ids.contains(&r.admin_id) && registered(&r.commodity_id));
            assert_eq!(slots[&r.admin_id], r.market_polity);
            assert!(seen.insert((r.admin_id,&r.commodity_id)));
            assert!(r.capacity_ceiling_milli > 0 && r.available_1900_bp <= 10000);
            assert_eq!(r.opening_output_milli,0);
            assert!(r.source.starts_with("https://"));
            if r.first_commercial_year.is_some_and(|y| y > 1900) { assert_eq!(r.available_1900_bp,0); }
        }
        let mut seen = BTreeSet::new();
        for r in &calibration().renewables {
            assert!(registered(&r.commodity_id) && r.capacity_bp <= 20000 && r.available_1900_bp <= 10000);
            for id in &r.districts { assert!(ids.contains(id) && slots.contains_key(id)); assert!(seen.insert((id,&r.commodity_id))); }
        }
    }
    #[test]
    fn l1_sugar_crop_suitability_does_not_grant_finished_sugar() {
        for latitude in [0, 23_000, -23_000, 43_000, -43_000, 62_000] {
            for crop_area in [0, 1_000, 10_000] {
                let goods = renewable_limits(0, 0, latitude, [crop_area, 1_000, 1_000, 1_000]);
                assert!(!goods.contains_key("sugar"));
                let cap = sugar_crop_limit(latitude, crop_area as f64 / 100.);
                assert_eq!(cap > 0., crop_area > 0 && latitude.unsigned_abs() < 60_000);
            }
        }
    }

    #[test]
    fn crops_forests_and_fisheries_require_land_or_coast_and_integer_units() {
        assert!(renewable_limits(0,0,0,[0;4]).is_empty());
        assert!(!renewable_limits(0,0,0,[10000;4]).contains_key("natural_rubber"));
        assert_eq!(renewable_limits(0,0,50000,[100,100,100,100])["fish"],(3000,3000));
        let amazon = renewable_limits(9586,-64909,-2310,[68945,180743752,0,0]);
        assert!(amazon["natural_rubber"].0 > 0);
        let malaya = calibration().renewables.iter().find(|r| r.name == "Malayan young rubber estates").unwrap();
        let rubber = renewable_limits(malaya.districts[0],101000,3000,[10000,10000,0,0])["natural_rubber"];
        assert!(rubber.0 > rubber.1 && rubber.1 > 0);
    }
}
