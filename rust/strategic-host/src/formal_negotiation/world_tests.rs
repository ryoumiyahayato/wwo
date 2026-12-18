use super::*;
use crate::{
    formal_bootstrap::{
        regime::{Amendment, Cabinet, GovernmentProposal, LocalGovernance, PowerTransfer},
        InitialWorld, WorldBootstrap,
    },
    formal_save::{read_native_slot, write_native_slot},
};
use std::io;

const GOV: &str = "organization:gov_german_empire";
const JAPAN: &str = "person:formal_generated_empire_of_japan_0001";
const BRITAIN: &str = "person:formal_generated_british_isles_1900_0001";

fn cash(amount: i64) -> NegotiationChip {
    NegotiationChip::Material { asset: Asset::Cash, amount }
}

fn party(id: &str) -> Negotiator {
    Negotiator {
        person: id.into(), organization: GOV.into(),
        permissions: [Permission::TransferCash, Permission::Pledge(Power::Vote), Permission::UseLeverage].into(),
        ideology: Ideology::Liberal, credit: 100,
        available: [(Asset::Cash, MAX_AMOUNT)].into(),
        dossiers: BTreeMap::new(), breaches: BTreeMap::new(),
    }
}

fn terms(world: &InitialWorld, other: &str, amount: i64) -> NegotiationContext {
    NegotiationContext {
        minute: world.clock().snapshot().total_minutes,
        proposer: party(&world.player().id), respondent: party(other),
        charter_bans: BTreeMap::new(), offered: vec![cash(amount)], requested: vec![],
        quotes: BTreeMap::new(),
        sensitivity: ChipSensitivity::NEUTRAL,
        proposer_weights: ChipSensitivity::NEUTRAL,
        threshold: 1, counteroffer_margin: 0,
    }
}

fn sign(world: &mut InitialWorld, id: u64, context: NegotiationContext) -> io::Result<()> {
    let other = context.respondent.person.clone();
    let offer = world.propose_negotiation(&world.player().id, id, context)?;
    world.settle_negotiation(&other, offer).map(|_| ())
}

fn balance(world: &InitialWorld, person: &str) -> (i64, i64) {
    let a = world.ledger().default_account(person).unwrap();
    (a.cash, a.reserved)
}

fn secured_vote(world: &mut InitialWorld) -> NegotiationContext {
    let cabinet = world.government_cabinet(GOV).unwrap();
    let leader = cabinet.leader.clone().unwrap();
    let proposer = cabinet.ministers.first().unwrap().clone();
    world.propose_government_change(GOV, &proposer,
        GovernmentProposal::Amend(Amendment::Local(LocalGovernance::WorkersPeasantsSoldiers))).unwrap();
    // Fund the officer through a distinct earlier transaction.
    let funding = terms(world, &leader, 100);
    sign(world, 1, funding).unwrap();
    let mut deal = terms(world, &leader, 40);
    deal.requested = vec![
        cash(5),
        NegotiationChip::PowerPromise(PowerPromise {
            id: 7, power: Power::Vote, subject: world.negotiation_motion_subject(GOV).unwrap(),
            condition: negotiation_reference(2), due_minute: 10, witnesses: [JAPAN.to_owned()].into(),
        }),
        NegotiationChip::Guarantee { promise_id: 7, amount: 30 },
    ];
    deal
}

#[test]
fn both_gross_payments_are_posted_once_and_conserve_the_world_ledger() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("united_states_1900").unwrap();
    let player = world.player().id.clone();
    let conservation = world.ledger().cash_conservation();
    let vouchers = world.ledger().monetary_vouchers().len();
    for (id, other) in [(1, JAPAN), (2, BRITAIN)] {
        let (a, b) = (balance(&world, &player), balance(&world, other));
        let mut deal = terms(&world, other, 80);
        deal.requested.push(cash(17));
        let duplicate = world.propose_negotiation(&player, id, deal.clone()).unwrap();
        sign(&mut world, id, deal).unwrap();
        assert!(world.settle_negotiation(other, duplicate).is_err());
        assert_eq!(balance(&world, &player), (a.0 - 63, a.1));
        assert_eq!(balance(&world, other), (b.0 + 63, b.1));
        let receipts: Vec<_> = world.ledger().personal_receipts(other)
            .filter(|r| r.reference == negotiation_reference(id))
            .map(|r| (r.incoming, r.amount)).collect();
        assert_eq!(receipts, [(false, 17), (true, 80)]);
    }
    assert_eq!(world.ledger().cash_conservation(), conservation);
    assert_eq!(conservation.0, conservation.1);
    assert_eq!(world.ledger().monetary_vouchers().len(), vouchers);
    world.advance_migrated_domains(9*1440, &BTreeMap::new()).unwrap();
    assert!(world.ledger().payment("negotiation:1:offered").is_none());
    let saved = world.snapshot();
    let loaded = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert_eq!(loaded.snapshot(), saved);
    assert_eq!(loaded.negotiation_agreement(1).unwrap().offered_cash, 80);
}

