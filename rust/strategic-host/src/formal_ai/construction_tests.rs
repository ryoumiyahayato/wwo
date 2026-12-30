use super::*;
use crate::formal_bootstrap::{bulk_trade::tests::three_continent_markets,
    enterprise_construction::tests::{industrial_plans, TestPlans}, WorldBootstrap, MINUTES_PER_DAY};

const SHOP: &str = "organization:opening_new_york_merchant";
const HOME: &str = "place:new_york";
const DESTINATION: &str = "place:washington";
const UNIT: &str = "united_states_1900";
const CITY: &str = "reba:chandler:1528";

fn opening() -> (WorldBootstrap, InitialWorld, TestPlans) {
    let mut bootstrap = three_continent_markets(&[(9643, DESTINATION,
        "administrative_region:newberry_us_dc", UNIT, 2)]);
    let plans = industrial_plans(&mut bootstrap, &[
        ("new_york", "reba:chandler:996", 0), ("washington", CITY, 72),
    ]);
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    for place in [HOME, DESTINATION] { world.register_arrival_organizations(place).unwrap(); }
    let account = world.organization(SHOP).unwrap().account.clone().unwrap();
    world.ledger.transfer("construction-fixture:fee", "account:opening_paris_workshop", &account,
        400, 0, "service_fee", SHOP).unwrap();
    world.refresh_administrative_markets();
    let center = world.stock_center(UNIT, DESTINATION);
    let goods = world.organization(SHOP).unwrap().goods.clone();
    for good in goods {
        let benchmark = world.macro_economy.markets()[UNIT].commodities[&good].price_centimes;
        world.macro_economy.set_test_local_inventory(&center, &good, 1.);
        let quote = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(&good).unwrap();
        quote.demanded = 100.; quote.unmet = 100.; quote.produced = 0.; quote.set_price(benchmark as f64);
    }
    for (good, price) in [("cement", 125.), ("steel", 430.), ("lumber", 180.)] {
        world.macro_economy.set_test_local_inventory(&center, good, 1.);
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(price);
    }
    (bootstrap, world, plans)
}

fn commission(world: &mut InitialWorld) -> ConstructionStart {
    let order = world.evaluate_enterprise_at_prices(world.organization(SHOP).unwrap(), Signal::default())
        .expect("profitable AI must select the remote shortage and its reserved parcel");
    let EnterpriseOrder::Build { project, .. } = &order else { panic!("expected construction order") };
    assert_eq!(project.kind, ConstructionKind::NewFactory);
    assert_eq!(project.parcel.city_id, CITY);
    assert_eq!(project.footprint_m2, 72);
    let project = project.clone();
    world.execute_enterprise(SHOP, order).unwrap();
    project
}

#[test]
fn contested_investor_prevents_new_build_but_preserves_signed_contract() {
    let (_bootstrap, mut world, _plans) = opening();
    let home = world.character_location_at(HOME).admin_id.unwrap();
    let proposal = |w: &InitialWorld| w.evaluate_enterprise_at_prices(w.organization(SHOP).unwrap(), Signal::default());
    let Some(EnterpriseOrder::Build { project, government }) = proposal(&world) else { panic!("remote order") };
    let before = world.ledger.snapshot();
    crate::administrative::AdminStateTable::set_contested(&mut world.administrative_state, home, true);
    assert!(proposal(&world).is_none());
    assert!(world.start_organization_construction(project.clone(), government.as_deref()).is_err());
    assert!(world.construction_records().next().is_none());
    assert!(world.ledger.snapshot() == before);
    crate::administrative::AdminStateTable::set_contested(&mut world.administrative_state, home, false);
    let signed = commission(&mut world);
    let paid = world.ledger.snapshot();
    crate::administrative::AdminStateTable::set_contested(&mut world.administrative_state, home, true);
    world.start_organization_construction(signed, government.as_deref()).unwrap();
    assert_eq!(world.construction_records().count(), 1);
    assert!(world.ledger.snapshot() == paid);
}

#[test]
fn construction_materials_at_remote_site_must_cover_the_entire_ai_order() {
    let (_bootstrap, mut world, _plans) = opening();
    let center = world.stock_center(UNIT, DESTINATION);
    let home = world.stock_center(UNIT, HOME);
    assert_ne!(home, center);
    world.macro_economy.set_test_local_inventory(&home, "steel", 5.);
    let proposal = |w: &InitialWorld| w.evaluate_enterprise_at_prices(w.organization(SHOP).unwrap(), Signal::default());
    let order = proposal(&world).unwrap();
    world.macro_economy.set_test_local_inventory(&center, "steel", 0.);
    assert!(proposal(&world).is_none());
    let before = world.ledger.snapshot();
    let revision = world.macro_economy.stock_revision();
    let err = world.execute_enterprise(SHOP, order).unwrap_err();
    assert!(err.to_string().contains("steel"));
    assert!(world.ledger.snapshot() == before);
    assert_eq!(world.macro_economy.stock_revision(), revision);
    assert!(world.construction_records().next().is_none());
    world.macro_economy.set_test_local_inventory(&center, "steel", 1.);
    commission(&mut world);
    for (good, amount) in [("cement", 0.288), ("steel", 0.072), ("lumber", 0.072)] {
        assert_eq!(world.macro_economy.local[&center].goods[good].inventory, 1. - amount);
    }
    assert_eq!(world.macro_economy.local[&home].goods["steel"].inventory, 5.);
    let (cash, authorized) = world.ledger.cash_conservation();
    assert_eq!(cash - authorized, 0);
}

