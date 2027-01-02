use super::*;
use crate::formal_bootstrap::{bulk_trade::tests::three_continent_markets,
    enterprise_construction::tests::{industrial_plans, TestPlans}, WorldBootstrap};
use crate::formal_save::{read_native_slot, write_native_slot};
use std::fs;

const CITIES: [(&str, &str, &str); 3] = [
    ("berlin", "reba:chandler:162", "german_empire"),
    ("tokyo", "reba:chandler:1429", "empire_of_japan"),
    ("new_york", "reba:chandler:996", "united_states_1900"),
];
// Fixed offers for 36 m². Retain sub-centime price ticks until each invoice is rounded.
const INPUTS: [(&str, f64, i64, i64); 3] = [
    ("cement", 125.25, 144, 19), ("steel", 430., 36, 16), ("lumber", 180., 36, 7)
];

fn opening() -> (WorldBootstrap, InitialWorld, TestPlans) {
    let mut b = three_continent_markets(&[]);
    let plans = industrial_plans(&mut b, &CITIES.map(|(city, key, _)| (city, key, 36)));
    let w = b.create("empire_of_japan").unwrap();
    (b, w, plans)
}

// London's fuel merchant trades candles and matches. This workshop needs no
// technology license and has the same recipe under legacy and current terms.
const LONDON: (&str, &str, &str) = ("london", "reba:chandler:817", "british_isles_1900");
const TREASURY_OWNER: &str = "organization:gov_british_isles_1900";

fn funding_opening() -> (WorldBootstrap, InitialWorld, TestPlans) {
    let mut b = three_continent_markets(&[
        (531, "place:london", "administrative_region:gb_historic_surrey", LONDON.2, 2),
    ]);
    let plans = industrial_plans(&mut b, &[(LONDON.0, LONDON.1, 36)]);
    let w = b.create(LONDON.2).unwrap();
    (b, w, plans)
}

fn order(w: &mut InitialWorld, (city, key, unit): (&str, &str, &str)) -> (ConstructionStart, String, String) {
    let place = format!("place:{city}");
    w.register_arrival_organizations(&place).unwrap();
    assert_eq!(w.market_unit_at(&place), Some(unit));
    let project = ConstructionStart {
        id: format!("construction:materials_{city}"),
        organization: format!("organization:opening_{city}_merchant"),
        kind: ConstructionKind::Expansion,
        parcel: CityParcel { city_id: key.into(), parcel_id: [1, 1] },
        footprint_m2: 36,
    };
    let org = w.organization(&project.organization).unwrap();
    let actor = org.principal().unwrap().to_owned();
    let account = org.account.clone().unwrap();
    w.ledger.transfer(&format!("fee:{city}"), "account:opening_paris_workshop", &account,
        200, 0, "service_fee", &project.organization).unwrap();
    let center = w.stock_center(unit, &place);
    for (good, price, ..) in INPUTS {
        w.macro_economy.set_test_local_inventory(&center, good, 1.);
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(price);
    }
    (project, actor, center)
}

fn conserved(w: &InitialWorld) {
    let (cash, authorized) = w.ledger.cash_conservation();
    assert_eq!(cash - authorized, 0);
}

#[test]
fn expansion_buys_once_at_local_quotes_on_three_continents() {
    let (_b, mut w, _plans) = opening();
    for case @ (_, _, unit) in CITIES {
        let (p, actor, center) = order(&mut w, case);
        let firm = w.organization(&p.organization).unwrap().firm.clone().unwrap();
        let market = w.macro_economy.markets()[unit].id.clone();
        let before = w.ledger.default_account(&firm).unwrap().cash;
        let seller = w.ledger.market_cash(&market);
        let due = w.macro_economy.local[&center].receipts_due;
        let aggregate = INPUTS.map(|(g, ..)| w.macro_economy.markets()[unit].commodities[g].inventory);
        let money = w.ledger.cash_conservation();
        for _ in 0..2 {
            let row = w.start_enterprise_construction(&actor, p.clone()).unwrap();
            assert_eq!(row.phase(), ConstructionPhase::Building);
            assert_eq!(row.transitions.len(), 1);
        }
        assert_eq!(before - w.ledger.default_account(&firm).unwrap().cash, 36 + 42);
        assert_eq!(w.ledger.market_cash(&market) - seller, 36 + 42);
        let local = &w.macro_economy.local[&center];
        assert_eq!(local.receipts_due - due, 42);
        for ((good, _, milli, bill), stock) in INPUTS.into_iter().zip(aggregate) {
            let quantity = milli as f64 / 1000.;
            assert_eq!(local.goods[good].inventory, 1. - quantity);
            assert_eq!(w.macro_economy.markets()[unit].commodities[good].inventory, stock - quantity);
            assert_eq!(w.ledger.payment(&receipt(&p, good)).unwrap().amount, bill);
        }
        assert_eq!(w.ledger.cash_conservation(), money);
        conserved(&w);
    }
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    for (city, ..) in CITIES {
        let id = format!("construction:materials_{city}");
        let record = &w.enterprises.construction.0[&id];
        assert_eq!(record.phase(), ConstructionPhase::Completed);
        assert!(w.organization(&record.economy.as_ref().unwrap().plant.organization()).is_some());
    }
    conserved(&w);
}

