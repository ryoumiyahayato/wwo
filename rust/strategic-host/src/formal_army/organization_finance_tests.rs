use super::*;
use crate::formal_bootstrap::organization_registration::{
    PoliticalOrganizationKind, PoliticalOrganizationSeed, TerritorialChange, TerritorialOrder,
};
use crate::formal_bootstrap::{army::tests::opening, WorldBootstrap};
use crate::formal_negotiation::{Power as Pledged, PowerPromise, PromiseRecord, PromiseStatus};
use crate::org_core::{Engagement, Leader, Traits};

const GOV: &str = "organization:gov_british_isles_1900";
const REBEL: &str = "organization:gov_pay_breakaway";
const PLACE: &str = "place:london";
const ARMY: &str = "army:pay_guards";

fn setup() -> (WorldBootstrap, InitialWorld, OrgId) {
    let b = opening();
    let mut w = b.create("empire_of_japan").unwrap();
    w.recruit_army(ARMY, GOV, PLACE, 100, 25).unwrap();
    w.refresh_administrative_markets();
    let unit = w.armies()[ARMY].organization.clone();
    (b, w, unit)
}

fn pct(p: u8) -> Percent {
    Percent::new(p).unwrap()
}
fn wallet(w: &InitialWorld, id: &str) -> i64 {
    w.ledger.default_account(id).map_or(0, |a| a.cash)
}
fn labor_wallet(w: &InitialWorld) -> String {
    format!("cohort:producers:{}:0", w.market_center_at(PLACE).unwrap())
}

#[test]
fn military_principals_keep_executives_and_only_live_promised_deputies() {
    let id = OrgId::military_unit("army:delegation");
    let mut book = Organizations::default();
    book.insert(
        command_organization(id.clone(), Kind::MilitaryUnit).unwrap(),
        None,
    )
    .unwrap();
    let chief = book
        .engage(&id, 0, Engagement::Enter, pct(0), &[], Traits::default)
        .unwrap()
        .clone();
    book.engage(&id, 1, Engagement::Enter, pct(0), &[], Traits::default)
        .unwrap();
    book.leave(&id).unwrap();
    assert_eq!(book.live(&id).unwrap().executive(), Some(&chief));
    assert!(book.live(&id).unwrap().leader(1).is_none());
    let deputy = book
        .engage(&id, 1, Engagement::Negotiate, pct(0), &[], Traits::default)
        .unwrap()
        .clone();
    let promise = PromiseRecord {
        terms: PowerPromise {
            id: 1,
            power: Pledged::Appoint,
            due_minute: 100,
            subject: "leader".into(),
            condition: "formal:ratify".into(),
            witnesses: BTreeSet::new(),
        },
        promisor: "person:officer".into(),
        beneficiary: "person:resident".into(),
        organization: id.as_str().into(),
        issued_minute: 3,
        status: PromiseStatus::Pending,
    };
    book.leave_with_promises(&id, 99, &[(1, &promise)]).unwrap();
    assert_eq!(book.live(&id).unwrap().leader(1), Some(&deputy));
    book.leave_with_promises(&id, 100, &[(1, &promise)])
        .unwrap();
    assert!(book.live(&id).unwrap().leader(1).is_none());
    book.replace_with_player(&id, 0).unwrap();
    book.leave(&id).unwrap();
    assert_eq!(book.live(&id).unwrap().executive(), Some(&Leader::Player));
    let deputy = book.engage(&id, 1, Engagement::Enter, pct(0), &[], Traits::default)
        .unwrap().clone();
    book.vacate_military_player(&id).unwrap();
    assert!(book.live(&id).unwrap().executive().is_none());
    assert_eq!(book.live(&id).unwrap().leader(1), Some(&deputy));
}

#[test]
fn one_real_assessment_is_shared_by_control_and_never_paid_twice() {
    let (_, mut w, unit) = setup();
    let district = w.armies()[ARMY].district;
    w.armies
        .military_organizations
        .set_parent_control(&unit, pct(70))
        .unwrap();
    let center = w.market_unit_at(PLACE).unwrap().to_owned();
    let seed = wallet(&w, GOV);
    let before = w.ledger.cash_conservation();
    w.remit_garrison_levy(&center, &[district], GOV, 0, 101)
        .unwrap();
    assert_eq!(wallet(&w, GOV) - seed, 70);
    assert_eq!(wallet(&w, &military_fund(&unit)), 31);
    let posts = w.ledger.cash_conservation();
    assert_eq!(posts.0 - posts.1, before.0 - before.1);
    w.remit_garrison_levy(&center, &[district], GOV, 0, 101)
        .unwrap();
    assert_eq!(
        (wallet(&w, GOV) - seed, wallet(&w, &military_fund(&unit))),
        (70, 31)
    );
    assert_eq!(posts, w.ledger.cash_conservation());
}

