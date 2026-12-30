use super::*;
use crate::{
    formal_bootstrap::WorldBootstrap,
    formal_clock::MINUTES_PER_DAY,
    org_core::Amendment,
};
use std::collections::BTreeMap;

fn opening_with_personal_item(b: &WorldBootstrap, starter: crate::formal_character::StarterItem) -> InitialWorld {
    let place = b.opening_sites("german_empire").iter().filter(|s| s.unavailable.is_none())
        .min_by_key(|s| s.id != "place:berlin").unwrap().id.clone();
    b.create_at_with_quick_opening(&crate::formal_character::QuickOpeningConfig {
        polity: "german_empire".into(), place, origin_tags: vec![],
        starter, golden_finger: None, remember_last: false,
    }).unwrap()
}

#[test]
fn same_day_rehire_does_not_revive_the_employees_faction_mandate() -> io::Result<()> {
    use crate::formal_bootstrap::council::{Negotiation, Request};
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    let shop = "organization:opening_london_merchant";
    let good = w.organization(shop).unwrap().goods[0].clone();
    let offer = w.organization_counter_offer(shop, &good).unwrap();
    w.order_at_counter(shop, &good, offer.goods_centimes + offer.service_centimes)?;
    let job = w.request_job_referral("organization:opening_london_association")?;
    w.apply_for_work(&job)?;
    let employer = &w.employment().unwrap().0.employer;
    let id = OrgId::new(w.work_opening.organization(employer).unwrap())?;
    w.support_faction(&id, Some(1))?;
    w.join_faction(&id, Some(1))?;
    w.clock.advance_minutes(7 * MINUTES_PER_DAY)?;
    let terms = Negotiation { counterpart: Principal::Faction(1), faction: 1,
        request: Request::Representation, days: 90, dues: 0, return_vote: None };
    w.settle_council_offer(&id, terms.clone())?;
    assert!(w.represents_faction(&id, 1, &w.player));
    let until = w.participation(&id, &w.player).pledged_until;
    let weights = w.support_weights(&id);
    w.leave_employment()?;
    assert!(!w.council_member(&id, &w.player));
    assert_eq!(w.participation(&id, &w.player).support, None);
    assert_eq!(w.support_weights(&id)[1] + 1, weights[1]);
    assert!(w.support_faction(&id, Some(0)).is_err());
    w.apply_for_work(&job)?;
    assert!(w.council_member(&id, &w.player));
    assert!(!w.represents_faction(&id, 1, &w.player));
    assert_eq!(w.participation(&id, &w.player).joined_day, None);
    assert_eq!(w.my_council_agreements(&id).len(), 1);
    let p = w.participation(&id, &w.player);
    assert_eq!((p.support, p.pledged_until), (Some(1), until));
    assert_eq!((p.joined, p.representative_until, p.chair_until), (None, 0, 0));
    assert_eq!(w.support_weights(&id), weights);
    assert!(w.support_faction(&id, Some(0)).is_err());
    assert!(w.support_faction(&id, None).is_err());
    w.join_faction(&id, Some(1))?;
    assert!(w.settle_council_offer(&id, terms).is_err());
    w.join_faction(&id, None)?;
    w.clock.advance_minutes(90 * MINUTES_PER_DAY)?;
    w.support_faction(&id, Some(0))?;
    w.validate_councils()
}

#[test]
fn named_contacts_follow_the_actual_officer_and_keep_cooldowns_across_resumption() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = opening_with_personal_item(&b, crate::formal_character::StarterItem::Referral);
    let org = "organization:opening_berlin_association";
    let id = OrgId::new(org).unwrap();
    let original = w.org_registry.office(&id).unwrap().clone();
    let deputy = w.office_candidates(&id).into_iter().find(|p|
        matches!(p, Principal::Person(person) if person != &w.player) && Some(p) != original.effective()
    ).unwrap();
    let people = w.named_people().count();
    w.apply_player_starter_referral(org).unwrap();
    w.apply_player_lever_amplify(org).unwrap();
    let mut delegated = original.clone();
    delegated.acting = Some(deputy);
    w.commit_office(&id, delegated).unwrap();
    assert!(w.evaluate_organization_fulcrum(org).is_none());
    w.apply_player_lever_reduce(org).unwrap();
    assert!(!w.evaluate_organization_fulcrum(org).unwrap().referral_applied);
    let mut w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    w.commit_office(&id, original).unwrap();
    w.contact_organization_leader(org).unwrap();
    assert!(w.evaluate_organization_fulcrum(org).unwrap().referral_applied);
    assert!(w.apply_player_lever_reduce(org).is_err());
    w.clock.advance_minutes(14 * MINUTES_PER_DAY).unwrap();
    assert!(w.apply_player_lever_reduce(org).is_err());
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.apply_player_lever_reduce(org).unwrap();
    assert_eq!(w.named_people().count(), people);
}

