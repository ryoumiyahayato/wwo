use super::*;
use crate::{
    formal_bootstrap::{
        bulk_trade::tests::three_continent_markets,
        enterprise_construction::tests::{industrial_plans, TestPlans},
        finance::private_credit::BankPolicy,
        WorldBootstrap,
    },
    formal_clock::MINUTES_PER_DAY,
};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, time::Instant};

const UNIT: &str = "united_states_1900";
const NY: &str = "reba:chandler:996";
const SHOP: &str = "organization:opening_new_york_merchant";

fn opening() -> (WorldBootstrap, InitialWorld, TestPlans, String, ConstructionStart) {
    let mut b = three_continent_markets(&[]);
    let plans = industrial_plans(&mut b, &[("new_york", NY, 72)]);
    let mut w = b.create("empire_of_japan").unwrap();
    w.register_arrival_organizations("place:new_york").unwrap();
    let center = w.stock_center(UNIT, "place:new_york");
    let account = w.organization(SHOP).unwrap().account.clone().unwrap();
    w.ledger
        .transfer("works-fixture", "account:opening_paris_workshop", &account, 400, 0, "service_fee", SHOP)
        .unwrap();
    for (good, price) in [
        ("cement", 125.),
        ("steel", 430.),
        ("lumber", 180.),
        ("machinery", 2600.),
        ("paper_pulp", 10.),
        ("industrial_chemicals", 10.),
        ("coal", 10.),
        ("paper", 10_000.),
    ] {
        w.macro_economy.set_test_local_inventory(&center, good, if good == "paper" { 0. } else { 1. });
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(price);
    }
    let p = ConstructionStart {
        id: "construction:works66_paper_mill__0_opening_new_york_merchant".into(),
        organization: SHOP.into(),
        kind: ConstructionKind::NewFactory,
        parcel: CityParcel { city_id: NY.into(), parcel_id: [1, 1] },
        footprint_m2: 36,
    };
    (b, w, plans, center, p)
}

fn balanced(w: &InitialWorld) {
    let (cash, authorized) = w.ledger.cash_conservation();
    assert_eq!(cash - authorized, 0);
}

#[test]
fn paid_expansion_posts_four_physical_lots_once_and_never_credits_capacity_early() {
    let (_, mut w, _plans, center, mut p) = opening();
    p.kind = ConstructionKind::Expansion;
    let firm = w.organization(SHOP).unwrap().firm.clone().unwrap();
    let old = w.ledger.default_account(&firm).unwrap().cash;
    let market = w.macro_economy.markets()[UNIT].id.clone();
    let seller = w.ledger.market_cash(&market);
    let capacity = w.industrial_plants().count();
    let lots = InitialWorld::works_inputs(36);
    let aggregate = lots.map(|(g, _)| w.macro_economy.markets()[UNIT].commodities[g].inventory);
    let before = w.ledger.cash_conservation();
    for _ in 0..2 {
        w.start_private_works(p.clone()).unwrap();
    }
    assert_eq!(w.industrial_plants().count(), capacity);
    assert_eq!(old - w.ledger.default_account(&firm).unwrap().cash, 103);
    assert_eq!(w.ledger.market_cash(&market) - seller, 103);
    for ((good, milli), stock) in lots.into_iter().zip(aggregate) {
        let q = milli as f64 / 1000.;
        assert_eq!(w.macro_economy.local[&center].goods[good].inventory, 1. - q);
        assert_eq!(w.macro_economy.markets()[UNIT].commodities[good].inventory, stock - q);
        assert!(w.ledger.payment(&format!("construction-materials:{}:{good}", p.id)).is_some());
    }
    assert_eq!(w.ledger.cash_conservation(), before);
    balanced(&w);
}

