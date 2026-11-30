use super::*;
use crate::formal_bootstrap::WorldBootstrap;

fn approve(world: &mut InitialWorld, government: &str, actor: &str, proposal: GovernmentProposal) {
    world.propose_government_change(government, actor, proposal).unwrap();
    let voters = world.regime_government(government).unwrap().motion.as_ref().unwrap().electorate.clone();
    let threshold = voters.len() / 2 + 1;
    for voter in voters.into_iter().take(threshold) {
        world.vote_government_change(government, &voter, true).unwrap();
    }
    world.enact_government_change(government, actor).unwrap();
}

#[test]
fn formal_regime_articles_and_officeholders_change_on_three_continents() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create_sovereign("british_isles_1900").unwrap();
    for (polity, opening_name, initial_rule) in [
        ("british_isles_1900", RegimeName::ConstitutionalMonarchy, PowerTransfer::NoConfidence),
        ("empire_of_japan", RegimeName::ConstitutionalMonarchy, PowerTransfer::RoyalAppointment),
        ("united_states_1900", RegimeName::ElectedRepublic, PowerTransfer::Election),
    ] {
        let government = format!("organization:gov_{polity}");
        let gov = world.regime_government(&government).unwrap();
        assert_eq!(gov.clauses().regime_name(), opening_name);
        assert!(gov.clauses().permits_transfer(initial_rule));
        let leader = gov.cabinet().leader.clone().unwrap();
        let deputy = gov.cabinet().ministers.first().unwrap().to_owned();
        let outsider = world.named_people().find(|person| !gov.cabinet().contains(person)).unwrap().to_owned();
        let first = GovernmentProposal::Amend(Amendment::Local(LocalGovernance::WorkersPeasantsSoldiers));
        assert!(world.propose_government_change(&government, &outsider, first).is_err());
        for article in [
            Amendment::Local(LocalGovernance::WorkersPeasantsSoldiers),
            Amendment::Property(PropertySystem::StateControl),
            Amendment::Central(CentralDecision::VanguardParty),
            Amendment::Head(HeadOfState::CommitteeNominee),
        ] {
            approve(&mut world, &government, &leader, GovernmentProposal::Amend(article));
        }
        assert_eq!(world.regime_government(&government).unwrap().clauses().regime_name(), RegimeName::MilitaryStateControl);
        approve(&mut world, &government, &leader, GovernmentProposal::Amend(Amendment::Property(PropertySystem::PublicRationing)));
        let amended = world.regime_government(&government).unwrap().clauses();
        assert_eq!(amended.regime_name(), RegimeName::SovietSystem);
        assert!(!amended.permits_transfer(initial_rule));
        let incoming = Cabinet { leader: Some(deputy.clone()), ministers: BTreeSet::new() };
        assert!(world.propose_government_change(&government, &leader, GovernmentProposal::Transfer {
            path: initial_rule, incoming: incoming.clone(),
        }).is_err());
        let player_replaced = world.player().id == leader;
        if player_replaced { world.designate_will_heir(Some(&deputy)).unwrap(); }
        approve(&mut world, &government, &leader, GovernmentProposal::Transfer {
            path: PowerTransfer::CommitteeSelection, incoming,
        });
        if player_replaced {
            assert_eq!(world.player().id, deputy);
            assert!(world.population.unit_for_person(&leader).is_some());
            assert_eq!(world.will_succession_history().last().unwrap().cause, crate::formal_bootstrap::regime::SuccessionCause::LossOfOffice);
        }
        let records = &world.regime_government(&government).unwrap().records;
        assert_eq!(records.len(), 6);
        assert!(matches!(&records[4].action, GovernmentAction::Ratified {
            name_before: RegimeName::MilitaryStateControl, name_after: RegimeName::SovietSystem, ..
        }));
        assert!(world.political_successor(&government).is_none());
        assert_eq!(world.regime_office_for(&deputy), Some(government.as_str()));
        assert!(world.regime_office_for(&leader).is_none());
        assert_eq!(world.organization_members(&government).len(), 1);
        assert_eq!(world.organization_members(&government)[0].person, deputy);
        assert!(world.propose_government_change(&government, &leader, GovernmentProposal::Amend(Amendment::Property(PropertySystem::PrivateMarket))).is_err());
    }
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.will_succession_history().len(), 1);
    assert_eq!(restored.regime.governance.0, world.regime.governance.0);
    let unheld_government = serde_json::json!("organization:gov_empire_of_japan");
    for field in ["/regime/succession/last_office", "/regime/succession/history/0/departed_government"] {
        let mut altered = world.snapshot();
        *altered.pointer_mut(field).unwrap() = unheld_government.clone();
        assert!(bootstrap.restore_native(serde_json::from_value(altered).unwrap()).is_err(), "{field}");
    }
}

#[test]
fn ordinary_motion_dissent_round_trips_and_votes_can_change_before_rejection() {
    const DE: &str = "organization:gov_german_empire";
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let cabinet = world.government_cabinet(DE).unwrap().clone();
    let leader = cabinet.leader.unwrap();
    let ministers: BTreeSet<_> = cabinet.ministers.into_iter().take(2).collect();
    assert_eq!(ministers.len(), 2);
    approve(&mut world, DE, &leader, GovernmentProposal::Transfer {
        path: PowerTransfer::RoyalAppointment,
        incoming: Cabinet { leader: Some(leader.clone()), ministers },
    });
    approve(&mut world, DE, &leader, GovernmentProposal::Amend(Amendment::Central(CentralDecision::VanguardParty)));
    world.propose_government_change(DE, &leader, GovernmentProposal::Amend(Amendment::Local(LocalGovernance::WorkersPeasantsSoldiers))).unwrap();
    let voter = world.government_cabinet(DE).unwrap().ministers.first().unwrap().clone();
    world.vote_government_change(DE, &voter, false).unwrap();
    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    let motion = world.regime_government(DE).unwrap().motion.as_ref().unwrap();
    assert!(motion.rejections.contains(&voter));
    assert!(!motion.approvals.contains(&voter));
    assert!(motion.crisis_reference.is_none());
    world.vote_government_change(DE, &voter, true).unwrap();
    assert!(world.regime_government(DE).unwrap().motion.as_ref().unwrap().rejections.is_empty());
    world.enact_government_change(DE, &leader).unwrap();
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.regime_government(DE).unwrap().clauses().local, LocalGovernance::WorkersPeasantsSoldiers);
}