#[test]
fn personal_leverage_cannot_pass_to_a_successor_or_be_reconstructed_from_an_org_only_save() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = opening_with_personal_item(&b, crate::formal_character::StarterItem::Leverage);
    let original = w.player.clone();
    let next = w.will_deputy().unwrap().to_owned();
    let org = ["organization:opening_berlin_merchant", "organization:opening_berlin_association"]
        .into_iter().find(|org| w.org_registry.office_person(&OrgId::new(*org).unwrap())
            .is_some_and(|p| p != next && p != original)).unwrap();
    w.apply_player_starter_leverage(org).unwrap();
    w.apply_player_lever_reduce(org).unwrap();
    assert!(w.evaluate_organization_fulcrum(org).unwrap().leverage_applied);
    let mut old = w.snapshot();
    let engine = old["character_engine"].as_object_mut().unwrap();
    engine.remove("starter_encounter").unwrap();
    engine.remove("lever_cooldowns").unwrap();
    old["character_engine"]["pool"]["active"][org]["last_lever_day"] = serde_json::json!(1);
    let mut restored = b.restore_native(serde_json::from_value(old).unwrap()).unwrap();
    assert!(!restored.evaluate_organization_fulcrum(org).unwrap().leverage_applied);
    assert!(restored.apply_player_starter_leverage(org).is_err());
    assert!(restored.apply_player_lever_amplify(org).is_err());
    drop(restored);
    w.designate_will_heir(Some(&next)).unwrap();
    let character = crate::formal_character::political_death(&w.player, &w.identities, w.character.day,
        &w.character, &original, "regression: named casualty").unwrap();
    w.settle_person_death(&original, w.clock.snapshot().total_minutes).unwrap();
    w.character = character;
    w.settle_will_succession().unwrap();
    assert_eq!(w.player, next);
    w.apply_player_lever_amplify(org).unwrap();
    assert!(!w.evaluate_organization_fulcrum(org).unwrap().leverage_applied);
    assert!(w.apply_player_starter_leverage(org).is_err());
}

#[test]
fn existing_cabinets_and_contracted_partner_transfer_only_the_mandate() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut w = bootstrap.create("german_empire").unwrap();
    for polity in ["german_empire", "empire_of_japan", "united_states_1900"] {
        let id = OrgId::new(format!("organization:gov_{polity}")).unwrap();
        let head = w.government_cabinet(id.as_str()).unwrap().leader.as_deref().unwrap();
        assert!(w.org_registry.office_held_by(&id, head));
        assert!(w.office_options(&id).is_empty());
        assert!(w.issue_office_command(&id, OfficeCommand::Resign).is_err());
    }
    let id = OrgId::new("organization:opening_berlin_merchant").unwrap();
    assert!(!w.org_registry.office_held_by(&id, &w.player));
    let founder = w.org_registry.office_person(&id).unwrap().to_owned();
    assert!(w.org_can_operate(id.as_str(), &founder));
    assert!(w.issue_office_command(&id, OfficeCommand::Delegate(Principal::Faction(1))).is_err());
    w.accept_organization_partnership(id.as_str()).unwrap();
    assert!(w.org_registry.office_held_by(&id, &w.player));
    assert!(!w.org_can_operate(id.as_str(), &founder));
    assert!(!w.org_can_manage_standing_route(id.as_str(), &founder));
    let paid = vec![(Principal::Person(w.player.clone()), 10_000)];
    assert_eq!(w.constituency(&id, Power::Capital), paid);
    let people = w.named_people().count();
    let row = w.org_registry.live(&id).unwrap();
    let parent = row.parent().cloned();
    let title = row.owner().clone();
    let proxy = Principal::Faction(1);
    w.issue_office_command(&id, OfficeCommand::Delegate(proxy.clone())).unwrap();
    assert!(!w.org_can_operate(id.as_str(), &w.player));
    assert!(w.org_registry.office_is_acting(&id));
    assert_eq!(w.org_registry.office_holder(&id), Some(proxy.clone()));
    let mut w = bootstrap.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    w.issue_office_command(&id, OfficeCommand::Resume).unwrap();
    assert!(w.org_can_operate(id.as_str(), &w.player));
    w.org_registry.amend(&id, Amendment::Succession(Succession::Designation)).unwrap();
    w.advance_offices().unwrap();
    assert!(w.org_registry.office(&id).unwrap().designated.is_none());
    w.issue_office_command(&id, OfficeCommand::Designate(proxy.clone())).unwrap();
    w.advance_offices().unwrap();
    assert_eq!(w.org_registry.office(&id).unwrap().designated.as_ref(), Some(&proxy));
    assert!(w.org_registry.office_held_by(&id, &w.player));
    w.issue_office_command(&id, OfficeCommand::Resign).unwrap();
    assert!(w.org_registry.office_holder(&id).is_none());
    assert_eq!(w.named_people().count(), people);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(w.org_registry.office_holder(&id), Some(proxy));
    assert!(!w.org_registry.office_is_acting(&id));
    let row = w.org_registry.live(&id).unwrap();
    assert_eq!(row.charter().succession, Succession::Designation);
    assert_eq!(row.parent(), parent.as_ref());
    assert_eq!(row.owner(), &title);
    assert_eq!(w.constituency(&id, Power::Capital), paid);
    assert!(!w.org_can_operate(id.as_str(), &w.player));
    w.validate_offices().unwrap();
}

