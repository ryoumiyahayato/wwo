use super::*;
use crate::{
    formal_bootstrap::WorldBootstrap,
    formal_clock::MINUTES_PER_DAY,
    formal_save::{read_native_slot, write_native_slot},
};

#[test]
fn embarked_transport_guard_does_not_abort_the_remaining_daily_settlements() {
    use super::super::{
        finance::{BondOrder, BondPurpose},
        navy::{catalogue, tests::{campaign_opening, expedition_at_scale, fund, stock}, LandingTarget},
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder},
    };
    let b = campaign_opening();
    let mut w = b.create("empire_of_japan").unwrap();
    let owner = "organization:gov_british_isles_1900";
    let army = "army:ai_embarked_guard";
    fund(&mut w, owner, 100_000_000);
    stock(&mut w, "port_london", 1_000_000.);
    expedition_at_scale(&mut w, army, 1000, 5);
    let port = catalogue().unwrap().ports["port_london"].lon_lat.unwrap();
    let port_cell = MilitaryCell::at(port, 5).unwrap();
    assert_eq!(w.armies()[army].cell, port_cell);
    w.apply_diplomatic_order(DiplomaticOrder {
        id: w.next_diplomatic_order_id(), issuer: owner.into(),
        counterparty: "organization:gov_country_fra".into(), decision: DiplomaticAction::DeclareWar,
    }).unwrap();
    w.order_amphibious_landing(owner, "ai_embarked", army, "fleet:royal_home", "port_london",
        LandingTarget::Port("port_marseille".into()), true).unwrap();
    let next_day = w.clock.current_day() + 1;
    assert!(w.amphibious_landings()["ai_embarked"].arrival_day > next_day);
    w.recruit_army("army:ai_home_guard", owner, "place:london", 50, 5).unwrap();
    let district = w.armies()[army].district;
    let mut calendar = Calendar::open(&w.organization_directory, &w.sources,
        &w.administrative_opening, &w.enterprise_opening.city_models).unwrap();
    for batch in &mut calendar.days { batch.taxes.retain(|unit| unit != "british_isles_1900"); }
    calendar.days[((next_day - 1) % REVIEW_DAYS) as usize].taxes.push("british_isles_1900".into());
    // Select the controlled London rail terminal, not the embarkation harbour.
    calendar.terminals.insert(district, vec!["place:london".into()]);
    w.ai_calendar = Arc::new(calendar);
    let net = w.transport.network();
    let rail_cell = MilitaryCell::at(net.node_coordinates(net.routing_node("place:london").unwrap()).unwrap(), 5).unwrap();
    assert_ne!(rail_cell, port_cell, "the counterexample requires an actual march intention");
    assert!(!w.can_order_army_march(owner, army));
    assert!(w.order_army_march(owner, army, rail_cell).is_err());
    w.issue_government_bond(BondOrder {
        id: "ai_guard_due_tomorrow".into(), government: owner.into(),
        investor: "firm:opening_paris_workshop".into(), purpose: BondPurpose::Construction,
        principal: 100, coupon_bp: 0, period_days: 1, periods: 1,
    }).unwrap();

    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();

    assert_eq!(w.clock.current_day(), next_day);
    assert!(w.army_embarked(army));
    assert_eq!(w.armies()[army].destination, None);
    assert_eq!(w.bond_payments("ai_guard_due_tomorrow").unwrap().principal, 100);
    assert_eq!(w.private_credit().settled_day, next_day);
    assert!(w.work.booked_workers().next().is_some(), "employment must rebook after the day's shifts close");
    assert_eq!(w.armies()["army:ai_home_guard"].ordnance.last_day, Some(next_day));
    assert_eq!(w.dynamic_crises.last_day, Some(next_day));
}

