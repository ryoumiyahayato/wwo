use super::{Deposit, MineralBook};
use crate::resource_geography::{endowments, Development, Directory, Resource, ResourceType};
use serde::{de::IgnoredAny, Deserialize};
use std::collections::BTreeMap;

// Only read the fields needed to construct deposits. The final four columns
// describe land use and coastline, which do not determine mineral reserves.
type District = (u16, IgnoredAny, f64, f64, IgnoredAny, IgnoredAny, IgnoredAny, IgnoredAny);

#[derive(Deserialize)]
struct Opening {
    districts: Vec<District>,
    sites: Vec<(u16, String, String)>,
    site_daily_limits: BTreeMap<String, f64>,
}

pub(super) const MINERALS: [(&str, &str); 9] = [
    ("coal", "煤矿"),
    ("iron_ore", "铁矿"),
    ("copper_ore", "铜矿"),
    ("crude_petroleum", "油田"),
    ("limestone", "石灰岩矿"),
    ("nitrates", "硝石矿"),
    ("phosphate_guano", "磷矿与鸟粪矿"),
    ("salt", "盐矿"),
    ("sulfur", "硫矿"),
];

// Point-to-district bindings for the opening geography. Both Sado minerals
// share a district but have distinct resource IDs and extraction limits.
const PRECIOUS: [(&str, u16); 8] = [
    ("history:cape-nome-placer-district", 9636),
    ("history:witwatersrand-central-rand", 9290),
    ("history:kalgoorlie-goldfield", 9580),
    ("history:sado-aikawa-gold-working", 9546),
    ("history:sado-aikawa-silver-occurrence", 9546),
    ("history:cerro-rico-silver-deposit", 2083),
    ("history:broken-hill-silver-district", 9579),
    ("history:rammelsberg-silver-deposit", 574),
];

fn site_name(site: &Resource) -> String {
    site.name_zh.as_ref().unwrap_or(&site.name).clone()
}

pub(super) fn build() -> MineralBook {
    let data: Opening = serde_json::from_str(include_str!(
        "../../../../data/world_map/historical/district_resources_1900.json"
    ))
    .expect("embedded district mineral opening");
    let points: BTreeMap<_, _> = data.districts.into_iter()
        .map(|(id, _, lon, lat, ..)| (id, [lon, lat]))
        .collect();
    let directory = Directory::opening();
    let mut book = MineralBook::default();
    let mut slots = BTreeMap::new();
    for (admin, good, site_id) in &data.sites {
        let Some(&(key, _)) = MINERALS.iter().find(|(code, _)| *code == good.as_str()) else {
            continue;
        };
        let (site, _) = slots.entry((*admin, key)).or_insert((None, None));
        if site.is_none() {
            *site = directory.by_id(site_id);
        }
    }
    for row in &endowments::calibration().minerals {
        let Some(&(key, _)) = MINERALS.iter().find(|(code, _)| *code == row.commodity_id.as_str()) else {
            continue;
        };
        slots.entry((row.admin_id, key)).or_default().1 = Some(row);
    }
    for ((admin, good), (site, calibration)) in slots {
        let id = site.map(|s| s.resource_id.clone())
            .unwrap_or_else(|| format!("district:{admin}:{good}"));
        let (name, anchor, capacity, available) = if let Some(row) = calibration {
            let anchor = [row.longitude_milli, row.latitude_milli].map(|v| f64::from(v) / 1000.);
            let capacity = row.capacity_ceiling_milli;
            let available = capacity * u64::from(row.available_1900_bp) / 10_000;
            (row.name_zh.as_ref().unwrap_or(&row.name).clone(), anchor, capacity, available)
        } else {
            let capacity = (data.site_daily_limits[good] * 1000.).round() as u64;
            let (name, anchor) = match site {
                Some(s) => (site_name(s), s.geometry.anchor()),
                None => {
                    let (_, label) = MINERALS.iter().find(|(code, _)| *code == good).unwrap();
                    (label.to_string(), points[&admin])
                }
            };
            (name, anchor, capacity, capacity)
        };
        book.rows.entry(admin).or_default().insert(
            good, Deposit::new(id, name, anchor, good, capacity, available),
        );
    }
    for (id, admin) in PRECIOUS {
        let site = directory.by_id(id).expect("embedded precious metal site");
        // Scenario daily ceilings in milligrams.
        let (good, capacity) = match site.resource_type {
            ResourceType::Gold => ("gold", 250_000),
            ResourceType::Silver => ("silver", 5_000_000),
            _ => unreachable!("precious metal binding has a different mineral"),
        };
        let available = if site.development_status == Development::Working { capacity } else { 0 };
        book.rows.entry(admin).or_default().insert(
            good,
            Deposit::new(id.to_owned(), site_name(site), site.geometry.anchor(), good, capacity, available),
        );
    }
    book
}