#[test]
fn unfilled_bill_and_insufficient_wallet_are_atomic() {
    let (_, mut w, _plans, center, p) = opening();
    for (good, _) in InitialWorld::works_inputs(36) {
        w.macro_economy.set_test_local_inventory(&center, good, 0.);
        let cash = w.ledger.snapshot();
        let revision = w.macro_economy.stock_revision();
        assert_eq!(w.start_private_works(p.clone()).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert!(cash == w.ledger.snapshot());
        assert_eq!(revision, w.macro_economy.stock_revision());
        assert!(w.construction_records().all(|r| r.project.id != p.id));
        w.macro_economy.set_test_local_inventory(&center, good, 1.);
    }
    let org = w.organization(SHOP).unwrap();
    let a = w.ledger.default_account(org.firm.as_ref().unwrap()).unwrap();
    let (account, amount) = (a.account_id.to_owned(), a.available);
    w.ledger.reserve("other-obligation", &account, amount - 102).unwrap();
    let old = w.ledger.snapshot();
    assert_eq!(w.start_private_works(p).unwrap_err().kind(), io::ErrorKind::WouldBlock);
    assert!(old == w.ledger.snapshot());
    balanced(&w);
}

#[test]
fn interruption_breaks_the_demand_streak_and_a_short_lot_downsizes_the_contract() {
    let (_, mut w, _plans, center, _) = opening();
    // One 35 kg subassembly is available, not two. No artificial demand is
    // added in the formal A/B test; this is a controlled order-book fixture.
    w.macro_economy.set_test_local_inventory(&center, "machinery", 0.010);
    for day in 1..=9 {
        let node = w.macro_economy.local.get_mut(&center).unwrap();
        node.set_test_factory_order("paper", if day == 4 { 0. } else { 50. });
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        let mut next = ProjectBook { day, ..Default::default() };
        let mut parcels = ReservedParcels::current(&w);
        let bids = w.private_bids(day, &parcels, &mut next);
        let paper = bids.iter().find(|b| b.plant.recipe == "paper_mill");
        assert_eq!(paper.is_some(), day == 9, "day {day}");
        if let Some(bid) = paper {
            assert_eq!(bid.bays, 2);
            assert!(w.subscribe_workshop(day, bid, &mut parcels).unwrap());
            let job = w.construction_records().find(|r| r.project.works_recipe() == Some("paper_mill")).unwrap();
            assert_eq!(job.project.footprint_m2, 36);
            assert_eq!(w.macro_economy.local[&center].goods["machinery"].inventory, 0.);
        }
        w.finance.factory_projects = next;
        balanced(&w);
    }
}

#[test]
fn native_restore_keeps_paid_recipe_streak_and_deterministic_completion() {
    let (b, mut w, _plans, center, p) = opening();
    let old = w.industrial_plants().count();
    w.start_private_works(p.clone()).unwrap();
    let mut restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    assert!(restored.ledger.snapshot() == w.ledger.snapshot());
    for world in [&mut w, &mut restored] {
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.industrial_plants().count(), old + 1);
        let r = world.construction_records().find(|r| r.project.id == p.id).unwrap();
        assert_eq!(r.phase(), ConstructionPhase::Completed);
        assert_eq!(r.economy.as_ref().unwrap().plant.recipe, "paper_mill");
        balanced(world);
    }
    assert!(w.snapshot() == restored.snapshot());
    w.finance.factory_projects.signals = vec![(center, "paper_mill".into(), "paper".into(), 1)];
    let saved = w.snapshot();
    let cold = b.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert!(saved == cold.snapshot());
    assert_eq!(cold.finance.factory_projects.signals, w.finance.factory_projects.signals);
    w.finance.factory_projects.signals[0].3 = 6;
    assert!(b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).is_err());
}