#[test]
fn ai_cross_district_construction_completes_and_produces_at_destination() {
    let (bootstrap, mut world, _plans) = opening();
    let starting_plants = world.industrial_plants().count();
    let firm = world.organization(SHOP).unwrap().firm.clone().unwrap();
    let before_cash = world.ledger.default_account(&firm).unwrap().cash;
    let project = commission(&mut world);
    // Contract plus 288 kg cement, 72 kg steel and 72 kg sawn wood at the destination.
    assert_eq!(world.ledger.default_account(&firm).unwrap().cash, before_cash - 72 - 36 - 31 - 13);
    assert_eq!(world.industrial_plants().count(), starting_plants);
    let manager = world.organization(SHOP).unwrap().principal().unwrap().to_owned();
    assert!(world.change_enterprise_construction(&manager, &project.id,
        ConstructionPhase::Building, ConstructionPhase::Completed).is_err());
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(world.construction_records().find(|r| r.project.id == project.id).unwrap().phase(), ConstructionPhase::Building);
    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let completed = world.construction_records().find(|r| r.project.id == project.id).unwrap();
    assert_eq!(completed.phase(), ConstructionPhase::Completed);
    let plant = completed.economy.as_ref().unwrap().plant.clone();
    assert_eq!(world.industrial_plants().count(), starting_plants + 1);
    assert_eq!(world.organization(&plant.organization()).unwrap().place, DESTINATION);
    assert!(world.org_can_operate(&plant.organization(), &manager));
    assert_ne!(plant.district_id, world.administrative_opening.places[HOME]);
    assert_eq!(plant.labor_pool, world.residence_unit_at(DESTINATION).unwrap());
    assert_eq!(plant.daily_capacity, 2);
    assert!(plant.workers_per_batch > 0);
    assert_eq!(world.ledger.default_account(&plant.firm()).unwrap().cash, 0);
    assert!(plant.inputs.keys().all(|good| plant.remaining_material_milli(good) == 0));

    // Isolate the actual production close with available local inputs, solvent
    // wholesale demand and the destination's real resident labor pool.
    let center = world.stock_center(UNIT, DESTINATION);
    for good in plant.inputs.keys() {
        world.macro_economy.set_test_local_inventory(&center, good, 1_000_000.);
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
    }
    // New wholesale lines compete for the same local float. Fund this
    // isolated order for twelve units at the posted price before bidding.
    let price = 10_000;
    world.prepay_test_order(&plant.firm(), &center, plant.outputs.keys().next().unwrap(), 12 * price);
    for good in plant.outputs.keys() {
        world.macro_economy.set_test_local_inventory(&center, good, 0.);
        let quote = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap();
        quote.demanded = 1_000_000.; quote.unmet = 1_000_000.; quote.set_price(price as f64);
        world.macro_economy.local.get_mut(&center).unwrap().set_test_factory_order(good, 1_000_000.);
    }
    assert!(world.macro_economy.local[&center].producer_cash > 100_000., "existing wholesaler funds must cover production");
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let batches = world.industrial_plants().find(|(p, _)| p.firm() == plant.firm()).unwrap().1;
    assert!(batches > 0 && batches <= 2, "new destination factory must execute real batches");
    assert!(world.enterprises.industry_staffed_positions[&plant.firm()] > 0);
    assert!(world.ledger.default_account(&plant.firm()).unwrap().cash > 0);
    assert!(plant.outputs.keys().all(|good| world.macro_economy.local[&center].goods[good].produced > 0.),
        "destination market must receive the new factory's finished goods");
    let saved = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert_eq!(restored.snapshot(), saved);
    assert!(restored.org_can_operate(&plant.organization(), &manager));

    // A removed plant keeps its production history, but its current map capacity
    // must match an otherwise identical world where that plant is disabled.
    let map_capacity = |state: &InitialWorld| {
        let mut cache = super::super::thematic_overlays::ThematicOverlayCache::default();
        assert!(cache.update(state));
        let row = cache.snapshot().unwrap().district(plant.district_id).unwrap();
        let capacity = row.market_components.iter().find(|c| c.label_zh == "所属市场活跃企业产能").unwrap();
        (row.active_enterprises, capacity.value_bps, row.enterprise_daily_coverage_bps)
    };
    let operating = map_capacity(&world);
    let mut stopped = restored;
    stopped.enterprises.stopped.insert(plant.firm());
    let without_plant = map_capacity(&stopped);
    assert_eq!(operating.0, without_plant.0 + 1);
    world.change_enterprise_construction(&manager, &project.id,
        ConstructionPhase::Completed, ConstructionPhase::Removed).unwrap();
    assert_eq!(map_capacity(&world), without_plant, "removed factory still contributes to market heat capacity");
    assert_eq!(world.industrial_plants().find(|(p, _)| p.firm() == plant.firm()).unwrap().1, batches);
}