#[test]
fn named_manager_designates_before_death_and_the_mandate_survives_reload() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut w = bootstrap.create("german_empire").unwrap();
    let id = OrgId::new("organization:opening_berlin_merchant").unwrap();
    let founder = w.org_registry.office_person(&id).unwrap().to_owned();
    assert_ne!(founder, w.player);
    let count = w.named_people().count();
    w.org_registry.amend(&id, Amendment::Succession(Succession::Designation)).unwrap();
    w.advance_offices().unwrap();
    let nominee = w.org_registry.office(&id).unwrap().designated.clone().unwrap();
    assert!(matches!(nominee, Principal::Faction(_)));
    assert!(w.valid_office_candidate(&id, &nominee));
    assert!(w.org_registry.office_held_by(&id, &founder));
    assert_eq!(w.named_people().count(), count);
    let mut w = bootstrap.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    let character = crate::formal_character::political_death(&w.player, &w.identities, w.character.day,
        &w.character, &founder, "regression: named casualty").unwrap();
    w.settle_person_death(&founder, w.clock.snapshot().total_minutes).unwrap();
    w.character = character;
    w.settle_will_succession().unwrap();
    let vacant = w.org_registry.office(&id).unwrap();
    assert!(vacant.incumbent.is_none());
    assert_eq!(vacant.designated.as_ref(), Some(&nominee));
    let capital = w.constituency(&id, Power::Capital);
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.advance_offices().unwrap();
    let seat = w.org_registry.office(&id).unwrap();
    assert_eq!(seat.incumbent, Some(nominee));
    assert_eq!(seat.predecessor, Some(Principal::Person(founder)));
    assert!(seat.acting.is_none() && seat.designated.is_none());
    assert_eq!(w.constituency(&id, Power::Capital), capital);
    w.validate_offices().unwrap();
}

