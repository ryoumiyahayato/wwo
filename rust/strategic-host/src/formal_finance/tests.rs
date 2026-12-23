use super::*;
use crate::{
    administrative::{AdminId, AdministrativeOpening, Occupation},
    formal_bootstrap::{
        ai::Calendar,
        organization_diplomacy::DiplomaticAction,
        organization_registration::{TerritorialChange, TerritorialOrder},
        WorldBootstrap,
    },
    formal_save::{read_native_slot, typed_int, typed_map, write_native_slot},
};
use serde_json::json;
use std::sync::Arc;

const JAPAN: &str = "organization:gov_empire_of_japan";
const USA: &str = "organization:gov_united_states_1900";
const UK: &str = "organization:gov_british_isles_1900";
const INVESTOR: &str = "firm:opening_paris_workshop";

fn rates(domestic_bp: u16, import_bp: u16) -> TaxRates {
    TaxRates { domestic_bp, import_bp }
}

fn close_day(w: &mut InitialWorld) {
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
}

fn resumed(b: &WorldBootstrap, w: &InitialWorld) -> InitialWorld {
    b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap()
}

fn bond(id: &str, purpose: BondPurpose) -> BondOrder {
    BondOrder {
        id: id.into(),
        government: JAPAN.into(),
        investor: INVESTOR.into(),
        purpose,
        principal: 1000,
        coupon_bp: 100,
        period_days: 1,
        periods: 2,
    }
}

fn cash(w: &InitialWorld, owner: &str) -> i64 {
    w.ledger.default_account(owner).map_or(0, |a| a.available)
}

#[test]
fn three_continents_collect_activity_tax_for_actual_controllers() {
    let mut b = WorldBootstrap::load().unwrap();
    // Regional asset rows as a bounded source-only opening.
    let rows = [
        (
            1259,
            "administrative_region:uk_irish_administrative_county_galway",
            "british_isles_1900",
            UK,
        ),
        (
            4957,
            "modern_admin1_fallback:JPN-1860:empire_of_japan",
            "empire_of_japan",
            JAPAN,
        ),
        (
            8964,
            "modern_admin1_fallback:USA-3556:united_states_1900",
            "united_states_1900",
            USA,
        ),
    ];
    let mut opening = AdministrativeOpening::decode(
        &serde_json::to_vec(&json!({
            "admin": rows.map(|(id, region, ..)| json!({"id":region, "admin_id":id, "level":2})),
            "admin_state": rows.map(|(id, region, unit, _)| json!({"region_id":region, "admin_id":id,
                "state":{"legal_polity_id":format!("state:{unit}")}})),
        }))
        .unwrap(),
    )
    .unwrap();
    let directory = &b.organization_directory;
    opening
        .bind_opening_governments(
            |p| directory.governments.for_polity(p),
            |id| directory.governments.contains(id),
        )
        .unwrap();
    b.ai_calendar = Arc::new(Calendar::open(directory, &b.world, &opening, &b.enterprise_opening.city_models).unwrap());
    b.administrative_opening = Arc::new(opening);
    let mut w = b.create("empire_of_japan").unwrap();
    for (_, _, _, owner) in rows {
        w.set_tax_rates(owner, rates(0, 0)).unwrap();
    }
    close_day(&mut w);
    for (i, (id, _, unit, owner)) in rows.into_iter().enumerate() {
        let area = &b.ai_calendar.jurisdictions[unit];
        assert_eq!(area.districts, vec![AdminId::from_pixel(id).unwrap()]);
        let bp = i as u16 + 1;
        w.set_tax_rates(owner, rates(bp, 0)).unwrap();
        let market = &w.macro_economy.markets()[unit];
        let payer = format!("account:market_receipts:{}", market.id);
        let base = market
            .commodities
            .values()
            .map(|g| g.produced * g.price_centimes as f64)
            .sum::<f64>()
            .floor() as i64;
        let expected = fraction(base, i64::from(bp), BP).min(market.trade_budget(&w.ledger));
        assert!(expected > 0);
        let before = cash(&w, owner);
        w.collect_domestic_tax(area, 1).unwrap();
        let treasury = format!("account:treasury:{owner}");
        assert!(w.ledger.has_payment(
            &format!("levy:{unit}:{treasury}:1"),
            &payer,
            &treasury,
            expected,
            "market_levy",
            unit
        ));
        assert_eq!(cash(&w, owner), before + expected);
    }
    w.apply_territorial_order(TerritorialOrder {
        id: "tokyo-transfer".into(),
        change: TerritorialChange::Transfer {
            regions: [AdminId::from_pixel(4957).unwrap()].into(),
            from: JAPAN.into(),
            to: USA.into(),
        },
        occupation: Occupation::Occupied,
    })
    .unwrap();
    close_day(&mut w);
    let before = cash(&w, JAPAN);
    w.collect_domestic_tax(&b.ai_calendar.jurisdictions["empire_of_japan"], 2)
        .unwrap();
    assert_eq!(cash(&w, JAPAN), before);
    assert!(w
        .ledger
        .personal_receipts(USA)
        .any(|r| r.kind == "market_levy" && r.reference == "empire_of_japan"));
}

