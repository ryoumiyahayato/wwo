//! Runtime workshop identities and capital rights; production uses the existing industrial settlement.
use super::IndustrialPlant;
use crate::{administrative::AdminId, formal_population::workforce::WorkforceRecipe, formal_save::invalid};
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
    pub(crate) fn is_market_opening(&self) -> bool {
        self.key.starts_with("market_opening_")
    }

    pub(super) fn shift_cost(&self, economy: &crate::formal_macro::MacroEconomy, center: &str) -> i64 {
        let wages = economy.industrial_wage_bill(self, center, self.workers_per_batch, 10_000);
        let materials = self.inputs.iter().map(|(id, qty)|
            economy.industrial_input_price(center, id) * *qty as f64 / 1000.).sum::<f64>();
        (wages + materials).ceil().max(1.) as i64
    }

    // Opening sites and paid ventures use the same catalogue quantities. Extraction
    // must keep whole batches because settlement debits a full district resource lot.
    pub(super) fn market_plant(center: &str, name: &str, polity: &str, district: &str,
        district_id: AdminId, pool: &str, recipe: &WorkforceRecipe,
        demand: f64, available_workers: i64) -> io::Result<Option<Self>> {
        let output = &recipe.outputs[0];
        let small = !recipe.inputs.is_empty()
            && (demand < output.units || available_workers < recipe.workers_per_batch as i64);
        let key = format!("market_opening_{}_{}", center.replace(':', "_"), recipe.recipe_id);
        if !crate::formal_bootstrap::local_id(&key) { return Err(invalid("invalid market plant identity")); }
        let source = format!("opening_market_estimate; {center}; {} catalogue batch; market-funded",
            if small { "1/100" } else { "whole" });
        let mut plant = Self::catalogue_plant(key, name, polity, district, district_id, pool, recipe, small, source)?;
        let units = plant.outputs[&output.commodity_id] as f64 / 1000.;
        // In f64, 0.10 * 7.2 / 0.072 rounds up to eleven. Cap the integer batch count.
        let limit = if small && matches!(recipe.recipe_id.as_str(), "sawmill" | "coke_works" | "cement_works") {
            10
        } else {
            1000
        };
        plant.daily_capacity = ((demand / units).ceil() as i64).min(limit)
            .min(available_workers / plant.workers_per_batch);
        if plant.daily_capacity == 0 { return Ok(None); }
        Ok(Some(plant))
    }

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
        if name.trim().is_empty() || name.len() > 120 || recipe.inputs.is_empty() && !matches!(recipe_id, "farm_livestock" | "farm_maize") {
            return Err(invalid("workshop requires a name and a supported recipe"));
        }
        Self::catalogue_plant(format!("character_workshop_{action_id}"), name, polity, district,
            district_id, labor_pool, recipe, true,
            "runtime_character_action; gameplay capacity: 1/100 catalogue batch/day".into())
    }

    fn catalogue_plant(key: String, name: &str, polity: &str, district: &str, district_id: AdminId,
        labor_pool: &str, recipe: &WorkforceRecipe, small: bool, source: String) -> io::Result<Self> {
        // A small workshop runs 1/100 of a catalogue industrial batch per day.
        // Round material inputs up and products down: scaling cannot create goods.
        // Capacity and crew scale are explicit gameplay assumptions.
        let scale = if small { 100 } else { 1 };
        let inputs = super::industry::recipe_amounts(&recipe.inputs)?.into_iter()
            .map(|(good, milli)| (good, (milli + scale - 1) / scale)).collect();
        let outputs: BTreeMap<_, _> = super::industry::recipe_amounts(&recipe.outputs)?.into_iter()
            .map(|(good, milli)| (good, milli / scale)).collect();
        if outputs.values().any(|&milli| milli == 0) { return Err(invalid("recipe output is below workshop precision")); }
        Ok(Self {
            method: None, clichy_original: None, branobel_original: false, black_town_crew: false,
            bayonne_crew: false,
            half_rubber: false, rubber_offcut: false,
            unclassified_still_batches: 0,
            salin_transfer: None, settlement_account: None,
            balakhany_cost: None,
            key, name: name.into(), site_name: name.into(),
            polity: polity.into(), district: district.into(), district_id, labor_pool: labor_pool.into(),
            recipe: recipe.recipe_id.clone(), source,
            daily_capacity: 1, workers_per_batch: (recipe.workers_per_batch as i64 + scale - 1) / scale, crew_from_unclassified: 0,
            inputs, outputs,
            opening_stock_milli: BTreeMap::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_coke_works_caps_rounded_demand_at_ten_small_batches() -> io::Result<()> {
        let recipe = crate::formal_population::workforce::opening_recipe("coke_works").unwrap();
        let demand = 0.10 * recipe.outputs[0].units;
        let plant = IndustrialPlant::market_plant("market", "Workshop", "polity", "district",
            AdminId::from_pixel(1).unwrap(), "pool", recipe, demand, 100_000)?.unwrap();
        assert_eq!(plant.outputs["coke"], 72);
        assert_eq!((demand / 0.072).ceil(), 11.);
        assert_eq!(plant.daily_capacity, 10);
        Ok(())
    }
}