#[test]
fn signed_watch_drains_real_cash_to_home_and_restores_unpaid_balance() {
    let (b, mut w, _) = setup();
    let payer = w.ledger.treasury_account(GOV).unwrap();
    let available = w.ledger.default_account(GOV).unwrap().available;
    let worker = labor_wallet(&w);
    let recipient = w
        .ledger
        .default_account(&worker)
        .unwrap()
        .account_id
        .to_owned();
    if available > 0 {
        w.ledger
            .transfer(
                "watch:prepare",
                &payer,
                &recipient,
                available,
                0,
                "goods",
                GOV,
            )
            .unwrap();
    }
    w.ledger
        .transfer("watch:fund", &recipient, &payer, 37, 0, "goods", GOV)
        .unwrap();
    let opening = wallet(&w, &worker);
    let before = w.ledger.cash_conservation();
    w.record_volunteer_watch(1, |_| true, true).unwrap();
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.wages
        .settle_due(&mut w.ledger, w.clock, |_| false)
        .unwrap();
    assert_eq!(wallet(&w, GOV), 0);
    assert_eq!(wallet(&w, &worker) - opening, 37);
    assert_eq!(
        w.wages.oldest_volunteer_arrears(&worker, GOV, ARMY),
        Some(1)
    );
    assert_eq!(w.ledger.cash_conservation(), before);
    let saved = w.snapshot();
    let value = &saved["wages"];
    assert!(value
        .as_object()
        .unwrap()
        .values()
        .any(|claim| claim["amount"] == 2800));
    let mut forged = w.snapshot();
    let claim = forged["wages"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .next()
        .unwrap();
    claim["amount"] = serde_json::json!(999_990);
    assert!(b
        .restore_native(serde_json::from_value(forged).unwrap())
        .is_err());
}

#[test]
fn normal_daily_close_restores_army_claims_and_skips_conscript_watch() {
    let (b, mut w, unit) = setup();
    w.record_volunteer_watch(1, |_| false, true).unwrap();
    assert!(w.wages.completed_firm_work(GOV, 1).is_empty());
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    let work = w.wages.completed_firm_work(GOV, 1);
    assert_eq!(work.len(), 1);
    assert_eq!(work[0].accrued_wages, 2800);
    assert_eq!(
        work[0].accrued_wages,
        work[0].unpaid_wages + work[0].paid_wages
    );
    let restored = b
        .restore_native(serde_json::from_value(w.snapshot()).unwrap())
        .unwrap();
    assert_eq!(restored.snapshot()["wages"], w.snapshot()["wages"]);
    assert_eq!(
        restored.military_organization(&unit).unwrap().owner(),
        w.military_organization(&unit).unwrap().owner()
    );
}

#[test]
fn posted_losses_and_overdue_wages_reduce_efficiency_and_stop_orders() {
    let (_, mut w, unit) = setup();
    let before = w.military_organization(&unit).unwrap().efficiency_bp();
    w.record_tactical_losses(ARMY, 30, 10).unwrap();
    assert_eq!(
        w.military_organization(&unit).unwrap().factions()[1]
            .discontent
            .get(),
        40
    );
    w.record_volunteer_watch(1, |_| true, true).unwrap();
    for day in 1..=12 {
        w.post_military_mood(day).unwrap();
    }
    let row = w.military_organization(&unit).unwrap();
    assert_eq!(row.factions()[1].discontent.get(), 100);
    assert_eq!(row.demand(1).unwrap().kind, DemandKind::Treatment);
    assert_eq!(row.demand(1).unwrap().progress.get(), 100);
    assert!(row.efficiency_bp() < before);
    assert!(w.military_refuses_orders(ARMY));
    assert!(!w.can_order_army_march(GOV, ARMY));
}

#[test]
fn power_showdown_splits_actual_stores_and_preserves_detached_ownership() {
    let (_b, mut w, loyal) = setup();
    for name in ["army:mutinous", "army:neutral"] {
        w.recruit_army(name, GOV, PLACE, 30, 25).unwrap();
    }
    let rebel = w.armies()["army:mutinous"].organization.clone();
    let neutral = w.armies()["army:neutral"].organization.clone();
    assert!(w.military_parent_id(REBEL).is_err());
    w.apply_territorial_order(TerritorialOrder {
        id: "military_pay:secede".into(),
        change: TerritorialChange::Secede {
            regions: [w.armies()[ARMY].district].into(),
            from: GOV.into(),
            founded: PoliticalOrganizationSeed {
                id: REBEL.into(),
                name: "Council".into(),
                kind: PoliticalOrganizationKind::Warlord,
            },
        },
        occupation: crate::administrative::Occupation::Occupied,
    })
    .unwrap();
    assert_eq!(w.military_parent_id(REBEL).unwrap().as_str(), REBEL);
    let gov = w.military_parent_id(GOV).unwrap();
    w.armies
        .military_organizations
        .advance(&gov, 1, DemandKind::Power, pct(100))
        .unwrap();
    w.armies
        .depots
        .insert(GOV.to_owned(), BTreeMap::from([("steel".to_owned(), 1000)]));
    let alignments =
        [(&loyal, -1), (&rebel, 1), (&neutral, 0)].map(|(child, legitimacy)| Alignment {
            child,
            legitimacy,
            ideology: 0,
            economic_leverage: 0,
        });
    let before = w.ledger.cash_conservation();
    assert!(w
        .resolve_military_showdown(GOV, 1, &alignments[..2], Some(REBEL))
        .is_err());
    assert_eq!(w.armies.depots[GOV]["steel"], 1000);
    let result = w
        .resolve_military_showdown(GOV, 1, &alignments, Some(REBEL))
        .unwrap();
    assert!(matches!(result.outcome, Outcome::CivilWar { .. }));
    let transferred = w.armies.depots[REBEL]["steel"];
    assert!((450..=550).contains(&transferred));
    assert_eq!(w.armies.depots[GOV]["steel"] + transferred, 1000);
    assert_eq!(w.armies()["army:mutinous"].government, REBEL);
    assert_eq!(
        w.military_organization(&neutral).unwrap().owner(),
        &Owner::Independent
    );
    assert!(w
        .military_organization(&neutral)
        .unwrap()
        .treasury()
        .is_none());
    assert!(w.military_refuses_orders("army:neutral"));
    assert!(w
        .resolve_military_showdown(GOV, 1, &alignments, Some(REBEL))
        .is_err());
    assert_eq!(w.ledger.cash_conservation(), before);
    w.validate_military_finance().unwrap();
}
