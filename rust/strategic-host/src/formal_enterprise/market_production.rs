use super::{IndustrialBid, MacroEconomy};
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

    pub(crate) fn industrial_wage_bill(&self, plant: &IndustrialPlant, center: &str, crew: i64, wage_bp: u16) -> f64 {
        let wage_multiplier = f64::from(wage_bp) / 10_000.;
        if let Some(hourly) = self.local.get(center).and_then(|market| market.workshop_hourly_wages.get(&plant.recipe)) {
            return wage_multiplier * hourly * (crew * 8) as f64;
        }
        // Reuse the opening wage until a comparable local rate is observed.
        let standard = |rows: &std::collections::BTreeMap<String, i64>| {
            rows.iter()
                .map(|(id, q)| {
                    self.inputs.commodities[self.inputs.indexes[id]].base_price_centimes as f64
                        * *q as f64
                        / 1000.
                })
                .sum::<f64>()
        };
        wage_multiplier * 0.72 * crew as f64 / plant.workers_per_batch as f64
            * (standard(&plant.outputs) - standard(&plant.inputs))
                .max(0.10 * standard(&plant.outputs))
    }

    pub(crate) fn commissioned_orders(&self, center: &str, good: &str) -> (f64, f64) {
        let node = &self.local[center];
        let [retail, pending] = node.funded_household_orders(good);
        let materials = node.material_turnover.get(good).copied().unwrap_or_default();
        let requested = node.input_orders.get(good).copied().unwrap_or_default();
        let turnover = retail + materials + node.paid_order_rate(good) + node.goods[good].exports;
        let open = pending + (requested - materials).max(0.)
            + node.export_bids.get(good).copied().unwrap_or_default();
        (turnover, open)
    }

    pub(crate) fn commissioning_shortfall(&self, center: &str, good: &str) -> f64 {
        let (turnover, open) = self.commissioned_orders(center, good);
        let committed = self.industrial_output_milli.get(center).and_then(|goods| goods.get(good))
            .copied().unwrap_or_default() as f64 / 1000.;
        // Other factories in the same catchment may already have committed
        // output. Unfilled bids are still distinct from warehouse inventory.
        (turnover + open - committed).max(0.)
    }

    pub(crate) fn industrial_input_price(&self, center: &str, good: &str) -> f64 {
        self.local[center].goods[good].input_price()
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
        self.process_industrial_materials_with_wages(plant,center,prior,capacity,crew,10_000,true,ledger,minute)
    }
    pub(crate) fn process_industrial_materials_with_wages(&mut self,plant:&IndustrialPlant,center:&str,
        prior:i64,capacity:i64,crew:i64,wage_bp:u16,operating:bool,ledger:&mut crate::formal_ledger::Ledger,minute:i64)->std::io::Result<i64> {
        let wages = self.industrial_wage_bill(plant, center, crew, wage_bp);
        let commission = (self.last_settlement_hour > 0 && self.local.contains_key(center)).then(|| {
            plant.outputs.iter().map(|(good, qty)| {
                (1000. * self.commissioning_shortfall(center, good) / *qty as f64).ceil() as i64
            }).max().unwrap_or_default()
        });
        let Some(market) = self.markets.get_mut(&plant.polity) else {
            return Ok(0);
        };
        // The local wholesaler finances commissioned batches. Material purchases
        // return to its producers; the value added funds wages and proprietor income.
        let local = self.local.get(center);
        let stock = |good: &str| local.map_or(&market.commodities[good], |node| &node.goods[good]);
        let revenue = plant.outputs.iter()
            .map(|(good, qty)| stock(good).unit_price() * *qty as f64 / 1000.).sum::<f64>();
        let materials = plant.inputs.iter()
            .map(|(good, qty)| stock(good).input_price() * *qty as f64 / 1000.).sum::<f64>();
        let replacement_margin = revenue - materials - wages;
        if replacement_margin <= 0. {
            return Ok(0);
        }
        let available = local.map(|node| {
            (node.producer_cash - self.industrial_payroll.get(center).copied().unwrap_or(0.))
                .max(0.)
        });
        let settlement = |batches: i64| {
            let purchase = plant.inputs.iter().map(|(id, qty)| {
                let spot = (batches * qty - plant.remaining_material_milli(id, prior)).max(0);
                spot as f64 / 1000. * stock(id).input_price()
            }).sum::<f64>().round() as i64;
            let payroll = wages * batches as f64;
            let invoice = (revenue * batches as f64).round() as i64;
            let surplus = invoice - purchase - payroll.round() as i64;
            (invoice, payroll + surplus as f64, surplus)
        };
        let affordable = |mut batches: i64| {
            // Check funds for the gross commission before netting the inputs.
            while batches > 0 {
                let (invoice, cash_draw, profit) = settlement(batches);
                if profit >= 0 && available.is_none_or(|cash| (invoice as f64).max(cash_draw) <= cash) {
                    break;
                }
                batches -= 1;
            }
            batches
        };
        let mut batches = capacity.max(0).min(commission.unwrap_or(i64::MAX));
        batches = affordable(batches);
        let funded = batches;
        let orders = self.industrial_orders.entry(center.into()).or_default();
        for (good, per_batch) in &plant.inputs {
            let reserve = plant.remaining_material_milli(good, prior);
            // The opening buffer belongs to the factory. It covers today's
            // input, but withdrawing it must not hide orders until it runs dry.
            let days = self.inputs.commodities[self.inputs.indexes[good]].target_stock_days.max(1.);
            let committed = (funded * per_batch) as f64;
            let covered = reserve as f64 / days;
            let inventory = stock(good).inventory;
            let market_milli = (inventory.max(0.) * 1000.).floor() as i64;
            let order = if operating || reserve.saturating_add(market_milli) < *per_batch {
                (committed - covered).max(0.) / 1000.
            } else {
                0.
            };
            if order > 0. { orders.entry(good.clone()).or_default()[0] += order; }
            if order > 0. {
                // Reserve half the prospective margin for the factory. The other
                // half may cover freight and duties even above the local quote.
                let landed_limit = stock(good).input_price() + 500. * replacement_margin
                    / (plant.inputs.len() as f64 * *per_batch as f64);
                let bid = self.industrial_bids.entry(center.to_owned()).or_default()
                    .entry(good.clone()).or_insert(IndustrialBid { units_per_day: 0., landed_limit });
                bid.units_per_day += order;
                bid.landed_limit = bid.landed_limit.min(landed_limit);
            }
            batches = batches.min(reserve.saturating_add(market_milli) / per_batch);
        }
        // A smaller material-constrained batch can use more prepaid stock per
        // unit, so recompute its net payout instead of assuming cash scales linearly.
        batches = affordable(batches);
        // A stopped firm can seek one funded restart lot. Only its normal AI
        // review may authorize production; the materials must actually arrive.
        if !operating { return Ok(0); }
        let (_, _, surplus) = settlement(batches);
        if batches == 0
            || plant
                .outputs
                .keys()
                .any(|id| !market.commodities.contains_key(id))
        {
            return Ok(0);
        }
        if local.is_some() {
            let market_account = format!("account:market_receipts:{}", market.id);
            let firm = plant.account();
            let reference = plant.production_payment_reference(minute);
            // The producer pool acts as both supplier and payroll agent.
            // Net the firm's spot-material invoice and wage bill against the
            // wholesale sale. Its operating surplus belongs to the legal firm.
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
    fn paid_orders_reopen_production_and_publish_input_demand_before_stockout() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let (plant, _) = world.industrial_plants()
            .find(|(plant, _)| plant.firm() == "firm:amoskeag").unwrap();
        let mut economy = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(), world.population().totals(),
        );
        let unit = &plant.polity;
        let center = economy.markets[unit].id.clone();
        economy.open_local(std::iter::once((center.as_str(), unit.as_str(), world.population().totals()[unit])));
        economy.last_settlement_hour = 24;
        economy.set_test_local_inventory(&center, "cotton_cloth", 1.);
        let failed = economy.credit_purchase(unit, &center, "cotton_cloth", 1000, |_| {
            Err(std::io::Error::other("declined invoice"))
        });
        assert!(failed.is_err());
        economy.local.get_mut(&center).unwrap().roll_paid_orders();
        assert_eq!(economy.local[&center].paid_order_rate("cotton_cloth"), 0.);

        let buyer = "person:factory_test_buyer";
        let mut ledger = crate::formal_ledger::Ledger::initialize_people([(buyer, 10_000)]).unwrap();
        let seller = plant.firm();
        ledger.open_firm(&seller, &plant.account(), 0).unwrap();
        economy.credit_purchase(unit, &center, "cotton_cloth", 1000, |amount| {
            ledger.buy_from_market(buyer, &center, "paid_factory_order", amount, 0)
        }).unwrap();
        economy.local.get_mut(&center).unwrap().roll_paid_orders();
        // The legacy stock target is full, but this paid order can still
        // commission a replacement batch.
        let paid = economy.local[&center].paid_order_rate("cotton_cloth");
        let days = economy.target_stock_days("cotton_cloth").unwrap();
        economy.set_test_local_inventory(&center, "cotton_cloth", paid * days);
        let stock = economy.local[&center].goods["raw_cotton"].inventory;
        assert_eq!(economy.process_industrial_materials(
            plant, &center, 0, 1, plant.workers_per_batch, &mut ledger, 1440,
        ).unwrap(), 1);
        let [ordered, taken] = economy.industrial_orders[&center]["raw_cotton"];
        assert!(ordered > 0.);
        assert_eq!(taken, 0.);
        assert_eq!(economy.local[&center].goods["raw_cotton"].inventory, stock);
        let (cash, budget) = ledger.cash_conservation();
        assert_eq!(cash, budget);

        // The same cash and order signal never commission a losing batch.
        economy.local.get_mut(&center).unwrap().goods.get_mut("cotton_cloth").unwrap().set_price(1.);
        economy.industrial_output_milli.clear();
        let before = ledger.cash_conservation();
        let cash = economy.local[&center].producer_cash;
        assert_eq!(economy.process_industrial_materials(
            plant, &center, 1, 1, plant.workers_per_batch, &mut ledger, 2880,
        ).unwrap(), 0);
        assert_eq!(before, ledger.cash_conservation());
        assert_eq!(cash, economy.local[&center].producer_cash);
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
