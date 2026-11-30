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

    pub(crate) fn commodity_target_stock_days(&self, id: &str) -> Option<f64> {
        self.inputs.indexes.get(id).map(|&i| self.inputs.commodities[i].target_stock_days)
    }

    pub(crate) fn paid_investment_order_at(&self, center: &str, good: &str) -> f64 {
        self.paid_investment_orders.get(center)
            .and_then(|goods| goods.get(good)).copied().unwrap_or(0.)
    }

    /// Workers for one batch, not the whole plant or its daily capacity.
    /// Keep this identical for the actual shift and the AI's wage quotation.
    pub(crate) fn industrial_crew_per_batch(&self, plant: &IndustrialPlant,
        technology: super::Productivity, organization_bonus: f64) -> i64
    {
        let extraction = plant.inputs.is_empty();
        let crop = extraction && self.agricultural_recipe(&plant.recipe);
        let productivity = (1. + technology.efficiency)
            * if crop {
                1. + technology.crops
            } else if extraction {
                1.
            } else {
                1. + technology.industry + organization_bonus
            };
        (plant.workers_per_batch as f64 / productivity).ceil().max(1.) as i64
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
                        + self.paid_investment_orders.get(center).and_then(|goods| goods.get(id)).copied().unwrap_or(0.)
                        + node.paid_replenishment.pending_units(id);
                    // Zero-stock services still meet today's real orders. Match the
                    // background producer and AI's one-day planning window; this
                    // does not create demand or change service inventory lifetime.
                    let days = self.inputs.commodities[self.inputs.indexes[id]].target_stock_days.max(1.);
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
            let market_milli = super::local::available_milli(inventory) as i64;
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
            let mut costs = node.cost_book();
            let mut input_cost = 0.;
            for (id, qty) in &plant.inputs {
                let spot = (batches * qty - plant.remaining_material_milli(id, prior)).max(0) as f64 / 1000.;
                input_cost += costs.take_stock(id, node.goods[id].inventory, spot)?;
            }
            let weights: Vec<_> = plant.outputs.iter().map(|(id, qty)| {
                (id.clone(), batches as f64 * *qty as f64 / 1000. * node.goods[id].price_centimes as f64)
            }).collect();
            // Spot inputs are internal assets, not a second cash purchase.
            // Only the real net firm payment and subsequently paid wages add
            // new cost. Keep per-recipe allocation until the staged output lands.
            costs.stage_output(input_cost + surplus.max(0) as f64, wages * batches as f64, &weights)?;
            costs.assets()?;
            if surplus > 0 {
                // Only this net payment leaves the producer pool. The spot
                // inputs are supplied within it, and actual wages are recorded
                // later when the household payroll is paid.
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
                let local = self.local.get_mut(center).unwrap();
                local.producer_cash -= surplus as f64;
            }
            self.local.get_mut(center).unwrap().apply_cost_book(costs)?;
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
    fn industrial_crew_is_per_batch_and_applies_only_the_relevant_technology() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let economy = world.macro_economy();
        for (recipe, expected_divisor, industry, crops, organization_bonus) in [
            ("machine_works", 6, 1., 7., 1.),
            ("coal_mine", 2, 7., 7., 7.),
            ("farm_wheat", 4, 7., 1., 7.),
        ] {
            let mut plant = world.industrial_plants().find(|(p, _)| p.recipe == recipe).unwrap().0.clone();
            assert_eq!(economy.industrial_crew_per_batch(&plant, super::super::Productivity::default(), 0.),
                plant.workers_per_batch);
            let technology = super::super::Productivity {
                efficiency: 1., industry, crops, ..Default::default()
            };
            let crew = economy.industrial_crew_per_batch(&plant, technology, organization_bonus);
            assert_eq!(crew, (plant.workers_per_batch + expected_divisor - 1) / expected_divisor);
            plant.daily_capacity = 1000;
            assert_eq!(economy.industrial_crew_per_batch(&plant, technology, organization_bonus), crew,
                "more daily batches do not multiply the per-batch crew or wage quotation");
        }
    }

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
    fn zero_stock_day_services_replenish_existing_city_orders_only() {
        use crate::formal_population::households::NeedPeriod;

        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let (site, _) = world.industrial_plants()
            .find(|(plant, _)| plant.firm() == "firm:pullman").unwrap();
        let center = world.credit_center(site).unwrap();
        let residents = world.population().resident_pool(&site.labor_pool).unwrap();
        // Use the actual Chicago population basket and the catalogue power recipe.
        // There is no invented freight order or route-fee allocation in this fixture.
        let (annual_hours, needs) = world.population().market_household_inputs(
            &site.labor_pool, residents, world.clock(), 0, |_| 0,
            |good| world.macro_economy().household_catalogue_rate(good));
        let electricity = needs.iter()
            .find(|need| need.commodity_id == Some("electricity_service")).unwrap();
        assert!(matches!(electricity.period, NeedPeriod::Year));
        let daily_orders = electricity.quantity / 365.;
        let plant = IndustrialPlant::workshop_plant(7_007_002, "Daily power service fixture",
            &site.polity, &site.district, site.district_id, &site.labor_pool, "thermal_power").unwrap();
        assert!(daily_orders >= plant.outputs["electricity_service"] as f64 / 1000.);
        assert!(annual_hours as f64 / 365. >= (plant.workers_per_batch * 8) as f64);
        assert_eq!(world.macro_economy().commodity_target_stock_days("electricity_service"), Some(0.));
        let snapshot = world.snapshot();

        for (orders, supplied, expected) in [
            (0., 0., 0),
            (daily_orders, daily_orders, 0),
            (daily_orders, 0., 1),
        ] {
            let mut economy = MacroEconomy::initialize(
                world.macro_economy().inputs.clone(), world.population().totals());
            economy.local = world.macro_economy().local.clone();
            economy.last_settlement_hour = 24;
            economy.set_test_local_inventory(&center, "electricity_service", supplied);
            let local = economy.local.get_mut(&center).unwrap();
            local.goods.get_mut("electricity_service").unwrap().demanded = orders;
            local.goods.get_mut("electricity_service").unwrap().exports = 0.;
            local.input_orders.remove("electricity_service");
            local.export_bids.remove("electricity_service");
            let cash_before = local.producer_cash;
            let coal_before = local.goods["coal"].inventory;
            let coal_per_batch = plant.inputs["coal"] as f64 / 1000.;
            assert!(coal_before >= coal_per_batch, "the opening city already owns the fuel");
            assert!(cash_before >= local.goods["electricity_service"].price_centimes as f64
                * plant.outputs["electricity_service"] as f64 / 1000.);
            let aggregate_coal_before = economy.markets[&site.polity].commodities["coal"].inventory;
            let mut ledger = crate::formal_ledger::Ledger::restore(&snapshot["ledger"], true).unwrap();
            ledger.open_firm(&plant.firm(), &plant.account(), 0).unwrap();
            let ledger_before = ledger.cash_conservation().0;

            let batches = economy.process_industrial_materials(&plant, &center, 0, 1,
                plant.workers_per_batch, &mut ledger, crate::formal_clock::MINUTES_PER_DAY).unwrap();

            assert_eq!(batches, expected, "orders={orders}, already supplied={supplied}");
            let local = &economy.local[&center];
            assert!((coal_before - local.goods["coal"].inventory
                - expected as f64 * coal_per_batch).abs() < 1e-7);
            assert!((aggregate_coal_before - economy.markets[&site.polity].commodities["coal"].inventory
                - expected as f64 * coal_per_batch).abs() < 1e-7);
            assert_eq!(economy.industrial_output_milli.get(&center)
                .and_then(|goods| goods.get("electricity_service")).copied().unwrap_or(0),
                expected * plant.outputs["electricity_service"]);
            assert_eq!(economy.industrial_hours.get(&center).copied().unwrap_or(0.),
                (expected * plant.workers_per_batch * 8) as f64);
            // The daily settlement will post this staged output once. Planning
            // neither consumes electricity nor invents extra household orders.
            assert_eq!(local.goods["electricity_service"].inventory, supplied);
            assert_eq!(local.goods["electricity_service"].demanded, orders);
            let (cash, budget) = ledger.cash_conservation();
            assert_eq!(cash, budget);
            assert!((cash_before - local.producer_cash - (cash - ledger_before) as f64).abs() < 1e-7,
                "conversion into the firm's ledger cash is paid from the existing producer till");
            let firm_cash = ledger.default_account(&plant.firm()).unwrap().cash;
            assert_eq!(cash - ledger_before, i128::from(firm_cash));
            assert_eq!(firm_cash > 0, expected > 0);

            assert_eq!(local.unrecovered_production_cost, firm_cash as f64,
                "only the actual net payment to the legal firm is a producer cash cost");
            let payroll = economy.industrial_payroll.get(&center).copied().unwrap_or(0.);
            let inputs = economy.local.iter().map(|(id, node)| (id.clone(), crate::formal_macro::LocalInputs {
                resources: crate::formal_macro::resources::ResourceDay::new(
                    &std::sync::Arc::default(), 0, 1., &std::collections::BTreeMap::new(), |_| true),
                people: node.residents_served, classes: [1., 0., 0., 0., 0.],
                reserved_household_cash: [0.; 5], hours: 0., basket: std::collections::BTreeMap::new(),
                technology: crate::formal_macro::Productivity::default(),
            })).collect();
            // Complete the same real commissioned shift. Its wage is paid once
            // by the local agent; internal spot material netting is not paid again.
            economy.settle_local_markets(&inputs);
            let local = &economy.local[&center];
            assert!((local.unrecovered_production_cost - firm_cash as f64 - payroll).abs() < 1e-7);
            assert!((local.producer_cash - (cash_before - firm_cash as f64 - payroll)).abs() < 1e-7);
            assert!((local.income - payroll).abs() < 1e-7);
            let cost = local.unrecovered_production_cost;
            let cash = local.producer_cash;
            economy.settle_local_markets(&inputs);
            assert_eq!(economy.local[&center].unrecovered_production_cost, cost,
                "a later idle shift must not record the same wage or firm invoice twice");
            assert_eq!(economy.local[&center].producer_cash, cash);
        }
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