#[test]
fn negative_nav_with_nonzero_cash_releases_labor_stock_and_books_bad_debt() {
    let mut w = WorldBootstrap::load().unwrap().create(UNIT).unwrap();
    let bank = "organization:civic_us_morgan";
    let firm = "firm:carnegie_steel";
    let plant = w.enterprise_opening.industry[firm].clone();
    let id = plant.organization();
    let center = w.credit_center(&plant).unwrap();
    let market = w.macro_economy.markets()[UNIT].id.clone();
    let investor = w
        .named_people()
        .find(|p| *p != w.player && w.ledger.default_account(p).is_some_and(|a| a.available >= 2500))
        .unwrap()
        .to_owned();
    w.enterprises.industry_staffed_positions.insert(firm.into(), 10);
    w.ledger.ensure_market_seller(&market).unwrap();
    w.register_commercial_bank(bank, BankPolicy::default()).unwrap();
    w.subscribe_bank_capital("equity", bank, &investor, 2500).unwrap();
    w.request_enterprise_loan(LoanOrder {
        id: "estate".into(),
        lender: bank.into(),
        borrower: id.clone(),
        principal: 500,
        annual_rate_bp: 800,
        period_days: 90,
        periods: 1,
        purpose: LoanPurpose::WorkingCapital,
    })
    .unwrap();
    for good in ["pig_iron", "coke", "limestone", "machinery"] {
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
    }
    let opening = w.macro_economy.local[&center].goods["pig_iron"].inventory;
    for day in 1..=56 {
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        if day == 1 || day == 29 {
            w.ledger
                .transfer(
                    &format!("loss:{day}"),
                    &plant.account(),
                    &format!("account:market_receipts:{market}"),
                    240,
                    day * MINUTES_PER_DAY,
                    "service_fee",
                    &center,
                )
                .unwrap();
        }
        let mut next = ProjectBook { day, ..Default::default() };
        w.review_underwater_plants(day, &mut next).unwrap();
        w.finance.factory_projects = next;
        if day < 56 {
            assert!(!w.private_credit().cases.contains_key(&id));
        }
        balanced(&w);
    }
    assert_eq!(w.ledger.default_account(firm).unwrap().cash, 20);
    assert_eq!(w.private_credit().sites[&id].status, EnterpriseStatus::Liquidating);
    assert_eq!(w.private_credit().cases[&id].workers_released, 10);
    assert!(!w.enterprises.industry_staffed_positions.contains_key(firm));
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.service_private_credit().unwrap();
    assert_eq!(w.private_credit().sites[&id].status, EnterpriseStatus::Closed);
    let case = &w.private_credit().cases[&id];
    assert_eq!(case.principal_recovered + case.principal_written_off, 500);
    assert!(case.principal_written_off > 0);
    assert_eq!(w.macro_economy.local[&center].goods["pig_iron"].inventory, opening + 224.);
    w.validate_private_credit().unwrap();
    balanced(&w);
}

#[test]
fn turnover_already_covered_by_production_is_not_an_investment_order() {
    // A fully supplied meat line, like New York on day 6, has a positive
    // turnover rate but no backlog. Idle nameplate is not delivered output.
    assert_eq!(investment_gap(60., 0., 60., 0.), 0.);
    assert_eq!(investment_gap(60., 0., 50., 70.), 0.);
    assert_eq!(investment_gap(60., 2., 80., 0.), 2.);
    assert_eq!(investment_gap(60., 2., 50., 35.), 7.);
}

#[test]
fn priced_heating_substitution_matches_the_real_paper_shift() {
    let (_, mut w, _plans, center, p) = opening();
    w.macro_economy.set_test_local_inventory(&center, "coal", 0.);
    w.macro_economy.set_test_local_inventory(&center, "timber", 1.);
    w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("timber").unwrap().set_price(10.);
    w.macro_economy.local.get_mut(&center).unwrap().set_test_factory_order("paper", 10.);
    w.finance.factory_projects = ProjectBook {
        day: 4,
        signals: vec![(center.clone(), "paper_mill".into(), "paper".into(), 4)],
        ..Default::default()
    };
    w.clock.advance_minutes(5 * MINUTES_PER_DAY).unwrap();
    let proposals = w.private_bids(5, &ReservedParcels::current(&w), &mut ProjectBook::default());
    let bid = proposals.iter().find(|b| b.plant.recipe == "paper_mill").unwrap();
    assert!(!bid.plant.inputs.contains_key("coal"));
    assert_eq!(bid.plant.inputs["timber"], 10);
    assert!(w.works_quote(bid, 1).is_some());
    assert_eq!(w.macro_economy.local[&center].goods["timber"].inventory, 1.);
    w.start_private_works(p.clone()).unwrap();
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.advance_enterprise_construction_day().unwrap();
    let r = w.construction_records().find(|r| r.project.id == p.id).unwrap();
    assert_eq!(r.phase(), ConstructionPhase::Completed);
    let installed = &r.economy.as_ref().unwrap().plant;
    assert_eq!(installed.inputs["coal"], 5);
    let actual =
        w.macro_economy.shift_recipe(installed, &center, 0, Some(&w.works_resources(&center).unwrap())).unwrap();
    assert_eq!(actual.inputs, bid.plant.inputs);
    let minute = w.clock().snapshot().total_minutes;
    assert_eq!(
        w.macro_economy
            .process_industrial_materials(&actual, &center, 0, 1, actual.workers_per_batch, &mut w.ledger, minute)
            .unwrap(),
        1
    );
    let node = &w.macro_economy.local[&center];
    assert_eq!(node.goods["timber"].inventory, 0.99);
    assert_eq!(node.goods["coal"].inventory, 0.);
    balanced(&w);
}

