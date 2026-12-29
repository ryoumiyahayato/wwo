use super::*;
use crate::formal_bootstrap::{bulk_trade::tests::three_continent_bootstrap, WorldBootstrap};

fn fund(world: &mut InitialWorld, unit: &str, owner: &str) -> io::Result<String> {
    let treasury = world.ledger.treasury_account(owner)?;
    world.macro_economy.fund_scenario_treasury(unit, &mut world.ledger, &treasury, 0, 10_000)?;
    Ok(treasury)
}

fn conserved(world: &InitialWorld) {
    let (cash, authorized) = world.ledger.cash_conservation();
    assert_eq!(cash - authorized, 0);
}

#[test]
fn allocation_treasury_priority_manual_target_and_live_receipt() -> io::Result<()> {
    use crate::formal_bootstrap::allocation::{AllocationChange as Change,AllocationPhase,Priority,Satisfaction};
    let b=three_continent_bootstrap();
    let mut w=b.create("country_fra")?;
    w.refresh_administrative_markets();
    let unit="empire_of_japan";
    let owner=w.ai_calendar.jurisdictions[unit].opening[0].clone();
    let place="place:tokyo";
    let district=w.administrative_opening.places[place];
    let center=w.stock_center(unit,place);
    let payer=fund(&mut w,unit,&owner)?;
    for good in STORES {
        w.macro_economy.set_test_local_inventory(&center,good,10.);
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(100.);
    }
    let full=w.public_store_target(&owner,unit,"paper");
    w.apply_player_allocation(&owner,Change::Target("paper".into(),Some(Satisfaction::Low)))?;
    w.apply_allocation(&owner,Change::Target("paper".into(),Some(Satisfaction::High)))?;
    assert_eq!(w.public_store_target(&owner,unit,"paper"),full/4);
    w.apply_player_allocation(&owner,Change::Priority("paper".into(),Priority::First))?;
    let before=w.allocation_view(&owner)?.active;
    w.apply_player_allocation(&owner,Change::Start("paper".into()))?;
    let serial=w.allocation_serial(&owner,"paper").unwrap();
    assert_eq!(w.allocation_view(&owner)?.active,before+1);
    let free=w.ledger.default_account(&owner).unwrap().available;
    w.ledger.reserve("allocation_treasury_hold",&payer,free-5)?;
    w.procure_government_stores(&owner,unit,&[district],10_000)?;
    assert_eq!(w.government_stock_milli(&owner,"paper"),50);
    assert_eq!(w.government_stock_milli(&owner,"ammunition"),0);
    assert_eq!(w.government_stock_milli(&owner,"small_arms"),0);
    assert_eq!(w.ledger.default_account(&owner).unwrap().available,0);
    assert_eq!(w.allocation_phase(&owner,"paper",serial),Some(AllocationPhase::Waiting));
    w.ledger.release("allocation_treasury_hold",free-5)?;
    w.procure_government_stores(&owner,unit,&[district],10_000)?;
    assert_eq!(w.government_stock_milli(&owner,"paper"),50);
    assert_eq!(w.public_store_target(&owner,unit,"paper"),full/4);
    conserved(&w);
    let mut restored=b.restore_native(serde_json::from_value(w.snapshot())?)?;
    assert_eq!(restored.allocation_phase(&owner,"paper",serial),Some(AllocationPhase::Waiting));
    assert_eq!(restored.allocation_view(&owner)?.active,before+1);
    assert_eq!(restored.public_store_target(&owner,unit,"paper"),full/4);
    restored.apply_player_allocation(&owner,Change::Stop("paper".into()))?;
    assert_eq!(restored.allocation_phase(&owner,"paper",serial),Some(AllocationPhase::Terminated));
    assert_eq!(restored.allocation_view(&owner)?.active,before);
    conserved(&restored);
    Ok(())
}