#[test]
fn funded_bonds_pay_interest_mature_and_recover_from_arrears() {
    let b = WorldBootstrap::load().unwrap();
    // Isolate the contractual arrears schedule from officials' daily spending.
    let mut w = b.base_opening("empire_of_japan", None, true).unwrap();
    w.set_tax_rates(JAPAN, rates(0, 0)).unwrap();
    assert_eq!(cash(&w, JAPAN), 0);
    let order = bond("works", BondPurpose::Construction);
    let start = cash(&w, INVESTOR);
    let mut unfunded = order.clone();
    unfunded.principal = start + 1;
    assert!(w.issue_government_bond(unfunded).is_err());
    assert!(w.bond_payments("works").is_none());
    w.issue_government_bond(order.clone()).unwrap();
    w.issue_government_bond(order.clone()).unwrap();
    assert_eq!(cash(&w, INVESTOR), start - 1000);
    assert_eq!(cash(&w, JAPAN), 1000);
    close_day(&mut w);
    assert_eq!(
        w.bond_payments("works").unwrap(),
        DebtPayments {
            interest: 10,
            principal: 0
        }
    );
    let mut w = resumed(&b, &w);
    close_day(&mut w);
    assert_eq!(
        w.bond_payments("works").unwrap(),
        DebtPayments {
            interest: 20,
            principal: 980
        }
    );
    assert_eq!(
        w.fiscal_standing(JAPAN).unwrap(),
        FiscalStanding {
            credit_bp: 9500,
            under_pressure: true
        }
    );
    let mut w = resumed(&b, &w);
    let mut war = bond("defence", BondPurpose::War);
    war.period_days = 7;
    w.issue_government_bond(war).unwrap();
    close_day(&mut w);
    assert_eq!(
        w.bond_payments("works").unwrap(),
        DebtPayments {
            interest: 20,
            principal: 1000
        }
    );
    assert_eq!(
        w.fiscal_standing(JAPAN).unwrap(),
        FiscalStanding {
            credit_bp: 9500,
            under_pressure: false
        }
    );
    let restored = resumed(&b, &w);
    assert_eq!(restored.fiscal_standing(JAPAN), w.fiscal_standing(JAPAN));
    let mut corrupt = w.snapshot();
    corrupt["finance"]["bonds"]["works"]["order"]["principal"] = json!(1);
    assert!(b.restore_native(serde_json::from_value(corrupt).unwrap()).is_err());
}

#[test]
fn peace_installments_follow_midnight_and_native_slot() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("empire_of_japan").unwrap();
    w.issue_government_bond(bond("peace-funds", BondPurpose::War)).unwrap();
    let order = |id: String, decision| DiplomaticOrder {
        id,
        issuer: JAPAN.into(),
        counterparty: USA.into(),
        decision,
    };
    let terms = Reparations {
        installment: 200,
        period_days: 1,
        periods: 2,
    };
    let mut peace = order(
        w.next_diplomatic_order_id(),
        DiplomaticAction::MakePeaceWithReparations {
            terms,
            cede: Default::default(),
        },
    );
    assert!(w.apply_diplomatic_order(peace.clone()).is_err());
    w.apply_diplomatic_order(order(w.next_diplomatic_order_id(), DiplomaticAction::DeclareWar))
        .unwrap();
    assert!(w
        .apply_diplomatic_order(order(
            w.next_diplomatic_order_id(),
            DiplomaticAction::MakePeaceWithReparations {
                terms: Reparations {
                    installment: 200,
                    period_days: 0,
                    periods: 1
                },
                cede: Default::default(),
            }
        ))
        .is_err());
    peace.id = w.next_diplomatic_order_id();
    let settlement = peace.id.clone();
    w.apply_diplomatic_order(peace.clone()).unwrap();
    w.apply_diplomatic_order(peace.clone()).unwrap();
    assert_eq!(w.reparation_payments(&settlement), Some(0));
    // The losing treasury owes both debt service and compensation. Fund both schedules.
    w.macro_economy
        .fund_scenario_treasury(
            "empire_of_japan",
            &mut w.ledger,
            &format!("account:treasury:{JAPAN}"),
            0,
            500,
        )
        .unwrap();
    close_day(&mut w);
    assert_eq!(w.reparation_payments(&settlement), Some(200));
    let path = std::env::temp_dir().join(format!("wwo-finance-peace-{}.json", std::process::id()));
    write_native_slot(&path, &w).unwrap();
    let restored = read_native_slot(&path, &b);
    std::fs::remove_file(path).unwrap();
    let mut w = restored.unwrap();
    w.apply_diplomatic_order(peace).unwrap();
    for day in [2, 3] {
        close_day(&mut w);
        assert_eq!(w.reparation_payments(&settlement), Some(400));
        let receipts: Vec<_> = w
            .ledger
            .personal_receipts(USA)
            .filter(|r| r.kind == "war_reparations")
            .collect();
        assert_eq!(receipts.len(), 2);
        assert!(receipts
            .iter()
            .all(|r| r.incoming && r.amount == 200 && r.minute <= day * MINUTES_PER_DAY));
    }
}

