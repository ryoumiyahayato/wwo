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

fn opening() -> (WorldBootstrap, InitialWorld, Plans) {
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
    let center = world.stock_center(UNIT, DESTINATION);
    let goods = world.organization(SHOP).unwrap().goods.clone();
    for good in goods {
        let benchmark = world.macro_economy.markets()[UNIT].commodities[&good].price_centimes;
        world.macro_economy.set_test_local_inventory(&center, &good, 1.);
        let quote = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(&good).unwrap();
        quote.demanded = 100.; quote.unmet = 100.; quote.produced = 0.; quote.set_price(benchmark as f64);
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
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
    }
    for good in plant.outputs.keys() {
        world.macro_economy.set_test_local_inventory(&center, good, 0.);
        let quote = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap();
        quote.demanded = 1_000_000.; quote.unmet = 1_000_000.; quote.set_price(10_000.);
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
