//! Observations are recorded after accepted domain orders; ordinary play has no telemetry.
use super::super::{
    bulk_trade::tests::three_continent_markets,
    organization_diplomacy::{DiplomaticAction, DiplomaticOrder},
    regime::{DistrictAction, GovernmentAction},
    WorldBootstrap, MINUTES_PER_DAY,
};
use super::*;
use serde_json::{json, Value};
use std::{cell::RefCell, fs};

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
    if !LOG.with_borrow(|r| r.is_some()) || w.clock.current_day() > 2 * REVIEW_DAYS
        || !matches!(org.place.as_str(), "place:washington" | "place:new_york") { return; }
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
        json!({"place":place,"center":center,"installed_parcels":w.ai_calendar.sites.slots.get(city).map_or(0, |p| p.len()),"goods":goods})
    }).collect();
    record(Some(json!({"kind":"site_review","day":w.clock.current_day(),"unit":org.unit,"org":org.id,
        "authorized":org.principal().is_some_and(|actor| w.organization_can_manage(&org.id, actor)),
        "cash":org.firm.as_deref().and_then(|f| w.ledger.default_account(f)).map(|a| a.available),
        "candidates":candidates})));
}

pub(super) fn construction_observation(
    w: &InitialWorld,
    org: &Organization,
    project: &ConstructionStart,
    public: bool,
) -> Option<Value> {
    if !LOG.with_borrow(|r| r.is_some()) {
        return None;
    }
    let place = w
        .ai_calendar
        .sites
        .places
        .iter()
        .find(|(_, city)| **city == project.parcel.city_id)?
        .0;
    let center = w.stock_center(&org.unit, place);
    let unit = &w.macro_economy.markets()[&org.unit];
    let measures: Vec<_> = org
        .goods
        .iter()
        .filter_map(|good| {
            let r = w.macro_economy.local_good(&center, good)?;
            let benchmark = unit.commodities.get(good)?.price_centimes;
            Some(
                json!({"good":good,"ask":r.price_centimes,"domestic":benchmark,"unmet":r.unmet,
            "demand":r.demanded,"production":r.produced,"inventory":r.inventory,
            "hit":r.price_centimes>=benchmark && (r.unmet>0. || r.produced<r.demanded && r.inventory<7.*r.demanded)}),
            )
        })
        .collect();
    Some(
        json!({"day":w.clock.current_day(),"kind":"parcel","org":org.id,"unit":org.unit,"place":place,
        "project":project.id,"construction_kind":project.kind,"home":org.place,"public":public,"hit":measures.iter().any(|v|v["hit"]==true),"quotes":measures}),
    )
}

fn audit_bootstrap() -> WorldBootstrap {
    // Same official DC binding used by the administrative-market regression.
    let mut b = three_continent_markets(&[(8964, "place:washington",
        "modern_admin1_fallback:USA-3556:united_states_1900", "united_states_1900", 1)]);
    b.ai_calendar = Arc::new(
        Calendar::open(
            &b.organization_directory,
            &b.world,
            &b.administrative_opening,
            &b.enterprise_opening.city_models,
        )
        .unwrap(),
    );
    b
}
const CASES: [(&str, &str); 4] = [
    ("german_empire", "place:berlin"),
    ("empire_of_japan", "place:tokyo"),
    ("united_states_1900", "place:new_york"),
    ("swiss_confederation", "place:zurich"),
];

