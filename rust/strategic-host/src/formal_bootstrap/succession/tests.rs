use super::*;
use crate::{
    formal_bootstrap::WorldBootstrap,
    formal_clock::MINUTES_PER_DAY,
    org_core::Amendment,
};
use std::collections::BTreeMap;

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