#[test]
fn ai_construction_rejects_unpaid_work_and_does_not_count_suspended_days() {
    let (bootstrap, mut world, _plans) = opening();
    let project = commission(&mut world);
    let manager = world.organization(SHOP).unwrap().principal().unwrap().to_owned();
    let mut unpaid = world.snapshot();
    unpaid["enterprises"]["construction"][&project.id]["economy"]["payment_id"] = "missing-construction-payment".into();
    assert!(bootstrap.restore_native(serde_json::from_value(unpaid).unwrap()).is_err());
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    world.change_enterprise_construction(&manager, &project.id, ConstructionPhase::Building, ConstructionPhase::Suspended).unwrap();
    world.advance_migrated_domains(3 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(world.construction_records().find(|r| r.project.id == project.id).unwrap().phase(), ConstructionPhase::Suspended);
    world.change_enterprise_construction(&manager, &project.id, ConstructionPhase::Suspended, ConstructionPhase::Building).unwrap();
    assert!(world.change_enterprise_construction(&manager, &project.id, ConstructionPhase::Building, ConstructionPhase::Completed).is_err());
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(world.construction_records().find(|r| r.project.id == project.id).unwrap().phase(), ConstructionPhase::Completed);
}

#[test]
fn p496_surplus_ore_prioritizes_a_funded_furnace_only_at_high_steel_margin() {
    let (_bootstrap, mut w, _plans) = opening();
    let center = w.stock_center(UNIT, DESTINATION);
    for (id, price) in [("soap", 3000.), ("industrial_chemicals", 5.), ("coal", 5.),
        ("vegetable_oil", 5.), ("machinery", 1000.), ("iron_ore", 20.), ("limestone", 10.),
        ("coke", 50.), ("pig_iron", 250.), ("steel", 1800.)] {
        w.macro_economy.set_test_local_inventory(&center, id, 1.);
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(id).unwrap().set_price(price);
    }
    for good in ["pig_iron", "soap"] {
        w.macro_economy.set_test_local_inventory(&center, good, 0.);
        w.macro_economy.local.get_mut(&center).unwrap().set_test_factory_order(good, 1.);
    }
    for _ in 0..7 {
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        w.record_expansion_gaps();
    }
    let choice = |w: &InitialWorld| {
        let org = w.organization(SHOP).unwrap();
        let funds = w.ledger.default_account(org.firm.as_ref().unwrap()).unwrap().available;
        let EnterpriseOrder::Build { project, .. } =
            w.private_factory(org, funds, &ReservedParcels::current(w)).unwrap() else { panic!() };
        project.capital_recipe().unwrap().to_owned()
    };
    assert_eq!(choice(&w), "blast_furnace");
    w.macro_economy.set_test_local_inventory(&center, "iron_ore", 0.2);
    assert_eq!(choice(&w), "soap_works");
    w.macro_economy.set_test_local_inventory(&center, "iron_ore", 1.);
    w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("steel").unwrap().set_price(250.);
    assert_eq!(choice(&w), "soap_works");
}

#[test]
fn p495_private_workshop_uses_persistent_orders_and_real_capital() {
    let (_bootstrap, mut w, _plans) = opening();
    let center = w.stock_center(UNIT, DESTINATION);
    for (good, price) in [("soap", 1000.), ("industrial_chemicals", 5.), ("coal", 5.),
        ("vegetable_oil", 5.), ("machinery", 1000.)] {
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(price);
    }
    w.macro_economy.set_test_local_inventory(&center, "soap", 0.);
    w.macro_economy.local.get_mut(&center).unwrap().set_test_factory_order("soap", 1.);
    let propose = |w: &InitialWorld| {
        let org = w.organization(SHOP).unwrap();
        let funds = w.ledger.default_account(org.firm.as_ref().unwrap()).unwrap().available;
        w.private_factory(org, funds, &ReservedParcels::current(w))
    };
    for _ in 0..6 {
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        w.record_expansion_gaps();
    }
    w.macro_economy.set_test_local_inventory(&center, "soap", 100.);
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.record_expansion_gaps();
    assert!(propose(&w).is_none());
    w.macro_economy.set_test_local_inventory(&center, "soap", 0.);
    for _ in 0..7 {
        assert!(propose(&w).is_none());
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        w.record_expansion_gaps();
    }
    let order = propose(&w).expect("seven uncovered trading days");
    let EnterpriseOrder::Build { project, government: None } = &order else { panic!("private build") };
    assert_eq!(project.capital_recipe(), Some("soap_works"));
    assert_eq!(project.kind, ConstructionKind::NewFactory);
    let before = w.ledger.cash_conservation();
    w.execute_enterprise(SHOP, order).unwrap();
    assert_eq!(w.macro_economy.local[&center].goods["machinery"].inventory, 0.99);
    assert_eq!(w.ledger.cash_conservation(), before);
}
