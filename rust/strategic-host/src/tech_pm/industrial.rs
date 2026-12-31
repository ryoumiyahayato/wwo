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
    technology_bindings: BTreeMap<String,Vec<String>>,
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
    #[serde(alias = "coal_kg_per_km")]
    fuel_kg_per_km: u32,
    #[serde(default)]
    fuel_good: Option<String>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Passage {
    pub fuel_kg: u32,
    pub payload_kg: u32,
    pub maximum_km: u32,
}
impl Hull {
    pub(crate) fn fuel(&self) -> &str { self.fuel_good.as_deref().unwrap_or("coal") }
    /// Loads the minimum bunker fuel for the passage; all fuel and stores occupy
    /// deadweight. No range bonus, credit, or coaling station is assumed.
    pub fn passage(&self, km: u32, paid_fuel_kg: u32) -> Option<Passage> {
        let fuel = self.fuel_kg_per_km.checked_mul(km)?;
        let space = self.deadweight_kg.checked_sub(self.stores_kg)?;
        let available = self.bunker_kg.min(paid_fuel_kg).min(space);
        if km == 0 || self.fuel_kg_per_km == 0 || fuel > available { return None; }
        Some(Passage { fuel_kg: fuel, payload_kg: space - fuel,
            maximum_km: available / self.fuel_kg_per_km })
    }

    pub(crate) fn payload_with_fuel(&self, fuel_kg: u32) -> Option<u32> {
        if fuel_kg > self.bunker_kg { return None; }
        self.deadweight_kg.checked_sub(self.stores_kg)?.checked_sub(fuel_kg)
    }
}
pub(crate) fn registered_shipyards() -> impl Iterator<Item=&'static str> {
    definitions().into_iter().flat_map(|d|d.marine_sites.iter().map(String::as_str))
}
pub fn installed_hull(method: &ProductionMethod) -> Option<&'static Hull> {
    definitions().ok()?.hulls.get(&method.id)
}
/// The burner and tank kit does not create a vessel. It can only refit an
/// already commissioned steamship within its existing deadweight envelope.
pub(crate) fn compatible_predecessor(from: &str, to: &str) -> bool {
    if to=="steelworks.regulated" {return from=="steelworks.continuous";}
    to != "freight_network.marine_oil_boiler" ||
        matches!(from, "freight_network.marine_compound" | "freight_network.marine_triple")
}
pub(crate) fn installation_valid(site: &str, id: &str) -> bool {
    let defs=definitions().expect("validated industrial catalogue");
    !defs.hulls.contains_key(id) || defs.marine_sites.contains(site)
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
    FILE.get_or_init(|| Definitions::decode(DATA))
        .as_ref().map_err(invalid)
}
impl Definitions {
    fn decode(raw: &str) -> Result<Self,String> {
        let mut file:Self=serde_json::from_str(raw).map_err(|e|e.to_string())?;
        if file.technology_bindings.len()!=file.methods.len() { return Err("missing industrial technology binding".into()); }
        for m in &mut file.methods {
            let gates=file.technology_bindings.get(&m.id).ok_or_else(||format!("missing industrial binding: {}",m.id))?;
            if gates.is_empty() || gates.iter().collect::<BTreeSet<_>>().len()!=gates.len() { return Err("invalid industrial technology binding".into()); }
            for id in gates {
                crate::tech_v2::catalog_audit::verified_trial_result(id)?;
                if !m.requires.contains(id) { m.requires.push(id.clone()); }
            }
        }
        Ok(file)
    }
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
            if m.recipe != "freight_network" || !matches!(hull.fuel(), "coal" | "crude_petroleum")
                || m.inputs_milli.get(hull.fuel()) != Some(&p.fuel_kg)
                || m.outputs_milli.get("freight_service").map(|q| u64::from(*q)*100) != Some(work) {
                return Err(invalid("ship service exceeds paid fuel or hull deadweight"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn batch2_detached_or_unregistered_site_binding_cannot_load() {
    let mut v:serde_json::Value=serde_json::from_str(DATA).unwrap();
    let key="coal_mine.steam_drainage";
    v["technology_bindings"].as_object_mut().unwrap().remove(key);
    assert!(Definitions::decode(&v.to_string()).is_err());
    v["technology_bindings"][key]=serde_json::json!(["unregistered_steam_pump"]);
    assert!(Definitions::decode(&v.to_string()).is_err());
}
