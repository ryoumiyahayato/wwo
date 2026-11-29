//! Observations are recorded after accepted domain orders; ordinary play has no telemetry.
use super::super::{
    bulk_trade::tests::three_continent_bootstrap,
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
        "project":project.id,"public":public,"hit":measures.iter().any(|v|v["hit"]==true),"quotes":measures}),
    )
}

fn audit_bootstrap() -> WorldBootstrap {
    let mut b = three_continent_bootstrap();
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
    let _plan = crate::formal_bootstrap::enterprise_construction::tests::london_plan(&mut b, "wave7_audit");
    let mut w = b.create("country_fra").unwrap();
    w.register_arrival_organizations("place:new_york").unwrap();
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
    let merchant = "organization:opening_london_merchant";
    let recipient = w.organization(merchant).unwrap().account.clone().unwrap();
    w.ledger.transfer("wave7_london_service", "account:opening_paris_workshop", &recipient,
        400, 0, "service_fee", merchant).unwrap();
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
    for day in 1..=365 {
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
    w.validate_private_credit().unwrap();
    assert_eq!(w.ledger.cash_conservation().0, w.ledger.cash_conservation().1);
    if let Some(d) = std::env::var_os("WWO_WAVE7_EXPORT") {
        let p = std::path::Path::new(&d);
        fs::create_dir_all(p).unwrap();
        let log = json!({"days":days,"events":events,"scenario":"One world, four economies. Germany and Japan begin at war. Japan inherits 7100 bp exhaustion. Germany and Japan begin with damaged nutrition and consumption. Switzerland opens with depleted coal and iron. One paid London merchant contract. One-time paid treasury levies. London parcel fixture in source-only builds."});
        fs::write(p.join("wave7_a_ai_decisions.json"), serde_json::to_vec(&log).unwrap()).unwrap();
    }
}