#[test]
#[ignore = "annual native acceptance run; set WWO_WAVE7_EXPORT to retain the decision log"]
fn wave7_native_year() {
    let mut b = audit_bootstrap();
    let plans = crate::formal_bootstrap::enterprise_construction::tests::london_plan(&mut b, "wave7_audit");
    if plans.is_some() {
        let root = &b.enterprise_opening.city_models;
        let path = root.join("catalogue.json");
        let mut catalogue: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        // City IDs come from the formal candidate crosswalk. Only reserve geometry is synthetic.
        for (name, city) in [("berlin", "reba:chandler:162"), ("tokyo", "reba:chandler:1429"),
                             ("new_york", "reba:chandler:996"), ("washington", "reba:chandler:1528")] {
            let file = format!("{name}.geojson");
            let reserve = |id: i32| json!({"type":"reserved_industrial","parcel_id":[1,id],
                "availability":"unallocated","capacity_m2":400});
            // New York's opening lot is already occupied. Both firms may bid for Washington's two lots.
            let reserves = match name {
                "new_york" => Vec::new(),
                "washington" => vec![reserve(1), reserve(2)],
                _ => vec![reserve(1)],
            };
            fs::write(root.join(&file), json!({"wwo":{"city_id":city,"reserves":reserves}}).to_string()).unwrap();
            catalogue["cities"].as_array_mut().unwrap().push(json!({"id":city,"plan":file}));
        }
        fs::write(path, catalogue.to_string()).unwrap();
        b.ai_calendar = Arc::new(Calendar::open(&b.organization_directory, &b.world,
            &b.administrative_opening, root).unwrap());
    }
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
    if plans.is_some() {
        // The cross-city siting scenario has two available plots in Washington
        // but the merchant's saleable food stocks are warehoused in New York.
        // Move existing opening stock between its two domestic warehouses. Local
        // households, importers and factory owners still bid and pay normally.
        let unit = "united_states_1900";
        let inland = w.stock_center(unit, "place:washington");
        let port = w.stock_center(unit, "place:new_york");
        for good in ["flour", "bread", "pulses"] {
            let moved = w.macro_economy.local[&inland].goods[good].inventory;
            let stock = w.macro_economy.local[&port].goods[good].inventory;
            w.macro_economy.set_test_local_inventory(&inland, good, 0.);
            w.macro_economy.set_test_local_inventory(&port, good, stock + moved);
        }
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
    let food_review = 1 + w.ai_calendar.days.iter().position(|batch| batch.taxes.iter().any(|u| u == "german_empire")).unwrap() as i64;
    let farm = "firm:dalrymple_farm";
    let farm_org = "organization:dalrymple_farm";
    let farm_review = 1 + w.ai_calendar.days.iter().position(|batch| batch.plants.iter().any(|id| id == farm_org)).unwrap() as i64;
    for day in 1..=365 {
        if day == food_review + REVIEW_DAYS {
            // An exogenous food-consumption shock coincides with the scheduled
            // review. The legal order must still buy a real, available staple.
            let node = w.macro_economy.local.get_mut(&cases[0].3).unwrap();
            node.nutrition = 0.12;
            node.satisfaction = 0.22;
            events.push(json!({"day":day,"unit":cases[0].0,"kind":"scenario","shock":"food_consumption"}));
        }
        if day == REVIEW_DAYS + review {
            // The second paid delivery contract falls before the inland merchant's scheduled review.
            let account = w.organization(washington).unwrap().account.clone().unwrap();
            let treasury = w.ledger.treasury_account(&cases[2].1).unwrap();
            w.ledger.transfer("wave7_washington_delivery", &treasury, &account,
                160, w.clock.snapshot().total_minutes, "service_fee", washington).unwrap();
            events.push(json!({"day":day,"unit":cases[2].0,"kind":"scenario","shock":"delivery_contract","paid":160}));
        }
        if day == food_review {
            // Non-food purchasing-power shock in Berlin after the emergency ration has covered meals.
            // The normal market settlement computes unrest and the government chooses its own response.
            let center = &cases[0].3;
            let node = w.macro_economy.local.get_mut(center).unwrap();
            node.nutrition = 0.85;
            node.satisfaction = 0.05;
            events.push(json!({"day":day,"unit":cases[0].0,"kind":"scenario","shock":"basic_consumption"}));
        }
        // In the controlled scenario the farm accepts bank-equity subscriptions
        // while awaiting its next physical expansion. Price, deliveries, normal
        // credit decisions and installment coverage are settled by the world.
        let awaiting_finance = plans.is_some() && day >= 74 && !w.private_credit().loans().any(|l|
            l.order.borrower == farm_org && l.order.purpose == super::super::finance::private_credit::LoanPurpose::Expansion);
        if awaiting_finance && (day + 3 - farm_review).rem_euclid(REVIEW_DAYS) == 0 {
            // Demand deposits are liquid assets too. Withdraw them through the
            // ordinary bank queue before exchanging the farm's cash for equity.
            let owner = farm;
            let claims:Vec<_>=w.private_credit().banks().filter_map(|bank|
                bank.deposits.get(owner).filter(|v|**v>0).map(|v|(bank.organization.clone(),*v))).collect();
            for (bank,claim) in claims {
                w.request_bank_withdrawal(&bank,owner,claim).unwrap();
            }
        }
        let eligible = || {
            let plant = &w.enterprise_opening.industry[farm];
            let Some(signal) = w.industrial_opportunity(plant) else { return false; };
            signal.feasible && signal.gap > 0. && signal.margin > 0.
                && w.ledger.operating_result(&plant.account(), day - REVIEW_DAYS + 1) > 0
                && w.macro_economy.credit_spot_quote(&plant.polity, &signal.center, "machinery", 1000).is_ok()
        };
        if awaiting_finance && (day - farm_review).rem_euclid(REVIEW_DAYS) == 0 && eligible() {
            let bank = "organization:civic_us_morgan";
            let owner = farm;
            if !w.private_credit().banks.contains_key(bank) {
                w.register_commercial_bank(bank, Default::default()).unwrap();
            }
            let liquid = w.ledger.default_account(owner).unwrap().available;
            // Keep one installment plus a liquidity cushion at the actual
            // machine quote. A fixed 450 only covered that exposure at the old
            // 1,172-centime quote, even for an otherwise profitable operator.
            let plant = &w.enterprise_opening.industry[owner];
            let center = w.credit_center(plant).unwrap();
            let quote = w.macro_economy.local[&center].goods["machinery"].price_centimes;
            let reserve = (3 * quote + 7) / 8;
            let subscribed = (liquid - reserve).max(0);
            if subscribed > 0 {
                w.subscribe_bank_capital(&format!("wave7_farm_equity_{day}"), bank, owner, subscribed).unwrap();
                events.push(json!({"day":day,"unit":cases[2].0,"kind":"scenario","shock":"equity_subscription","paid":subscribed,"machinery_quote":quote,"cash_reserve":reserve}));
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
    assert_eq!(days.len(), 365 * cases.len());
    assert!(events.iter().any(|e| e["kind"] == "tax"));
    if plans.is_some() {
        // This is the controlled source-only scenario. Installed city plans may offer different sites.
        assert!(events.iter().any(|e| e["construction_kind"] == "new_factory"
            && e["home"] != e["place"] && e["hit"] == true));
        for financed in [false, true] {
            assert!(events.iter().any(|e| e["kind"] == "capacity" && e["bank"].is_string() == financed),
                "missing expansion with bank financing={financed}; actual expansions {:?}",
                events.iter().filter(|e| e["kind"] == "capacity").collect::<Vec<_>>());
        }
        for action in ["relief", "police", "reform", "peace"] {
            assert!(events.iter().any(|e| e["kind"] == action), "missing settled {action}");
        }
        for city in ["berlin", "tokyo", "new_york", "washington"] {
            fs::remove_file(b.enterprise_opening.city_models.join(format!("{city}.geojson"))).unwrap();
        }
    }
    w.validate_private_credit().unwrap();
    assert_eq!(w.ledger.cash_conservation().0, w.ledger.cash_conservation().1);
    if let Some(d) = std::env::var_os("WWO_WAVE7_EXPORT") {
        let p = std::path::Path::new(&d);
        fs::create_dir_all(p).unwrap();
        let log = json!({"days":days,"events":events,"scenario":"One world, four economies. Germany and Japan begin at war. Japan inherits 7100 bp exhaustion. Germany and Japan begin with damaged nutrition and consumption. Switzerland opens with depleted coal and iron. Five paid merchant contracts in London, New York, Berlin, Tokyo and Washington. New York has no vacant industrial lot. The neighboring Washington market offers two vacant lots, and its merchant receives a paid federal delivery contract before its second review. Different shocks on consecutive Berlin reviews: first non-food purchasing power, then food consumption. Day 74 US farm requests its bank deposits. Day 77 it subscribes cash above three eighths of the prevailing machinery quote in bank equity. One-time paid treasury levies. Source-only builds use registered historical city plans with the two Washington parcels open for competing firms."});
        fs::write(p.join("wave7_a_ai_decisions.json"), serde_json::to_vec(&log).unwrap()).unwrap();
    }
}