fn rejected(w: &mut InitialWorld, p: &ConstructionStart, actor: &str, center: &str, reason: &str) {
    let ledger = w.ledger.snapshot();
    let stock = serde_json::to_value(&w.macro_economy.local[center]).unwrap();
    let unit = w.macro_economy.local[center].unit.clone();
    let before = INPUTS.map(|(g, ..)| w.macro_economy.markets()[&unit].commodities[g].inventory);
    let revision = (w.city_parcel_revision(), w.macro_economy.stock_revision());
    let err = w.start_enterprise_construction(actor, p.clone()).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::WouldBlock, "{err}");
    assert!(err.to_string().contains(reason), "{err}");
    assert!(w.ledger.snapshot() == ledger);
    assert_eq!(serde_json::to_value(&w.macro_economy.local[center]).unwrap(), stock);
    assert_eq!(INPUTS.map(|(g, ..)| w.macro_economy.markets()[&unit].commodities[g].inventory), before);
    assert_eq!((w.city_parcel_revision(), w.macro_economy.stock_revision()), revision);
    assert!(w.construction_records().all(|r| r.project.id != p.id));
    conserved(w);
}

#[test]
fn short_cement_steel_or_lumber_rejects_the_whole_order() {
    let (_b, mut w, _plans) = opening();
    let (p, actor, center) = order(&mut w, CITIES[2]);
    for (good, _, milli, _) in INPUTS {
        w.macro_economy.set_test_local_inventory(&center, good, (milli - 1) as f64 / 1000.);
        rejected(&mut w, &p, &actor, &center, good);
        w.macro_economy.set_test_local_inventory(&center, good, 1.);
    }
    w.start_enterprise_construction(&actor, p).unwrap();
    conserved(&w);
}

#[test]
fn reserved_cash_cannot_pay_the_last_centime_of_an_order() {
    let (_b, mut w, _plans) = opening();
    let (p, actor, center) = order(&mut w, CITIES[0]);
    let firm = w.organization(&p.organization).unwrap().firm.as_deref().unwrap();
    let balance = w.ledger.default_account(firm).unwrap();
    let (account, hold) = (balance.account_id.to_owned(), balance.available - 77);
    w.ledger.reserve("construction:hold", &account, hold).unwrap();
    rejected(&mut w, &p, &actor, &center, "funds");
    w.ledger.release("construction:hold", 1).unwrap();
    w.start_enterprise_construction(&actor, p).unwrap();
    conserved(&w);
}

