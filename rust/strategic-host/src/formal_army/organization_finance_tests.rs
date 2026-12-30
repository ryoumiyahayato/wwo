use super::*;
use crate::formal_bootstrap::organization_registration::{
    PoliticalOrganizationKind, PoliticalOrganizationSeed, TerritorialChange, TerritorialOrder,
};
use crate::formal_bootstrap::{army::tests::wave5::settle_opening_fronts, WorldBootstrap};
use crate::formal_negotiation::{Power as Pledged, PowerPromise, PromiseRecord, PromiseStatus};
use crate::org_core::{Engagement, Leader, Traits};

const GOV: &str = "organization:gov_british_isles_1900";
const REBEL: &str = "organization:gov_pay_breakaway";
const PLACE: &str = "place:london";
const ARMY: &str = "army:pay_guards";

fn setup() -> (WorldBootstrap, InitialWorld, OrgId) {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("empire_of_japan").unwrap();
    // Payroll and allegiance use the actual London recruitment register.
    settle_opening_fronts(&mut w, GOV);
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
    w.org_registry
        .set_parent_control(&unit, pct(70))
        .unwrap();
    let center = w.market_unit_at(PLACE).unwrap().to_owned();
    let seed = wallet(&w, GOV);
    let before = w.ledger.cash_conservation();
    w.remit_garrison_levy(&center, &[district], GOV, 0, 101)
        .unwrap();
    assert_eq!(wallet(&w, GOV) - seed, 70);
    assert_eq!(wallet(&w, unit.as_str()), 31);
    let posts = w.ledger.cash_conservation();
    assert_eq!(posts.0 - posts.1, before.0 - before.1);
    w.remit_garrison_levy(&center, &[district], GOV, 0, 101)
        .unwrap();
    assert_eq!(
        (wallet(&w, GOV) - seed, wallet(&w, unit.as_str())),
        (70, 31)
    );
    assert_eq!(posts, w.ledger.cash_conservation());
    // Only a visible local formation participates in the next assessment.
    // Neither posture change may rewrite the receipts above.
    w.player = w.government_cabinet(GOV).unwrap().leader.clone().unwrap();
    let participates = |world: &InitialWorld| {
        world.levy_garrisons(&[district], GOV).unwrap().1.get(&district)
            .is_some_and(|units| units.iter().any(|(id, _)| id == &unit))
    };
    assert!(participates(&w));
    w.issue_player_directive(ARMY, ArmyDirective {
        posture: ArmyPosture::Guerrilla, ..Default::default()
    }).unwrap();
    assert!(!participates(&w));
    assert_eq!(w.military_organization(&unit).unwrap().charter().openness.get(), 100);
    w.announce_army_uprising(ARMY).unwrap();
    assert!(participates(&w));
    assert_eq!((wallet(&w, GOV) - seed, wallet(&w, unit.as_str())), (70, 31));
    assert_eq!(w.ledger.cash_conservation(), posts);
}

#[test]
fn signed_watch_drains_real_cash_to_home_and_restores_unpaid_balance() {
    let (_, mut w, _) = setup();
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
    let payday = i64::from(InitialWorld::payday(GOV));
    for day in 1..payday {
        w.record_volunteer_watch(day, |_| true).unwrap();
        assert_eq!(wallet(&w, GOV), 37);
        assert_eq!(wallet(&w, &worker), opening);
        assert_eq!(w.armies()[ARMY].condition.arrears_centimes, 0);
    }
    assert_eq!(w.armies()[ARMY].condition.payees[GOV][&worker].earned,
        i128::from((payday - 1) * 2_800));
    w.clock.advance_minutes((payday - 1) * MINUTES_PER_DAY).unwrap();
    w.record_volunteer_watch(payday, |_| true).unwrap();
    assert_eq!(wallet(&w, GOV), 0);
    assert_eq!(wallet(&w, &worker) - opening, 37);
    let condition = &w.armies()[ARMY].condition;
    let unpaid = i128::from(payday * 2_800 - 37);
    assert_eq!(condition.arrears_centimes, unpaid);
    assert_eq!(condition.payees[GOV][&worker].overdue, unpaid);
    assert_eq!(condition.payees[GOV][&worker].overdue_since, Some(payday));
    assert!(w.wages.completed_firm_work(GOV, payday).is_empty());
    assert_eq!(w.ledger.cash_conservation(), before);
    let saved = serde_json::to_value(condition).unwrap();
    let restored: ArmyCondition = serde_json::from_value(saved.clone()).unwrap();
    assert!(restored.valid());
    assert_eq!(serde_json::to_value(restored).unwrap(), saved);
    let mut forged = saved;
    forged["arrears_centimes"] = serde_json::json!(i64::try_from(unpaid).unwrap() + 1);
    let forged: ArmyCondition = serde_json::from_value(forged).unwrap();
    assert!(!forged.valid());
    w.record_volunteer_watch(payday, |_| true).unwrap();
    assert_eq!(wallet(&w, &worker) - opening, 37);
    assert_eq!(w.armies()[ARMY].condition.arrears_centimes, unpaid);
    assert_eq!(w.ledger.cash_conservation(), before);
}

