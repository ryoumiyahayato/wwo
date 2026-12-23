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
        // Closing stock already includes today's harvest, mill output and arrivals,
        // net of inputs and sales. Rations are off the shelf but still edible.
        // Compare whole baskets: a substitution must not count both the replaced
        // staple's reference ration and the substitute's observed demand.
        let mut demand = 0.;
        let mut reference = 0.;
        let mut cost = 0.;
        let mut baseline = 0.;
        let mut reference_cost = 0.;
        let mut reference_base = 0.;
        for c in &self.inputs.commodities {
            let energy = local::energy(&c.commodity_id) * f64::from(c.unit_mass_kg);
            if energy == 0. {
                continue;
            }
            let row = &node.goods[&c.commodity_id];
            calories += (row.inventory + node.seasonal.private(&c.commodity_id)
                + node.relief_food.get(&c.commodity_id).copied().unwrap_or(0.))
                * energy;
            let normal = c.base_daily_units_per_million * node.residents_served / 1_000_000.;
            let quote = row.unit_price();
            let base = c.base_price_centimes as f64;
            demand += row.demanded * energy;
            cost += row.demanded * quote;
            baseline += row.demanded * base;
            reference += normal * energy;
            reference_cost += normal * quote;
            reference_base += normal * base;
        }
        // A collapse in purchasing power must not extend apparent stock cover.
        // Fill only the missing calories at the reference mix, including day zero.
        if demand < reference {
            let missing = (reference - demand) / reference;
            cost += missing * reference_cost;
            baseline += missing * reference_base;
            demand = reference;
        }
        if demand <= 0. || baseline <= 0. {
            return (0., 0);
        }
        (
            calories / demand,
            (cost / baseline * BASIS_POINTS as f64) as u32,
        )
    }
    /// Return one funded lot for the next distribution. Price and shelf stock
    /// are live; famine status itself is neither stock nor purchasing power.
    pub(crate) fn famine_relief_lot(&self, center: &str, free_cash: i64) -> Option<(String, i64)> {
        let node = self.local.get(center)?;
        let consolidated = self.markets.get(&node.unit)?;
        let budget = free_cash.min(MAX_AMOUNT.saturating_sub(node.receipts_due));
        if budget <= 0 { return None; }
        let underfed = (1. - node.nutrition).clamp(0., 1.);
        self.inputs.commodities.iter().filter_map(|g| {
            let good = &g.commodity_id;
            let kcal = local::energy(good) * f64::from(g.unit_mass_kg);
            if kcal <= 0. { return None; }
            let stock = node.goods.get(good)?;
            let stored = node.relief_food.get(good).copied().unwrap_or(0.);
            let normal = g.base_daily_units_per_million * node.residents_served / 1_000_000.;
            let short = stock.unmet.max(normal * underfed) - stored;
            let shelf = stock.inventory.min(consolidated.commodities.get(good)?.inventory);
            let affordable = i128::from(budget) * 1000 * i128::from(PRICE_SCALE)
                / i128::from(stock.ask_ticks());
            let milli = ((short.min(shelf).max(0.) * 1000.).floor() as i64)
                .min(affordable.min(1_000_000_000) as i64);
            if milli <= 0 { return None; }
            let (_, invoice) = self.credit_spot_quote(&node.unit, center, good, milli).ok()?;
            (invoice > 0 && invoice <= budget).then_some((kcal * milli as f64, good, milli))
        }).max_by(|a,b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(a.1)))
            .map(|(_, good, milli)| (good.clone(), milli))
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
        let quantity = milli as f64 / 1000.;
        if !stored.is_finite() || stored < 0. || stored + quantity > MAX_AMOUNT as f64 / 1000. {
            return Err(invalid("relief storage capacity exceeded"));
        }
        // Validate both books before the payment callback. Only floating-point
        // dust at the last withdrawal can be clamped away.
        let available = self
            .markets
            .get(unit)
            .and_then(|m| m.commodities.get(good))
            .ok_or_else(|| invalid("missing relief market"))?
            .inventory;
        if !available.is_finite() || available + QUANTITY_EPSILON < quantity {
            return Err(invalid("relief exceeds consolidated inventory"));
        }
        if requisition {
            #[cfg(test)]
            l1_split_ledger::mutation(Some(center), good, l1_split_ledger::Kind::TransferOut,
                quantity, self.local[center].goods[good].inventory);
            // Transfer private stock into a public ration store. No fictitious sale or income.
            self.local
                .get_mut(center)
                .unwrap()
                .goods
                .get_mut(good)
                .unwrap()
                .inventory -= quantity;
            let aggregate = self
                .markets
                .get_mut(unit)
                .unwrap()
                .commodities
                .get_mut(good)
                .unwrap();
            aggregate.inventory = (aggregate.inventory - quantity).max(0.);
            self.stock_revision += 1;
        } else {
            self.credit_purchase(unit, center, good, milli, pay)?;
            // The spot leg is already observed. Relief stays in the same warehouse.
            #[cfg(test)]
            {
                soak::stock_transfer(good, quantity);
                l1_split_ledger::reclassify_spot(center, good, quantity);
                l1_split_ledger::post(Some(center), good, l1_split_ledger::Kind::TransferOut, quantity);
            }
        }
        #[cfg(test)]
        l1_split_ledger::mutation(Some(center), good, l1_split_ledger::Kind::TransferIn,
            quantity, stored);
        *self
            .local
            .get_mut(center)
            .unwrap()
            .relief_food
            .entry(good.into())
            .or_default() += quantity;
        Ok(if requisition { 0 } else { amount })
    }
    pub(crate) fn set_crisis_caps(&mut self, caps: &BTreeMap<(&str, &str), i64>) -> bool {
        // A covered sale executes at the lower ask. Unsold stock and
        // unregulated transactions retain the prevailing market quote.
        let mut changed = false;
        for node in self.local.values_mut() {
            for (good, stock) in &mut node.goods {
                let cap = caps.get(&(node.unit.as_str(), good.as_str())).copied();
                if stock.ask_cap_centimes != cap {
                    stock.ask_cap_centimes = cap;
                    changed = true;
                }
            }
        }
        if changed { self.stock_revision += 1; }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::formal_bootstrap::{dynamic_crises::CrisisKind, WorldBootstrap};
    use resources::{Catchment, CatchmentSlots, ResourceDay, ResourceOpening};

    const UNIT: &str = "german_empire";
    const BUYER: &str = "firm:market_buyer";
    const PEOPLE: u64 = 3000;

    // Isolate one catchment. Keep the live catalogue, recipes, resource ceilings,
    // settlement, household wallets, ledger and price clearing. Only opening
    // stocks, harvest deliveries, the household basket and available shifts are scenario inputs.
    fn market() -> MacroEconomy {
        let country = CountryInputs {
            income: 2200,
            confidence: 10_000,
            agriculture: 100,
            industry: 100,
            minerals: [70; 5],
        };
        let inputs = MarketInputs::load(BTreeMap::from([(UNIT.into(), country)])).unwrap();
        let mut economy =
            MacroEconomy::initialize(Arc::new(inputs), &BTreeMap::from([(UNIT.into(), PEOPLE)]));
        economy.open_local(std::iter::once(("local", UNIT, PEOPLE)));
        economy
    }

    struct Scenario {
        economy: MacroEconomy,
        slots: CatchmentSlots,
        clock: GameClock,
        transport: Operations,
        ledger: Ledger,
    }

    impl Scenario {
        fn new(resource: &str) -> Self {
            let economy = market();
            let registry = serde_json::from_str(include_str!(
                "../../../../data/world_map/historical/admin_id_registry.json"
            ))
            .unwrap();
            let opening = ResourceOpening::load(&economy.inputs, &registry).unwrap();
            let i = economy.inputs.indexes[resource];
            let districts = opening
                .districts
                .values()
                .filter(|slot| slot.polity == UNIT && slot.supports_working_capacity(i, 1))
                .cloned()
                .collect::<Vec<_>>();
            let slots = Arc::new(Catchment::from(districts));
            assert!(slots.produces(i));
            let bootstrap = WorldBootstrap::load().unwrap();
            let transport =
                Operations::restore(bootstrap.sources(), 0, Default::default()).unwrap();
            let mut ledger = Ledger::initialize_people([]).unwrap();
            ledger
                .open_firm(BUYER, "account:market_buyer", 10_000)
                .unwrap();
            Self {
                economy,
                slots,
                clock: GameClock::default(),
                transport,
                ledger,
            }
        }

        fn conserved(&self) {
            let (cash, budget) = self.ledger.cash_conservation();
            assert_eq!(cash - budget, 0, "day {}", self.clock.current_day());
            assert_eq!(budget, 10_000);
        }

        fn settle(
            &mut self,
            operating: bool,
            wheat_milli: i64,
            industry: f64,
            basket: BTreeMap<&'static str, f64>,
        ) {
            self.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
            self.conserved();
            self.economy
                .begin_settlement(
                    self.clock,
                    &BTreeMap::from([(UNIT.into(), PEOPLE)]),
                    &BTreeMap::new(),
                    &mut self.transport,
                    &mut self.ledger,
                )
                .unwrap();
            self.conserved();
            let resources = ResourceDay::new(
                self.clock.current_day() - 1, &self.slots, PEOPLE * 8, 1., &BTreeMap::new(), |_| operating,
            );
            // A harvest is a physical delivery. Reducing labor cost alone
            // cannot create a surplus above the market's order ceiling.
            if wheat_milli > 0 {
                let method = crate::tech_pm::catalog().method("farm_wheat").unwrap();
                let tons = wheat_milli as f64 / 1000.;
                let lots = wheat_milli as f64 / f64::from(method.outputs_milli["wheat"]);
                let price = self.economy.local["local"].goods["wheat"].unit_price();
                self.economy.industrial_hours.insert("local".into(), lots * method.daily_hours() as f64);
                self.economy.industrial_payroll.insert("local".into(), 0.72 * tons * price);
                self.economy.industrial_output_milli.entry("local".into()).or_default()
                    .insert("wheat".into(), wheat_milli);
            }
            let inputs = LocalInputs {
                people: PEOPLE as f64,
                classes: [1., 0., 0., 0., 0.],
                reserved_household_cash: [0.; 5],
                hours: PEOPLE as f64 * 8.,
                resources,
                basket,
                technology: Productivity {
                    industry_crisis: industry,
                    ..Default::default()
                },
            };
            self.economy
                .finish_settlement(self.clock, &BTreeMap::from([("local".into(), inputs)]))
                .unwrap();
            self.conserved();
            let national = &self.economy.markets[UNIT];
            let audit = national.wholesale_reserve_audit.unwrap();
            assert_eq!(
                audit.opening + audit.inflow - audit.rebate - audit.working_capital,
                audit.closing
            );
            for (good, row) in &self.economy.local["local"].goods {
                assert!(row.inventory >= 0.);
                assert_eq!(row.inventory, national.commodities[good].inventory);
            }
        }
    }

    #[test]
    fn substituted_staples_keep_their_actual_calories_and_fractional_ask() {
        let mut economy = market();
        let node = economy.local.get_mut("local").unwrap();
        for (good, stock) in &mut node.goods {
            if local::energy(good) > 0. {
                stock.inventory = 0.;
            }
        }
        // A wheat-only basket larger than the population floor fully replaces
        // the catalogue mix. A rounded ask of 162 would cross 13,500 bp.
        let wheat = node.goods.get_mut("wheat").unwrap();
        wheat.inventory = 20.;
        wheat.demanded = 10.;
        wheat.set_price(161.75);
        assert_eq!(economy.crisis_food_metrics("local"), (2., 13_479));
    }

    #[test]
    fn inconsistent_stock_rejects_relief_before_payment_or_requisition() {
        let mut economy = market();
        economy
            .markets
            .get_mut(UNIT)
            .unwrap()
            .commodities
            .get_mut("wheat")
            .unwrap()
            .inventory = 0.;
        let before = economy.crisis_food_metrics("local");
        let revision = economy.stock_revision();
        for requisition in [false, true] {
            assert!(economy
                .procure_crisis_relief(UNIT, "local", "wheat", 1000, requisition, |_| panic!(
                    "unavailable stock must never be invoiced"
                ))
                .is_err());
        }
        assert_eq!(economy.stock_revision(), revision);
        assert_eq!(economy.crisis_food_metrics("local"), before);
    }

    #[test]
    fn harvest_failure_draws_down_stock_then_surplus_clears_at_market_quotes() {
        let mut s = Scenario::new("wheat");
        // Begin August 18. The 14-day shortage ends on August 31, leaving
        // September through November for the existing 90-day harvest scenario.
        let opening_day = 229;
        s.clock.advance_minutes(opening_day * MINUTES_PER_DAY).unwrap();
        s.transport.advance(s.clock.snapshot().total_minutes);
        s.economy.last_settlement_hour = s.clock.current_hour();
        // Oilseed pressing otherwise supplies real substitute calories during the crop failure.
        s.economy.set_test_local_inventory("local", "oilseeds", 0.);
        for good in [
            "bread",
            "flour",
            "maize",
            "rice",
            "rye",
            "potatoes",
            "vegetable_oil",
            "pulses",
        ] {
            s.economy.set_test_local_inventory("local", good, 0.);
        }
        s.economy.set_test_local_inventory("local", "wheat", 2.);
        let market = s.economy.markets[UNIT].id.clone();
        let before = s.economy.crisis_food_metrics("local");
        let paid = s
            .economy
            .procure_crisis_relief(UNIT, "local", "wheat", 500, false, |amount| {
                s.ledger
                    .buy_from_market(BUYER, &market, "relief", amount, 0)
            })
            .unwrap();
        assert_eq!(s.ledger.market_cash(&market), paid);
        assert!(paid > 0);
        assert_eq!(before, s.economy.crisis_food_metrics("local"));
        s.conserved();

        let (entry, recovery, _) = CrisisKind::Famine.timing();
        let basket = || BTreeMap::from([("wheat", 1.)]);
        let base = s.economy.crisis_base_price("wheat").unwrap() as f64;
        let mut stressed = 0;
        for _ in 0..14 {
            s.settle(false, 0, 0., basket());
            let node = &s.economy.local["local"];
            let row = node.goods["wheat"];
            assert_eq!(row.produced, 0.);
            if s.clock.current_day() == opening_day + 1 {
                let loss = node.warehouse.as_ref().unwrap().last_day.lost_units["wheat"];
                assert!(loss > 0. && (row.inventory + row.consumed + loss - 2.).abs() < 1e-8);
                // The shelf checkout trades whole milli-units after the free ration.
                assert!((row.consumed - 1.).abs() < 0.001);
                assert!(node.relief_food.is_empty());
            }
            let (days, price) = s.economy.crisis_food_metrics("local");
            if node.nutrition < 0.8 || (days < 2. && price >= 13_500) {
                stressed += 1;
            } else {
                stressed = 0;
            }
        }
        let trough = s.economy.local["local"].goods["wheat"];
        assert!(stressed >= entry, "stressed={stressed}, wheat={trough:?}");
        assert!(trough.unmet > 0. && trough.inventory < 0.001 && trough.unit_price() > base);
        let mut healthy = 0;
        let mut previous = trough;
        // Allow a quarter for prices to clear after the four-week bumper crop.
        let mut peak_stock = 0_f64;
        for day in 1..=90 {
            // At one tonne of daily demand, 28 days of 2.2 t deliveries
            // exceed the 30-day warehouse target by 3.6 t.
            s.settle(true, if day <= 28 { 2_200 } else { 0 }, 0., basket());
            let node = &s.economy.local["local"];
            let row = node.goods["wheat"];
            peak_stock = peak_stock.max(row.inventory);
            let loss = node.warehouse.as_ref().unwrap().last_day.lost_units.get("wheat").copied().unwrap_or(0.);
            assert!(
                (previous.inventory + row.produced - row.consumed - loss - row.inventory).abs() < 1e-8
            );
            assert!(row.unit_price() >= previous.unit_price() * 0.96 - 1e-6);
            if day == 1 {
                assert!(row.produced > row.consumed && row.inventory > 0.);
                // A positive shelf is still below the restock target. Paid
                // withdrawals confirm a bid even after a net delivery.
                assert!(row.price_ticks() > trough.price_ticks());
                assert!(row.unit_price() <= trough.unit_price() * 1.06 + 1e-6);
            } else if day == 28 {
                // Check the markdown while fresh deliveries still exceed sales
                // and stock covers the target. Later withdrawals can bid again.
                let target = s.economy.target_stock_days("wheat").unwrap();
                assert!(row.produced > row.consumed && row.inventory > row.consumed * target);
                assert!(row.price_ticks() < previous.price_ticks(), "prior={previous:?}, glut={row:?}");
            }
            let (days, price) = s.economy.crisis_food_metrics("local");
            if node.nutrition >= 0.8 && days >= 4. && price <= 12_000 {
                healthy += 1;
            } else {
                healthy = 0;
            }
            previous = row;
        }
        assert!(
            healthy >= recovery,
            "healthy={healthy}, closing={previous:?}"
        );
        assert!(previous.unit_price() <= base * 1.2 + 1e-6, "closing={previous:?}");
        assert!(previous.inventory < peak_stock && previous.unmet == 0.);
    }

    #[test]
    fn timber_shortage_stops_sawmills_and_capacity_recovers_only_with_inputs() {
        let mut s = Scenario::new("timber");
        s.economy.set_test_local_inventory("local", "timber", 0.);
        s.economy.set_test_local_inventory("local", "lumber", 0.);
        let opening = s.economy.local["local"].goods.clone();
        for day in 1..=6 {
            s.economy
                .local
                .get_mut("local")
                .unwrap()
                .set_test_factory_order("lumber", 1.);
            s.settle(
                day >= 5,
                0,
                if day == 5 { -1. } else { 0. },
                BTreeMap::new(),
            );
            let node = &s.economy.local["local"];
            let wood = node.goods["timber"];
            let boards = node.goods["lumber"];
            if day <= 4 {
                assert!(node.input_orders["timber"] > 0.);
                assert!(wood.unit_price() > opening["timber"].unit_price());
                assert!(boards.unit_price() > opening["lumber"].unit_price());
            }
            if day <= 5 {
                assert_eq!(boards.produced, 0.);
                assert_eq!(boards.inventory, 0.);
            } else {
                assert!(wood.produced > 0. && boards.produced > 0.);
                let used = node.material_turnover["timber"];
                assert!((wood.produced - used - wood.inventory).abs() < 1e-8);
                assert!((used * 0.75 - boards.produced).abs() < 1e-8);
            }
        }
        s.economy
            .local
            .get_mut("local")
            .unwrap()
            .export_bids
            .clear();
        let peak = s.economy.local["local"].goods["lumber"];
        s.settle(true, 0, 0., BTreeMap::new());
        let closing = s.economy.local["local"].goods["lumber"];
        assert_eq!(closing.produced, 0.);
        let loss = s.economy.warehouse("local").unwrap().last_day.lost_units["lumber"];
        assert!(loss > 0.);
        assert_eq!(closing.inventory, peak.inventory - loss);
        // Storage loss is neither a funded order nor new supply.
        assert_eq!(closing.price_ticks(), peak.price_ticks());
        let market = s.economy.markets[UNIT].id.clone();
        let minute = s.clock.snapshot().total_minutes;
        let (_, paid) = s
            .economy
            .credit_purchase(UNIT, "local", "lumber", 500, |amount| {
                s.ledger
                    .buy_from_market(BUYER, &market, "sawn-wood", amount, minute)
            })
            .unwrap();
        assert_eq!(paid, closing.quote(500).unwrap());
        assert_eq!(s.ledger.market_cash(&market), paid);
        assert_eq!(
            s.economy.local["local"].goods["lumber"].inventory,
            closing.inventory - 0.5
        );
        s.conserved();
        s.settle(true, 0, 0., BTreeMap::new());
        assert_eq!(s.ledger.market_cash(&market), 0);
        assert_eq!(s.economy.local["local"].receipts_due, 0);
    }

    #[test]
    fn crisis_cap_changes_the_executable_fractional_price() {
        let mut economy = market();
        economy.open_local([("local", UNIT, 1000), ("peer", UNIT, 2000)].into_iter());
        let stock = economy
            .local
            .get_mut("local")
            .unwrap()
            .goods
            .get_mut("coal")
            .unwrap();
        stock.set_price(100.25);
        assert_eq!(stock.price_centimes, 100);
        assert_eq!(stock.quote(1000).unwrap(), 101);
        let benchmark = economy.markets[UNIT].commodities["coal"].price_centimes;
        let caps = BTreeMap::from([((UNIT, "coal"), 100)]);
        assert!(economy.set_crisis_caps(&caps));
        assert_eq!(
            economy.local["local"].goods["coal"].quote(1000).unwrap(),
            100
        );
        assert_eq!(economy.local["local"].goods["coal"].unit_price(), 100.25);
        assert_eq!(economy.markets[UNIT].commodities["coal"].price_centimes, benchmark);
        assert_eq!(economy.local["peer"].goods["coal"].quote(1000).unwrap(), 85);
        let revision = economy.stock_revision();
        assert!(!economy.set_crisis_caps(&caps));
        assert_eq!(economy.stock_revision(), revision);
        let (_, invoice) = economy.credit_purchase(UNIT, "local", "coal", 1000, |cost| {
            assert_eq!(cost, 100);
            Ok(())
        }).unwrap();
        assert_eq!(invoice, 100);
        economy.close_trade_day(1);
        let bar = economy.daily_trades(MarketScope::Local("local"), "coal")[0].1.unwrap();
        assert_eq!((bar.close, bar.volume), (100., 1.));
        assert!(economy.set_crisis_caps(&BTreeMap::new()));
        assert_eq!(economy.local["local"].goods["coal"].quote(1000).unwrap(), 101);
    }
}