#[test]
fn public_construction_charges_the_treasury_for_work_and_all_materials() {
    let (b, mut w, _plans) = funding_opening();
    let (p, actor, center) = order(&mut w, LONDON);
    let owner = TREASURY_OWNER;
    let treasury = w.ledger.treasury_account(owner).unwrap();
    w.macro_economy.fund_scenario_treasury(LONDON.2, &mut w.ledger, &treasury, 0, 1_000).unwrap();
    let firm = w.organization(&p.organization).unwrap().firm.clone().unwrap();
    let before = w.ledger.default_account(&firm).unwrap().cash;
    let funds = w.ledger.default_account(owner).unwrap().cash;
    let market = w.macro_economy.markets()[LONDON.2].id.clone();
    let seller = w.ledger.market_cash(&market);
    w.start_funded_construction(&actor, p.clone(), Some(owner)).unwrap();
    assert_eq!(w.delivery_minute(&p), Some(0));
    assert_eq!(w.construction_funding(&w.enterprises.construction.0[&p.id]), Some((owner, true, None)));
    assert_eq!(w.ledger.default_account(&firm).unwrap().cash, before);
    assert_eq!(funds - w.ledger.default_account(owner).unwrap().cash, 78);
    assert_eq!(w.ledger.market_cash(&market) - seller, 78);
    for (good, _, milli, price) in INPUTS {
        assert!(w.ledger.has_payment(&receipt(&p, good), &treasury, &format!("account:market_receipts:{market}"),
            price, "public_construction", &reference(&center, good, milli)));
    }
    conserved(&w);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let record = &w.enterprises.construction.0[&p.id];
    assert_eq!(record.phase(), ConstructionPhase::Completed);
    let plant = &record.economy.as_ref().unwrap().plant;
    assert_eq!(plant.recipe, "match_and_candle_works");
    let branch = plant.organization();
    let basis = w.organization(&branch).unwrap().basis;
    assert_eq!(basis, "已竣工的生产车间，建设费由国库直接支付");
    let resumed = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    assert_eq!(resumed.organization(&branch).unwrap().basis, basis);
}

#[test]
fn legacy_grant_and_contractor_payment_have_different_payers() {
    let (_b, mut w, _plans) = funding_opening();
    let (mut p, actor, _) = order(&mut w, LONDON);
    p.id = "construction:ai_legacy_grant".into();
    let owner = TREASURY_OWNER;
    let treasury = w.ledger.treasury_account(owner).unwrap();
    w.macro_economy.fund_scenario_treasury(LONDON.2, &mut w.ledger, &treasury, 0, 1_000).unwrap();
    let firm = w.organization(&p.organization).unwrap().firm.clone().unwrap();
    let e = w.prepare_construction_economy(&p, None).unwrap();
    w.ledger.transfer(&p.id, &treasury, &e.payer, e.cost, 0, "public_construction", &p.id).unwrap();
    w.enterprises.construction.0.insert(p.id.clone(), ConstructionRecord {
        prior_parcel_events: Some(0), project: p.clone(), enterprise_id: firm.clone(),
        expansion_site: w.organization(&p.organization).unwrap().site.clone(),
        transitions: vec![ConstructionTransition { phase: ConstructionPhase::Building, minute: 0, actor }],
        economy: None,
    });
    assert_eq!(w.construction_funding(&w.enterprises.construction.0[&p.id]), None);
    w.advance_enterprise_construction_day().unwrap();
    assert_eq!(w.delivery_minute(&p), Some(0));
    assert_eq!(w.enterprises.construction.0[&p.id].economy.as_ref().unwrap().plant, e.plant);
    assert_eq!(w.construction_funding(&w.enterprises.construction.0[&p.id]), Some((firm.as_str(), false, Some(owner))));
    assert!(w.ledger.has_payment(&format!("construction-capital:{}", p.id), &e.payer, &e.contractor,
        e.cost, "capital_equipment", &p.id));
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.advance_enterprise_construction_day().unwrap();
    assert_eq!(w.enterprises.construction.0[&p.id].phase(), ConstructionPhase::Completed);
    assert_eq!(w.organization(&e.plant.organization()).unwrap().basis, "已竣工的生产车间，企业获政府补助后支付建设费");
    conserved(&w);
}

#[test]
fn legacy_paid_work_waits_for_delivery_and_never_pays_twice() {
    let (b, mut w, _plans) = opening();
    let (p, actor, center) = order(&mut w, CITIES[0]);
    let e = w.prepare_construction_economy(&p, None).unwrap();
    let firm = w.organization(&p.organization).unwrap().firm.clone().unwrap();
    let market = &w.macro_economy.markets()[&e.plant.polity].id;
    w.ledger.ensure_market_seller(market).unwrap();
    w.ledger.transfer(&p.id, &e.payer, &e.contractor, e.cost, 0, &e.kind, &p.id).unwrap();
    w.enterprises.construction.0.insert(p.id.clone(), ConstructionRecord {
        prior_parcel_events: Some(0), project: p.clone(), enterprise_id: firm.clone(),
        expansion_site: w.organization(&p.organization).unwrap().site.clone(),
        transitions: vec![ConstructionTransition { phase: ConstructionPhase::Building, minute: 0, actor: actor.clone() }],
        economy: Some(e),
    });
    w.macro_economy.set_test_local_inventory(&center, "cement", 0.);
    let mut w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    let ledger = w.ledger.snapshot();
    w.advance_enterprise_construction_day().unwrap();
    assert!(w.ledger.snapshot() == ledger);
    assert!(w.change_enterprise_construction(&actor, &p.id, ConstructionPhase::Building, ConstructionPhase::Completed).is_err());
    let cash = w.ledger.default_account(&firm).unwrap().cash;
    w.macro_economy.set_test_local_inventory(&center, "cement", 1.);
    w.advance_enterprise_construction_day().unwrap();
    assert_eq!(w.ledger.default_account(&firm).unwrap().cash, cash - 42);
    assert_eq!(w.enterprises.construction.0[&p.id].phase(), ConstructionPhase::Building);
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.advance_enterprise_construction_day().unwrap();
    assert_eq!(w.enterprises.construction.0[&p.id].phase(), ConstructionPhase::Completed);
    assert_eq!(w.ledger.default_account(&firm).unwrap().cash, cash - 42);
    conserved(&w);
}

