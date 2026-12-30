use super::player_service::{field_outcome, FieldOutcome};
use super::*;
use crate::formal_bootstrap::WorldBootstrap;
use crate::formal_clock::MINUTES_PER_DAY;
use crate::formal_negotiation::Decision;
use crate::formal_service::DutyCondition;

const UNIT: &str = "army:command_enlist";
const GOV: &str = "organization:gov_british_isles_1900";

fn service_world() -> (WorldBootstrap, InitialWorld) {
    // Use the live London register and recruit at peace. Wartime equipment
    // availability is covered by the separate treasury muster cases.
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("british_isles_1900").unwrap();
    assert_eq!(w.player_current_place(), Some("place:london"));
    super::tests::wave5::settle_opening_fronts(&mut w, GOV);
    w.recruit_army(UNIT, GOV, "place:london", 40, 25).unwrap();
    assert!(!w.player_commands_army(UNIT));
    (b, w)
}

fn resume(b: &WorldBootstrap, w: &InitialWorld) -> InitialWorld {
    b.restore_native(serde_json::from_value(w.snapshot()).unwrap())
        .unwrap()
}

fn bargain(id: u64, mandate: ArmyMandate, cash: i64) -> ArmyBargain {
    ArmyBargain {
        deal: id,
        mandate,
        cash,
        endorse: false,
        use_arrears: false,
    }
}

#[test]
fn p75_desk_local_enlistment_and_claims_follow_actual_service() {
    let (_, mut w) = service_world();
    assert!(w.army_at_player_station(UNIT));
    assert!(w.check_player_enlistment(UNIT).is_ok());
    assert!(w.army_power_claims(UNIT).is_empty());
    assert!(!w.army_at_player_station("army:unregistered"));
    w.enlist_player_army(UNIT).unwrap();
    assert!(!w.army_at_player_station(UNIT));
    assert!(w.check_player_enlistment(UNIT).is_err());
    assert_eq!(w.army_power_claims(UNIT), vec![(1, None)]);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    let claim = w.press_army_power(UNIT, 1).unwrap();
    assert_eq!(w.army_power_claims(UNIT), vec![(1, Some(claim))]);
    let new_unit = w.desert_player_army().unwrap();
    assert!(w.army_power_claims(UNIT).is_empty());
    assert!(w.player_commands_army(&new_unit));
    assert!(w.army_power_claims(&new_unit).is_empty());
}

#[test]
fn p75_desk_preview_does_not_sign_and_supply_edits_preserve_public_status() {
    let (b, mut w) = service_world();
    let offer = bargain(731, ArmyMandate::Appoint, 50);
    assert!(w.preview_army_command(UNIT, offer).is_err());
    w.enlist_player_army(UNIT).unwrap();
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    let before = w.snapshot();
    let money = w.ledger.cash_conservation();
    let (threshold, preview) = w.preview_army_command(UNIT, offer).unwrap();
    assert!(preview.total >= threshold);
    assert_eq!(preview.decision, Decision::Accepted);
    assert!(w.negotiation_agreement(offer.deal).is_none());
    assert!(before == w.snapshot());
    assert_eq!(w.negotiate_army_command(UNIT, offer).unwrap(), preview);
    assert!(w.preview_army_command(UNIT, offer).is_err());
    assert_eq!(w.ledger.cash_conservation(), money);
    assert!(w.player_commands_army(UNIT));
    let mut order = ArmyDirective {
        posture: ArmyPosture::Guerrilla,
        priority: SupplyPriority::Normal,
    };
    let org = w.armies()[UNIT].organization.clone();
    let charter = w.military_organization(&org).unwrap().charter();
    let capacity = w.allocation_view(UNIT).unwrap().capacity;
    w.issue_player_directive(UNIT, order).unwrap();
    assert!(!w.military_counter_public(&w.armies()[UNIT]));
    assert_eq!(w.military_organization(&org).unwrap().charter(), charter);
    assert_eq!(w.allocation_view(UNIT).unwrap().capacity, capacity);
    let mut w = resume(&b, &w);
    assert!(!w.military_counter_public(&w.armies()[UNIT]));
    w.announce_army_uprising(UNIT).unwrap();
    order.priority = SupplyPriority::High;
    w.issue_player_directive(UNIT, order).unwrap();
    assert!(w.military_counter_public(&w.armies()[UNIT]));
    let restored = resume(&b, &w);
    assert!(restored.military_counter_public(&restored.armies()[UNIT]));
    assert_eq!(restored.army_directive(UNIT), order);
    assert_eq!(restored.military_organization(&org).unwrap().charter(), charter);
}