#[test]
fn pre_finance_slot_settles_new_import_once_at_arrival() {
    let b = WorldBootstrap::load().unwrap();
    let mut old = b.create("british_isles_1900").unwrap().legacy_diplomacy_fixture();
    old.as_object_mut().unwrap().remove("finance");
    // An in-transit pre-carriage shipment on the historical Antwerp–London route.
    let shipment_id = "formal_shipment:1";
    let shipment = typed_map([
        ("shipment_id", json!(shipment_id)),
        ("origin_entity_id", json!("kingdom_of_belgium")),
        ("destination_entity_id", json!("british_isles_1900")),
        ("commodity_id", json!("wheat")),
        ("units", typed_int(10)),
        ("value_centimes", typed_int(2000)),
        ("dispatch_hour", typed_int(0)),
        ("arrival_hour", typed_int(48)),
        ("route_id", json!("sea:005")),
        ("status", json!("in_transit")),
    ]);
    for pair in old["markets"][1].as_array_mut().unwrap() {
        match pair[0].as_str().unwrap() {
            "shipments" => pair[1] = json!(["array", [shipment.clone()]]),
            "next_shipment_sequence" => pair[1] = typed_int(2),
            _ => (),
        }
    }
    let mut w = b.restore_native(serde_json::from_value(old).unwrap()).unwrap();
    assert_eq!(w.tax_rates(UK), Some(TaxRates::default()));
    w.set_tax_rates(UK, rates(0, 1200)).unwrap();
    close_day(&mut w);
    assert_eq!(
        w.macro_economy.markets()["british_isles_1900"].tariff_revenue_centimes,
        0
    );
    let mut w = resumed(&b, &w);
    close_day(&mut w);
    assert_eq!(w.macro_economy.last_arrivals().iter().filter(|s| s.id == shipment_id).count(), 1);
    // Customs is posted per market, treasury and day. Later imports have their own batch.
    let treasury = format!("account:treasury:{UK}");
    let id = format!("customs:british_isles_1900:{treasury}:2");
    assert!(w.ledger.has_payment(
        &id,
        "account:market_receipts:market:legacy_aggregate:british_isles_1900",
        &treasury,
        240,
        "import_duty",
        "british_isles_1900"
    ));
    assert_eq!(
        w.macro_economy.markets()["british_isles_1900"].tariff_revenue_centimes,
        240
    );
    let mut w = resumed(&b, &w);
    close_day(&mut w);
    assert!(!w.macro_economy.last_arrivals().iter().any(|s| s.id == shipment_id));
    assert_eq!(
        w.ledger
            .personal_receipts(UK)
            .filter(|r| r.kind == "import_duty" && r.id == id)
            .map(|r| (r.incoming, r.reference, r.minute, r.amount))
            .collect::<Vec<_>>(),
        [(true, "british_isles_1900", 2 * MINUTES_PER_DAY, 240)]
    );
}

#[test]
fn opening_calendar_posts_three_continents_without_a_fiscal_command() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("empire_of_japan").unwrap();
    // Eleven additional population accounts move Siam/Spain in the 28-day roster.
    for _ in 0..10 { close_day(&mut w); }
    for (unit, day) in [("argentina_1900", 1), ("kingdom_of_siam", 9), ("kingdom_of_spain", 10)] {
        let owner = format!("organization:gov_{unit}");
        let receipt = w
            .ledger
            .personal_receipts(&owner)
            .find(|r| r.kind == "market_levy" && r.reference == unit)
            .unwrap_or_else(|| panic!("missing government tax receipt for {unit}"));
        assert!(receipt.incoming && receipt.amount > 0);
        assert_eq!(receipt.minute, day * MINUTES_PER_DAY);
    }
}

#[test]
fn defaulted_bond_restructures_after_maturity_grace_and_restores_identically() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.base_opening("empire_of_japan", None, true).unwrap();
    w.set_tax_rates(JAPAN, rates(0, 0)).unwrap();
    w.issue_government_bond(bond("restructure_works", BondPurpose::Construction)).unwrap();
    close_day(&mut w);
    close_day(&mut w);
    assert_eq!(
        w.fiscal_standing(JAPAN).unwrap(),
        FiscalStanding {
            credit_bp: 9500,
            under_pressure: true,
        }
    );
    for _ in 0..90 {
        close_day(&mut w);
    }
    assert_eq!(
        w.fiscal_standing(JAPAN).unwrap(),
        FiscalStanding {
            credit_bp: 9500,
            under_pressure: false,
        }
    );
    assert_eq!(w.upcoming_debt(JAPAN, 30), 0);
    let restored = resumed(&b, &w);
    assert_eq!(restored.fiscal_standing(JAPAN), w.fiscal_standing(JAPAN));
    assert_eq!(restored.upcoming_debt(JAPAN, 30), 0);
}
