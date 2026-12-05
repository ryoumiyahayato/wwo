//! Crisis procurement and regulated prices remain inside the physical stock owner.
use super::*;
impl MacroEconomy {
    pub(crate) fn crisis_base_price(&self, good: &str) -> Option<i64> {
        Some(self.inputs.commodities[*self.inputs.indexes.get(good)?].base_price_centimes)
    }
    pub(crate) fn crisis_food_metrics(&self, center: &str) -> (f64, u32) {
        let Some(node) = self.local.get(center) else {
            return (0., 0);
        };
        let mut calories = 0.;
        let mut demanded = 0.;
        let mut price = 0.;
        let mut baseline = 0.;
        for c in &self.inputs.commodities {
            let energy = local::energy(&c.commodity_id) * f64::from(c.unit_mass_kg);
            if energy == 0. {
                continue;
            }
            let row = &node.goods[&c.commodity_id];
            calories += (row.inventory
                + node.relief_food.get(&c.commodity_id).copied().unwrap_or(0.))
                * energy;
            let q = row
                .demanded
                .max(c.base_daily_units_per_million * node.residents_served / 1_000_000.);
            demanded += q * energy;
            price += q * row.price_centimes as f64;
            baseline += q * c.base_price_centimes as f64;
        }
        (
            if demanded > 0. {
                calories / demanded
            } else {
                0.
            },
            if baseline > 0. {
                (price / baseline * 10_000.).min(u32::MAX as f64) as u32
            } else {
                0
            },
        )
    }
    pub(crate) fn procure_crisis_relief(
        &mut self,
        unit: &str,
        center: &str,
        good: &str,
        milli: i64,
        requisition: bool,
        pay: impl FnOnce(i64) -> io::Result<()>,
    ) -> io::Result<i64> {
        if local::energy(good) == 0. {
            return Err(invalid("relief requires a food staple"));
        }
        let (_, amount) = self.credit_spot_quote(unit, center, good, milli)?;
        let stored = self.local[center]
            .relief_food
            .get(good)
            .copied()
            .unwrap_or(0.);
        if stored + milli as f64 / 1000. > MAX_AMOUNT as f64 / 1000. {
            return Err(invalid("relief storage capacity exceeded"));
        }
        if requisition {
            // Transfer private stock into a public ration store. No fictitious sale or income.
            self.local
                .get_mut(center)
                .unwrap()
                .goods
                .get_mut(good)
                .unwrap()
                .inventory -= milli as f64 / 1000.;
            self.markets
                .get_mut(unit)
                .unwrap()
                .commodities
                .get_mut(good)
                .unwrap()
                .inventory -= milli as f64 / 1000.;
            self.stock_revision += 1;
        } else {
            self.credit_purchase(unit, center, good, milli, pay)?;
        }
        *self
            .local
            .get_mut(center)
            .unwrap()
            .relief_food
            .entry(good.into())
            .or_default() += milli as f64 / 1000.;
        Ok(if requisition { 0 } else { amount })
    }
    pub(crate) fn cap_crisis_price(&mut self, unit: &str, good: &str, cap: i64) {
        for n in self.local.values_mut().filter(|n| n.unit == unit) {
            if let Some(g) = n.goods.get_mut(good) {
                if g.unit_price() > cap as f64 {
                    g.set_price(cap as f64);
                }
            }
        }
        if let Some(g) = self
            .markets
            .get_mut(unit)
            .and_then(|m| m.commodities.get_mut(good))
        {
            g.price_centimes = g.price_centimes.min(cap);
        }
        self.stock_revision += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crisis_cap_changes_the_executable_fractional_price() {
        let bootstrap = crate::formal_bootstrap::WorldBootstrap::load().unwrap();
        let world = bootstrap.create("country_fra").unwrap();
        let mut economy = MacroEconomy::initialize(world.macro_economy().inputs.clone(), world.population().totals());
        let center = economy.markets["country_fra"].id.clone();
        economy.open_local(std::iter::once((center.as_str(), "country_fra", world.population().totals()["country_fra"])));
        let stock = economy.local.get_mut(&center).unwrap().goods.get_mut("coal").unwrap();
        stock.inventory = 1.;
        stock.set_price(100.25);
        assert_eq!(stock.price_centimes, 100);
        assert_eq!(stock.quote(1000).unwrap(), 101);
        economy.cap_crisis_price("country_fra", "coal", 100);
        assert_eq!(economy.local[&center].goods["coal"].quote(1000).unwrap(), 100);
    }
}