#[test]
fn registered_resident_is_not_recruited_twice_and_follows_unit() {
    let (b, mut w) = service_world();
    let mut w0 = resume(&b, &w);
    assert!(w0.player_field_duty().is_none());
    let person = w.player.clone();
    let pool = w.armies()[UNIT].pool.clone();
    let target = ServiceTarget::Strategic(UNIT.into());
    let prior = w.population.totals().clone();
    w.enlist_player_army(UNIT).unwrap();
    w0.enlist_player_army(UNIT).unwrap();
    assert!(w.enlist_player_army(UNIT).is_err());
    assert_eq!(w.player_service(), Some(&target));
    assert_eq!(
        w.service
            .assigned_cohorts(&pool, &target)
            .map(|(_, n)| n)
            .sum::<u64>(),
        40
    );
    assert_eq!(w.armies()[UNIT].strength, 41);
    assert_eq!(w.population.totals(), &prior);
    let dest = w.armies()[UNIT].cell;
    assert!(w.march_player_army(UNIT, dest).is_err());
    assert_eq!(
        w.negotiate_army_command(UNIT, bargain(1, ArmyMandate::March(dest), 0))
            .unwrap()
            .decision,
        Decision::Rejected
    );
    assert!(w.negotiation_agreement(1).is_none());
    assert_eq!(
        w.negotiate_army_command(UNIT, bargain(2, ArmyMandate::March(dest), 24))
            .unwrap()
            .decision,
        Decision::Accepted
    );
    assert_eq!(w.armies()[UNIT].destination, Some(dest));
    assert!(w
        .negotiate_army_command(UNIT, bargain(2, ArmyMandate::March(dest), 24))
        .is_err());
    let mut restored = resume(&b, &w);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    restored
        .advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    assert_eq!(w.player_field_duty().unwrap().completed_days, 1);
    assert_eq!(w.soldier_point(&person), Some(w.armies()[UNIT].point));
    assert!(w.snapshot() == restored.snapshot());
}

#[test]
fn command_preserves_an_independent_delegate_without_giving_a_second_faction() {
    use crate::formal_bootstrap::council::{Negotiation, Request};
    use crate::org_core::{Power, Principal};
    let (b, mut w) = service_world();
    w.enlist_player_army(UNIT).unwrap();
    let id = w.armies()[UNIT].organization.clone();
    w.support_faction(&id, Some(1)).unwrap();
    w.join_faction(&id, Some(1)).unwrap();
    w.advance_migrated_domains(7 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    w.settle_council_offer(&id, Negotiation {
        counterpart: Principal::Faction(1), faction: 1, request: Request::Representation,
        days: 90, dues: 0, return_vote: None,
    }).unwrap();
    assert!(w.represents_faction(&id, 1, &w.player));
    let offer = bargain(251, ArmyMandate::Appoint, 50);
    assert_eq!(w.negotiate_army_command(UNIT, offer).unwrap().decision, Decision::Accepted);
    let restored = resume(&b, &w);
    for world in [&w, &restored] {
        assert!(world.player_commands_army(UNIT));
        assert_eq!(world.army_signatory(UNIT), Some(world.player.as_str()));
        assert_eq!(world.faction_chair(&id, 0), None);
        assert!(!world.represents_faction(&id, 0, &world.player));
        assert!(world.represents_faction(&id, 1, &world.player));
        let voices = world.player_voices(&id, Power::Members);
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].0, Principal::Faction(1));
        assert_eq!(world.player_voices(&id, Power::Command), [(Principal::Person(world.player.clone()), 1)]);
    }
}