#[test]
fn designated_bloc_chair_can_nominate_but_only_loss_of_control_transfers_the_seat() {
    use crate::org_core::{Engagement, HistoricalCandidate, Percent, Traits};
    let mut w = WorldBootstrap::load().unwrap().create("german_empire").unwrap();
    let id = OrgId::new("organization:opening_berlin_merchant").unwrap();
    let bloc = Principal::Faction(1);
    let member = Principal::Person(w.player.clone());
    w.accept_organization_partnership(id.as_str()).unwrap();
    w.org_registry.amend(&id, Amendment::Succession(Succession::Designation)).unwrap();
    w.issue_office_command(&id, OfficeCommand::Designate(bloc.clone())).unwrap();
    w.issue_office_command(&id, OfficeCommand::Resign).unwrap();
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.advance_offices().unwrap();
    assert_eq!(w.org_registry.office_holder(&id), Some(bloc.clone()));
    let nominate = OfficeCommand::Designate(member.clone());
    assert!(w.issue_office_command(&id, nominate.clone()).is_err());
    let chair = HistoricalCandidate { person: &w.player, ideology: Percent::default(), traits: Traits::default() };
    w.org_registry.engage(&id, 1, Engagement::Enter, Percent::default(), &[chair],
        || panic!("the named candidate must occupy the seat")).unwrap();
    assert_eq!(w.faction_chair(&id, 1), Some(w.player.as_str()));
    w.issue_office_command(&id, nominate).unwrap();
    assert!(w.issue_office_command(&id, OfficeCommand::Resign).is_err());
    assert!(w.issue_office_command(&id, OfficeCommand::Delegate(member.clone())).is_err());
    assert!(!w.org_can_operate(id.as_str(), &w.player));
    w.clock.advance_minutes(365 * MINUTES_PER_DAY).unwrap();
    let row = w.org_registry.live(&id).unwrap();
    assert!(w.due_office_change(row, w.org_registry.office(&id).unwrap()).is_none());
    w.org_registry.set_control(&id, &[Percent::new(100).unwrap(), Percent::default()]).unwrap();
    assert!(w.office_options(&id).is_empty());
    w.advance_offices().unwrap();
    assert!(w.org_registry.office_is_acting(&id));
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.advance_offices().unwrap();
    assert_eq!(w.org_registry.office_holder(&id), Some(member));
    assert_eq!(w.org_registry.office(&id).unwrap().predecessor, Some(bloc));
    assert!(!w.org_registry.office_is_acting(&id));
    w.validate_offices().unwrap();
}

#[test]
fn automatic_capital_vote_keeps_suspended_shares_and_does_not_seat_the_bloc_chair() -> io::Result<()> {
    use crate::org_core::{Engagement, HistoricalCandidate, Percent, Traits};
    let mut w = WorldBootstrap::load()?.create_sovereign("german_empire")?;
    let id = OrgId::new("organization:opening_berlin_merchant")?;
    let treasury = OrgId::new("organization:gov_german_empire")?;
    let owner = w.org_registry.office_person(&id).unwrap().to_owned();
    let candidate = Principal::Person(owner.clone());
    let shareholder = Principal::Organization(treasury.clone());
    let collective = Principal::Faction(0);
    let chair = HistoricalCandidate { person: &owner, ideology: Percent::default(), traits: Traits::default() };
    w.org_registry.engage(&id, 0, Engagement::Enter, Percent::default(), &[chair],
        || panic!("an existing officer is available"))?;
    w.org_registry.amend(&id, Amendment::Succession(Succession::Election))?;
    assert_eq!(w.faction_chair(&id, 0), Some(owner.as_str()));
    assert!(w.valid_office_candidate(&id, &candidate));
    // Exercise the ballot on the actual opening actors with explicit weights,
    // without recording a sale of the shop to the treasury.
    let row = w.org_registry.live(&id)?;
    assert_eq!(w.capital_election(row, Some(&candidate),
        vec![(collective.clone(), 51), (candidate.clone(), 49)]), Some(collective.clone()));
    assert!(!w.valid_office_candidate(&id, &shareholder));
    w.release_organization_officer(id.as_str(), &owner);
    let row = w.org_registry.live(&id)?;
    assert_eq!(w.capital_election(row, None, vec![(shareholder.clone(), 100)]), Some(collective));
    w.issue_office_command(&treasury, OfficeCommand::Resign)?;
    assert_eq!(w.org_registry.office_control(&treasury), 0);
    let row = w.org_registry.live(&id)?;
    assert_eq!(w.capital_election(row, None, vec![(shareholder.clone(), 51), (candidate.clone(), 49)]), None);
    assert_eq!(w.capital_election(row, None, vec![(shareholder, 50), (candidate.clone(), 50)]), Some(candidate));
    Ok(())
}

