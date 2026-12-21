//! Bills of materials for the second set of industrial conversions.
//! Freight is sold in 100 tonne-km, never as inventory or instantly moved cargo.
use super::ProductionMethod;
use crate::formal_save::invalid;
use serde::Deserialize;
use std::{collections::{BTreeMap, BTreeSet}, io, sync::OnceLock};

const DATA: &str = include_str!("../../../../data/tech_v2/industrial_methods_1900.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definitions {
    pub(super) methods: Vec<ProductionMethod>,
    bridge_methods: BTreeSet<String>,
    marine_sites: BTreeSet<String>,
    hulls: BTreeMap<String, Hull>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hull {
    deadweight_kg: u32,
    bunker_kg: u32,
    stores_kg: u32,
    reference_km: u32,
    coal_kg_per_km: u32,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Passage {
    pub coal_kg: u32,
    pub payload_kg: u32,
    pub maximum_km: u32,
}
impl Hull {
    /// Loads the minimum coal for the passage; all fuel and stores occupy
    /// deadweight. No range bonus, credit, or coaling station is assumed.
    pub fn passage(&self, km: u32, paid_coal_kg: u32) -> Option<Passage> {
        let coal = self.coal_kg_per_km.checked_mul(km)?;
        let space = self.deadweight_kg.checked_sub(self.stores_kg)?;
        let available = self.bunker_kg.min(paid_coal_kg).min(space);
        if km == 0 || self.coal_kg_per_km == 0 || coal > available { return None; }
        Some(Passage { coal_kg: coal, payload_kg: space - coal,
            maximum_km: available / self.coal_kg_per_km })
    }
}
pub fn installed_hull(method: &ProductionMethod) -> Option<&'static Hull> {
    definitions().ok()?.hulls.get(&method.id)
}
pub(crate) fn site_allows(site: &str, id: &str) -> bool {
    // An existing opening freight ledger is not evidence of ships. The
    // company register distinguishes sea freight operators from rail and canal.
    let defs = definitions().expect("validated industrial catalogue");
    if defs.hulls.contains_key(id) { return defs.marine_sites.contains(site); }
    !(defs.marine_sites.contains(site) && id == "freight_network.compound")
}
pub(super) fn definitions() -> io::Result<&'static Definitions> {
    static FILE: OnceLock<Result<Definitions, String>> = OnceLock::new();
    FILE.get_or_init(|| serde_json::from_str(DATA).map_err(|e| e.to_string()))
        .as_ref().map_err(invalid)
}
impl Definitions {
    pub(super) fn bridges(&self, id: &str) -> bool {
        self.bridge_methods.contains(id) || self.methods.iter().any(|m| m.id == id)
    }
    pub(super) fn validate(&self, methods: &BTreeMap<String, ProductionMethod>) -> io::Result<()> {
        for id in &self.bridge_methods {
            if !methods.contains_key(id) { return Err(invalid("missing industrial bridge target")); }
        }
        for (id, hull) in &self.hulls {
            let m = methods.get(id).ok_or_else(|| invalid("missing ship propulsion bill"))?;
            let p = hull.passage(hull.reference_km, hull.bunker_kg).ok_or_else(|| invalid("invalid ship range"))?;
            // kg * km / 100 = milli units of a 100 tonne-km service.
            let work = u64::from(p.payload_kg) * u64::from(hull.reference_km);
            if m.recipe != "freight_network" || m.inputs_milli.get("coal") != Some(&p.coal_kg)
                || m.outputs_milli.get("freight_service").map(|q| u64::from(*q)*100) != Some(work) {
                return Err(invalid("ship service exceeds paid fuel or hull deadweight"));
            }
        }
        Ok(())
    }
}
