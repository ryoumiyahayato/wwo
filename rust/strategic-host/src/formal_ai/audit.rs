//! Accepted domain orders and read-only quote diagnoses; ordinary play has no telemetry.
use super::super::{
    organization_diplomacy::{DiplomaticAction, DiplomaticOrder},
    regime::{DistrictAction, GovernmentAction},
    WorldBootstrap, MINUTES_PER_DAY,
};
use super::*;
use serde_json::{json, Value};
use std::{cell::RefCell, fs, path::PathBuf, sync::atomic::{AtomicUsize, Ordering}};

thread_local! { static LOG: RefCell<Option<Vec<Value>>> = const { RefCell::new(None) }; }
pub(super) fn record(event: Option<Value>) {
    if let Some(event) = event {
        LOG.with_borrow_mut(|rows| {
            if let Some(rows) = rows {
                rows.push(event)
            }
        });
    }
}
pub(super) fn record_site_review(w: &InitialWorld, org: &Organization) {
    if !LOG.with_borrow(|r| r.is_some())
        || !matches!(org.place.as_str(), "place:washington" | "place:new_york") { return; }
    let parcels = ReservedParcels::current(w);
    let candidates: Vec<_> = w.ai_calendar.industrial_places.get(&org.unit).into_iter().flatten().map(|place| {
        let center = w.stock_center(&org.unit, place);
        let node = &w.macro_economy.local[&center];
        let national = &w.macro_economy.markets()[&org.unit].commodities;
        let goods: Vec<_> = org.goods.iter().filter_map(|id| {
            let row = node.goods.get(id)?;
            Some(json!({"good":id,"ask":row.price_centimes,"benchmark":national[id].price_centimes,
                "stock":row.inventory,"demand":row.demanded,"unmet":row.unmet,"output":row.produced}))
        }).collect();
        let city = &w.ai_calendar.sites.places[place];
        let slots: Vec<_> = w.ai_calendar.sites.slots.get(city).into_iter().flatten().map(|(id, area)| {
            json!({"parcel":id,"area_m2":area,
                "occupied":parcels.occupied.get(city).is_some_and(|used| used.contains(id))})
        }).collect();
        let opening = w.sources.place_polity(place)
            .and_then(|p| w.organization_directory.governments.for_polity(&p.runtime_id()));
        let government = w.government_at(Some(place), opening);
        json!({"place":place,"center":center,"installed_parcels":slots.len(),
            "parcels":slots,"government":government,
            "discretionary_cash":government.map(|g| w.discretionary_cash(g)),"goods":goods})
    }).collect();
    let signal = w.market_signal(org);
    let intent = w.enterprise_intent(org, w.market_signal(org), &parcels);
    let intent = match intent {
        Some(EnterpriseOrder::Operate(open)) => json!({"operate": open}),
        Some(EnterpriseOrder::Build { project, cost, public, recipe, .. }) =>
            json!({"project": project.id, "city": project.parcel.city_id,
                "construction_kind": project.kind, "cost": cost, "public": public, "recipe": recipe}),
        None => Value::Null,
    };
    record(Some(json!({"kind":"site_review","day":w.clock.current_day(),"unit":org.unit,"org":org.id,
        "authorized":org.principal().is_some_and(|actor| w.organization_can_manage(&org.id, actor)),
        "cash":org.firm.as_deref().and_then(|f| w.ledger.default_account(f)).map(|a| a.available),
        "operating_profit": org.account.as_deref().map(|account|
            w.ledger.operating_result(account, (w.clock.current_day() - REVIEW_DAYS + 1).max(0))),
        "stopped": org.firm.as_ref().is_some_and(|firm| w.enterprises.stopped.contains(firm)),
        "active_project": parcels.active.contains(&org.id),
        "home_signal": {"offered": signal.offered, "shortage": signal.shortage,
            "firm_price_supported": signal.firm_price_supported},
        "intent": intent, "candidates":candidates})));
}