#[test]
fn appointment_needs_service_real_payment_and_live_authority() {
    let (b, mut w) = service_world();
    let offer = bargain(251, ArmyMandate::Appoint, 50);
    assert!(w.negotiate_army_command(UNIT, offer).is_err());
    w.enlist_player_army(UNIT).unwrap();
    assert!(w.negotiate_army_command(UNIT, offer).is_err());
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    let before = w.ledger.default_account(&w.player).unwrap().cash;
    let prior = w.ledger.cash_conservation();
    let signer = w.army_signatory(UNIT).unwrap().to_owned();
    let payee = w.ledger.default_account(&signer).unwrap().cash;
    assert_eq!(
        w.negotiate_army_command(UNIT, offer).unwrap().decision,
        Decision::Accepted
    );
    assert_eq!(
        w.ledger.default_account(&w.player).unwrap().cash,
        before - offer.cash
    );
    assert_eq!(
        w.ledger.default_account(&signer).unwrap().cash,
        payee + offer.cash
    );
    assert_eq!(w.ledger.cash_conservation(), prior);
    assert!(w.player_commands_army(UNIT));
    let dest = w.armies()[UNIT].cell;
    w.march_player_army(UNIT, dest).unwrap();
    let order = ArmyDirective {
        posture: ArmyPosture::Defend,
        priority: SupplyPriority::High,
    };
    w.issue_player_directive(UNIT, order).unwrap();
    assert!(w.armies()[UNIT].destination.is_none());
    assert!(w.march_player_army(UNIT, dest).is_err());
    let reloaded = resume(&b, &w);
    assert_eq!(reloaded.army_directive(UNIT), order);
    assert!(reloaded.player_commands_army(UNIT));
    assert!(w.desert_player_army().is_err());
}

#[test]
fn claimant_cannot_repeat_a_day_or_seize_before_power_fills() {
    let (_b, mut w) = service_world();
    w.enlist_player_army(UNIT).unwrap();
    assert!(w.press_army_power(UNIT, 1).is_err());
    assert!(w.join_army_showdown(UNIT, 1).is_err());
    let mut full = false;
    for _ in 0..20 {
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
        let demand = w.press_army_power(UNIT, 1).unwrap();
        assert!(w.press_army_power(UNIT, 1).is_err());
        if demand.progress.get() == 100 {
            full = true;
            break;
        }
        assert!(w.join_army_showdown(UNIT, 1).is_err());
    }
    assert!(full);
    assert_eq!(
        w.join_army_showdown(UNIT, 1).unwrap(),
        crate::org_core::Outcome::Suppression {
            winner: crate::org_core::Side::Challenger
        }
    );
    assert!(w.player_commands_army(UNIT));
    assert!(w.join_army_showdown(UNIT, 1).is_err());
}

#[test]
fn desertion_transfers_only_the_enlisted_person_and_no_treasury() {
    let (b, mut w) = service_world();
    w.enlist_player_army(UNIT).unwrap();
    let commander = w.army_signatory(UNIT).unwrap().to_owned();
    let cash = w.ledger.cash_conservation();
    let before = w.armies()[UNIT].strength;
    let next = w.desert_player_army().unwrap();
    assert!(w.player_commands_army(&next));
    let unit = &w.armies()[&next];
    let organization = w.military_organization(&unit.organization).unwrap();
    assert_eq!(organization.charter().openness.get(), 5);
    assert!(organization.parent().is_none() && organization.treasury().is_none());
    assert_eq!(unit.strength, 1);
    assert_eq!(w.armies()[UNIT].strength + unit.strength, before);
    assert!(unit.ordnance.equipment_milli.is_empty());
    assert_eq!(w.ledger.cash_conservation(), cash);
    assert_eq!(
        w.army_desertion_records(&commander).next().unwrap().person,
        w.player
    );
    assert!(!w.can_order_army_march(GOV, &next));
    let mut reloaded = resume(&b, &w);
    assert!(reloaded.player_commands_army(&next));
    assert_eq!(reloaded.army_desertion_records(&commander).count(), 1);
    assert!(!reloaded.military_counter_public(&reloaded.armies()[&next]));
    reloaded.announce_army_uprising(&next).unwrap();
    let mut reloaded = resume(&b, &reloaded);
    assert!(reloaded.military_counter_public(&reloaded.armies()[&next]));
    assert_eq!(reloaded.military_organization(&unit.organization).unwrap().charter().openness.get(), 5);
    reloaded.player = commander;
    assert_eq!(reloaded.council_access(&unit.organization), 0);
    assert_eq!(reloaded.council_name(&unit.organization), "未公开组织");
}

