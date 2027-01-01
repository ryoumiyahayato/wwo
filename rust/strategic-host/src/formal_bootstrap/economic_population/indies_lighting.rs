//! Consumption only. Opening stocks, subscriptions and cash keep their
//! earlier valuation basket. Both rates are lamp fuel, not recorded sales.
use super::{BTreeMap, InitialWorld};
use crate::formal_bootstrap::administration::MarketPopulation;
use crate::formal_macro::LocalInputs;
use crate::formal_population::{households::DEMAND_YEAR_DAYS, Population};

const INDIES: &str = "cshapes_gw_850";

impl MarketPopulation {
    pub(in crate::formal_bootstrap) fn count_indies_lamps(
        &mut self, population: &Population, pool: &str, background: u64,
    ) {
        if population.parent_unit(pool) != Some(INDIES) { return; }
        let java = population.pool_in_scope(pool, "java_madoera_colonial_population");
        self.indies_lamp_background[usize::from(java)] += background;
    }

    fn indies_lamp_tonnes(&self, people: f64) -> f64 {
        // Java/Madoera living basket, 2.6 L/person/year. The other pools
        // use the later cross-region coconut-oil basket (1.2 L) as a proxy.
        // 0.8 kg/L converts to kerosene equivalents for the common checkout.
        let [other, java] = self.indies_lamp_background;
        let litres = other as f64 * 1.2 + java as f64 * 2.6;
        let share = people / self.background.max(1) as f64;
        litres * share * 0.8 / (1000. * DEMAND_YEAR_DAYS)
    }
}

impl InitialWorld {
    #[cfg(test)]
    pub(crate) fn java_lamp_city(&self) -> Option<&str> {
        let book = self.administrative_market_book.as_ref()?;
        book.nodes.iter().filter(|(id, node)| {
            node.unit == INDIES && id.as_str() != crate::formal_macro::susu::CENTER
                && self.market_tier(id).is_some() && node.population.indies_lamp_background[1] > 0
        }).max_by_key(|(_, node)| node.population.indies_lamp_background[1])
            .map(|(id, _)| id.as_str())
    }

    pub(in crate::formal_bootstrap) fn local_economic_inputs(
        &mut self, managed: &BTreeMap<String, u64>,
    ) -> BTreeMap<String, LocalInputs> {
        let mut inputs = self.opening_economic_inputs(managed);
        self.apply_indies_lighting(&mut inputs);
        self.apply_raj_lighting(&mut inputs);
        self.apply_clichy_minutes(&mut inputs);
        inputs
    }

    pub(in crate::formal_bootstrap) fn apply_indies_lighting(&self, inputs: &mut BTreeMap<String, LocalInputs>) {
        if !self.economic_opening.industry_indies_lighting() { return; }
        let book = self.administrative_market_book.as_ref().expect("opening markets");
        for (id, node) in &book.nodes {
            if node.unit != INDIES { continue; }
            let local = inputs.get_mut(id).expect("local household inputs");
            local.basket.insert("kerosene", node.population.indies_lamp_tonnes(local.people));
        }
    }
}