pub(super) fn record_recipe_candidate(w: &InitialWorld, org: &Organization,
    project: &ConstructionStart, plant: &crate::formal_enterprise::IndustrialPlant, score: Option<f64>)
{
    if !LOG.with_borrow(|r| r.is_some())
        || !matches!(org.place.as_str(), "place:washington" | "place:new_york") { return; }
    let Some(signal) = w.industrial_opportunity(plant) else { return };
    let node = &w.macro_economy.local[&signal.center];
    let inputs: Vec<_> = plant.inputs.iter().map(|(good, quantity)| json!({
        "good":good,"required_milli":quantity,"stock":node.goods[good].inventory,
        "spot_quote_available":w.macro_economy.credit_spot_quote(&plant.polity, &signal.center, good, *quantity).is_ok()
    })).collect();
    let revenue: f64 = plant.outputs.iter().map(|(good, quantity)|
        node.goods[good].price_centimes as f64 * *quantity as f64 / 1000.).sum();
    record(Some(json!({"kind":"construction_candidate","day":w.clock.current_day(),
        "org":org.id,"project":project.id,"city":project.parcel.city_id,
        "footprint_m2":project.footprint_m2,"recipe":plant.recipe,"outputs":plant.outputs,
        "center":signal.center,"producer_cash":node.producer_cash,
        "batch_revenue":revenue,"batch_invoice":revenue.round(),
        "margin":signal.margin,"can_restart":signal.can_restart,
        "needs_replenishment":signal.needs_replenishment,"gap":signal.gap,
        "inputs":inputs,"accepted_quote_score":score,
        "scope":"Read-only recipe quotation; repeated assessment is not a payment, project or completed production"})));
}

pub(super) fn construction_observation(
    w: &InitialWorld,
    org: &Organization,
    project: &ConstructionStart,
    plant: &crate::formal_enterprise::IndustrialPlant,
    public: bool,
) -> Option<Value> {
    if !LOG.with_borrow(|r| r.is_some()) {
        return None;
    }
    let place = w.ai_calendar.sites.places.iter()
        .find(|(_, city)| **city == project.parcel.city_id)?.0;
    let center = w.credit_center(plant).ok()?;
    let node = w.macro_economy.local.get(&center)?;
    let unit = &w.macro_economy.markets()[&plant.polity];
    // Observe the exact scaled processor that the accepted order will fund.
    // A different merchandise line must not stand in for its output demand.
    let measures: Vec<_> = plant.outputs.keys().filter_map(|good| {
        let row = node.goods.get(good)?;
        let benchmark = unit.commodities.get(good)?.price_centimes;
        let orders = row.demanded + row.exports
            + node.input_orders.get(good).copied().unwrap_or(0.)
            + node.export_bids.get(good).copied().unwrap_or(0.)
            + w.macro_economy.observed_paid_replenishment_order_at(&center, good);
        let gap = (row.unmet.max(orders - row.produced - row.inventory / 7.)
            / orders.max(1.)).clamp(0., 1.);
        Some(json!({"good":good,"ask":row.price_centimes,"domestic":benchmark,
            "unmet":row.unmet,"demand":row.demanded,"total_orders":orders,
            "production":row.produced,"inventory":row.inventory,"gap":gap,
            "hit":row.price_centimes>=benchmark && gap>0.}))
    }).collect();
    let inputs: Vec<_> = plant.inputs.iter().map(|(good, milli)| json!({
        "good":good,"per_batch_milli":milli,
        "available_stock":node.goods.get(good).map(|row| row.inventory),
    })).collect();
    Some(json!({"day":w.clock.current_day(),"kind":"parcel","org":org.id,"unit":org.unit,"place":place,
        "project":project.id,"construction_kind":project.kind,"home":org.place,"public":public,
        "recipe":plant.recipe,"footprint_m2":project.footprint_m2,"center":center,
        "producer_cash":node.producer_cash,"inputs":inputs,
        "hit":measures.iter().any(|v|v["hit"]==true),"quotes":measures}))
}

struct AuditPlans(PathBuf);

impl AuditPlans {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("wwo-wave7-scenario-{}-{}",
            std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).expect("create isolated annual AI scenario directory");
        Self(path)
    }
}