#[test]
fn three_continents_pay_for_local_stores_and_rations_once_and_restore() -> io::Result<()> {
    let bootstrap = three_continent_bootstrap();
    let mut world = bootstrap.create("country_fra")?;
    world.refresh_administrative_markets();
    let calendar = Arc::clone(&world.ai_calendar);
    let mut purchases = Vec::new();
    for (place, unit) in [
        ("place:tokyo", "empire_of_japan"),
        ("place:berlin", "german_empire"),
        ("place:new_york", "united_states_1900"),
    ] {
        let area = &calendar.jurisdictions[unit];
        let owner = area.opening[0].clone();
        let district = world.administrative_opening.places[place];
        let center = world.stock_center(unit, place);
        let payer = fund(&mut world, unit, &owner)?;
        let market = world.macro_economy.markets()[unit].id.clone();
        let seller = format!("account:market_receipts:{market}");
        let goods = [("small_arms", 250, 121.5), ("ammunition", 500, 81.25), ("paper", 1250, 33.9)];
        let local = world.macro_economy.local.get_mut(&center).unwrap();
        local.residents_served = 100.;
        for row in local.goods.values_mut() { row.demanded = 0.; }
        local.goods.get_mut("wheat").unwrap().demanded = 2.;
        world.macro_economy.set_test_local_inventory(&center, "wheat", 8.);
        let (_, food) = world.macro_economy.credit_spot_quote(unit, &center, "wheat", 2000)?;
        let mut paid = food;
        let mut orders = Vec::new();
        for (good, milli, price) in goods {
            world.macro_economy.set_test_local_inventory(&center, good, milli as f64 / 1000.);
            let node = world.macro_economy.local.get_mut(&center).unwrap();
            node.goods.get_mut(good).unwrap().set_price(price);
            let ticks = node.goods[good].price_ticks();
            let (_, bill) = world.macro_economy.credit_spot_quote(unit, &center, good, milli)?;
            paid += bill;
            orders.push((good, milli, ticks, bill, world.macro_economy.markets()[unit].commodities[good].inventory));
        }
        let before = world.ledger.cash_conservation();
        let vouchers = world.ledger.monetary_vouchers().len();
        let cash = world.ledger.default_account(&owner).unwrap().cash;
        let sales = world.ledger.market_cash(&market);
        let due = world.macro_economy.local[&center].receipts_due;
        world.review_government(&owner, area, &[district, district])?;
        world.review_government(&owner, area, &[district])?;
        let node = &world.macro_economy.local[&center];
        for (good, milli, ticks, bill, national) in orders {
            assert_eq!(world.government_stock_milli(&owner, good), milli, "{unit} {good}");
            assert_eq!(node.goods[good].inventory, 0.);
            let remaining = world.macro_economy.markets()[unit].commodities[good].inventory;
            assert!((national - remaining - milli as f64 / 1000.).abs() < 1e-8);
            assert!(world.ledger.has_payment(&format!("public_stock:{owner}:0:{good}"), &payer,
                &seller, bill, "purchase", &format!("{unit}:{milli}:{ticks}:{center}")));
        }
        assert_eq!(node.goods["wheat"].inventory, 6.);
        assert_eq!(node.relief_food["wheat"], 2.);
        assert_eq!(node.receipts_due - due, paid);
        assert_eq!(world.ledger.default_account(&owner).unwrap().cash, cash - paid);
        assert_eq!(world.ledger.market_cash(&market) - sales, paid);
        assert_eq!(world.ledger.monetary_vouchers().len(), vouchers);
        assert_eq!(world.ledger.cash_conservation(), before);
        conserved(&world);
        purchases.push((owner, center));
    }
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot())?)?;
    for (owner, center) in purchases {
        for good in STORES {
            assert_eq!(restored.government_stock_milli(&owner, good), world.government_stock_milli(&owner, good));
            assert_eq!(restored.macro_economy.local[&center].goods[good].inventory, 0.);
        }
        assert_eq!(restored.macro_economy.local[&center].relief_food["wheat"], 2.);
    }
    conserved(&restored);
    Ok(())
}

#[test]
fn holds_official_pay_and_subsidy_leave_only_a_fractional_order() -> io::Result<()> {
    let mut world = three_continent_bootstrap().create("country_fra")?;
    world.refresh_administrative_markets();
    let calendar = Arc::clone(&world.ai_calendar);
    let (place, unit) = [("place:tokyo", "empire_of_japan"), ("place:berlin", "german_empire"),
        ("place:new_york", "united_states_1900")].into_iter().find(|(_, unit)| {
        world.official_support_reserve(&calendar.jurisdictions[*unit].opening[0], REVIEW_DAYS) > 0
    }).expect("serving cabinet");
    let area = &calendar.jurisdictions[unit];
    let owner = &area.opening[0];
    let district = world.administrative_opening.places[place];
    let center = world.stock_center(unit, place);
    let payer = fund(&mut world, unit, owner)?;
    for good in STORES {
        world.macro_economy.set_test_local_inventory(&center, good, if good == "paper" { 10. } else { 0. });
    }
    let node = world.macro_economy.local.get_mut(&center).unwrap();
    for row in node.goods.values_mut() { row.demanded = 0.; }
    node.goods.get_mut("paper").unwrap().set_price(9.5);
    let firm = world.industrial_plants().find(|(p, _)| p.polity == unit).unwrap().0.account();
    let subsidy = 1000;
    world.ledger.settle_production_subsidy(owner, &firm, &center, "protected_shift", subsidy, 0)?;
    let wages = world.official_support_reserve(owner, REVIEW_DAYS);
    assert!(wages > 0);
    let cash = world.ledger.default_account(owner).unwrap().cash;
    let held = cash - wages - subsidy;
    world.ledger.reserve("existing_commitment", &payer, held)?;
    let before = world.ledger.cash_conservation();
    world.review_government(owner, area, &[district])?;
    assert_eq!(world.ledger.default_account(owner).unwrap().cash, cash);
    assert_eq!(world.government_stock_milli(owner, "paper"), 0);
    world.ledger.release("existing_commitment", 12)?;
    world.review_government(owner, area, &[district])?;
    let treasury = world.ledger.default_account(owner).unwrap();
    assert_eq!(treasury.reserved, held - 12);
    assert_eq!(treasury.available, wages + subsidy + 6);
    assert_eq!(world.government_stock_milli(owner, "paper"), 631);
    assert!((world.macro_economy.local[&center].goods["paper"].inventory - 9.369).abs() < 1e-10);
    for good in ["small_arms", "ammunition"] {
        assert_eq!(world.government_stock_milli(owner, good), 0);
    }
    assert_eq!(world.ledger.cash_conservation(), before);
    conserved(&world);
    Ok(())
}