#[test]
fn legacy_guerrilla_visibility_preserves_the_saved_charter_and_survives_reform() {
    use crate::org_core::{Amendment, Percent};
    let (b, mut w) = service_world();
    w.enlist_player_army(UNIT).unwrap();
    let id = w.desert_player_army().unwrap();
    let org = w.armies()[&id].organization.clone();
    for (saved, changed) in [(5, 100), (100, 5)] {
        w.org_registry.amend(&org, Amendment::Openness(Percent::new(saved).unwrap())).unwrap();
        let mut old = w.snapshot();
        old["armies"].as_object_mut().unwrap().remove("field_visibility").unwrap();
        let mut restored = b.restore_native(serde_json::from_value(old).unwrap()).unwrap();
        assert_eq!(restored.military_counter_public(&restored.armies()[&id]), saved >= 50);
        assert_eq!(restored.military_organization(&org).unwrap().charter().openness.get(), saved);
        restored.org_registry.amend(&org, Amendment::Openness(Percent::new(changed).unwrap())).unwrap();
        assert_eq!(restored.military_counter_public(&restored.armies()[&id]), saved >= 50);
        restored.issue_player_directive(&id, ArmyDirective::default()).unwrap();
        assert_eq!(restored.military_counter_public(&restored.armies()[&id]), changed >= 50);
        assert_eq!(restored.military_organization(&org).unwrap().charter().openness.get(), changed);
    }
    let mut invalid = w.snapshot();
    invalid["armies"]["field_visibility"][UNIT] = serde_json::json!("Concealed");
    assert!(b.restore_native(serde_json::from_value(invalid).unwrap()).is_err());
}

#[test]
fn p75_dossier_one_real_transfer_one_private_holder_no_government_pressure() {
    use crate::formal_bootstrap::character_actions::{LeverageSource, LEVERAGE_LIFETIME};

    let (b, mut w) = service_world();
    let owner = w.army_signatory(UNIT).unwrap().to_owned();
    let person = w.player.clone();
    let sequence = w.character_actions.sequence;
    assert!(w.desert_player_army().is_err());
    assert_eq!(w.character_actions.sequence, sequence);
    w.enlist_player_army(UNIT).unwrap();
    let new = w.desert_player_army().unwrap();
    assert!(w.desert_player_army().is_err());
    let id = sequence + 1;
    assert_eq!(w.character_actions.sequence, id);
    assert_eq!(w.army_desertion_records(&owner).count(), 1);
    assert_eq!(w.character_leverage(&owner).count(), 1);
    let d = w.character_leverage(&owner).next().unwrap();
    assert_eq!(d.id, id);
    assert_eq!(d.government, GOV);
    assert_eq!(d.collected_minute, w.clock().snapshot().total_minutes);
    assert_eq!(d.expires_minute - d.collected_minute, LEVERAGE_LIFETIME);
    assert_eq!(d.source, LeverageSource::ArmyDesertion {
        person: person.clone(), from: UNIT.into(), to: new,
    });
    assert!(w.personal_leverage_available(&owner, &person, id));
    assert!(!w.personal_leverage_available(&person, &owner, id));
    assert!(!w.personal_leverage_available(&owner, &owner, id));
    assert!(!w.character_leverage_available(&owner, id));
    assert!(!w.character_actions.records.contains_key(&id));
    let restored = resume(&b, &w);
    assert_eq!(restored.character_leverage(&owner).next(), Some(d));
    assert!(restored.personal_leverage_available(&owner, &person, id));
    assert!(!restored.character_leverage_available(&owner, id));
}

