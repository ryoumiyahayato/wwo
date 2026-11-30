use super::MacroEconomy;
use crate::formal_enterprise::IndustrialPlant;

impl super::MarketInputs {
    pub(crate) fn commodity_index(&self, id: &str) -> Option<usize> {
        self.indexes.get(id).copied()
    }

    pub(crate) fn lists_industrial_good(&self, id: &str) -> bool {
        self.commodities.iter().any(|good| good.commodity_id == id)
    }
}

impl MacroEconomy {
    pub(crate) fn set_paid_investment_orders(&mut self, orders: std::collections::BTreeMap<String,
        std::collections::BTreeMap<String, f64>>) {
        self.paid_investment_orders = orders;
    }

    pub(crate) fn agricultural_recipe(&self, id: &str) -> bool {
        crate::formal_population::workforce::production_recipe(id)
            .and_then(|r| r.outputs.first())
            .is_some_and(|out| {
                self.inputs.commodities[self.inputs.indexes[&out.commodity_id]]
                    .category
                    .starts_with("agricultural")
            })
    }
    pub(crate) fn commodity_index(&self, id: &str) -> Option<usize> {
        self.inputs.commodity_index(id)
    }

    pub(crate) fn industrial_wage_bill(&self, plant: &IndustrialPlant, crew: i64, wage_bp: u16) -> f64 {
        let standard = |rows: &std::collections::BTreeMap<String, i64>| {
            rows.iter()
                .map(|(id, q)| {
                    self.inputs.commodities[self.inputs.indexes[id]].base_price_centimes as f64
                        * *q as f64
                        / 1000.
                })
                .sum::<f64>()
        };
        f64::from(wage_bp) / 10_000. * 0.72 * crew as f64 / plant.workers_per_batch as f64
            * (standard(&plant.outputs) - standard(&plant.inputs))
                .max(0.10 * standard(&plant.outputs))
    }