#[test]
fn normal_daily_close_restores_earned_army_wages_and_skips_conscript_watch() {
    let (b, mut w, unit) = setup();
    assert!(InitialWorld::payday(GOV) > 1);
    w.record_volunteer_watch(1, |_| false).unwrap();
    assert!(w.armies()[ARMY].condition.payees.is_empty());
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let worker = labor_wallet(&w);
    let condition = &w.armies()[ARMY].condition;
    assert_eq!(condition.payees[GOV][&worker].earned, 2_800);
    assert_eq!(condition.arrears_centimes, 0);
    assert!(w.wages.completed_firm_work(GOV, 1).is_empty());
    let original = w.snapshot();
    let restored = b.restore_native(serde_json::from_value(original.clone()).unwrap()).unwrap();
    let roundtrip = restored.snapshot();
    assert_eq!(roundtrip["wages"], original["wages"]);
    assert_eq!(roundtrip["armies"]["units"][ARMY]["condition"],
        original["armies"]["units"][ARMY]["condition"]);
    assert_eq!(restored.ledger.cash_conservation(), w.ledger.cash_conservation());
    assert_eq!(restored.military_organization(&unit).unwrap().owner(),
        w.military_organization(&unit).unwrap().owner());
    let mut forged = original;
    forged["armies"]["units"][ARMY]["condition"]["payees"][GOV][&worker]["earned"] =
        serde_json::json!(-1);
    assert!(b.restore_native(serde_json::from_value(forged).unwrap()).is_err());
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
    // Establish an actual overdue balance at its monthly date, without
    // assuming the opening treasury happens to be broke.
    let payday = i64::from(InitialWorld::payday(GOV));
    let worker = labor_wallet(&w);
    let condition = &mut w.armies.units.get_mut(ARMY).unwrap().condition;
    condition.arrears_centimes = 2_800;
    condition.arrears_days = 1;
    condition.last_payroll_day = Some(payday);
    let share = condition.payees.entry(GOV.into()).or_default().entry(worker).or_default();
    share.overdue = 2_800;
    share.overdue_since = Some(payday);
    for day in payday..payday + 12 {
        w.record_volunteer_watch(day, |_| true).unwrap();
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
    w.org_registry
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
    assert!(w.military_lineage_matches("army:mutinous", GOV));
    assert!(!w.military_lineage_matches("army:mutinous", "organization:gov_empire_of_japan"));
    assert!(!w.military_lineage_matches(ARMY, REBEL));
    assert_eq!(w.military_organization(&neutral).unwrap().former_military_parent(), Some(&gov));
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
    w.apply_affiliation_decision(REBEL, "army:mutinous", crate::org_core::AffiliationAction::Release).unwrap();
    assert!(w.military_organization(&rebel).unwrap().parent().is_none());
    assert!(w.military_lineage_matches("army:mutinous", GOV));
    assert!(!w.military_lineage_matches("army:mutinous", "organization:gov_empire_of_japan"));
}
