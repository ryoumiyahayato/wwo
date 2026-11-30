//! Runtime workshop identities and capital rights; production uses the existing industrial settlement.
use super::{IndustrialPlant};
use crate::{administrative::AdminId, formal_save::invalid};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Workshop {
    pub action_id: u64,
    pub founder: String,
    pub place: String,
    pub founded_minute: i64,
    pub capital: i64,
    pub plant: IndustrialPlant,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EnterpriseEquity {
    pub shares: BTreeMap<String, u16>,
    pub manager: String,
}
impl IndustrialPlant {
    pub(crate) fn construction_plant(key: &str, name: &str, polity: &str, district: &str,
        district_id: AdminId, labor_pool: &str, recipe_id: &str, footprint_m2: u32) -> io::Result<Self> {
        let mut plant = Self::workshop_plant(0, name, polity, district, district_id, labor_pool, recipe_id)?;
        plant.key = format!("construction_{key}");
        // Same workshop-scale production recipe as a paid character venture.
        // One 36 m² bay holds one daily batch; construction budget caps the site.
        plant.daily_capacity = i64::from(footprint_m2 / 36).max(1);
        plant.source = "runtime_paid_construction; gameplay capacity: one 1/100 catalogue batch/day per 36 m2".into();
        Ok(plant)
    }

    pub(crate) fn workshop_plant(action_id: u64, name: &str, polity: &str, district: &str,
        district_id: AdminId, labor_pool: &str, recipe_id: &str) -> io::Result<Self> {
        let recipe = crate::formal_population::workforce::production_recipe(recipe_id)
            .ok_or_else(|| invalid("unknown workshop recipe"))?;
        if name.trim().is_empty() || name.len() > 120 || recipe.inputs.is_empty() {
            return Err(invalid("workshop requires a name and a processing recipe"));
        }
        // A small workshop runs 1/100 of a catalogue industrial batch per day.
        // Round material inputs up and products down: scaling cannot create goods.
        // Capacity and crew scale are explicit gameplay assumptions.
        let inputs = super::industry::recipe_amounts(&recipe.inputs)?.into_iter()
            .map(|(good, milli)| (good, (milli + 99) / 100)).collect();
        let outputs: BTreeMap<_, _> = super::industry::recipe_amounts(&recipe.outputs)?.into_iter()
            .map(|(good, milli)| (good, milli / 100)).collect();
        if outputs.values().any(|&milli| milli == 0) { return Err(invalid("recipe output is below workshop precision")); }
        Ok(Self {
            settlement_account: None,
            key: format!("character_workshop_{action_id}"), name: name.into(), site_name: name.into(),
            polity: polity.into(), district: district.into(), district_id, labor_pool: labor_pool.into(),
            recipe: recipe_id.into(), source: "runtime_character_action; gameplay capacity: 1/100 catalogue batch/day".into(),
            daily_capacity: 1, workers_per_batch: (recipe.workers_per_batch as i64 + 99) / 100, crew_from_unclassified: 0,
            inputs, outputs,
            opening_stock_milli: BTreeMap::new(),
        })
    }
}