#[test]
fn p75_dossier_rejects_forgery_but_old_roster_history_does_not_issue_new_evidence() {
    let (b, mut w) = service_world();
    let owner = w.army_signatory(UNIT).unwrap().to_owned();
    let sequence = w.character_actions.sequence;
    w.enlist_player_army(UNIT).unwrap();
    w.desert_player_army().unwrap();
    let key = (sequence + 1).to_string();
    let saved = w.snapshot();
    let mut wrong = saved.clone();
    wrong["character_actions"]["leverage"][&key]["source"]["person"] = serde_json::json!(owner);
    assert!(b.restore_native(serde_json::from_value(wrong).unwrap()).is_err());
    let mut wrong_issuer = saved.clone();
    wrong_issuer["armies"]["desertions"][0]["grant"]["signer"]["leader"] = serde_json::json!(w.player);
    assert!(b.restore_native(serde_json::from_value(wrong_issuer).unwrap()).is_err());
    let mut orphan = saved.clone();
    orphan["armies"]["desertions"][0].as_object_mut().unwrap().remove("grant").unwrap();
    assert!(b.restore_native(serde_json::from_value(orphan.clone()).unwrap()).is_err());
    let mut missing = saved;
    missing["character_actions"]["leverage"].as_object_mut().unwrap().remove(&key).unwrap();
    assert!(b.restore_native(serde_json::from_value(missing).unwrap()).is_err());

    orphan["character_actions"]["leverage"].as_object_mut().unwrap().remove(&key).unwrap();
    orphan["character_actions"]["sequence"] = sequence.into();
    let legacy = b.restore_native(serde_json::from_value(orphan).unwrap()).unwrap();
    assert_eq!(legacy.army_desertion_records(&owner).count(), 1);
    assert_eq!(legacy.character_leverage(&owner).count(), 0);
    assert_eq!(legacy.character_actions.sequence, sequence);
}

#[test]
fn named_loss_draw_has_exact_partitions_and_no_extra_casualty() {
    use FieldOutcome::*;
    for (outcome, n) in [(Killed, 7), (Wounded, 24), (Captured, 8), (Survived, 2)] {
        assert_eq!(
            (0..41)
                .filter(|&r| field_outcome(r, 7, 24, 8) == outcome)
                .count(),
            n
        );
    }
}

#[test]
fn assigned_wound_and_capture_use_character_health_then_freeze_service() {
    let (_, mut w) = service_world();
    w.enlist_player_army(UNIT).unwrap();
    let health = |w: &InitialWorld| {
        w.character
            .system
            .records()
            .find(|r| r.identity.id == w.player)
            .unwrap()
            .health
            .current
    };
    let before = health(&w);
    let n = w.armies()[UNIT].strength;
    assert!(!w.apply_named_loss(UNIT, 0, n, 0).unwrap());
    assert_eq!(
        w.player_field_duty().unwrap().condition,
        DutyCondition::Wounded
    );
    assert!(health(&w) < before);
    w.capture_named_wounded(UNIT);
    assert_eq!(
        w.player_field_duty().unwrap().condition,
        DutyCondition::Captured
    );
    assert!(!w.apply_named_loss(UNIT, n, 0, 0).unwrap());
    assert!(w.desert_player_army().is_err());
    w.service.duties.get_mut(&w.player).unwrap().settle(1);
    assert_eq!(w.player_field_duty().unwrap().completed_days, 0);
}

#[test]
fn captured_partner_retains_capital_without_personal_authority_until_repatriation() {
    use crate::org_core::{OfficeCommand, Power, Principal};
    let (b, mut w) = service_world();
    let shop = OrgId::new("organization:opening_london_merchant").unwrap();
    let partner = w.player.clone();
    w.accept_organization_partnership(shop.as_str()).unwrap();
    w.enlist_player_army(UNIT).unwrap();
    let votes = w.constituency(&shop, Power::Capital);
    assert!(w.org_can_operate(shop.as_str(), &partner));
    assert!(w.office_options(&shop).contains(&OfficeCommand::Resign));
    let term = w.org_registry.office(&shop).unwrap().since_day;
    let count = w.named_people().count();
    let n = w.armies()[UNIT].strength;
    assert!(!w.apply_named_loss(UNIT, 0, 0, n).unwrap());
    let holder = "organization:gov_country_fra";
    // Mirror the battle loss budget and keep the actual home, district
    // and named origin required by the bilateral repatriation ledger.
    let a = w.armies.units.get_mut(UNIT).unwrap();
    a.strength -= n;
    a.resize_composition();
    a.condition.captured += n;
    let camp = occupation::camp_entry(&mut a.condition, GOV, holder, a.district);
    camp.active = n;
    camp.named_origin = Some(DutyCondition::Active);
    assert!(!w.org_can_operate(shop.as_str(), &partner));
    let mut w = resume(&b, &w);
    assert_eq!(w.constituency(&shop, Power::Capital), votes);
    assert_eq!(w.org_registry.office(&shop).unwrap().incumbent, Some(Principal::Person(partner.clone())));
    assert!(w.org_registry.office_is_acting(&shop));
    assert!(matches!(w.org_registry.office_holder(&shop), Some(Principal::Faction(_))));
    assert!(!w.org_can_borrow_or_transfer_asset(shop.as_str(), &partner));
    assert!(w.issue_office_command(&shop, OfficeCommand::Resign).is_err());
    assert!(w.office_options(&shop).is_empty());
    w.repatriate_camps(&[GOV.into(), holder.into()], false).unwrap();
    assert_eq!(w.armies()[UNIT].strength, n);
    assert!(w.org_can_operate(shop.as_str(), &partner));
    assert_eq!(w.org_registry.office(&shop).unwrap().since_day, term);
    assert!(!w.org_registry.office_is_acting(&shop));
    assert_eq!(w.named_people().count(), count);
    w.validate_armies().unwrap();
    w.validate_offices().unwrap();
}