const GOODS: [&str; 6] = ["industrial_chemicals", "machinery", "soap", "paper", "cotton_cloth", "kerosene"];

fn market_checksum(ids: &[String]) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for id in ids {
        for byte in id.bytes().chain([0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

fn factory_day(w: &InitialWorld, day: i64, market_ids: &[String], opening: &BTreeSet<String>) -> io::Result<Value> {
    let ids: Vec<_> = w.macro_economy.local.keys().cloned().collect();
    assert_eq!(ids, market_ids);
    let clock = w.clock();
    assert_eq!(clock.snapshot().total_minutes, day * MINUTES_PER_DAY);
    let now = clock.current_date();
    let (cash, authorized) = w.ledger.cash_conservation();
    assert_eq!(cash - authorized, 0, "day {day}");
    let snapshot = w.market_debug_snapshot(None)?;
    assert_eq!(snapshot.global.len(), 67);
    let mut goods = BTreeMap::new();
    let mut new = Vec::new();
    let mut online = 0;
    let mut capacity = BTreeMap::<String, i64>::new();
    let mut commissioned = BTreeMap::<String, i64>::new();
    let mut output = BTreeMap::<String, i64>::new();
    let mut new_output = BTreeMap::<String, i64>::new();
    for (p, _) in w.industrial_plants() {
        let firm = p.firm();
        let added = !opening.contains(&firm);
        if added {
            new.push(firm.clone());
        }
        // F6 includes statistical workshops. The registered subset comes
        // from the actual shifts, not capacity or a quote. Fuel substitutions
        // change inputs only, not the published yields of the installed line.
        let batches = w.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0);
        for (good, qty) in &p.outputs {
            *output.entry(good.clone()).or_default() += qty * batches;
            if added {
                *new_output.entry(good.clone()).or_default() += qty * batches;
            }
        }
        let site = w.private_credit().sites.get(&p.organization());
        if w.enterprises.construction.removed(&firm)
            || site.is_some_and(|s| !matches!(s.status, EnterpriseStatus::Operating | EnterpriseStatus::Acquired))
        {
            continue;
        }
        online += 1;
        for (good, qty) in &p.outputs {
            let units = qty * site.map_or(p.daily_capacity, |s| s.daily_capacity);
            *capacity.entry(good.clone()).or_default() += units;
            if added {
                *commissioned.entry(good.clone()).or_default() += units;
            }
        }
    }
    for good in GOODS {
        let row = &snapshot.global[good];
        goods.insert(
            good,
            json!({
                "capacity": capacity.get(good).copied().unwrap_or(0) as f64 / 1000.,
                "new_capacity": commissioned.get(good).copied().unwrap_or(0) as f64 / 1000.,
                "registered_produced": output.get(good).copied().unwrap_or(0) as f64 / 1000.,
                "new_registered_produced": new_output.get(good).copied().unwrap_or(0) as f64 / 1000.,
                "produced": row.produced, "funded_demand": row.funded_demand, "unfilled": row.unfilled_funded
            }),
        );
    }
    Ok(json!({
        "day": day, "total_minutes": clock.snapshot().total_minutes,
        "date": format!("{:04}-{:02}-{:02}", now.year, now.month, now.day),
        "markets": ids.len(), "market_checksum": market_checksum(&ids), "cash_delta": cash - authorized,
        "operating": snapshot.industry.operating, "stopped": snapshot.industry.stopped,
        "plants": w.industrial_plants().count(), "active_sites": online, "gross_new": new.len(),
        "bankruptcies": w.private_credit().cases.len(),
        "closed": w.private_credit().sites.values().filter(|s| s.status == EnterpriseStatus::Closed).count(),
        "goods": goods
    }))
}

fn factory_side(bootstrap: &WorldBootstrap, baseline: bool, ids: &mut Vec<String>) -> io::Result<Value> {
    let start = Instant::now();
    let mut world = bootstrap.create(UNIT)?;
    world.finance.factory_projects.baseline = baseline;
    assert_eq!(world.sources().polity_population_bindings().len(), 151);
    let markets: Vec<_> = world.macro_economy.local.keys().cloned().collect();
    assert_eq!(markets.len(), 331);
    if baseline {
        *ids = markets;
    } else {
        assert_eq!(markets, *ids);
    }
    let opening: BTreeSet<_> = world.industrial_plants().map(|(p, _)| p.firm()).collect();
    let mut daily = Vec::new();
    for day in 1..=60 {
        for _ in 0..96 {
            world.advance_migrated_domains(15, &BTreeMap::new())?;
        }
        let row = factory_day(&world, day, ids, &opening)?;
        if day % 5 == 0 {
            eprintln!(
                "FACTORY66 before={baseline} day={day} gross={} cash_delta={} observations={} elapsed={:?}",
                row["gross_new"],
                row["cash_delta"],
                world.finance.factory_projects.signals.len(),
                start.elapsed()
            );
        }
        daily.push(row);
    }
    let new: Vec<_> = world.industrial_plants().map(|(p, _)| p.firm()).filter(|f| !opening.contains(f)).collect();
    let mut projects = Vec::new();
    let mut equity = 0_i64;
    let mut loans = 0_i64;
    for record in world.construction_records() {
        let p = &record.project;
        if p.works_recipe().is_none() {
            continue;
        }
        let mut goods = BTreeMap::new();
        let mut amount = world.ledger.payment(&p.id).unwrap().amount;
        for (good, milli) in InitialWorld::works_inputs(p.footprint_m2) {
            let paid = world.ledger.payment(&format!("construction-materials:{}:{good}", p.id)).unwrap().amount;
            goods.insert(good, json!({"milli":milli,"paid":paid}));
            amount += paid;
        }
        let loan = world.private_credit().loans.get(p.id.strip_prefix("construction:").unwrap());
        let principal = loan.map_or(0, |l| l.order.principal);
        equity += amount - principal;
        loans += principal;
        let e = record.economy.as_ref().unwrap();
        let factory = e.plant.firm();
        let batches = world.industrial_plants().find(|(p, _)| p.firm() == factory).map(|(_, n)| n);
        let market = world.stock_center(&e.plant.polity, &e.place);
        projects.push(json!({
            "factory":factory, "completed_batches":batches, "place":e.place, "market":market,
            "output_milli_per_batch":e.plant.outputs,
            "order":p.id, "sponsor":p.organization, "recipe":p.works_recipe(), "phase":record.phase(),
            "kind":p.kind, "bays":p.footprint_m2 / 36, "inputs":goods, "cost":amount,
            "equity":amount-principal, "loan":principal, "lender":loan.map(|l| &l.order.lender),
            "started_day":record.transitions[0].minute / MINUTES_PER_DAY
        }));
    }
    if baseline {
        assert!(projects.is_empty());
    }
    Ok(json!({
        "elapsed_ms":start.elapsed().as_millis() as u64, "opening_plants":opening.len(),
        "new_factories": new, "projects":projects, "project_equity":equity, "project_credit":loans,
        "end":daily.last(), "daily":daily
    }))
}

#[test]
#[ignore = "requires installed 331-market map, water and industrial city plans"]
fn formal_factory_ab_60() -> io::Result<()> {
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("formal map data path required"));
    let report = PathBuf::from(std::env::var_os("WWO_FACTORY_AB_REPORT").expect("audit output path required"));
    assert!(data.join("city-models/catalogue.json").is_file());
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let mut ids = Vec::new();
    let before = factory_side(&bootstrap, true, &mut ids)?;
    let after = factory_side(&bootstrap, false, &mut ids)?;
    assert_eq!(before["opening_plants"], after["opening_plants"]);
    let evidence = json!({
        "base":"4a43e5456c5705dd0f5a134e85c98b6e51b4b05f", "opening":UNIT, "days":60, "step_minutes":15,
        "market_ids":ids, "market_ids_equal":true, "checksum":"FNV-1a64 sorted zero-terminated UTF-8 IDs",
        "units":"capacity = installed registered catalogue units/day including idle lines; produced = actual F6 global flow including statistical workshops; registered_produced = daily registered batches x yields; cash in centimes",
        "before":before, "after":after
    });
    fs::write(report, serde_json::to_vec_pretty(&evidence)?)
}
