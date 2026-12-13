//! Four-week *consumption*, not another strategic stockpile. Only a settled
//! spot invoice creates an order. The saved treasury receipts are also the
//! replay cursor, so existing slots require no new field or opening balance.
use super::*;
use crate::transport::NodeKind;

const PREFIX: &str = "state_upkeep:";

#[derive(Default)]
struct ServiceLoad {
    soldiers: i64,
    fleet_tonnes: i64,
    rail_km: i64,
    ports: i64,
    towns: i64,
}

impl ServiceLoad {
    // Simulation assumptions, in thousandths of each catalogue unit per review.
    // Fleet tonnage proxies service costs, not a new population or troop count.
    // Field issues, ship fuel and construction are paid separately by their domains.
    fn priority(&self) -> [(&'static str, i64); 9] {
        let service = self.soldiers.saturating_add(self.fleet_tonnes / 20);
        let works = self.rail_km + 100 * self.ports + 25 * self.towns;
        [
            ("preserved_food", service),
            ("clothing", service / 10),
            ("coal", works * 2),
            ("steel", works / 2),
            ("lumber", works + 25 * self.towns),
            ("cement", works + 50 * self.ports),
            ("railway_equipment", self.rail_km / 20),
            ("small_arms", service / 100),
            ("ammunition", service / 100),
        ]
    }
}

impl InitialWorld {
    fn service_load(&self, owner: &str, area: &Assessment) -> ServiceLoad {
        // Attribute national transport estimates in the same proportions as
        // customs. Disputed or unknown shares do not accrue to the other owners.
        let (share, total) = if area.districts.is_empty() {
            let shares = self.customs_shares(&area.unit, None);
            (
                shares.get(&Some(owner.into())).copied().unwrap_or(0),
                shares.values().sum::<i64>().max(1),
            )
        } else {
            let controlled = area.districts.iter().filter(|&&id| {
                self.administration().get(id).is_some_and(|s| {
                    !s.contested && s.controlling_government_org_id.as_deref() == Some(owner)
                })
            });
            (controlled.count() as i64, area.districts.len() as i64)
        };
        let network = self.transport.network();
        let stats = network.domestic_statistics(&area.unit);
        let mut towns = 0;
        let mut unlocated = 0;
        for node in network.nodes().filter(|n| {
            n.kind == NodeKind::City && network.unit_at(&n.id) == Some(area.unit.as_str())
        }) {
            if let Some(&id) = self.administrative_opening.places.get(&node.id) {
                if self.administration().get(id).is_some_and(|s| {
                    !s.contested && s.controlling_government_org_id.as_deref() == Some(owner)
                }) {
                    towns += 1;
                }
            } else {
                unlocated += 1;
            }
        }
        let count = |sum: i64, n: u64| sum.saturating_add(n.min(MAX_AMOUNT as u64) as i64);
        ServiceLoad {
            soldiers: self
                .armies()
                .values()
                .filter(|a| a.organization == owner)
                .map(|a| a.strength)
                .fold(0, count),
            fleet_tonnes: self
                .naval_fleets()
                .values()
                .filter(|f| f.government == owner && f.integrity_bp > 0)
                .map(|f| f.ships.tonnage())
                .fold(0, count),
            rail_km: stats.map_or(0, |s| i64::from(s.rail_route_km)) * share / total,
            ports: stats.map_or(0, |s| s.gateway_ports.len() as i64) * share / total,
            towns: towns + unlocated * share / total,
        }
    }