#[test]
fn native_slot_preserves_delivery_and_does_not_buy_again_on_resume() {
    let (b, mut w, _plans) = funding_opening();
    let (p, actor, center) = order(&mut w, LONDON);
    w.start_enterprise_construction(&actor, p.clone()).unwrap();
    let path = std::env::temp_dir().join(format!("wwo-construction-materials-{}.json", std::process::id()));
    write_native_slot(&path, &w).unwrap();
    let restored = read_native_slot(&path, &b);
    fs::remove_file(path).unwrap();
    let mut restored = restored.unwrap();
    assert_eq!(restored.delivery_minute(&p), Some(0));
    restored.start_enterprise_construction(&actor, p.clone()).unwrap();
    assert!(restored.ledger.snapshot() == w.ledger.snapshot());
    assert_eq!(serde_json::to_value(&restored.macro_economy.local[&center]).unwrap(),
        serde_json::to_value(&w.macro_economy.local[&center]).unwrap());
    restored.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(restored.enterprises.construction.0[&p.id].phase(), ConstructionPhase::Completed);
    let branch = restored.enterprises.construction.0[&p.id].economy.as_ref().unwrap().plant.organization();
    let basis = restored.organization(&branch).unwrap().basis;
    assert_eq!(basis, "已竣工的生产车间，建设费由企业承担");
    conserved(&restored);
    let mut save = restored.snapshot();
    let round_trip = b.restore_native(serde_json::from_value(save.clone()).unwrap()).unwrap();
    assert!(round_trip.snapshot() == save);
    restored.advance_migrated_domains(8*MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(restored.ledger.payment(&p.id).is_none());
    assert!(restored.ledger.payment(&receipt(&p, "steel")).is_none());
    let compact = restored.snapshot();
    let resumed = b.restore_native(serde_json::from_value(compact.clone()).unwrap()).unwrap();
    assert_eq!(resumed.snapshot(), compact);
    assert_eq!(resumed.organization(&branch).unwrap().basis, basis);
    assert_eq!(resumed.delivery_minute(&p), Some(0));
    // A balanced ledger still has to document the required steel delivery.
    let mut damaged = save.clone();
    let rows = damaged["ledger"][1].as_array_mut().unwrap().iter_mut()
        .find(|pair| pair[0] == "transactions").unwrap()[1][1].as_array_mut().unwrap();
    let steel = reference(&center, "steel", 36);
    let field = rows.iter_mut().flat_map(|row| row[1].as_array_mut().unwrap())
        .find(|pair| pair[0] == "reference_id" && pair[1] == steel).unwrap();
    field[1] = reference(&center, "steel", 35).into();
    assert!(b.restore_native(serde_json::from_value(damaged).unwrap()).is_err());
    // Dropping the contract cannot turn a paid order into a free parcel-only project.
    save["enterprises"]["construction"][&p.id].as_object_mut().unwrap().remove("economy");
    assert!(b.restore_native(serde_json::from_value(save).unwrap()).is_err());
}

#[test]
fn personal_tech_commissioned_branch_follows_current_sponsor_management() {
    use crate::formal_bootstrap::tech::Category;
    let (_b, mut w, _plans) = opening();
    let (project, actor, _) = order(&mut w, CITIES[1]);
    let parent = project.organization.clone();
    w.start_enterprise_construction(&actor, project.clone()).unwrap();
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let branch = w.enterprises.construction.0[&project.id].economy.as_ref().unwrap().plant.organization();
    assert!(w.player_organization_technology(&branch, Category::Industry).is_none());
    w.player = actor;
    assert!(w.player_controls_research(&parent));
    assert!(w.org_can_operate(&branch, &w.player));
    assert!(w.player_organization_technology(&branch, Category::Industry).is_some());
    assert!(w.player_technology(Category::Industry).iter().any(|r| r.owner == branch));
    assert!(!w.player_controls_research("organization:opening_berlin_merchant"));

    // The Tokyo merchant still has a separate capital constituency after
    // delegating ordinary business to its executive. Its branch is real and
    // already in operation, so both decisions are otherwise admissible.
    use crate::formal_bootstrap::council::Measure;
    use crate::org_core::{AffiliationAction, Amendment, Power};
    let issuer = w.org_registry.reporting_row(&parent).unwrap().id().clone();
    let child = w.org_registry.reporting_row(&branch).unwrap().id().clone();
    assert_eq!(w.org_registry.live(&child).unwrap().parent(), Some(&issuer));
    assert_eq!(w.proprietor(w.org_registry.live(&child).unwrap()).as_deref(), Some(parent.as_str()));
    w.org_registry.amend(&issuer, Amendment::Power(Power::Command)).unwrap();
    assert!(w.org_registry.office_held_by(&issuer, &w.player));
    assert!(w.org_registry.office_control(&issuer) > 0);
    assert!(!w.constituency(&issuer, Power::Capital).is_empty());
    for action in [AffiliationAction::Release, AffiliationAction::Establish] {
        let measure = Measure::Affiliation { other: branch.clone(), action };
        w.check_affiliation_decision(&parent, &branch, action).unwrap();
        assert_eq!(w.measure_basis(&issuer, &measure).unwrap(), Power::Capital);
        assert!(!w.may_order(&issuer, &measure));
        assert!(w.issue_organization_order(&issuer, measure).is_err());
        if action == AffiliationAction::Release {
            assert_eq!(w.org_registry.live(&child).unwrap().parent(), Some(&issuer));
            // Exercise the post-decision path to check the reverse action.
            w.apply_affiliation_decision(&parent, &branch, action).unwrap();
        }
    }
    assert!(w.org_registry.live(&child).unwrap().parent().is_none());
    assert_eq!(w.proprietor(w.org_registry.live(&child).unwrap()).as_deref(), Some(parent.as_str()));
    assert!(!w.org_can_operate(&branch, &w.player));
    assert!(!w.player_controls_research(&branch));
    assert!(!w.player_technology(Category::Industry).iter().any(|r| r.owner == branch));
    // A continuing capital mandate survives release of administrative
    // authority. It cannot open the private ledger of the former branch.
    w.org_registry.amend(&child, Amendment::Openness(crate::org_core::Percent::default())).unwrap();
    assert!(w.has_capital_mandate(&child));
    assert!(w.may_read_ballots(&child, Power::Capital));
    assert!(!w.may_read_ballots(&child, Power::Members));
    assert!(w.council_statement(&child).is_err());
    assert!(w.council_directory(crate::formal_bootstrap::council::Directory::Mine).contains(&child));
}

#[test]
fn p495_processor_needs_paid_machinery_and_keeps_its_selected_recipe() {
    let (b, mut w, _plans) = opening();
    let (mut project, actor, center) = order(&mut w, CITIES[0]);
    project.id = "construction:ai_capital_soap_works--test_7".into();
    w.macro_economy.set_test_local_inventory(&center, "machinery", 0.);
    rejected(&mut w, &project, &actor, &center, "machinery");
    w.macro_economy.set_test_local_inventory(&center, "machinery", 1.);
    w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("machinery").unwrap().set_price(1000.);
    let invoice = w.private_build_cost(&project, "place:berlin").unwrap();
    assert_eq!(invoice, 36 + 19 + 16 + 7 + 10);
    w.start_enterprise_construction(&actor, project.clone()).unwrap();
    assert_eq!(w.macro_economy.local[&center].goods["machinery"].inventory, 0.99);
    assert_eq!(w.ledger.payment(&receipt(&project, "machinery")).unwrap().amount, 10);
    conserved(&w);
    let restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    let record = &restored.enterprises.construction.0[&project.id];
    assert_eq!(record.economy.as_ref().unwrap().plant.recipe, "soap_works");
    assert_eq!(restored.delivery_minute(&project), Some(0));
}
