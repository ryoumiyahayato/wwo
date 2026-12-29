use super::*;
use crate::{
    administrative::Occupation,
    formal_bootstrap::{
        army::ArmySupply,
        bulk_trade::tests::three_continent_bootstrap,
        navy::{tests::{campaign_opening, expedition, fund, stock}, LandingTarget},
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder},
        organization_registration::{TerritorialChange, TerritorialOrder},
        regime::{Amendment, Cabinet, CentralDecision, GovernmentProposal, PowerTransfer},
        WorldBootstrap,
    },
    formal_clock::MINUTES_PER_DAY,
};
use serde_json::json;

const DE: &str = "organization:gov_german_empire";
const US: &str = "organization:gov_united_states_1900";
const UK: &str = "organization:gov_british_isles_1900";
const FR: &str = "organization:gov_country_fra";

fn open_crisis(world: &mut InitialWorld, kind: CrisisKind, scope: Scope, government: &str, center: Option<String>) {
    world.dynamic_crises = CrisisBook::default();
    world.initialize_crisis_technology();
    let day = world.clock.current_day();
    let signal = Signal {
        kind, scope, government: government.into(), center, leader: None,
        indicators: Indicators::default(), stressed: true, recovered: false,
    };
    for observed in day - i64::from(kind.timing().0) + 1..=day {
        world.dynamic_crises.observe(observed, signal.clone());
    }
    world.dynamic_crises.last_day = Some(day);
    assert_eq!(world.dynamic_crisis_log().len(), 1);
}

fn reload(bootstrap: &WorldBootstrap, world: &InitialWorld) -> InitialWorld {
    bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap()
}