#[test]
fn deposed_officer_keeps_named_command_and_pay_without_transferring_them() {
    use crate::formal_bootstrap::regime::{GovernmentProposal, PowerTransfer};
    let (b, mut w) = service_world();
    let officer = w.player.clone();
    w.enlist_player_army(UNIT).unwrap();
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(w.negotiate_army_command(UNIT, bargain(251, ArmyMandate::Appoint, 50)).unwrap().decision,
        Decision::Accepted);
    let original = w.government_cabinet(GOV).unwrap().clone();
    let mut ministry = original.clone();
    ministry.ministers.insert(officer.clone());
    for incoming in [ministry, original] {
        let actor = w.government_cabinet(GOV).unwrap().leader.clone().unwrap();
        w.propose_government_change(GOV, &actor, GovernmentProposal::Transfer {
            path: PowerTransfer::NoConfidence, incoming,
        }).unwrap();
        w.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let voters = w.regime_government(GOV).unwrap().motion.as_ref().unwrap().electorate.clone();
        for voter in voters { w.vote_government_change(GOV, &voter, true).unwrap(); }
        w.advance_migrated_domains(5 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    }
    assert_ne!(w.player, officer);
    let mut w = resume(&b, &w);
    assert_eq!(w.army_signatory(UNIT), Some(officer.as_str()));
    assert_eq!(w.service.serving_in(UNIT), Some(officer.as_str()));
    // The successor might have an independent national command, never
    // the predecessor's personal enlistment.
    assert!(w.player_field_duty().is_none());
    assert!(!w.org_registry.office_held_by(&w.armies()[UNIT].organization, &w.player));
    let earned = |w: &InitialWorld| w.armies()[UNIT].condition.payees.get(GOV)
        .and_then(|shares| shares.get(&officer)).map_or(0, |s| s.earned);
    for _ in 0..2 {
        let before = earned(&w);
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        // At most one payday can reset the balance in two consecutive days.
        if earned(&w) == 0 { continue; }
        assert_eq!(earned(&w), before + i128::from(crate::formal_work::Job::watch_centimes(1).unwrap()));
        let mut restored = resume(&b, &w);
        restored.record_volunteer_watch(restored.clock.current_day(), |_| true).unwrap();
        assert_eq!(earned(&restored), earned(&w));
        return;
    }
    panic!("missing individual military wages after a political handover");
}

#[test]
fn named_death_returns_one_debit_and_releases_only_named_assignment() {
    let (_, mut w) = service_world();
    let person = w.player.clone();
    w.enlist_player_army(UNIT).unwrap();
    let pool = w.armies()[UNIT].pool.clone();
    let target = ServiceTarget::Strategic(UNIT.into());
    let n = w.armies()[UNIT].strength;
    assert!(w.apply_named_loss(UNIT, n, 0, 0).unwrap());
    assert!(w.population.death_minute(&person).is_some());
    assert!(w.service.named_target(&person).is_none());
    assert_eq!(
        w.service
            .assigned_cohorts(&pool, &target)
            .map(|(_, n)| n)
            .sum::<u64>(),
        40
    );
    assert!(!w.apply_named_loss(UNIT, n, 0, 0).unwrap());
}
