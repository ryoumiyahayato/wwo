use super::*;
use crate::formal_bootstrap::{bulk_trade::tests::three_continent_markets, WorldBootstrap, MINUTES_PER_DAY};
use serde_json::json;
use std::{fs, path::PathBuf, sync::atomic::{AtomicUsize, Ordering}};

const SHOP: &str = "organization:opening_new_york_merchant";
const HOME: &str = "place:new_york";
const DESTINATION: &str = "place:washington";
const UNIT: &str = "united_states_1900";
const CITY: &str = "reba:chandler:1528";

struct Plans(PathBuf);
impl Drop for Plans {
    fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); }
}

fn opening() -> (WorldBootstrap, InitialWorld, Plans) { opening_with_output_stock(true) }

fn opening_with_output_stock(empty_output: bool) -> (WorldBootstrap, InitialWorld, Plans) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let mut bootstrap = three_continent_markets(&[(8964, DESTINATION,
        "modern_admin1_fallback:USA-3556:united_states_1900", UNIT, 1)]);
    let root = std::env::temp_dir().join(format!("wwo-ai-construction-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir(&root).unwrap();
    let plans = Plans(root);
    fs::write(plans.0.join("catalogue.json"), json!({"cities":[
        {"id":"reba:chandler:996", "plan":"new-york.geojson"},
        {"id":CITY, "plan":"washington.geojson"}
    ]}).to_string()).unwrap();
    fs::write(plans.0.join("new-york.geojson"), json!({"wwo":{"city_id":"reba:chandler:996", "reserves":[]}}).to_string()).unwrap();
    fs::write(plans.0.join("washington.geojson"), json!({"wwo":{"city_id":CITY,"reserves":[
        {"type":"reserved_industrial","parcel_id":[1,1],"availability":"unallocated","capacity_m2":72}
    ]}}).to_string()).unwrap();
    Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap().city_models = plans.0.clone();
    bootstrap.ai_calendar = Arc::new(Calendar::open(&bootstrap.organization_directory, &bootstrap.world,
        &bootstrap.administrative_opening, &plans.0).unwrap());
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    for place in [HOME, DESTINATION] { world.register_arrival_organizations(place).unwrap(); }
    let account = world.organization(SHOP).unwrap().account.clone().unwrap();
    world.ledger.transfer("construction-fixture:fee", "account:opening_paris_workshop", &account,
        200, 0, "service_fee", SHOP).unwrap();
    world.refresh_administrative_markets();
    let plant = prospective_processor(&world);
    let center = world.credit_center(&plant).unwrap();
    // Quote a real processing opportunity. Its input stocks and wholesale till
    // are the native opening's; only the finished shelf may be depleted.
    for (good, quantity) in &plant.inputs {
        assert!(world.macro_economy.local[&center].goods[good].inventory >= *quantity as f64 / 1000.,
            "native first-shift input {good} is absent");
    }
    for good in plant.outputs.keys() {
        let benchmark = world.macro_economy.markets()[UNIT].commodities[good].price_centimes;
        if empty_output { world.macro_economy.set_test_local_inventory(&center, good, 0.); }
        let quote = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap();
        quote.demanded = quote.inventory + 100.; quote.unmet = 100.;
        quote.produced = 0.; quote.price_centimes = benchmark;
    }
    (bootstrap, world, plans)
}


fn prospective_processor(world: &InitialWorld) -> crate::formal_enterprise::IndustrialPlant {
    let organization = world.organization(SHOP).unwrap();
    let project = ConstructionStart {
        id: format!("construction:ai_{}_{}", SHOP.strip_prefix("organization:").unwrap(), world.clock.current_day()),
        organization: SHOP.into(), kind: ConstructionKind::NewFactory,
        parcel: CityParcel { city_id: CITY.into(), parcel_id: [1, 1] }, footprint_m2: 72,
    };
    let recipient = format!("account:market_receipts:{}", world.macro_economy.markets()[UNIT].id);
    world.prepare_construction_economy(&project, organization.account.as_deref().unwrap(),
        &recipient, 72, false).unwrap().plant
}

fn construction_quote(world: &InitialWorld) -> Option<EnterpriseOrder> {
    world.evaluate_enterprise_at_prices(world.organization(SHOP).unwrap(), Signal::default())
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
fn ai_cross_district_construction_completes_and_produces_at_destination() {
    let (bootstrap, mut world, _plans) = opening();
    let starting_plants = world.industrial_plants().count();
    let firm = world.organization(SHOP).unwrap().firm.clone().unwrap();
    let before_cash = world.ledger.default_account(&firm).unwrap().cash;
    let project = commission(&mut world);
    assert_eq!(world.ledger.default_account(&firm).unwrap().cash, before_cash - 72);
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
    assert!(world.organization_can_manage(&plant.organization(), &manager));
    assert_ne!(plant.district_id, world.administrative_opening.places[HOME]);
    assert_eq!(plant.labor_pool, world.residence_unit_at(DESTINATION).unwrap());
    assert_eq!(plant.daily_capacity, 2);
    assert!(plant.workers_per_batch > 0);
    assert_eq!(world.ledger.default_account(&plant.firm()).unwrap().cash, 0);
    assert!(plant.inputs.keys().all(|good| plant.remaining_material_milli(good, 0) == 0));

    // Isolate the actual production close with available local inputs, solvent
    // wholesale demand and the destination's real resident labor pool.
    let center = world.stock_center(UNIT, DESTINATION);
    for good in plant.inputs.keys() {
        world.macro_economy.set_test_local_inventory(&center, good, 1_000_000.);
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().price_centimes = 1;
    }
    for good in plant.outputs.keys() {
        world.macro_economy.set_test_local_inventory(&center, good, 0.);
        let quote = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap();
        quote.demanded = 1_000_000.; quote.unmet = 1_000_000.; quote.price_centimes = 10_000;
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
    assert!(restored.organization_can_manage(&plant.organization(), &manager));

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
fn empty_finished_shelf_with_native_inputs_can_be_quoted_without_creating_a_factory() {
    let (_bootstrap, mut world, _plans) = opening();
    let plant = prospective_processor(&world);
    let center = world.credit_center(&plant).unwrap();
    assert!(plant.outputs.keys().all(|good| world.macro_economy.local[&center].goods[good].inventory == 0.));
    assert!(plant.inputs.iter().all(|(good, quantity)|
        world.macro_economy.local[&center].goods[good].inventory >= *quantity as f64 / 1000.));
    assert!(world.enterprises.industry_batches.as_ref().is_none_or(|rows| rows.is_empty()));
    // Legacy openings may omit this empty map. No existing batch is erased.
    world.enterprises.industry_batches = None;
    let before = world.snapshot();
    let order = construction_quote(&world).expect("a funded processor can replenish an empty finished shelf");
    let EnterpriseOrder::Build { project, from, to, cost, public, recipe } = order else {
        panic!("expected a quoted factory");
    };
    let quoted = world.prepare_construction_economy_for_recipe(&project, &from, &to, cost, public, &recipe).unwrap();
    assert_eq!(quoted.plant, plant, "assessment and payment must construct the identical scaled recipe");
    assert_eq!(world.snapshot(), before, "quotation must not register, pay or produce");
}

#[test]
fn finished_stock_cannot_substitute_for_inputs_or_first_shift_working_cash() {
    let (bootstrap, world, _plans) = opening_with_output_stock(false);
    let plant = prospective_processor(&world);
    let center = world.credit_center(&plant).unwrap();
    assert!(plant.outputs.keys().all(|good| world.macro_economy.local[&center].goods[good].inventory > 0.));
    assert!(matches!(construction_quote(&world), Some(EnterpriseOrder::Build { .. })));
    let before = world.snapshot();
    let mut missing_material = bootstrap.restore_native(serde_json::from_value(before.clone()).unwrap()).unwrap();
    let input = plant.inputs.keys().next().unwrap();
    missing_material.macro_economy.set_test_local_inventory(&center, input, 0.);
    let material_state = missing_material.snapshot();
    assert!(construction_quote(&missing_material).is_none(),
        "finished merchandise is not an input for this processor");
    assert_eq!(missing_material.snapshot(), material_state);

    let mut no_working_cash = bootstrap.restore_native(serde_json::from_value(before).unwrap()).unwrap();
    // Move the existing till to its households in this negative quote fixture.
    // No money is injected, no stock is supplied, and the funded sponsor stays rich.
    let node = no_working_cash.macro_economy.local.get_mut(&center).unwrap();
    let cash = std::mem::take(&mut node.producer_cash);
    node.household_cash += cash;
    if let Some(accounts) = node.class_accounts.as_mut() { accounts[0].cash += cash; }
    let cash_state = no_working_cash.snapshot();
    assert!(no_working_cash.ledger.default_account(
        no_working_cash.organization(SHOP).unwrap().firm.as_deref().unwrap()).unwrap().available >= 72);
    assert!(construction_quote(&no_working_cash).is_none(),
        "paid construction capital is not the wholesaler's first-batch working cash");
    assert_eq!(no_working_cash.snapshot(), cash_state);
}

#[test]
fn another_merchandise_shortage_cannot_justify_the_wrong_factory_recipe() {
    let (_bootstrap, mut world, _plans) = opening();
    let plant = prospective_processor(&world);
    let center = world.credit_center(&plant).unwrap();
    let other = world.organization(SHOP).unwrap().goods.iter()
        .find(|good| !crate::formal_population::workforce::production_recipes().iter()
            .any(|recipe| !recipe.inputs.is_empty() && recipe.outputs.iter().any(|output| &output.commodity_id == *good)))
        .expect("the merchant also trades an unsupported raw crop").clone();
    for good in plant.outputs.keys() {
        let row = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap();
        row.demanded = 0.; row.unmet = 0.; row.produced = 0.; row.exports = 0.;
    }
    let benchmark = world.macro_economy.markets()[UNIT].commodities[&other].price_centimes;
    let row = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(&other).unwrap();
    row.demanded = row.inventory + 100.; row.unmet = 100.; row.price_centimes = benchmark;
    let before = world.snapshot();
    assert!(construction_quote(&world).is_none(),
        "a shortage of {other} must not commission the {} recipe", plant.recipe);
    assert_eq!(world.snapshot(), before);
}



#[test]
fn a_flour_shortage_selects_its_mill_and_native_restore_keeps_the_paid_recipe() {
    let (bootstrap, mut world, _plans) = opening();
    let bakery = prospective_processor(&world);
    let recipe = world.construction_recipe_ids(SHOP).into_iter()
        .find(|id| crate::formal_population::workforce::production_recipe(id).unwrap()
            .outputs.iter().any(|output| output.commodity_id == "flour"))
        .expect("the merchant has a second supported processing recipe");
    assert_ne!(recipe, bakery.recipe);
    let project = ConstructionStart {
        id: "construction:ai_flour_selection_fixture".into(),
        organization: SHOP.into(), kind: ConstructionKind::NewFactory,
        parcel: CityParcel { city_id: CITY.into(), parcel_id: [1, 1] }, footprint_m2: 72,
    };
    let payer = world.organization(SHOP).unwrap().account.clone().unwrap();
    let contractor = format!("account:market_receipts:{}", world.macro_economy.markets()[UNIT].id);
    let mill = world.prepare_construction_economy_for_recipe(
        &project, &payer, &contractor, 72, false, &recipe).unwrap().plant;
    assert_eq!(mill.outputs.len(), 1);
    assert!(mill.outputs.contains_key("flour"));
    let center = world.credit_center(&mill).unwrap();
    // Use the native opening's material, labor and cash. A positive quoted
    // processing margin and an empty flour shelf define this isolated opportunity.
    for (good, quantity) in &mill.inputs {
        assert!(world.macro_economy.credit_spot_quote(UNIT, &center, good, *quantity).is_ok(),
            "the opening must really own the mill's input {good}");
    }
    let crew = world.macro_economy.industrial_crew_per_batch(&mill,
        world.catchment_productivity(UNIT, &center), world.dynamic_crises.industry_bonus(&mill.organization()));
    let wages = world.macro_economy.industrial_wage_bill(&mill, crew,
        world.dynamic_crises.wage_bp(mill.district_id, world.clock.current_day()));
    let cost = wages + mill.inputs.iter().map(|(good, quantity)|
        world.macro_economy.local[&center].goods[good].price_centimes as f64 * *quantity as f64 / 1000.)
        .sum::<f64>();
    let output = mill.outputs["flour"] as f64 / 1000.;
    let benchmark = world.macro_economy.markets()[UNIT].commodities["flour"].price_centimes;
    let supported_price = (((cost + 1.) / output).ceil() as i64).max(benchmark);
    for good in bakery.outputs.keys() {
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        let row = node.goods.get_mut(good).unwrap();
        row.demanded = 0.; row.unmet = 0.; row.produced = 0.; row.exports = 0.;
        node.input_orders.remove(good); node.export_bids.remove(good);
    }
    world.macro_economy.set_test_local_inventory(&center, "flour", 0.);
    {
        let row = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("flour").unwrap();
        row.demanded = 100.; row.unmet = 100.; row.produced = 0.; row.price_centimes = supported_price;
    }
    let before = world.snapshot();
    let order = construction_quote(&world).expect("an eligible mill must not be hidden by alphabetic bakery selection");
    let EnterpriseOrder::Build { recipe: selected, project: quoted, cost: capital, .. } = &order else {
        panic!("expected a real processing project");
    };
    assert_eq!(selected, &recipe);
    assert_eq!(quoted.parcel.city_id, CITY);
    assert_eq!(*capital, 72);
    assert_eq!(world.snapshot(), before, "enumerating recipes may not buy inputs or create output");
    let project_id = quoted.id.clone();
    let cash = world.ledger.default_account(world.organization(SHOP).unwrap().firm.as_deref().unwrap()).unwrap().cash;
    world.execute_enterprise(SHOP, order).unwrap();
    assert_eq!(world.ledger.default_account(world.organization(SHOP).unwrap().firm.as_deref().unwrap()).unwrap().cash,
        cash - 72);
    let paid = &world.construction_records().find(|record| record.project.id == project_id)
        .unwrap().economy.as_ref().unwrap().plant;
    assert_eq!(paid.recipe, recipe);

    // A later price reversal cannot rewrite a paid contract on native load.
    let inventory = world.macro_economy.local[&center].goods["flour"].inventory;
    world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("flour").unwrap().price_centimes = 1;
    world.macro_economy.set_test_local_inventory(&center, "flour", inventory);
    world.refresh_administrative_markets();
    let snapshot = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(snapshot.clone()).unwrap()).unwrap();
    assert_eq!(restored.snapshot(), snapshot);
    assert_eq!(restored.construction_records().find(|record| record.project.id == project_id)
        .unwrap().economy.as_ref().unwrap().plant.recipe, recipe);
}

#[test]
fn first_shift_quote_requires_the_native_rounded_invoice_and_exact_input_quantity() {
    let (bootstrap, world, _plans) = opening();
    let plant = prospective_processor(&world);
    let center = world.credit_center(&plant).unwrap();
    let revenue: f64 = plant.outputs.iter().map(|(good, quantity)|
        world.macro_economy.local[&center].goods[good].price_centimes as f64 * *quantity as f64 / 1000.).sum();
    assert!(revenue.round() > revenue, "the native bakery quote exercises an upward rounded minor unit");
    let saved = world.snapshot();
    for (cash, accepted) in [((revenue + revenue.round()) / 2., false), (revenue.round(), true)] {
        let mut scenario = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        let node = scenario.macro_economy.local.get_mut(&center).unwrap();
        assert!(node.producer_cash >= cash);
        let returned = node.producer_cash - cash;
        node.producer_cash = cash;
        node.household_cash += returned;
        if let Some(accounts) = node.class_accounts.as_mut() { accounts[0].cash += returned; }
        let before = scenario.snapshot();
        assert_eq!(matches!(construction_quote(&scenario), Some(EnterpriseOrder::Build { .. })), accepted,
            "the first shift must cover the rounded native invoice: revenue={revenue}, cash={cash}");
        assert_eq!(scenario.snapshot(), before);
    }
    let mut too_little = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
    let (good, quantity) = plant.inputs.iter().next().unwrap();
    let exact = *quantity as f64 / 1000.;
    too_little.macro_economy.set_test_local_inventory(&center, good, f64::from_bits(exact.to_bits() - 1));
    assert!(construction_quote(&too_little).is_none(), "a fractional remainder must not fund a whole input milli-unit");
}

#[test]
fn processor_orders_keep_b2b_replenishment_and_profitable_home_intent() {
    let (_bootstrap, mut world, _plans) = opening();
    let plant = prospective_processor(&world);
    let center = world.credit_center(&plant).unwrap();
    assert_eq!(plant.outputs.len(), 1);
    let good = plant.outputs.keys().next().unwrap().clone();
    {
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        let row = node.goods.get_mut(&good).unwrap();
        row.demanded = 0.; row.unmet = 0.; row.produced = 1.;
        node.input_orders.insert(good.clone(), 1.);
    }
    assert_eq!(world.construction_output_score(&plant, &center, true), Some(0.),
        "home expansion must not acquire a new positive-gap gate");
    assert!(world.construction_output_score(&plant, &center, false).is_none(),
        "a remote factory still needs a real output gap");
    world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(&good).unwrap().produced = 0.;
    for source in 0..4 {
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        node.input_orders.clear(); node.export_bids.clear();
        node.goods.get_mut(&good).unwrap().exports = 0.;
        let mut paid = BTreeMap::new();
        match source {
            0 => { node.input_orders.insert(good.clone(), 1.); }
            1 => { node.export_bids.insert(good.clone(), 1.); }
            2 => { node.goods.get_mut(&good).unwrap().exports = 1.; }
            _ => { paid.insert(center.clone(), BTreeMap::from([(good.clone(), 1.)])); }
        }
        world.macro_economy.set_paid_investment_orders(paid);
        let before = world.snapshot();
        assert!(matches!(construction_quote(&world), Some(EnterpriseOrder::Build { .. })),
            "real non-household order source {source} must count for this processor");
        assert_eq!(world.snapshot(), before);
    }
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