impl Drop for AuditPlans {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn install_audit_plans(b: &mut WorldBootstrap) -> AuditPlans {
    let plans = AuditPlans::new();
    let root = &plans.0;
    let mut cities = Vec::new();
    // City IDs are the formal historical crosswalk; only reserve geometry is synthetic.
    for (name, city) in [("london", "reba:chandler:817"), ("berlin", "reba:chandler:162"),
        ("tokyo", "reba:chandler:1429"), ("new_york", "reba:chandler:996"),
        ("washington", "reba:chandler:1528")] {
        let file = format!("{name}.geojson");
        let reserve = |id: [i32; 2], capacity| json!({"type":"reserved_industrial", "parcel_id":id,
            "availability":"unallocated", "capacity_m2":capacity});
        let reserves = match name {
            "london" => vec![reserve([-108, -1], 4940)],
            "new_york" => Vec::new(),
            "washington" => vec![reserve([1, 1], 400), reserve([1, 2], 400)],
            _ => vec![reserve([1, 1], 400)],
        };
        fs::write(root.join(&file), json!({"wwo":{"city_id":city,"reserves":reserves}}).to_string())
            .expect("write required annual AI city plan");
        cities.push(json!({"id":city,"plan":file}));
    }
    fs::write(root.join("catalogue.json"), json!({"cities":cities}).to_string()).unwrap();
    Arc::get_mut(&mut b.enterprise_opening).unwrap().city_models = root.clone();
    b.ai_calendar = Arc::new(
        Calendar::open(
            &b.organization_directory,
            &b.world,
            &b.administrative_opening,
            root,
        )
        .unwrap(),
    );
    for (place, expected) in [("place:london", 1), ("place:berlin", 1), ("place:tokyo", 1),
        ("place:new_york", 0), ("place:washington", 2)] {
        let city = b.ai_calendar.sites.places.get(place).expect("missing required annual AI city binding");
        assert_eq!(b.ai_calendar.sites.slots[city].len(), expected, "unexpected annual AI parcels at {place}");
    }
    plans
}

fn audit_bootstrap() -> (WorldBootstrap, AuditPlans) {
    let mut b = WorldBootstrap::load().unwrap();
    // Always install the same official bindings, independently of any local map archive.
    let rows = [
        (503, "place:london", "administrative_region:gb_historic_middlesex", "british_isles_1900", 2),
        (573, "place:berlin", "administrative_region:germany_prussia_brandenburg", "german_empire", 2),
        (9544, "place:tokyo", "administrative_region:codh_jp_13", "empire_of_japan", 2),
        (9671, "place:new_york", "administrative_region:newberry_us_ny_state", "united_states_1900", 2),
        (4763, "place:rome", "modern_admin1_fallback:ITA-5422:kingdom_of_italy", "kingdom_of_italy", 2),
        (2370, "place:zurich", "modern_admin1_fallback:CHE-176:swiss_confederation", "swiss_confederation", 2),
        (8964, "place:washington", "modern_admin1_fallback:USA-3556:united_states_1900", "united_states_1900", 1),
    ];
    let places = rows.iter().map(|(id, place, ..)| (place.to_string(), json!(id)))
        .collect::<serde_json::Map<_, _>>();
    let mut admin = AdministrativeOpening::decode(&serde_json::to_vec(&json!({
        "admin":rows.iter().map(|(id, _, region, polity, level)| json!({"id":region,"admin_id":id,"level":level,
            "registration":{"polity_id":format!("state:{polity}")}})).collect::<Vec<_>>(),
        "admin_state":rows.iter().map(|(id, _, region, polity, _)| json!({"region_id":region,"admin_id":id,
            "state":{"legal_polity_id":format!("state:{polity}")}})).collect::<Vec<_>>(),
        "administrative_places":places
    })).unwrap()).unwrap();
    admin.bind_opening_governments(|p| b.organization_directory.governments.for_polity(p),
        |g| b.organization_directory.governments.contains(g)).unwrap();
    b.administrative_opening = Arc::new(admin);
    let plans = install_audit_plans(&mut b);
    (b, plans)
}
const CASES: [(&str, &str); 4] = [
    ("german_empire", "place:berlin"),
    ("empire_of_japan", "place:tokyo"),
    ("united_states_1900", "place:new_york"),
    ("swiss_confederation", "place:zurich"),
];

#[test]
fn annual_scenario_ignores_an_existing_empty_city_catalogue() {
    let mut bootstrap = WorldBootstrap::load().unwrap();
    let installed = AuditPlans::new();
    let empty = br#"{"cities":[]}"#;
    fs::write(installed.0.join("catalogue.json"), empty).unwrap();
    Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap().city_models = installed.0.clone();
    let scenario = install_audit_plans(&mut bootstrap);
    assert_ne!(scenario.0, installed.0);
    assert_eq!(bootstrap.enterprise_opening.city_models, scenario.0);
    assert_eq!(fs::read(installed.0.join("catalogue.json")).unwrap(), empty);
    assert_eq!(bootstrap.ai_calendar.sites.places.len(), 5);
}

#[test]
#[ignore = "annual native acceptance run; set WWO_WAVE7_EXPORT to retain the decision log"]
fn wave7_native_year() {
    let (b, _plans) = audit_bootstrap();
    let mut w = b.create("country_fra").unwrap();
    for place in ["place:new_york", "place:berlin", "place:tokyo", "place:washington"] {
        w.register_arrival_organizations(place).unwrap();
    }
    w.refresh_administrative_markets();
    let de = "organization:gov_german_empire";
    let jp = "organization:gov_empire_of_japan";
    let cases: Vec<_> = CASES
        .iter()
        .map(|&(unit, place)| {
            (
                unit,
                format!("organization:gov_{unit}"),
                w.administrative_opening.places[place],
                w.stock_center(unit, place),
            )
        })
        .collect();
    for (unit, gov, _, _) in &cases {
        let account = w.ledger.treasury_account(gov).unwrap();
        let market = &w.macro_economy.markets()[*unit];
        let reserves = w.ledger.market_cash(&market.id) + market.gold_reserve_units.floor() as i64;
        let target = if gov == de { 400_000 } else if gov == jp { 1_000 } else { 8_000 };
        w.macro_economy.remit_levy(unit, &mut w.ledger, &account, 0, target.min(reserves / 2)).unwrap();
    }
    // A paid merchant contract and a depleted Swiss raw-material reserve are opening conditions.
    for (city, fee) in [("london", 400), ("new_york", 160), ("berlin", 160), ("tokyo", 160), ("washington", 160)] {
        let merchant = format!("organization:opening_{city}_merchant");
        let recipient = w.organization(&merchant).unwrap().account.clone().unwrap();
        w.ledger.transfer(&format!("wave7_service_{city}"), "account:opening_paris_workshop", &recipient,
            fee, 0, "service_fee", &merchant).unwrap();
    }
    let swiss_centers: Vec<_> = w.macro_economy.local.iter()
        .filter(|(_, n)| n.unit == "swiss_confederation").map(|(id, _)| id.clone()).collect();
    for center in swiss_centers {
        for good in ["coal", "iron_ore"] {
            w.macro_economy.set_test_local_inventory(&center, good, 0.);
        }
    }
    w.recruit_army("army:wave7_berlin", de, "place:berlin", 100, 5).unwrap();
    w.recruit_army("army:wave7_tokyo", jp, "place:tokyo", 100, 5).unwrap();
    w.apply_diplomatic_order(DiplomaticOrder {
        id: "wave7_opening_war".into(),
        issuer: de.into(),
        counterparty: jp.into(),
        decision: DiplomaticAction::DeclareWar,
    })
    .unwrap();
    // Inherited national war fatigue and damaged household purchasing power are scenario opening conditions.
    // Set them once. Every subsequent change is made by the daily simulation.
    let mut save = w.snapshot();
    for (_, gov, _, center) in &cases {
        if gov == de || gov == jp {
            let r = &mut save["local_markets"][center];
            r["nutrition"] = json!(0.20);
            r["satisfaction"] = json!(0.30);
            if gov == jp {
                save["armies"]["war"]["countries"][gov] = json!({"war_exhaustion":7100,"days_at_war":140});
            }
        }
    }
    w = b.restore_native(serde_json::from_value(save).unwrap()).unwrap();
    let mut days = Vec::new();
    let mut events = Vec::new();
    let mut seen = BTreeSet::new();
    LOG.with_borrow_mut(|r| *r = Some(Vec::new()));
    let washington = "organization:opening_washington_merchant";
    let review = 1 + w.ai_calendar.days.iter().position(|b| b.enterprises.iter().any(|id| id == washington)).unwrap() as i64;
    for day in 1..=365 {
        if day == REVIEW_DAYS + review {
            // The second paid delivery contract falls before the inland merchant's scheduled review.
            let account = w.organization(washington).unwrap().account.clone().unwrap();
            let treasury = w.ledger.treasury_account(&cases[2].1).unwrap();
            w.ledger.transfer("wave7_washington_delivery", &treasury, &account,
                160, w.clock.snapshot().total_minutes, "service_fee", washington).unwrap();
            events.push(json!({"day":day,"unit":cases[2].0,"kind":"scenario","shock":"delivery_contract","paid":160}));
        }
        if day == 21 {
            // Non-food purchasing-power shock in Berlin after the emergency ration has covered meals.
            // The normal market settlement computes unrest and the government chooses its own response.
            let center = &cases[0].3;
            let node = w.macro_economy.local.get_mut(center).unwrap();
            node.nutrition = 0.85;
            node.satisfaction = 0.05;
            events.push(json!({"day":day,"unit":cases[0].0,"kind":"scenario","shock":"basic_consumption"}));
        }
        if day == 81 {
            // The US forestry firm exchanges liquid retained earnings for long-term bank equity.
            // It must subsequently meet the ordinary bank reserve and debt-service tests to expand.
            let bank = "organization:civic_us_morgan";
            let owner = "firm:finch_pruyn_forest";
            if !w.private_credit().banks.contains_key(bank) {
                w.register_commercial_bank(bank, Default::default()).unwrap();
            }
            let liquid = w.ledger.default_account(owner).unwrap().available;
            let subscribed = (liquid - 450).max(0);
            if subscribed > 0 {
                w.subscribe_bank_capital("wave7_illiquid_forestry_equity", bank, owner, subscribed).unwrap();
                events.push(json!({"day":day,"unit":cases[2].0,"kind":"scenario","shock":"equity_subscription","paid":subscribed}));
            }
        }
        let before = w.diplomatic_events().len();
        let fiscals: Vec<_> = cases.iter().map(|(_, g, _, _)| w.tax_rates(g).unwrap()).collect();
        let motions: Vec<_> = cases
            .iter()
            .map(|(_, g, _, _)| {
                w.regime_government(g)
                    .map_or((0, false), |v| (v.records.len(), v.motion.is_some()))
            })
            .collect();
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(w.clock.current_day(), day);
        for (i, (unit, gov, district, center)) in cases.iter().enumerate() {
            let rates = w.tax_rates(gov).unwrap();
            let u = w.administration().get(*district).unwrap().unrest_bp;
            let n = &w.macro_economy.local[center];
            let balance = w.ledger.default_account(gov).map_or(0, |a| a.available);
            days.push(
                json!({"day":day,"unit":unit,"treasury":balance,"tax":rates.domestic_bp,"tariff":rates.import_bp,
                "unrest":u,"nutrition":n.nutrition,"fatigue":w.war_exhaustion(gov).map_or(0,|s|s.war_exhaustion),
                "ideology_bp":w.district_ideology_bps(*district).ok()}),
            );
            if rates != fiscals[i] {
                events.push(json!({"day":day,"unit":unit,"kind":"tax","from":fiscals[i],"to":rates}));
            }
            if let Some(g) = w.regime_government(gov) {
                if g.records[motions[i].0..]
                    .iter()
                    .any(|r| matches!(r.action, GovernmentAction::Ratified { .. }))
                {
                    events.push(json!({"day":day,"unit":unit,"kind":"reform"}));
                } else if !motions[i].1 && g.motion.is_some() {
                    events.push(json!({"day":day,"unit":unit,"kind":"reform_proposal"}));
                }
            }
        }
        for e in &w.diplomatic_events()[before..] {
            if e.order.id.starts_with("ai_")
                && matches!(
                    e.order.decision,
                    DiplomaticAction::Armistice { .. } | DiplomaticAction::MakePeace { .. }
                )
            {
                events.push(json!({"day":day,"kind":"peace","unit":e.order.issuer.trim_start_matches("organization:gov_"),"order":e.order}));
            }
        }
        for r in w.district_decisions().filter(|r| r.minute / MINUTES_PER_DAY == day) {
            events.push(
                json!({"day":day,"kind":match r.order.action {DistrictAction::GrainRelief{..}=>"relief",_=>"police"},
                "unit":r.order.government.trim_start_matches("organization:gov_"),"order":r}),
            );
        }
        for (id, r) in &w.private_credit().investments {
            if !r.expansion || !seen.insert(id.clone()) {
                continue;
            }
            let loan = w.private_credit().loans.get(id.trim_start_matches("machine:"));
            events.push(json!({"day":day,"kind":"capacity","unit":w.organization(&r.organization).unwrap().unit,
                "firm":r.organization,"paid":r.amount,"principal":loan.map_or(0,|l|l.order.principal),"bank":loan.map(|l|&l.order.lender)}));
        }
        if day % 30 == 0 {
            eprintln!("wave7 native day {day}");
        }
    }
    events.extend(LOG.with_borrow_mut(|r| r.take().unwrap()));
    events.sort_by_key(|v| v["day"].as_i64());
    // Keep the actual completed trajectory available when an acceptance assertion fails.
    if let Some(d) = std::env::var_os("WWO_WAVE7_EXPORT") {
        let p = std::path::Path::new(&d);
        fs::create_dir_all(p).unwrap();
        let log = json!({"days":&days,"events":&events,"scenario":"One world, four economies. Germany and Japan begin at war. Japan inherits 7100 bp exhaustion. Germany and Japan begin with damaged nutrition and consumption. Switzerland opens with depleted coal and iron. Five paid merchant contracts in London, New York, Berlin, Tokyo and Washington. New York has no vacant industrial lot. The neighboring Washington market offers two vacant lots, and its merchant receives a paid federal delivery contract before its second review. Day 21 Berlin non-food consumption shock. Day 81 US forestry firm subscribes cash above 450 centimes in bank equity. One-time paid treasury levies. Every run uses an isolated deterministic city-plan scenario with the two Washington parcels open for competing firms."});
        fs::write(p.join("wave7_a_ai_decisions.json"), serde_json::to_vec(&log).unwrap()).unwrap();
    }
    assert_eq!(days.len(), 365 * cases.len());
    // Report every unmet acceptance condition from this completed year. Retain
    // the original requirements, while avoiding a new annual rerun per symptom.
    let mut missing = Vec::new();
    if !events.iter().any(|e| e["kind"] == "tax") { missing.push("tax".to_owned()); }
    if !events.iter().any(|e| e["construction_kind"] == "new_factory"
        && e["home"] != e["place"] && e["hit"] == true) {
        missing.push("cross-district construction".to_owned());
    }
    for financed in [false, true] {
        if !events.iter().any(|e| e["kind"] == "capacity" && e["bank"].is_string() == financed) {
            missing.push(format!("capacity investment, bank financed: {financed}"));
        }
    }
    for action in ["relief", "police", "reform", "peace"] {
        if !events.iter().any(|e| e["kind"] == action) { missing.push(format!("settled {action}")); }
    }
    w.validate_private_credit().unwrap();
    assert_eq!(w.ledger.cash_conservation().0, w.ledger.cash_conservation().1);
    let construction: Vec<_> = events.iter().filter(|e|
        matches!(e["kind"].as_str(), Some("site_review" | "parcel" | "capacity"))).collect();
    assert!(missing.is_empty(), "missing annual acceptance: {missing:?}; actual investment observations: {}",
        serde_json::to_string(&construction).unwrap());
}