#[test]
fn stale_funds_and_missing_signatures_or_office_block_the_whole_deal() {
    let mut world = WorldBootstrap::load().unwrap().create("british_isles_1900").unwrap();
    let deal = secured_vote(&mut world);
    let officer = deal.respondent.person.clone();
    let before = world.ledger().snapshot();
    assert!(world.propose_negotiation(JAPAN, 2, deal.clone()).is_err());
    let offer = world.propose_negotiation(&world.player().id, 2, deal.clone()).unwrap();
    assert!(world.settle_negotiation(JAPAN, offer).unwrap_err().to_string().contains("authorization"));

    let mut unauthorized = deal.clone();
    unauthorized.respondent = party(JAPAN);
    assert_eq!(evaluate_negotiation(&unauthorized).decision, Decision::Accepted);
    assert!(sign(&mut world, 2, unauthorized).unwrap_err().to_string().contains("authority"));

    let mut missing = deal.clone();
    missing.respondent.permissions.remove(&Permission::TransferCash);
    assert!(sign(&mut world, 2, missing).unwrap_err().to_string().contains("MissingPermission"));

    // Cash arriving in this very batch would cover the shortage. It cannot
    // fund either the outgoing payment or the guarantee.
    let mut short = deal.clone();
    let available = world.ledger().default_account(&officer).unwrap().available;
    short.requested[2] = NegotiationChip::Guarantee { promise_id: 7, amount: available - 4 };
    assert_eq!(evaluate_negotiation(&short).decision, Decision::Accepted);
    assert!(sign(&mut world, 2, short).unwrap_err().to_string().contains("InsufficientAssets"));
    let mut overdrawn = deal;
    overdrawn.offered = vec![cash(world.balance().unwrap().available + 1)];
    assert!(sign(&mut world, 2, overdrawn).unwrap_err().to_string().contains("InsufficientAssets"));
    assert!(world.negotiation_agreement(2).is_none());
    assert!(world.negotiation_promise(7).is_none());
    assert!(world.ledger().snapshot() == before);
}

#[test]
fn an_untriggered_historical_condition_releases_security_without_default() {
    let mut world = WorldBootstrap::load().unwrap().create("british_isles_1900").unwrap();
    let mut deal = secured_vote(&mut world);
    let officer = deal.respondent.person.clone();
    let before = balance(&world, &officer);
    let NegotiationChip::PowerPromise(terms) = &mut deal.requested[1] else { unreachable!() };
    terms.condition = "putumayo_report".into();
    sign(&mut world, 2, deal).unwrap();
    world.advance_migrated_domains(11, &BTreeMap::new()).unwrap();
    assert_eq!(world.negotiation_promise(7).unwrap().record.status, PromiseStatus::Expired);
    assert_eq!(balance(&world, &officer), (before.0 + 35, before.1));
    assert_eq!(world.negotiation_credit(&officer), 100);
}

#[test]
fn ratified_vote_releases_the_hold_and_round_trips_with_its_proof() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let deal = secured_vote(&mut world);
    let officer = deal.respondent.person.clone();
    let before = balance(&world, &officer);
    sign(&mut world, 2, deal).unwrap();
    assert_eq!(balance(&world, &officer), (before.0 + 35, before.1 + 30));
    world.advance_migrated_domains(10, &BTreeMap::new()).unwrap();
    world.vote_government_change(GOV, &officer, true).unwrap();
    assert_eq!(world.settle_negotiation_promise(7).unwrap(), PromiseStatus::Pending);
    world.enact_government_change(GOV, &officer).unwrap();
    assert_eq!(world.settle_negotiation_promise(7).unwrap(), PromiseStatus::Fulfilled);
    assert_eq!(balance(&world, &officer), (before.0 + 35, before.1));
    let mut restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    restored.advance_migrated_domains(1, &BTreeMap::new()).unwrap();
    let p = restored.negotiation_promise(7).unwrap();
    assert_eq!(p.record.status, PromiseStatus::Fulfilled);
    assert_eq!(p.ratification, Some(0));
    assert_eq!(restored.negotiation_credit(&officer), 100);
    assert_eq!(balance(&restored, &officer), (before.0 + 35, before.1));
}

