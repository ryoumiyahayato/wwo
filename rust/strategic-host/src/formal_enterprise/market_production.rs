use super::MacroEconomy;
use crate::formal_enterprise::IndustrialPlant;

impl super::MarketInputs {
    pub(crate) fn lists_industrial_good(&self, id: &str) -> bool {
        self.commodities.iter().any(|good| good.commodity_id == id)
    }
}

impl MacroEconomy {
    /// Opening materials belong to the plant. Further inputs are processed from
    /// the domestic market, which receives all finished goods and by-products.
    pub(crate) fn process_industrial_materials(
        &mut self,
        plant: &IndustrialPlant,
        center: &str,
        prior: i64,
        capacity: i64,
    ) -> i64 {
        let Some(market) = self.markets.get_mut(&plant.polity) else {
            return 0;
        };
        let mut batches = capacity;
        for (good, per_batch) in &plant.inputs {
            let Some(stock) = market.commodities.get(good) else {
                return 0;
            };
            let inventory = self.local.get(center).map_or(stock.inventory, |node| node.goods[good].inventory);
            let market_milli = (inventory.max(0.) * 1000.).floor() as i64;
            let reserve = plant.remaining_material_milli(good, prior);
            batches = batches.min(reserve.saturating_add(market_milli) / per_batch);
        }
        if batches == 0
            || plant
                .outputs
                .keys()
                .any(|id| !market.commodities.contains_key(id))
        {
            return 0;
        }
        for (good, per_batch) in &plant.inputs {
            let reserve = plant.remaining_material_milli(good, prior);
            let withdrawal = (batches * per_batch - reserve).max(0);
            let amount = withdrawal as f64 / 1000.;
            if let Some(node) = self.local.get_mut(center) { node.goods.get_mut(good).unwrap().inventory -= amount; }
            market.commodities.get_mut(good).unwrap().inventory -= amount;
        }
        *self.industrial_hours.entry(center.to_owned()).or_default() += (batches * plant.workers_per_batch * 8) as f64;
        let outputs = self
            .industrial_output_milli
            .entry(center.to_owned())
            .or_default();
        for (good, per_batch) in &plant.outputs {
            *outputs.entry(good.clone()).or_default() += batches * per_batch;
        }
        batches
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn historical_opening_refinery_uses_every_input_and_accounts_for_both_outputs() {
        let world = WorldBootstrap::load()
            .unwrap()
            .create("country_fra")
            .unwrap();
        let (plant, _) = world
            .industrial_plants()
            .find(|(plant, _)| plant.recipe == "oil_refinery")
            .unwrap();
        let mut economy = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(),
            world.population().totals(),
        );
        let market = economy.markets.get_mut(&plant.polity).unwrap();
        market
            .commodities
            .get_mut("crude_petroleum")
            .unwrap()
            .inventory = 20.;
        market.commodities.get_mut("coal").unwrap().inventory = 0.5;
        // The opening buffer has supplied 28 batches. Coal now limits a two-batch run to one.
        assert_eq!(economy.process_industrial_materials(plant, &plant.polity, 28, 2), 1);
        assert_eq!(
            economy.markets[&plant.polity].commodities["coal"].inventory,
            0.
        );
        assert_eq!(
            economy.markets[&plant.polity].commodities["crude_petroleum"].inventory,
            10.
        );
        assert_eq!(economy.process_industrial_materials(plant, &plant.polity, 29, 2), 0);
        assert_eq!(
            economy.industrial_output_milli[&plant.polity]["kerosene"],
            5200
        );
        assert_eq!(
            economy.industrial_output_milli[&plant.polity]["industrial_chemicals"],
            500
        );
    }
}