#[test]
fn active_famine_changes_responder_after_transfer_and_native_restore() {
    let bootstrap = three_continent_bootstrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    world.advance_migrated_domains(5 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let district = world.administrative_opening.places["place:berlin"];
    let center = world.stock_center("german_empire", "place:berlin");
    open_crisis(&mut world, CrisisKind::Famine, Scope::District(district), DE, Some(center.clone()));
    world.apply_territorial_order(TerritorialOrder {
        id: "famine_transfer".into(),
        change: TerritorialChange::Transfer { regions: [district].into(), from: DE.into(), to: US.into() },
        occupation: Occupation::Occupied,
    }).unwrap();
    let crisis = &world.dynamic_crisis_log()[0];
    assert_eq!(crisis.signal.government, DE, "triggering history must remain intact");
    assert_eq!(crisis.response_government.as_deref(), Some(US));
    assert!(world.choose_dynamic_crisis(1, DE, Decision::DutyHoliday).is_err());
    // A slot without the new projection must derive authority from restored control.
    let mut old = world.snapshot();
    old["dynamic_crises"]["log"][0].as_object_mut().unwrap().remove("response_government");
    let mut world = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();
    assert_eq!(world.dynamic_crisis_log()[0].response_government.as_deref(), Some(US));
    let treasury = world.ledger.treasury_account(US).unwrap();
    world.macro_economy.fund_scenario_treasury("united_states_1900", &mut world.ledger, &treasury, 5, 10_000).unwrap();
    let cash = world.ledger.default_account(US).unwrap().available;
    // The command needs exactly one existing unit; this authority counterexample
    // does not depend on what the five preceding market closes consumed.
    world.macro_economy.set_test_local_inventory(&center, "wheat", 1.);
    let before = world.macro_economy.local[&center].goods["wheat"].inventory;
    assert_eq!(before, 1.);
    world.choose_dynamic_crisis(1, US, Decision::Relief { good: "wheat".into(), quantity_milli: 1000 }).unwrap();
    let choice = world.dynamic_crisis_log()[0].choice.as_ref().unwrap();
    assert_eq!(choice.government.as_deref(), Some(US));
    assert_eq!(world.ledger.default_account(US).unwrap().available, cash - choice.paid_centimes);
    assert_eq!(world.macro_economy.local[&center].goods["wheat"].inventory, before - 1.);
    let restored = reload(&bootstrap, &world);
    assert_eq!(restored.dynamic_crisis_log(), world.dynamic_crisis_log());
}

fn three_member_reform_government(world: &mut InitialWorld) -> String {
    let cabinet = world.government_cabinet(DE).unwrap().clone();
    let leader = cabinet.leader.clone().unwrap();
    let incoming = Cabinet { leader: Some(leader.clone()), ministers: cabinet.ministers.into_iter().take(2).collect() };
    assert_eq!(incoming.members().count(), 3);
    world.propose_government_change(DE, &leader, GovernmentProposal::Transfer { path: PowerTransfer::RoyalAppointment, incoming }).unwrap();
    world.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    world.vote_government_change(DE, &leader, true).unwrap();
    world.advance_migrated_domains(5 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    world.propose_government_change(DE, &leader, GovernmentProposal::Amend(Amendment::Central(CentralDecision::VanguardParty))).unwrap();
    world.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    world.vote_government_change(DE, &leader, true).unwrap();
    world.advance_migrated_domains(11 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    leader
}

fn pending_reform() -> (WorldBootstrap, InitialWorld, String, AdminId) {
    let bootstrap = three_continent_bootstrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let leader = three_member_reform_government(&mut world);
    let district = world.administrative_opening.places["place:berlin"];
    open_crisis(&mut world, CrisisKind::RevolutionaryUpheaval, Scope::Government(DE.into()), DE, None);
    world.choose_dynamic_crisis(1, DE, Decision::ParliamentaryReform).unwrap();
    (bootstrap, world, leader, district)
}

#[test]
fn three_voters_one_approval_cannot_claim_reform_unrest_reduction() {
    let (bootstrap, mut world, leader, district) = pending_reform();
    let introduced = world.clock.current_day();
    assert!(world.vote_government_change(DE, &leader, true).is_err());
    world.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    world.vote_government_change(DE, &leader, true).unwrap();
    let motion = world.regime_government(DE).unwrap().motion.as_ref().unwrap();
    assert_eq!(motion.electorate.len(), 3);
    assert_eq!(motion.approvals.len(), 1);
    assert_eq!(motion.crisis_reference.as_deref(), Some("dynamic_crisis:1"));
    assert_eq!(world.crisis_unrest_bp(district), 1200);
    assert!(world.enact_government_change(DE, &leader).is_err());
    assert_eq!(world.crisis_unrest_bp(district), 1200);
    let mut world = reload(&bootstrap, &world);
    assert_eq!(world.crisis_unrest_bp(district), 1200);
    let voter = world.regime_government(DE).unwrap().motion.as_ref().unwrap().electorate.iter()
        .find(|v| **v != leader).unwrap().clone();
    world.vote_government_change(DE, &voter, true).unwrap();
    assert_eq!(world.crisis_unrest_bp(district), 1200, "votes alone do not enact an amendment");
    assert!(world.enact_government_change(DE, &leader).is_err());
    world.advance_migrated_domains(11 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let crisis = &world.dynamic_crisis_log()[0];
    assert_eq!(crisis.unrest_delta(world.clock.current_day()), if crisis.active() { -1800 } else { -3000 });
    assert_eq!(crisis.choice.as_ref().unwrap().reform_enacted_day, Some(introduced + 13));
    let restored = reload(&bootstrap, &world);
    assert_eq!(restored.crisis_unrest_bp(district), world.crisis_unrest_bp(district));
    let mut wrong_motion = world.snapshot();
    wrong_motion["dynamic_crises"]["log"][0]["choice"]["reform_motion"] = json!("dynamic_crisis:2");
    assert!(bootstrap.restore_native(serde_json::from_value(wrong_motion).unwrap()).is_err());
}

#[test]
fn rejected_and_withdrawn_reforms_release_pending_crisis_response() {
    let (bootstrap, mut world, leader, district) = pending_reform();
    let id = crate::formal_bootstrap::market_party::OrgId::new(DE).unwrap();
    let slot = world.regime_government(DE).unwrap().motion.as_ref().unwrap().sponsor.unwrap();
    if world.represents_faction(&id,slot,&leader) {
        world.withdraw_government_change(DE, &leader).unwrap();
        assert!(world.dynamic_crisis_log()[0].choice.is_none());
        assert_eq!(world.crisis_unrest_bp(district), 1200);
        world.choose_dynamic_crisis(1, DE, Decision::ParliamentaryReform).unwrap();
    } else {
        assert!(world.withdraw_government_change(DE, &leader).is_err());
    }
    world.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let voters: Vec<_> = world.regime_government(DE).unwrap().motion.as_ref().unwrap().electorate.iter()
        .filter(|v| **v != leader).cloned().collect();
    world.vote_government_change(DE, &voters[0], false).unwrap();
    assert!(world.dynamic_crisis_log()[0].choice.is_some());
    world = reload(&bootstrap, &world);
    world.vote_government_change(DE, &voters[1], false).unwrap();
    assert!(world.regime_government(DE).unwrap().motion.is_some());
    world.advance_migrated_domains(4 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(world.regime_government(DE).unwrap().motion.is_none());
    assert!(world.dynamic_crisis_log()[0].choice.is_none());
    assert_eq!(world.crisis_unrest_bp(district), 1200);
    world = reload(&bootstrap, &world);
    world.choose_dynamic_crisis(1, DE, Decision::ParliamentaryReform).unwrap();
    assert_eq!(world.crisis_unrest_bp(district), 1200);
}

#[test]
fn legacy_unbound_reform_does_not_restore_a_free_unrest_concession() {
    let (bootstrap, world, _, district) = pending_reform();
    let mut old = world.snapshot();
    let row = old["dynamic_crises"]["log"][0].as_object_mut().unwrap();
    row.remove("response_government");
    let choice = row["choice"].as_object_mut().unwrap();
    for field in ["government", "reform_motion", "reform_enacted_day"] { choice.remove(field); }
    old["regime"]["governance"][DE]["motion"].as_object_mut().unwrap().remove("crisis_reference");
    let restored = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();
    assert!(restored.dynamic_crisis_log()[0].choice.is_none());
    assert_eq!(restored.crisis_unrest_bp(district), 1200);
    assert!(restored.regime_government(DE).unwrap().motion.is_some(), "legacy constitutional procedure is retained");
}

fn assert_repression_rejected(world: &mut InitialWorld, decision: Decision) {
    let ledger = world.ledger.snapshot();
    assert!(world.choose_dynamic_crisis(1, UK, decision).is_err());
    assert!(world.dynamic_crisis_log()[0].choice.is_none());
    assert_eq!(world.ledger.snapshot(), ledger, "a rejected deployment must not charge enforcement");
}

#[test]
fn suppression_and_martial_law_require_present_available_supplied_garrison() {
    let mut bootstrap = campaign_opening();
    // Give the port's actual deployment point an explicit district, instead of
    // relying on the source-only fallback to the recruiting place's 5 km cell.
    let london = bootstrap.administrative_opening.places["place:london"];
    std::sync::Arc::get_mut(&mut bootstrap.administrative_opening).unwrap()
        .set_district_sample([-1., 50., 2., 52.5], 1, &[london.index() as u16]);
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    crate::formal_bootstrap::army::settle_opening_fronts(&mut world, UK);
    fund(&mut world, UK, 10_000_000);
    stock(&mut world, "port_london", 1_000_000.);
    world.advance_migrated_domains(7 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    expedition(&mut world, "army:crisis_guard", 75);
    let district = world.administrative_opening.places["place:london"];
    let center = world.stock_center("british_isles_1900", "place:london");
    let healthy = world.armies.units["army:crisis_guard"].clone();
    assert!(world.can_garrison(UK, district, "army:crisis_guard"));
    world.macro_economy.validate_transport(&world.transport, &world.ledger).unwrap();
    let baseline = world.snapshot();
    for (kind, scope, decision) in [
        (CrisisKind::GeneralStrike, Scope::District(district), Decision::Suppress),
        (CrisisKind::RevolutionaryUpheaval, Scope::Government(UK.into()), Decision::MartialLaw),
    ] {
        let mut world = bootstrap.restore_native(serde_json::from_value(baseline.clone()).unwrap()).unwrap();
        open_crisis(&mut world, kind, scope, UK, Some(center.clone()));
        world.armies.units.get_mut("army:crisis_guard").unwrap().strength = 49;
        assert_repression_rejected(&mut world, decision.clone());
        world.armies.units.insert("army:crisis_guard".into(), healthy.clone());
        world.armies.units.get_mut("army:crisis_guard").unwrap().supply = ArmySupply::CutOff;
        assert_repression_rejected(&mut world, decision.clone());
        world.armies.units.insert("army:crisis_guard".into(), healthy.clone());
        world.armies.units.get_mut("army:crisis_guard").unwrap().destination = Some(healthy.cell);
        assert_repression_rejected(&mut world, decision.clone());
        world.armies.units.insert("army:crisis_guard".into(), healthy.clone());
        world.armies.pending.push_back("army:crisis_guard".into());
        assert_repression_rejected(&mut world, decision.clone());
        world.armies.pending.clear();
        let point = world.place_coordinates("place:new_york").unwrap();
        let mut overseas = serde_json::to_value(&healthy).unwrap();
        overseas["point"] = json!(point);
        overseas["cell"] = json!(world.world_military_cell_at(point, 50).unwrap());
        world.armies.units.insert("army:crisis_guard".into(), serde_json::from_value(overseas).unwrap());
        assert_eq!(world.armies()["army:crisis_guard"].district, district, "recruiting origin is unchanged");
        assert_repression_rejected(&mut world, decision.clone());
        world.armies.units.insert("army:crisis_guard".into(), healthy.clone());
        let cash = world.ledger.default_account(UK).unwrap().available;
        world.choose_dynamic_crisis(1, UK, decision).unwrap();
        assert_eq!(world.dynamic_crisis_log()[0].choice.as_ref().unwrap().paid_centimes, 500);
        assert_eq!(world.ledger.default_account(UK).unwrap().available, cash - 500);
        let restored = reload(&bootstrap, &world);
        assert_eq!(restored.ledger.snapshot(), world.ledger.snapshot());
    }
    let mut world = bootstrap.restore_native(serde_json::from_value(baseline).unwrap()).unwrap();
    world.apply_diplomatic_order(DiplomaticOrder {
        id: world.next_diplomatic_order_id(), issuer: UK.into(), counterparty: FR.into(), decision: DiplomaticAction::DeclareWar,
    }).unwrap();
    assert!(world.can_garrison(UK, district, "army:crisis_guard"), "the same supplied port deployment qualifies before boarding");
    world.order_amphibious_landing(UK, "crisis_transport", "army:crisis_guard", "fleet:royal_home", "port_london",
        LandingTarget::Port("port_marseille".into()), false).unwrap();
    assert!(world.army_embarked("army:crisis_guard"));
    assert!(!world.can_garrison(UK, district, "army:crisis_guard"));
    for (kind, scope, decision) in [
        (CrisisKind::GeneralStrike, Scope::District(district), Decision::Suppress),
        (CrisisKind::RevolutionaryUpheaval, Scope::Government(UK.into()), Decision::MartialLaw),
    ] {
        open_crisis(&mut world, kind, scope, UK, Some(center.clone()));
        assert_repression_rejected(&mut world, decision);
    }
}
