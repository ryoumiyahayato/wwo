use super::{IndustrialBid, MacroEconomy};
use crate::formal_enterprise::IndustrialPlant;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StopReason {
    NoFundedDemand,
    MissingMaterials,
    NegativeMargin,
    ZeroMargin,
    InsufficientWorkingCash,
    InsufficientLabor,
    NegativeRoundedSurplus,
    OperatorStopped,
    InactiveOperator,
    Removed,
    CreditSuspension,
    Contested,
    CapacityLimit,
    ResourceLimit,
    Strike,
    MissingMarket,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialShortfall {
    pub good: String,
    pub required_milli: i64,
    pub reserve_milli: i64,
    pub local_milli: i64,
}

/// One-batch observations at dispatch, before market clearing changes prices and balances.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct PlantAssessment {
    pub center: String,
    pub crew: i64,
    pub labor_batches: i64,
    /// None when the opening shift bypasses the commission gate.
    pub commissioned_batches: Option<i64>,
    pub missing_materials: Vec<MaterialShortfall>,
    pub replacement_margin: f64,
    pub available_cash: Option<f64>,
    pub required_cash: f64,
    pub rounded_surplus: i64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct StoppedPlantAttribution {
    pub day: i64,
    /// The binding gate. Other simultaneous shortfalls remain measurable in assessment.
    pub reason: StopReason,
    /// None for sites excluded before a market quote was taken.
    pub assessment: Option<PlantAssessment>,
}

pub(crate) enum IndustrialRun {
    Produced(i64),
    Stopped(StopReason, Option<PlantAssessment>),
}

pub(crate) struct ShiftCapacity {
    pub batches: i64,
    pub crew: i64,
    pub labor_batches: i64,
    pub blocked_by: Option<StopReason>,
}

impl ShiftCapacity {
    pub fn limit(&mut self, limit: i64, reason: StopReason) {
        if self.batches > 0 && limit <= 0 {
            self.blocked_by = Some(reason);
        }
        self.batches = self.batches.min(limit);
    }
}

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

    // book_trade pays the carrier outside the retail book. Use that turnover
    // once at the paying catchment, including trips completed before dispatch
    // of the next shift. It predicts orders, never credits the producer till.
    fn paid_carriage_units(&self, center: &str, good: &str) -> f64 {
        if good != "freight_service" { return 0.; }
        let node = &self.local[center];
        let fares = self.fulfillable_shipments().chain(&self.last_arrivals)
            .filter(|s| s.dispatch_hour == self.last_settlement_hour && s.destination == node.unit)
            .filter(|s| self.receiving_market(s) == center)
            .filter_map(|s| s.carriage.as_ref())
            .map(|c| c.fare_centimes as f64)
            .sum::<f64>();
        fares / node.goods[good].unit_price()
    }

    pub(crate) fn commissioned_orders(&self, center: &str, good: &str) -> (f64, f64) {
        let node = &self.local[center];
        let [retail, pending] = node.funded_household_orders(good);
        let materials = node.material_turnover.get(good).copied().unwrap_or_default();
        let requested = node.input_orders.get(good).copied().unwrap_or_default();
        let turnover = retail + materials + node.paid_order_rate(good) + node.goods[good].exports
            + self.paid_carriage_units(center, good);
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
        let shift = ShiftCapacity { batches: capacity, crew, labor_batches: capacity, blocked_by: None };
        Ok(match self.process_industrial_materials_with_wages(plant, center, prior, shift, 10_000, true, ledger, minute)? {
            IndustrialRun::Produced(batches) => batches,
            IndustrialRun::Stopped(..) => 0,
        })
    }
    pub(crate) fn process_industrial_materials_with_wages(
        &mut self,
        plant: &IndustrialPlant,
        center: &str,
        prior: i64,
        shift: ShiftCapacity,
        wage_bp: u16,
        operating: bool,
        ledger: &mut crate::formal_ledger::Ledger,
        minute: i64,
    ) -> std::io::Result<IndustrialRun> {
        let crew = shift.crew;
        let wages = self.industrial_wage_bill(plant, center, crew, wage_bp);
        let commission = (self.last_settlement_hour > 0 && self.local.contains_key(center)).then(|| {
            plant.outputs.iter().map(|(good, qty)| {
                (1000. * self.commissioning_shortfall(center, good) / *qty as f64).ceil() as i64
            }).max().unwrap_or_default()
        });
        let Some(market) = self.markets.get_mut(&plant.polity) else {
            return Ok(IndustrialRun::Stopped(StopReason::MissingMarket, None));
        };
        // The local wholesaler finances commissioned batches. Material purchases
        // return to its producers; the value added funds wages and proprietor income.
        let local = self.local.get(center);
        let stock = |good: &str| local.map_or(&market.commodities[good], |node| &node.goods[good]);
        let market_stock_milli = |good: &str| (stock(good).inventory.max(0.) * 1000.).floor() as i64;
        let revenue = plant.outputs.iter()
            .map(|(good, qty)| stock(good).unit_price() * *qty as f64 / 1000.).sum::<f64>();
        let materials = plant.inputs.iter()
            .map(|(good, qty)| stock(good).input_price() * *qty as f64 / 1000.).sum::<f64>();
        let replacement_margin = revenue - materials - wages;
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
        // Evaluate evidence lazily only for zero output. Include simultaneous
        // constraints even when the first rejection precludes placing bids.
        let stopped = |reason| {
            let (invoice, draw, rounded_surplus) = settlement(1);
            let missing_materials = plant.inputs.iter().filter_map(|(good, &required_milli)| {
                let reserve_milli = plant.remaining_material_milli(good, prior);
                let local_milli = market_stock_milli(good);
                (reserve_milli.saturating_add(local_milli) < required_milli).then(|| MaterialShortfall {
                    good: good.clone(), required_milli, reserve_milli, local_milli,
                })
            }).collect();
            let assessment = PlantAssessment {
                center: center.to_owned(), crew, labor_batches: shift.labor_batches,
                commissioned_batches: commission, missing_materials, replacement_margin,
                available_cash: available, required_cash: (invoice as f64).max(draw), rounded_surplus,
            };
            let reason = if operating { shift.blocked_by.unwrap_or(reason) } else { StopReason::OperatorStopped };
            IndustrialRun::Stopped(reason, Some(assessment))
        };
        if replacement_margin <= 0. {
            return Ok(stopped(if replacement_margin < 0. { StopReason::NegativeMargin } else { StopReason::ZeroMargin }));
        }
        let mut rejected = None;
        let mut affordable = |mut batches: i64| {
            // Check funds for the gross commission before netting the inputs.
            while batches > 0 {
                let (invoice, cash_draw, profit) = settlement(batches);
                if profit >= 0 && available.is_none_or(|cash| (invoice as f64).max(cash_draw) <= cash) {
                    break;
                }
                if batches == 1 {
                    rejected = Some(if profit < 0 {
                        StopReason::NegativeRoundedSurplus
                    } else {
                        StopReason::InsufficientWorkingCash
                    });
                }
                batches -= 1;
            }
            batches
        };
        let mut batches = shift.batches.max(0).min(commission.unwrap_or(i64::MAX));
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
            let market_milli = market_stock_milli(good);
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
        if !operating { return Ok(stopped(StopReason::OperatorStopped)); }
        if batches == 0 {
            let reason = if let Some(reason) = rejected {
                reason
            } else if shift.batches <= 0 {
                StopReason::CapacityLimit
            } else if commission == Some(0) {
                StopReason::NoFundedDemand
            } else {
                debug_assert!(funded > 0);
                StopReason::MissingMaterials
            };
            return Ok(stopped(reason));
        }
        let (_, _, surplus) = settlement(batches);
        if plant.outputs.keys().any(|id| !market.commodities.contains_key(id)) {
            return Ok(stopped(StopReason::MissingMarket));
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
        Ok(IndustrialRun::Produced(batches))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    impl MacroEconomy {
        pub(crate) fn settled_trade_milli(&self) -> (i64, i64) {
            let mut retail = 0;
            let mut materials = 0.;
            for market in self.local.values() {
                for good in market.goods.keys() {
                    retail += (market.funded_household_orders(good)[0] * 1000.).round() as i64;
                }
                materials += market.material_turnover.values().sum::<f64>();
            }
            (retail, (materials * 1000.).round() as i64)
        }

        // Check the live books during headless dispatch. A later comparison would
        // see other plants' withdrawals and the next market's prices and bids.
        pub(crate) fn assert_stop_quote(&self, plant: &IndustrialPlant, prior: i64, wage_bp: u16, q: &PlantAssessment) {
            let Some(node) = self.local.get(&q.center) else {
                assert!(q.available_cash.is_none() && q.commissioned_batches.is_none());
                return;
            };
            let reserved = self.industrial_payroll.get(&q.center).copied().unwrap_or_default();
            assert_eq!(q.available_cash, Some((node.producer_cash - reserved).max(0.)));
            let mut orders = 0;
            let mut sale = 0.;
            for (good, &qty) in &plant.outputs {
                let [filled, pending] = node.funded_household_orders(good);
                let taken = node.material_turnover.get(good).copied().unwrap_or_default();
                let requested = node.input_orders.get(good).copied().unwrap_or_default();
                let paid = filled + taken + node.paid_order_rate(good) + node.goods[good].exports
                    + self.paid_carriage_units(&q.center, good);
                let open = pending + (requested - taken).max(0.) + node.export_bids.get(good).copied().unwrap_or_default();
                let committed = self.industrial_output_milli.get(&q.center).and_then(|rows| rows.get(good))
                    .copied().unwrap_or_default() as f64 / 1000.;
                orders = orders.max(((paid + open - committed).max(0.) * 1000. / qty as f64).ceil() as i64);
                sale += node.goods[good].unit_price() * qty as f64 / 1000.;
            }
            assert_eq!(q.commissioned_batches, (self.last_settlement_hour > 0).then_some(orders));
            let mut replacement = 0.;
            let mut purchase = 0.;
            let mut missing = q.missing_materials.iter();
            for (good, &qty) in &plant.inputs {
                let stock = node.goods[good];
                let reserve = plant.remaining_material_milli(good, prior);
                let local = (stock.inventory.max(0.) * 1000.).floor() as i64;
                if reserve.saturating_add(local) < qty {
                    let row = missing.next().unwrap();
                    assert_eq!(&row.good, good);
                    assert_eq!((row.required_milli, row.reserve_milli, row.local_milli), (qty, reserve, local));
                }
                replacement += stock.input_price() * qty as f64 / 1000.;
                purchase += (qty - reserve).max(0) as f64 / 1000. * stock.input_price();
            }
            assert!(missing.next().is_none());
            let wage = self.industrial_wage_bill(plant, &q.center, q.crew, wage_bp);
            assert_eq!(q.replacement_margin, sale - replacement - wage);
            let surplus = sale.round() as i64 - purchase.round() as i64 - wage.round() as i64;
            assert_eq!(q.rounded_surplus, surplus);
            assert_eq!(q.required_cash, sale.round().max(wage + surplus as f64));
        }
    }

    #[test]
    fn stopped_plant_attribution_distinguishes_overlapping_constraints() {
        use StopReason::*;
        let world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        let (plant, _) = world.industrial_plants().find(|(p, _)| p.firm() == "firm:amoskeag").unwrap();
        let mut market = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(), world.population().totals(),
        );
        let unit = &plant.polity;
        let center = market.markets[unit].id.clone();
        market.open_local(std::iter::once((center.as_str(), unit.as_str(), world.population().totals()[unit])));
        market.last_settlement_hour = 24;
        market.set_test_local_inventory(&center, "raw_cotton", 0.);
        let mut ledger = crate::formal_ledger::Ledger::initialize_people(std::iter::empty()).unwrap();
        let before = ledger.cash_conservation();
        let mut check = |market: &mut MacroEconomy, expected, workers| {
            let mut shift = ShiftCapacity {
                batches: 1, crew: plant.workers_per_batch, labor_batches: workers, blocked_by: None,
            };
            shift.limit(workers, InsufficientLabor);
            let result = market.process_industrial_materials_with_wages(
                plant, &center, 100, shift, 10_000, true, &mut ledger, 2880,
            ).unwrap();
            let IndustrialRun::Stopped(reason, Some(q)) = result else { panic!("expected a stopped shift") };
            assert_eq!(reason, expected);
            market.assert_stop_quote(plant, 100, 10_000, &q);
            assert!(q.missing_materials.iter().any(|row| row.good == "raw_cotton"));
            assert_eq!(ledger.cash_conservation(), before);
        };
        check(&mut market, NoFundedDemand, 1);
        market.local.get_mut(&center).unwrap().set_test_factory_order("cotton_cloth", 1.);
        check(&mut market, InsufficientLabor, 0);
        check(&mut market, MissingMaterials, 1);
        market.industrial_payroll.insert(center.clone(), market.local[&center].producer_cash);
        check(&mut market, InsufficientWorkingCash, 1);
        market.local.get_mut(&center).unwrap().goods.get_mut("cotton_cloth").unwrap().set_price(1.);
        check(&mut market, NegativeMargin, 1);
    }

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