#[test]
fn rotation_waits_a_full_term_and_a_minor_heir_requires_an_interim() {
    use crate::formal_population::CohortSex;
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut w = bootstrap.create("german_empire").unwrap();
    let id = OrgId::new("organization:opening_berlin_merchant").unwrap();
    w.accept_organization_partnership(id.as_str()).unwrap();
    w.org_registry.amend(&id, Amendment::Succession(Succession::Inheritance)).unwrap();
    let parent = w.player.clone();
    let heir = "person:office_minor";
    w.register_birth(heir, "继承人".into(), "place:berlin").unwrap();
    w.register_estate_child(&parent, heir, CohortSex::Male).unwrap();
    w.issue_office_command(&id, OfficeCommand::Resign).unwrap();
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    let interim = w.due_office_change(w.org_registry.live(&id).unwrap(), w.org_registry.office(&id).unwrap()).unwrap();
    assert_eq!(interim.predecessor, Some(Principal::Person(parent)));
    assert!(interim.incumbent.is_none());
    assert!(matches!(interim.acting, Some(Principal::Faction(_))));
    w.org_registry.amend(&id, Amendment::Succession(Succession::Rotation)).unwrap();
    let row = w.org_registry.live(&id).unwrap();
    let installed = w.due_office_change(row, &interim).unwrap();
    assert!(installed.acting.is_none());
    w.clock.advance_minutes(364 * MINUTES_PER_DAY).unwrap();
    assert!(w.due_office_change(row, &installed).is_none());
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    let next = w.due_office_change(row, &installed).unwrap();
    assert_eq!(next.predecessor, installed.incumbent);
    assert_ne!(next.incumbent, installed.incumbent);
    assert_eq!(next.since_day, w.clock.current_day());
}

#[test]
fn treasury_authority_moves_to_the_registered_deputy_and_requires_actual_control() {
    use crate::org_core::Percent;
    let mut w = WorldBootstrap::load().unwrap().create("german_empire").unwrap();
    let id = OrgId::new("organization:gov_german_empire").unwrap();
    let donor = w.government_scaffold_for_polity("german_empire").unwrap().anchor;
    let cabinet = w.government_cabinet(id.as_str()).unwrap();
    let titular = cabinet.leader.clone().unwrap();
    let deputy = cabinet.ministers.first().unwrap().clone();
    let recipient = "organization:opening_berlin_association";
    w.create_organization_fund(recipient).unwrap();
    let claims = BTreeMap::from([(recipient.to_owned(), 1)]);
    let payer = w.balance().unwrap().account_id.to_owned();
    let treasury = w.ledger.treasury_account(id.as_str()).unwrap();
    w.ledger.transfer("office_levy", &payer, &treasury, 100, 0, "market_levy", id.as_str()).unwrap();
    assert!(w.grant_organization_funds("deputy", donor, &deputy, 1, &claims).is_err());
    let mut seat = w.org_registry.office(&id).unwrap().clone();
    seat.acting = Some(Principal::Person(deputy.clone()));
    w.commit_office(&id, seat).unwrap();
    assert!(w.grant_organization_funds("prior", donor, &titular, 1, &claims).is_err());
    w.grant_organization_funds("deputy", donor, &deputy, 1, &claims).unwrap();
    for slot in 0..w.org_registry.live(&id).unwrap().factions().len() {
        w.org_registry.set_discontent(&id, slot, Percent::new(100).unwrap()).unwrap();
    }
    assert_eq!(w.org_registry.office_control(&id), 0);
    assert!(w.grant_organization_funds("lost", donor, &deputy, 1, &claims).is_err());
    assert_eq!(w.organization_fund(recipient).unwrap().cash, 1);
}

#[test]
fn a_delegating_head_keeps_a_cabinet_vote_but_cannot_issue_war_orders() {
    use crate::formal_bootstrap::organization_diplomacy::{DiplomaticOrder, DiplomaticAction};
    let mut w = WorldBootstrap::load().unwrap().create_sovereign("german_empire").unwrap();
    let id = OrgId::new("organization:gov_german_empire").unwrap();
    assert!(w.player_commands_government(id.as_str()));
    assert!(!w.autonomous_mineral_authority(id.as_str()));
    let delegate = w.office_options(&id).into_iter()
        .find(|o| matches!(o, OfficeCommand::Delegate(Principal::Person(_)))).unwrap();
    let order = DiplomaticOrder {
        id: w.next_diplomatic_order_id(), issuer: id.as_str().into(),
        counterparty: "organization:gov_united_states_1900".into(),
        decision: DiplomaticAction::DeclareWar,
    };
    w.issue_office_command(&id, delegate).unwrap();
    assert!(w.serves_government(id.as_str(), &w.player));
    assert!(!w.player_commands_government(id.as_str()));
    assert!(w.autonomous_mineral_authority(id.as_str()));
    assert!(w.apply_player_diplomatic_order(order.clone()).is_err());
    assert_eq!(w.next_diplomatic_order_id(), order.id);
    w.issue_office_command(&id, OfficeCommand::Resume).unwrap();
    assert!(w.player_commands_government(id.as_str()));
    assert!(!w.autonomous_mineral_authority(id.as_str()));
    w.validate_governance().unwrap();
    w.validate_offices().unwrap();
}