#[test]
fn three_continents_review_cash_flows_and_resume_from_a_midcycle_slot() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("empire_of_japan").unwrap();
    // Use the same registration command as a named arrival. The player stays in Tokyo.
    w.register_arrival_organizations("place:new_york").unwrap();
    let cases = [("london", "british_isles_1900"), ("tokyo", "empire_of_japan"), ("new_york", "united_states_1900")];
    let lender = "account:opening_paris_workshop";
    for (city, unit) in cases {
        // Post a small opening levy so even the smallest tax base can fund a project in two cycles.
        let gov = format!("organization:gov_{unit}");
        let treasury = w.ledger.treasury_account(&gov).unwrap();
        w.macro_economy.fund_scenario_treasury(unit, &mut w.ledger, &treasury, 0, 200).unwrap();
        let id = format!("organization:opening_{city}_merchant");
        let org = w.organization(&id).unwrap();
        let firm = org.firm.clone().unwrap();
        let account = org.account.clone().unwrap();
        let good = org.goods[0].clone();
        let market = &w.macro_economy.markets()[unit];
        let market_id = market.id.clone();
        let price = w.retail_quote_at(unit, &market_id, &good, 1).unwrap().unit_centimes;
        // Cover an input purchase with a loan. Financing is excluded from operating profit.
        let quantity = (200_000 / price).max(1);
        let quote = w.retail_quote_at(unit, &market_id, &good, quantity).unwrap();
        let cost = quote.amount_centimes;
        w.ledger.transfer(&format!("loan:{city}"), lender, &account, cost, 0, "loan_issue", &id).unwrap();
        w.macro_economy
            .sell_existing_stock(unit, &market_id, quote, price, |cost| {
                w.ledger.buy_from_market(&firm, &market_id, &id, cost, 0)
            })
            .unwrap();
    }
    let managed = BTreeMap::new();
    w.advance_migrated_domains(28 * MINUTES_PER_DAY + 7, &managed).unwrap();
    for (city, _) in cases {
        let id = format!("organization:opening_{city}_merchant");
        assert!(w.enterprises.stopped.contains(&format!("firm:opening_{city}_merchant")), "{city}");
        assert!(!w.counter_open(&id));
    }
    let path = std::env::temp_dir().join(format!("wwo-ai-month-{}.json", std::process::id()));
    write_native_slot(&path, &w).unwrap();
    let loaded = read_native_slot(&path, &b);
    std::fs::remove_file(path).unwrap();
    let mut loaded = loaded.unwrap();
    assert_eq!(w.enterprises.stopped, loaded.enterprises.stopped);
    for (i, world) in [&mut w, &mut loaded].into_iter().enumerate() {
        if i == 0 {
            world.advance_migrated_domains(34 * MINUTES_PER_DAY, &managed).unwrap();
        } else {
            for _ in 0..34 {
                world.advance_migrated_domains(MINUTES_PER_DAY, &managed).unwrap();
            }
        }
        for (_, unit) in cases {
            let gov = format!("organization:gov_{unit}");
            let cash = world.ledger.default_account(&gov).unwrap();
            let receipts: Vec<_> = world.ledger.personal_receipts(&gov).collect();
            let revenues: Vec<_> = receipts.iter().filter(|r| r.incoming && r.kind == "market_levy").collect();
            let market = &world.macro_economy.markets()[unit].id;
            for r in &revenues {
                assert!(world.ledger.has_payment(
                    r.id,
                    &format!("account:market_receipts:{market}"),
                    cash.account_id,
                    r.amount,
                    "market_levy",
                    unit
                ));
            }
            let incoming: i64 = receipts.iter().filter(|r| r.incoming && matches!(r.kind, "market_levy" | "import_duty"))
                .map(|r| r.amount).sum();
            let spending: i64 = receipts.iter().filter(|r| !r.incoming).map(|r| r.amount).sum();
            assert_eq!(cash.available, incoming - spending);
            let project = receipts
                .iter()
                .find(|r| r.kind == "research" && !r.incoming)
                .unwrap_or_else(|| panic!("no funded research in {unit}, free cash {}", cash.available));
            assert!(
                world.research_progress(&gov).is_some()
                    || world.technology_unlocked(&gov, project.reference) == Some(true)
            );
        }
    }
    assert!(cases.iter().any(|(_, unit)| w
        .ledger
        .personal_receipts(&format!("organization:gov_{unit}"))
        .any(|r| r.kind == "market_levy" && r.minute > 0)));
    let snapshot = w.snapshot();
    let resumed = loaded.snapshot();
    for field in ["technology", "enterprises", "ledger", "clock"] {
        assert_eq!(snapshot[field], resumed[field], "{field}");
    }
}

#[test]
fn funded_industrial_orders_use_the_firm_or_its_government_and_resume() {
    let mut bootstrap = WorldBootstrap::load().unwrap();
    let _plan = super::super::enterprise_construction::tests::london_plan(&mut bootstrap, "ai");
    let shop = "organization:opening_london_merchant";
    let government = "organization:gov_british_isles_1900";
    for shortage in [false, true] {
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        let treasury = world.ledger.treasury_account(government).unwrap();
        let firm_account = world.organization(shop).unwrap().account.clone().unwrap();
        let payer = "account:opening_paris_workshop";
        world.macro_economy.fund_scenario_treasury("british_isles_1900", &mut world.ledger, &treasury, 0, 300).unwrap();
        world.ledger.transfer("fee:fixture", payer, &firm_account, 200, 0, "service_fee", shop).unwrap();
        let signal = Signal { offered: true, shortage, firm_price_supported: true };
        let order = world.evaluate_enterprise_at_prices(world.organization(shop).unwrap(), signal).unwrap();
        world.execute_enterprise(shop, order).unwrap();
        let project = world.construction_records().find(|p| p.project.organization == shop).unwrap().project.clone();
        assert_eq!(project.parcel.city_id, "reba:chandler:817");
        let payment = world.ledger.payment(&project.id).unwrap();
        assert_eq!(payment.amount, i64::from(project.footprint_m2));
        let market = &world.macro_economy.markets()["british_isles_1900"].id;
        let seller = format!("account:market_receipts:{market}");
        let (from, to, kind) = if shortage {
            (&treasury, &seller, "public_construction")
        } else {
            (&firm_account, &seller, "capital_equipment")
        };
        assert!(world.ledger.has_payment(&project.id, from, to, payment.amount, kind, &project.id));
        world.execute_enterprise(shop, EnterpriseOrder::Operate(false)).unwrap();
        let mut restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        assert_eq!(restored.construction_records().next().unwrap().phase(), ConstructionPhase::Suspended);
        let signal = Signal { offered: true, shortage: false, firm_price_supported: true };
        let reopen = restored.evaluate_enterprise_at_prices(restored.organization(shop).unwrap(), signal).unwrap();
        restored.execute_enterprise(shop, reopen).unwrap();
        assert_eq!(restored.construction_records().next().unwrap().phase(), ConstructionPhase::Building);
        assert!(restored.counter_open(shop));
    }
}