    /// Opening materials belong to the plant. Further inputs are processed from
    /// the plant’s local spot market, which receives the finished goods and by-products.
    pub(crate) fn process_industrial_materials(
        &mut self,
        plant: &IndustrialPlant,
        center: &str,
        prior: i64,
        capacity: i64,
        crew: i64,
        ledger: &mut crate::formal_ledger::Ledger,
        minute: i64,
    ) -> std::io::Result<i64> {
        self.process_industrial_materials_with_wages(plant,center,prior,capacity,crew,10_000,ledger,minute)
    }
    pub(crate) fn process_industrial_materials_with_wages(&mut self,plant:&IndustrialPlant,center:&str,
        prior:i64,capacity:i64,crew:i64,wage_bp:u16,ledger:&mut crate::formal_ledger::Ledger,minute:i64)->std::io::Result<i64> {
        let wages = self.industrial_wage_bill(plant, crew, wage_bp);
        let Some(market) = self.markets.get_mut(&plant.polity) else {
            return Ok(0);
        };
        // The local wholesaler finances commissioned batches. Material purchases
        // return to its producers; the value added funds wages and proprietor income.
        let local = self.local.get(center);
        let price = |good: &str| {
            local
                .map_or(&market.commodities[good], |n| &n.goods[good])
                .price_centimes as f64
        };
        let value = |rows: &std::collections::BTreeMap<String, i64>| {
            rows.iter()
                .map(|(id, q)| price(id) * *q as f64 / 1000.)
                .sum::<f64>()
        };
        let cost = value(&plant.inputs);
        let revenue = value(&plant.outputs);
        if revenue <= cost + wages {
            return Ok(0);
        }
        let mut batches = capacity.min(local.map_or(capacity, |n| {
            ((n.producer_cash - self.industrial_payroll.get(center).copied().unwrap_or(0.)).max(0.)
                / revenue.max(1.))
            .floor() as i64
        }));
        if let Some(node) = local.filter(|_| self.last_settlement_hour > 0) {
            let target = plant
                .outputs
                .iter()
                .map(|(id, qty)| {
                    let row = &node.goods[id];
                    let orders = row.demanded
                        + node.input_orders.get(id).copied().unwrap_or(0.)
                        + node.export_bids.get(id).copied().unwrap_or(0.)
                        + row.exports
                        + self.paid_investment_orders.get(center).and_then(|goods| goods.get(id)).copied().unwrap_or(0.);
                    let days = self.inputs.commodities[self.inputs.indexes[id]].target_stock_days;
                    ((orders * days - row.inventory).max(0.) * 1000. / *qty as f64).ceil() as i64
                })
                .max()
                .unwrap_or(0);
            batches = batches.min(target);
        }
        let funded = batches;
        let orders = self.industrial_orders.entry(center.into()).or_default();
        for (good, per_batch) in &plant.inputs {
            orders.entry(good.clone()).or_default()[0] +=
                (funded * per_batch - plant.remaining_material_milli(good, prior)).max(0) as f64
                    / 1000.;
            let Some(stock) = market.commodities.get(good) else {
                return Ok(0);
            };
            let inventory = self
                .local
                .get(center)
                .map_or(stock.inventory, |node| node.goods[good].inventory);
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
            return Ok(0);
        }
        if let Some(node) = self.local.get(center) {
            let purchase = plant
                .inputs
                .iter()
                .map(|(id, qty)| {
                    let spot = (batches * qty - plant.remaining_material_milli(id, prior)).max(0);
                    spot as f64 / 1000. * node.goods[id].price_centimes as f64
                })
                .sum::<f64>()
                .round() as i64;
            let payroll = (wages * batches as f64).round() as i64;
            let invoice = (revenue * batches as f64).round() as i64;
            let market_account = format!("account:market_receipts:{}", market.id);
            let firm = plant.account();
            let reference = plant.production_payment_reference(minute);
            // The producer pool acts as both supplier and payroll agent.
            // Net the firm's spot-material invoice and wage bill against the
            // wholesale sale. Its operating surplus belongs to the legal firm.
            let surplus = invoice - purchase - payroll;
            if surplus > 0 {
                ledger.pay_with_market_reserve(
                    &market.id,
                    surplus,
                    &reference,
                    minute,
                    |ledger, _| {
                        ledger.transfer(
                            &reference,
                            &market_account,
                            &firm,
                            surplus,
                            minute,
                            "goods",
                            &plant.site(),
                        )
                    },
                )?;
                self.local.get_mut(center).unwrap().producer_cash -= surplus as f64;
            }
        }
        for (good, per_batch) in &plant.inputs {
            let reserve = plant.remaining_material_milli(good, prior);
            let withdrawal = (batches * per_batch - reserve).max(0);
            let amount = withdrawal as f64 / 1000.;
            orders.entry(good.clone()).or_default()[1] += amount;
            if let Some(node) = self.local.get_mut(center) {
                node.goods.get_mut(good).unwrap().inventory -= amount;
            }
            market.commodities.get_mut(good).unwrap().inventory -= amount;
        }
        *self
            .industrial_payroll
            .entry(center.to_owned())
            .or_default() += batches as f64 * wages;
        *self.industrial_hours.entry(center.to_owned()).or_default() += (batches * crew * 8) as f64;
        let outputs = self
            .industrial_output_milli
            .entry(center.to_owned())
            .or_default();
        for (good, per_batch) in &plant.outputs {
            *outputs.entry(good.clone()).or_default() += batches * per_batch;
        }
        Ok(batches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn a_paid_capital_order_reaches_a_registered_machine_plant_without_household_demand() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let (plant, _) = world.industrial_plants().find(|(plant, _)| plant.recipe == "machine_works" && plant.polity == "german_empire").unwrap();
        let center = world.credit_center(plant).unwrap();
        let mut economy = MacroEconomy::initialize(world.macro_economy().inputs.clone(), world.population().totals());
        economy.local = world.macro_economy().local.clone();
        economy.last_settlement_hour = 24;
        economy.local.get_mut(&center).unwrap().producer_cash = 1_000_000.;
        for good in plant.inputs.keys() { economy.set_test_local_inventory(&center, good, 1_000.); }
        for good in plant.outputs.keys() {
            economy.set_test_local_inventory(&center, good, 0.);
            let local = economy.local.get_mut(&center).unwrap();
            local.goods.get_mut(good).unwrap().demanded = 0.;
            local.goods.get_mut(good).unwrap().exports = 0.;
            local.input_orders.remove(good);
            local.export_bids.remove(good);
        }
        let mut ledger = crate::formal_ledger::Ledger::restore(&world.snapshot()["ledger"], true).unwrap();
        let minute = crate::formal_clock::MINUTES_PER_DAY;
        assert_eq!(economy.process_industrial_materials(plant, &center, 0, 1,
            plant.workers_per_batch, &mut ledger, minute).unwrap(), 0);
        economy.set_paid_investment_orders(std::collections::BTreeMap::from([(center.clone(),
            std::collections::BTreeMap::from([("machinery".into(), 1.)]))]));
        assert_eq!(economy.process_industrial_materials(plant, &center, 0, 1,
            plant.workers_per_batch, &mut ledger, minute).unwrap(), 1);
        assert_eq!(economy.industrial_output_milli[&center]["machinery"], plant.outputs["machinery"]);
        assert_eq!(economy.local[&center].goods["machinery"].demanded, 0.);
        assert_eq!(economy.local[&center].goods["machinery"].exports, 0.);
        let (cash, budget) = ledger.cash_conservation();
        assert_eq!(cash, budget);
    }

    #[test]
    fn historical_opening_refinery_uses_every_input_and_accounts_for_both_outputs() {
        let world = WorldBootstrap::load()
            .unwrap()
            .create("country_fra")
            .unwrap();
        let mut ledger =
            crate::formal_ledger::Ledger::initialize_people(std::iter::empty()).unwrap();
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
        assert_eq!(
            economy
                .process_industrial_materials(
                    plant,
                    &plant.polity,
                    28,
                    2,
                    plant.workers_per_batch,
                    &mut ledger,
                    0
                )
                .unwrap(),
            1
        );
        assert_eq!(
            economy.markets[&plant.polity].commodities["coal"].inventory,
            0.
        );
        assert_eq!(
            economy.markets[&plant.polity].commodities["crude_petroleum"].inventory,
            10.
        );
        assert_eq!(
            economy
                .process_industrial_materials(
                    plant,
                    &plant.polity,
                    29,
                    2,
                    plant.workers_per_batch,
                    &mut ledger,
                    0
                )
                .unwrap(),
            0
        );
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