#[test]
fn active_supply_mandate_protects_the_first_unpaid_shift() -> io::Result<()> {
    let mut world = WorldBootstrap::load()?.create("country_fra")?;
    world.refresh_administrative_markets();
    let mut plant = world.industrial_plants().map(|(p, _)| p).find(|p| {
        p.is_market_opening() && p.polity != "country_fra" && world.supply_authority(p).is_some()
            && world.macro_economy.trade_budget(&p.polity, &world.ledger) >= 10_000
    }).unwrap().clone();
    let center = world.credit_center(&plant)?;
    // A one-batch shortage contract on a real subscribed line, before its first settlement.
    plant.inputs = BTreeMap::from([("wheat".into(), 1000)]);
    plant.outputs = BTreeMap::from([("flour".into(), 1000)]);
    plant.daily_capacity = 1;
    plant.workers_per_batch = 1;
    world.macro_economy.set_test_local_inventory(&center, "flour", 0.);
    let node = world.macro_economy.local.get_mut(&center).unwrap();
    node.input_orders.insert("flour".into(), 1.);
    node.goods.get_mut("flour").unwrap().set_price(240.);
    node.goods.get_mut("wheat").unwrap().set_price(300.);
    let policy = world.supply_mandate(&plant, &plant.organization(), &center).unwrap();
    let owner = &policy.government;
    let unit = &plant.polity;
    let treasury = fund(&mut world, unit, owner)?;
    let mut opening = crate::formal_enterprise::EnterpriseOpening::default();
    opening.industry.insert(plant.firm(), plant.clone());
    world.enterprise_opening = Arc::new(opening);
    let wage = world.macro_economy.industrial_wage_bill(&plant, &center, 1, 10_000).round() as i64;
    let reserve = (300 + wage - policy.price.round() as i64) * REVIEW_DAYS;
    assert!(reserve > 0);
    assert_eq!(world.supply_subsidy_reserve(owner), reserve);
    let excess = world.discretionary_cash(owner) - reserve;
    assert!(excess > 0);
    world.ledger.reserve("other_commitment", &treasury, excess)?;
    let before = world.ledger.default_account(owner).unwrap().cash;
    assert_eq!(world.circulate_surplus(owner, unit, &[], 0)?, 0);
    assert_eq!(world.ledger.default_account(owner).unwrap().cash, before);
    assert_eq!(world.supply_mandate(&plant, &plant.organization(), &center).unwrap().budget, reserve);
    conserved(&world);
    Ok(())
}

#[test]
fn calendar_covers_all_polities_and_reorders_after_four_weeks() -> io::Result<()> {
    let mut world = three_continent_bootstrap().create("country_fra")?;
    world.refresh_administrative_markets();
    let calendar = Arc::clone(&world.ai_calendar);
    let scheduled: Vec<_> = calendar.days.iter().flat_map(|batch| batch.taxes.iter()).collect();
    assert_eq!(scheduled.len(), 151);
    assert_eq!(scheduled.into_iter().collect::<BTreeSet<_>>(), calendar.jurisdictions.keys().collect());
    let unit = "empire_of_japan";
    let owner = &calendar.jurisdictions[unit].opening[0];
    let center = world.stock_center(unit, "place:tokyo");
    fund(&mut world, unit, owner)?;
    let first = calendar.days.iter().position(|batch| batch.taxes.iter().any(|u| u == unit)).unwrap() as i64 + 1;
    let mut previous = 0;
    for day in [first, first + REVIEW_DAYS] {
        world.clock.advance_minutes((day - world.clock.current_day()) * MINUTES_PER_DAY)?;
        world.macro_economy.set_test_local_inventory(&center, "small_arms", 1.);
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("small_arms").unwrap().set_price(100.);
        world.review_ai_day()?;
        let stored = world.government_stock_milli(owner, "small_arms");
        assert!(stored > previous, "day {day}");
        previous = stored;
        conserved(&world);
    }
    Ok(())
}