#[test]
fn promised_nomination_and_appointment_require_the_actual_transfer_of_office() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let cabinet = world.government_cabinet(GOV).unwrap();
    let leader = cabinet.leader.clone().unwrap();
    let nominee = cabinet.ministers.first().unwrap().clone();
    let funding = terms(&world, &nominee, 100);
    sign(&mut world, 1, funding).unwrap();
    let mut deal = terms(&world, &leader, 80);
    deal.proposer = party(&nominee);
    for (id, power) in [(8, Power::Nominate), (9, Power::Appoint)] {
        deal.respondent.permissions.insert(Permission::Pledge(power));
        deal.requested.push(NegotiationChip::PowerPromise(PowerPromise {
            id, power, subject: "leader".into(), condition: negotiation_reference(2),
            due_minute: 5, witnesses: BTreeSet::new(),
        }));
    }
    let offer = world.propose_negotiation(&nominee, 2, deal).unwrap();
    world.settle_negotiation(&leader, offer).unwrap();
    assert_eq!(world.government_cabinet(GOV).unwrap().leader.as_ref(), Some(&leader));
    world.propose_government_change(GOV, &leader, GovernmentProposal::Transfer {
        path: PowerTransfer::RoyalAppointment,
        incoming: Cabinet { leader: Some(nominee.clone()), ministers: BTreeSet::new() },
    }).unwrap();
    world.enact_government_change(GOV, &leader).unwrap();
    world.advance_migrated_domains(6, &BTreeMap::new()).unwrap();
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.government_cabinet(GOV).unwrap().leader.as_ref(), Some(&nominee));
    for id in [8, 9] {
        assert_eq!(restored.negotiation_promise(id).unwrap().record.status, PromiseStatus::Fulfilled);
    }
}

#[test]
fn deadline_pays_guarantee_once_and_native_slot_keeps_default_credit_and_witnesses() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let deal = secured_vote(&mut world);
    let officer = deal.respondent.person.clone();
    let player = world.player().id.clone();
    let conservation = world.ledger().cash_conservation();
    sign(&mut world, 2, deal).unwrap();
    let (a, b) = (balance(&world, &player), balance(&world, &officer));
    world.advance_migrated_domains(10, &BTreeMap::new()).unwrap();
    let path = std::env::temp_dir().join(format!("wwo-negotiation-{}.json", std::process::id()));
    write_native_slot(&path, &world).unwrap();
    let mut world = read_native_slot(&path, &bootstrap).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(world.negotiation_promise(7).unwrap().record.status, PromiseStatus::Pending);
    world.advance_migrated_domains(5, &BTreeMap::new()).unwrap();
    assert_eq!(balance(&world, &player), (a.0 + 30, a.1));
    assert_eq!(balance(&world, &officer), (b.0 - 30, b.1 - 30));
    assert_eq!(world.ledger().cash_conservation(), conservation);
    let saved = world.snapshot();
    let mut forged = saved.clone();
    forged["negotiations"]["deals"]["2"]["obligations"][0]["record"]["status"] = "Fulfilled".into();
    assert!(bootstrap.restore_native(serde_json::from_value(forged).unwrap()).is_err());
    let mut restored = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
    assert_eq!(restored.settle_negotiation_promise(7).unwrap(), PromiseStatus::Defaulted);
    assert_eq!(restored.negotiation_credit(&officer), 90);
    assert_eq!(balance(&restored, &officer), (b.0 - 30, b.1 - 30));
    assert_eq!(restored.ledger().personal_receipts(&officer)
        .filter(|tx| tx.id == "negotiation:default:7").map(|tx| (tx.minute, tx.amount)).collect::<Vec<_>>(), [(11, 30)]);
    assert_eq!(restored.negotiation_breaches(&player).count(), 1);
    assert_eq!(restored.negotiation_breaches(JAPAN).count(), 1);
    assert_eq!(restored.negotiation_breaches(&officer).count(), 0);
    let mut next = terms(&restored, &officer, 1);
    next.threshold = 13;
    next.offered.push(NegotiationChip::Leverage(LeverageRef::PromiseBreach(7)));
    sign(&mut restored, 3, next.clone()).unwrap();
    assert!(sign(&mut restored, 4, next).is_err());
    let restored = bootstrap.restore_native(serde_json::from_value(restored.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.negotiation_breaches(&player).count(), 0);
    assert_eq!(restored.negotiation_breaches(JAPAN).count(), 1);
}