    pub(in crate::formal_bootstrap::ai) fn settle_state_upkeep(
        &mut self,
        owner: &str,
        area: &Assessment,
        districts: &[AdminId],
    ) -> io::Result<i64> {
        if self.active_opponent(owner).is_some() {
            return Ok(0);
        }
        let free = self.discretionary_cash(owner);
        if free <= 0 {
            return Ok(0);
        }

        let unit = area.unit.as_str();
        let now = self.clock.snapshot().total_minutes;
        let since = now - REVIEW_DAYS * MINUTES_PER_DAY;
        let mut taxes = 0_i64;
        let mut subsidies = 0_i64;
        let mut spent = 0_i64;
        let mut covered = BTreeSet::new();
        for r in self
            .ledger
            .personal_receipts(owner)
            .take_while(|r| r.minute > since)
        {
            if r.incoming {
                if matches!(r.kind, "market_levy" | "import_duty")
                    && !r.id.starts_with("official-support-opening:")
                {
                    taxes = taxes.saturating_add(r.amount);
                }
            } else if r.kind == "production_subsidy" {
                subsidies = subsidies.saturating_add(r.amount);
            } else if r.id.starts_with(PREFIX) {
                // Only local infrastructure is charged separately in each tax
                // jurisdiction. The same treasury never buys for its forces twice.
                if r.reference.split(':').next() == Some(unit) {
                    return Ok(0);
                }
                spent = spent.saturating_add(r.amount);
                covered.insert(r.id.rsplit(':').next().unwrap().to_owned());
            } else if r.id.starts_with("public_stock:") {
                // A funded replacement line in the existing surplus review
                // pre-empts the same discretionary purchase this cycle.
                covered.insert(r.id.rsplit(':').next().unwrap().to_owned());
            }
        }

        // Protect holds, debt service, wages, military commitments and mandated
        // production before discretionary upkeep. Do not recycle bond principal.
        let outstanding = self.government_bonds(owner).fold(0_i64, |sum, bond| {
            let paid = self.bond_payments(&bond.id).map_or(0, |p| p.principal);
            sum.saturating_add((bond.principal - paid).max(0))
        });
        let available = self
            .ledger
            .default_account(owner)
            .map_or(0, |a| a.available);
        let room = free
            .min(available - outstanding)
            .saturating_sub(subsidies.max(self.supply_subsidy_reserve(owner)))
            .max(0);
        // Simulation policy: up to a third of receipts or an eighth of
        // uncommitted savings per cycle. Neither is an additional source of cash.
        let ceiling = (taxes / 3).max(room.saturating_add(spent) / 8);
        let budget = room.min(ceiling.saturating_sub(spent)).max(0);
        if budget == 0 {
            return Ok(0);
        }

        let centers = self.procurement_centers(owner, unit, districts);
        if centers.is_empty() {
            return Ok(0);
        }
        let market = self.macro_economy.markets()[unit].id.clone();
        let payer = self.ledger.treasury_account(owner)?;
        let seller = format!("account:market_receipts:{market}");
        let mut left = budget;
        for (good, target) in self.service_load(owner, area).priority() {
            if left == 0 {
                break;
            }
            if target <= 0
                || (matches!(
                    good,
                    "preserved_food" | "clothing" | "small_arms" | "ammunition"
                ) && covered.contains(good))
            {
                continue;
            }
            let Some(row) = self.macro_economy.markets()[unit].commodities.get(good) else {
                continue;
            };
            let national = row.inventory;
            if !national.is_finite() || national <= 0. {
                continue;
            }
            let receipts = self
                .ledger
                .default_account(&market)
                .filter(|a| a.account_id == seller)
                .map_or(0, |a| a.cash);
            let cap = left.min(MAX_AMOUNT - receipts);
            // One receipt per line: prefer a full lot, then the cheapest
            // exact quote, then the stable market ID. Never round up stock.
            let offer = centers
                .iter()
                .filter_map(|(_, center)| {
                    let node = &self.macro_economy.local[center];
                    let stock = node.goods.get(good)?;
                    if !stock.inventory.is_finite() || stock.price_centimes <= 0 {
                        return None;
                    }
                    let ticks = stock.price_ticks();
                    let on_hand = (stock.inventory.min(national) * 1000.).floor() as i64;
                    let milli = affordable_lot(
                        cap.min(MAX_AMOUNT - node.receipts_due),
                        ticks,
                        target.min(on_hand),
                    );
                    if milli <= 0 || milli as f64 / 1000. > stock.inventory.min(national) {
                        return None;
                    }
                    Some((std::cmp::Reverse(milli), ticks, center))
                })
                .min();
            let Some((std::cmp::Reverse(milli), ticks, center)) = offer else {
                continue;
            };
            let id = format!("{PREFIX}{owner}:{}:{unit}:{good}", self.clock.current_day());
            if self.ledger.payment(&id).is_some() {
                continue;
            }
            let reference = format!("{unit}:{milli}:{ticks}:{center}");
            self.ledger.ensure_market_seller(&market)?;
            let ledger = &mut self.ledger;
            // credit_purchase posts the paid order, both inventory withdrawals
            // and the producer payable only after a successful treasury debit.
            let (_, paid) =
                self.macro_economy
                    .credit_purchase(unit, center, good, milli, |amount| {
                        if amount > cap {
                            return Err(invalid("state upkeep exceeds appropriation"));
                        }
                        ledger.transfer(&id, &payer, &seller, amount, now, "purchase", &reference)
                    })?;
            left -= paid;
        }
        Ok(budget - left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::bulk_trade::tests::three_continent_bootstrap;

    const UNIT: &str = "empire_of_japan";
    const TOKYO: &str = "place:tokyo";

    fn fund(world: &mut InitialWorld, unit: &str, owner: &str) -> io::Result<String> {
        let payer = world.ledger.treasury_account(owner)?;
        world
            .macro_economy
            .remit_levy(unit, &mut world.ledger, &payer, 0, 10_000)?;
        Ok(payer)
    }

    fn conserved(world: &InitialWorld, before: (i128, i128)) {
        let (cash, authorized) = world.ledger.cash_conservation();
        assert_eq!(cash - authorized, 0);
        assert_eq!((cash, authorized), before);
    }

    #[test]
    fn no_load_creates_no_order_and_each_driver_has_a_separate_effect() {
        let basket = |load: ServiceLoad| BTreeMap::from(load.priority());
        assert!(basket(ServiceLoad::default()).values().all(|&n| n == 0));
        let land = basket(ServiceLoad {
            soldiers: 2_000,
            ..Default::default()
        });
        let fleet = basket(ServiceLoad {
            fleet_tonnes: 40_000,
            ..Default::default()
        });
        assert_eq!(land, fleet);
        for good in ["small_arms", "ammunition", "clothing", "preserved_food"] {
            assert!(land[good] > 0);
        }
        assert_eq!(land["steel"], 0);
        let rail = basket(ServiceLoad {
            rail_km: 200,
            ..Default::default()
        });
        let port = basket(ServiceLoad {
            ports: 2,
            ..Default::default()
        });
        let town = basket(ServiceLoad {
            towns: 8,
            ..Default::default()
        });
        assert!(rail["railway_equipment"] > 0);
        assert_eq!(town["railway_equipment"], 0);
        assert!(town["lumber"] > rail["lumber"]);
        assert!(port["cement"] > rail["cement"]);
        for line in [rail, port, town] {
            assert!(line["coal"] > 0 && line["steel"] > 0);
            assert_eq!(line["ammunition"], 0);
        }
    }

    #[test]
    fn three_continents_pay_local_sellers_once_and_resume_native_slots() -> io::Result<()> {
        let bootstrap = three_continent_bootstrap();
        // A slot with no upkeep history requires no migration or opening grant.
        let opening = bootstrap.create("country_fra")?.snapshot();
        let mut world = bootstrap.restore_native(serde_json::from_value(opening)?)?;
        world.refresh_administrative_markets();
        let calendar = Arc::clone(&world.ai_calendar);
        let cases = [
            (TOKYO, UNIT),
            ("place:berlin", "german_empire"),
            ("place:new_york", "united_states_1900"),
        ];
        // Settle all three levies before measuring procurement. A market short
        // of cash converts its own gold; check that separate leg explicitly.
        for (_, unit) in cases {
            let owner = &calendar.jurisdictions[unit].opening[0];
            let market = &world.macro_economy.markets()[unit];
            let id = market.id.clone();
            let gold = market.gold_reserve_units;
            let till = world.ledger.market_cash(&id);
            let treasury = world.ledger.default_account(owner).map_or(0, |a| a.cash);
            let (cash, authorized) = world.ledger.cash_conservation();
            let count = world.ledger.monetary_vouchers().len();
            let payer = fund(&mut world, unit, owner)?;
            let converted = world.ledger.market_cash(&id) + 10_000 - till;
            assert!((0..=10_000).contains(&converted));
            assert_eq!(
                world.ledger.default_account(owner).unwrap().cash,
                treasury + 10_000
            );
            assert_eq!(
                world.macro_economy.markets()[unit].gold_reserve_units,
                gold - converted as f64
            );
            let added = &world.ledger.monetary_vouchers()[count..];
            assert_eq!(added.len(), usize::from(converted > 0));
            if converted > 0 {
                assert_eq!(
                    added[0].id,
                    format!("issuance:reserve_conversion:{id}:levy:{unit}:{payer}:0")
                );
                assert_eq!(added[0].amount, converted);
                assert_eq!(
                    added[0].kind,
                    crate::formal_ledger::MonetaryVoucherKind::CurrencyIssuance
                );
            }
            let conversion = i128::from(converted);
            conserved(&world, (cash + conversion, authorized + conversion));
        }
        let before = world.ledger.cash_conservation();
        let vouchers = world.ledger.monetary_vouchers().len();
        let mut purchases = Vec::new();
        for (place, unit) in cases {
            let area = &calendar.jurisdictions[unit];
            let owner = &area.opening[0];
            let district = world.administrative_opening.places[place];
            let center = world.stock_center(unit, place);
            let payer = world.ledger.treasury_account(owner)?;
            let market = world.macro_economy.markets()[unit].id.clone();
            let seller = format!("account:market_receipts:{market}");
            let mut invoices = Vec::new();
            let mut expected = 0;
            for (good, target) in world.service_load(owner, area).priority() {
                assert!(target > 0, "{unit} {good}");
                world
                    .macro_economy
                    .set_test_local_inventory(&center, good, 0.125);
                let node = world.macro_economy.local.get_mut(&center).unwrap();
                node.goods.get_mut(good).unwrap().set_price(121.5);
                let ticks = node.goods[good].price_ticks();
                let milli = target.min(125);
                let (_, bill) = world
                    .macro_economy
                    .credit_spot_quote(unit, &center, good, milli)?;
                expected += bill;
                let stock = world.macro_economy.markets()[unit].commodities[good].inventory;
                invoices.push((good, milli, ticks, bill, stock));
            }
            let cash = world.ledger.default_account(owner).unwrap().cash;
            let till = world.ledger.market_cash(&market);
            let due = world.macro_economy.local[&center].receipts_due;
            assert_eq!(
                world.settle_state_upkeep(owner, area, &[district, district])?,
                expected,
                "{unit}"
            );
            assert_eq!(world.settle_state_upkeep(owner, area, &[district])?, 0);
            assert_eq!(
                cash - world.ledger.default_account(owner).unwrap().cash,
                expected
            );
            assert_eq!(world.ledger.market_cash(&market) - till, expected);
            assert_eq!(
                world.macro_economy.local[&center].receipts_due - due,
                expected
            );
            for (good, milli, ticks, bill, stock) in invoices {
                let quantity = milli as f64 / 1000.;
                let local = world.macro_economy.local[&center].goods[good].inventory;
                let national = world.macro_economy.markets()[unit].commodities[good].inventory;
                assert!((0.125 - local - quantity).abs() < 1e-10);
                assert!((stock - national - quantity).abs() < 1e-8);
                assert!(world.ledger.has_payment(
                    &format!("{PREFIX}{owner}:0:{unit}:{good}"),
                    &payer,
                    &seller,
                    bill,
                    "purchase",
                    &format!("{unit}:{milli}:{ticks}:{center}")
                ));
                assert_eq!(world.government_stock_milli(owner, good), 0);
            }
            assert_eq!(world.ledger.monetary_vouchers().len(), vouchers);
            conserved(&world, before);
            purchases.push((unit, district, center));
        }
        let mut restored = bootstrap.restore_native(serde_json::from_value(world.snapshot())?)?;
        restored.refresh_administrative_markets();
        for (unit, district, center) in purchases {
            let area = &calendar.jurisdictions[unit];
            let owner = &area.opening[0];
            assert_eq!(restored.settle_state_upkeep(owner, area, &[district])?, 0);
            assert_eq!(
                restored.ledger.default_account(owner).unwrap().cash,
                world.ledger.default_account(owner).unwrap().cash
            );
            let market = &world.macro_economy.markets()[unit];
            assert_eq!(
                restored.ledger.market_cash(&market.id),
                world.ledger.market_cash(&market.id)
            );
            let node = &restored.macro_economy.local[&center];
            assert_eq!(
                node.receipts_due,
                world.macro_economy.local[&center].receipts_due
            );
            assert_eq!(node.goods["preserved_food"].inventory, 0.);
            for (good, _) in world.service_load(owner, area).priority() {
                assert_eq!(
                    node.goods[good].inventory,
                    world.macro_economy.local[&center].goods[good].inventory
                );
                assert_eq!(
                    restored.macro_economy.markets()[unit].commodities[good].inventory,
                    market.commodities[good].inventory
                );
            }
        }
        assert_eq!(
            restored.ledger.monetary_vouchers(),
            world.ledger.monetary_vouchers()
        );
        conserved(&restored, before);
        Ok(())
    }

    #[test]
    fn holds_block_orders_then_six_centimes_only_buy_the_first_fraction() -> io::Result<()> {
        let mut world = three_continent_bootstrap().create("country_fra")?;
        world.refresh_administrative_markets();
        let calendar = Arc::clone(&world.ai_calendar);
        let area = &calendar.jurisdictions[UNIT];
        let owner = &area.opening[0];
        let district = world.administrative_opening.places[TOKYO];
        let center = world.stock_center(UNIT, TOKYO);
        let payer = fund(&mut world, UNIT, owner)?;
        for good in ["preserved_food", "clothing"] {
            world
                .macro_economy
                .set_test_local_inventory(&center, good, 1.);
            world
                .macro_economy
                .local
                .get_mut(&center)
                .unwrap()
                .goods
                .get_mut(good)
                .unwrap()
                .set_price(9.5);
        }
        let before = world.ledger.cash_conservation();
        let free = world.discretionary_cash(owner) - world.supply_subsidy_reserve(owner);
        assert!(free > 6);
        let cash = world.ledger.default_account(owner).unwrap().cash;
        let revision = world.macro_economy.stock_revision();
        world.ledger.reserve("committed", &payer, free)?;
        assert_eq!(world.settle_state_upkeep(owner, area, &[district])?, 0);
        assert_eq!(world.macro_economy.stock_revision(), revision);
        world.ledger.release("committed", 6)?;
        assert_eq!(world.settle_state_upkeep(owner, area, &[district])?, 6);
        let account = world.ledger.default_account(owner).unwrap();
        assert_eq!((account.cash, account.reserved), (cash - 6, free - 6));
        let node = &world.macro_economy.local[&center];
        assert!((node.goods["preserved_food"].inventory - 0.369).abs() < 1e-10);
        assert_eq!(node.goods["clothing"].inventory, 1.);
        assert_eq!(world.macro_economy.stock_revision(), revision + 1);
        conserved(&world, before);
        Ok(())
    }

    #[test]
    fn no_stock_no_demand_and_existing_public_orders_are_not_repeated() -> io::Result<()> {
        let mut world = three_continent_bootstrap().create("country_fra")?;
        world.refresh_administrative_markets();
        let calendar = Arc::clone(&world.ai_calendar);
        let area = &calendar.jurisdictions[UNIT];
        let owner = &area.opening[0];
        let district = world.administrative_opening.places[TOKYO];
        let center = world.stock_center(UNIT, TOKYO);
        fund(&mut world, UNIT, owner)?;
        let before = world.ledger.cash_conservation();
        for (good, _) in world.service_load(owner, area).priority() {
            world
                .macro_economy
                .set_test_local_inventory(&center, good, 0.);
        }
        let revision = world.macro_economy.stock_revision();
        assert_eq!(world.settle_state_upkeep(owner, area, &[district])?, 0);
        assert_eq!(world.macro_economy.stock_revision(), revision);
        for good in ["small_arms", "ammunition"] {
            world
                .macro_economy
                .set_test_local_inventory(&center, good, 10.);
            world
                .macro_economy
                .local
                .get_mut(&center)
                .unwrap()
                .goods
                .get_mut(good)
                .unwrap()
                .set_price(100.);
        }
        world.procure_government_stores(owner, UNIT, &[district], 300)?;
        let cash = world.ledger.default_account(owner).unwrap().cash;
        let revision = world.macro_economy.stock_revision();
        assert_eq!(world.settle_state_upkeep(owner, area, &[district])?, 0);
        assert_eq!(world.ledger.default_account(owner).unwrap().cash, cash);
        assert_eq!(world.macro_economy.stock_revision(), revision);
        for good in ["small_arms", "ammunition"] {
            assert_eq!(world.government_stock_milli(owner, good), 1_000);
            assert_eq!(world.macro_economy.local[&center].goods[good].inventory, 9.);
        }
        conserved(&world, before);
        Ok(())
    }

    #[test]
    fn player_treasury_pays_upkeep_without_ai_policy_or_personal_spending() -> io::Result<()> {
        let mut world = three_continent_bootstrap().create_sovereign(UNIT)?;
        world.refresh_administrative_markets();
        let calendar = Arc::clone(&world.ai_calendar);
        let area = &calendar.jurisdictions[UNIT];
        let owner = &area.opening[0];
        assert!(world.player_directs(owner));
        let rates = world.tax_rates(owner);
        let wallet = world.ledger.default_account(&world.player).map(|a| a.cash);
        let center = world.stock_center(UNIT, TOKYO);
        let first = calendar
            .days
            .iter()
            .position(|d| d.taxes.iter().any(|u| u == UNIT))
            .unwrap() as i64
            + 1;
        fund(&mut world, UNIT, owner)?;
        world.clock.advance_minutes(first * MINUTES_PER_DAY)?;
        world
            .macro_economy
            .set_test_local_inventory(&center, "preserved_food", 1.);
        world
            .macro_economy
            .local
            .get_mut(&center)
            .unwrap()
            .goods
            .get_mut("preserved_food")
            .unwrap()
            .set_price(1.);
        let before = world.ledger.cash_conservation();
        world.review_ai_day()?;
        assert!(world
            .ledger
            .payment(&format!("{PREFIX}{owner}:{first}:{UNIT}:preserved_food"))
            .is_some());
        assert_eq!(world.tax_rates(owner), rates);
        assert_eq!(
            world.ledger.default_account(&world.player).map(|a| a.cash),
            wallet
        );

        // After the receipt window expires, savings still fund a new lot
        // without booking another levy or making an AI tax decision.
        world.clock.advance_minutes(REVIEW_DAYS * MINUTES_PER_DAY)?;
        world
            .macro_economy
            .set_test_local_inventory(&center, "preserved_food", 1.);
        let district = world.administrative_opening.places[TOKYO];
        assert!(world.settle_state_upkeep(owner, area, &[district])? > 0);
        conserved(&world, before);
        Ok(())
    }

    #[test]
    fn tax_calendar_renews_peace_orders_only_after_four_weeks() -> io::Result<()> {
        let mut world = three_continent_bootstrap().create("country_fra")?;
        world.refresh_administrative_markets();
        let calendar = Arc::clone(&world.ai_calendar);
        let area = &calendar.jurisdictions[UNIT];
        let owner = &area.opening[0];
        let center = world.stock_center(UNIT, TOKYO);
        let first = calendar
            .days
            .iter()
            .position(|d| d.taxes.iter().any(|u| u == UNIT))
            .unwrap() as i64
            + 1;
        fund(&mut world, UNIT, owner)?;
        let before = world.ledger.cash_conservation();
        for day in [first, first + REVIEW_DAYS] {
            world
                .clock
                .advance_minutes((day - world.clock.current_day()) * MINUTES_PER_DAY)?;
            world
                .macro_economy
                .set_test_local_inventory(&center, "preserved_food", 1.);
            world
                .macro_economy
                .local
                .get_mut(&center)
                .unwrap()
                .goods
                .get_mut("preserved_food")
                .unwrap()
                .set_price(1.);
            world.review_ai_day()?;
            let id = format!("{PREFIX}{owner}:{day}:{UNIT}:preserved_food");
            assert!(world.ledger.payment(&id).is_some(), "{id}");
            assert_eq!(world.settle_state_upkeep(owner, area, &area.districts)?, 0);
            conserved(&world, before);
        }
        Ok(())
    }
}