#[test]
fn profitable_merchant_commissions_a_registered_parcel_on_its_review_day() {
    let mut bootstrap = WorldBootstrap::load().unwrap();
    let _plan = super::super::enterprise_construction::tests::london_plan(&mut bootstrap, "policy-day");
    let shop = "organization:opening_london_merchant";
    let mut w = bootstrap.create("empire_of_japan").unwrap();
    let before =
        w.ai_calendar.days.iter().position(|batch| batch.enterprises.iter().any(|id| id == shop)).unwrap() as i64;
    w.advance_migrated_domains(before * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(w.construction_records().all(|r| r.project.organization != shop));
    let account = w.organization(shop).unwrap().account.as_ref().unwrap().clone();
    w.ledger
        .transfer(
            "fee:shop-contract",
            "account:opening_paris_workshop",
            &account,
            400,
            w.clock.snapshot().total_minutes,
            "service_fee",
            shop,
        )
        .unwrap();
    // Stock the construction supplier for the review. Other industries can
    // exhaust London's steel before even the smallest parcel can be built.
    let center = w.stock_center("british_isles_1900", "place:london");
    w.macro_economy.set_test_local_inventory(&center, "steel", 100.);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let order = w.construction_records().find(|r| r.project.organization == shop).unwrap_or_else(|| {
        let org = w.organization(shop).unwrap();
        let funds = w.ledger.default_account(org.firm.as_deref().unwrap()).unwrap().available;
        panic!("no commission on day {}: funds {funds}, footprint {:?}, steel {:?}, district {:?}",
            before + 1, w.construction_footprint(&org.place, 200, funds / 2),
            w.macro_economy.local[&center].goods["steel"], w.character_location_at(&org.place).admin_id);
    });
    assert_eq!(order.transitions[0].minute, (before + 1) * MINUTES_PER_DAY);
    assert_eq!(order.phase(), ConstructionPhase::Building);
    assert_eq!(w.ledger.payment(&order.project.id).unwrap().amount, i64::from(order.project.footprint_m2));
}

#[test]
fn a_booked_shift_produces_only_while_the_factory_operates() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut running = bootstrap.create("country_fra").unwrap();
    let mut paused = bootstrap.create("country_fra").unwrap();
    let company = "organization:opening_paris_bakery";
    let firm = "firm:opening_paris_bakery";
    let site = "site:opening_paris_bakery:paris";
    let batches = |world: &InitialWorld| world.snapshot()["enterprises"]["sites"][site]["batches"].as_i64().unwrap();
    let order = paused.evaluate_enterprise(paused.organization(company).unwrap()).unwrap();
    assert!(matches!(order, EnterpriseOrder::Operate(false)));
    paused.execute_enterprise(company, order).unwrap();
    for world in [&mut running, &mut paused] {
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.completed_firm_work(firm, 1).unwrap().len(), 1);
    }
    assert_eq!((batches(&running), batches(&paused)), (1, 0));
    paused.execute_enterprise(company, EnterpriseOrder::Operate(true)).unwrap();
    paused.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(batches(&paused) > 0);
}

#[test]
#[ignore = "manual matched four-week review timing"]
fn wave7_review_timing() {
    let mut bootstrap = super::super::bulk_trade::tests::three_continent_bootstrap();
    bootstrap.ai_calendar = Arc::new(Calendar::open(&bootstrap.organization_directory, &bootstrap.world,
        &bootstrap.administrative_opening, &bootstrap.enterprise_opening.city_models).unwrap());
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    world.advance_migrated_domains(2 * REVIEW_DAYS * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let mut elapsed = Vec::new();
    for _ in 0..REVIEW_DAYS {
        world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        let start = std::time::Instant::now();
        world.review_ai_day().unwrap();
        elapsed.push(start.elapsed().as_micros());
    }
    elapsed.sort();
    println!("wave7 28 batches: total_us={} median_us={} p95_us={}",
        elapsed.iter().sum::<u128>(), elapsed[elapsed.len()/2], elapsed[26]);
}