#[test]
fn npc_traits_shape_chip_sensitivity_counterparty_insight_and_bargain_verdicts() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let site = bootstrap
        .opening_sites("country_fra")
        .iter()
        .find(|s| s.unavailable.is_none())
        .unwrap()
        .id
        .clone();
    let opening = wwo_character_core::Prologue {
        age: 20,
        family: wwo_character_core::Family::Ordinary,
        education: wwo_character_core::Education::ReadingLessons,
        youth: wwo_character_core::Youth::CommercialAssistant,
        temperament: wwo_character_core::Temperament::Practice,
    };

    // 1) Without transparent_insight: counterparty insight is concealed.
    let blind_world = bootstrap
        .create_at_with_prologue_and_golden_finger("country_fra", &site, opening, None, None)
        .unwrap();
    assert!(!blind_world.inspect_negotiation_counterparty(JAPAN).revealed);
    assert!(blind_world.inspect_negotiation_counterparty(JAPAN).appetite.is_none());

    // 2) With transparent_insight & greedy vs incorruptible/zealous NPCs:
    let mut world = bootstrap
        .create_at_with_prologue_and_golden_finger(
            "country_fra",
            &site,
            opening,
            None,
            Some("transparent_insight"),
        )
        .unwrap();
    let _ = world.grant_character_trait(JAPAN, "greedy", "test");
    let _ = world.grant_character_trait(BRITAIN, "incorruptible", "test");
    let _ = world.grant_character_trait(BRITAIN, "zealous_fanatic", "test");

    let insight_japan = world.inspect_negotiation_counterparty(JAPAN);
    assert!(insight_japan.revealed);
    let greedy_appetite = insight_japan.appetite.unwrap();
    let pure_appetite = world.character_negotiation_appetite(BRITAIN);
    assert!(greedy_appetite.material_pct > pure_appetite.material_pct);
    assert!(pure_appetite.ideology_pct > greedy_appetite.ideology_pct);
    assert!(pure_appetite.threshold_delta > greedy_appetite.threshold_delta);

    let player = world.player().id.clone();
    let player_mods = world.character_proposer_modifiers(&player);
    assert!(player_mods.reveals_npc_appetite);

    // Same cash offer (2 centimes, threshold 2): Accepted by greedy NPC, Rejected by incorruptible+zealous NPC.
    let mut deal_greedy = terms(&world, JAPAN, 2);
    deal_greedy.threshold = 2;
    deal_greedy.apply_character_profiles(&player_mods, &greedy_appetite);
    assert_eq!(evaluate_negotiation(&deal_greedy).decision, Decision::Accepted);

    let mut deal_incorruptible = terms(&world, BRITAIN, 2);
    deal_incorruptible.threshold = 2;
    deal_incorruptible.apply_character_profiles(&player_mods, &pure_appetite);
    assert_eq!(evaluate_negotiation(&deal_incorruptible).decision, Decision::Rejected);

    // 3) Golden-finger / trait proposer multiplier lifts valuation past threshold without minting cash on ledger.
    let mut probe_deal = terms(&world, BRITAIN, 80);
    probe_deal.apply_character_profiles(&player_mods, &pure_appetite);
    let base_score = evaluate_negotiation(&probe_deal).total;
    let nominal_threshold = (base_score + 1 - pure_appetite.threshold_delta).max(1);

    let mut unboosted_deal = terms(&world, BRITAIN, 80);
    unboosted_deal.threshold = nominal_threshold;
    unboosted_deal.apply_character_profiles(&player_mods, &pure_appetite);
    assert_ne!(evaluate_negotiation(&unboosted_deal).decision, Decision::Accepted);

    let _ = world.grant_character_trait(&player, "financial_broker", "test");
    let boosted_mods = world.character_proposer_modifiers(&player);
    assert!(boosted_mods.material_mul_bps > player_mods.material_mul_bps);
    let mut boosted_deal = terms(&world, BRITAIN, 80);
    boosted_deal.threshold = nominal_threshold;
    boosted_deal.apply_character_profiles(&boosted_mods, &pure_appetite);
    assert!(evaluate_negotiation(&boosted_deal).total > base_score);
    let before_player = balance(&world, &player);
    let before_npc = balance(&world, BRITAIN);
    sign(&mut world, 1, boosted_deal).unwrap();
    assert_eq!(world.negotiation_agreement(1).unwrap().offered_cash, 80);
    assert_eq!(balance(&world, &player), (before_player.0 - 80, before_player.1));
    assert_eq!(balance(&world, BRITAIN), (before_npc.0 + 80, before_npc.1));
}
